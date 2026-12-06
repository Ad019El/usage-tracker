// Windows-only packaging helpers: on Linux they are intentionally unused, and clippy runs
// with -D warnings, so silence dead_code there (tests still exercise the enum).
#![cfg_attr(all(not(windows), not(test)), allow(dead_code))]

//! Microsoft Store (MSIX) build. Compiled in when `TRACKER_STORE=1` at build time (only the
//! Store workflow, `.github/workflows/store.yml`, sets it). In that build:
//!
//! * the Tauri updater is off (the Store updates the app), see `updater::compiled_in`;
//! * "Start at login" uses the package's `windows.startupTask` extension (task id
//!   [`STARTUP_TASK_ID`] in `apps/desktop/packaging/msix/Package.appxmanifest`) instead of the
//!   autostart plugin's HKCU Run key, which a packaged app should not write;
//! * notifications use the package's AppUserModelID.
//!
//! The normal (NSIS / Linux) build never calls into this module's Windows code paths.

/// Built for the Microsoft Store package.
pub fn is_store_build() -> bool {
    option_env!("TRACKER_STORE") == Some("1")
}

/// `TaskId` of the `desktop:StartupTask` in the package manifest.
pub const STARTUP_TASK_ID: &str = "TrackerStartup";
/// `Id` of the main `<Application>` in the package manifest.
pub const PACKAGE_APP_ID: &str = "Tracker";

/// Windows' view of the startup task (mirrors `Windows.ApplicationModel.StartupTaskState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Startup {
    Disabled,
    /// Turned off by the user in Settings > Apps > Startup or Task Manager. Only the user can
    /// turn it back on there; the app cannot.
    DisabledByUser,
    DisabledByPolicy,
    Enabled,
    EnabledByPolicy,
    /// Not packaged, or the task could not be read.
    Unavailable,
}

impl Startup {
    pub fn is_on(self) -> bool {
        matches!(self, Startup::Enabled | Startup::EnabledByPolicy)
    }

    /// A short explanation for Settings when the toggle cannot follow the user's choice.
    pub fn note(self) -> Option<&'static str> {
        match self {
            Startup::DisabledByUser => Some(
                "Turned off in Windows. To turn it back on, use Settings > Apps > Startup or Task Manager.",
            ),
            Startup::DisabledByPolicy => Some("Turned off by your organisation's policy."),
            Startup::EnabledByPolicy => Some("Turned on by your organisation's policy."),
            Startup::Unavailable => Some("Not available: the app is not running from its Store package."),
            Startup::Disabled | Startup::Enabled => None,
        }
    }
}

/// Current state of the startup task.
pub fn startup_state() -> Startup {
    imp::off_thread(imp::state)
}

/// Ask Windows to turn the startup task on or off; returns the resulting state. Turning it on
/// fails silently (the state stays `DisabledByUser` / `DisabledByPolicy`) when the user or a
/// policy turned it off.
pub fn set_startup(on: bool) -> Startup {
    imp::off_thread(move || imp::set(on))
}

/// AppUserModelID of the packaged app (`<PackageFamilyName>!Tracker`), for toasts.
pub fn app_user_model_id() -> Option<&'static str> {
    use std::sync::OnceLock;
    static ID: OnceLock<Option<String>> = OnceLock::new();
    ID.get_or_init(|| imp::off_thread(imp::family_name).map(|f| format!("{f}!{PACKAGE_APP_ID}")))
        .as_deref()
}

#[cfg(windows)]
mod imp {
    use windows::core::HSTRING;
    use windows::ApplicationModel::{Package, StartupTask, StartupTaskState};

    use super::{Startup, STARTUP_TASK_ID};

    /// WinRT calls (and their blocking `join`) run on a short-lived worker thread so they never
    /// block or re-enter the UI thread's apartment. windows-rs joins the MTA on that thread.
    pub fn off_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
        std::thread::spawn(f).join().expect("store worker thread")
    }

    fn map(s: StartupTaskState) -> Startup {
        match s {
            StartupTaskState::Disabled => Startup::Disabled,
            StartupTaskState::DisabledByUser => Startup::DisabledByUser,
            StartupTaskState::DisabledByPolicy => Startup::DisabledByPolicy,
            StartupTaskState::Enabled => Startup::Enabled,
            StartupTaskState::EnabledByPolicy => Startup::EnabledByPolicy,
            _ => Startup::Unavailable,
        }
    }

    fn task() -> windows::core::Result<StartupTask> {
        StartupTask::GetAsync(&HSTRING::from(STARTUP_TASK_ID))?.join()
    }

    pub fn state() -> Startup {
        match task().and_then(|t| t.State()) {
            Ok(s) => map(s),
            Err(e) => {
                log::warn!("startup task: {e}");
                Startup::Unavailable
            }
        }
    }

    pub fn set(on: bool) -> Startup {
        let r = task().and_then(|t| {
            if on {
                t.RequestEnableAsync()?.join()
            } else {
                // Disable() is a no-op when the state is controlled by the user or a policy.
                t.Disable()?;
                t.State()
            }
        });
        match r {
            Ok(s) => map(s),
            Err(e) => {
                log::warn!("startup task: {e}");
                Startup::Unavailable
            }
        }
    }

    pub fn family_name() -> Option<String> {
        Package::Current()
            .and_then(|p| p.Id())
            .and_then(|id| id.FamilyName())
            .map(|f| f.to_string_lossy().into_owned())
            .ok()
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Startup;

    pub fn off_thread<T>(f: impl FnOnce() -> T) -> T {
        f()
    }
    pub fn state() -> Startup {
        Startup::Unavailable
    }
    pub fn set(_on: bool) -> Startup {
        Startup::Unavailable
    }
    pub fn family_name() -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_enabled_states_count_as_on() {
        assert!(Startup::Enabled.is_on());
        assert!(Startup::EnabledByPolicy.is_on());
        for s in [
            Startup::Disabled,
            Startup::DisabledByUser,
            Startup::DisabledByPolicy,
            Startup::Unavailable,
        ] {
            assert!(!s.is_on(), "{s:?}");
        }
    }

    #[test]
    fn notes_only_when_the_toggle_cannot_follow() {
        assert!(Startup::Enabled.note().is_none());
        assert!(Startup::Disabled.note().is_none());
        assert!(Startup::DisabledByUser.note().is_some());
    }

    #[test]
    fn normal_builds_are_not_store_builds() {
        // CI and local test runs never set TRACKER_STORE.
        if option_env!("TRACKER_STORE").is_none() {
            assert!(!is_store_build());
        }
    }
}
