//! Optional faster-whisper worker. One model load per file, bounded PCM windows.
use crate::{
    asr::{LanguageMode, TranscribeOptions, TranscribeOutcome},
    audio::hidden_command,
    languages::base_language,
    text::{file_cues, normalize_segments},
    types::{Segment, TranscriptionStats, Word},
    KotobaError, Result,
};
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

struct Worker(Child);
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

type Response = (u64, String, f32, Vec<Vec<(f64, f64, String)>>);

// Prefer a quiet 200 ms interval in the last ten seconds of a minute.
fn cut(samples: &[f32]) -> usize {
    if samples.len() < 960000 {
        return samples.len();
    }
    let index = samples[800000..]
        .as_chunks::<3200>()
        .0
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            let energy = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
            energy(*a).total_cmp(&energy(*b))
        })
        .map(|(i, _)| i)
        .unwrap_or_default();
    800000 + index * 3200 + 1600
}

pub fn transcribe(
    model: &Path,
    device: &str,
    mut blocks: impl Iterator<Item = Result<Vec<f32>>>,
    duration_ms: u64,
    options: &TranscribeOptions,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<TranscribeOutcome> {
    if !model.is_absolute() || !model.join("model.bin").is_file() {
        return Err(KotobaError::Asr(
            "expected a local faster-whisper directory with model.bin".into(),
        ));
    }
    let python = std::env::var_os("KOTOBA_WHISPER_PYTHON").ok_or_else(|| {
        KotobaError::Asr(
            "set KOTOBA_WHISPER_PYTHON to the Python executable with faster-whisper installed"
                .into(),
        )
    })?;
    let started = Instant::now();
    let mut language = match &options.language {
        LanguageMode::Fixed(s) => base_language(s),
        LanguageMode::Auto => "auto".to_owned(),
    };
    let mut worker = Worker(
        hidden_command(Path::new(&python))
            .args(["-I", "-c", include_str!("whisper.py")])
            .arg(model)
            .args([
                language.as_str(),
                match device {
                    "gpu" => "cuda",
                    "cpu" => "cpu",
                    _ => "auto",
                },
                &options.beam.clamp(1, 5).to_string(),
                &options.threads.min(32).to_string(),
                &options
                    .context_phrases
                    .join(", ")
                    .chars()
                    .take(500)
                    .collect::<String>(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?,
    );
    let mut input = worker.0.stdin.take().unwrap();
    let mut reader = BufReader::new(worker.0.stdout.take().unwrap());
    let mut samples = Vec::new();
    let mut offset = 0u64;
    let mut segments = Vec::new();
    let mut confidence = None;
    let mut load_ms = None;
    let mut count = 0;
    loop {
        while samples.len() < 960000 {
            if cancel.load(Ordering::Relaxed) {
                return Err(KotobaError::Cancelled);
            }
            let Some(block) = blocks.next() else { break };
            samples.extend(block?);
        }
        if samples.is_empty() {
            break;
        }
        let size = cut(&samples);
        let mut bytes = Vec::with_capacity(size * 4 + 4);
        bytes.extend_from_slice(&((size * 4) as u32).to_le_bytes());
        for v in samples.drain(..size) {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        let mut line = String::new();
        thread::scope(|scope| -> Result<()> {
            let h = scope.spawn(|| -> std::io::Result<usize> {
                input.write_all(&bytes)?;
                reader.read_line(&mut line)
            });
            while !h.is_finished() {
                if cancel.load(Ordering::Relaxed) {
                    let _ = worker.0.kill();
                    return Err(KotobaError::Cancelled);
                }
                thread::sleep(Duration::from_millis(50));
            }
            if h.join()
                .map_err(|_| KotobaError::Asr("worker failed".into()))??
                == 0
            {
                return Err(KotobaError::Asr(
                    "faster-whisper exited without a result".into(),
                ));
            }
            Ok(())
        })?;
        let (load, lang, score, rows): Response = serde_json::from_str(&line)?;
        load_ms = Some(load);
        if language == "auto" && !rows.is_empty() {
            language = lang;
            confidence = Some(score);
        }
        let ms = |t: f64| (offset + ((t * 16000.).round() as u64).min(size as u64)) / 16;
        for row in rows {
            let words: Vec<_> = row
                .into_iter()
                .map(|(a, b, text)| Word {
                    start_ms: ms(a),
                    end_ms: ms(b),
                    join: !text.starts_with(' '),
                    text,
                })
                .collect();
            let text = words.iter().map(|w| w.text.as_str()).collect::<String>();
            if text.trim().is_empty() {
                continue;
            }
            count += words.len();
            segments.extend(file_cues(&Segment::with_words(
                words[0].start_ms,
                words.last().unwrap().end_ms,
                text.trim(),
                words,
            )));
        }
        offset += size as u64;
        if duration_ms > 0 {
            progress((offset as f32 / 16. / duration_ms as f32).min(0.999));
        }
    }
    if segments.is_empty() {
        return Err(KotobaError::NoSpeech);
    }
    progress(1.);
    let processing_ms = started.elapsed().as_millis() as u64;
    Ok(TranscribeOutcome {
        detected_language: confidence.map(|_| language.clone()),
        language,
        language_confidence: confidence,
        model_id: format!(
            "faster-whisper/{}",
            model.file_name().unwrap_or_default().to_string_lossy()
        ),
        segments: normalize_segments(&segments),
        stats: TranscriptionStats {
            audio_duration_ms: offset / 16,
            processing_ms,
            real_time_factor: processing_ms as f32 / (offset / 16).max(1) as f32,
            words: count,
            model_load_ms: load_ms,
            translation_ms: None,
        },
    })
}

#[test]
fn selects_quiet_boundary() {
    let mut pcm = vec![0.4; 960000];
    pcm[832000..835200].fill(0.);
    assert_eq!(cut(&pcm), 833600);
    assert_eq!(cut(&pcm[..1000]), 1000);
}
