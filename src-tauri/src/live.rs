//! Real-time transcription worker.
//!
//! Pipeline: `capture` (CPAL / test feeder) → 16 kHz mono → TinyASR streaming session
//! (with tinylid auto-detection when language = auto) → optional local translation on a
//! dedicated thread → snapshots emitted to the main UI and the transparent overlay.
//! The session audio is written to a WAV file so the finished transcript can be replayed
//! and edited in the editor.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use kotoba_core::asr::{AsrRuntime, LidEngine};
use kotoba_core::languages::{asr_code, base_language, translation_code};
use kotoba_core::models::ModelStore;
use kotoba_core::settings::LiveSettings;
use kotoba_core::text::{join_partial, words_to_segments};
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

/// Recognition event context shared between the feed loop and the final flush.
struct EvState<'a> {
    app: &'a AppHandle,
    state: &'a AppState,
    job_tx: Option<mpsc::Sender<TransJob>>,
    do_translate: bool,
    partial_enabled: bool,
    partial_seq: u64,
    pending_commits: u32,
    last_partial_sent: String,
    last_partial_sent_at: Option<Instant>,
    translation_error: Option<String>,
}

enum TransJob {
    Commit { seg_id: String, text: String },
    Partial { seq: u64, text: String },
}

enum TransResult {
    Commit {
        seg_id: String,
        result: std::result::Result<String, ApiError>,
    },
    Partial {
        seq: u64,
        text: String,
        result: std::result::Result<String, ApiError>,
    },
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
    snap
}

impl EvState<'_> {
    fn on_events(&mut self, events: Vec<tinyasr::Event>) {
        for ev in events {
            match ev {
                tinyasr::Event::Commit(words) => {
                    let segments = words_to_segments(&words);
                    let mut to_send: Vec<(String, String)> = Vec::new();
                    for seg in &segments {
                        if self.do_translate
                            && self.translation_error.is_none()
                            && self.job_tx.is_some()
                            && !seg.text.trim().is_empty()
                        {
                            to_send.push((seg.id.clone(), seg.text.clone()));
                        }
                    }
                    if segments.is_empty() {
                        continue;
                    }
                    let n = to_send.len() as u32;
                    publish(self.app, self.state, |snap| {
                        snap.segments.extend(segments);
                        snap.partial_text.clear();
                        snap.partial_translation = None;
                        snap.pending_translations += n;
                    });
                    if let Some(tx) = &self.job_tx {
                        for (seg_id, text) in to_send {
                            if tx.send(TransJob::Commit { seg_id, text }).is_ok() {
                                self.pending_commits += 1;
                            }
                        }
                    }
                }
                tinyasr::Event::Replace(words) => {
                    let new_segments = words_to_segments(&words);
                    let old = self.state.snapshot();
                    let translated: HashMap<String, String> = old
                        .segments
                        .iter()
                        .filter_map(|s| s.translation.as_ref().map(|t| (s.text.clone(), t.clone())))
                        .collect();
                    let mut to_send: Vec<(String, String)> = Vec::new();
                    let mut segments: Vec<Segment> = Vec::with_capacity(new_segments.len());
                    for mut seg in new_segments {
                        if let Some(t) = translated.get(&seg.text) {
                            seg.translation = Some(t.clone());
                        } else if self.do_translate
                            && self.translation_error.is_none()
                            && self.job_tx.is_some()
                            && !seg.text.trim().is_empty()
                        {
                            to_send.push((seg.id.clone(), seg.text.clone()));
                        }
                        segments.push(seg);
                    }
                    let n = to_send.len() as u32;
                    publish(self.app, self.state, |snap| {
                        snap.segments = segments;
                        snap.pending_translations = n;
                    });
                    // Outstanding results for replaced segments are ignored by id.
                    self.pending_commits = n;
                    if let Some(tx) = &self.job_tx {
                        for (seg_id, text) in to_send {
                            let _ = tx.send(TransJob::Commit { seg_id, text });
                        }
                    }
                }
                tinyasr::Event::Partial { open, tail } => {
                    let text = join_partial(&open, &tail);
                    let changed = {
                        let snap = self.state.snapshot();
                        snap.partial_text != text
                    };
                    if !changed {
                        continue;
                    }
                    let trimmed = text.trim().to_string();
                    let can_partial = self.do_translate
                        && self.partial_enabled
                        && self.translation_error.is_none()
                        && self.job_tx.is_some()
                        && self.pending_commits == 0
                        && trimmed.chars().count() >= 6
                        && trimmed != self.last_partial_sent
                        && self
                            .last_partial_sent_at
                            .map(|t| t.elapsed() >= Duration::from_millis(750))
                            .unwrap_or(true)
                        && !text.ends_with("...");
                    self.partial_seq += 1;
                    let seq = self.partial_seq;
                    publish(self.app, self.state, |snap| {
                        snap.partial_text = text.clone();
                        snap.partial_translation = None;
                    });
                    if can_partial {
                        if let Some(tx) = &self.job_tx {
                            if tx
                                .send(TransJob::Partial {
                                    seq,
                                    text: trimmed.clone(),
                                })
                                .is_ok()
                            {
                                self.last_partial_sent = trimmed;
                                self.last_partial_sent_at = Some(Instant::now());
                            }
                        }
                    }
                }
                tinyasr::Event::Eou { .. } => {}
            }
        }
    }

    fn on_result(&mut self, result: TransResult) {
        match result {
            TransResult::Commit { seg_id, result } => {
                self.pending_commits = self.pending_commits.saturating_sub(1);
                match result {
                    Ok(text) => {
                        publish(self.app, self.state, |snap| {
                            if let Some(seg) = snap.segments.iter_mut().find(|s| s.id == seg_id) {
                                seg.translation = Some(text);
                            }
                            snap.pending_translations = snap.pending_translations.saturating_sub(1);
                        });
                    }
                    Err(err) => {
                        let message = err.message.clone();
                        self.translation_error = Some(message.clone());
                        publish(self.app, self.state, |snap| {
                            snap.pending_translations = snap.pending_translations.saturating_sub(1);
                            snap.translation_error = Some(message);
                        });
                    }
                }
            }
            TransResult::Partial { seq, text, result } => {
                if seq != self.partial_seq {
                    return;
                }
                let current = self.state.snapshot();
                if current.partial_text.trim() != text {
                    return;
                }
                match result {
                    Ok(translated) => {
                        publish(self.app, self.state, |snap| {
                            snap.partial_translation = Some(translated);
                        });
                    }
                    Err(err) => {
                        let message = err.message.clone();
                        self.translation_error = Some(message.clone());
                        publish(self.app, self.state, |snap| {
                            snap.translation_error = Some(message);
                        });
                    }
                }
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

    // ---- 1. Start capturing audio -----------------------------------------------------
    let (cap_tx, cap_rx) = mpsc::channel::<CaptureMsg>();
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

    let (job_tx, job_rx) = mpsc::channel::<TransJob>();
    let (res_tx, res_rx) = mpsc::channel::<TransResult>();
    let translator_handle = if do_translate {
        let engine = state.translator();
        let src = src_base.clone();
        let tgt = req.target.clone().unwrap_or_default();
        Some(thread::spawn(move || {
            while let Ok(job) = job_rx.recv() {
                match job {
                    TransJob::Commit { seg_id, text } => {
                        let result = engine
                            .translate(&text, &src, &tgt)
                            .map(|o| o.text)
                            .map_err(ApiError::from);
                        let _ = res_tx.send(TransResult::Commit { seg_id, result });
                    }
                    TransJob::Partial { seq, text } => {
                        let result = engine
                            .translate(&text, &src, &tgt)
                            .map(|o| o.text)
                            .map_err(ApiError::from);
                        let _ = res_tx.send(TransResult::Partial { seq, text, result });
                    }
                }
            }
        }))
    } else {
        None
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
        job_tx: if do_translate { Some(job_tx) } else { None },
        do_translate,
        partial_enabled: req.partial_translation,
        partial_seq: 0,
        pending_commits: 0,
        last_partial_sent: String::new(),
        last_partial_sent_at: None,
        translation_error: translation_error.clone(),
    };

    // Feed audio buffered during language detection (auto mode).
    let initial_buffer = std::mem::take(&mut pending);
    let mut fatal: Option<String> = None;
    let feed = |chunk: &[f32],
                session: &mut tinyasr::Session<'_>,
                ev: &mut EvState<'_>,
                busy_ms: &mut u64,
                wav: &mut Option<WavWriter>,
                audio_samples: &mut usize| {
        let t = Instant::now();
        let events = session.push(chunk);
        *busy_ms += t.elapsed().as_millis() as u64;
        ev.on_events(events);
        if let Some(w) = wav.as_mut() {
            let _ = w.push_samples(chunk);
        }
        *audio_samples += chunk.len();
    };
    for chunk in initial_buffer.chunks(4_000) {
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
    while !stop.load(Ordering::Relaxed) {
        match cap_rx.recv_timeout(Duration::from_millis(12)) {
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
        loop {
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
        while let Ok(result) = res_rx.try_recv() {
            ev.on_result(result);
        }
        if pending.len() >= 1_600 {
            let chunk: Vec<f32> = pending.drain(..).collect();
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
        ev.job_tx = None;
        if let Some(h) = translator_handle {
            let _ = h.join();
        }
        drop(wav);
        let _ = std::fs::remove_file(&wav_path);
        fail_worker(&app, &state, err);
        return;
    }

    // Feed whatever remains, then finish the session.
    if !pending.is_empty() {
        let chunk: Vec<f32> = pending.drain(..).collect();
        feed(
            &chunk,
            &mut session,
            &mut ev,
            &mut busy_ms,
            &mut wav,
            &mut audio_samples,
        );
    }
    ev.partial_enabled = false;
    let finish_events = session.finish();
    ev.on_events(finish_events);
    drop(session);
    capture.stop();

    // Stop accepting new jobs; wait for outstanding committed translations.
    ev.job_tx = None;
    let wait_started = Instant::now();
    while ev.pending_commits > 0 && wait_started.elapsed() < Duration::from_secs(12) {
        match res_rx.recv_timeout(Duration::from_millis(100)) {
            Ok(result) => ev.on_result(result),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    if let Some(h) = translator_handle {
        let _ = h.join();
    }

    // Make sure every segment has a translation when translation is active.
    let mut final_error = ev.translation_error.clone();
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
