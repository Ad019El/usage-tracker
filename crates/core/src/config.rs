//! User settings, stored as `~/.tracker/config.json`. Every field has a default so older or
//! hand-edited files keep working.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::ProviderId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// What the tray icon shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TrayDisplay {
    /// The highest percentage across all shown limits, as a number.
    #[default]
    HighestPercent,
    /// A ring meter of the highest percentage, without digits.
    Ring,
    /// The highest 5-hour session percentage only.
    SessionPercent,
    /// The highest weekly percentage only.
    WeeklyPercent,
    /// Just the logo; numbers live in the menu/flyout.
    LogoOnly,
}

/// Which limit a tray icon follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TrayWindow {
    /// Whichever limit is highest.
    #[default]
    Any,
    Session,
    Weekly,
    Monthly,
}

/// The number a tray icon shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TrayValue {
    #[default]
    UsedPercent,
    LeftPercent,
    /// Time until the followed limit resets: `45m`, `2h`, `3d`.
    ResetIn,
    /// Today's API-equivalent cost of the followed tool(s), in dollars.
    CostToday,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TrayStyle {
    #[default]
    Number,
    Ring,
    /// A ring meter with the value inside.
    RingNumber,
    Logo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TrayColor {
    /// Green, amber, red by how close the followed limit is.
    #[default]
    Level,
    /// The taskbar's text colour.
    Mono,
}

/// One tray icon. Up to [`MAX_TRAY_ICONS`] can be shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TrayIconSettings {
    /// One tool, or all tools when `None`.
    pub tool: Option<ProviderId>,
    pub window: TrayWindow,
    pub value: TrayValue,
    pub style: TrayStyle,
    pub color: TrayColor,
}

pub const MAX_TRAY_ICONS: usize = 3;

impl TrayIconSettings {
    /// The icon the older single `tray_display` setting described.
    pub fn from_display(d: TrayDisplay) -> Self {
        let (window, style) = match d {
            TrayDisplay::HighestPercent => (TrayWindow::Any, TrayStyle::Number),
            TrayDisplay::Ring => (TrayWindow::Any, TrayStyle::Ring),
            TrayDisplay::SessionPercent => (TrayWindow::Session, TrayStyle::Number),
            TrayDisplay::WeeklyPercent => (TrayWindow::Weekly, TrayStyle::Number),
            TrayDisplay::LogoOnly => (TrayWindow::Any, TrayStyle::Logo),
        };
        Self {
            window,
            style,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderSettings {
    pub enabled: bool,
    /// Call the vendor's own usage endpoint with the token its tool stored (never our servers).
    /// Defaults: on for Claude Code and Cursor (no fresh local reading exists), off for Codex
    /// (its session logs carry a fresh reading every turn). See DECISIONS.md D2.
    pub live_refresh: bool,
    /// Extra vendor config directories to treat as separate accounts (e.g. a second
    /// `CLAUDE_CONFIG_DIR`). Paths are on the native filesystem.
    pub extra_dirs: Vec<PathBuf>,
    /// API key for providers that only offer key-based usage APIs (z.ai, Kimi Code). Kept in
    /// the local config file only; an environment variable takes precedence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
}

impl Default for ProviderSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            live_refresh: false,
            extra_dirs: Vec::new(),
            api_key: None,
        }
    }
}

impl ProviderSettings {
    /// For tools that keep no usage on disk and are only used once the user adds a key or
    /// signs in: the vendor call is the whole point, so it is on by default.
    fn live() -> Self {
        Self {
            live_refresh: true,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WslSettings {
    /// Read logins and logs inside WSL distributions (Windows only).
    pub enabled: bool,
    /// Also read distributions that are not running. Reading a stopped distro starts it, so this
    /// is off by default.
    pub include_stopped: bool,
    /// Distros to skip by name.
    pub exclude: Vec<String>,
}

impl Default for WslSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            include_stopped: false,
            exclude: vec!["docker-desktop".into(), "docker-desktop-data".into()],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AlertSettings {
    pub enabled: bool,
    /// Percentages at which to alert once per window.
    pub thresholds: Vec<u8>,
    /// Alert when a limit resets after it had crossed a threshold.
    pub on_reset: bool,
    /// Burn-rate alert: warn when the current pace hits 100% within this many minutes (and
    /// before the window resets). 0 disables.
    pub burn_rate_minutes: u32,
    /// "Use it or lose it": a weekly/monthly window resets within 24 hours with more than half
    /// of it left.
    pub use_it_or_lose_it: bool,
    /// Play the OS notification sound. Off by default.
    pub sound: bool,
}

impl Default for AlertSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            thresholds: vec![70, 90],
            on_reset: true,
            burn_rate_minutes: 90,
            use_it_or_lose_it: true,
            sound: false,
        }
    }
}

/// Spending guard for Claude Code hooks (`tracker guard install`). Checked by
/// `tracker guard check` before each tool call; blocking happens in the agent, not here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GuardSettings {
    pub enabled: bool,
    /// Warn (but allow) once the last 5 hours cost more than this. 0 disables.
    pub warn_session_usd: f64,
    /// Block once the last 5 hours cost more than this. 0 disables.
    pub stop_session_usd: f64,
    /// Block when the 5-hour limit is at or above this percent. 0 disables.
    pub stop_session_percent: f64,
    /// Block when the weekly limit is at or above this percent. 0 disables.
    pub stop_weekly_percent: f64,
}

impl Default for GuardSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            warn_session_usd: 5.0,
            stop_session_usd: 15.0,
            stop_session_percent: 95.0,
            stop_weekly_percent: 95.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub refresh_interval_secs: u64,
    /// Minimum seconds between live calls to a vendor endpoint, per account.
    pub live_min_interval_secs: u64,
    pub claude: ProviderSettings,
    pub codex: ProviderSettings,
    pub cursor: ProviderSettings,
    pub copilot: ProviderSettings,
    pub gemini: ProviderSettings,
    pub qwen: ProviderSettings,
    pub opencode: ProviderSettings,
    pub openrouter: ProviderSettings,
    pub zai: ProviderSettings,
    pub kimi: ProviderSettings,
    pub cline: ProviderSettings,
    pub roo: ProviderSettings,
    pub kilo: ProviderSettings,
    #[serde(rename = "continue")]
    pub continue_dev: ProviderSettings,
    pub crush: ProviderSettings,
    pub goose: ProviderSettings,
    pub wsl: WslSettings,
    /// Inside WSL on Linux: also read the Windows user profile under `/mnt/c/Users`.
    pub include_windows_host: bool,
    pub alerts: AlertSettings,
    pub guard: GuardSettings,
    pub autostart: bool,
    pub theme: Theme,
    pub tray_display: TrayDisplay,
    /// The tray icons, first one is the main icon. Empty: one icon from `tray_display`.
    pub tray_icons: Vec<TrayIconSettings>,
    /// Write `~/.tracker/status.json` on every refresh.
    pub write_status_json: bool,
    /// Show account emails in the UI and status.json (they are local data, but some people
    /// screen-share).
    pub show_account_labels: bool,
    /// Hide individual accounts by id.
    pub hidden_accounts: Vec<String>,
    /// Blur account labels and show the logo instead of usage, for screen sharing.
    pub privacy_mode: bool,
    /// What each plan costs per month, in USD, keyed by provider (`claude`) or account id
    /// (`claude:ab12...`). Used only to show "usage vs what you pay".
    pub plan_prices: std::collections::BTreeMap<String, f64>,
    /// Check tracker.quietbuilds.com once a day for a signed update (sends only the app
    /// version and target). Updates install only when you choose to.
    pub check_updates: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            refresh_interval_secs: 60,
            live_min_interval_secs: 300,
            claude: ProviderSettings::live(),
            codex: ProviderSettings::default(),
            cursor: ProviderSettings::live(),
            copilot: ProviderSettings::default(),
            gemini: ProviderSettings::default(),
            qwen: ProviderSettings::default(),
            opencode: ProviderSettings::default(),
            openrouter: ProviderSettings::live(),
            zai: ProviderSettings::live(),
            kimi: ProviderSettings::live(),
            cline: ProviderSettings::default(),
            roo: ProviderSettings::default(),
            kilo: ProviderSettings::default(),
            continue_dev: ProviderSettings::default(),
            crush: ProviderSettings::default(),
            goose: ProviderSettings::default(),
            wsl: WslSettings::default(),
            include_windows_host: false,
            alerts: AlertSettings::default(),
            guard: GuardSettings::default(),
            autostart: false,
            theme: Theme::System,
            tray_display: TrayDisplay::HighestPercent,
            tray_icons: Vec::new(),
            write_status_json: true,
            show_account_labels: true,
            hidden_accounts: Vec::new(),
            privacy_mode: false,
            plan_prices: Default::default(),
            check_updates: true,
        }
    }
}

impl Config {
    /// The tray icons to show (at least one, at most [`MAX_TRAY_ICONS`]).
    pub fn effective_tray_icons(&self) -> Vec<TrayIconSettings> {
        if self.tray_icons.is_empty() {
            vec![TrayIconSettings::from_display(self.tray_display)]
        } else {
            self.tray_icons
                .iter()
                .take(MAX_TRAY_ICONS)
                .cloned()
                .collect()
        }
    }

    pub fn provider(&self, id: ProviderId) -> &ProviderSettings {
        match id {
            ProviderId::Claude => &self.claude,
            ProviderId::Codex => &self.codex,
            ProviderId::Cursor => &self.cursor,
            ProviderId::Copilot => &self.copilot,
            ProviderId::Gemini => &self.gemini,
            ProviderId::Qwen => &self.qwen,
            ProviderId::OpenCode => &self.opencode,
            ProviderId::OpenRouter => &self.openrouter,
            ProviderId::Zai => &self.zai,
            ProviderId::Kimi => &self.kimi,
            ProviderId::Cline => &self.cline,
            ProviderId::RooCode => &self.roo,
            ProviderId::KiloCode => &self.kilo,
            ProviderId::Continue => &self.continue_dev,
            ProviderId::Crush => &self.crush,
            ProviderId::Goose => &self.goose,
        }
    }

    pub fn provider_mut(&mut self, id: ProviderId) -> &mut ProviderSettings {
        match id {
            ProviderId::Claude => &mut self.claude,
            ProviderId::Codex => &mut self.codex,
            ProviderId::Cursor => &mut self.cursor,
            ProviderId::Copilot => &mut self.copilot,
            ProviderId::Gemini => &mut self.gemini,
            ProviderId::Qwen => &mut self.qwen,
            ProviderId::OpenCode => &mut self.opencode,
            ProviderId::OpenRouter => &mut self.openrouter,
            ProviderId::Zai => &mut self.zai,
            ProviderId::Kimi => &mut self.kimi,
            ProviderId::Cline => &mut self.cline,
            ProviderId::RooCode => &mut self.roo,
            ProviderId::KiloCode => &mut self.kilo,
            ProviderId::Continue => &mut self.continue_dev,
            ProviderId::Crush => &mut self.crush,
            ProviderId::Goose => &mut self.goose,
        }
    }

    /// Clamp values into sane ranges (hand-edited files, UI bugs).
    pub fn sanitized(mut self) -> Self {
        self.refresh_interval_secs = self.refresh_interval_secs.clamp(15, 3600);
        self.live_min_interval_secs = self.live_min_interval_secs.clamp(60, 86_400);
        self.alerts.thresholds.retain(|t| (1..=100).contains(t));
        self.alerts.thresholds.sort_unstable();
        self.alerts.thresholds.dedup();
        self.guard.warn_session_usd = self.guard.warn_session_usd.max(0.0);
        self.guard.stop_session_usd = self.guard.stop_session_usd.max(0.0);
        self.guard.stop_session_percent = self.guard.stop_session_percent.clamp(0.0, 100.0);
        self.guard.stop_weekly_percent = self.guard.stop_weekly_percent.clamp(0.0, 100.0);
        self.plan_prices.retain(|_, v| *v > 0.0);
        self
    }

    pub fn load(path: &std::path::Path) -> Self {
        crate::paths::read_json::<Config>(path)
            .unwrap_or_default()
            .sanitized()
    }

    pub fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        crate::paths::write_json(path, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_spec() {
        let c = Config::default();
        assert_eq!(c.alerts.thresholds, vec![70, 90]);
        assert!(!c.alerts.sound, "notification sound is off by default");
        assert!(
            c.claude.live_refresh && c.cursor.live_refresh,
            "no fresh local reading"
        );
        assert!(
            !c.codex.live_refresh,
            "Codex logs are fresh; no network needed"
        );
        assert_eq!(c.theme, Theme::System);
    }

    #[test]
    fn partial_files_fill_defaults_and_sanitize() {
        let c: Config = serde_json::from_str(
            r#"{"refresh_interval_secs": 1, "alerts": {"thresholds": [95, 0, 50, 50, 120]}}"#,
        )
        .unwrap();
        let c = c.sanitized();
        assert_eq!(c.refresh_interval_secs, 15);
        assert_eq!(c.alerts.thresholds, vec![50, 95]);
        assert!(c.wsl.enabled);
    }

    #[test]
    fn load_missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let c = Config::load(&dir.path().join("nope.json"));
        assert_eq!(c, Config::default());
    }
}
