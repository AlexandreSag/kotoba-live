//! Shared application state: settings, history, model store, translation engine,
//! download registry, running jobs and live session.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

use kotoba_core::audio::Ffmpeg;
use kotoba_core::history::HistoryStore;
use kotoba_core::models::{DownloadProgress, ModelStore};
use kotoba_core::settings::AppSettings;
use kotoba_core::translate::{TranslationConfig, TranslationEngine};
use kotoba_core::types::LiveSnapshot;
use tauri::{AppHandle, Manager};

use crate::error::ApiError;

/// Cheap-to-clone handle managed by Tauri.
#[derive(Clone)]
pub struct AppState {
    pub inner: Arc<AppStateInner>,
}

pub struct AppStateInner {
    pub data_dir: PathBuf,
    pub models_dir: PathBuf,
    pub recordings_dir: PathBuf,
    pub settings_path: PathBuf,
    pub history: HistoryStore,
    pub store: ModelStore,
    pub settings: RwLock<AppSettings>,
    pub translator: RwLock<Arc<TranslationEngine>>,
    /// Active model downloads, keyed by pack id.
    pub downloads: Mutex<HashMap<String, DownloadJob>>,
    /// Running cancellable jobs, keyed by job id.
    pub jobs: Mutex<HashMap<String, Arc<AtomicBool>>>,
    pub live: Mutex<LiveState>,
    pub overlay: Mutex<OverlayRuntime>,
    ffmpeg: Mutex<Option<Ffmpeg>>,
}

pub struct DownloadJob {
    pub cancel: Arc<AtomicBool>,
    pub progress: Option<DownloadProgress>,
}

pub struct LiveState {
    pub snapshot: LiveSnapshot,
    /// Set while a live session worker is active. The worker clears it when done.
    pub stop: Option<Arc<AtomicBool>>,
}

pub struct OverlayRuntime {
    pub visible: bool,
    pub click_through: bool,
    pub positioned: bool,
}

impl LiveState {
    pub fn is_active(&self) -> bool {
        self.stop.is_some()
            || matches!(
                self.snapshot.status,
                kotoba_core::types::LiveStatus::Starting
                    | kotoba_core::types::LiveStatus::DetectingLanguage
                    | kotoba_core::types::LiveStatus::Listening
                    | kotoba_core::types::LiveStatus::Stopping
            )
    }
}

impl AppState {
    /// Initialise state from the Tauri app handle (data directory, settings, databases).
    pub fn initialize(app: &AppHandle) -> Result<Self, String> {
        let data_dir = if let Ok(dir) = std::env::var("KOTOBA_DATA_DIR") {
            if !dir.trim().is_empty() {
                PathBuf::from(dir)
            } else {
                default_data_dir(app)?
            }
        } else {
            default_data_dir(app)?
        };
        let models_dir = data_dir.join("models");
        let recordings_dir = data_dir.join("recordings");
        std::fs::create_dir_all(&models_dir)
            .map_err(|e| format!("cannot create models dir: {e}"))?;
        std::fs::create_dir_all(&recordings_dir)
            .map_err(|e| format!("cannot create recordings dir: {e}"))?;
        let settings_path = data_dir.join("settings.json");
        let settings = AppSettings::load(&settings_path);
        // Persist defaults on first launch so users can inspect the file.
        if !settings_path.exists() {
            let _ = settings.save(&settings_path);
        }
        let history = HistoryStore::open(&data_dir.join("history.sqlite"))
            .map_err(|e| format!("cannot open history: {e}"))?;
        let store = ModelStore::new(models_dir.clone());
        let translator = Arc::new(TranslationEngine::new(
            store.clone(),
            TranslationConfig::from(&settings.translation),
        ));
        let click_through = settings.overlay_click_through;
        let inner = Arc::new(AppStateInner {
            data_dir,
            models_dir,
            recordings_dir,
            settings_path,
            history,
            store,
            settings: RwLock::new(settings),
            translator: RwLock::new(translator),
            downloads: Mutex::new(HashMap::new()),
            jobs: Mutex::new(HashMap::new()),
            live: Mutex::new(LiveState {
                snapshot: LiveSnapshot::default(),
                stop: None,
            }),
            overlay: Mutex::new(OverlayRuntime {
                visible: false,
                click_through,
                positioned: false,
            }),
            ffmpeg: Mutex::new(None),
        });
        Ok(Self { inner })
    }

    pub fn settings(&self) -> AppSettings {
        self.inner
            .settings
            .read()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    pub fn translator(&self) -> Arc<TranslationEngine> {
        self.inner
            .translator
            .read()
            .map(|t| t.clone())
            .unwrap_or_else(|_| {
                Arc::new(TranslationEngine::new(
                    self.inner.store.clone(),
                    TranslationConfig::default(),
                ))
            })
    }

    /// Rebuild the translation engine after a settings or model-catalog change.
    pub fn rebuild_translator(&self) {
        let cfg = TranslationConfig::from(&self.settings().translation);
        if let Ok(mut guard) = self.inner.translator.write() {
            *guard = Arc::new(TranslationEngine::new(self.inner.store.clone(), cfg));
        }
    }

    /// Locate (and cache) FFmpeg binaries.
    pub fn ffmpeg(&self) -> Result<Ffmpeg, ApiError> {
        let mut guard = self
            .inner
            .ffmpeg
            .lock()
            .map_err(|_| ApiError::internal("ffmpeg lock poisoned"))?;
        if let Some(ff) = guard.as_ref() {
            return Ok(ff.clone());
        }
        let ff = Ffmpeg::discover().map_err(ApiError::from)?;
        *guard = Some(ff.clone());
        Ok(ff)
    }

    pub fn snapshot(&self) -> LiveSnapshot {
        self.inner
            .live
            .lock()
            .map(|l| l.snapshot.clone())
            .unwrap_or_default()
    }

    pub fn register_job(&self, job_id: &str) -> Result<Arc<AtomicBool>, ApiError> {
        let mut jobs = self
            .inner
            .jobs
            .lock()
            .map_err(|_| ApiError::internal("jobs lock poisoned"))?;
        if jobs.contains_key(job_id) {
            return Err(ApiError::invalid(format!(
                "job {job_id} is already running"
            )));
        }
        let flag = Arc::new(AtomicBool::new(false));
        jobs.insert(job_id.to_string(), flag.clone());
        Ok(flag)
    }

    pub fn finish_job(&self, job_id: &str) {
        if let Ok(mut jobs) = self.inner.jobs.lock() {
            jobs.remove(job_id);
        }
    }

    pub fn cancel_job(&self, job_id: &str) -> bool {
        if let Ok(jobs) = self.inner.jobs.lock() {
            if let Some(flag) = jobs.get(job_id) {
                flag.store(true, std::sync::atomic::Ordering::Relaxed);
                return true;
            }
        }
        false
    }
}

fn default_data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map_err(|e| format!("cannot resolve app data dir: {e}"))
}
