//! Kotoba Live desktop application (Tauri 2 backend).

mod capture;
mod commands;
mod error;
mod jobs;
mod live;
mod shortcuts;
mod state;
mod trace;
mod updater;
mod windows;

use std::sync::atomic::Ordering;
use std::time::Duration;

use tauri::{Manager, WindowEvent};

use crate::state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let handle = app.handle().clone();
            let state = AppState::initialize(&handle)
                .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            let settings = state.settings();
            app.manage(state.clone());

            // Restore overlay behaviour from settings.
            if let Some(overlay) = app.get_webview_window("overlay") {
                let _ = overlay.set_always_on_top(true);
                let _ = overlay.set_ignore_cursor_events(settings.overlay_click_through);
            }
            let _ = shortcuts::register_all(&handle, &state);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                match window.label() {
                    "main" => {
                        // Give an active live session a moment to flush its recording.
                        api.prevent_close();
                        let app = window.app_handle().clone();
                        let state = app.state::<AppState>().inner().clone();
                        std::thread::spawn(move || {
                            let active = state.inner.live.lock().ok().and_then(|l| l.stop.clone());
                            if let Some(flag) = active {
                                flag.store(true, Ordering::Relaxed);
                                std::thread::sleep(Duration::from_millis(900));
                            }
                            app.exit(0);
                        });
                    }
                    "overlay" => {
                        // The overlay is hidden rather than destroyed.
                        api.prevent_close();
                        let app = window.app_handle().clone();
                        let state = app.state::<AppState>().inner().clone();
                        let _ = windows::hide_overlay(&app, &state);
                    }
                    _ => {}
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_bootstrap,
            commands::settings_get,
            commands::settings_update,
            commands::models_list,
            commands::model_install,
            commands::model_cancel,
            commands::model_remove,
            commands::history_list,
            commands::history_get,
            commands::history_delete,
            commands::history_clear,
            commands::history_stats,
            commands::save_transcript,
            commands::probe_media,
            commands::transcribe_file,
            commands::burn_subtitles,
            commands::cancel_job,
            commands::export_transcript,
            commands::live_start,
            commands::live_stop,
            commands::live_snapshot,
            commands::audio_list_devices,
            commands::overlay_set_visible,
            commands::overlay_set_click_through,
            commands::overlay_get_state,
            commands::overlay_reset_position,
            commands::translation_capabilities,
            commands::clear_translation_cache,
            commands::reveal_in_folder,
            commands::open_in_browser,
            commands::translation_languages,
            commands::ui_languages,
            commands::audio_sources,
            updater::update_check,
            updater::update_install,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Kotoba Live")
        .run(|_app_handle, _event| {});
}
