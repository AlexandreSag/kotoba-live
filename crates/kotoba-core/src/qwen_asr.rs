//! Optional file transcription with Qwen3-ASR through the shared llama.cpp server.

use crate::{
    asr::{LanguageMode, LidEngine, TranscribeOptions, TranscribeOutcome},
    languages::{base_language, language_catalog, translation_code},
    llama::{self, Config, Kind},
    models::ModelStore,
    text::{clean_punctuation, normalize_segments, split_segment_into_cues},
    types::{Segment, TranscriptionStats},
    KotobaError, Result,
};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

const SAMPLE_RATE: u64 = 16_000;
const MAX_CHUNK: usize = 30 * 16_000;
const SEARCH_START: usize = 20 * 16_000;
const SILENCE_PEAK: f32 = 0.0001;

fn error(msg: impl ToString) -> KotobaError {
    KotobaError::Asr(format!("Qwen3-ASR: {}", msg.to_string()))
}

fn check(cancel: &AtomicBool) -> Result<()> {
    llama::check(cancel)
}

/// Find the matching `mmproj*.gguf` next to a local Qwen3-ASR model.
pub fn mmproj_for(model: &Path) -> Result<PathBuf> {
    let dir = model
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut candidates = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if name.contains("mmproj") && name.ends_with(".gguf") {
                candidates.push(path);
            }
        }
    }
    candidates.sort();
    if candidates.is_empty() {
        return Err(error(format!(
            "no mmproj*.gguf file found next to {}; place the matching mmproj GGUF beside the model",
            model.display()
        )));
    }
    if candidates.len() == 1 {
        return Ok(candidates.remove(0));
    }
    let model_name = model
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let matching: Vec<_> = candidates
        .iter()
        .filter(|path| {
            path.file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
                .contains(&model_name)
        })
        .cloned()
        .collect();
    if matching.len() == 1 {
        return Ok(matching[0].clone());
    }
    Err(error(format!(
        "multiple mmproj GGUF files found next to {}; keep only the matching one",
        model.display()
    )))
}

fn peak(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0f32, |acc, &value| acc.max(value.abs()))
}

/// Choose a cut inside the last ten seconds of a full 30 s window, preferring quiet.
fn cut(samples: &[f32]) -> usize {
    let mut best: Option<(usize, f32)> = None;
    for (index, window) in samples[SEARCH_START..MAX_CHUNK]
        .as_chunks::<3200>()
        .0
        .iter()
        .enumerate()
    {
        let energy: f32 = window.iter().map(|v| v * v).sum();
        if best.is_none_or(|(_, current)| energy < current) {
            best = Some((SEARCH_START + index * 3200 + 1600, energy));
        }
    }
    best.map(|(index, _)| index).unwrap_or(MAX_CHUNK)
}

fn wav_bytes(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&(SAMPLE_RATE as u32).to_le_bytes());
    out.extend_from_slice(&((SAMPLE_RATE * 2) as u32).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for &sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let value = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((value >> 18) & 63) as usize] as char);
        out.push(TABLE[((value >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((value >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(value & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

struct Reply {
    language: Option<String>,
    text: String,
}

fn normalize_text(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_end_matches("<|im_end|>")
        .trim_end_matches("<|endoftext|>");
    let collapsed = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    clean_punctuation(&collapsed)
}

fn parse_reply(content: &str) -> Reply {
    let raw = content.trim();
    let (prefix, body) = raw
        .split_once("<asr_text>")
        .map(|(before, after)| (Some(before.trim()), after.trim()))
        .unwrap_or((None, raw));
    let mut language = None;
    if let Some(prefix) = prefix {
        let name = prefix
            .strip_prefix("language")
            .map(str::trim)
            .unwrap_or(prefix);
        if !name.is_empty() && !name.eq_ignore_ascii_case("none") {
            language = Some(name.to_string());
        }
    }
    let mut body = body.trim();
    if let Some(rest) = body.strip_prefix("language ") {
        if let Some(after) = rest.strip_prefix("None") {
            body = after.trim_start();
        }
    }
    if body.eq_ignore_ascii_case("language None") {
        body = "";
    }
    Reply {
        language,
        text: normalize_text(body),
    }
}

fn language_name_to_code(name: &str) -> Option<String> {
    let wanted = name.trim();
    language_catalog()
        .into_iter()
        .find(|entry| entry.en.eq_ignore_ascii_case(wanted))
        .map(|entry| translation_code(&entry.code))
}

fn guess_language(text: &str) -> &'static str {
    let (mut kana, mut hangul, mut han) = (false, false, false);
    let (mut cyrillic, mut arabic, mut hebrew, mut thai, mut devanagari) =
        (false, false, false, false, false);
    for c in text.chars() {
        match c as u32 {
            0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F => kana = true,
            0xAC00..=0xD7AF | 0x1100..=0x11FF | 0x3130..=0x318F => hangul = true,
            0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF => han = true,
            0x0400..=0x04FF => cyrillic = true,
            0x0600..=0x06FF | 0x0750..=0x077F => arabic = true,
            0x0590..=0x05FF => hebrew = true,
            0x0E00..=0x0E7F => thai = true,
            0x0900..=0x097F => devanagari = true,
            _ => {}
        }
    }
    if kana {
        "ja"
    } else if hangul {
        "ko"
    } else if han {
        "zh"
    } else if cyrillic {
        "ru"
    } else if arabic {
        "ar"
    } else if hebrew {
        "he"
    } else if thai {
        "th"
    } else if devanagari {
        "hi"
    } else {
        "en"
    }
}

fn count_words(text: &str) -> usize {
    let mut count = 0usize;
    let mut in_word = false;
    for c in text.chars() {
        let code = c as u32;
        let cjk = matches!(code,
            0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF | 0xFF66..=0xFF9F | 0x20000..=0x2FA1F);
        if cjk {
            count += 1;
            in_word = false;
        } else if c.is_alphanumeric() {
            if !in_word {
                count += 1;
                in_word = true;
            }
        } else {
            in_word = false;
        }
    }
    count
}

fn request_chunk(
    server: &mut llama::Server,
    samples: &[f32],
    cancel: &AtomicBool,
) -> Result<Reply> {
    let wav = wav_bytes(samples);
    let audio = base64_encode(&wav);
    let body = json!({
        "messages": [{
            "role": "user",
            "content": [
                {"type": "text", "text": "Transcribe the audio."},
                {"type": "input_audio", "input_audio": {"data": audio, "format": "wav"}}
            ]
        }],
        "temperature": 0,
        "max_tokens": 1024,
        "stream": false
    });
    let reply = server.post("/v1/chat/completions", body, cancel)?;
    let choice = reply
        .pointer("/choices/0")
        .ok_or_else(|| error("missing response"))?;
    if choice["finish_reason"] != "stop" {
        return Err(error("incomplete response"));
    }
    let content = choice
        .pointer("/message/content")
        .and_then(Value::as_str)
        .ok_or_else(|| error("missing response"))?;
    Ok(parse_reply(content))
}

/// Transcribe 16 kHz mono PCM with a local Qwen3-ASR GGUF and its mmproj.
#[allow(clippy::too_many_arguments)]
pub fn transcribe(
    model: &Path,
    mmproj: Option<&Path>,
    device: &str,
    store: &ModelStore,
    mut blocks: impl Iterator<Item = Result<Vec<f32>>>,
    duration_ms: u64,
    options: &TranscribeOptions,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<TranscribeOutcome> {
    check(cancel)?;
    let mmproj_path = match mmproj {
        Some(path) => path.to_path_buf(),
        None => mmproj_for(model)?,
    };
    let started = Instant::now();
    let load_started = Instant::now();
    let mut server = llama::Server::start(
        Config {
            model,
            mmproj: Some(&mmproj_path),
            device,
            context: 8192,
            threads: options.threads.min(64),
            flash_attention: true,
            timeout: Duration::from_secs(600),
            kind: Kind::Asr,
        },
        cancel,
    )?;
    let model_load_ms = load_started.elapsed().as_millis() as u64;

    let auto = matches!(options.language, LanguageMode::Auto);
    let lid = if auto {
        LidEngine::load(store, options.threads.min(4)).ok()
    } else {
        None
    };
    let mut lid_done = false;
    let mut lid_guess: Option<(String, f32)> = None;
    let mut tag_guess: Option<String> = None;
    let mut pending: Vec<f32> = Vec::new();
    let mut offset_samples: u64 = 0;
    let mut segments: Vec<Segment> = Vec::new();
    let mut words = 0usize;
    let mut last_progress = 0f32;

    loop {
        check(cancel)?;
        while pending.len() < MAX_CHUNK {
            match blocks.next() {
                Some(Ok(block)) => pending.extend_from_slice(&block),
                Some(Err(e)) => return Err(e),
                None => break,
            }
            check(cancel)?;
        }
        if pending.is_empty() {
            break;
        }
        let size = if pending.len() > MAX_CHUNK {
            cut(&pending)
        } else {
            pending.len()
        };
        let chunk: Vec<f32> = pending.drain(..size).collect();
        let start_ms = offset_samples / 16;
        offset_samples += size as u64;
        let end_ms = offset_samples / 16;

        if peak(&chunk) >= SILENCE_PEAK {
            if auto && !lid_done {
                if let Some(engine) = lid.as_ref() {
                    let candidates: Vec<String> = engine
                        .languages()
                        .iter()
                        .filter(|code| !matches!(code.as_str(), "other" | "nospeech"))
                        .cloned()
                        .collect();
                    if let Some(guess) = engine.detect(&chunk, &candidates) {
                        lid_guess = Some((translation_code(&guess.language), guess.confidence));
                    }
                }
                lid_done = true;
            }
            let reply = request_chunk(&mut server, &chunk, cancel)?;
            if tag_guess.is_none() {
                if let Some(name) = &reply.language {
                    tag_guess = language_name_to_code(name);
                }
            }
            if !reply.text.is_empty() {
                words += count_words(&reply.text);
                let segment = Segment::new(start_ms, end_ms, reply.text);
                segments.extend(split_segment_into_cues(&segment, &[], 0));
            }
        }
        if duration_ms > 0 {
            let fraction = ((offset_samples / 16) as f32 / duration_ms as f32).min(0.999);
            if fraction >= last_progress + 0.005 {
                last_progress = fraction;
                progress(fraction);
            }
        }
    }
    check(cancel)?;
    if segments.is_empty() {
        return Err(KotobaError::NoSpeech);
    }
    progress(1.0);

    let combined: String = segments.iter().map(|s| s.text.as_str()).collect();
    let (language, detected_language, language_confidence) = match &options.language {
        LanguageMode::Fixed(code) => (base_language(code), None, None),
        LanguageMode::Auto => {
            let (code, confidence) = if let Some(code) = tag_guess {
                (code, Some(0.9))
            } else if let Some((code, confidence)) = lid_guess {
                (code, Some(confidence))
            } else {
                (guess_language(&combined).to_string(), None)
            };
            (code.clone(), Some(code), confidence)
        }
    };
    let processing_ms = started.elapsed().as_millis() as u64;
    let audio_duration_ms = offset_samples / 16;
    let cues = normalize_segments(&segments)
        .into_iter()
        .map(|mut cue| {
            cue.translation = None;
            cue
        })
        .collect();
    Ok(TranscribeOutcome {
        language,
        detected_language,
        language_confidence,
        model_id: format!(
            "llama.cpp/{}",
            model.file_name().unwrap_or_default().to_string_lossy()
        ),
        segments: cues,
        stats: TranscriptionStats {
            audio_duration_ms,
            processing_ms,
            real_time_factor: processing_ms as f32 / audio_duration_ms.max(1) as f32,
            words,
            model_load_ms: Some(model_load_ms),
            translation_ms: None,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_base64_and_wav() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        let wav = wav_bytes(&[0.0, 0.5, -0.5]);
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 16000);
        assert_eq!(u16::from_le_bytes(wav[34..36].try_into().unwrap()), 16);
        assert_eq!(wav.len(), 44 + 6);
    }

    #[test]
    fn chooses_quiet_cut_boundary() {
        let mut samples = vec![0.4f32; MAX_CHUNK + 100];
        let quiet_start = SEARCH_START + 6400;
        samples[quiet_start..quiet_start + 3200].fill(0.0);
        assert_eq!(cut(&samples), quiet_start + 1600);
        assert!(cut(&samples) <= MAX_CHUNK);
    }

    #[test]
    fn parses_qwen_reply_variants() {
        let plain = parse_reply("こんにちは。");
        assert_eq!(plain.language, None);
        assert_eq!(plain.text, "こんにちは。");
        let tagged = parse_reply("language Japanese<asr_text>こんにちは。");
        assert_eq!(tagged.language.as_deref(), Some("Japanese"));
        assert_eq!(tagged.text, "こんにちは。");
        let none = parse_reply("language None<asr_text>");
        assert_eq!(none.language, None);
        assert_eq!(none.text, "");
        assert_eq!(
            parse_reply("line one\n line two <|im_end|>").text,
            "line one line two"
        );
    }

    #[test]
    fn maps_language_names_and_guesses_script() {
        assert_eq!(language_name_to_code("Japanese").as_deref(), Some("ja"));
        assert_eq!(language_name_to_code("French").as_deref(), Some("fr"));
        assert_eq!(
            language_name_to_code("Chinese (Simplified)").as_deref(),
            Some("zh")
        );
        assert_eq!(language_name_to_code("Klingon"), None);
        assert_eq!(guess_language("これは日本語です"), "ja");
        assert_eq!(guess_language("안녕하세요"), "ko");
        assert_eq!(guess_language("你好世界"), "zh");
        assert_eq!(guess_language("Hello world"), "en");
    }

    #[test]
    fn finds_matching_mmproj_sibling() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("Qwen3-ASR-1.7B-Q8_0.gguf");
        std::fs::write(&model, b"GGUFmodel").unwrap();
        let m1 = dir.path().join("mmproj-Qwen3-ASR-0.6B-Q8_0.gguf");
        let m2 = dir.path().join("mmproj-Qwen3-ASR-1.7B-Q8_0.gguf");
        std::fs::write(&m1, b"GGUFmm").unwrap();
        std::fs::write(&m2, b"GGUFmm").unwrap();
        assert_eq!(mmproj_for(&model).unwrap(), m2);
        std::fs::remove_file(&m2).unwrap();
        assert_eq!(mmproj_for(&model).unwrap(), m1);
        std::fs::remove_file(&m1).unwrap();
        assert!(mmproj_for(&model).is_err());
    }
}
