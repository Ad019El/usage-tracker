//! Commands the web UI may call. The UI gets no filesystem, shell or network access of its own.

use serde::Serialize;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_opener::OpenerExt;
use tracker_core::brand;
use tracker_core::config::Config;
use tracker_core::status::StatusDocument;

use crate::{platform::PlatformInfo, AppState};

#[tauri::command]
pub fn get_status(state: State<'_, AppState>) -> Option<StatusDocument> {
    state.last.lock().ok().and_then(|d| d.clone())
}

#[tauri::command]
pub fn refresh_now(state: State<'_, AppState>) {
    state.refresh_soon();
}

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> Config {
    state
        .engine
        .lock()
        .map(|e| e.config().clone())
        .unwrap_or_default()
}

#[tauri::command]
pub fn set_config(
    app: AppHandle,
    state: State<'_, AppState>,
    config: Config,
) -> Result<Config, String> {
    let saved = {
        let mut e = state.engine.lock().map_err(|e| e.to_string())?;
        e.set_config(config).map_err(|e| e.to_string())?;
        e.config().clone()
    };
    let saved = if crate::store::is_store_build() {
        apply_store_startup(&state, saved)?
    } else {
        sync_autostart(&app);
        saved
    };
    state.refresh_soon();
    Ok(saved)
}

/// Store build: ask Windows to follow the "Start at login" toggle, then store what Windows
/// actually did, so the toggle shows the truth (the user can turn the task off in Windows,
/// after which only they can turn it back on there).
fn apply_store_startup(state: &State<'_, AppState>, saved: Config) -> Result<Config, String> {
    let now = crate::store::startup_state();
    let result = if now.is_on() == saved.autostart {
        now
    } else {
        crate::store::set_startup(saved.autostart)
    };
    if result.is_on() == saved.autostart {
        return Ok(saved);
    }
    let mut e = state.engine.lock().map_err(|e| e.to_string())?;
    let mut c = saved;
    c.autostart = result.is_on();
    e.set_config(c).map_err(|e| e.to_string())?;
    Ok(e.config().clone())
}

#[derive(Serialize)]
pub struct PlatformReply {
    #[serde(flatten)]
    info: PlatformInfo,
    shortcut_registered: bool,
    shortcut_label: &'static str,
    updater_compiled_in: bool,
    /// Built for the Microsoft Store package.
    store_build: bool,
    /// Store build: why "Start at login" cannot follow the toggle (set in Windows or by policy).
    autostart_note: Option<&'static str>,
}

#[tauri::command]
pub fn get_platform(state: State<'_, AppState>) -> PlatformReply {
    PlatformReply {
        info: state.platform.clone(),
        shortcut_registered: *state
            .shortcut_registered
            .lock()
            .unwrap_or_else(|p| p.into_inner()),
        shortcut_label: crate::platform::SHORTCUT_LABEL,
        updater_compiled_in: crate::updater::compiled_in(),
        store_build: crate::store::is_store_build(),
        autostart_note: if crate::store::is_store_build() {
            crate::store::startup_state().note()
        } else {
            None
        },
    }
}

#[derive(Serialize)]
pub struct AppInfo {
    name: &'static str,
    version: &'static str,
    domain: &'static str,
    support_email: &'static str,
    data_dir: String,
}

#[tauri::command]
pub fn app_info(state: State<'_, AppState>) -> AppInfo {
    let data_dir = state
        .engine
        .lock()
        .map(|e| e.paths.root.display().to_string())
        .unwrap_or_default();
    AppInfo {
        name: brand::APP_NAME,
        version: brand::VERSION,
        domain: brand::DOMAIN,
        support_email: brand::SUPPORT_EMAIL,
        data_dir,
    }
}

/// Open our own site or a support email in the default browser / mail app. Other URLs are
/// refused so the web UI cannot be used to open arbitrary links.
pub fn open_url(app: &AppHandle, url: &str) -> Result<(), String> {
    let site = format!("https://{}/", brand::DOMAIN);
    let mail = format!("mailto:{}", brand::SUPPORT_EMAIL);
    let allowed = url.starts_with(&site)
        || url == site.trim_end_matches('/')
        || url.starts_with(&mail)
        || url.starts_with(&format!("https://{}#", brand::DOMAIN));
    if !allowed {
        return Err("link not allowed".into());
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_external(app: AppHandle, url: String) -> Result<(), String> {
    open_url(&app, &url)
}

#[tauri::command]
pub fn hide_window(window: WebviewWindow) {
    let _ = window.hide();
}

#[tauri::command]
pub fn show_panel(app: AppHandle) {
    crate::windows::show_panel(&app, None);
}

#[tauri::command]
pub fn open_settings(app: AppHandle) {
    crate::windows::show_settings(&app);
}

#[tauri::command]
pub fn install_update(app: AppHandle) {
    crate::updater::install(app);
}

#[tauri::command]
pub fn quit(app: AppHandle) {
    app.exit(0);
}

/// Make the OS autostart entry match the setting (Windows: HKCU Run key; Linux:
/// ~/.config/autostart/*.desktop). Store build: the setting follows the package's startup task
/// instead, which the user can also change in Windows Settings, so Windows wins.
pub fn sync_autostart(app: &AppHandle) {
    if crate::store::is_store_build() {
        adopt_store_startup(app);
        return;
    }
    let want = app
        .state::<AppState>()
        .engine
        .lock()
        .map(|e| e.config().autostart)
        .unwrap_or(false);
    let al = app.autolaunch();
    let have = al.is_enabled().unwrap_or(false);
    let r = match (want, have) {
        (true, false) => al.enable(),
        (false, true) => al.disable(),
        _ => Ok(()),
    };
    if let Err(e) = r {
        log::warn!("autostart: {e}");
    }
}

/// Store build, at launch: copy Windows' startup-task state into the setting.
fn adopt_store_startup(app: &AppHandle) {
    let on = crate::store::startup_state().is_on();
    let state = app.state::<AppState>();
    let Ok(mut e) = state.engine.lock() else {
        return;
    };
    if e.config().autostart != on {
        let mut c = e.config().clone();
        c.autostart = on;
        if let Err(err) = e.set_config(c) {
            log::warn!("autostart: {err}");
        }
    }
}

#[derive(Serialize)]
pub struct TrayPreview {
    size: u32,
    /// RGBA pixels, row by row.
    rgba: Vec<u8>,
    tooltip: String,
}

/// Draws a tray icon for the Settings preview, with the latest usage.
#[tauri::command]
pub fn tray_preview(
    state: State<'_, AppState>,
    icon: tracker_core::config::TrayIconSettings,
) -> TrayPreview {
    let doc = state.last.lock().ok().and_then(|d| d.clone());
    let img = crate::tray::icon_image(doc.as_ref(), &icon, 64);
    let tooltip = doc
        .as_ref()
        .map(|d| tracker_core::tray::resolve(d, &icon, chrono::Utc::now()).tooltip)
        .unwrap_or_default();
    TrayPreview {
        size: img.width(),
        rgba: img.rgba().to_vec(),
        tooltip,
    }
}
