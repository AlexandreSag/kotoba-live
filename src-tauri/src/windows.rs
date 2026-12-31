//! Native window helpers for the transparent always-on-top overlay and the main window.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Position};

use crate::error::ApiError;
use crate::state::AppState;

const OVERLAY_WIDTH: f64 = 1040.0;
const OVERLAY_HEIGHT: f64 = 230.0;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayState {
    pub visible: bool,
    pub click_through: bool,
}

pub fn emit_overlay_state(app: &AppHandle, state: &AppState) {
    let payload = match state.inner.overlay.lock() {
        Ok(o) => OverlayState {
            visible: o.visible,
            click_through: o.click_through,
        },
        Err(_) => OverlayState {
            visible: false,
            click_through: false,
        },
    };
    let _ = app.emit("overlay://state", payload);
}

/// Show the overlay without stealing focus; position it bottom-center on first use.
pub fn show_overlay(app: &AppHandle, state: &AppState) -> Result<(), ApiError> {
    let win = app
        .get_webview_window("overlay")
        .ok_or_else(|| ApiError::internal("overlay window is not available"))?;
    let (positioned, click_through) = {
        let mut o = state
            .inner
            .overlay
            .lock()
            .map_err(|_| ApiError::internal("overlay lock poisoned"))?;
        let first = !o.positioned;
        if first {
            o.positioned = true;
        }
        (first, o.click_through)
    };
    if positioned {
        position_bottom_center(app, &win);
    }
    let _ = win.set_always_on_top(true);
    win.show()
        .map_err(|e| ApiError::internal(format!("cannot show overlay: {e}")))?;
    win.set_ignore_cursor_events(click_through)
        .map_err(|e| ApiError::internal(format!("cannot configure overlay clicks: {e}")))?;
    if let Ok(mut o) = state.inner.overlay.lock() {
        o.visible = true;
    }
    emit_overlay_state(app, state);
    Ok(())
}

/// Hide the overlay (it stays alive so subtitles appear instantly next time).
pub fn hide_overlay(app: &AppHandle, state: &AppState) -> Result<(), ApiError> {
    let win = app
        .get_webview_window("overlay")
        .ok_or_else(|| ApiError::internal("overlay window is not available"))?;
    let _ = win.hide();
    if let Ok(mut o) = state.inner.overlay.lock() {
        o.visible = false;
    }
    emit_overlay_state(app, state);
    Ok(())
}

/// Enable/disable click-through on the overlay.
pub fn set_click_through(
    app: &AppHandle,
    state: &AppState,
    enabled: bool,
    persist: bool,
) -> Result<(), ApiError> {
    let win = app
        .get_webview_window("overlay")
        .ok_or_else(|| ApiError::internal("overlay window is not available"))?;
    win.set_ignore_cursor_events(enabled)
        .map_err(|e| ApiError::internal(format!("cannot set click-through: {e}")))?;
    if let Ok(mut o) = state.inner.overlay.lock() {
        o.click_through = enabled;
    }
    if persist {
        let updated = {
            let mut s = state
                .inner
                .settings
                .write()
                .map_err(|_| ApiError::internal("settings lock poisoned"))?;
            s.overlay_click_through = enabled;
            s.clone()
        };
        let _ = updated.save(&state.inner.settings_path);
        let _ = app.emit("settings://changed", &updated);
    }
    emit_overlay_state(app, state);
    Ok(())
}

pub fn overlay_state(state: &AppState) -> OverlayState {
    match state.inner.overlay.lock() {
        Ok(o) => OverlayState {
            visible: o.visible,
            click_through: o.click_through,
        },
        Err(_) => OverlayState {
            visible: false,
            click_through: false,
        },
    }
}

/// Reset overlay placement to bottom-center on the monitor hosting the main window.
pub fn reset_overlay_position(app: &AppHandle, state: &AppState) {
    if let Some(win) = app.get_webview_window("overlay") {
        position_bottom_center(app, &win);
        if let Ok(mut o) = state.inner.overlay.lock() {
            o.positioned = true;
        }
    }
}

fn position_bottom_center(app: &AppHandle, win: &tauri::WebviewWindow) {
    let monitor = app
        .get_webview_window("main")
        .and_then(|m| m.current_monitor().ok().flatten())
        .or_else(|| win.current_monitor().ok().flatten())
        .or_else(|| win.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else { return };
    let scale = monitor.scale_factor();
    // Before the window is mapped, some windowing systems report a 0×0 outer size.
    // Fall back to the configured logical dimensions (1040×230) in that case.
    let size = win
        .outer_size()
        .ok()
        .filter(|s| s.width > 0 && s.height > 0)
        .unwrap_or_else(|| {
            PhysicalSize::new(
                (OVERLAY_WIDTH * scale).round() as u32,
                (OVERLAY_HEIGHT * scale).round() as u32,
            )
        });
    let margin = (72.0 * scale) as i32;
    let mpos = monitor.position();
    let msize = monitor.size();
    let x = mpos.x + ((msize.width as i32 - size.width as i32) / 2).max(0);
    let y = mpos.y + (msize.height as i32 - size.height as i32 - margin).max(0);
    let _ = win.set_position(Position::Physical(PhysicalPosition::new(x, y)));
}
