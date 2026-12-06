//! Plain-text output for humans.

use chrono::{DateTime, Utc};
use tracker_core::aggregate::{AccountView, LimitView};
use tracker_core::model::{Balance, BalanceKind, CredentialState, MetricUnit};
use tracker_core::projection::Level;
use tracker_core::status::StatusDocument;
use tracker_core::timefmt::human_duration;

fn paint(s: &str, level: Level, color: bool) -> String {
    if !color {
        return s.to_string();
    }
    let code = match level {
        Level::Ok => "32",
        Level::Warn => "33",
        Level::Critical => "31",
    };
    format!("\x1b[{code}m{s}\x1b[0m")
}

fn bar(p: f64, width: usize) -> String {
    let filled = ((p.clamp(0.0, 100.0) / 100.0) * width as f64).round() as usize;
    format!("{}{}", "█".repeat(filled), "░".repeat(width - filled))
}

pub fn tokens(n: u64) -> String {
    match n {
        n if n >= 1_000_000_000 => format!("{:.1}B", n as f64 / 1e9),
        n if n >= 1_000_000 => format!("{:.1}M", n as f64 / 1e6),
        n if n >= 1_000 => format!("{:.1}k", n as f64 / 1e3),
        n => n.to_string(),
    }
}

fn limit_line(l: &LimitView, color: bool) -> String {
    let p = l.window.used_percent;
    let pr = &l.projection;
    let mut s = format!(
        "  {:<22} {} {}",
        l.window.label,
        paint(&bar(p, 16), pr.level, color),
        paint(&format!("{p:>5.1}%"), pr.level, color)
    );
    if let Some(r) = pr.seconds_to_reset {
        s.push_str(&format!("  resets in {}", human_duration(r)));
    }
    if let Some(pace) = pr.pace {
        s.push_str(&format!("  pace {pace:.1}x"));
    }
    if let Some(proj) = pr.projected_percent_at_reset {
        s.push_str(&format!("  ~{:.0}% at reset", proj.min(999.0)));
    }
    if pr.hits_limit_before_reset {
        if let Some(t) = pr.time_to_limit_secs {
            s.push_str(&paint(
                &format!("  limit in {}", human_duration(t)),
                Level::Critical,
                color,
            ));
        }
    }
    if l.window.rolled_over {
        s.push_str("  (new window, no reading yet)");
    }
    s.push('\n');
    s
}

fn money(v: f64) -> String {
    if v.abs() >= 1000.0 {
        format!("${v:.0}")
    } else {
        format!("${v:.2}")
    }
}

fn amount(unit: MetricUnit, v: f64) -> String {
    match unit {
        MetricUnit::Usd => money(v),
        MetricUnit::Credits => format!("{v:.0} credits"),
        MetricUnit::Requests => format!("{v:.0} requests"),
        MetricUnit::Tokens => format!("{} tok", tokens(v.max(0.0) as u64)),
    }
}

fn balance_line(b: &Balance) -> String {
    let left = |b: &Balance| amount(b.unit, b.amount);
    let cap = |b: &Balance| b.limit.map(|l| amount(b.unit, l));
    let text = match (b.kind, cap(b)) {
        (BalanceKind::Available, Some(c)) => format!("{} left of {c}", left(b)),
        (BalanceKind::Available, None) => format!("{} left", left(b)),
        (BalanceKind::Spent, Some(c)) => format!("{} of {c} used", left(b)),
        (BalanceKind::Spent, None) => format!("{} used", left(b)),
    };
    let mut s = format!("  {:<22} {text}", b.label);
    if let Some(r) = b.resets_at {
        s.push_str(&format!(
            "  resets in {}",
            human_duration((r - Utc::now()).num_seconds().max(0))
        ));
    }
    s.push('\n');
    s
}

fn account_block(a: &AccountView, color: bool) -> String {
    let mut s = String::new();
    let no_plan_limit = a.credential == CredentialState::ApiKey;
    let who = a.account.label.clone().unwrap_or_else(|| {
        if no_plan_limit {
            "local sessions".into()
        } else {
            a.account.id.clone()
        }
    });
    let plan = a
        .account
        .plan
        .as_ref()
        .map(|p| format!(" ({p})"))
        .unwrap_or_default();
    s.push_str(&format!("{} · {who}{plan}\n", a.provider_name));
    if a.limits.is_empty() {
        s.push_str(if no_plan_limit {
            "  no plan limit: billed per token by your API provider\n"
        } else {
            "  no limit reading yet\n"
        });
    }
    for l in &a.limits {
        s.push_str(&limit_line(l, color));
    }
    for b in &a.balances {
        s.push_str(&balance_line(b));
    }
    if let Some(price) = a.plan_price_usd {
        match a.plan_value_multiple {
            Some(mult) => s.push_str(&format!(
                "  plan: ${price:.0}/mo · 7-day usage is {mult:.1}x the weekly price\n"
            )),
            None => s.push_str(&format!("  plan: ${price:.0}/mo\n")),
        }
    }
    let u = &a.usage;
    if u.calls_7d > 0 {
        s.push_str(&format!(
            "  today {} tok · ${:.2}   7d {} tok · ${:.2} (API-equivalent)\n",
            tokens(u.today.total()),
            u.today_cost_usd,
            tokens(u.last_7d.total()),
            u.last_7d_cost_usd
        ));
        if a.environments.len() > 1 {
            let parts: Vec<String> = a
                .environments
                .iter()
                .map(|e| format!("{} {}", e.env_label, tokens(e.usage.last_7d.total())))
                .collect();
            s.push_str(&format!(
                "  7d by environment: {} (total {})\n",
                parts.join(", "),
                tokens(u.last_7d.total())
            ));
        }
        if let (Some(now_rate), Some(week)) = (
            u.cache_hit_rate_5h.or(u.cache_hit_rate_7d),
            u.cache_hit_rate_7d,
        ) {
            s.push_str(&format!(
                "  prompt cache reuse: {:.0}% now, {:.0}% over 7 days\n",
                now_rate * 100.0,
                week * 100.0
            ));
        }
        if !u.by_project.is_empty() {
            let parts: Vec<String> = u
                .by_project
                .iter()
                .take(4)
                .map(|p| format!("{} {}", p.project, tokens(p.total_tokens)))
                .collect();
            s.push_str(&format!("  top projects (7d): {}\n", parts.join(", ")));
        }
        let days: Vec<String> = u.daily.iter().map(|d| tokens(d.total_tokens)).collect();
        s.push_str(&format!("  last 7 days: {}\n", days.join(" ")));
    }
    for w in &a.warnings {
        s.push_str(&format!("  note: {w}\n"));
    }
    s
}

pub fn status_text(doc: &StatusDocument, color: bool, _now: DateTime<Utc>) -> String {
    let mut s = String::new();
    if doc.accounts.is_empty() {
        s.push_str("No Claude Code, Codex or Cursor sign-ins found. Run `tracker sources` to see where we look.\n");
    }
    for (i, a) in doc.accounts.iter().enumerate() {
        if i > 0 {
            s.push('\n');
        }
        s.push_str(&account_block(a, color));
    }
    if doc.accounts.len() > 1 {
        s.push_str(&format!(
            "\nAll accounts: today {} tok · ${:.2}   7d {} tok · ${:.2}\n",
            tokens(doc.totals.today_tokens),
            doc.totals.today_cost_usd,
            tokens(doc.totals.last_7d_tokens),
            doc.totals.last_7d_cost_usd
        ));
    }
    for e in &doc.errors {
        s.push_str(&format!("error: {e}\n"));
    }
    s
}

pub fn accounts_text(doc: &StatusDocument) -> String {
    let mut s = String::new();
    for a in &doc.accounts {
        let who = a
            .account
            .label
            .clone()
            .unwrap_or_else(|| "(unknown account)".into());
        s.push_str(&format!(
            "{:<12} {:<32} {}\n",
            a.provider_name, who, a.account.id
        ));
        for e in &a.environments {
            s.push_str(&format!(
                "             {:<20} {}\n",
                e.env_label, e.source_dir
            ));
        }
    }
    if s.is_empty() {
        s.push_str("No accounts found.\n");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_formatting() {
        assert_eq!(tokens(999), "999");
        assert_eq!(tokens(1_500), "1.5k");
        assert_eq!(tokens(2_300_000), "2.3M");
    }

    #[test]
    fn bars() {
        assert_eq!(bar(50.0, 4), "██░░");
        assert_eq!(bar(150.0, 4), "████");
    }
}
