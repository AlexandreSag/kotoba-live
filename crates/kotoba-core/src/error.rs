//! Error types for the Kotoba engine.
//!
//! Every error carries a stable machine-readable code so the desktop UI can show a
//! localized message instead of leaking an English backend sentence to the user.

use std::fmt;

/// Result alias used across `kotoba-core`.
pub type Result<T> = std::result::Result<T, KotobaError>;

/// All recoverable failures of the engine.
#[derive(Debug, thiserror::Error)]
pub enum KotobaError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("FFmpeg is not available: {0}")]
    FfmpegMissing(String),
    #[error("FFmpeg failed: {0}")]
    Ffmpeg(String),
    #[error("no media stream found in {0}")]
    NoMedia(String),
    #[error("model is not installed: {0}")]
    ModelNotInstalled(String),
    #[error("no speech recognition model is installed for language '{0}'")]
    NoAsrModel(String),
    #[error("no translation model available for {src} → {tgt} (missing: {missing})")]
    NoTranslationRoute {
        src: String,
        tgt: String,
        missing: String,
    },
    #[error("download failed: {0}")]
    Download(String),
    #[error("checksum mismatch for {file}: expected {expected}, got {actual}")]
    Checksum {
        file: String,
        expected: String,
        actual: String,
    },
    #[error("operation cancelled")]
    Cancelled,
    #[error("no speech detected")]
    NoSpeech,
    #[error("speech recognition failed: {0}")]
    Asr(String),
    #[error("translation failed: {0}")]
    Translation(String),
    #[error("audio error: {0}")]
    Audio(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("export failed: {0}")]
    Export(String),
}

impl KotobaError {
    /// Stable identifier consumed by the UI's i18n error mapper.
    pub fn code(&self) -> &'static str {
        match self {
            KotobaError::Io(_) => "io",
            KotobaError::Json(_) => "serialization",
            KotobaError::Database(_) => "database",
            KotobaError::FfmpegMissing(_) => "ffmpeg_missing",
            KotobaError::Ffmpeg(_) => "ffmpeg_failed",
            KotobaError::NoMedia(_) => "no_media",
            KotobaError::ModelNotInstalled(_) => "model_not_installed",
            KotobaError::NoAsrModel(_) => "no_asr_model",
            KotobaError::NoTranslationRoute { .. } => "no_translation_route",
            KotobaError::Download(_) => "download_failed",
            KotobaError::Checksum { .. } => "checksum_mismatch",
            KotobaError::Cancelled => "cancelled",
            KotobaError::NoSpeech => "no_speech",
            KotobaError::Asr(_) => "asr_failed",
            KotobaError::Translation(_) => "translation_failed",
            KotobaError::Audio(_) => "audio_failed",
            KotobaError::InvalidInput(_) => "invalid_input",
            KotobaError::NotFound(_) => "not_found",
            KotobaError::Export(_) => "export_failed",
        }
    }
}

impl From<KotobaError> for String {
    fn from(value: KotobaError) -> Self {
        value.to_string()
    }
}

/// Progress phases shared by file transcription, translation and burn-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JobPhase {
    Probing,
    DecodingAudio,
    DetectingLanguage,
    LoadingModel,
    Transcribing,
    Translating,
    Encoding,
    Done,
    Failed,
    Cancelled,
}

impl fmt::Display for JobPhase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self)
    }
}

/// Progress payload emitted by long-running jobs.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobProgress {
    pub job_id: String,
    pub phase: JobPhase,
    /// 0.0..=1.0 for the current phase (or the whole job when `overall` is set).
    pub progress: f32,
    /// 0.0..=1.0 overall estimate when available.
    pub overall: Option<f32>,
    pub message: Option<String>,
    /// Free-form detail, e.g. decoded seconds / total seconds.
    pub detail: Option<String>,
}

impl JobProgress {
    pub fn new(job_id: impl Into<String>, phase: JobPhase, progress: f32) -> Self {
        Self {
            job_id: job_id.into(),
            phase,
            progress: progress.clamp(0.0, 1.0),
            overall: None,
            message: None,
            detail: None,
        }
    }

    pub fn overall(mut self, value: f32) -> Self {
        self.overall = Some(value.clamp(0.0, 1.0));
        self
    }

    pub fn detail(mut self, value: impl Into<String>) -> Self {
        self.detail = Some(value.into());
        self
    }
}
