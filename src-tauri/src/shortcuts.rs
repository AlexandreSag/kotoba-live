//! Global keyboard shortcuts registered with the OS.
//!
//! Defaults (all configurable in Settings):
//! * `CommandOrControl+Shift+L` — start / stop live transcription
//! * `CommandOrControl+Shift+O` — show / hide the subtitle overlay
//! * `CommandOrControl+Shift+T` — toggle click-through on the overlay
//! * `CommandOrControl+Shift+K` — show / hide the main window

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::live::{self, LiveStartRequest};
use crate::state::AppState;
use crate::windows;

#[derive(Debug, Clone, Copy)]
enum Action {
    ToggleLive,
    ToggleOverlay,
    ToggleClickThrough,
    ToggleMain,
}

/// Re-register every shortcut from the current settings. Returns warnings for
/// accelerators that could not be registered (invalid or already taken by the OS).
pub fn register_all(app: &AppHandle, state: &AppState) -> Vec<String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let shortcuts = state.settings().shortcuts;
    let mut warnings = Vec::new();
    let entries = [
        ("toggleLive", shortcuts.toggle_live, Action::ToggleLive),
        (
            "toggleOverlay",
            shortcuts.toggle_overlay,
            Action::ToggleOverlay,
        ),
        (
            "toggleClickThrough",
            shortcuts.toggle_click_through,
            Action::ToggleClickThrough,
        ),
        ("toggleMain", shortcuts.toggle_main, Action::ToggleMain),
    ];
    for (name, accelerator, action) in entries {
        let accel = accelerator.trim();
        if accel.is_empty() {
            continue;
        }
        match gs.on_shortcut(accel, move |app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                handle(app, action);
            }
        }) {
            Ok(()) => {}
            Err(e) => warnings.push(format!("{name} ({accel}): {e}")),
        }
    }
    warnings
}

fn handle(app: &AppHandle, action: Action) {
    let state = app.state::<AppState>().inner().clone();
    match action {
        Action::ToggleLive => {
            if live::is_active(&state) {
                let _ = live::live_stop(app, &state);
            } else {
                let req = LiveStartRequest::from_settings(&state.settings().live);
                if let Err(e) = live::live_start(app.clone(), state.clone(), req) {
                    let _ = app.emit("shortcut://error", &e);
                }
            }
        }
        Action::ToggleOverlay => {
            if windows::overlay_state(&state).visible {
                let _ = windows::hide_overlay(app, &state);
            } else {
                let _ = windows::show_overlay(app, &state);
            }
        }
        Action::ToggleClickThrough => {
            let current = windows::overlay_state(&state).click_through;
            let _ = windows::set_click_through(app, &state, !current, true);
        }
        Action::ToggleMain => {
            if let Some(win) = app.get_webview_window("main") {
                let visible = win.is_visible().unwrap_or(false);
                let minimized = win.is_minimized().unwrap_or(false);
                if visible && !minimized {
                    let _ = win.hide();
                } else {
                    let _ = win.show();
                    let _ = win.unminimize();
                    let _ = win.set_focus();
                }
            }
        }
    }
}
