//! Coding plans whose usage API takes an API key: z.ai GLM Coding Plan and Kimi Code.
//!
//! The key comes from an environment variable (native environment only) or from
//! `<provider>.api_key` in `~/.tracker/config.json`. Nothing is read from other tools' files.
//! These providers exist only when a key is present, and their whole purpose is the vendor
//! call, so live refresh is on by default for them.
//!
//! * z.ai: `GET https://api.z.ai/api/monitor/usage/quota/limit` (`Authorization: Bearer`),
//!   fields `data.limits[].{type, percentage, currentValue, usage, nextResetTime}`, `data.planName`.
//! * Kimi Code: `GET https://api.kimi.com/coding/v1/usages` (`Authorization: Bearer`), fields
//!   `usage.{limit, used, resetTime}` (weekly) and `limits[].{window.{duration,timeUnit},
//!   detail.{limit, used, resetTime}}` (e.g. the 5-hour window).

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde_json::Value;

use super::{Provider, ProviderError, ReadContext};
use crate::config::Config;
use crate::model::{
    AccountInfo, Balance, BalanceKind, CredentialState, Environment, LimitScope, LimitSource,
    LimitWindow, MetricUnit, ProviderId, ProviderReading,
};
use crate::timefmt::{from_epoch_millis, parse_rfc3339};

pub const ZAI_URL: &str = "https://api.z.ai/api/monitor/usage/quota/limit";
pub const KIMI_URL: &str = "https://api.kimi.com/coding/v1/usages";
pub const OPENROUTER_KEY_URL: &str = "https://openrouter.ai/api/v1/key";
pub const OPENROUTER_CREDITS_URL: &str = "https://openrouter.ai/api/v1/credits";

pub struct Keyed {
    pub id: ProviderId,
    pub env_vars: &'static [&'static str],
    pub url: &'static str,
}

pub const ZAI: Keyed = Keyed {
    id: ProviderId::Zai,
    env_vars: &["Z_AI_API_KEY", "ZAI_API_KEY"],
    url: ZAI_URL,
};
pub const KIMI: Keyed = Keyed {
    id: ProviderId::Kimi,
    env_vars: &["KIMI_CODE_API_KEY"],
    url: KIMI_URL,
};
pub const OPENROUTER: Keyed = Keyed {
    id: ProviderId::OpenRouter,
    env_vars: &["OPENROUTER_API_KEY"],
    url: OPENROUTER_KEY_URL,
};

fn num(v: Option<&Value>) -> Option<f64> {
    let v = v?;
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

fn time_of(v: Option<&Value>) -> Option<DateTime<Utc>> {
    let v = v?;
    if let Some(ms) = v.as_i64() {
        return from_epoch_millis(ms);
    }
    let s = v.as_str()?;
    parse_rfc3339(s).or_else(|| s.parse::<i64>().ok().and_then(from_epoch_millis))
}

fn window(
    key: String,
    label: &str,
    scope: LimitScope,
    used: f64,
    resets_at: Option<DateTime<Utc>>,
    secs: Option<i64>,
    now: DateTime<Utc>,
) -> LimitWindow {
    LimitWindow {
        key,
        label: label.into(),
        scope,
        model: None,
        used_percent: used.clamp(0.0, 100.0),
        resets_at,
        window_seconds: secs,
        source: LimitSource::Live,
        observed_at: now,
        rolled_over: false,
    }
}

/// z.ai `quota/limit` response.
pub fn parse_zai(v: &Value, now: DateTime<Utc>) -> (Vec<LimitWindow>, Option<String>) {
    let data = v.get("data").unwrap_or(v);
    let plan = ["planName", "plan", "plan_type", "packageName", "level"]
        .iter()
        .find_map(|k| data.get(*k).and_then(Value::as_str))
        .map(str::to_string);
    let mut out = Vec::new();
    for l in data
        .get("limits")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let ty = l.get("type").and_then(Value::as_str).unwrap_or("LIMIT");
        let pct = match (
            num(l.get("usage")),
            num(l.get("currentValue")),
            num(l.get("remaining")),
        ) {
            (Some(total), Some(cur), _) if total > 0.0 => cur / total * 100.0,
            (Some(total), None, Some(rem)) if total > 0.0 => (total - rem) / total * 100.0,
            _ => match num(l.get("percentage")) {
                Some(p) => p,
                None => continue,
            },
        };
        let (label, scope) = match ty {
            "TOKENS_LIMIT" => ("Prompts (5-hour)", LimitScope::Session),
            "TIME_LIMIT" => ("Tool calls (month)", LimitScope::Monthly),
            "CREDIT_LIMIT" => ("Credits", LimitScope::Other),
            _ => ("Quota", LimitScope::Other),
        };
        let secs = match scope {
            LimitScope::Session => Some(5 * 3600),
            LimitScope::Monthly => Some(30 * 86_400),
            _ => None,
        };
        out.push(window(
            format!("zai_{}", ty.to_ascii_lowercase()),
            label,
            scope,
            pct,
            time_of(l.get("nextResetTime")),
            secs,
            now,
        ));
    }
    (out, plan)
}

/// Kimi Code `usages` response.
pub fn parse_kimi(v: &Value, now: DateTime<Utc>) -> Vec<LimitWindow> {
    let mut out = Vec::new();
    let pct = |d: &Value| -> Option<f64> {
        let limit = num(d.get("limit"))?;
        let used = num(d.get("used")).or_else(|| num(d.get("remaining")).map(|r| limit - r))?;
        (limit > 0.0).then(|| used / limit * 100.0)
    };
    for l in v
        .get("limits")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(d) = l.get("detail") else { continue };
        let Some(p) = pct(d) else { continue };
        let dur = num(l.pointer("/window/duration")).unwrap_or(0.0) as i64;
        let unit = l
            .pointer("/window/timeUnit")
            .and_then(Value::as_str)
            .unwrap_or("");
        let secs = match unit {
            "TIME_UNIT_MINUTE" => dur * 60,
            "TIME_UNIT_HOUR" => dur * 3600,
            "TIME_UNIT_DAY" => dur * 86_400,
            _ => dur,
        };
        let (label, scope, key) = if secs == 5 * 3600 {
            (
                "5-hour window",
                LimitScope::Session,
                "five_hour".to_string(),
            )
        } else {
            ("Window", LimitScope::Other, format!("window_{secs}s"))
        };
        out.push(window(
            key,
            label,
            scope,
            p,
            time_of(d.get("resetTime")),
            (secs > 0).then_some(secs),
            now,
        ));
    }
    if let Some(u) = v.get("usage") {
        if let Some(p) = pct(u) {
            out.push(window(
                "seven_day".into(),
                "Weekly",
                LimitScope::Weekly,
                p,
                time_of(u.get("resetTime")),
                Some(7 * 86_400),
                now,
            ));
        }
    }
    out
}

/// OpenRouter `credits` response (management keys): `{data: {total_credits, total_usage}}`.
pub fn parse_openrouter_credits(v: &Value, now: DateTime<Utc>) -> Vec<Balance> {
    let d = v.get("data").unwrap_or(v);
    let Some(total) = num(d.get("total_credits")) else {
        return Vec::new();
    };
    if total <= 0.0 {
        return Vec::new();
    }
    let used = num(d.get("total_usage")).unwrap_or(0.0);
    vec![Balance {
        key: "credits".into(),
        label: "Credits".into(),
        kind: BalanceKind::Available,
        unit: MetricUnit::Usd,
        amount: (total - used).max(0.0),
        limit: Some(total),
        resets_at: None,
        source: LimitSource::Live,
        observed_at: now,
    }]
}

/// OpenRouter `key` response (any key): `{data: {label, usage, limit, limit_remaining,
/// is_free_tier}}`. `limit` is null on pay-as-you-go keys, so `usage` alone is still worth
/// showing.
pub fn parse_openrouter_key(v: &Value, now: DateTime<Utc>) -> Vec<Balance> {
    let d = v.get("data").unwrap_or(v);
    let make = |key: &str, kind, amount, limit| Balance {
        key: key.into(),
        label: "Key spend".into(),
        kind,
        unit: MetricUnit::Usd,
        amount,
        limit,
        resets_at: None,
        source: LimitSource::Live,
        observed_at: now,
    };
    match (num(d.get("usage")), num(d.get("limit"))) {
        (Some(used), Some(limit)) if limit > 0.0 => {
            vec![make("key_spend", BalanceKind::Spent, used, Some(limit))]
        }
        (None, Some(limit)) if limit > 0.0 => {
            let left = num(d.get("limit_remaining")).unwrap_or(limit);
            vec![make(
                "key_balance",
                BalanceKind::Available,
                left,
                Some(limit),
            )]
        }
        (Some(used), _) if used > 0.0 => vec![make("key_spend", BalanceKind::Spent, used, None)],
        _ => Vec::new(),
    }
}

/// The plan label OpenRouter reports for a key, when it has one.
pub fn parse_openrouter_label(v: &Value) -> Option<String> {
    v.pointer("/data/label")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}

impl Keyed {
    fn key(&self, env: &Environment, cfg: &Config) -> Option<String> {
        if env.is_native() {
            for v in self.env_vars {
                if let Ok(k) = std::env::var(v) {
                    if !k.trim().is_empty() {
                        return Some(k.trim().to_string());
                    }
                }
            }
            return cfg
                .provider(self.id)
                .api_key
                .clone()
                .filter(|k| !k.trim().is_empty());
        }
        None
    }
}

impl Provider for Keyed {
    fn id(&self) -> ProviderId {
        self.id
    }

    fn discover(&self, env: &Environment, cfg: &Config) -> Vec<PathBuf> {
        // A virtual source: present when a key is configured. The "dir" is the config file.
        match self.key(env, cfg) {
            Some(_) => vec![crate::paths::data_dir().join("config.json")],
            None => Vec::new(),
        }
    }

    fn read(
        &self,
        env: &Environment,
        dir: &Path,
        ctx: &ReadContext,
    ) -> Result<ProviderReading, ProviderError> {
        // Re-read the key from the environment or the saved config.
        let cfg = crate::config::Config::load(dir);
        let key = self.key(env, &cfg).ok_or(ProviderError::NotFound)?;
        let mut account = AccountInfo::hashed(self.id, &key, None, None);
        account.label = Some(format!("key …{}", &key[key.len().saturating_sub(4)..]));
        let mut limits = Vec::new();
        let mut balances = Vec::new();
        let mut warnings = Vec::new();
        if ctx.live {
            let auth = format!("Bearer {key}");
            if self.id == ProviderId::OpenRouter {
                // A management key answers /credits; a standard key answers /key. Try both and
                // only complain when neither works (a 401 from the other endpoint is normal).
                let credits = ctx
                    .http
                    .get_json(OPENROUTER_CREDITS_URL, &[("Authorization", auth.as_str())]);
                let key_info = ctx
                    .http
                    .get_json(OPENROUTER_KEY_URL, &[("Authorization", auth.as_str())]);
                if let Ok(v) = &credits {
                    balances.extend(parse_openrouter_credits(v, ctx.now));
                }
                if let Ok(v) = &key_info {
                    balances.extend(parse_openrouter_key(v, ctx.now));
                    account.plan = parse_openrouter_label(v);
                }
                if credits.is_err() && key_info.is_err() {
                    warnings.push(format!(
                        "live refresh failed ({})",
                        credits.err().map(|e| e.to_string()).unwrap_or_default()
                    ));
                }
            } else {
                match ctx
                    .http
                    .get_json(self.url, &[("Authorization", auth.as_str())])
                {
                    Ok(v) => match self.id {
                        ProviderId::Zai => {
                            let (l, plan) = parse_zai(&v, ctx.now);
                            limits = l;
                            account.plan = plan;
                        }
                        _ => limits = parse_kimi(&v, ctx.now),
                    },
                    Err(e) => warnings.push(format!("live refresh failed ({e})")),
                }
            }
        } else {
            warnings.push("live refresh is off for this provider".into());
        }
        Ok(ProviderReading {
            provider: self.id,
            env_id: env.id.clone(),
            source_dir: dir.to_path_buf(),
            account,
            credential: CredentialState::Present,
            limits,
            balances,
            events: Vec::new(),
            warnings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn fx(name: &str) -> Value {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/keyed")
            .join(name);
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }
    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 20, 23, 0, 0).unwrap()
    }

    #[test]
    fn zai_limits() {
        let (l, plan) = parse_zai(&fx("zai.json"), now());
        assert_eq!(plan.as_deref(), Some("GLM Coding Pro"));
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].scope, LimitScope::Session);
        assert!((l[0].used_percent - 37.0).abs() < 1e-9);
        assert_eq!(l[0].resets_at, from_epoch_millis(1_795_230_000_000));
        assert!(
            (l[1].used_percent - 25.0).abs() < 1e-9,
            "computed from currentValue/usage"
        );
    }

    #[test]
    fn kimi_limits() {
        let l = parse_kimi(&fx("kimi.json"), now());
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].key, "five_hour");
        assert!((l[0].used_percent - 30.0).abs() < 1e-9);
        assert_eq!(l[1].scope, LimitScope::Weekly);
        assert!((l[1].used_percent - 50.0).abs() < 1e-9);
        assert_eq!(
            l[1].resets_at.unwrap().to_rfc3339(),
            "2026-11-24T00:00:00+00:00"
        );
    }

    #[test]
    fn openrouter_key_spend() {
        let v = fx("openrouter-key.json");
        let b = parse_openrouter_key(&v, now());
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].key, "key_spend");
        assert_eq!(b[0].kind, BalanceKind::Spent);
        assert_eq!(b[0].unit, MetricUnit::Usd);
        assert!((b[0].amount - 3.5).abs() < 1e-9);
        assert_eq!(b[0].limit, Some(10.0));
        assert_eq!(
            parse_openrouter_label(&v).as_deref(),
            Some("sk-or-v1-…a1b2")
        );
    }

    #[test]
    fn openrouter_credits_balance() {
        let b = parse_openrouter_credits(&fx("openrouter-credits.json"), now());
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].key, "credits");
        assert_eq!(b[0].kind, BalanceKind::Available);
        assert!((b[0].amount - 6.4).abs() < 1e-9);
        assert_eq!(b[0].limit, Some(10.0));
    }

    #[test]
    fn openrouter_pay_as_you_go_has_no_cap() {
        let v: Value = serde_json::from_str(r#"{"data":{"usage":1.25,"limit":null}}"#).unwrap();
        let b = parse_openrouter_key(&v, now());
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].limit, None);
        assert!((b[0].amount - 1.25).abs() < 1e-9);
    }
}
