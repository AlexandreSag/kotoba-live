//! Long-running file jobs: transcription + translation and subtitle burn-in.
//! Every job publishes `job://progress` events and can be cancelled by its `job_id`.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use kotoba_core::asr::{transcribe_blocks, LanguageMode, TranscribeOptions};
use kotoba_core::audio::{BurnOptions, Ffmpeg};
use kotoba_core::languages::{asr_code, base_language, translation_code};
use kotoba_core::settings::SubtitleStyle;
use kotoba_core::types::{
    ContentMode, Segment, SourceKind, Transcript, TranscriptionStats, VideoContainer,
};
use kotoba_core::KotobaError;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::error::ApiError;
use crate::state::AppState;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscribeFileRequest {
    pub job_id: String,
    pub path: String,
    /// `auto` or a TinyASR language code (e.g. `fr`, `ja-Hira`).
    pub language: String,
    /// `none` or a translation language code.
    #[serde(default = "default_none")]
    pub target_language: String,
    #[serde(default = "default_true")]
    pub bilingual: bool,
    #[serde(default = "default_beam")]
    pub beam: u32,
    #[serde(default)]
    pub threads: u32,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub context_phrases: Vec<String>,
    #[serde(default)]
    pub studio_model: Option<String>,
    #[serde(default)]
    pub whisper_model: Option<String>,
    #[serde(default)]
    pub qwen_model: Option<String>,
    #[serde(default)]
    pub qwen_mmproj: Option<String>,
    #[serde(default = "default_true")]
    pub save_history: bool,
}

fn default_none() -> String {
    "none".into()
}
fn default_true() -> bool {
    true
}
fn default_beam() -> u32 {
    4
}

fn emit_progress(
    app: &AppHandle,
    job_id: &str,
    phase: kotoba_core::JobPhase,
    progress: f32,
    overall: f32,
    detail: Option<String>,
) {
    let payload = kotoba_core::JobProgress {
        job_id: job_id.to_string(),
        phase,
        progress: progress.clamp(0.0, 1.0),
        overall: Some(overall.clamp(0.0, 1.0)),
        message: None,
        detail,
    };
    let _ = app.emit("job://progress", payload);
}

pub fn run_file_job(
    app: &AppHandle,
    state: &AppState,
    request: TranscribeFileRequest,
    cancel: Arc<AtomicBool>,
) -> Result<Transcript, ApiError> {
    let job_id = request.job_id.clone();
    // Closure-style wrapper so errors are reported to the UI before returning.
    let result = run_file_job_inner(app, state, &request, &cancel);
    match result {
        Ok(t) => Ok(t),
        Err(e) => {
            let phase = if cancel.load(Ordering::Relaxed) {
                kotoba_core::JobPhase::Cancelled
            } else {
                kotoba_core::JobPhase::Failed
            };
            emit_progress(app, &job_id, phase, 0.0, 0.0, Some(e.message.clone()));
            Err(e)
        }
    }
}

fn run_file_job_inner(
    app: &AppHandle,
    state: &AppState,
    request: &TranscribeFileRequest,
    cancel: &Arc<AtomicBool>,
) -> Result<Transcript, ApiError> {
    let job_id = &request.job_id;
    let ff: Ffmpeg = state.ffmpeg().map_err(ApiError::from)?;
    let path = Path::new(&request.path);
    if !path.is_file() {
        return Err(ApiError::new(
            "not_found",
            format!("file not found: {}", request.path),
        ));
    }
    emit_progress(app, job_id, kotoba_core::JobPhase::Probing, 1.0, 0.02, None);
    let media = ff.probe(path).map_err(ApiError::from)?;
    if media.audio_codec.is_none() {
        return Err(
            KotobaError::NoMedia(format!("{} has no audio stream", media.file_name)).into(),
        );
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(KotobaError::Cancelled.into());
    }

    // Decode audio to 16 kHz mono.
    emit_progress(
        app,
        job_id,
        kotoba_core::JobPhase::DecodingAudio,
        0.0,
        0.05,
        Some(media.file_name.clone()),
    );
    let blocks = ff.pcm_blocks(path).map_err(ApiError::from)?;
    // Resolve the language mode, applying the Japanese script preference to plain
    // `ja` for TinyASR only. Qwen3-ASR always returns standard orthography.
    let mut mode = LanguageMode::parse(&request.language);
    if let LanguageMode::Fixed(code) = &mode {
        let normalized = asr_code(code);
        if request.qwen_model.is_some() {
            mode = LanguageMode::Fixed(base_language(&normalized));
        } else if base_language(&normalized) == "ja" && !normalized.contains('-') {
            mode = LanguageMode::Fixed(
                state
                    .settings()
                    .subtitle_style
                    .japanese_asr_code()
                    .to_string(),
            );
        } else {
            mode = LanguageMode::Fixed(normalized);
        }
    }
    let auto = matches!(mode, LanguageMode::Auto);
    if auto {
        emit_progress(
            app,
            job_id,
            kotoba_core::JobPhase::DetectingLanguage,
            0.0,
            0.24,
            None,
        );
    } else {
        emit_progress(
            app,
            job_id,
            kotoba_core::JobPhase::LoadingModel,
            0.0,
            0.25,
            None,
        );
    }
    let options = TranscribeOptions {
        language: mode,
        beam: request.beam.clamp(1, 8),
        threads: request.threads.min(64),
        context_phrases: if request.studio_model.is_some() {
            kotoba_core::studio::hotwords(&request.context_phrases)
        } else {
            request.context_phrases.clone()
        },
    };
    let mut last_report = 0f32;
    let mut report = |frac: f32| {
        if frac >= last_report + 0.01 || frac >= 1.0 {
            last_report = frac;
            emit_progress(
                app,
                job_id,
                kotoba_core::JobPhase::Transcribing,
                frac,
                0.27 + 0.45 * frac,
                None,
            );
        }
    };
    let outcome = if let Some(model) = &request.whisper_model {
        kotoba_core::whisper::transcribe(
            Path::new(model),
            &state.settings().translation.device,
            blocks,
            media.duration_ms,
            &options,
            cancel.as_ref(),
            &mut report,
        )
    } else if let Some(model) = &request.qwen_model {
        kotoba_core::qwen_asr::transcribe(
            Path::new(model),
            request.qwen_mmproj.as_deref().map(Path::new),
            &state.settings().translation.device,
            &state.inner.store,
            blocks,
            media.duration_ms,
            &options,
            cancel.as_ref(),
            &mut report,
        )
    } else {
        transcribe_blocks(
            &state.inner.store,
            blocks,
            media.duration_ms,
            &options,
            cancel.as_ref(),
            &mut report,
        )
    }
    .map_err(ApiError::from)?;

    // Build the transcript document.
    let default_title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Transcription")
        .to_string();
    let mut transcript = Transcript::new(
        request
            .title
            .clone()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or(default_title),
        SourceKind::File,
        outcome.language.clone(),
    );
    transcript.media_path = Some(media.path.clone());
    transcript.duration_ms = media.duration_ms.max(outcome.stats.audio_duration_ms);
    transcript.media = Some(media);
    transcript.detected_language = outcome.detected_language.clone();
    transcript.language_confidence = outcome.language_confidence;
    transcript.model_id = Some(outcome.model_id.clone());
    transcript.segments = outcome.segments;
    transcript.stats = Some(outcome.stats);

    // Translation (optional).
    let target_in = request.target_language.trim();
    let target = if target_in.is_empty() || target_in.eq_ignore_ascii_case("none") {
        None
    } else {
        Some(translation_code(target_in))
    };
    let src_code = translation_code(&transcript.language);
    if let Some(t) = target.as_ref().filter(|t| **t != src_code) {
        emit_progress(
            app,
            job_id,
            kotoba_core::JobPhase::Translating,
            0.0,
            0.74,
            None,
        );
        let started = Instant::now();
        let progress = |done: usize, total: usize| {
            let frac = done as f32 / total.max(1) as f32;
            emit_progress(
                app,
                job_id,
                kotoba_core::JobPhase::Translating,
                frac,
                0.74 + 0.2 * frac,
                Some(format!("{done}/{total}")),
            );
        };
        let used = if let Some(model) = &request.studio_model {
            kotoba_core::studio::Studio {
                model: Path::new(model),
                device: &state.settings().translation.device,
                terms: &request.context_phrases,
            }
            .translate(
                &mut transcript.segments,
                &transcript.language,
                t,
                cancel.as_ref(),
                progress,
            )
        } else {
            let engine = state.translator();
            engine
                .check_route(&transcript.language, t)
                .map_err(ApiError::from)?;
            engine.translate_segments(
                &mut transcript.segments,
                &transcript.language,
                t,
                Some(cancel.as_ref()),
                progress,
            )
        }
        .map_err(ApiError::from)?;
        transcript.target_language = Some(t.clone());
        transcript.translated = transcript.segments.iter().any(|s| s.translation.is_some());
        transcript.bilingual = request.bilingual && transcript.translated;
        transcript.translation_models = used;
        if let Some(stats) = transcript.stats.as_mut() {
            stats.translation_ms = Some(started.elapsed().as_millis() as u64);
        }
    }

    if cancel.load(Ordering::Relaxed) {
        return Err(KotobaError::Cancelled.into());
    }
    if request.save_history {
        state
            .inner
            .history
            .save(&transcript)
            .map_err(ApiError::from)?;
    }
    emit_progress(
        app,
        job_id,
        kotoba_core::JobPhase::Done,
        1.0,
        1.0,
        Some(format!("{} segments", transcript.segments.len())),
    );
    Ok(transcript)
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BurnRequest {
    pub job_id: String,
    pub input_path: String,
    pub output_path: String,
    pub transcript: Transcript,
    #[serde(default)]
    pub style: Option<SubtitleStyle>,
    #[serde(default)]
    pub content_mode: ContentMode,
    #[serde(default = "default_crf")]
    pub crf: u8,
    #[serde(default = "default_preset")]
    pub preset: String,
    #[serde(default)]
    pub hardware_encoder: Option<String>,
    #[serde(default)]
    pub bilingual: Option<bool>,
}

fn default_crf() -> u8 {
    20
}
fn default_preset() -> String {
    "medium".into()
}

pub fn run_burn_job(
    app: &AppHandle,
    state: &AppState,
    request: BurnRequest,
    cancel: Arc<AtomicBool>,
) -> Result<String, ApiError> {
    let job_id = request.job_id.clone();
    let result = (|| -> Result<String, ApiError> {
        let ff = state.ffmpeg().map_err(ApiError::from)?;
        let input = Path::new(&request.input_path);
        let output = Path::new(&request.output_path);
        if !input.is_file() {
            return Err(ApiError::new(
                "not_found",
                format!("input video not found: {}", request.input_path),
            ));
        }
        let media = ff.probe(input).map_err(ApiError::from)?;
        if !media.has_video {
            return Err(ApiError::invalid(
                "the selected file has no video stream to burn subtitles into",
            ));
        }
        if input == output {
            return Err(ApiError::invalid(
                "output path must differ from the input video",
            ));
        }
        let style = request
            .style
            .clone()
            .unwrap_or_else(|| state.settings().subtitle_style);
        let mode = match request.content_mode {
            ContentMode::Bilingual if request.bilingual == Some(false) => ContentMode::Source,
            other => other,
        };
        let options = BurnOptions {
            container: VideoContainer::from_extension(&request.output_path),
            crf: request.crf.clamp(12, 34),
            preset: request.preset.clone(),
            content_mode: mode,
            hardware_encoder: request.hardware_encoder.clone(),
        };
        emit_progress(
            app,
            &job_id,
            kotoba_core::JobPhase::Encoding,
            0.0,
            0.0,
            None,
        );
        let mut last = 0f32;
        let out = ff
            .burn_subtitles(
                input,
                output,
                &request.transcript,
                &style,
                &options,
                Some(cancel),
                |p| {
                    if p >= last + 0.005 || p >= 1.0 {
                        last = p;
                        emit_progress(app, &job_id, kotoba_core::JobPhase::Encoding, p, p, None);
                    }
                },
            )
            .map_err(ApiError::from)?;
        emit_progress(
            app,
            &job_id,
            kotoba_core::JobPhase::Done,
            1.0,
            1.0,
            Some(out.to_string_lossy().to_string()),
        );
        Ok(out.to_string_lossy().to_string())
    })();
    if let Err(e) = &result {
        let phase = if cancel_flag(&e.code) {
            kotoba_core::JobPhase::Cancelled
        } else {
            kotoba_core::JobPhase::Failed
        };
        emit_progress(app, &job_id, phase, 0.0, 0.0, Some(e.message.clone()));
    }
    result
}

fn cancel_flag(code: &str) -> bool {
    code == "cancelled"
}

/// Utility for tests: an empty transcript with a stable id.
#[allow(dead_code)]
pub fn empty_transcript(title: &str, language: &str) -> Transcript {
    let mut t = Transcript::new(title, SourceKind::File, language);
    t.segments = Vec::<Segment>::new();
    t.stats = Some(TranscriptionStats::default());
    t
}
