//! Real-time transcription worker.
//!
//! Pipeline: `capture` (CPAL / test feeder) → 16 kHz mono → TinyASR streaming session
//! (with tinylid auto-detection when language = auto) → optional local translation on a
//! dedicated thread → snapshots emitted to the main UI and the transparent overlay.
//! The session audio is written to a WAV file so the finished transcript can be replayed
//! and edited in the editor.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use kotoba_core::asr::{AsrRuntime, LidEngine};
use kotoba_core::languages::{asr_code, base_language, translation_code};
use kotoba_core::models::ModelStore;
use kotoba_core::settings::LiveSettings;
use kotoba_core::text::{
    join_partial, partial_cue, split_segment_into_cues_scaled, subtitle_char_limit_scaled,
    words_to_segments,
};
use kotoba_core::translate::{TranslationEngine, TranslationProfile};
use kotoba_core::types::{
    AudioSourceKind, ContentMode, LiveSnapshot, LiveStatus, MediaInfo, Segment, SourceKind,
    Transcript, TranscriptionStats,
};
use kotoba_core::wav::WavWriter;
use kotoba_core::{KotobaError, Result as KResult};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::capture::{self, CaptureHandle, CaptureMsg};
use crate::error::ApiError;
use crate::state::AppState;
use crate::trace;
use crate::windows;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveStartRequest {
    pub source: String,
    #[serde(default)]
    pub device: Option<String>,
    pub language: String,
    #[serde(default = "default_target")]
    pub target_language: String,
    #[serde(default = "default_true")]
    pub bilingual: bool,
    #[serde(default = "default_true")]
    pub partial_translation: bool,
    #[serde(default)]
    pub beam: Option<u32>,
    #[serde(default)]
    pub threads: Option<u32>,
}

fn default_target() -> String {
    "none".into()
}
fn default_true() -> bool {
    true
}

impl LiveStartRequest {
    pub fn from_settings(s: &LiveSettings) -> Self {
        Self {
            source: s.source.clone(),
            device: s.input_device.clone(),
            language: s.language.clone(),
            target_language: s.target_language.clone(),
            bilingual: s.bilingual,
            partial_translation: s.partial_translation,
            beam: Some(s.beam),
            threads: Some(s.threads),
        }
    }
}

struct LiveRequest {
    source: AudioSourceKind,
    device: Option<String>,
    language: String,
    auto: bool,
    target: Option<String>,
    bilingual: bool,
    partial_translation: bool,
    beam: u32,
    threads: u32,
}

/// Shared counters between the live worker and the translation thread.
struct TransShared {
    partial_seq: u64,
    pending_commits: u32,
    translation_error: Option<String>,
}

struct CommitJob {
    seg_id: String,
    text: String,
    enqueued_ms: u64,
}

struct PartialJob {
    seq: u64,
    text: String,
    enqueued_ms: u64,
    /// Earliest wall-clock time (epoch ms) the translator should run this job:
    /// the quality profile lets the cue settle before translating it.
    not_before_ms: u64,
}

/// Translation work queue. Commits are translated in order and never dropped; partial
/// translations use a single latest-wins slot, so stale intermediate texts are discarded
/// instead of piling up behind the engine.
#[derive(Default)]
struct TransQueue {
    commits: VecDeque<CommitJob>,
    partial: Option<PartialJob>,
    closed: bool,
}

#[derive(Clone)]
struct TransCtx {
    queue: Arc<(Mutex<TransQueue>, Condvar)>,
    shared: Arc<Mutex<TransShared>>,
    partial_debounce_ms: u64,
}

impl TransCtx {
    fn new(translation_error: Option<String>, partial_debounce_ms: u64) -> Self {
        Self {
            queue: Arc::new((Mutex::new(TransQueue::default()), Condvar::new())),
            shared: Arc::new(Mutex::new(TransShared {
                partial_seq: 0,
                pending_commits: 0,
                translation_error,
            })),
            partial_debounce_ms,
        }
    }

    fn push_commit(&self, seg_id: String, text: String) {
        let (lock, cv) = &*self.queue;
        let mut q = lock.lock().unwrap_or_else(|p| p.into_inner());
        if q.closed {
            return;
        }
        // The transcript owns the source. Backfill excess jobs at finalization
        // instead of retaining a second unbounded copy when inference stalls.
        if q.commits.len() >= 64 {
            return;
        }
        q.partial = None;
        q.commits.push_back(CommitJob {
            seg_id,
            text,
            enqueued_ms: trace::now_ms(),
        });
        if let Ok(mut s) = self.shared.lock() {
            s.pending_commits = s.pending_commits.saturating_add(1);
        }
        cv.notify_all();
    }

    fn push_partial(&self, seq: u64, text: String) {
        let (lock, cv) = &*self.queue;
        let mut q = lock.lock().unwrap_or_else(|p| p.into_inner());
        if q.closed {
            return;
        }
        let now = trace::now_ms();
        q.partial = Some(PartialJob {
            seq,
            text,
            enqueued_ms: now,
            not_before_ms: now.saturating_add(self.partial_debounce_ms),
        });
        cv.notify_all();
    }

    fn discard_replaced(&self) {
        let (lock, _) = &*self.queue;
        let mut q = lock.lock().unwrap_or_else(|p| p.into_inner());
        if let Ok(mut s) = self.shared.lock() {
            s.pending_commits = s.pending_commits.saturating_sub(q.commits.len() as u32);
        }
        q.commits.clear();
        q.partial = None;
    }

    fn close(&self) {
        let (lock, cv) = &*self.queue;
        let mut q = lock.lock().unwrap_or_else(|p| p.into_inner());
        q.partial = None;
        q.closed = true;
        cv.notify_all();
    }

    fn next_job(&self) -> Option<TransJob> {
        let (lock, cv) = &*self.queue;
        let mut q = lock.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            if let Some(job) = q.commits.pop_front() {
                return Some(TransJob::Commit(job));
            }
            if let Some(job) = q.partial.take() {
                let now = trace::now_ms();
                if now >= job.not_before_ms {
                    return Some(TransJob::Partial(job));
                }
                let wait = Duration::from_millis((job.not_before_ms - now).min(50));
                q.partial = Some(job);
                let (guard, _) = cv.wait_timeout(q, wait).unwrap_or_else(|p| p.into_inner());
                q = guard;
                continue;
            }
            if q.closed {
                return None;
            }
            q = cv.wait(q).unwrap_or_else(|p| p.into_inner());
        }
    }

    /// True when a commit is queued or a newer partial has arrived since `seq`: the partial
    /// job in hand is already obsolete and can be skipped without running the model.
    fn partial_is_stale(&self, seq: u64) -> bool {
        let stale_seq = self
            .shared
            .lock()
            .map(|s| s.partial_seq != seq)
            .unwrap_or(false);
        if stale_seq {
            return true;
        }
        let (lock, _) = &*self.queue;
        let q = lock.lock().unwrap_or_else(|p| p.into_inner());
        !q.commits.is_empty() || q.partial.as_ref().is_some_and(|p| p.seq != seq)
    }

    fn error(&self) -> Option<String> {
        self.shared
            .lock()
            .ok()
            .and_then(|s| s.translation_error.clone())
    }

    fn set_error(&self, message: String) {
        if let Ok(mut s) = self.shared.lock() {
            s.translation_error = Some(message);
        }
    }
}

enum TransJob {
    Commit(CommitJob),
    Partial(PartialJob),
}

/// Translation thread: commits first (in order), latest partial otherwise. Results are
/// applied to the live snapshot directly from this thread, so the UI never waits for the
/// recognition loop to poll them.
fn spawn_translator(
    app: AppHandle,
    state: AppState,
    engine: Arc<TranslationEngine>,
    src: String,
    tgt: String,
    ctx: TransCtx,
) -> Option<thread::JoinHandle<()>> {
    thread::Builder::new()
        .name("kotoba-live-translator".into())
        .spawn(move || {
            while let Some(job) = ctx.next_job() {
                let started_ms = trace::now_ms();
                let started_instant = Instant::now();
                match job {
                    TransJob::Commit(job) => {
                        let wait_ms = started_ms.saturating_sub(job.enqueued_ms);
                        if trace::enabled() {
                            trace::event(
                                "trans_start",
                                serde_json::json!({
                                    "kind": "commit",
                                    "key": job.seg_id,
                                    "text": job.text,
                                    "waitMs": wait_ms,
                                }),
                            );
                        }
                        let result = engine
                            .translate(&job.text, &src, &tgt)
                            .map(|o| o.text)
                            .map_err(ApiError::from);
                        if trace::enabled() {
                            let mut ev = serde_json::json!({
                                "kind": "commit",
                                "key": job.seg_id,
                                "text": job.text,
                                "waitMs": wait_ms,
                                "inferenceMs": started_instant.elapsed().as_millis() as u64,
                                "ok": result.is_ok(),
                            });
                            match &result {
                                Ok(o) => ev["output"] = serde_json::json!(o),
                                Err(e) => ev["error"] = serde_json::json!(e.message),
                            }
                            trace::event("trans_done", ev);
                        }
                        let e2e_ms = trace::now_ms().saturating_sub(job.enqueued_ms);
                        if let Ok(mut s) = ctx.shared.lock() {
                            s.pending_commits = s.pending_commits.saturating_sub(1);
                        }
                        match result {
                            Ok(text) => {
                                let mut found = false;
                                let output = text.clone();
                                publish(&app, &state, |snap| {
                                    if let Some(seg) =
                                        snap.segments.iter_mut().find(|s| s.id == job.seg_id)
                                    {
                                        seg.translation = Some(text);
                                        snap.pending_translations =
                                            snap.pending_translations.saturating_sub(1);
                                        found = true;
                                    }
                                });
                                if trace::enabled() {
                                    trace::event(
                                        "trans_applied",
                                        serde_json::json!({
                                            "kind": "commit",
                                            "key": job.seg_id,
                                            "applied": found,
                                            "output": output,
                                            "e2eMs": e2e_ms,
                                        }),
                                    );
                                }
                            }
                            Err(err) => {
                                let message = err.message.clone();
                                ctx.set_error(message.clone());
                                publish(&app, &state, |snap| {
                                    snap.pending_translations =
                                        snap.pending_translations.saturating_sub(1);
                                    snap.translation_error = Some(message);
                                });
                                if trace::enabled() {
                                    trace::event(
                                        "trans_applied",
                                        serde_json::json!({
                                            "kind": "commit",
                                            "key": job.seg_id,
                                            "applied": false,
                                            "error": err.message,
                                            "e2eMs": e2e_ms,
                                        }),
                                    );
                                }
                            }
                        }
                    }
                    TransJob::Partial(job) => {
                        let wait_ms = started_ms.saturating_sub(job.enqueued_ms);
                        let trace_skip = |reason: &str| {
                            if trace::enabled() {
                                trace::event(
                                    "trans_applied",
                                    serde_json::json!({
                                        "kind": "partial",
                                        "key": job.seq,
                                        "applied": false,
                                        "reason": reason,
                                        "e2eMs": trace::now_ms().saturating_sub(job.enqueued_ms),
                                    }),
                                );
                            }
                        };
                        if ctx.partial_is_stale(job.seq) {
                            trace_skip("stale_seq");
                            continue;
                        }
                        if trace::enabled() {
                            trace::event(
                                "trans_start",
                                serde_json::json!({
                                    "kind": "partial",
                                    "key": job.seq,
                                    "text": job.text,
                                    "waitMs": wait_ms,
                                }),
                            );
                        }
                        let result = engine
                            .translate(&job.text, &src, &tgt)
                            .map(|o| o.text)
                            .map_err(ApiError::from);
                        if trace::enabled() {
                            let mut ev = serde_json::json!({
                                "kind": "partial",
                                "key": job.seq,
                                "text": job.text,
                                "waitMs": wait_ms,
                                "inferenceMs": started_instant.elapsed().as_millis() as u64,
                                "ok": result.is_ok(),
                            });
                            match &result {
                                Ok(o) => ev["output"] = serde_json::json!(o),
                                Err(e) => ev["error"] = serde_json::json!(e.message),
                            }
                            trace::event("trans_done", ev);
                        }
                        let e2e_ms = trace::now_ms().saturating_sub(job.enqueued_ms);
                        let current_seq = ctx.shared.lock().map(|s| s.partial_seq).unwrap_or(0);
                        if job.seq != current_seq {
                            trace_skip("stale_seq");
                            continue;
                        }
                        if state
                            .inner
                            .live
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .snapshot
                            .partial_text
                            .trim()
                            != job.text
                        {
                            trace_skip("text_changed");
                            continue;
                        }
                        match result {
                            Ok(translated) => {
                                let output = translated.clone();
                                let mut applied = false;
                                publish(&app, &state, |snap| {
                                    if snap.partial_text.trim() == job.text {
                                        applied = true;
                                        snap.partial_translation = Some(translated);
                                    }
                                });
                                if !applied {
                                    trace_skip("text_changed");
                                    continue;
                                }
                                if trace::enabled() {
                                    trace::event(
                                        "trans_applied",
                                        serde_json::json!({
                                            "kind": "partial",
                                            "key": job.seq,
                                            "applied": true,
                                            "reason": "ok",
                                            "e2eMs": e2e_ms,
                                        }),
                                    );
                                    trace::event(
                                        "trans_displayed",
                                        serde_json::json!({
                                            "kind": "partial",
                                            "key": job.seq,
                                            "output": output,
                                            "e2eMs": e2e_ms,
                                        }),
                                    );
                                }
                            }
                            Err(err) => {
                                let message = err.message.clone();
                                ctx.set_error(message.clone());
                                publish(&app, &state, |snap| {
                                    snap.translation_error = Some(message);
                                });
                                if trace::enabled() {
                                    trace::event(
                                        "trans_applied",
                                        serde_json::json!({
                                            "kind": "partial",
                                            "key": job.seq,
                                            "applied": false,
                                            "reason": "error",
                                            "error": err.message,
                                            "e2eMs": e2e_ms,
                                        }),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        })
        .ok()
}

fn publish(app: &AppHandle, state: &AppState, f: impl FnOnce(&mut LiveSnapshot)) -> LiveSnapshot {
    let snap = {
        let mut live = match state.inner.live.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        f(&mut live.snapshot);
        live.snapshot.clone()
    };
    let _ = app.emit("live://snapshot", &snap);
    if trace::enabled() {
        let segments: Vec<serde_json::Value> = snap
            .segments
            .iter()
            .map(|s| {
                serde_json::json!({
                    "id": s.id,
                    "startMs": s.start_ms,
                    "endMs": s.end_ms,
                    "text": s.text,
                    "translation": s.translation,
                })
            })
            .collect();
        trace::event(
            "snapshot",
            serde_json::json!({
                "status": format!("{:?}", snap.status),
                "audioSeconds": snap.audio_seconds,
                "elapsedMs": snap.elapsed_ms,
                "partialText": snap.partial_text,
                "partialTranslation": snap.partial_translation,
                "pendingTranslations": snap.pending_translations,
                "segments": segments,
                "translationError": snap.translation_error,
                "error": snap.error,
            }),
        );
    }
    snap
}

fn trace_words(words: &[tinyasr::Word]) -> Vec<serde_json::Value> {
    words
        .iter()
        .map(|w| {
            serde_json::json!({
                "text": w.text,
                "startMs": (w.start * 1000.0).round() as i64,
                "endMs": (w.end * 1000.0).round() as i64,
                "join": w.join,
            })
        })
        .collect()
}

/// Recognition event context shared between the feed loop and the final flush.
struct EvState<'a> {
    app: &'a AppHandle,
    state: &'a AppState,
    trans: Option<TransCtx>,
    do_translate: bool,
    partial_enabled: bool,
    partial_seq: u64,
    partial_cue_start: Option<usize>,
    last_partial_sent: String,
    /// Normalized (letters/digits) text of the last open sentence seen, used to align
    /// partial-update time anchors across re-decodes and commits.
    partial_norm: String,
    /// `(normalized chars, stream time ms)` pairs recorded from partial updates; used to
    /// time the cues a long committed sentence is split into.
    anchors: Vec<(usize, u64)>,
    translation_error: Option<String>,
    /// Translation profile: scales the cue length limit and the shortest partial cue.
    cue_scale: f32,
    min_partial_chars: usize,
}

impl EvState<'_> {
    fn translation_ok(&self) -> bool {
        self.do_translate
            && self.translation_error.is_none()
            && self.trans.as_ref().is_some_and(|t| t.error().is_none())
    }

    fn consume_committed(&mut self, committed_norm: usize, committed_norm_text: &str) {
        if committed_norm_text.is_empty() || !self.partial_norm.starts_with(committed_norm_text) {
            self.anchors.clear();
            self.partial_norm.clear();
            return;
        }
        self.partial_norm = self.partial_norm[committed_norm_text.len()..].to_string();
        self.anchors.retain(|(len, _)| *len > committed_norm);
        for (len, _) in &mut self.anchors {
            *len -= committed_norm;
        }
    }

    fn update_partial_tracking(&mut self, full_text: &str, last_end_ms: u64) {
        let norm: String = full_text.chars().filter(|c| c.is_alphanumeric()).collect();
        let n = norm.chars().count();
        let prev = std::mem::take(&mut self.partial_norm);
        let prev_len = prev.chars().count();
        if !prev.is_empty() {
            if norm.starts_with(&prev) {
                // normal growth: anchors stay
            } else if prev.ends_with(&norm) {
                // a prefix was frozen/committed: shift anchors to the new origin
                let removed = prev_len.saturating_sub(n);
                self.anchors.retain(|(len, _)| *len > removed);
                for (len, _) in &mut self.anchors {
                    *len -= removed;
                }
            } else {
                self.anchors.clear();
            }
        }
        if n > 0 {
            while self.anchors.last().is_some_and(|(len, _)| *len >= n) {
                self.anchors.pop();
            }
            let t = self
                .anchors
                .last()
                .map(|(_, t)| (*t).max(last_end_ms))
                .unwrap_or(last_end_ms);
            self.anchors.push((n, t));
            if self.anchors.len() > 128 {
                let drop = self.anchors.len() - 128;
                self.anchors.drain(..drop);
            }
        }
        self.partial_norm = norm;
    }

    fn split_segments(
        &self,
        words: &[tinyasr::Word],
        use_anchors: bool,
    ) -> (Vec<Segment>, usize, String) {
        let raw = words_to_segments(words);
        let anchors: &[(usize, u64)] = if use_anchors { &self.anchors } else { &[] };
        let mut cues: Vec<Segment> = Vec::new();
        let mut norm_offset = 0usize;
        let mut norm_text = String::new();
        for seg in &raw {
            let seg_norm_text: String = seg.text.chars().filter(|c| c.is_alphanumeric()).collect();
            cues.extend(split_segment_into_cues_scaled(
                seg,
                anchors,
                norm_offset,
                self.cue_scale,
            ));
            norm_offset += seg_norm_text.chars().count();
            norm_text.push_str(&seg_norm_text);
        }
        (cues, norm_offset, norm_text)
    }

    fn on_events(&mut self, events: Vec<tinyasr::Event>) {
        for ev in events {
            match ev {
                tinyasr::Event::Commit(words) => {
                    if trace::enabled() {
                        trace::event(
                            "commit",
                            serde_json::json!({ "words": trace_words(&words) }),
                        );
                    }
                    let (segments, norm_offset, norm_text) = self.split_segments(&words, true);
                    if segments.is_empty() {
                        continue;
                    }
                    self.consume_committed(norm_offset, &norm_text);
                    self.partial_cue_start = None;
                    self.last_partial_sent.clear();
                    let can_send = self.translation_ok();
                    let mut to_send: Vec<(String, String)> = Vec::new();
                    if can_send {
                        for seg in &segments {
                            if !seg.text.trim().is_empty() {
                                to_send.push((seg.id.clone(), seg.text.clone()));
                            }
                        }
                    }
                    let n = to_send.len() as u32;
                    publish(self.app, self.state, |snap| {
                        snap.segments.extend(segments);
                        snap.partial_text.clear();
                        snap.partial_translation = None;
                        snap.pending_translations += n;
                    });
                    if let Some(trans) = &self.trans {
                        for (seg_id, text) in to_send {
                            trans.push_commit(seg_id, text);
                        }
                    }
                }
                tinyasr::Event::Replace(words) => {
                    if trace::enabled() {
                        trace::event(
                            "replace",
                            serde_json::json!({ "words": trace_words(&words) }),
                        );
                    }
                    self.anchors.clear();
                    self.partial_norm.clear();
                    self.partial_cue_start = None;
                    self.last_partial_sent.clear();
                    let (new_segments, _, _) = self.split_segments(&words, false);
                    if let Some(ctx) = &self.trans {
                        ctx.discard_replaced();
                    }
                    let old = self.state.snapshot();
                    let translated: HashMap<String, String> = old
                        .segments
                        .iter()
                        .filter_map(|s| s.translation.as_ref().map(|t| (s.text.clone(), t.clone())))
                        .collect();
                    let can_send = self.translation_ok();
                    let mut to_send: Vec<(String, String)> = Vec::new();
                    let mut segments: Vec<Segment> = Vec::with_capacity(new_segments.len());
                    for mut seg in new_segments {
                        if let Some(t) = translated.get(&seg.text) {
                            seg.translation = Some(t.clone());
                        } else if can_send && !seg.text.trim().is_empty() {
                            to_send.push((seg.id.clone(), seg.text.clone()));
                        }
                        segments.push(seg);
                    }
                    let n = to_send.len() as u32;
                    publish(self.app, self.state, |snap| {
                        snap.segments = segments;
                        snap.pending_translations = n;
                        snap.partial_text.clear();
                        snap.partial_translation = None;
                    });
                    if let Some(trans) = &self.trans {
                        // Outstanding results for replaced segment ids are ignored by id.
                        for (seg_id, text) in to_send {
                            trans.push_commit(seg_id, text);
                        }
                    }
                }
                tinyasr::Event::Partial { open, tail } => {
                    let full_text = join_partial(&open, &tail);
                    let last_end_ms = tail
                        .last()
                        .or_else(|| open.last())
                        .map(|w| (w.end.max(0.0) * 1000.0).round() as u64)
                        .unwrap_or(0);
                    self.update_partial_tracking(&full_text, last_end_ms);
                    let (cue_start, cue) = partial_cue(
                        &full_text,
                        subtitle_char_limit_scaled(&full_text, self.cue_scale),
                    );
                    if cue.is_empty() {
                        continue;
                    }
                    if trace::enabled() {
                        trace::event(
                            "partial_meta",
                            serde_json::json!({
                                "text": cue,
                                "fullText": full_text,
                                "lastEndMs": last_end_ms,
                            }),
                        );
                    }
                    let changed = {
                        let live = self
                            .state
                            .inner
                            .live
                            .lock()
                            .unwrap_or_else(|p| p.into_inner());
                        live.snapshot.partial_text != cue
                    };
                    if !changed {
                        continue;
                    }
                    let new_cue = self.partial_cue_start != Some(cue_start);
                    self.partial_cue_start = Some(cue_start);
                    self.partial_seq = self.partial_seq.wrapping_add(1);
                    let seq = self.partial_seq;
                    if let Some(trans) = &self.trans {
                        if let Ok(mut s) = trans.shared.lock() {
                            s.partial_seq = seq;
                        }
                    }
                    publish(self.app, self.state, |snap| {
                        snap.partial_text = cue.clone();
                        if new_cue {
                            snap.partial_translation = None;
                        }
                    });
                    let trimmed = cue.trim().to_string();
                    let can_partial = self.partial_enabled
                        && self.translation_ok()
                        && trimmed.chars().count() >= self.min_partial_chars
                        && trimmed != self.last_partial_sent
                        && !trimmed.ends_with("...");
                    if can_partial {
                        if let Some(trans) = &self.trans {
                            trans.push_partial(seq, trimmed.clone());
                            self.last_partial_sent = trimmed;
                        }
                    }
                }
                tinyasr::Event::Eou { .. } => {}
            }
        }
    }
}

fn parse_source(value: &str) -> AudioSourceKind {
    match value {
        "system" => AudioSourceKind::System,
        _ => AudioSourceKind::Microphone,
    }
}

fn now_ms() -> u64 {
    chrono::Utc::now().timestamp_millis().max(0) as u64
}

fn validate_request(
    store: &ModelStore,
    req: &LiveStartRequest,
) -> Result<(AudioSourceKind, Option<String>, bool, u32, u32), ApiError> {
    let source = parse_source(&req.source);
    let language = req.language.trim().to_string();
    let auto = language.is_empty() || language.eq_ignore_ascii_case("auto");
    // VAD is always required.
    store.engine_file("vad")?;
    if auto {
        store.engine_file("lid")?;
        if store.candidate_languages().is_empty() {
            return Err(KotobaError::NoAsrModel("auto".into()).into());
        }
    } else {
        let code = asr_code(&language);
        if store.resolve_asr_language(&code).is_none() {
            return Err(KotobaError::NoAsrModel(language.clone()).into());
        }
    }
    let target = {
        let t = req.target_language.trim();
        if t.is_empty() || t.eq_ignore_ascii_case("none") {
            None
        } else {
            Some(translation_code(t))
        }
    };
    if !auto {
        if let Some(t) = &target {
            let src = translation_code(&asr_code(&language));
            if &src != t {
                store.translation_route(&src, t).map_err(|missing| {
                    ApiError::from(KotobaError::NoTranslationRoute {
                        src: src.clone(),
                        tgt: t.clone(),
                        missing: missing.join(", "),
                    })
                })?;
            }
        }
    }
    Ok((
        source,
        target,
        auto,
        req.beam.unwrap_or(4).clamp(1, 5),
        req.threads.unwrap_or(0).min(64),
    ))
}

/// Start a live transcription session. Returns the initial snapshot; progress is
/// published through `live://snapshot`, `live://level` and `live://finished` events.
pub fn live_start(
    app: AppHandle,
    state: AppState,
    req: LiveStartRequest,
) -> Result<LiveSnapshot, ApiError> {
    {
        let live = state
            .inner
            .live
            .lock()
            .map_err(|_| ApiError::internal("live lock poisoned"))?;
        if live.is_active() {
            return Err(ApiError::invalid("a live session is already running"));
        }
    }
    let (source, target, auto, beam, threads) = validate_request(&state.inner.store, &req)?;

    // Remember the chosen configuration so global shortcuts restart with the same setup.
    let (settings, auto_show) = {
        let mut s = match state.inner.settings.write() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        s.live.source = if source == AudioSourceKind::System {
            "system".into()
        } else {
            "microphone".into()
        };
        s.live.input_device = req.device.clone();
        s.live.language = if auto {
            "auto".into()
        } else {
            asr_code(req.language.trim())
        };
        s.live.target_language = target.clone().unwrap_or_else(|| "none".into());
        s.live.bilingual = req.bilingual;
        s.live.partial_translation = req.partial_translation;
        s.live.beam = beam;
        s.live.threads = threads;
        let clone = s.clone();
        let auto_show = clone.overlay_auto_show;
        let _ = clone.save(&state.inner.settings_path);
        let _ = app.emit("settings://changed", &clone);
        (clone, auto_show)
    };
    let _ = settings;

    let session_id = uuid::Uuid::new_v4().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let initial = LiveSnapshot {
        status: LiveStatus::Starting,
        source,
        session_id: Some(session_id.clone()),
        language: if auto {
            None
        } else {
            Some(asr_code(req.language.trim()))
        },
        target_language: target.clone(),
        bilingual: req.bilingual,
        translated: false,
        started_at_ms: Some(now_ms()),
        model_loading: true,
        ..Default::default()
    };
    {
        let mut live = state
            .inner
            .live
            .lock()
            .map_err(|_| ApiError::internal("live lock poisoned"))?;
        live.snapshot = initial.clone();
        live.stop = Some(stop.clone());
    }
    let _ = app.emit("live://snapshot", &initial);
    if auto_show {
        let _ = windows::show_overlay(&app, &state);
    }

    let app_worker = app.clone();
    let state_worker = state.clone();
    let parsed = LiveRequest {
        source,
        device: req.device.clone(),
        language: req.language.trim().to_string(),
        auto,
        target,
        bilingual: req.bilingual,
        partial_translation: req.partial_translation,
        beam,
        threads,
    };
    let _ = thread::Builder::new()
        .name("kotoba-live-worker".into())
        .spawn(move || {
            run_worker(app_worker, state_worker, session_id, parsed, stop);
        });
    Ok(initial)
}

fn finish_idle(app: &AppHandle, state: &AppState) {
    if trace::enabled() {
        trace::event("idle", serde_json::json!({}));
    }
    publish(app, state, |snap| {
        let source = snap.source;
        *snap = LiveSnapshot::default();
        snap.source = source;
    });
    if let Ok(mut live) = state.inner.live.lock() {
        live.stop = None;
    }
    let _ = windows::hide_overlay(app, state);
}

fn fail_worker(app: &AppHandle, state: &AppState, message: String) {
    if trace::enabled() {
        trace::event("failed", serde_json::json!({ "message": message }));
    }
    publish(app, state, |snap| {
        snap.status = LiveStatus::Error;
        snap.error = Some(message);
        snap.model_loading = false;
        snap.pending_translations = 0;
    });
    if let Ok(mut live) = state.inner.live.lock() {
        live.stop = None;
    }
    let _ = windows::hide_overlay(app, state);
}

fn run_worker(
    app: AppHandle,
    state: AppState,
    session_id: String,
    req: LiveRequest,
    stop: Arc<AtomicBool>,
) {
    let store = state.inner.store.clone();
    let settings = state.settings();
    let started = Instant::now();
    if trace::enabled() {
        trace::event(
            "live_start",
            serde_json::json!({
                "sessionId": session_id,
                "source": format!("{:?}", req.source),
                "language": req.language,
                "auto": req.auto,
                "target": req.target,
                "beam": req.beam,
                "threads": req.threads,
                "partialTranslation": req.partial_translation,
                "bilingual": req.bilingual,
            }),
        );
    }

    // ---- 1. Start capturing audio -----------------------------------------------------
    let (cap_tx, cap_rx, overflow) = capture::channel();
    let mut capture: CaptureHandle =
        match capture::start_capture(req.source, req.device.clone(), cap_tx) {
            Ok(c) => c,
            Err(e) => {
                fail_worker(&app, &state, e);
                return;
            }
        };

    let wav_path = state.inner.recordings_dir.join(format!("{session_id}.wav"));
    let mut wav: Option<WavWriter> = WavWriter::create(&wav_path, 16_000, 1).ok();
    let mut audio_samples: usize = 0;
    let mut busy_ms: u64 = 0;
    let mut pending: Vec<f32> = Vec::new();

    // ---- 2. Resolve the recognition language and load models -------------------------
    let load_started = Instant::now();
    let (resolved_code, detected_language, language_confidence, runtime) = if req.auto {
        let lid = match LidEngine::load(&store, 4) {
            Ok(l) => l,
            Err(e) => {
                capture.stop();
                fail_worker(&app, &state, e.to_string());
                return;
            }
        };
        let candidates = store.candidate_languages();
        publish(&app, &state, |snap| {
            snap.status = LiveStatus::DetectingLanguage;
            snap.model_loading = true;
        });
        let min_samples = (settings.live.auto_detect_seconds.clamp(2, 15) as usize) * 16_000;
        let hard_limit = 20 * 16_000;
        let mut guess: Option<kotoba_core::asr::LanguageGuess> = None;
        let mut unsupported: Option<kotoba_core::asr::LanguageGuess> = None;
        let mut capture_error: Option<String> = None;
        let mut last_detect = Instant::now();
        while !stop.load(Ordering::Relaxed) {
            match cap_rx.recv_timeout(Duration::from_millis(40)) {
                Ok(CaptureMsg::Audio(chunk)) => pending.extend(chunk),
                Ok(CaptureMsg::Error(e)) => {
                    capture_error = Some(e);
                    break;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            let have = pending.len();
            if have >= min_samples && last_detect.elapsed() >= Duration::from_millis(300) {
                last_detect = Instant::now();
                let window = &pending[..have.min(30 * 16_000)];
                match lid.detect_installed(window, &candidates) {
                    Err(heard) => {
                        // Clearly spoken in a language no installed pack can recognise.
                        unsupported = Some(heard);
                        break;
                    }
                    Ok(Some(g)) => {
                        if g.confidence >= 0.10 || have >= min_samples + 4 * 16_000 {
                            guess = Some(g);
                            break;
                        }
                    }
                    Ok(None) => {
                        if have >= min_samples + 8 * 16_000 {
                            // Still no speech: try the ranked distribution as a last resort.
                            if let Some(top) = lid.ranked(window, &candidates).into_iter().next() {
                                if top.confidence > 0.0 {
                                    guess = Some(top);
                                }
                            }
                            break;
                        }
                    }
                }
                let secs = have as f32 / 16_000.0;
                let _ = app.emit(
                    "live://level",
                    serde_json::json!({"level": 0.0, "elapsedMs": started.elapsed().as_millis() as u64, "audioSeconds": secs}),
                );
            }
            if have >= hard_limit {
                if guess.is_none() && unsupported.is_none() {
                    let window = &pending[..pending.len().min(30 * 16_000)];
                    match lid.detect_installed(window, &candidates) {
                        Ok(Some(g)) => guess = Some(g),
                        Err(heard) => unsupported = Some(heard),
                        Ok(None) => {}
                    }
                }
                break;
            }
        }
        if let Some(e) = capture_error {
            capture.stop();
            if let Some(w) = wav.take() {
                let _ = w.finalize();
            }
            let _ = std::fs::remove_file(&wav_path);
            fail_worker(&app, &state, e);
            return;
        }
        if stop.load(Ordering::Relaxed) {
            capture.stop();
            drop(wav);
            let _ = std::fs::remove_file(&wav_path);
            // Feed captured audio to the WAV? Nothing committed yet: discard.
            finish_idle(&app, &state);
            return;
        }
        if let Some(heard) = unsupported {
            capture.stop();
            drop(wav);
            let _ = std::fs::remove_file(&wav_path);
            // `<code>:<language>` is localized by the Live page (see localizeLiveError).
            fail_worker(&app, &state, format!("no_asr_model:{}", heard.language));
            return;
        }
        let Some(g) = guess else {
            capture.stop();
            drop(wav);
            let _ = std::fs::remove_file(&wav_path);
            fail_worker(
                &app,
                &state,
                "no_speech: could not identify the spoken language".into(),
            );
            return;
        };
        let base_code = store
            .resolve_asr_language(&g.language)
            .map(|(_, c)| c)
            .unwrap_or_else(|| g.language.clone());
        let code = if base_language(&base_code) == "ja" && !base_code.contains('-') {
            settings.subtitle_style.japanese_asr_code().to_string()
        } else {
            base_code
        };
        let rt = match AsrRuntime::load(&store, &code, req.threads) {
            Ok(r) => r,
            Err(e) => {
                capture.stop();
                drop(wav);
                let _ = std::fs::remove_file(&wav_path);
                fail_worker(&app, &state, e.to_string());
                return;
            }
        };
        (
            rt.resolved_language.clone(),
            Some(g.language),
            Some(g.confidence),
            rt,
        )
    } else {
        let code0 = asr_code(&req.language);
        let code = if base_language(&code0) == "ja" && !code0.contains('-') {
            settings.subtitle_style.japanese_asr_code().to_string()
        } else {
            code0
        };
        let rt = match AsrRuntime::load(&store, &code, req.threads) {
            Ok(r) => r,
            Err(e) => {
                capture.stop();
                drop(wav);
                let _ = std::fs::remove_file(&wav_path);
                fail_worker(&app, &state, e.to_string());
                return;
            }
        };
        (rt.resolved_language.clone(), None, None, rt)
    };
    let model_load_ms = load_started.elapsed().as_millis() as u64;
    let pack_id = runtime.pack_id.clone();

    let src_base = base_language(&resolved_code);
    let target_ok = req
        .target
        .as_ref()
        .map(|t| t != &src_base && !t.is_empty())
        .unwrap_or(false);
    let mut translation_error: Option<String> = None;
    let mut route: Vec<String> = Vec::new();
    let mut do_translate = false;
    if target_ok {
        if let Some(t) = &req.target {
            match store.translation_route(&src_base, t) {
                Ok(r) => {
                    route = r;
                    do_translate = !route.is_empty();
                }
                Err(missing) => {
                    translation_error =
                        Some(format!("missing translation packs: {}", missing.join(", ")));
                }
            }
        }
    }

    // Preload and warm up the translation model(s) before listening starts so the first
    // caption never pays model loading or GPU provider start-up.
    let translator_engine = if do_translate {
        let engine = state.translator();
        let warm_started = Instant::now();
        if let Some(t) = &req.target {
            match engine.warmup_route(&src_base, t) {
                Ok(_) => {
                    if trace::enabled() {
                        trace::event(
                            "translation_ready",
                            serde_json::json!({
                                "ms": warm_started.elapsed().as_millis() as u64,
                                "route": route,
                            }),
                        );
                    }
                    Some(engine)
                }
                Err(e) => {
                    translation_error = Some(e.to_string());
                    do_translate = false;
                    None
                }
            }
        } else {
            None
        }
    } else {
        None
    };

    if trace::enabled() {
        trace::event(
            "asr_ready",
            serde_json::json!({
                "modelLoadMs": model_load_ms,
                "resolved": resolved_code,
                "packId": pack_id,
                "detected": detected_language,
                "confidence": language_confidence,
                "route": route,
                "doTranslate": do_translate,
            }),
        );
    }

    // ---- 3. Create streaming session & translator thread -----------------------------
    let mut session = match runtime.new_session(req.beam, false) {
        Ok(s) => s,
        Err(e) => {
            capture.stop();
            drop(wav);
            let _ = std::fs::remove_file(&wav_path);
            fail_worker(&app, &state, e.to_string());
            return;
        }
    };

    let mut glossary = kotoba_core::glossary::Glossary::new(&settings.live.hotwords);
    if !glossary.terms().is_empty() {
        session.set_context_phrases(&glossary.terms(), 0.0);
    }
    let learn = settings.live.learn_terms && src_base == "ja";
    let profile = TranslationProfile::parse(&settings.translation.profile);
    let trans_ctx: Option<TransCtx> = if do_translate {
        Some(TransCtx::new(
            translation_error.clone(),
            profile.partial_debounce_ms(),
        ))
    } else {
        None
    };
    let translator_handle = match (&translator_engine, &trans_ctx) {
        (Some(engine), Some(ctx)) => spawn_translator(
            app.clone(),
            state.clone(),
            engine.clone(),
            src_base.clone(),
            req.target.clone().unwrap_or_default(),
            ctx.clone(),
        ),
        _ => None,
    };

    publish(&app, &state, |snap| {
        snap.status = LiveStatus::Listening;
        snap.language = Some(resolved_code.clone());
        snap.detected_language = detected_language.clone();
        snap.language_confidence = language_confidence;
        snap.target_language = if do_translate {
            req.target.clone()
        } else {
            None
        };
        snap.translated = do_translate;
        snap.bilingual = req.bilingual && do_translate;
        snap.translation_error = translation_error.clone();
        snap.model_loading = false;
        snap.started_at_ms = Some(now_ms());
    });

    let mut ev = EvState {
        app: &app,
        state: &state,
        trans: trans_ctx.clone(),
        do_translate,
        partial_enabled: req.partial_translation,
        partial_seq: 0,
        partial_cue_start: None,
        last_partial_sent: String::new(),
        partial_norm: String::new(),
        anchors: Vec::new(),
        translation_error: translation_error.clone(),
        cue_scale: profile.cue_scale(),
        min_partial_chars: profile.min_partial_chars(),
    };

    // Feed audio buffered during language detection (auto mode).
    const FEED_SLICE: usize = 640; // 40 ms at 16 kHz: one recognizer frame
    let initial_buffer = std::mem::take(&mut pending);
    let mut fatal: Option<String> = None;
    let mut feed = |chunk: &[f32],
                    session: &mut tinyasr::Session<'_>,
                    ev: &mut EvState<'_>,
                    busy_ms: &mut u64,
                    wav: &mut Option<WavWriter>,
                    audio_samples: &mut usize| {
        let t = Instant::now();
        if trace::enabled() {
            trace::event(
                "push_start",
                serde_json::json!({ "fedBefore": *audio_samples as u64, "slice": chunk.len() }),
            );
        }
        let events = session.push(chunk);
        if learn {
            for event in &events {
                if let tinyasr::Event::Commit(words) = event {
                    if glossary.observe(&kotoba_core::text::join_words(words)) {
                        session.set_context_phrases(&glossary.terms(), 0.0);
                    }
                }
            }
        }
        let elapsed = t.elapsed().as_millis() as u64;
        *busy_ms += elapsed;
        if trace::enabled() {
            trace::event(
                "push_end",
                serde_json::json!({
                    "ms": elapsed,
                    "busy": *busy_ms,
                    "events": events.len(),
                }),
            );
        }
        ev.on_events(events);
        if let Some(w) = wav.as_mut() {
            let _ = w.push_samples(chunk);
        }
        *audio_samples += chunk.len();
    };
    for chunk in initial_buffer.chunks(FEED_SLICE) {
        feed(
            chunk,
            &mut session,
            &mut ev,
            &mut busy_ms,
            &mut wav,
            &mut audio_samples,
        );
    }

    // ---- 4. Main real-time loop ------------------------------------------------------
    let mut current_level = 0f32;
    let mut last_level_emit = Instant::now() - Duration::from_secs(1);
    let mut last_trace_tick = Instant::now();
    while !stop.load(Ordering::Relaxed) && !overflow.load(Ordering::Relaxed) {
        let wait = if pending.len() >= FEED_SLICE {
            Duration::from_millis(1)
        } else {
            Duration::from_millis(12)
        };
        match cap_rx.recv_timeout(wait) {
            Ok(CaptureMsg::Audio(chunk)) => pending.extend(chunk),
            Ok(CaptureMsg::Error(e)) => {
                fatal = Some(e);
                break;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                // Capture ended (e.g. test feeder reached end of file): finalize the session.
                break;
            }
        }
        while pending.len() < 16_000 {
            match cap_rx.try_recv() {
                Ok(CaptureMsg::Audio(chunk)) => pending.extend(chunk),
                Ok(CaptureMsg::Error(e)) => {
                    fatal = Some(e);
                    break;
                }
                Err(_) => break,
            }
        }
        if fatal.is_some() {
            break;
        }
        // Feed complete recognizer frames as soon as they are available instead of
        // batching everything captured while the previous decode ran: partial captions
        // are emitted after every 40 ms slice rather than once per capture buffer.
        let mut slices = 0;
        while pending.len() >= FEED_SLICE && slices < 8 {
            slices += 1;
            let chunk: Vec<f32> = pending.drain(..FEED_SLICE).collect();
            let rms = (chunk.iter().map(|v| v * v).sum::<f32>() / chunk.len() as f32).sqrt();
            current_level = (rms * 4.5).clamp(0.0, 1.0);
            feed(
                &chunk,
                &mut session,
                &mut ev,
                &mut busy_ms,
                &mut wav,
                &mut audio_samples,
            );
        }
        if trace::enabled() && last_trace_tick.elapsed() >= Duration::from_millis(100) {
            last_trace_tick = Instant::now();
            let audio_secs = audio_samples as f32 / 16_000.0;
            trace::event(
                "tick",
                serde_json::json!({
                    "elapsedMs": started.elapsed().as_millis() as u64,
                    "capturedSamples": audio_samples + pending.len(),
                    "fedSamples": audio_samples,
                    "pendingSamples": pending.len(),
                    "busyMs": busy_ms,
                    "rtf": if audio_secs > 0.0 { busy_ms as f32 / (audio_secs * 1000.0) } else { 0.0 },
                }),
            );
        }
        if last_level_emit.elapsed() >= Duration::from_millis(50) {
            last_level_emit = Instant::now();
            let elapsed = started.elapsed().as_millis() as u64;
            let audio_secs = audio_samples as f32 / 16_000.0;
            let _ = app.emit(
                "live://level",
                serde_json::json!({
                    "level": current_level,
                    "elapsedMs": elapsed,
                    "audioSeconds": audio_secs
                }),
            );
            current_level *= 0.90;
            if let Ok(mut live) = state.inner.live.lock() {
                let s = &mut live.snapshot;
                s.elapsed_ms = elapsed;
                s.audio_seconds = audio_secs;
                s.level = current_level;
                if audio_secs > 0.05 {
                    s.rtf = Some(busy_ms as f32 / (audio_secs * 1000.0));
                }
            }
        }
    }

    // ---- 5. Finalise: flush the session and pending translations ---------------------
    if let Some(err) = fatal {
        capture.stop();
        drop(session);
        ev.trans = None;
        if let Some(ctx) = &trans_ctx {
            ctx.close();
        }
        if let Some(h) = translator_handle {
            let _ = h.join();
        }
        drop(wav);
        let _ = std::fs::remove_file(&wav_path);
        fail_worker(&app, &state, err);
        return;
    }

    // Stop the producer first. Flush every accepted sample, including audio
    // captured during the last re-decode, without growing the pending buffer.
    capture.stop();
    ev.partial_enabled = false;
    for chunk in std::iter::once(pending).chain(cap_rx.try_iter().filter_map(|msg| match msg {
        CaptureMsg::Audio(samples) => Some(samples),
        CaptureMsg::Error(_) => None,
    })) {
        if chunk.is_empty() {
            continue;
        }
        feed(
            &chunk,
            &mut session,
            &mut ev,
            &mut busy_ms,
            &mut wav,
            &mut audio_samples,
        );
    }
    let finish_events = session.finish();
    ev.on_events(finish_events);
    drop(session);

    // Stop accepting new jobs; wait for outstanding committed translations.
    ev.trans = None;
    if let Some(ctx) = &trans_ctx {
        ctx.close();
        let wait_started = Instant::now();
        loop {
            let pending_commits = ctx.shared.lock().map(|s| s.pending_commits).unwrap_or(0);
            if pending_commits == 0 || wait_started.elapsed() >= Duration::from_secs(12) {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
    if let Some(h) = translator_handle {
        let _ = h.join();
    }

    // Make sure every segment has a translation when translation is active.
    let mut final_error = if let Some(ctx) = &trans_ctx {
        ctx.error()
    } else {
        ev.translation_error.clone()
    };
    if do_translate && final_error.is_none() {
        let engine = state.translator();
        let unfinished: Vec<(String, String)> = state
            .snapshot()
            .segments
            .iter()
            .filter(|s| s.translation.is_none() && !s.text.trim().is_empty())
            .map(|s| (s.id.clone(), s.text.clone()))
            .collect();
        if !unfinished.is_empty() {
            let target = req.target.clone().unwrap_or_default();
            let mut updates: HashMap<String, String> = HashMap::new();
            for (id, text) in unfinished {
                match engine.translate(&text, &src_base, &target) {
                    Ok(o) => {
                        updates.insert(id, o.text);
                    }
                    Err(e) => {
                        final_error = Some(e.to_string());
                        break;
                    }
                }
            }
            if !updates.is_empty() {
                publish(&app, &state, |snap| {
                    for seg in snap.segments.iter_mut() {
                        if let Some(t) = updates.get(&seg.id) {
                            seg.translation = Some(t.clone());
                        }
                    }
                });
            }
        }
    }

    // Finalize recording.
    if let Some(w) = wav.take() {
        let _ = w.finalize();
    }
    let audio_duration_ms = (audio_samples as u64 * 1000) / 16_000;
    let snapshot = state.snapshot();
    let any_translation = snapshot.segments.iter().any(|s| s.translation.is_some());
    let has_content = !snapshot.segments.is_empty() && audio_samples > 0;

    if has_content {
        let file_name = wav_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| format!("{session_id}.wav"));
        let size_bytes = std::fs::metadata(&wav_path).map(|m| m.len()).unwrap_or(0);
        let media = MediaInfo {
            path: wav_path.to_string_lossy().to_string(),
            file_name: file_name.clone(),
            format: "wav".into(),
            duration_ms: audio_duration_ms,
            size_bytes,
            has_video: false,
            video_codec: None,
            width: None,
            height: None,
            fps: None,
            audio_codec: Some("pcm_s16le".into()),
            sample_rate: Some(16_000),
            channels: Some(1),
            bit_rate: Some(256_000),
            title: None,
        };
        let mut transcript = Transcript::new(
            format!("Live · {}", chrono::Local::now().format("%Y-%m-%d %H:%M")),
            SourceKind::Live,
            resolved_code.clone(),
        );
        transcript.id = session_id.clone();
        transcript.media_path = Some(media.path.clone());
        transcript.media = Some(media);
        transcript.detected_language = detected_language.clone();
        transcript.language_confidence = language_confidence;
        transcript.target_language = if do_translate {
            req.target.clone()
        } else {
            None
        };
        transcript.translated = do_translate && any_translation;
        transcript.bilingual = req.bilingual && transcript.translated;
        transcript.segments = snapshot.segments.clone();
        transcript.model_id = Some(pack_id);
        transcript.translation_models = if do_translate {
            route.clone()
        } else {
            Vec::new()
        };
        transcript.duration_ms = audio_duration_ms;
        let word_count: usize = transcript
            .segments
            .iter()
            .map(|s| {
                if s.words.is_empty() {
                    s.text.split_whitespace().count()
                } else {
                    s.words.len()
                }
            })
            .sum();
        transcript.stats = Some(TranscriptionStats {
            audio_duration_ms,
            processing_ms: busy_ms,
            real_time_factor: if audio_duration_ms > 0 {
                busy_ms as f32 / audio_duration_ms as f32
            } else {
                0.0
            },
            words: word_count,
            model_load_ms: Some(model_load_ms),
            translation_ms: None,
        });
        // Persist to history (ignore storage failure: the transcript is still returned).
        let _ = state.inner.history.save(&transcript);
        if trace::enabled() {
            trace::event(
                "finished",
                serde_json::json!({
                    "audioMs": audio_duration_ms,
                    "busyMs": busy_ms,
                    "segments": transcript.segments.len(),
                    "segmentsWithTranslation": transcript.segments.iter().filter(|s| s.translation.is_some()).count(),
                }),
            );
        }

        // Reset snapshot then announce the finished transcript.
        publish(&app, &state, |snap| {
            let source = snap.source;
            *snap = LiveSnapshot::default();
            snap.source = source;
        });
        if let Ok(mut live) = state.inner.live.lock() {
            live.stop = None;
        }
        let _ = windows::hide_overlay(&app, &state);
        let _ = app.emit("live://finished", &transcript);
        if overflow.load(Ordering::Relaxed) {
            fail_worker(
                &app,
                &state,
                "Capture queue full. Recording stopped before the first audio gap.".into(),
            );
        }
    } else {
        let _ = std::fs::remove_file(&wav_path);
        if let Some(err) = final_error {
            // Nothing recognized but report the translation issue if any.
            let _ = err;
        }
        finish_idle(&app, &state);
    }
}

/// Stop the active session. The worker finalizes the transcript and emits
/// `live://finished` shortly after.
pub fn live_stop(app: &AppHandle, state: &AppState) -> Result<(), ApiError> {
    if trace::enabled() {
        trace::event("stop_requested", serde_json::json!({}));
    }
    let stop_flag = {
        let mut live = state
            .inner
            .live
            .lock()
            .map_err(|_| ApiError::internal("live lock poisoned"))?;
        if live.stop.is_none() {
            return Ok(());
        }
        if let Some(flag) = live.stop.clone() {
            flag.store(true, Ordering::Relaxed);
        }
        if live.snapshot.status == LiveStatus::Listening
            || live.snapshot.status == LiveStatus::DetectingLanguage
        {
            live.snapshot.status = LiveStatus::Stopping;
        }
        live.snapshot.clone()
    };
    let _ = app.emit("live://snapshot", &stop_flag);
    Ok(())
}

/// Helper used by tests/tools: check whether the engine considers a live session active.
pub fn is_active(state: &AppState) -> bool {
    state
        .inner
        .live
        .lock()
        .map(|l| l.is_active())
        .unwrap_or(false)
}

/// Convert a finished transcript to plain text in the requested mode (utility for CLI-style logs).
#[allow(dead_code)]
pub fn transcript_text(t: &Transcript, mode: ContentMode) -> String {
    t.plain_text(mode)
}

#[allow(dead_code)]
fn _assert_kinds(_: KResult<()>) {}
