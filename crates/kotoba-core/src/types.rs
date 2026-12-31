//! Domain types shared by the engine, the CLI and the desktop UI.
//!
//! All types are serialized in `camelCase` so the TypeScript front-end can consume
//! them without an adapter layer.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// One recognized word with millisecond timestamps relative to the start of the media.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Word {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
    /// True when this word is written without a space before it (CJK, punctuation, line breaks).
    #[serde(default)]
    pub join: bool,
}

/// A timed subtitle unit. `text` holds the source language, `translation` the target language.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    pub id: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation: Option<String>,
    /// Word-level timing (kept for precision editing and JSON export).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<Word>,
}

impl Segment {
    pub fn new(start_ms: u64, end_ms: u64, text: impl Into<String>) -> Self {
        Self {
            id: new_id(),
            start_ms,
            end_ms: end_ms.max(start_ms),
            text: text.into(),
            translation: None,
            words: Vec::new(),
        }
    }

    pub fn with_words(
        start_ms: u64,
        end_ms: u64,
        text: impl Into<String>,
        words: Vec<Word>,
    ) -> Self {
        Self {
            id: new_id(),
            start_ms,
            end_ms: end_ms.max(start_ms),
            text: text.into(),
            translation: None,
            words,
        }
    }

    /// Peak display text for a content mode.
    pub fn display(&self, mode: ContentMode) -> String {
        match mode {
            ContentMode::Source => self.text.clone(),
            ContentMode::Translation => self.translation.clone().unwrap_or_default(),
            ContentMode::Bilingual => match self.translation.as_deref() {
                Some(t) if !t.trim().is_empty() => format!("{}\n{}", self.text, t),
                _ => self.text.clone(),
            },
        }
    }
}

/// Fresh unique identifier (UUID v4).
pub fn new_id() -> String {
    Uuid::new_v4().to_string()
}

/// Where a transcript came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SourceKind {
    #[default]
    File,
    Live,
}

/// Technical description of an imported media file.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub path: String,
    pub file_name: String,
    pub format: String,
    pub duration_ms: u64,
    pub size_bytes: u64,
    pub has_video: bool,
    pub video_codec: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub audio_codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
    pub bit_rate: Option<u64>,
    pub title: Option<String>,
}

impl MediaInfo {
    pub fn is_video(&self) -> bool {
        self.has_video
    }
}

/// Measured performance of a transcription run — shown in the editor and exported to JSON.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionStats {
    /// Duration of the decoded audio in milliseconds.
    pub audio_duration_ms: u64,
    /// Wall-clock time spent transcribing (including model load when measured by the caller).
    pub processing_ms: u64,
    /// `processing_ms / audio_duration_ms` — lower is faster; 0.1 means 10× real time.
    pub real_time_factor: f32,
    pub words: usize,
    pub model_load_ms: Option<u64>,
    pub translation_ms: Option<u64>,
}

/// Complete transcript document, persisted in history and exported as JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transcript {
    pub id: String,
    pub title: String,
    pub source_kind: SourceKind,
    pub media_path: Option<String>,
    pub media: Option<MediaInfo>,
    /// Exact speech-recognition language code used (e.g. `fr`, `ja`, `ja-Hira`, `zh-Hans`).
    pub language: String,
    /// Raw language identified by tinylid before applying script preferences.
    pub detected_language: Option<String>,
    pub language_confidence: Option<f32>,
    /// Target translation language, when translation was requested.
    pub target_language: Option<String>,
    pub translated: bool,
    pub bilingual: bool,
    pub segments: Vec<Segment>,
    /// ASR pack id, e.g. `asr-fr-de`.
    pub model_id: Option<String>,
    /// Translation pack ids used (one for direct, two for pivot through English).
    pub translation_models: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
    pub duration_ms: u64,
    pub stats: Option<TranscriptionStats>,
}

impl Transcript {
    pub fn new(
        title: impl Into<String>,
        source_kind: SourceKind,
        language: impl Into<String>,
    ) -> Self {
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        Self {
            id: new_id(),
            title: title.into(),
            source_kind,
            media_path: None,
            media: None,
            language: language.into(),
            detected_language: None,
            language_confidence: None,
            target_language: None,
            translated: false,
            bilingual: false,
            segments: Vec::new(),
            model_id: None,
            translation_models: Vec::new(),
            created_at: now.clone(),
            updated_at: now,
            duration_ms: 0,
            stats: None,
        }
    }

    pub fn touch(&mut self) {
        self.updated_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    }

    /// Plain UTF-8 text of the chosen content mode.
    pub fn plain_text(&self, mode: ContentMode) -> String {
        self.segments
            .iter()
            .map(|s| s.display(mode))
            .filter(|s| !s.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn word_count(&self) -> usize {
        self.segments
            .iter()
            .map(|s| s.words.len().max(s.text.split_whitespace().count()))
            .sum()
    }
}

/// Lightweight history row used by the library page.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub id: String,
    pub title: String,
    pub source_kind: SourceKind,
    pub language: String,
    pub target_language: Option<String>,
    pub translated: bool,
    pub bilingual: bool,
    pub duration_ms: u64,
    pub segment_count: usize,
    pub created_at: String,
    pub updated_at: String,
    pub media_path: Option<String>,
    pub has_media: bool,
}

/// Summary returned by `history_stats`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct HistoryStats {
    pub total: usize,
    pub total_duration_ms: u64,
    pub live_sessions: usize,
    pub file_transcripts: usize,
}

/// Live capture source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AudioSourceKind {
    #[default]
    Microphone,
    System,
}

/// Lifecycle of the live transcription engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LiveStatus {
    Idle,
    Starting,
    DetectingLanguage,
    Listening,
    Stopping,
    Error,
}

/// An input device exposed to the UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub kind: AudioSourceKind,
}

/// Snapshot of the live session broadcast to the UI and the overlay.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSnapshot {
    pub status: LiveStatus,
    pub source: AudioSourceKind,
    pub session_id: Option<String>,
    /// Script-resolved ASR code in use (e.g. `ja-Hira`).
    pub language: Option<String>,
    pub detected_language: Option<String>,
    pub language_confidence: Option<f32>,
    pub target_language: Option<String>,
    pub translated: bool,
    pub bilingual: bool,
    /// Finalized segments, each with its translation when available.
    pub segments: Vec<Segment>,
    /// Open sentence text, not final yet.
    pub partial_text: String,
    /// Best-effort translation of the open sentence.
    pub partial_translation: Option<String>,
    /// Epoch milliseconds when the session started (Unix time).
    pub started_at_ms: Option<u64>,
    pub elapsed_ms: u64,
    pub audio_seconds: f32,
    pub level: f32,
    pub model_loading: bool,
    pub pending_translations: u32,
    /// Warning when translation is unavailable or failed during the session.
    pub translation_error: Option<String>,
    pub rtf: Option<f32>,
    pub latency_ms: Option<u32>,
    pub error: Option<String>,
}

impl Default for LiveSnapshot {
    fn default() -> Self {
        Self {
            status: LiveStatus::Idle,
            source: AudioSourceKind::Microphone,
            session_id: None,
            language: None,
            detected_language: None,
            language_confidence: None,
            target_language: None,
            translated: false,
            bilingual: false,
            segments: Vec::new(),
            partial_text: String::new(),
            partial_translation: None,
            started_at_ms: None,
            elapsed_ms: 0,
            audio_seconds: 0.0,
            level: 0.0,
            model_loading: false,
            pending_translations: 0,
            translation_error: None,
            rtf: None,
            latency_ms: None,
            error: None,
        }
    }
}

/// Which text layers are exported or burned in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum ContentMode {
    #[default]
    Bilingual,
    Source,
    Translation,
}

/// Output subtitle/document formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Srt,
    Vtt,
    Txt,
    Json,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Srt => "srt",
            ExportFormat::Vtt => "vtt",
            ExportFormat::Txt => "txt",
            ExportFormat::Json => "json",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            ExportFormat::Srt => "application/x-subrip",
            ExportFormat::Vtt => "text/vtt",
            ExportFormat::Txt => "text/plain",
            ExportFormat::Json => "application/json",
        }
    }
}

/// Container formats supported by the burn-in encoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoContainer {
    Mp4,
    Mkv,
    Webm,
    Mov,
}

impl VideoContainer {
    pub fn extension(self) -> &'static str {
        match self {
            VideoContainer::Mp4 => "mp4",
            VideoContainer::Mkv => "mkv",
            VideoContainer::Webm => "webm",
            VideoContainer::Mov => "mov",
        }
    }

    pub fn from_extension(path: &str) -> Self {
        match std::path::Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("mp4")
            .to_ascii_lowercase()
            .as_str()
        {
            "mkv" => VideoContainer::Mkv,
            "webm" => VideoContainer::Webm,
            "mov" => VideoContainer::Mov,
            _ => VideoContainer::Mp4,
        }
    }
}
