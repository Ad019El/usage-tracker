//! What each tray icon shows, from the status document and the icon's settings.
//! Pure, so it is tested here; the desktop app only draws the result.

use chrono::{DateTime, Utc};

use crate::config::{TrayIconSettings, TrayValue, TrayWindow};
use crate::model::LimitScope;
use crate::status::StatusDocument;

/// The resolved content of one tray icon.
#[derive(Debug, Clone, PartialEq)]
pub struct TrayReading {
    /// Percentage used of the followed limit: drives the ring and the colour.
    pub used: Option<f64>,
    /// Up to 3 characters drawn in the icon (`44`, `2h`, `$4`); empty when nothing to show.
    pub text: String,
    /// Longer text for the label next to the icon on Linux (`44%`, `2h 10m`, `$4.20`).
    pub label: String,
    /// Hover text: what the icon follows and the details.
    pub tooltip: String,
}

fn window_matches(w: TrayWindow, scope: LimitScope) -> bool {
    match w {
        TrayWindow::Any => true,
        TrayWindow::Session => scope == LimitScope::Session,
        TrayWindow::Weekly => matches!(scope, LimitScope::Weekly | LimitScope::WeeklyModel),
        TrayWindow::Monthly => scope == LimitScope::Monthly,
    }
}

pub fn window_name(w: TrayWindow) -> &'static str {
    match w {
        TrayWindow::Any => "highest limit",
        TrayWindow::Session => "5-hour",
        TrayWindow::Weekly => "weekly",
        TrayWindow::Monthly => "monthly",
    }
}

/// Compact duration for the icon: `45m`, `2h`, `3d` (at most 3 characters).
pub fn short_duration(secs: i64) -> String {
    let s = secs.max(0);
    if s < 3600 {
        format!("{}m", (s / 60).max(1))
    } else if s < 86_400 * 2 {
        format!("{}h", (s + 1800) / 3600)
    } else {
        format!("{}d", ((s + 43_200) / 86_400).min(99))
    }
}

/// Compact dollars for the icon: `$4`, `$42`, `420`, `1k`.
pub fn short_cost(usd: f64) -> String {
    let d = usd.max(0.0).round() as u64;
    match d {
        0..=99 => format!("${d}"),
        100..=999 => d.to_string(),
        _ => format!("{}k", (d / 1000).min(99)),
    }
}

/// Resolve one icon. `now` is used for time-until-reset.
pub fn resolve(doc: &StatusDocument, icon: &TrayIconSettings, now: DateTime<Utc>) -> TrayReading {
    let accounts: Vec<_> = doc
        .accounts
        .iter()
        .filter(|a| icon.tool.map_or(true, |t| t == a.provider))
        .collect();
    let subject = match icon.tool {
        Some(t) => t.display_name().to_string(),
        None => "All tools".to_string(),
    };
    // The most-used matching limit, with its account.
    let top = accounts
        .iter()
        .flat_map(|a| a.limits.iter().map(move |l| (*a, l)))
        .filter(|(_, l)| window_matches(icon.window, l.window.scope))
        .max_by(|a, b| a.1.window.used_percent.total_cmp(&b.1.window.used_percent));
    let used = top.map(|(_, l)| l.window.used_percent);
    let where_ = top
        .map(|(a, l)| format!("{} · {}", a.provider_name, l.window.label))
        .unwrap_or_else(|| format!("{subject} · {}", window_name(icon.window)));

    let (text, label, detail) = match icon.value {
        TrayValue::UsedPercent | TrayValue::LeftPercent => match used {
            Some(p) => {
                let v = if icon.value == TrayValue::LeftPercent {
                    (100.0 - p).max(0.0)
                } else {
                    p
                };
                let shown = v.round().clamp(0.0, 999.0) as u32;
                let word = if icon.value == TrayValue::LeftPercent {
                    "left"
                } else {
                    "used"
                };
                let text = if icon.value == TrayValue::UsedPercent && shown >= 100 {
                    "!".into()
                } else {
                    shown.to_string()
                };
                (text, format!("{shown}%"), format!("{shown}% {word}"))
            }
            None => (String::new(), String::new(), "no limit reading yet".into()),
        },
        TrayValue::ResetIn => {
            let secs = top
                .and_then(|(_, l)| l.window.resets_at)
                .map(|r| (r - now).num_seconds());
            match secs {
                Some(s) => (
                    short_duration(s),
                    crate::timefmt::human_duration(s),
                    format!("resets in {}", crate::timefmt::human_duration(s)),
                ),
                None => (String::new(), String::new(), "reset time unknown".into()),
            }
        }
        TrayValue::CostToday => {
            let cost: f64 = accounts.iter().map(|a| a.usage.today_cost_usd).sum();
            (
                short_cost(cost),
                format!("${cost:.2}"),
                format!("${cost:.2} today (API-equivalent)"),
            )
        }
    };
    let mut tooltip = format!("{where_}: {detail}");
    if icon.value != TrayValue::UsedPercent && icon.value != TrayValue::LeftPercent {
        if let Some(p) = used {
            tooltip.push_str(&format!(" · {p:.0}% used"));
        }
    }
    if icon.value == TrayValue::CostToday {
        tooltip = format!("{subject}: {detail}");
    }
    TrayReading {
        used,
        text,
        label,
        tooltip,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{TrayDisplay, TrayStyle};
    use crate::model::ProviderId;

    fn limit(
        key: &str,
        label: &str,
        scope: LimitScope,
        used: f64,
        resets: &str,
    ) -> crate::aggregate::LimitView {
        crate::aggregate::LimitView {
            window: crate::model::LimitWindow {
                key: key.into(),
                label: label.into(),
                scope,
                model: None,
                used_percent: used,
                resets_at: Some(resets.parse().unwrap()),
                window_seconds: None,
                source: crate::model::LimitSource::Live,
                observed_at: now(),
                rolled_over: false,
            },
            projection: crate::projection::Projection {
                level: crate::projection::level(used),
                seconds_to_reset: None,
                window_start: None,
                elapsed_fraction: None,
                pace: None,
                burn_rate_per_hour: None,
                burn_rate_recent: false,
                projected_percent_at_reset: None,
                time_to_limit_secs: None,
                hits_limit_before_reset: false,
            },
        }
    }

    fn account(
        p: ProviderId,
        cost: f64,
        limits: Vec<crate::aggregate::LimitView>,
    ) -> crate::aggregate::AccountView {
        crate::aggregate::AccountView {
            provider: p,
            provider_name: p.display_name().into(),
            account: crate::model::AccountInfo::from_path(p, "linux", std::path::Path::new("/x")),
            credential: crate::model::CredentialState::Present,
            environments: vec![],
            limits,
            balances: vec![],
            usage: crate::aggregate::UsageSummary {
                today_cost_usd: cost,
                ..Default::default()
            },
            warnings: vec![],
            plan_price_usd: None,
            plan_value_multiple: None,
        }
    }

    fn doc() -> StatusDocument {
        let mut d = StatusDocument {
            schema_version: crate::status::SCHEMA_VERSION,
            generated_at: now(),
            app: crate::status::app_info(),
            environments: vec![],
            accounts: vec![],
            totals: Default::default(),
            highest: None,
            recent_alerts: vec![],
            errors: vec![],
        };
        d.accounts = vec![
            account(
                ProviderId::Claude,
                4.2,
                vec![
                    limit(
                        "five_hour",
                        "5-hour",
                        LimitScope::Session,
                        44.0,
                        "2026-11-28T14:10:00Z",
                    ),
                    limit(
                        "seven_day",
                        "Weekly",
                        LimitScope::Weekly,
                        74.0,
                        "2026-12-01T09:00:00Z",
                    ),
                ],
            ),
            account(
                ProviderId::Codex,
                1.0,
                vec![limit(
                    "primary",
                    "5-hour",
                    LimitScope::Session,
                    91.0,
                    "2026-11-28T12:40:00Z",
                )],
            ),
        ];
        d
    }

    fn now() -> DateTime<Utc> {
        "2026-11-28T12:00:00Z".parse().unwrap()
    }

    fn icon(tool: Option<ProviderId>, window: TrayWindow, value: TrayValue) -> TrayIconSettings {
        TrayIconSettings {
            tool,
            window,
            value,
            ..Default::default()
        }
    }

    #[test]
    fn highest_across_tools_by_default() {
        let r = resolve(&doc(), &TrayIconSettings::default(), now());
        assert_eq!(r.used, Some(91.0));
        assert_eq!(r.text, "91");
        assert_eq!(r.tooltip, "Codex · 5-hour: 91% used");
    }

    #[test]
    fn one_tool_and_one_window() {
        let r = resolve(
            &doc(),
            &icon(
                Some(ProviderId::Claude),
                TrayWindow::Weekly,
                TrayValue::UsedPercent,
            ),
            now(),
        );
        assert_eq!((r.used, r.text.as_str()), (Some(74.0), "74"));
        let r = resolve(
            &doc(),
            &icon(
                Some(ProviderId::Claude),
                TrayWindow::Session,
                TrayValue::LeftPercent,
            ),
            now(),
        );
        assert_eq!(
            (r.used, r.text.as_str(), r.label.as_str()),
            (Some(44.0), "56", "56%")
        );
        assert!(r.tooltip.contains("56% left"));
    }

    #[test]
    fn reset_time_and_cost() {
        let r = resolve(
            &doc(),
            &icon(
                Some(ProviderId::Claude),
                TrayWindow::Session,
                TrayValue::ResetIn,
            ),
            now(),
        );
        assert_eq!(r.text, "2h");
        assert!(
            r.tooltip.contains("resets in") && r.tooltip.contains("44% used"),
            "{}",
            r.tooltip
        );
        let r = resolve(
            &doc(),
            &icon(None, TrayWindow::Session, TrayValue::ResetIn),
            now(),
        );
        assert_eq!(r.text, "40m", "follows the highest (Codex) session");
        let r = resolve(
            &doc(),
            &icon(None, TrayWindow::Any, TrayValue::CostToday),
            now(),
        );
        assert_eq!((r.text.as_str(), r.label.as_str()), ("$5", "$5.20"));
    }

    #[test]
    fn nothing_to_follow() {
        let r = resolve(
            &doc(),
            &icon(
                Some(ProviderId::Cursor),
                TrayWindow::Any,
                TrayValue::UsedPercent,
            ),
            now(),
        );
        assert_eq!((r.used, r.text.as_str()), (None, ""));
        assert!(r.tooltip.contains("no limit reading yet"));
        let r = resolve(
            &doc(),
            &icon(None, TrayWindow::Monthly, TrayValue::UsedPercent),
            now(),
        );
        assert_eq!(r.used, None);
    }

    #[test]
    fn short_forms_fit_three_characters() {
        assert_eq!(short_duration(30), "1m");
        assert_eq!(short_duration(45 * 60), "45m");
        assert_eq!(short_duration(2 * 3600 + 10 * 60), "2h");
        assert_eq!(short_duration(40 * 3600), "40h");
        assert_eq!(short_duration(3 * 86_400), "3d");
        assert_eq!(short_cost(0.4), "$0");
        assert_eq!(short_cost(42.2), "$42");
        assert_eq!(short_cost(420.0), "420");
        assert_eq!(short_cost(1500.0), "1k");
        for s in ["45m", "40h", "99d", "$99", "999", "99k"] {
            assert!(s.chars().count() <= 3);
        }
    }

    #[test]
    fn old_setting_maps_to_one_icon() {
        let mut c = crate::config::Config::default();
        assert_eq!(c.effective_tray_icons(), vec![TrayIconSettings::default()]);
        c.tray_display = TrayDisplay::Ring;
        assert_eq!(c.effective_tray_icons()[0].style, TrayStyle::Ring);
        c.tray_icons = vec![TrayIconSettings::default(); 5];
        assert_eq!(
            c.effective_tray_icons().len(),
            crate::config::MAX_TRAY_ICONS
        );
    }
}
