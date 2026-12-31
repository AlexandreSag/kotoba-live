//! In-app updates powered by `tauri-plugin-updater`.
//!
//! The update feed is the public `latest.json` asset published on GitHub Releases by the
//! release workflow (`includeUpdaterJson`). Every installer is signed with the minisign
//! key whose public half is embedded in `tauri.conf.json`; the updater verifies the
//! signature before installing anything. Updates are never installed silently: the UI
//! asks the user first (and `auto` only checks in the background).

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Updater, UpdaterExt};

use crate::error::ApiError;
use crate::state::AppState;

/// Description of an available update, returned to the UI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub current_version: String,
    pub date: Option<String>,
    pub notes: Option<String>,
}

/// Result of checking the update feed.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    /// The newer release, or `None` when the app is up to date.
    pub update: Option<UpdateInfo>,
    /// `true` when this build can install an update in place.
    pub can_install: bool,
}

/// Progress event emitted on `update://progress` while installing an update.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    /// `downloading`, `installing` or `restarting`.
    pub stage: String,
    pub downloaded: u64,
    pub total: Option<u64>,
}

/// Serialises installs: only one download/install may run at a time.
static INSTALLING: AtomicBool = AtomicBool::new(false);

struct InstallGuard;

impl Drop for InstallGuard {
    fn drop(&mut self) {
        INSTALLING.store(false, Ordering::SeqCst);
    }
}

fn install_guard() -> Result<InstallGuard, ApiError> {
    if INSTALLING.swap(true, Ordering::SeqCst) {
        return Err(ApiError::new(
            "update_busy",
            "an update is already being installed",
        ));
    }
    Ok(InstallGuard)
}

fn map_updater_error(err: tauri_plugin_updater::Error) -> ApiError {
    use tauri_plugin_updater::Error as E;
    let code = match &err {
        E::Reqwest(_) | E::Network(_) | E::ReleaseNotFound => "update_unreachable",
        E::Minisign(_) | E::Base64(_) | E::SignatureUtf8(_) => "update_signature",
        _ => "update_failed",
    };
    ApiError::new(code, err.to_string())
}

fn summarize(update: &tauri_plugin_updater::Update) -> UpdateInfo {
    UpdateInfo {
        version: update.version.clone(),
        current_version: update.current_version.clone(),
        date: update.date.map(|d| d.to_string()),
        notes: update.body.clone(),
    }
}

/// Build the updater with a hook that stops an active live session and lets it flush its
/// recording before the Windows installer takes over (the plugin exits the process right
/// after launching the installer).
fn build_updater(app: &AppHandle) -> Result<Updater, ApiError> {
    let state = app.state::<AppState>().inner().clone();
    app.updater_builder()
        .on_before_exit(move || {
            let active = state
                .inner
                .live
                .lock()
                .ok()
                .and_then(|live| live.stop.clone());
            if let Some(flag) = active {
                flag.store(true, Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(900));
            }
        })
        .build()
        .map_err(map_updater_error)
}

/// Check the configured update endpoint. Safe to call in the background.
#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<UpdateCheck, ApiError> {
    let updater = build_updater(&app)?;
    let update = updater.check().await.map_err(map_updater_error)?;
    Ok(UpdateCheck {
        update: update.as_ref().map(summarize),
        can_install: true,
    })
}

/// Re-check the feed, then download, verify and install the update. Emits
/// `update://progress` events. On Windows the NSIS installer relaunches the app; on other
/// platforms the app restarts itself once the new version is in place.
#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<UpdateInfo, ApiError> {
    let _guard = install_guard()?;
    let updater = build_updater(&app)?;
    let update = updater
        .check()
        .await
        .map_err(map_updater_error)?
        .ok_or_else(|| ApiError::new("update_none", "no update is available"))?;
    let info = summarize(&update);

    let progress_handle = app.clone();
    let mut downloaded: u64 = 0;
    let finish_handle = app.clone();
    update
        .download_and_install(
            move |chunk_length, content_length| {
                downloaded = downloaded.saturating_add(chunk_length as u64);
                let _ = progress_handle.emit(
                    "update://progress",
                    UpdateProgress {
                        stage: "downloading".into(),
                        downloaded,
                        total: content_length,
                    },
                );
            },
            move || {
                let _ = finish_handle.emit(
                    "update://progress",
                    UpdateProgress {
                        stage: "installing".into(),
                        downloaded: 0,
                        total: None,
                    },
                );
            },
        )
        .await
        .map_err(map_updater_error)?;

    let _ = app.emit(
        "update://progress",
        UpdateProgress {
            stage: "restarting".into(),
            downloaded: 0,
            total: None,
        },
    );
    // On Windows `download_and_install` launches the NSIS installer and exits this
    // process (the installer restarts the new version), so this only runs elsewhere.
    #[cfg(target_os = "windows")]
    {
        Ok(info)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = info;
        app.restart();
    }
}
