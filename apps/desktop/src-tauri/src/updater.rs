//! Signed auto-update via the Tauri updater. Only active in release builds made with
//! `TRACKER_UPDATER=1` (the release workflow sets it together with the updater public key) and
//! when "Check for updates" is on. A check sends only the current version and target to
//! tracker.quietbuilds.com. Updates are installed when the user picks "Install update" in the
//! tray menu, never silently. Never in the Microsoft Store build, which the Store updates.

use std::time::Duration;

use tauri::{AppHandle, Manager};
use tauri_plugin_updater::UpdaterExt;

use crate::AppState;

#[derive(Debug, Clone)]
pub struct PendingUpdate {
    pub version: String,
}

pub fn compiled_in() -> bool {
    option_env!("TRACKER_UPDATER") == Some("1") && !crate::store::is_store_build()
}

fn wanted(app: &AppHandle) -> bool {
    compiled_in()
        && app
            .state::<AppState>()
            .engine
            .lock()
            .map(|e| e.config().check_updates)
            .unwrap_or(false)
}

pub fn schedule(app: AppHandle) {
    if !compiled_in() {
        return;
    }
    std::thread::Builder::new()
        .name("updater".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_secs(60));
            loop {
                if wanted(&app) {
                    check(&app);
                }
                std::thread::sleep(Duration::from_secs(24 * 3600));
            }
        })
        .ok();
}

fn check(app: &AppHandle) {
    let Ok(updater) = app.updater() else { return };
    match tauri::async_runtime::block_on(updater.check()) {
        Ok(Some(update)) => {
            let version = update.version.clone();
            if let Ok(mut u) = app.state::<AppState>().update.lock() {
                *u = Some(PendingUpdate {
                    version: version.clone(),
                });
            }
            crate::notify::show(
                app,
                "Update available",
                &format!("Version {version} is ready. Install it from the tray menu."),
                false,
            );
            app.state::<AppState>().refresh_soon();
        }
        Ok(None) => {}
        Err(e) => log::info!("update check failed: {e}"),
    }
}

pub fn install(app: AppHandle) {
    std::thread::spawn(move || {
        let Ok(updater) = app.updater() else { return };
        let result = tauri::async_runtime::block_on(async {
            if let Some(update) = updater.check().await? {
                update.download_and_install(|_, _| {}, || {}).await?;
                return Ok::<bool, tauri_plugin_updater::Error>(true);
            }
            Ok(false)
        });
        match result {
            Ok(true) => app.restart(),
            Ok(false) => {}
            Err(e) => crate::notify::show(&app, "Update failed", &e.to_string(), false),
        }
    });
}
