//! Spending guard: turns the status document into an allow / warn / block decision for agent
//! hooks.
//!
//! `tracker guard install` adds a Claude Code `PreToolUse` hook that runs `tracker guard check`.
//! Claude Code blocks a tool call when the hook exits 2 and shows the hook's stderr, so a
//! runaway loop or an expensive session stops at the cap instead of at the end of the month.
//!
//! The decision uses `status.json` only: the 5-hour spend across all accounts, the fullest
//! session window and the fullest weekly window. With several accounts of one provider the
//! fullest one decides — we cannot tell which account a tool call will use.

use chrono::{DateTime, Local};

use crate::config::GuardSettings;
use crate::model::LimitScope;
use crate::status::StatusDocument;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Warn(String),
    Block(String),
}

impl Verdict {
    /// Process exit code: 2 blocks a `PreToolUse` hook in Claude Code.
    pub fn exit_code(&self) -> i32 {
        match self {
            Verdict::Allow | Verdict::Warn(_) => 0,
            Verdict::Block(_) => 2,
        }
    }

    pub fn message(&self) -> Option<&str> {
        match self {
            Verdict::Allow => None,
            Verdict::Warn(m) | Verdict::Block(m) => Some(m),
        }
    }
}

fn local_time(t: Option<DateTime<chrono::Utc>>) -> String {
    match t {
        Some(t) => t.with_timezone(&Local).format("%H:%M").to_string(),
        None => "an unknown time".into(),
    }
}

pub fn evaluate(doc: &StatusDocument, cfg: &GuardSettings) -> Verdict {
    if !cfg.enabled {
        return Verdict::Allow;
    }
    let session_cost: f64 = doc.accounts.iter().map(|a| a.usage.last_5h_cost_usd).sum();
    let fullest = |scope: LimitScope| {
        doc.accounts
            .iter()
            .flat_map(|a| a.limits.iter())
            .filter(|l| l.window.scope == scope)
            .max_by(|x, y| x.window.used_percent.total_cmp(&y.window.used_percent))
    };
    let session = fullest(LimitScope::Session);
    let weekly = [LimitScope::Weekly, LimitScope::WeeklyModel]
        .into_iter()
        .filter_map(fullest)
        .max_by(|x, y| x.window.used_percent.total_cmp(&y.window.used_percent));

    if cfg.stop_session_usd > 0.0 && session_cost >= cfg.stop_session_usd {
        return Verdict::Block(format!(
            "Tracker guard: ${session_cost:.2} spent in the last 5 hours, at the ${:.2} session cap. \
             Raise guard.stop_session_usd in ~/.tracker/config.json to continue.",
            cfg.stop_session_usd
        ));
    }
    if let Some(l) = session {
        if cfg.stop_session_percent > 0.0 && l.window.used_percent >= cfg.stop_session_percent {
            return Verdict::Block(format!(
                "Tracker guard: the 5-hour limit is at {:.0}% (guard stops at {:.0}%). \
                 It resets at {}.",
                l.window.used_percent,
                cfg.stop_session_percent,
                local_time(l.window.resets_at)
            ));
        }
    }
    if let Some(l) = weekly {
        if cfg.stop_weekly_percent > 0.0 && l.window.used_percent >= cfg.stop_weekly_percent {
            return Verdict::Block(format!(
                "Tracker guard: the weekly limit is at {:.0}% (guard stops at {:.0}%). \
                 It resets at {}.",
                l.window.used_percent,
                cfg.stop_weekly_percent,
                local_time(l.window.resets_at)
            ));
        }
    }
    if cfg.warn_session_usd > 0.0 && session_cost >= cfg.warn_session_usd {
        return Verdict::Warn(format!(
            "Tracker: ${session_cost:.2} spent in the last 5 hours (warn at ${:.2}, stop at ${:.2}).",
            cfg.warn_session_usd, cfg.stop_session_usd
        ));
    }
    Verdict::Allow
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aggregate::{AccountView, UsageSummary};
    use crate::model::{AccountInfo, CredentialState, LimitScope, LimitSource, LimitWindow};
    use chrono::{TimeZone, Utc};

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 1, 10, 0, 0).unwrap()
    }

    fn doc(cost: f64, used: f64) -> StatusDocument {
        let w = LimitWindow {
            key: "five_hour".into(),
            label: "5-hour".into(),
            scope: LimitScope::Session,
            model: None,
            used_percent: used,
            resets_at: Some(now() + chrono::Duration::hours(1)),
            window_seconds: Some(5 * 3600),
            source: LimitSource::VendorCache,
            observed_at: now(),
            rolled_over: false,
        };
        let projection = crate::projection::project(&w, &[], now());
        StatusDocument {
            schema_version: 2,
            generated_at: now(),
            app: crate::status::app_info(),
            environments: Vec::new(),
            accounts: vec![AccountView {
                provider: crate::model::ProviderId::Claude,
                provider_name: "Claude Code".into(),
                account: AccountInfo {
                    id: "claude:x".into(),
                    label: None,
                    plan: None,
                    identity_known: true,
                },
                credential: CredentialState::Present,
                environments: Vec::new(),
                limits: vec![crate::aggregate::LimitView {
                    window: w,
                    projection,
                }],
                balances: Vec::new(),
                usage: UsageSummary {
                    last_5h_cost_usd: cost,
                    ..Default::default()
                },
                warnings: Vec::new(),
                plan_price_usd: None,
                plan_value_multiple: None,
            }],
            totals: Default::default(),
            highest: None,
            recent_alerts: Vec::new(),
            errors: Vec::new(),
        }
    }

    #[test]
    fn allows_a_quiet_session() {
        assert_eq!(
            evaluate(&doc(1.0, 10.0), &GuardSettings::default()),
            Verdict::Allow
        );
    }

    #[test]
    fn warns_then_blocks_on_session_spend() {
        let cfg = GuardSettings::default();
        assert!(matches!(evaluate(&doc(6.0, 10.0), &cfg), Verdict::Warn(_)));
        assert!(matches!(
            evaluate(&doc(16.0, 10.0), &cfg),
            Verdict::Block(_)
        ));
    }

    #[test]
    fn blocks_on_a_nearly_full_window() {
        let v = evaluate(&doc(0.0, 96.0), &GuardSettings::default());
        assert!(matches!(v, Verdict::Block(_)));
        assert_eq!(v.exit_code(), 2);
    }

    #[test]
    fn disabled_guard_always_allows() {
        let cfg = GuardSettings {
            enabled: false,
            ..GuardSettings::default()
        };
        assert_eq!(evaluate(&doc(99.0, 99.0), &cfg), Verdict::Allow);
    }
}
