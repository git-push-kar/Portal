//! Portal pop-up notifications: a transparent, always-on-top window in the
//! bottom-right corner that stacks cards (received text/links, file requests,
//! progress). Created on first use; hidden when the stack is empty.

use std::sync::Mutex;

use serde_json::Value;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder,
};

pub const LABEL: &str = "toast";
const WIDTH: f64 = 380.0;
const MARGIN: f64 = 12.0;

#[derive(Default)]
pub struct ToastState {
    ready: Mutex<bool>,
    queue: Mutex<Vec<Value>>,
}

fn ensure(app: &AppHandle) -> Option<WebviewWindow> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Some(w);
    }
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("toast.html".into()))
        .title("Portal notifications")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focused(false)
        .visible(false)
        .inner_size(WIDTH, 120.0)
        .build()
        .ok()
}

/// Queues a card. `payload.type` selects the card kind in toast.js.
pub fn notify(app: &AppHandle, payload: Value) {
    let Some(state) = app.try_state::<ToastState>() else {
        return;
    };
    if ensure(app).is_none() {
        return;
    }
    if *state.ready.lock().unwrap() {
        let _ = app.emit_to(LABEL, "toast", payload);
    } else {
        state.queue.lock().unwrap().push(payload);
    }
}

#[tauri::command]
pub fn toast_ready(app: AppHandle, state: State<'_, ToastState>) {
    *state.ready.lock().unwrap() = true;
    for payload in state.queue.lock().unwrap().drain(..) {
        let _ = app.emit_to(LABEL, "toast", payload);
    }
}

/// Sizes the window to the card stack and pins it to the bottom-right of the
/// work area of the monitor the main window is on.
#[tauri::command]
pub fn toast_resize(app: AppHandle, height: f64) {
    let Some(window) = app.get_webview_window(LABEL) else {
        return;
    };
    let monitor = app
        .get_webview_window("main")
        .and_then(|m| m.current_monitor().ok().flatten())
        .or_else(|| window.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return;
    };
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let w = (WIDTH * scale) as u32;
    let h = ((height.max(40.0) + 2.0) * scale) as u32;
    let x = area.position.x + area.size.width as i32 - w as i32 - (MARGIN * scale) as i32;
    let y = area.position.y + area.size.height as i32 - h as i32 - (MARGIN * scale) as i32;
    let _ = window.set_size(PhysicalSize::new(w, h));
    let _ = window.set_position(PhysicalPosition::new(x, y));
    if !window.is_visible().unwrap_or(false) {
        let _ = window.show();
    }
}

#[tauri::command]
pub fn toast_hide(app: AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
}

#[tauri::command]
pub fn copy_text(text: String) -> Result<(), String> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(text))
        .map_err(|e| e.to_string())
}
