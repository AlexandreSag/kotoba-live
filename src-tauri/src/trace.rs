//! Opt-in JSONL trace of the live pipeline, enabled with `KOTOBA_TRACE=<file>`.
//!
//! Each line is a JSON object with `type`, `t` (Unix epoch milliseconds) and type-specific
//! fields. It records snapshots published to the UI, translation job scheduling/completion and
//! once-per-~200 ms audio-position ticks so latency can be measured end to end (speech → model
//! → snapshot) without changing behaviour when disabled.

use serde_json::{json, Value};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

static SINK: OnceLock<Mutex<Option<File>>> = OnceLock::new();

fn sink() -> &'static Mutex<Option<File>> {
    SINK.get_or_init(|| {
        let file = std::env::var("KOTOBA_TRACE")
            .ok()
            .filter(|p| !p.trim().is_empty())
            .and_then(|p| OpenOptions::new().create(true).append(true).open(p).ok());
        Mutex::new(file)
    })
}

/// True when a trace file is open.
pub fn enabled() -> bool {
    sink().lock().map(|g| g.is_some()).unwrap_or(false)
}

/// Unix epoch milliseconds.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Append one trace record. `fields` must serialize to a JSON object; `type` and `t` are added.
pub fn event(kind: &str, mut fields: Value) {
    let Ok(mut guard) = sink().lock() else {
        return;
    };
    let Some(file) = guard.as_mut() else {
        return;
    };
    if let Some(obj) = fields.as_object_mut() {
        obj.insert("type".into(), json!(kind));
        obj.insert("t".into(), json!(now_ms()));
    }
    if serde_json::to_writer(&mut *file, &fields).is_ok() {
        let _ = file.write_all(b"\n");
        let _ = file.flush();
    }
}
