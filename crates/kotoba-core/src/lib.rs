//! # Kotoba Core
//!
//! Local-first engine powering Kotoba Live:
//!
//! | module | responsibility |
//! |---|---|
//! | [`audio`] | FFmpeg probing, PCM extraction and subtitle burn-in |
//! | [`asr`] | TinyASR speech recognition and tinylid language identification |
//! | [`translate`] | Local ONNX neural machine translation (Marian / M2M100) |
//! | [`models`] | Downloadable model catalog, checksums and installer |
//! | [`formats`] | SRT, WebVTT, TXT, JSON export and ASS generation |
//! | [`history`] | Local SQLite transcript library |
//! | [`settings`] | Persistent preferences and subtitle styling |
//! | [`resampler`] / [`wav`] | Audio plumbing for live capture |
//!
//! Everything works offline once the required model packs have been installed.

pub mod asr;
pub mod audio;
pub mod error;
pub mod formats;
pub mod history;
pub mod languages;
pub mod models;
pub mod resampler;
pub mod settings;
pub mod text;
pub mod translate;
pub mod types;
pub mod wav;

pub use error::{JobPhase, JobProgress, KotobaError, Result};
pub use types::*;

/// Application version reported to the UI and exported documents.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Convert a language code for a Japanese source according to the user's script preference
/// (`kanji` → `ja`, `hiragana` → `ja-Hira`, `katakana` → `ja-Kana`).
pub fn japanese_script_code(script: &str) -> &'static str {
    match script {
        "hiragana" => "ja-Hira",
        "katakana" => "ja-Kana",
        _ => "ja",
    }
}
pub mod gguf;
pub mod glossary;
pub mod llama;
pub mod qwen_asr;
pub mod studio;
pub mod whisper;
