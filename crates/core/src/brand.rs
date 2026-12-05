//! Product naming lives here so the app can be renamed in one place.
//! The desktop `tauri.conf.json`, the site and the docs carry the name as text too; see
//! `docs/DECISIONS.md` ("Renaming the product") for the full checklist.

/// Human-readable product name (placeholder until the final name is chosen).
pub const APP_NAME: &str = "Tracker";
/// Lower-case identifier used for binaries, directories and env var prefixes.
pub const APP_SLUG: &str = "tracker";
/// Reverse-DNS application identifier.
pub const APP_ID: &str = "com.quietbuilds.tracker";
/// Product website.
pub const DOMAIN: &str = "tracker.quietbuilds.com";
/// Support is email only.
pub const SUPPORT_EMAIL: &str = "support@quietbuilds.com";
/// Directory under the user's home that holds `status.json`, config and state.
pub const DATA_DIR_NAME: &str = ".tracker";
/// Environment variable that overrides the data directory (useful for tests and portable use).
pub const HOME_ENV: &str = "TRACKER_HOME";
/// Version of this crate, shared by the CLI and the app.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// `User-Agent` sent on the few network calls the app makes. Contains no user data.
pub fn user_agent() -> String {
    format!("{APP_NAME}/{VERSION}")
}
