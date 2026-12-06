//! Alert rules with persisted state (`~/.tracker/alert-state.json`) so restarts never repeat an
//! alert.
//!
//! * **Threshold**: fires once when a window's usage crosses a configured threshold upward
//!   (defaults 70% and 90%). If several thresholds are crossed between two readings only the
//!   highest one fires. The first time a window is ever seen it is recorded silently: being at
//!   85% at install time is not a crossing.
//! * **Reset**: fires when a window that had crossed a threshold starts a new cycle.
//! * **Burn rate**: fires once per cycle when the current pace reaches 100% within the
//!   configured horizon and before the window resets ("at this pace you hit the limit in
//!   1h 20m"). Re-arms if the pace falls well back.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::aggregate::{AccountView, LimitView};
use crate::config::AlertSettings;
use crate::projection::same_cycle;
use crate::timefmt::human_duration;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AlertKind {
    Threshold {
        threshold: u8,
    },
    Reset,
    BurnRate {
        eta_secs: i64,
    },
    /// A window longer than a day resets soon with more than half of it unused.
    UnusedReset {
        percent_left: u8,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Alert {
    pub kind: AlertKind,
    pub account_id: String,
    pub limit_key: String,
    pub title: String,
    pub body: String,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct WindowState {
    resets_at: Option<DateTime<Utc>>,
    last_used: f64,
    fired: Vec<u8>,
    burn_fired: bool,
    unused_fired: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AlertState {
    windows: BTreeMap<String, WindowState>,
    /// Most recent alerts, newest last (kept for the UI and status.json).
    pub recent: Vec<Alert>,
}

const RECENT_MAX: usize = 20;

fn who(v: &AccountView, show_labels: bool) -> String {
    match (&v.account.label, show_labels) {
        (Some(l), true) => format!("{} ({l})", v.provider_name),
        _ => v.provider_name.clone(),
    }
}

impl AlertState {
    /// Evaluate all views and return the alerts to show now.
    pub fn evaluate(
        &mut self,
        views: &[AccountView],
        cfg: &AlertSettings,
        show_labels: bool,
        now: DateTime<Utc>,
    ) -> Vec<Alert> {
        let mut out = Vec::new();
        for v in views {
            for l in &v.limits {
                let key = format!("{}|{}", v.account.id, l.window.key);
                let alerts = self.evaluate_one(&key, v, l, cfg, show_labels, now);
                out.extend(alerts);
            }
        }
        if !cfg.enabled {
            return Vec::new();
        }
        self.recent.extend(out.iter().cloned());
        if self.recent.len() > RECENT_MAX {
            let d = self.recent.len() - RECENT_MAX;
            self.recent.drain(..d);
        }
        out
    }

    fn evaluate_one(
        &mut self,
        key: &str,
        v: &AccountView,
        l: &LimitView,
        cfg: &AlertSettings,
        show_labels: bool,
        now: DateTime<Utc>,
    ) -> Vec<Alert> {
        let used = l.window.used_percent;
        let resets_at = l.window.resets_at;
        let mut out = Vec::new();
        let mk = |kind: AlertKind, title: String, body: String| Alert {
            kind,
            account_id: v.account.id.clone(),
            limit_key: l.window.key.clone(),
            title,
            body,
            at: now,
        };
        let name = who(v, show_labels);
        let reset_in = l
            .projection
            .seconds_to_reset
            .map(|s| format!("resets in {}", human_duration(s)))
            .unwrap_or_else(|| "reset time unknown".into());
        let thresholds = &cfg.thresholds;

        let Some(st) = self.windows.get_mut(key) else {
            // First sighting: record silently.
            self.windows.insert(
                key.to_string(),
                WindowState {
                    resets_at,
                    last_used: used,
                    fired: thresholds
                        .iter()
                        .copied()
                        .filter(|t| used >= *t as f64)
                        .collect(),
                    burn_fired: l.projection.hits_limit_before_reset,
                    unused_fired: false,
                },
            );
            return out;
        };

        // New cycle? Either the reset time moved on, or usage dropped sharply (rolled over).
        let new_cycle = (!same_cycle(st.resets_at, resets_at) && resets_at.is_some())
            || (st.last_used - used >= 30.0 && used < 5.0);
        if new_cycle {
            if cfg.on_reset && !st.fired.is_empty() {
                out.push(mk(
                    AlertKind::Reset,
                    format!("{name}: {} reset", l.window.label),
                    format!("Back to {used:.0}%. {}.", capitalize(&reset_in)),
                ));
            }
            st.fired.clear();
            st.burn_fired = false;
            st.unused_fired = false;
        }

        let crossed: Vec<u8> = thresholds
            .iter()
            .copied()
            .filter(|t| used >= *t as f64 && !st.fired.contains(t))
            .collect();
        if let Some(top) = crossed.iter().max() {
            out.push(mk(
                AlertKind::Threshold { threshold: *top },
                format!("{name}: {} at {used:.0}%", l.window.label),
                format!("Crossed {top}%. {}.", capitalize(&reset_in)),
            ));
            st.fired.extend(crossed);
        }

        if cfg.burn_rate_minutes > 0 {
            let horizon = cfg.burn_rate_minutes as i64 * 60;
            match l.projection.time_to_limit_secs {
                Some(eta)
                    if l.projection.hits_limit_before_reset
                        && eta <= horizon
                        && eta > 0
                        && used >= 20.0 =>
                {
                    if !st.burn_fired {
                        out.push(mk(
                            AlertKind::BurnRate { eta_secs: eta },
                            format!("{name}: {} burning fast", l.window.label),
                            format!(
                                "At this pace you hit the limit in {} ({used:.0}% now, {reset_in}).",
                                human_duration(eta)
                            ),
                        ));
                        st.burn_fired = true;
                    }
                }
                Some(eta) if eta > horizon * 3 / 2 => st.burn_fired = false,
                None => st.burn_fired = false,
                _ => {}
            }
        }

        // "Use it or lose it": worth a nudge, not an alarm, and only for windows you cannot
        // spend in one sitting (weekly, monthly). Never for the 5-hour session.
        let long_window = l
            .window
            .window_seconds
            .map(|s| s >= 86_400)
            .unwrap_or(false);
        let left = 100.0 - used;
        let resetting_soon = l
            .projection
            .seconds_to_reset
            .map(|s| s > 0 && s <= 86_400)
            .unwrap_or(false);
        if cfg.use_it_or_lose_it && long_window && resetting_soon && left > 50.0 && !st.unused_fired
        {
            out.push(mk(
                AlertKind::UnusedReset {
                    percent_left: left.round().clamp(0.0, 100.0) as u8,
                },
                format!("{name}: {} mostly unused", l.window.label),
                format!(
                    "{left:.0}% left and {reset_in}. Worth a long run before it goes to waste."
                ),
            ));
            st.unused_fired = true;
        }

        st.resets_at = resets_at;
        st.last_used = used;
        out
    }

    pub fn load(path: &std::path::Path) -> Self {
        crate::paths::read_json(path).unwrap_or_default()
    }

    pub fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        crate::paths::write_json(path, self)
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aggregate::UsageSummary;
    use crate::model::{
        AccountInfo, CredentialState, LimitScope, LimitSource, LimitWindow, ProviderId,
    };
    use crate::projection::{project, Projection};
    use chrono::{Duration, TimeZone};

    fn t0() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 1, 10, 0, 0).unwrap()
    }

    fn view(
        used: f64,
        resets_at: DateTime<Utc>,
        now: DateTime<Utc>,
        proj: Option<Projection>,
    ) -> AccountView {
        let w = LimitWindow {
            key: "five_hour".into(),
            label: "5-hour session".into(),
            scope: LimitScope::Session,
            model: None,
            used_percent: used,
            resets_at: Some(resets_at),
            window_seconds: Some(18000),
            source: LimitSource::VendorCache,
            observed_at: now,
            rolled_over: false,
        };
        let projection = proj.unwrap_or_else(|| project(&w, &[], now));
        AccountView {
            provider: ProviderId::Claude,
            provider_name: "Claude Code".into(),
            account: AccountInfo::hashed(ProviderId::Claude, "a", Some("me@x".into()), None),
            credential: CredentialState::Present,
            environments: vec![],
            limits: vec![LimitView {
                window: w,
                projection,
            }],
            balances: vec![],
            usage: UsageSummary::default(),
            warnings: vec![],
            plan_price_usd: None,
            plan_value_multiple: None,
        }
    }

    fn cfg() -> AlertSettings {
        AlertSettings {
            burn_rate_minutes: 0,
            ..AlertSettings::default()
        }
    }

    #[test]
    fn fires_once_per_crossing_and_on_reset() {
        let mut st = AlertState::default();
        let reset = t0() + Duration::hours(4);
        assert!(
            st.evaluate(&[view(10.0, reset, t0(), None)], &cfg(), true, t0())
                .is_empty(),
            "baseline"
        );
        assert!(st
            .evaluate(&[view(50.0, reset, t0(), None)], &cfg(), true, t0())
            .is_empty());

        let a = st.evaluate(&[view(72.0, reset, t0(), None)], &cfg(), true, t0());
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].kind, AlertKind::Threshold { threshold: 70 });
        assert!(a[0].title.contains("me@x"));
        assert!(a[0].title.contains("72%"));

        assert!(
            st.evaluate(&[view(75.0, reset, t0(), None)], &cfg(), true, t0())
                .is_empty(),
            "no repeat"
        );

        // Jump straight past 90: one alert for 90 only.
        let a = st.evaluate(&[view(95.0, reset, t0(), None)], &cfg(), true, t0());
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].kind, AlertKind::Threshold { threshold: 90 });

        // Window resets.
        let later = reset + Duration::minutes(1);
        let a = st.evaluate(
            &[view(1.0, later + Duration::hours(5), later, None)],
            &cfg(),
            true,
            later,
        );
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].kind, AlertKind::Reset);

        // Crossing again in the new cycle alerts again.
        let a = st.evaluate(
            &[view(71.0, later + Duration::hours(5), later, None)],
            &cfg(),
            true,
            later,
        );
        assert_eq!(a[0].kind, AlertKind::Threshold { threshold: 70 });
        assert_eq!(st.recent.len(), 4);
    }

    #[test]
    fn first_sighting_is_silent_and_survives_restart() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.json");
        let reset = t0() + Duration::hours(4);
        let mut st = AlertState::default();
        assert!(st
            .evaluate(&[view(85.0, reset, t0(), None)], &cfg(), true, t0())
            .is_empty());
        st.save(&p).unwrap();
        let mut st = AlertState::load(&p);
        assert!(st
            .evaluate(&[view(86.0, reset, t0(), None)], &cfg(), true, t0())
            .is_empty());
        assert_eq!(
            st.evaluate(&[view(91.0, reset, t0(), None)], &cfg(), true, t0())
                .len(),
            1
        );
    }

    #[test]
    fn reset_time_jitter_is_not_a_new_cycle() {
        let mut st = AlertState::default();
        let reset = t0() + Duration::hours(4);
        st.evaluate(&[view(10.0, reset, t0(), None)], &cfg(), true, t0());
        st.evaluate(&[view(75.0, reset, t0(), None)], &cfg(), true, t0());
        let a = st.evaluate(
            &[view(76.0, reset + Duration::seconds(30), t0(), None)],
            &cfg(),
            true,
            t0(),
        );
        assert!(a.is_empty());
    }

    #[test]
    fn burn_rate_alert_once() {
        let mut st = AlertState::default();
        let c = AlertSettings {
            burn_rate_minutes: 90,
            thresholds: vec![],
            ..AlertSettings::default()
        };
        let reset = t0() + Duration::hours(4);
        let fast = Projection {
            level: crate::projection::Level::Ok,
            seconds_to_reset: Some(4 * 3600),
            window_start: None,
            elapsed_fraction: Some(0.2),
            pace: Some(2.0),
            burn_rate_per_hour: Some(40.0),
            burn_rate_recent: true,
            projected_percent_at_reset: Some(200.0),
            time_to_limit_secs: Some(3600 + 20 * 60),
            hits_limit_before_reset: true,
        };
        st.evaluate(&[view(5.0, reset, t0(), None)], &c, true, t0());
        let a = st.evaluate(
            &[view(45.0, reset, t0(), Some(fast.clone()))],
            &c,
            true,
            t0(),
        );
        assert_eq!(a.len(), 1);
        assert!(
            a[0].body
                .contains("At this pace you hit the limit in 1h 20m"),
            "{}",
            a[0].body
        );
        assert!(st
            .evaluate(&[view(46.0, reset, t0(), Some(fast))], &c, true, t0())
            .is_empty());
    }

    #[test]
    fn disabled_alerts_return_nothing() {
        let mut st = AlertState::default();
        let c = AlertSettings {
            enabled: false,
            ..AlertSettings::default()
        };
        let reset = t0() + Duration::hours(4);
        st.evaluate(&[view(10.0, reset, t0(), None)], &c, true, t0());
        assert!(st
            .evaluate(&[view(99.0, reset, t0(), None)], &c, true, t0())
            .is_empty());
    }

    #[test]
    fn labels_can_be_hidden() {
        let mut st = AlertState::default();
        let reset = t0() + Duration::hours(4);
        st.evaluate(&[view(10.0, reset, t0(), None)], &cfg(), false, t0());
        let a = st.evaluate(&[view(75.0, reset, t0(), None)], &cfg(), false, t0());
        assert!(!a[0].title.contains("me@x"));
    }

    fn weekly(used: f64, resets_in_hours: i64, now: DateTime<Utc>) -> AccountView {
        let resets_at = now + Duration::hours(resets_in_hours);
        let mut v = view(used, resets_at, now, None);
        let w = &mut v.limits[0].window;
        w.key = "seven_day".into();
        w.label = "Weekly".into();
        w.scope = LimitScope::Weekly;
        w.window_seconds = Some(7 * 86_400);
        v.limits[0].projection = project(&v.limits[0].window, &[], now);
        v
    }

    #[test]
    fn unused_weekly_nudges_once_before_it_resets() {
        let mut st = AlertState::default();
        // 30 hours out: too early.
        assert!(st
            .evaluate(&[weekly(20.0, 30, t0())], &cfg(), true, t0())
            .is_empty());
        // 20 hours out with 80% left: the nudge.
        let a = st.evaluate(&[weekly(20.0, 20, t0())], &cfg(), true, t0());
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].kind, AlertKind::UnusedReset { percent_left: 80 });
        assert!(a[0].body.contains("80% left"));
        // Once per window.
        assert!(st
            .evaluate(&[weekly(21.0, 20, t0())], &cfg(), true, t0())
            .is_empty());
    }

    #[test]
    fn unused_nudge_skips_spent_windows_and_sessions() {
        let mut st = AlertState::default();
        // Only 40% left: nothing to save.
        assert!(st
            .evaluate(&[weekly(60.0, 12, t0())], &cfg(), true, t0())
            .is_empty());
        // The 5-hour session is excluded however little was used.
        assert!(st
            .evaluate(
                &[view(5.0, t0() + Duration::hours(3), t0(), None)],
                &cfg(),
                true,
                t0()
            )
            .is_empty());
    }

    #[test]
    fn unused_nudge_can_be_turned_off() {
        let mut st = AlertState::default();
        let c = AlertSettings {
            use_it_or_lose_it: false,
            ..cfg()
        };
        assert!(st
            .evaluate(&[weekly(20.0, 20, t0())], &c, true, t0())
            .is_empty());
    }
}
