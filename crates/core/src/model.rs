//! Domain types shared by providers, aggregation, the CLI, the app and `status.json`.
//!
//! Everything that ends up in `status.json` derives `Serialize` with snake_case names. Changing
//! a field name is a breaking change of the documented schema (`docs/STATUS_JSON.md`).

use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// One supported AI tool. Adding a provider means adding a variant here plus one file in
/// `provider/` and one line in `provider::registry()`.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ProviderId {
    #[default]
    Claude,
    Codex,
    Cursor,
    Copilot,
    Gemini,
    Qwen,
    #[serde(rename = "opencode")]
    OpenCode,
    #[serde(rename = "openrouter")]
    OpenRouter,
    Zai,
    Kimi,
    Cline,
    #[serde(rename = "roo")]
    RooCode,
    #[serde(rename = "kilo")]
    KiloCode,
    Continue,
    Crush,
    Goose,
}

impl ProviderId {
    pub const ALL: [ProviderId; 16] = [
        ProviderId::Claude,
        ProviderId::Codex,
        ProviderId::Cursor,
        ProviderId::Copilot,
        ProviderId::Gemini,
        ProviderId::Qwen,
        ProviderId::OpenCode,
        ProviderId::OpenRouter,
        ProviderId::Zai,
        ProviderId::Kimi,
        ProviderId::Cline,
        ProviderId::RooCode,
        ProviderId::KiloCode,
        ProviderId::Continue,
        ProviderId::Crush,
        ProviderId::Goose,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ProviderId::Claude => "claude",
            ProviderId::Codex => "codex",
            ProviderId::Cursor => "cursor",
            ProviderId::Copilot => "copilot",
            ProviderId::Gemini => "gemini",
            ProviderId::Qwen => "qwen",
            ProviderId::OpenCode => "opencode",
            ProviderId::OpenRouter => "openrouter",
            ProviderId::Zai => "zai",
            ProviderId::Kimi => "kimi",
            ProviderId::Cline => "cline",
            ProviderId::RooCode => "roo",
            ProviderId::KiloCode => "kilo",
            ProviderId::Continue => "continue",
            ProviderId::Crush => "crush",
            ProviderId::Goose => "goose",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            ProviderId::Claude => "Claude Code",
            ProviderId::Codex => "Codex",
            ProviderId::Cursor => "Cursor",
            ProviderId::Copilot => "GitHub Copilot",
            ProviderId::Gemini => "Gemini CLI",
            ProviderId::Qwen => "Qwen Code",
            ProviderId::OpenCode => "OpenCode",
            ProviderId::OpenRouter => "OpenRouter",
            ProviderId::Zai => "z.ai GLM",
            ProviderId::Kimi => "Kimi Code",
            ProviderId::Cline => "Cline",
            ProviderId::RooCode => "Roo Code",
            ProviderId::KiloCode => "Kilo Code",
            ProviderId::Continue => "Continue",
            ProviderId::Crush => "Crush",
            ProviderId::Goose => "Goose",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == s)
    }
}

/// Operating system flavour of an environment's file layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvOs {
    Windows,
    Linux,
    Macos,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EnvKind {
    /// The OS the app runs on.
    Native,
    /// A WSL distribution seen from Windows (`\\wsl.localhost\<distro>`).
    Wsl { distro: String, user: String },
    /// The Windows user profile seen from inside WSL (`/mnt/c/Users/<user>`), opt-in.
    WindowsHost { user: String },
}

/// A place whose home directory may hold AI tool logins and logs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Environment {
    /// Stable id: `windows`, `linux`, `wsl:<distro>:<user>`, `windows-host:<user>`.
    pub id: String,
    /// Short label for the UI: "Windows", "WSL · Ubuntu".
    pub label: String,
    pub kind: EnvKind,
    pub os: EnvOs,
    /// Home directory as reachable from the running process.
    pub home: PathBuf,
}

impl Environment {
    pub fn is_native(&self) -> bool {
        matches!(self.kind, EnvKind::Native)
    }
}

/// Which limit a reading describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitScope {
    /// Rolling 5-hour session window.
    Session,
    /// 7-day window for all models.
    Weekly,
    /// 7-day window for one model family (e.g. Opus).
    WeeklyModel,
    /// Monthly / billing-cycle window (Codex free plan, Cursor).
    Monthly,
    Other,
}

/// Where a limit reading came from, most trustworthy first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitSource {
    /// Fetched by us from the vendor's endpoint (live refresh enabled).
    Live,
    /// The vendor tool's own cached copy of the server response (e.g. `~/.claude.json`).
    VendorCache,
    /// Reported inside the vendor tool's session log (e.g. Codex `token_count` events).
    SessionLog,
}

/// One usage-limit window as observed at `observed_at`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LimitWindow {
    /// Stable key: `five_hour`, `seven_day`, `seven_day_opus`, `monthly`, ...
    pub key: String,
    pub label: String,
    pub scope: LimitScope,
    /// Model family for `weekly_model` windows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// 0-100 (can exceed 100 when the vendor reports overage).
    pub used_percent: f64,
    pub resets_at: Option<DateTime<Utc>>,
    /// Window length in seconds when known.
    pub window_seconds: Option<i64>,
    pub source: LimitSource,
    pub observed_at: DateTime<Utc>,
    /// True when the observed window has already reset and `used_percent` was zeroed by us.
    #[serde(default)]
    pub rolled_over: bool,
}

impl LimitWindow {
    /// If the window's reset time has passed, the reading describes an old window: the new
    /// window starts at 0% and its reset time is one window length later (when known).
    pub fn normalized(mut self, now: DateTime<Utc>) -> Self {
        if let Some(reset) = self.resets_at {
            if reset <= now {
                self.used_percent = 0.0;
                self.rolled_over = true;
                self.resets_at = self.window_seconds.map(|w| {
                    let w = chrono::Duration::seconds(w.max(1));
                    let mut next = reset;
                    while next <= now {
                        next += w;
                    }
                    next
                });
            }
        }
        self
    }
}

/// Token counts for one model call (or a sum of them).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenTotals {
    /// Uncached input tokens.
    pub input: u64,
    pub output: u64,
    /// Prompt-cache writes (5-minute TTL, or unspecified).
    pub cache_write: u64,
    /// Prompt-cache writes with a 1-hour TTL.
    pub cache_write_1h: u64,
    pub cache_read: u64,
    /// Reasoning/thinking tokens when reported separately (already included in `output`).
    pub reasoning: u64,
}

impl TokenTotals {
    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_write + self.cache_write_1h + self.cache_read
    }
    pub fn add(&mut self, o: &TokenTotals) {
        self.input += o.input;
        self.output += o.output;
        self.cache_write += o.cache_write;
        self.cache_write_1h += o.cache_write_1h;
        self.cache_read += o.cache_read;
        self.reasoning += o.reasoning;
    }
}

/// One model call extracted from a log. Holds numbers only, never content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageEvent {
    pub ts: DateTime<Utc>,
    pub model: String,
    pub tokens: TokenTotals,
    /// Key used to deduplicate the same call seen twice (e.g. a log present in two places).
    pub dedup: String,
    /// Folder name of the project the call was made in (never the full path), when the tool
    /// records it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Cost the tool itself reported for this call (Cline, Roo Code, Kilo Code). Used instead of
    /// the price table when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}

/// Identity of a vendor account as far as we can tell from local files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountInfo {
    /// Stable, non-reversible id (`<provider>:<12 hex>`), equal across environments for the
    /// same vendor account. Used for de-duplication.
    pub id: String,
    /// Email or other human label, if the vendor tool stored one.
    pub label: Option<String>,
    /// Plan name as stored by the vendor tool ("max", "pro", "plus", "free", ...).
    pub plan: Option<String>,
    /// False when the id is derived from a file path because no account id was found; such
    /// accounts are never merged across environments.
    pub identity_known: bool,
}

impl AccountInfo {
    pub fn hashed(
        provider: ProviderId,
        raw: &str,
        label: Option<String>,
        plan: Option<String>,
    ) -> Self {
        Self {
            id: stable_id(provider, raw),
            label,
            plan,
            identity_known: true,
        }
    }

    pub fn from_path(provider: ProviderId, env_id: &str, path: &std::path::Path) -> Self {
        Self {
            id: stable_id(provider, &format!("path:{env_id}:{}", path.display())),
            label: None,
            plan: None,
            identity_known: false,
        }
    }
}

/// `<provider>:<first 12 hex chars of sha256(provider:raw)>`.
pub fn stable_id(provider: ProviderId, raw: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(provider.as_str().as_bytes());
    h.update(b":");
    h.update(raw.as_bytes());
    let digest = h.finalize();
    let hex: String = digest.iter().take(6).map(|b| format!("{b:02x}")).collect();
    format!("{}:{hex}", provider.as_str())
}

/// State of the credential the vendor tool stored. The token itself never leaves the provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CredentialState {
    Present,
    Expired,
    Missing,
    /// Logged in with an API key: usage is billed per token and there is no plan limit.
    ApiKey,
}

/// Unit of a metric that is not a percentage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetricUnit {
    /// Dollars.
    #[default]
    Usd,
    /// Vendor credits (Amp orbs, OpenRouter credits, ...).
    Credits,
    /// Request counts.
    Requests,
    /// Token counts.
    Tokens,
}

/// Whether a [`Balance`] is money/credits you have left or money you have spent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BalanceKind {
    /// `amount` is what is left. `limit` is the starting amount, when known.
    Available,
    /// `amount` is what was used. `limit` is the cap, when known.
    Spent,
}

/// A non-percentage metric: a credit balance or a spend total. Kept apart from [`LimitWindow`]
/// because it has no "used percent" and must never drive the tray icon, thresholds or
/// projections.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Balance {
    pub key: String,
    pub label: String,
    pub kind: BalanceKind,
    pub unit: MetricUnit,
    /// Available amount (`Available`) or amount used (`Spent`).
    pub amount: f64,
    /// Starting amount (`Available`) or cap (`Spent`), when the vendor reports one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<DateTime<Utc>>,
    pub source: LimitSource,
    pub observed_at: DateTime<Utc>,
}

/// Everything one provider learned about one account in one environment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderReading {
    pub provider: ProviderId,
    pub env_id: String,
    /// The vendor directory this was read from (e.g. `~/.claude`). Shown in "what we read".
    pub source_dir: PathBuf,
    pub account: AccountInfo,
    pub credential: CredentialState,
    pub limits: Vec<LimitWindow>,
    /// Credit balances and spend totals, when the provider reports them.
    #[serde(default)]
    pub balances: Vec<Balance>,
    pub events: Vec<UsageEvent>,
    pub warnings: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn provider_ids_serialize_as_their_str() {
        for p in ProviderId::ALL {
            assert_eq!(serde_json::to_value(p).unwrap(), p.as_str());
            assert_eq!(ProviderId::parse(p.as_str()), Some(p));
        }
    }

    #[test]
    fn stable_ids_are_deterministic_and_scoped() {
        let a = stable_id(ProviderId::Claude, "uuid-1");
        assert_eq!(a, stable_id(ProviderId::Claude, "uuid-1"));
        assert_ne!(a, stable_id(ProviderId::Codex, "uuid-1"));
        assert!(a.starts_with("claude:"));
        assert_eq!(a.len(), "claude:".len() + 12);
    }

    #[test]
    fn normalize_rolls_over_expired_window() {
        let now = Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap();
        let w = LimitWindow {
            key: "five_hour".into(),
            label: "5h".into(),
            scope: LimitScope::Session,
            model: None,
            used_percent: 80.0,
            resets_at: Some(now - chrono::Duration::hours(1)),
            window_seconds: Some(5 * 3600),
            source: LimitSource::VendorCache,
            observed_at: now - chrono::Duration::hours(2),
            rolled_over: false,
        };
        let n = w.clone().normalized(now);
        assert_eq!(n.used_percent, 0.0);
        assert!(n.rolled_over);
        assert_eq!(n.resets_at.unwrap(), now + chrono::Duration::hours(4));

        let fresh = LimitWindow {
            resets_at: Some(now + chrono::Duration::hours(1)),
            ..w
        };
        let n = fresh.clone().normalized(now);
        assert_eq!(n, fresh);
    }

    #[test]
    fn token_totals_add() {
        let mut a = TokenTotals {
            input: 1,
            output: 2,
            ..Default::default()
        };
        a.add(&TokenTotals {
            cache_read: 5,
            ..Default::default()
        });
        assert_eq!(a.total(), 8);
    }
}
