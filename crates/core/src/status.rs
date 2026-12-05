//! The agent-readable status document written to `~/.tracker/status.json` and printed by
//! `tracker status --json`. The schema is documented in `docs/STATUS_JSON.md`; bump
//! [`SCHEMA_VERSION`] on any breaking change (removing or renaming fields). Adding fields is not
//! breaking.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::aggregate::{AccountView, Totals};
use crate::alerts::Alert;
use crate::model::{Environment, ProviderId};
use crate::projection::Level;

pub const SCHEMA_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
}

/// The single most-used limit across all shown accounts (what the tray icon displays).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Highest {
    pub provider: ProviderId,
    pub account_id: String,
    pub account_label: Option<String>,
    pub limit_key: String,
    pub limit_label: String,
    pub used_percent: f64,
    pub level: Level,
    pub resets_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusDocument {
    pub schema_version: u32,
    pub generated_at: DateTime<Utc>,
    pub app: AppInfo,
    /// Environments that were scanned.
    pub environments: Vec<Environment>,
    pub accounts: Vec<AccountView>,
    pub totals: Totals,
    pub highest: Option<Highest>,
    pub recent_alerts: Vec<Alert>,
    /// Non-fatal problems (unreadable files, failed live refresh, ...).
    pub errors: Vec<String>,
}

impl StatusDocument {
    /// A compact one-line summary for shell prompts and tmux: `claude 42% · codex 23%`.
    pub fn one_line(&self) -> String {
        let parts: Vec<String> = self
            .accounts
            .iter()
            .filter_map(|a| {
                let l = a.highest_limit()?;
                Some(format!(
                    "{} {:.0}%",
                    a.provider.as_str(),
                    l.window.used_percent
                ))
            })
            .collect();
        if parts.is_empty() {
            "no data".into()
        } else {
            parts.join(" · ")
        }
    }
}

pub fn app_info() -> AppInfo {
    AppInfo {
        name: crate::brand::APP_NAME.into(),
        version: crate::brand::VERSION.into(),
    }
}

pub fn highest(accounts: &[AccountView]) -> Option<Highest> {
    accounts
        .iter()
        .filter_map(|a| a.highest_limit().map(|l| (a, l)))
        .max_by(|x, y| x.1.window.used_percent.total_cmp(&y.1.window.used_percent))
        .map(|(a, l)| Highest {
            provider: a.provider,
            account_id: a.account.id.clone(),
            account_label: a.account.label.clone(),
            limit_key: l.window.key.clone(),
            limit_label: l.window.label.clone(),
            used_percent: l.window.used_percent,
            level: l.projection.level,
            resets_at: l.window.resets_at,
        })
}
