//! Per-OS facts and the global shortcut.

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tracker_core::icon::IconTheme;

use crate::AppState;

pub const SHORTCUT_LABEL: &str = "Ctrl+Shift+U";

#[derive(Debug, Clone, Serialize)]
pub struct PlatformInfo {
    /// "windows" | "linux" | "macos"
    pub os: &'static str,
    /// Running in a Wayland session (global shortcuts unavailable; see DECISIONS.md).
    pub wayland: bool,
    /// `XDG_CURRENT_DESKTOP` on Linux, e.g. "GNOME", "KDE", "XFCE".
    pub desktop: Option<String>,
    /// The tray delivers click events (Windows). On Linux AppIndicator it delivers menus only.
    pub tray_click_events: bool,
    /// A frameless flyout anchored to the tray is used (Windows); Linux uses a normal window.
    pub flyout: bool,
}

impl PlatformInfo {
    pub fn detect() -> Self {
        let os = if cfg!(windows) {
            "windows"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        };
        let wayland = cfg!(target_os = "linux")
            && (std::env::var("XDG_SESSION_TYPE")
                .map(|v| v.eq_ignore_ascii_case("wayland"))
                .unwrap_or(false)
                || std::env::var_os("WAYLAND_DISPLAY").is_some());
        Self {
            os,
            wayland,
            desktop: std::env::var("XDG_CURRENT_DESKTOP").ok(),
            tray_click_events: !cfg!(target_os = "linux"),
            flyout: cfg!(windows),
        }
    }
}

fn shortcut() -> Shortcut {
    Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyU)
}

pub fn shortcut_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, sc, event| {
            if sc == &shortcut() && event.state() == ShortcutState::Pressed {
                crate::windows::toggle_panel(app, None);
            }
        })
        .build()
}

/// Register Ctrl+Shift+U. On Wayland, global key grabs are not available to apps; the panel
/// is reachable from the tray menu and via `tracker-desktop --toggle`, which users can bind to
/// a desktop-environment shortcut.
pub fn register_shortcut(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.platform.wayland {
        log::info!("Wayland session: skipping global shortcut");
        return;
    }
    let ok = match app.global_shortcut().register(shortcut()) {
        Ok(()) => true,
        Err(e) => {
            log::warn!("could not register {SHORTCUT_LABEL}: {e}");
            false
        }
    };
    if let Ok(mut r) = state.shortcut_registered.lock() {
        *r = ok;
    };
}

/// Whether the taskbar / panel is dark, to pick tray icon colours.
pub fn taskbar_theme() -> IconTheme {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let out = std::process::Command::new("reg")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                "/v",
                "SystemUsesLightTheme",
            ])
            .creation_flags(0x0800_0000)
            .output();
        if let Ok(o) = out {
            if String::from_utf8_lossy(&o.stdout).contains("0x1") {
                return IconTheme::Light;
            }
        }
        IconTheme::Dark
    }
    #[cfg(not(windows))]
    {
        // GNOME's top bar and most KDE/XFCE panels are dark by default.
        IconTheme::Dark
    }
}
