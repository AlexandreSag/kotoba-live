//! Serializable error type returned by Tauri commands.
//!
//! `code` is stable and localized by the front-end; `message` is the English engine
//! description kept for logs and fallbacks; `detail` carries structured context
//! (missing packs, language, …).

use kotoba_core::KotobaError;
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Value>,
}

impl ApiError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            detail: None,
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid_input", message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new("internal", message)
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl std::error::Error for ApiError {}

impl From<KotobaError> for ApiError {
    fn from(err: KotobaError) -> Self {
        let code = err.code().to_string();
        let message = err.to_string();
        let detail = match &err {
            KotobaError::NoTranslationRoute { src, tgt, missing } => {
                let packs: Vec<String> = missing
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| {
                        !s.is_empty()
                            && s != "no model provides this language pair"
                            && s != "no model for this pair"
                    })
                    .collect();
                Some(json!({ "src": src, "tgt": tgt, "missing": packs }))
            }
            KotobaError::ModelNotInstalled(id) => Some(json!({ "packId": id })),
            KotobaError::NoAsrModel(language) => Some(json!({ "language": language })),
            KotobaError::Checksum { file, .. } => Some(json!({ "file": file })),
            _ => None,
        };
        Self {
            code,
            message,
            detail,
        }
    }
}

impl From<std::io::Error> for ApiError {
    fn from(err: std::io::Error) -> Self {
        Self::new("io", err.to_string())
    }
}

impl From<serde_json::Error> for ApiError {
    fn from(err: serde_json::Error) -> Self {
        Self::new("serialization", err.to_string())
    }
}
