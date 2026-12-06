//! Tray icon and menu.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::image::Image;
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};
use tracker_core::brand;
use tracker_core::config::{Config, TrayIconSettings, TrayStyle, MAX_TRAY_ICONS};
use tracker_core::icon::{self, IconTheme};
use tracker_core::status::StatusDocument;
use tracker_core::timefmt::human_duration;

use crate::{platform, windows, AppState};

pub const TRAY_ID: &str = "main";
/// Ids of the optional extra icons (2nd and 3rd).
const EXTRA_IDS: [&str; MAX_TRAY_ICONS - 1] = ["extra-1", "extra-2"];

fn tray_id(i: usize) -> &'static str {
    if i == 0 {
        TRAY_ID
    } else {
        EXTRA_IDS[i - 1]
    }
}
const ICON_SIZE: u32 = 32;

fn theme_cached() -> IconTheme {
    static CACHE: Mutex<Option<(Instant, IconTheme)>> = Mutex::new(None);
    let mut c = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    match *c {
        Some((at, t)) if at.elapsed() < Duration::from_secs(600) => t,
        _ => {
            let t = platform::taskbar_theme();
            *c = Some((Instant::now(), t));
            t
        }
    }
}

/// Draw one tray icon. No data yet: the logo.
pub fn icon_image(
    doc: Option<&StatusDocument>,
    icon: &TrayIconSettings,
    size: u32,
) -> Image<'static> {
    let img = match doc {
        Some(d) => {
            let r = tracker_core::tray::resolve(d, icon, chrono::Utc::now());
            icon::render_icon(
                r.used,
                &r.text,
                icon.style,
                icon.color,
                theme_cached(),
                size,
            )
        }
        _ => icon::render_icon(None, "", TrayStyle::Logo, icon.color, theme_cached(), size),
    };
    Image::new_owned(img.rgba, img.size, img.size)
}

fn row_text(label: &str, pct: f64, reset: Option<i64>) -> String {
    match reset {
        Some(s) => format!("    {label}: {pct:.0}% · resets in {}", human_duration(s)),
        None => format!("    {label}: {pct:.0}%"),
    }
}

fn build_menu(app: &AppHandle, doc: Option<&StatusDocument>) -> tauri::Result<Menu<Wry>> {
    let state = app.state::<AppState>();
    let mut items: Vec<Box<dyn IsMenuItem<Wry>>> = Vec::new();
    let mut n = 0usize;
    let mut row = |text: String, items: &mut Vec<Box<dyn IsMenuItem<Wry>>>| -> tauri::Result<()> {
        n += 1;
        // Enabled (not greyed out) so the numbers stay readable; clicking opens the panel.
        items.push(Box::new(MenuItem::with_id(
            app,
            format!("row:{n}"),
            text,
            true,
            None::<&str>,
        )?));
        Ok(())
    };

    match doc {
        None => row("Reading usage…".into(), &mut items)?,
        Some(d) if d.accounts.is_empty() => row(
            "No Claude Code, Codex or Cursor sign-in found".into(),
            &mut items,
        )?,
        Some(d) => {
            for a in &d.accounts {
                let who = a
                    .account
                    .label
                    .as_deref()
                    .map(|l| format!(" · {l}"))
                    .unwrap_or_default();
                row(format!("{}{who}", a.provider_name), &mut items)?;
                if a.limits.is_empty() {
                    row("    no limit reading yet".into(), &mut items)?;
                }
                for l in &a.limits {
                    let mut t = row_text(
                        &l.window.label,
                        l.window.used_percent,
                        l.projection.seconds_to_reset,
                    );
                    if l.projection.hits_limit_before_reset {
                        if let Some(eta) = l.projection.time_to_limit_secs {
                            t.push_str(&format!(" · limit in {}", human_duration(eta)));
                        }
                    }
                    row(t, &mut items)?;
                }
            }
        }
    }
    items.push(Box::new(PredefinedMenuItem::separator(app)?));

    let shortcut = *state
        .shortcut_registered
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let open_label = if state.platform.flyout {
        "Open flyout"
    } else {
        "Open panel"
    };
    items.push(Box::new(MenuItem::with_id(
        app,
        "open",
        open_label,
        true,
        shortcut.then_some("CmdOrCtrl+Shift+U"),
    )?));
    if cfg!(windows) {
        let mini_visible = app
            .get_webview_window(windows::MINI)
            .map(|w| w.is_visible().unwrap_or(false))
            .unwrap_or(false);
        items.push(Box::new(CheckMenuItem::with_id(
            app,
            "mini",
            "Mini readout beside the tray",
            true,
            mini_visible,
            None::<&str>,
        )?));
    }
    items.push(Box::new(MenuItem::with_id(
        app,
        "refresh",
        "Refresh now",
        true,
        None::<&str>,
    )?));
    items.push(Box::new(MenuItem::with_id(
        app,
        "settings",
        "Settings…",
        true,
        None::<&str>,
    )?));
    if let Some(u) = state
        .update
        .lock()
        .ok()
        .and_then(|u| u.as_ref().map(|u| u.version.clone()))
    {
        items.push(Box::new(MenuItem::with_id(
            app,
            "update",
            format!("Install update {u} and restart"),
            true,
            None::<&str>,
        )?));
    }
    items.push(Box::new(PredefinedMenuItem::separator(app)?));
    items.push(Box::new(MenuItem::with_id(
        app,
        "quit",
        format!("Quit {}", brand::APP_NAME),
        true,
        None::<&str>,
    )?));

    let refs: Vec<&dyn IsMenuItem<Wry>> = items.iter().map(|b| b.as_ref()).collect();
    Menu::with_items(app, &refs)
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "open" => windows::toggle_panel(app, None),
        "mini" => windows::toggle_mini(app),
        "refresh" => app.state::<AppState>().refresh_soon(),
        "settings" => windows::show_settings(app),
        "update" => crate::updater::install(app.clone()),
        "quit" => app.exit(0),
        id if id.starts_with("row:") => windows::show_panel(app, None),
        _ => {}
    }
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let cfg = app
        .state::<AppState>()
        .engine
        .lock()
        .map(|e| e.config().clone())
        .unwrap_or_default();
    for (i, icon) in cfg.effective_tray_icons().iter().enumerate() {
        build_tray(app, tray_id(i), icon, None)?;
    }
    Ok(())
}

fn build_tray(
    app: &AppHandle,
    id: &'static str,
    icon: &TrayIconSettings,
    doc: Option<&StatusDocument>,
) -> tauri::Result<()> {
    let menu = build_menu(app, doc)?;
    TrayIconBuilder::with_id(id)
        .icon(icon_image(doc, icon, ICON_SIZE))
        .tooltip(brand::APP_NAME)
        .menu(&menu)
        // Windows: left click opens the flyout, right click the menu. Linux AppIndicator
        // ignores this and always shows the menu.
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| on_menu(app, event.id.as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                windows::toggle_panel(tray.app_handle(), Some(rect));
            }
        })
        .build(app)?;
    Ok(())
}

fn tooltip(doc: &StatusDocument) -> String {
    let line = doc.one_line();
    format!("{} · {line}", brand::APP_NAME)
}

/// Update every tray icon (adding or removing extra ones), tooltips, labels and menus.
pub fn update(app: &AppHandle, doc: &StatusDocument, cfg: &Config) {
    let app2 = app.clone();
    let doc = doc.clone();
    let privacy = cfg.privacy_mode;
    // Privacy mode: never show a number in the tray; the icon becomes the logo.
    let icons: Vec<TrayIconSettings> = cfg
        .effective_tray_icons()
        .into_iter()
        .map(|mut i| {
            if privacy {
                i.style = TrayStyle::Logo;
            }
            i
        })
        .collect();
    let _ = app.run_on_main_thread(move || {
        for (i, icon) in icons.iter().enumerate() {
            let id = tray_id(i);
            if app2.tray_by_id(id).is_none() {
                if let Err(e) = build_tray(&app2, id, icon, Some(&doc)) {
                    log::warn!("tray icon {id}: {e}");
                    continue;
                }
            }
            let Some(tray) = app2.tray_by_id(id) else {
                continue;
            };
            let _ = tray.set_icon(Some(icon_image(Some(&doc), icon, ICON_SIZE)));
            let reading = tracker_core::tray::resolve(&doc, icon, chrono::Utc::now());
            // The default single icon keeps the all-tools summary; custom icons say what they follow.
            let tip = if privacy {
                brand::APP_NAME.to_string()
            } else if icons.len() == 1 && icon == &TrayIconSettings::default() {
                tooltip(&doc)
            } else {
                format!("{} · {}", brand::APP_NAME, reading.tooltip)
            };
            let _ = tray.set_tooltip(Some(tip));
            if cfg!(target_os = "linux") {
                // AppIndicator label next to the icon (GNOME extension, KDE). Empty hides it.
                let label = if matches!(icon.style, TrayStyle::Logo | TrayStyle::Ring) {
                    String::new()
                } else {
                    reading.label.clone()
                };
                let _ = tray.set_title(Some(label));
            }
            match build_menu(&app2, Some(&doc)) {
                Ok(m) => {
                    let _ = tray.set_menu(Some(m));
                }
                Err(e) => log::warn!("menu: {e}"),
            }
        }
        // Remove extra icons the user turned off.
        for i in icons.len().max(1)..MAX_TRAY_ICONS {
            let _ = app2.remove_tray_by_id(tray_id(i));
        }
    });
}
