//! The panel (a frameless flyout anchored to the tray on Windows, a normal window on Linux) and
//! the optional always-on-top mini readout (Windows).

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, Rect, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};
use tracker_core::brand;
use tracker_core::status::StatusDocument;

pub const PANEL: &str = "flyout";
pub const MINI: &str = "mini";
const PANEL_W: f64 = 380.0;
const PANEL_H: f64 = 580.0;
const MINI_W: f64 = 248.0;
const MARGIN: i32 = 12;

/// When the flyout was last hidden by losing focus. Clicking the tray icon first blurs the
/// flyout (hiding it) and then delivers the click; without this the click would reopen it.
static LAST_BLUR_HIDE: Mutex<Option<Instant>> = Mutex::new(None);

fn flyout_mode() -> bool {
    cfg!(windows)
}

fn ensure_panel(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(w) = app.get_webview_window(PANEL) {
        return Ok(w);
    }
    let url = WebviewUrl::App("index.html?view=panel".into());
    let mut b = WebviewWindowBuilder::new(app, PANEL, url)
        .title(brand::APP_NAME)
        .inner_size(PANEL_W, PANEL_H)
        .visible(false);
    if flyout_mode() {
        b = b
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .transparent(true)
            .shadow(true);
    } else {
        b = b.resizable(true).min_inner_size(340.0, 420.0).center();
    }
    let w = b.build()?;
    let w2 = w.clone();
    w.on_window_event(move |e| match e {
        WindowEvent::Focused(false) if flyout_mode() => {
            if let Ok(mut t) = LAST_BLUR_HIDE.lock() {
                *t = Some(Instant::now());
            }
            let _ = w2.hide();
        }
        WindowEvent::CloseRequested { api, .. } => {
            // Keep the window (and its state) around; the app lives in the tray.
            api.prevent_close();
            let _ = w2.hide();
        }
        _ => {}
    });
    Ok(w)
}

/// Place the flyout next to the tray icon, inside the monitor's work area (above a bottom
/// taskbar, below a top one, clamped horizontally).
fn position_flyout(w: &WebviewWindow, anchor: Option<Rect>) {
    let scale = w.scale_factor().unwrap_or(1.0);
    let size = w.outer_size().unwrap_or_default();
    let (ww, wh) = (size.width as i32, size.height as i32);
    let (ax, ay, aw, ah) = match anchor {
        Some(r) => {
            let p = r.position.to_physical::<f64>(scale);
            let s = r.size.to_physical::<f64>(scale);
            (p.x as i32, p.y as i32, s.width as i32, s.height as i32)
        }
        None => match w.cursor_position() {
            Ok(c) => (c.x as i32, c.y as i32, 1, 1),
            Err(_) => (i32::MAX / 2, i32::MAX / 2, 1, 1),
        },
    };
    let monitor = w
        .monitor_from_point(ax as f64, ay as f64)
        .ok()
        .flatten()
        .or_else(|| w.primary_monitor().ok().flatten());
    let Some(m) = monitor else {
        let _ = w.center();
        return;
    };
    let wa = m.work_area();
    let (left, top) = (wa.position.x, wa.position.y);
    let (right, bottom) = (left + wa.size.width as i32, top + wa.size.height as i32);
    let cx = ax + aw / 2;
    let x = (cx - ww / 2).clamp(left + MARGIN, (right - ww - MARGIN).max(left + MARGIN));
    let taskbar_at_top = ay + ah / 2 < top + (bottom - top) / 2 && anchor.is_some();
    let y = if taskbar_at_top {
        top + MARGIN
    } else {
        bottom - wh - MARGIN
    };
    let _ = w.set_position(PhysicalPosition::new(x, y));
}

pub fn show_panel(app: &AppHandle, anchor: Option<Rect>) {
    let Ok(w) = ensure_panel(app) else { return };
    if flyout_mode() {
        position_flyout(&w, anchor);
    }
    let _ = w.show();
    let _ = w.unminimize();
    let _ = w.set_focus();
    let _ = app.emit_to(PANEL, "navigate", "status");
}

pub fn toggle_panel(app: &AppHandle, anchor: Option<Rect>) {
    let visible = app
        .get_webview_window(PANEL)
        .map(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(true))
        .unwrap_or(false);
    let just_hidden = LAST_BLUR_HIDE
        .lock()
        .ok()
        .and_then(|t| *t)
        .map(|t| t.elapsed() < Duration::from_millis(350))
        .unwrap_or(false);
    if visible {
        if let Some(w) = app.get_webview_window(PANEL) {
            let _ = w.hide();
        }
    } else if !just_hidden {
        show_panel(app, anchor);
    }
}

pub fn show_settings(app: &AppHandle) {
    show_panel(app, None);
    let _ = app.emit_to(PANEL, "navigate", "settings");
}

fn mini_height(doc: Option<&StatusDocument>) -> f64 {
    let rows = doc.map(|d| d.accounts.len().max(1)).unwrap_or(1) as f64;
    16.0 + rows * 24.0
}

/// Small always-on-top readout docked above the tray area (Windows).
pub fn toggle_mini(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MINI) {
        if w.is_visible().unwrap_or(false) {
            let _ = w.hide();
        } else {
            let _ = w.show();
        }
        return;
    }
    let doc = app
        .state::<crate::AppState>()
        .last
        .lock()
        .ok()
        .and_then(|d| d.clone());
    let h = mini_height(doc.as_ref());
    let built =
        WebviewWindowBuilder::new(app, MINI, WebviewUrl::App("index.html?view=mini".into()))
            .title(format!("{} mini", brand::APP_NAME))
            .inner_size(MINI_W, h)
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .transparent(true)
            .shadow(false)
            .focused(false)
            .visible(false)
            .build();
    let Ok(w) = built else { return };
    if let Ok(Some(m)) = w.primary_monitor() {
        let wa = m.work_area();
        let size = w.outer_size().unwrap_or_default();
        let x = wa.position.x + wa.size.width as i32 - size.width as i32 - MARGIN;
        let y = wa.position.y + wa.size.height as i32 - size.height as i32 - MARGIN / 2;
        let _ = w.set_position(PhysicalPosition::new(x, y));
    }
    let _ = w.show();
}

/// Grow or shrink the mini readout with the number of accounts.
pub fn update_mini_size(app: &AppHandle, doc: &StatusDocument) {
    if let Some(w) = app.get_webview_window(MINI) {
        let _ = w.set_size(LogicalSize::new(MINI_W, mini_height(Some(doc))));
    }
}
