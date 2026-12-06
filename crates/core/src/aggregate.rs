//! Merge per-environment readings into per-account views with a correct combined total.
//!
//! The same vendor account can be signed in on Windows and inside one or more WSL distros.
//! Rules:
//! * Readings with the same `(provider, account id)` are merged into one [`AccountView`].
//!   Accounts whose id could not be determined are never merged.
//! * Limits are account-wide on the vendor side, so for each limit the most recent reading from
//!   any environment wins (it already includes usage from every environment).
//! * Token usage comes from logs, which are per environment: the combined total is the union of
//!   all environments' events, de-duplicated by event key, and each environment keeps its own
//!   breakdown. The combined total is never "Windows only".

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Duration, FixedOffset, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::history::{self, History};
use crate::model::{
    AccountInfo, Balance, CredentialState, Environment, LimitSource, LimitWindow, ProviderId,
    ProviderReading, TokenTotals, UsageEvent,
};
use crate::pricing;
use crate::projection::{self, Projection};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LimitView {
    #[serde(flatten)]
    pub window: LimitWindow,
    pub projection: Projection,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelUsage {
    pub model: String,
    pub tokens: TokenTotals,
    pub total_tokens: u64,
    pub cost_usd: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectUsage {
    /// Folder name only.
    pub project: String,
    pub total_tokens: u64,
    pub cost_usd: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DailyUsage {
    /// Local calendar date.
    pub date: NaiveDate,
    pub total_tokens: u64,
    pub cost_usd: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UsageSummary {
    pub today: TokenTotals,
    pub today_cost_usd: f64,
    pub last_5h: TokenTotals,
    /// API-equivalent cost of the last 5 hours (the guard's session budget).
    pub last_5h_cost_usd: f64,
    pub last_7d: TokenTotals,
    pub last_7d_cost_usd: f64,
    /// Tokens in the last 7 days from models missing from the price table.
    pub unpriced_tokens_7d: u64,
    pub calls_7d: usize,
    pub by_model: Vec<ModelUsage>,
    /// Top projects by tokens over 7 days (tools that record a working directory).
    pub by_project: Vec<ProjectUsage>,
    /// Seven entries, oldest first, ending today.
    pub daily: Vec<DailyUsage>,
    /// Share of input tokens served from the prompt cache (0..1), last 5 hours / 7 days.
    pub cache_hit_rate_5h: Option<f64>,
    pub cache_hit_rate_7d: Option<f64>,
}

/// cache_read / all input-side tokens; `None` when there is too little input to judge.
pub fn cache_hit_rate(t: &TokenTotals) -> Option<f64> {
    let input_side = t.input + t.cache_read + t.cache_write + t.cache_write_1h;
    (input_side >= 20_000).then(|| t.cache_read as f64 / input_side as f64)
}

/// A plain-language warning when the prompt cache stopped working recently. A broken cache
/// makes every request pay for the full context again, which is the most common reason
/// limits "suddenly" drain much faster than usual.
pub fn cache_insight(u: &UsageSummary) -> Option<String> {
    let (recent, usual) = (u.cache_hit_rate_5h?, u.cache_hit_rate_7d?);
    let recent_input =
        u.last_5h.input + u.last_5h.cache_read + u.last_5h.cache_write + u.last_5h.cache_write_1h;
    if usual >= 0.6 && recent < usual * 0.6 && recent_input >= 200_000 {
        Some(format!(
            "Prompt cache reuse dropped to {:.0}% in the last 5 hours (usually {:.0}%). Each request is paying for its full context, so limits drain faster. Common causes: long pauses between turns, switching models, or files in the context changing every turn.",
            recent * 100.0,
            usual * 100.0
        ))
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvUsage {
    pub env_id: String,
    pub env_label: String,
    /// The vendor directory read in this environment.
    pub source_dir: String,
    pub credential: CredentialState,
    pub usage: UsageSummary,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountView {
    pub provider: ProviderId,
    pub provider_name: String,
    pub account: AccountInfo,
    pub credential: CredentialState,
    pub environments: Vec<EnvUsage>,
    pub limits: Vec<LimitView>,
    /// Credit balances and spend totals the provider reports.
    #[serde(default)]
    pub balances: Vec<Balance>,
    /// Combined across environments (deduplicated).
    pub usage: UsageSummary,
    pub warnings: Vec<String>,
    /// Monthly price of the plan, in USD, when the user configured one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_price_usd: Option<f64>,
    /// 7-day usage value divided by the 7-day share of `plan_price_usd`: 2.0 means "twice what
    /// I pay for". `None` when either side is unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_value_multiple: Option<f64>,
}

impl AccountView {
    pub fn highest_limit(&self) -> Option<&LimitView> {
        self.limits
            .iter()
            .max_by(|a, b| a.window.used_percent.total_cmp(&b.window.used_percent))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProviderTotals {
    pub provider: ProviderId,
    pub accounts: usize,
    pub today_tokens: u64,
    pub today_cost_usd: f64,
    pub last_7d_tokens: u64,
    pub last_7d_cost_usd: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Totals {
    pub by_provider: Vec<ProviderTotals>,
    pub today_tokens: u64,
    pub today_cost_usd: f64,
    pub last_7d_tokens: u64,
    pub last_7d_cost_usd: f64,
}

fn source_rank(s: LimitSource) -> u8 {
    match s {
        LimitSource::Live => 3,
        LimitSource::VendorCache => 2,
        LimitSource::SessionLog => 1,
    }
}

fn credential_rank(c: &CredentialState) -> u8 {
    match c {
        CredentialState::Present => 3,
        CredentialState::ApiKey => 2,
        CredentialState::Expired => 1,
        CredentialState::Missing => 0,
    }
}

/// Summarise events (deduplicated by key) relative to `now`, in local time `tz`.
pub fn summarize(
    provider: ProviderId,
    events: &[&UsageEvent],
    now: DateTime<Utc>,
    tz: FixedOffset,
) -> UsageSummary {
    let mut seen = HashSet::new();
    let today = now.with_timezone(&tz).date_naive();
    let start_7d = today - Duration::days(6);
    let mut s = UsageSummary::default();
    let mut models: BTreeMap<String, TokenTotals> = BTreeMap::new();
    let mut projects: BTreeMap<String, (u64, f64)> = BTreeMap::new();
    let mut days: BTreeMap<NaiveDate, (u64, f64)> = (0..7)
        .map(|i| (start_7d + Duration::days(i), (0, 0.0)))
        .collect();
    let mut reported_cost: BTreeMap<String, f64> = BTreeMap::new();
    for e in events {
        if !seen.insert(e.dedup.as_str()) {
            continue;
        }
        let day = e.ts.with_timezone(&tz).date_naive();
        if day < start_7d || e.ts > now + Duration::minutes(5) {
            continue;
        }
        let cost = e
            .cost_usd
            .or_else(|| pricing::cost(provider, &e.model, &e.tokens));
        let c = cost.unwrap_or(0.0);
        s.last_7d.add(&e.tokens);
        s.last_7d_cost_usd += c;
        s.calls_7d += 1;
        if cost.is_none() {
            s.unpriced_tokens_7d += e.tokens.total();
        }
        if day == today {
            s.today.add(&e.tokens);
            s.today_cost_usd += c;
        }
        if e.ts >= now - Duration::hours(5) {
            s.last_5h.add(&e.tokens);
            s.last_5h_cost_usd += c;
        }
        models.entry(e.model.clone()).or_default().add(&e.tokens);
        if let Some(reported) = e.cost_usd {
            *reported_cost.entry(e.model.clone()).or_default() += reported;
        }
        if let Some(p) = &e.project {
            let entry = projects.entry(p.clone()).or_default();
            entry.0 += e.tokens.total();
            entry.1 += c;
        }
        if let Some(d) = days.get_mut(&day) {
            d.0 += e.tokens.total();
            d.1 += c;
        }
    }
    let mut by_model: Vec<ModelUsage> = models
        .into_iter()
        .map(|(model, tokens)| ModelUsage {
            cost_usd: reported_cost
                .get(&model)
                .copied()
                .or_else(|| pricing::cost(provider, &model, &tokens)),
            total_tokens: tokens.total(),
            model,
            tokens,
        })
        .collect();
    by_model.sort_by_key(|m| std::cmp::Reverse(m.total_tokens));
    s.by_model = by_model;
    let mut by_project: Vec<ProjectUsage> = projects
        .into_iter()
        .map(|(project, (total_tokens, cost_usd))| ProjectUsage {
            project,
            total_tokens,
            cost_usd,
        })
        .collect();
    by_project.sort_by_key(|p| std::cmp::Reverse(p.total_tokens));
    by_project.truncate(8);
    s.by_project = by_project;
    s.cache_hit_rate_5h = cache_hit_rate(&s.last_5h);
    s.cache_hit_rate_7d = cache_hit_rate(&s.last_7d);
    s.daily = days
        .into_iter()
        .map(|(date, (total_tokens, cost_usd))| DailyUsage {
            date,
            total_tokens,
            cost_usd,
        })
        .collect();
    s
}

/// Merge readings into account views.
pub fn merge(
    readings: &[ProviderReading],
    envs: &[Environment],
    history: &History,
    now: DateTime<Utc>,
    tz: FixedOffset,
) -> Vec<AccountView> {
    let env_label = |id: &str| {
        envs.iter()
            .find(|e| e.id == id)
            .map(|e| e.label.clone())
            .unwrap_or_else(|| id.to_string())
    };
    let mut groups: Vec<((ProviderId, String), Vec<&ProviderReading>)> = Vec::new();
    let mut index: HashMap<(ProviderId, String), usize> = HashMap::new();
    for r in readings {
        let k = (r.provider, r.account.id.clone());
        match index.get(&k) {
            Some(i) => groups[*i].1.push(r),
            None => {
                index.insert(k.clone(), groups.len());
                groups.push((k, vec![r]));
            }
        }
    }

    let mut views: Vec<AccountView> = groups
        .into_iter()
        .map(|((provider, _), rs)| {
            let mut account = rs[0].account.clone();
            for r in &rs {
                if account.label.is_none() {
                    account.label = r.account.label.clone();
                }
                if account.plan.is_none() {
                    account.plan = r.account.plan.clone();
                }
            }
            let credential = rs
                .iter()
                .map(|r| r.credential.clone())
                .max_by_key(credential_rank)
                .unwrap_or(CredentialState::Missing);

            // Freshest reading per limit key.
            let mut best: BTreeMap<String, LimitWindow> = BTreeMap::new();
            let mut order: Vec<String> = Vec::new();
            for r in &rs {
                for l in &r.limits {
                    let replace = match best.get(&l.key) {
                        None => {
                            order.push(l.key.clone());
                            true
                        }
                        Some(cur) => {
                            (l.observed_at, source_rank(l.source))
                                > (cur.observed_at, source_rank(cur.source))
                        }
                    };
                    if replace {
                        best.insert(l.key.clone(), l.clone());
                    }
                }
            }
            let limits = order
                .into_iter()
                .filter_map(|k| best.remove(&k))
                .map(|w| {
                    let w = w.normalized(now);
                    let samples = history.samples(&history::key(&account.id, &w.key));
                    LimitView {
                        projection: projection::project(&w, samples, now),
                        window: w,
                    }
                })
                .collect();

            // Freshest balance per key, same rule as limits.
            let mut bbest: BTreeMap<String, Balance> = BTreeMap::new();
            let mut border: Vec<String> = Vec::new();
            for r in &rs {
                for b in &r.balances {
                    let replace = match bbest.get(&b.key) {
                        None => {
                            border.push(b.key.clone());
                            true
                        }
                        Some(cur) => {
                            (b.observed_at, source_rank(b.source))
                                > (cur.observed_at, source_rank(cur.source))
                        }
                    };
                    if replace {
                        bbest.insert(b.key.clone(), b.clone());
                    }
                }
            }
            let balances: Vec<Balance> = border
                .into_iter()
                .filter_map(|k| bbest.remove(&k))
                .collect();

            let environments = rs
                .iter()
                .map(|r| EnvUsage {
                    env_id: r.env_id.clone(),
                    env_label: env_label(&r.env_id),
                    source_dir: r.source_dir.display().to_string(),
                    credential: r.credential.clone(),
                    usage: summarize(provider, &r.events.iter().collect::<Vec<_>>(), now, tz),
                })
                .collect();
            let all_events: Vec<&UsageEvent> = rs.iter().flat_map(|r| r.events.iter()).collect();
            let usage = summarize(provider, &all_events, now, tz);

            let multi = rs.len() > 1;
            let mut warnings: Vec<String> = cache_insight(&usage).into_iter().collect();
            for r in &rs {
                for w in &r.warnings {
                    let w = if multi {
                        format!("{}: {w}", env_label(&r.env_id))
                    } else {
                        w.clone()
                    };
                    if !warnings.contains(&w) {
                        warnings.push(w);
                    }
                }
            }
            // A limit reading from any environment satisfies "no reading yet" hints elsewhere.
            let has_limits = rs.iter().any(|r| !r.limits.is_empty());
            if has_limits {
                warnings.retain(|w| !w.contains("no limit reading yet"));
            }

            AccountView {
                provider,
                provider_name: provider.display_name().to_string(),
                account,
                credential,
                environments,
                limits,
                balances,
                usage,
                warnings,
                plan_price_usd: None,
                plan_value_multiple: None,
            }
        })
        .collect();
    views.sort_by(|a, b| (a.provider, &a.account.label).cmp(&(b.provider, &b.account.label)));
    views
}

pub fn totals(views: &[AccountView]) -> Totals {
    let mut t = Totals::default();
    for p in ProviderId::ALL {
        let vs: Vec<&AccountView> = views.iter().filter(|v| v.provider == p).collect();
        if vs.is_empty() {
            continue;
        }
        let pt = ProviderTotals {
            provider: p,
            accounts: vs.len(),
            today_tokens: vs.iter().map(|v| v.usage.today.total()).sum(),
            today_cost_usd: vs.iter().map(|v| v.usage.today_cost_usd).sum(),
            last_7d_tokens: vs.iter().map(|v| v.usage.last_7d.total()).sum(),
            last_7d_cost_usd: vs.iter().map(|v| v.usage.last_7d_cost_usd).sum(),
        };
        t.today_tokens += pt.today_tokens;
        t.today_cost_usd += pt.today_cost_usd;
        t.last_7d_tokens += pt.last_7d_tokens;
        t.last_7d_cost_usd += pt.last_7d_cost_usd;
        t.by_provider.push(pt);
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{EnvKind, EnvOs, LimitScope};
    use chrono::TimeZone;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 20, 23, 0, 0).unwrap()
    }
    fn utc() -> FixedOffset {
        FixedOffset::east_opt(0).unwrap()
    }
    fn env(id: &str, label: &str) -> Environment {
        Environment {
            id: id.into(),
            label: label.into(),
            kind: EnvKind::Native,
            os: EnvOs::Windows,
            home: "/h".into(),
        }
    }
    fn ev(key: &str, hours_ago: i64, input: u64) -> UsageEvent {
        UsageEvent {
            ts: now() - Duration::hours(hours_ago),
            model: "claude-opus-5-5".into(),
            tokens: TokenTotals {
                input,
                ..Default::default()
            },
            dedup: key.into(),
            project: None,
            cost_usd: None,
        }
    }
    fn lim(used: f64, observed_mins_ago: i64) -> LimitWindow {
        LimitWindow {
            key: "five_hour".into(),
            label: "5-hour session".into(),
            scope: LimitScope::Session,
            model: None,
            used_percent: used,
            resets_at: Some(now() + Duration::hours(2)),
            window_seconds: Some(18000),
            source: LimitSource::VendorCache,
            observed_at: now() - Duration::minutes(observed_mins_ago),
            rolled_over: false,
        }
    }
    fn reading(
        env_id: &str,
        acct: &str,
        limits: Vec<LimitWindow>,
        events: Vec<UsageEvent>,
    ) -> ProviderReading {
        ProviderReading {
            provider: ProviderId::Claude,
            env_id: env_id.into(),
            source_dir: format!("/{env_id}/.claude").into(),
            account: AccountInfo::hashed(ProviderId::Claude, acct, Some(format!("{acct}@x")), None),
            credential: CredentialState::Present,
            limits,
            events,
            warnings: vec![],
            balances: Vec::new(),
        }
    }

    #[test]
    fn same_account_on_windows_and_wsl_is_merged_with_combined_total() {
        let envs = vec![
            env("windows", "Windows"),
            env("wsl:Ubuntu:dev", "WSL · Ubuntu"),
        ];
        let readings = vec![
            reading(
                "windows",
                "a",
                vec![lim(30.0, 30)],
                vec![ev("w1", 1, 100), ev("w2", 2, 100)],
            ),
            // WSL saw the newer limit reading; its logs hold different calls.
            reading(
                "wsl:Ubuntu:dev",
                "a",
                vec![lim(55.0, 2)],
                vec![ev("l1", 1, 1000), ev("l1", 1, 1000)],
            ),
        ];
        let views = merge(&readings, &envs, &History::default(), now(), utc());
        assert_eq!(views.len(), 1);
        let v = &views[0];
        assert_eq!(v.environments.len(), 2);
        assert_eq!(v.environments[0].usage.today.input, 200);
        assert_eq!(
            v.environments[1].usage.today.input, 1000,
            "duplicates within env removed"
        );
        assert_eq!(
            v.usage.today.input, 1200,
            "combined = Windows + WSL, not Windows only"
        );
        assert_eq!(v.limits.len(), 1);
        assert_eq!(
            v.limits[0].window.used_percent, 55.0,
            "freshest limit reading wins"
        );
    }

    #[test]
    fn duplicated_events_across_envs_counted_once() {
        let envs = vec![env("windows", "Windows"), env("wsl:U:d", "WSL")];
        let readings = vec![
            reading("windows", "a", vec![], vec![ev("same", 1, 10)]),
            reading("wsl:U:d", "a", vec![], vec![ev("same", 1, 10)]),
        ];
        let v = &merge(&readings, &envs, &History::default(), now(), utc())[0];
        assert_eq!(v.usage.today.input, 10);
    }

    #[test]
    fn different_accounts_stay_separate() {
        let envs = vec![env("windows", "Windows")];
        let readings = vec![
            reading("windows", "a", vec![lim(10.0, 1)], vec![]),
            reading("windows", "b", vec![lim(80.0, 1)], vec![]),
        ];
        let views = merge(&readings, &envs, &History::default(), now(), utc());
        assert_eq!(views.len(), 2);
        let t = totals(&views);
        assert_eq!(t.by_provider[0].accounts, 2);
    }

    #[test]
    fn unknown_identity_never_merges() {
        let envs = vec![env("windows", "Windows"), env("wsl:U:d", "WSL")];
        let mut a = reading("windows", "x", vec![], vec![]);
        a.account =
            AccountInfo::from_path(ProviderId::Claude, "windows", std::path::Path::new("/w"));
        let mut b = reading("wsl:U:d", "x", vec![], vec![]);
        b.account =
            AccountInfo::from_path(ProviderId::Claude, "wsl:U:d", std::path::Path::new("/w"));
        assert_eq!(
            merge(&[a, b], &envs, &History::default(), now(), utc()).len(),
            2
        );
    }

    #[test]
    fn daily_has_seven_days_and_costs() {
        let evs = [
            ev("1", 1, 1_000_000),
            ev("2", 24 * 3, 1_000_000),
            ev("3", 24 * 10, 1_000_000),
        ];
        let refs: Vec<&UsageEvent> = evs.iter().collect();
        let s = summarize(ProviderId::Claude, &refs, now(), utc());
        assert_eq!(s.daily.len(), 7);
        assert_eq!(s.daily[6].date, now().date_naive());
        assert_eq!(s.daily[6].total_tokens, 1_000_000);
        assert_eq!(s.daily[3].total_tokens, 1_000_000);
        assert_eq!(s.calls_7d, 2, "10-day-old event excluded");
        assert!((s.last_7d_cost_usd - 8.0).abs() < 1e-9);
        assert!((s.today_cost_usd - 4.0).abs() < 1e-9);
        assert_eq!(s.by_model[0].model, "claude-opus-5-5");
    }

    #[test]
    fn projects_and_cache_insight() {
        let mut evs = Vec::new();
        // A week of well-cached work...
        for i in 0..20 {
            let mut e = ev(&format!("old{i}"), 24 + i, 10_000);
            e.tokens.cache_read = 190_000;
            e.project = Some("api".into());
            evs.push(e);
        }
        // ...then the last hours with the cache broken.
        for i in 0..3 {
            let mut e = ev(&format!("new{i}"), 1, 150_000);
            e.tokens.cache_read = 10_000;
            e.project = Some("web".into());
            evs.push(e);
        }
        let refs: Vec<&UsageEvent> = evs.iter().collect();
        let s = summarize(ProviderId::Claude, &refs, now(), utc());
        assert_eq!(s.by_project[0].project, "api");
        assert_eq!(s.by_project.len(), 2);
        assert!(s.cache_hit_rate_7d.unwrap() > 0.6);
        assert!(s.cache_hit_rate_5h.unwrap() < 0.1);
        let msg = cache_insight(&s).unwrap();
        assert!(msg.contains("Prompt cache reuse dropped"), "{msg}");
    }

    #[test]
    fn no_cache_insight_when_healthy() {
        let mut e = ev("a", 1, 10_000);
        e.tokens.cache_read = 500_000;
        let refs = vec![&e];
        let s = summarize(ProviderId::Claude, &refs, now(), utc());
        assert!(cache_insight(&s).is_none());
    }

    #[test]
    fn timezone_shifts_day_boundary() {
        // 23:00 UTC on Nov 20 is Nov 21 in UTC+2.
        let evs = [ev("1", 0, 5)];
        let refs: Vec<&UsageEvent> = evs.iter().collect();
        let s = summarize(
            ProviderId::Claude,
            &refs,
            now(),
            FixedOffset::east_opt(7200).unwrap(),
        );
        assert_eq!(s.daily[6].date.to_string(), "2026-11-21");
        assert_eq!(s.today.input, 5);
    }
}
