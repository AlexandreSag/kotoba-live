//! Tauri commands exposed to the Kotoba Live front-end.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use kotoba_core::formats::export_to_file;
use kotoba_core::languages::{self, LanguageEntry};
use kotoba_core::models::{DownloadProgress, DownloadState, ModelStatus};
use kotoba_core::settings::{AppSettings, FontChoice, FONT_CHOICES};
use kotoba_core::translate::{self, TranslationCapabilities};
use kotoba_core::types::{
    AudioDeviceInfo, ContentMode, ExportFormat, HistoryItem, HistoryStats, LiveSnapshot, MediaInfo,
    SourceKind, Transcript,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::capture::{self, DeviceLists};
use crate::error::ApiError;
use crate::jobs::{self, BurnRequest, TranscribeFileRequest};
use crate::live::{self, LiveStartRequest};
use crate::shortcuts;
use crate::state::{AppState, DownloadJob};
use crate::windows::{self, OverlayState};

// ---------------------------------------------------------------------------------------
// Bootstrap
// ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FfmpegInfo {
    pub version: String,
    pub path: String,
    pub ffprobe_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub os: String,
    pub arch: String,
    pub data_dir: String,
    pub models_dir: String,
    pub recordings_dir: String,
    pub ffmpeg: Option<FfmpegInfo>,
    pub ffmpeg_error: Option<String>,
    pub translation: TranslationCapabilities,
    pub gpu_backend: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestFlags {
    pub live_test_audio: bool,
    pub autostart_live: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub info: AppInfo,
    pub settings: AppSettings,
    pub languages: Vec<LanguageEntry>,
    pub fonts: Vec<FontChoice>,
    pub translation_languages: Vec<String>,
    pub models: Vec<ModelStatus>,
    pub history_stats: HistoryStats,
    pub devices: DeviceLists,
    pub live: LiveSnapshot,
    pub overlay: OverlayState,
    pub start_route: Option<String>,
    pub test_flags: TestFlags,
}

pub fn authorize_media(app: &AppHandle, path: &str) {
    if path.trim().is_empty() {
        return;
    }
    let _ = app.asset_protocol_scope().allow_file(Path::new(path));
}

fn models_status_snapshot(state: &AppState) -> Vec<ModelStatus> {
    let mut progress: HashMap<String, DownloadProgress> = HashMap::new();
    if let Ok(dl) = state.inner.downloads.lock() {
        for (id, job) in dl.iter() {
            if let Some(p) = &job.progress {
                progress.insert(id.clone(), p.clone());
            }
        }
    }
    state.inner.store.statuses(&progress)
}

#[tauri::command]
pub fn app_bootstrap(app: AppHandle, state: State<'_, AppState>) -> Result<Bootstrap, ApiError> {
    let st = state.inner().clone();
    let settings = st.settings();
    let (ffmpeg, ffmpeg_error) = match st.ffmpeg() {
        Ok(ff) => (
            Some(FfmpegInfo {
                version: ff.version().to_string(),
                path: ff.ffmpeg_path().to_string_lossy().to_string(),
                ffprobe_path: ff.ffprobe_path().to_string_lossy().to_string(),
            }),
            None,
        ),
        Err(e) => (None, Some(e.message)),
    };
    let caps = translate::capabilities();
    let info = AppInfo {
        version: kotoba_core::VERSION.to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        data_dir: st.inner.data_dir.to_string_lossy().to_string(),
        models_dir: st.inner.models_dir.to_string_lossy().to_string(),
        recordings_dir: st.inner.recordings_dir.to_string_lossy().to_string(),
        gpu_backend: caps.gpu_backend.clone(),
        ffmpeg,
        ffmpeg_error,
        translation: caps,
    };
    let start_route = std::env::var("KOTOBA_START_ROUTE")
        .ok()
        .filter(|s| !s.trim().is_empty());
    let test_flags = TestFlags {
        live_test_audio: std::env::var("KOTOBA_LIVE_TEST_AUDIO")
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false),
        autostart_live: std::env::var("KOTOBA_AUTOSTART_LIVE")
            .map(|v| v == "1")
            .unwrap_or(false),
    };
    let _ = &app;
    Ok(Bootstrap {
        info,
        settings,
        languages: languages::language_catalog(),
        fonts: FONT_CHOICES.to_vec(),
        translation_languages: st.inner.store.translation_catalog_languages(),
        models: models_status_snapshot(&st),
        history_stats: st.inner.history.stats().unwrap_or_default(),
        devices: capture::list_devices(),
        live: st.snapshot(),
        overlay: windows::overlay_state(&st),
        start_route,
        test_flags,
    })
}

// ---------------------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsUpdateResult {
    pub settings: AppSettings,
    pub warnings: Vec<String>,
}

#[tauri::command]
pub fn settings_get(state: State<'_, AppState>) -> AppSettings {
    state.settings()
}

#[tauri::command]
pub fn settings_update(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<SettingsUpdateResult, ApiError> {
    let st = state.inner().clone();
    let sanitized = settings.sanitized();
    sanitized.save(&st.inner.settings_path)?;
    {
        let mut guard = st
            .inner
            .settings
            .write()
            .map_err(|_| ApiError::internal("settings lock poisoned"))?;
        *guard = sanitized.clone();
    }
    st.rebuild_translator();
    // Apply overlay click-through immediately.
    windows::set_click_through(&app, &st, sanitized.overlay_click_through, false)?;
    let warnings = shortcuts::register_all(&app, &st);
    let _ = app.emit("settings://changed", &sanitized);
    Ok(SettingsUpdateResult {
        settings: sanitized,
        warnings,
    })
}

// ---------------------------------------------------------------------------------------
// Models
// ---------------------------------------------------------------------------------------

#[tauri::command]
pub fn models_list(state: State<'_, AppState>) -> Vec<ModelStatus> {
    models_status_snapshot(state.inner())
}

#[tauri::command]
pub fn model_install(
    app: AppHandle,
    state: State<'_, AppState>,
    pack_id: String,
) -> Result<(), ApiError> {
    let st = state.inner().clone();
    let pack = st
        .inner
        .store
        .pack(&pack_id)
        .ok_or_else(|| ApiError::new("not_found", format!("unknown model pack {pack_id}")))?
        .clone();
    if st.inner.store.is_installed(&pack) {
        return Ok(());
    }
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut dl = st
            .inner
            .downloads
            .lock()
            .map_err(|_| ApiError::internal("downloads lock poisoned"))?;
        if dl.contains_key(&pack_id) {
            return Ok(());
        }
        dl.insert(
            pack_id.clone(),
            DownloadJob {
                cancel: cancel.clone(),
                progress: None,
            },
        );
    }
    let app_worker = app.clone();
    let st_worker = st.clone();
    let _ = thread::Builder::new()
        .name("kotoba-model-download".into())
        .spawn(move || {
            let store = st_worker.inner.store.clone();
            let app_cb = app_worker.clone();
            let st_cb = st_worker.clone();
            let pid = pack_id.clone();
            let pid_cb = pid.clone();
            let result = store.download(&pid, cancel.as_ref(), move |progress| {
                if let Ok(mut dl) = st_cb.inner.downloads.lock() {
                    if let Some(job) = dl.get_mut(&pid_cb) {
                        job.progress = Some(progress.clone());
                    }
                }
                let _ = app_cb.emit("model://progress", &progress);
            });
            match result {
                Ok(()) => {
                    if let Ok(mut dl) = st_worker.inner.downloads.lock() {
                        dl.remove(&pack_id);
                    }
                    st_worker.rebuild_translator();
                }
                Err(err) => {
                    let api = ApiError::from(err);
                    let state = match api.code.as_str() {
                        "cancelled" => DownloadState::Cancelled,
                        _ => DownloadState::Failed,
                    };
                    let progress = DownloadProgress {
                        pack_id: pack_id.clone(),
                        downloaded_bytes: 0,
                        total_bytes: pack.download_size(),
                        percent: 0.0,
                        file_index: 0,
                        file_count: pack.files.len(),
                        current_file: String::new(),
                        bytes_per_sec: 0,
                        eta_secs: None,
                        state,
                        error: Some(api.message.clone()),
                    };
                    if let Ok(mut dl) = st_worker.inner.downloads.lock() {
                        dl.remove(&pack_id);
                    }
                    let _ = app_worker.emit("model://progress", &progress);
                }
            }
        });
    Ok(())
}

#[tauri::command]
pub fn model_cancel(state: State<'_, AppState>, pack_id: String) -> Result<(), ApiError> {
    let dl = state
        .inner
        .downloads
        .lock()
        .map_err(|_| ApiError::internal("downloads lock poisoned"))?;
    if let Some(job) = dl.get(&pack_id) {
        job.cancel.store(true, Ordering::Relaxed);
    }
    Ok(())
}

#[tauri::command]
pub fn model_remove(
    app: AppHandle,
    state: State<'_, AppState>,
    pack_id: String,
) -> Result<(), ApiError> {
    let st = state.inner().clone();
    {
        let dl = st
            .inner
            .downloads
            .lock()
            .map_err(|_| ApiError::internal("downloads lock poisoned"))?;
        if dl.contains_key(&pack_id) {
            return Err(ApiError::invalid(
                "cannot remove a model while it is downloading",
            ));
        }
    }
    st.inner.store.remove(&pack_id).map_err(ApiError::from)?;
    st.rebuild_translator();
    let _ = app.emit("models://changed", models_status_snapshot(&st));
    Ok(())
}

// ---------------------------------------------------------------------------------------
// History
// ---------------------------------------------------------------------------------------

#[tauri::command]
pub fn history_list(
    app: AppHandle,
    state: State<'_, AppState>,
    query: Option<String>,
) -> Result<Vec<HistoryItem>, ApiError> {
    let items = state
        .inner
        .history
        .list(query.as_deref())
        .map_err(ApiError::from)?;
    for item in &items {
        if let Some(p) = &item.media_path {
            authorize_media(&app, p);
        }
    }
    Ok(items)
}

#[tauri::command]
pub fn history_get(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Option<Transcript>, ApiError> {
    let t = state.inner.history.get(&id).map_err(ApiError::from)?;
    if let Some(t) = &t {
        if let Some(p) = &t.media_path {
            authorize_media(&app, p);
        }
    }
    Ok(t)
}

#[tauri::command]
pub fn history_delete(state: State<'_, AppState>, id: String) -> Result<bool, ApiError> {
    state.inner.history.delete(&id).map_err(ApiError::from)
}

#[tauri::command]
pub fn history_clear(state: State<'_, AppState>) -> Result<usize, ApiError> {
    state.inner.history.clear().map_err(ApiError::from)
}

#[tauri::command]
pub fn history_stats(state: State<'_, AppState>) -> Result<HistoryStats, ApiError> {
    state.inner.history.stats().map_err(ApiError::from)
}

#[tauri::command]
pub fn save_transcript(
    state: State<'_, AppState>,
    mut transcript: Transcript,
) -> Result<Transcript, ApiError> {
    transcript.touch();
    state
        .inner
        .history
        .save(&transcript)
        .map_err(ApiError::from)?;
    Ok(transcript)
}

// ---------------------------------------------------------------------------------------
// Media / file jobs
// ---------------------------------------------------------------------------------------

#[tauri::command]
pub fn probe_media(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<MediaInfo, ApiError> {
    let ff = state.ffmpeg()?;
    let p = PathBuf::from(&path);
    if !p.is_file() {
        return Err(ApiError::new(
            "not_found",
            format!("file not found: {path}"),
        ));
    }
    let info = ff.probe(&p).map_err(ApiError::from)?;
    authorize_media(&app, &path);
    Ok(info)
}

#[tauri::command]
pub async fn transcribe_file(
    app: AppHandle,
    state: State<'_, AppState>,
    request: TranscribeFileRequest,
) -> Result<Transcript, ApiError> {
    let st = state.inner().clone();
    authorize_media(&app, &request.path);
    let cancel = st.register_job(&request.job_id)?;
    let job_id = request.job_id.clone();
    let app_worker = app.clone();
    let st_worker = st.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        jobs::run_file_job(&app_worker, &st_worker, request, cancel)
    })
    .await;
    st.finish_job(&job_id);
    match res {
        Ok(result) => result,
        Err(e) => Err(ApiError::internal(format!("transcription job failed: {e}"))),
    }
}

#[tauri::command]
pub async fn burn_subtitles(
    app: AppHandle,
    state: State<'_, AppState>,
    request: BurnRequest,
) -> Result<String, ApiError> {
    let st = state.inner().clone();
    let cancel = st.register_job(&request.job_id)?;
    let job_id = request.job_id.clone();
    let app_worker = app.clone();
    let st_worker = st.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        jobs::run_burn_job(&app_worker, &st_worker, request, cancel)
    })
    .await;
    st.finish_job(&job_id);
    match res {
        Ok(result) => result,
        Err(e) => Err(ApiError::internal(format!("burn-in job failed: {e}"))),
    }
}

#[tauri::command]
pub fn cancel_job(state: State<'_, AppState>, job_id: String) -> bool {
    state.cancel_job(&job_id)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportRequest {
    pub transcript: Transcript,
    pub format: ExportFormat,
    pub mode: ContentMode,
    pub path: String,
}

#[tauri::command]
pub fn export_transcript(request: ExportRequest) -> Result<String, ApiError> {
    let path = PathBuf::from(&request.path);
    export_to_file(&request.transcript, request.format, request.mode, &path)
        .map_err(ApiError::from)?;
    Ok(path.to_string_lossy().to_string())
}

// ---------------------------------------------------------------------------------------
// Live
// ---------------------------------------------------------------------------------------

#[tauri::command]
pub fn live_start(
    app: AppHandle,
    state: State<'_, AppState>,
    request: LiveStartRequest,
) -> Result<LiveSnapshot, ApiError> {
    live::live_start(app, state.inner().clone(), request)
}

#[tauri::command]
pub fn live_stop(app: AppHandle, state: State<'_, AppState>) -> Result<(), ApiError> {
    live::live_stop(&app, state.inner())
}

#[tauri::command]
pub fn live_snapshot(state: State<'_, AppState>) -> LiveSnapshot {
    state.snapshot()
}

#[tauri::command]
pub fn audio_list_devices() -> DeviceLists {
    capture::list_devices()
}

// ---------------------------------------------------------------------------------------
// Overlay
// ---------------------------------------------------------------------------------------

#[tauri::command]
pub fn overlay_set_visible(
    app: AppHandle,
    state: State<'_, AppState>,
    visible: bool,
) -> Result<(), ApiError> {
    if visible {
        windows::show_overlay(&app, state.inner())
    } else {
        windows::hide_overlay(&app, state.inner())
    }
}

#[tauri::command]
pub fn overlay_set_click_through(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), ApiError> {
    windows::set_click_through(&app, state.inner(), enabled, true)
}

#[tauri::command]
pub fn overlay_get_state(state: State<'_, AppState>) -> OverlayState {
    windows::overlay_state(state.inner())
}

#[tauri::command]
pub fn overlay_reset_position(app: AppHandle, state: State<'_, AppState>) {
    windows::reset_overlay_position(&app, state.inner());
}

// ---------------------------------------------------------------------------------------
// Translation / system helpers
// ---------------------------------------------------------------------------------------

#[tauri::command]
pub fn translation_capabilities() -> TranslationCapabilities {
    translate::capabilities()
}

#[tauri::command]
pub fn clear_translation_cache(state: State<'_, AppState>) -> bool {
    state.translator().clear_cache();
    true
}

#[tauri::command]
pub fn reveal_in_folder(app: AppHandle, path: String) -> Result<(), ApiError> {
    app.opener()
        .reveal_item_in_dir(Path::new(&path))
        .map_err(|e| ApiError::internal(format!("cannot reveal {}: {e}", path)))
}

#[tauri::command]
pub fn open_in_browser(app: AppHandle, url: String) -> Result<(), ApiError> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(ApiError::invalid("only http(s) URLs can be opened"));
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| ApiError::internal(format!("cannot open URL: {e}")))
}

// ---------------------------------------------------------------------------------------
// Misc helpers exposed to the UI
// ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageCodeInfo {
    pub code: String,
    pub name: String,
}

#[tauri::command]
pub fn translation_languages(state: State<'_, AppState>) -> Vec<LanguageCodeInfo> {
    let locale = state.settings().ui_language;
    state
        .inner
        .store
        .translation_catalog_languages()
        .into_iter()
        .map(|code| LanguageCodeInfo {
            name: languages::display_language(&code, &locale),
            code,
        })
        .collect()
}

/// Returns the source kinds available in the built-in language list (for selectors).
#[tauri::command]
pub fn ui_languages() -> Vec<LanguageEntry> {
    languages::language_catalog()
}

/// Used by the live page for the "save live preferences" shortcut; also allows probing
/// whether a source kind is currently available.
#[tauri::command]
pub fn audio_sources() -> Vec<AudioDeviceInfo> {
    let lists = capture::list_devices();
    let mut out = Vec::new();
    out.extend(lists.microphones);
    out.extend(lists.system);
    out
}

#[allow(dead_code)]
fn _kind_marker(_: SourceKind) {}
