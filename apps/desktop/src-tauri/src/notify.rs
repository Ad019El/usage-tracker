//! Desktop notifications. Silent unless the user turns sound on in settings.
//!
//! We call `notify-rust` directly (it is what the Tauri notification plugin wraps) because the
//! plugin cannot pass the freedesktop `suppress-sound` hint, and silence is a product rule.

use tauri::AppHandle;
use tracker_core::brand;

pub fn show(_app: &AppHandle, title: &str, body: &str, sound: bool) {
    let mut n = notify_rust::Notification::new();
    n.summary(title).body(body).appname(brand::APP_NAME);
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        n.icon("tracker-desktop");
        if sound {
            n.sound_name("message-new-instant");
        } else {
            n.hint(notify_rust::Hint::SuppressSound(true));
        }
    }
    #[cfg(windows)]
    {
        // No sound name means `<audio silent="true"/>` in the toast XML.
        if sound {
            n.sound_name("Default");
        }
        // Store package: Windows gives the app `<PackageFamilyName>!Tracker` as its id.
        // Installed (NSIS) builds have a Start-menu shortcut registered with brand::APP_ID;
        // dev builds fall back to notify-rust's default id.
        let packaged = crate::store::is_store_build()
            .then(crate::store::app_user_model_id)
            .flatten();
        let dev = std::env::current_exe()
            .ok()
            .and_then(|p| {
                p.parent()
                    .map(|d| d.ends_with("debug") || d.ends_with("release"))
            })
            .unwrap_or(true);
        if let Some(id) = packaged {
            n.app_id(id);
        } else if !dev {
            n.app_id(brand::APP_ID);
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = sound;
    }
    std::thread::spawn(move || {
        if let Err(e) = n.show() {
            log::warn!("notification failed: {e}");
        }
    });
}
