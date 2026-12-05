//! Tray / taskbar app. All data work happens in `tracker-core`; this crate wires it to the tray,
//! windows, notifications, autostart, the global shortcut and the updater.
//!
//! Platform behaviour (see docs/DECISIONS.md, "Spike"):
//! * Windows: left-click toggles a frameless flyout above the tray icon, right-click opens the
//!   menu. An optional always-on-top mini readout can sit beside the tray.
//! * Linux (AppIndicator / StatusNotifierItem): the tray gives a menu only, no click events, so
//!   the menu itself carries the readouts and an "Open panel" item. The icon label shows the
//!   percentage on panels that support labels (GNOME AppIndicator extension, KDE).

mod commands;
mod notify;
mod platform;
mod store;
mod tray;
mod updater;
mod windows;

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::Duration;

use chrono::Utc;
use tauri::{AppHandle, Emitter, Manager, RunEvent};
use tracker_core::engine::{Engine, RefreshOptions};
use tracker_core::paths::Paths;
use tracker_core::status::StatusDocument;

/// Messages for the background refresh worker.
pub enum WorkerMsg {
    RefreshNow,
}

pub struct AppState {
    pub engine: Mutex<Engine>,
    pub last: Mutex<Option<StatusDocument>>,
    pub worker: Mutex<Sender<WorkerMsg>>,
    pub platform: platform::PlatformInfo,
    pub shortcut_registered: Mutex<bool>,
    pub update: Mutex<Option<updater::PendingUpdate>>,
}

impl AppState {
    pub fn refresh_soon(&self) {
        if let Ok(tx) = self.worker.lock() {
            let _ = tx.send(WorkerMsg::RefreshNow);
        }
    }
}

/// Run one refresh: scan, update tray, fire notifications, notify the UI.
pub fn refresh(app: &AppHandle) {
    let state = app.state::<AppState>();
    let (out, cfg) = {
        let mut engine = state.engine.lock().unwrap_or_else(|p| p.into_inner());
        let out = engine.refresh(Utc::now(), RefreshOptions::APP);
        (out, engine.config().clone())
    };
    if let Ok(mut last) = state.last.lock() {
        *last = Some(out.status.clone());
    }
    tray::update(app, &out.status, &cfg);
    windows::update_mini_size(app, &out.status);
    for alert in &out.alerts {
        notify::show(app, &alert.title, &alert.body, cfg.alerts.sound);
    }
    let _ = app.emit("status", &out.status);
}

fn spawn_worker(app: AppHandle, rx: Receiver<WorkerMsg>) {
    std::thread::Builder::new()
        .name("refresh".into())
        .spawn(move || loop {
            refresh(&app);
            let secs = {
                let state = app.state::<AppState>();
                let e = state.engine.lock().unwrap_or_else(|p| p.into_inner());
                e.config().refresh_interval_secs
            };
            match rx.recv_timeout(Duration::from_secs(secs)) {
                Ok(WorkerMsg::RefreshNow) | Err(RecvTimeoutError::Timeout) => {
                    // Coalesce bursts of refresh requests (e.g. several settings changes).
                    while rx.try_recv().is_ok() {}
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        })
        .expect("spawn refresh worker");
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let background = std::env::args().any(|a| a == "--background");
    let paths = Paths::default_location();
    let first_run = !paths.config_json().exists();
    let engine = Engine::new(paths);
    let (tx, rx) = mpsc::channel();

    let builder = tauri::Builder::default()
        // Must be first: a second launch (e.g. a desktop shortcut running `--toggle`) is
        // forwarded here instead of starting another tray icon.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if argv.iter().any(|a| a == "--toggle") {
                windows::toggle_panel(app, None);
            } else {
                windows::show_panel(app, None);
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(platform::shortcut_plugin());
    // The Store build has neither: Windows starts it through the package's startup task and
    // the Store updates it (see store.rs).
    let builder = if store::is_store_build() {
        builder
    } else {
        builder
            .plugin(tauri_plugin_autostart::init(
                tauri_plugin_autostart::MacosLauncher::LaunchAgent,
                Some(vec!["--background"]),
            ))
            .plugin(tauri_plugin_updater::Builder::new().build())
    };
    let app = builder
        .manage(AppState {
            engine: Mutex::new(engine),
            last: Mutex::new(None),
            worker: Mutex::new(tx),
            platform: platform::PlatformInfo::detect(),
            shortcut_registered: Mutex::new(false),
            update: Mutex::new(None),
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_status,
            commands::refresh_now,
            commands::get_config,
            commands::set_config,
            commands::get_platform,
            commands::app_info,
            commands::open_external,
            commands::hide_window,
            commands::show_panel,
            commands::open_settings,
            commands::install_update,
            commands::quit,
            commands::tray_preview,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            tray::create(&handle)?;
            platform::register_shortcut(&handle);
            commands::sync_autostart(&handle);
            spawn_worker(handle.clone(), rx);
            updater::schedule(handle.clone());
            if first_run && !background {
                windows::show_panel(&handle, None);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build app");

    app.run(|_app, event| {
        // Closing the panel must not quit: the app lives in the tray.
        if let RunEvent::ExitRequested { api, code, .. } = event {
            if code.is_none() {
                api.prevent_exit();
            }
        }
    });
}
