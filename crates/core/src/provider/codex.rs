//! OpenAI Codex CLI.
//!
//! Reads (per account directory: `$CODEX_HOME`, default `~/.codex`):
//! * `<dir>/auth.json`: `tokens.account_id` and the claims of `tokens.id_token` (email, plan);
//!   `auth_mode` / `OPENAI_API_KEY` presence to detect API-key logins. The access token is used
//!   only when live refresh is enabled.
//! * `<dir>/sessions/**/rollout-*.jsonl` and `<dir>/archived_sessions/*.jsonl` (files changed in
//!   the last 8 days): only `token_count` events (token numbers and the `rate_limits` snapshot
//!   the server sent) and the `model` field of `turn_context` lines. Prompts, outputs, tool
//!   calls and file paths are never parsed or stored.
//!
//! Live refresh (opt-in): `GET https://chatgpt.com/backend-api/wham/usage`.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde_json::{json, Value};

use super::{push_unique, sibling_dirs, system_time, Provider, ProviderError, ReadContext};
use crate::config::Config;
use crate::jsonl::find_files;
use crate::model::{
    AccountInfo, CredentialState, Environment, LimitScope, LimitSource, LimitWindow, ProviderId,
    ProviderReading, TokenTotals, UsageEvent,
};
use crate::timefmt::{from_epoch_secs, parse_rfc3339};

pub const USAGE_URL: &str = "https://chatgpt.com/backend-api/wham/usage";

pub struct Codex;

impl Provider for Codex {
    fn id(&self) -> ProviderId {
        ProviderId::Codex
    }

    fn discover(&self, env: &Environment, cfg: &Config) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let looks_like = |d: &Path| d.join("auth.json").is_file() || d.join("sessions").is_dir();
        if env.is_native() {
            if let Some(h) = std::env::var_os("CODEX_HOME") {
                let p = PathBuf::from(h);
                if looks_like(&p) {
                    out.push(p);
                }
            }
        }
        let default = env.home.join(".codex");
        if looks_like(&default) {
            push_unique(&mut out, default);
        }
        for d in sibling_dirs(&env.home, ".codex", "auth.json") {
            push_unique(&mut out, d);
        }
        if env.is_native() {
            for d in &cfg.codex.extra_dirs {
                if looks_like(d) {
                    push_unique(&mut out, d.clone());
                }
            }
        }
        out
    }

    fn read(
        &self,
        env: &Environment,
        dir: &Path,
        ctx: &ReadContext,
    ) -> Result<ProviderReading, ProviderError> {
        let mut warnings = Vec::new();
        let auth: Option<Value> = crate::paths::read_json(&dir.join("auth.json"));
        let (account, credential, access) = account_from_auth(auth.as_ref(), &env.id, dir, ctx.now);

        // Session logs: usage events and rate-limit snapshots in one pass per file.
        let since = system_time(ctx.since);
        let mut files = find_files(&dir.join("sessions"), ".jsonl", Some(since), 5);
        files.extend(find_files(
            &dir.join("archived_sessions"),
            ".jsonl",
            Some(since),
            1,
        ));
        let mut events = Vec::new();
        let mut latest_limits: Option<(DateTime<Utc>, Value)> = None;
        for file in &files {
            let stem = file
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let records = match ctx.records_cache.read(file, parse_log_line) {
                Ok(r) => r,
                Err(e) => {
                    log::debug!("skip {}: {e}", file.display());
                    continue;
                }
            };
            for rec in records {
                let Some(ts) = rec
                    .get("ts")
                    .and_then(Value::as_str)
                    .and_then(parse_rfc3339)
                else {
                    continue;
                };
                if let Some(rl) = rec.get("rl").filter(|v| !v.is_null()) {
                    if latest_limits.as_ref().map(|(t, _)| ts > *t).unwrap_or(true) {
                        latest_limits = Some((ts, rl.clone()));
                    }
                }
                if ts < ctx.since {
                    continue;
                }
                if let Some(ev) = record_to_event(&rec, ts, &stem) {
                    events.push(ev);
                }
            }
        }

        let mut limits = Vec::new();
        if ctx.live && credential == CredentialState::Present {
            if let Some((token, acct)) = &access {
                let auth_h = format!("Bearer {token}");
                let mut headers = vec![("Authorization", auth_h.as_str())];
                if let Some(a) = acct {
                    headers.push(("ChatGPT-Account-Id", a.as_str()));
                }
                match ctx.http.get_json(USAGE_URL, &headers) {
                    Ok(v) => limits = parse_live_usage(&v, ctx.now),
                    Err(e) => warnings.push(format!(
                        "live refresh failed ({e}); using the last reading from Codex logs"
                    )),
                }
            }
        }
        if limits.is_empty() {
            if let Some((ts, rl)) = &latest_limits {
                limits = parse_rate_limits(rl, *ts);
            }
        }
        if limits.is_empty() && credential != CredentialState::ApiKey {
            warnings.push("no limit reading yet; it appears after your next Codex turn (or enable live refresh)".into());
        }
        if credential == CredentialState::Expired {
            warnings.push("Codex login token expired; run `codex` once to refresh it".into());
        }

        Ok(ProviderReading {
            provider: ProviderId::Codex,
            env_id: env.id.clone(),
            source_dir: dir.to_path_buf(),
            account,
            credential,
            limits,
            events,
            warnings,
            balances: Vec::new(),
        })
    }
}

type Access = Option<(String, Option<String>)>;

fn account_from_auth(
    auth: Option<&Value>,
    env_id: &str,
    dir: &Path,
    now: DateTime<Utc>,
) -> (AccountInfo, CredentialState, Access) {
    let Some(auth) = auth else {
        return (
            AccountInfo::from_path(ProviderId::Codex, env_id, dir),
            CredentialState::Missing,
            None,
        );
    };
    let tokens = auth.get("tokens").filter(|t| t.is_object());
    let api_key = auth
        .get("OPENAI_API_KEY")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let Some(tokens) = tokens else {
        let state = if api_key.is_some()
            || auth.get("auth_mode").and_then(Value::as_str) == Some("apikey")
        {
            CredentialState::ApiKey
        } else {
            CredentialState::Missing
        };
        let mut a = AccountInfo::from_path(ProviderId::Codex, env_id, dir);
        if state == CredentialState::ApiKey {
            a.plan = Some("api key".into());
        }
        return (a, state, None);
    };
    let id_claims = tokens
        .get("id_token")
        .and_then(Value::as_str)
        .and_then(crate::jwt::claims);
    let openai = id_claims
        .as_ref()
        .and_then(|c| c.get("https://api.openai.com/auth"));
    let account_id = tokens
        .get("account_id")
        .and_then(Value::as_str)
        .or_else(|| {
            openai
                .and_then(|o| o.get("chatgpt_account_id"))
                .and_then(Value::as_str)
        })
        .map(str::to_string);
    let email = id_claims
        .as_ref()
        .and_then(|c| c.get("email"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let plan = openai
        .and_then(|o| o.get("chatgpt_plan_type"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let access_token = tokens
        .get("access_token")
        .and_then(Value::as_str)
        .map(str::to_string);
    let exp = access_token
        .as_deref()
        .and_then(crate::jwt::claims)
        .and_then(|c| c.get("exp").and_then(Value::as_i64))
        .and_then(from_epoch_secs);
    let state = match (&access_token, exp) {
        (None, _) => CredentialState::Missing,
        (Some(_), Some(e)) if e <= now => CredentialState::Expired,
        _ => CredentialState::Present,
    };
    let account = match &account_id {
        Some(id) => AccountInfo::hashed(ProviderId::Codex, id, email, plan),
        None => {
            let mut a = AccountInfo::from_path(ProviderId::Codex, env_id, dir);
            a.label = email;
            a.plan = plan;
            a
        }
    };
    (account, state, access_token.map(|t| (t, account_id)))
}

/// Reduce one rollout line to a compact record, or `None` if irrelevant.
///
/// `carry` remembers the model from the latest `turn_context` line of the same file.
pub fn parse_log_line(line: &str, carry: &mut String) -> Option<Value> {
    let is_turn = line.contains("\"turn_context\"");
    let is_count = line.contains("\"token_count\"");
    if !is_turn && !is_count {
        return None;
    }
    let v: Value = serde_json::from_str(line).ok()?;
    let ty = v.get("type").and_then(Value::as_str).unwrap_or("");
    let payload = v.get("payload")?;
    if ty == "turn_context" {
        if let Some(m) = payload.get("model").and_then(Value::as_str) {
            *carry = m.to_string();
        }
        return None;
    }
    if ty != "event_msg" || payload.get("type").and_then(Value::as_str) != Some("token_count") {
        return None;
    }
    let ts = v.get("timestamp").and_then(Value::as_str)?;
    let info = payload.get("info").filter(|i| !i.is_null());
    let mut rl = payload.get("rate_limits").cloned().unwrap_or(Value::Null);
    // Older Codex versions report `resets_in_seconds` relative to the event; make it absolute.
    if let (Some(obj), Some(t)) = (rl.as_object_mut(), parse_rfc3339(ts)) {
        for k in ["primary", "secondary"] {
            if let Some(w) = obj.get_mut(k).and_then(Value::as_object_mut) {
                if !w.contains_key("resets_at") {
                    if let Some(s) = w.get("resets_in_seconds").and_then(Value::as_i64) {
                        w.insert("resets_at".into(), json!(t.timestamp() + s));
                    }
                }
            }
        }
    }
    Some(json!({
        "ts": ts,
        "model": if carry.is_empty() { "unknown" } else { carry.as_str() },
        "last": info.and_then(|i| i.get("last_token_usage")).cloned().unwrap_or(Value::Null),
        "total": info.and_then(|i| i.pointer("/total_token_usage/total_tokens")).cloned().unwrap_or(Value::Null),
        "rl": rl,
    }))
}

fn record_to_event(rec: &Value, ts: DateTime<Utc>, stem: &str) -> Option<UsageEvent> {
    let last = rec.get("last").filter(|v| v.is_object())?;
    let n = |k: &str| last.get(k).and_then(Value::as_u64).unwrap_or(0);
    let cached = n("cached_input_tokens");
    let tokens = TokenTotals {
        // OpenAI reports input including cached tokens.
        input: n("input_tokens").saturating_sub(cached),
        output: n("output_tokens"),
        cache_write: n("cache_write_input_tokens"),
        cache_write_1h: 0,
        cache_read: cached,
        reasoning: n("reasoning_output_tokens"),
    };
    if tokens.total() == 0 {
        return None;
    }
    // Codex can emit the same token_count twice; the running total identifies the turn.
    let total = rec.get("total").and_then(Value::as_u64).unwrap_or(0);
    let dedup = format!("codex:{stem}:{total}");
    Some(UsageEvent {
        ts,
        model: rec
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string(),
        tokens,
        dedup,
        project: None,
        cost_usd: None,
    })
}

fn window_meta(minutes: i64) -> (String, String, LimitScope) {
    match minutes {
        300 => (
            "five_hour".into(),
            "5-hour session".into(),
            LimitScope::Session,
        ),
        10_080 => ("seven_day".into(), "Weekly".into(), LimitScope::Weekly),
        m if m >= 40_000 => ("monthly".into(), "Monthly".into(), LimitScope::Monthly),
        m if m % 60 == 0 => (
            format!("window_{m}m"),
            format!("{}-hour window", m / 60),
            LimitScope::Other,
        ),
        m => (
            format!("window_{m}m"),
            format!("{m}-minute window"),
            LimitScope::Other,
        ),
    }
}

/// Parse the `rate_limits` object from a `token_count` event.
pub fn parse_rate_limits(rl: &Value, observed_at: DateTime<Utc>) -> Vec<LimitWindow> {
    ["primary", "secondary"]
        .iter()
        .filter_map(|k| {
            let w = rl.get(*k).filter(|w| w.is_object())?;
            let used = w.get("used_percent")?.as_f64()?;
            let minutes = w.get("window_minutes").and_then(Value::as_i64)?;
            let (key, label, scope) = window_meta(minutes);
            Some(LimitWindow {
                key,
                label,
                scope,
                model: None,
                used_percent: used,
                resets_at: w
                    .get("resets_at")
                    .and_then(Value::as_i64)
                    .and_then(from_epoch_secs),
                window_seconds: Some(minutes * 60),
                source: LimitSource::SessionLog,
                observed_at,
                rolled_over: false,
            })
        })
        .collect()
}

/// Parse the live `wham/usage` response.
pub fn parse_live_usage(v: &Value, now: DateTime<Utc>) -> Vec<LimitWindow> {
    let Some(rl) = v.get("rate_limit") else {
        return Vec::new();
    };
    ["primary_window", "secondary_window"]
        .iter()
        .filter_map(|k| {
            let w = rl.get(*k).filter(|w| w.is_object())?;
            let used = w.get("used_percent")?.as_f64()?;
            let secs = w.get("limit_window_seconds").and_then(Value::as_i64)?;
            let (key, label, scope) = window_meta(secs / 60);
            let resets_at = w
                .get("reset_at")
                .and_then(Value::as_i64)
                .and_then(from_epoch_secs)
                .or_else(|| {
                    w.get("reset_after_seconds")
                        .and_then(Value::as_i64)
                        .map(|s| now + chrono::Duration::seconds(s))
                });
            Some(LimitWindow {
                key,
                label,
                scope,
                model: None,
                used_percent: used,
                resets_at,
                window_seconds: Some(secs),
                source: LimitSource::Live,
                observed_at: now,
                rolled_over: false,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::mock::MockHttp;
    use crate::http::NoNetwork;
    use crate::jsonl::FileCache;
    use crate::model::{EnvKind, EnvOs};
    use chrono::TimeZone;

    fn fixtures() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codex")
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 20, 23, 0, 0).unwrap()
    }

    fn read(home: &Path, live: bool, http: &dyn crate::http::HttpClient) -> ProviderReading {
        let env = Environment {
            id: "wsl:Ubuntu:dev".into(),
            label: "WSL · Ubuntu".into(),
            kind: EnvKind::Wsl {
                distro: "Ubuntu".into(),
                user: "dev".into(),
            },
            os: EnvOs::Linux,
            home: home.to_path_buf(),
        };
        let ec = FileCache::new();
        let rc = FileCache::new();
        let ctx = ReadContext {
            now: now(),
            since: now() - chrono::Duration::days(8),
            live,
            http,
            events_cache: &ec,
            records_cache: &rc,
        };
        let dirs = Codex.discover(&env, &Config::default());
        assert_eq!(dirs.len(), 1);
        Codex.read(&env, &dirs[0], &ctx).unwrap()
    }

    #[test]
    fn reads_account_from_auth_json() {
        let r = read(&fixtures().join("home"), false, &NoNetwork);
        assert_eq!(r.account.label.as_deref(), Some("dev@example.com"));
        assert_eq!(r.account.plan.as_deref(), Some("plus"));
        assert!(r.account.identity_known);
        assert_eq!(
            r.account.id,
            crate::model::stable_id(ProviderId::Codex, "acct-fixture-1")
        );
        assert_eq!(r.credential, CredentialState::Present);
    }

    #[test]
    fn latest_rate_limits_from_session_log() {
        let r = read(&fixtures().join("home"), false, &NoNetwork);
        assert_eq!(r.limits.len(), 2, "{:?}", r.limits);
        let five = &r.limits[0];
        assert_eq!(five.key, "five_hour");
        assert_eq!(five.used_percent, 23.0);
        assert_eq!(five.source, LimitSource::SessionLog);
        assert_eq!(five.resets_at, from_epoch_secs(1_795_225_000));
        let week = &r.limits[1];
        assert_eq!(week.key, "seven_day");
        assert_eq!(week.used_percent, 41.5);
    }

    #[test]
    fn usage_events_split_cached_input_and_dedupe_key() {
        let r = read(&fixtures().join("home"), false, &NoNetwork);
        // 3 token_count events with info, one duplicated, one with null info.
        let mut keys: Vec<_> = r.events.iter().map(|e| e.dedup.as_str()).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), 2);
        let first = r
            .events
            .iter()
            .find(|e| e.dedup.ends_with(":26216"))
            .unwrap();
        assert_eq!(first.model, "gpt-5.5-codex");
        assert_eq!(first.tokens.input, 566);
        assert_eq!(first.tokens.cache_read, 25600);
        assert_eq!(first.tokens.output, 50);
    }

    #[test]
    fn older_format_relative_reset() {
        let mut carry = String::new();
        let line = r#"{"timestamp":"2026-01-01T00:00:00Z","type":"event_msg","payload":{"type":"token_count","info":null,"rate_limits":{"primary":{"used_percent":5.0,"window_minutes":300,"resets_in_seconds":600}}}}"#;
        let rec = parse_log_line(line, &mut carry).unwrap();
        let ts = parse_rfc3339("2026-01-01T00:00:00Z").unwrap();
        let l = parse_rate_limits(&rec["rl"], ts);
        assert_eq!(l[0].resets_at.unwrap(), ts + chrono::Duration::seconds(600));
    }

    #[test]
    fn free_plan_monthly_window() {
        let rl: Value = serde_json::from_str(r#"{"primary":{"used_percent":8,"window_minutes":43200,"resets_at":1795959189},"secondary":null}"#).unwrap();
        let l = parse_rate_limits(&rl, now());
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].scope, LimitScope::Monthly);
    }

    #[test]
    fn live_usage_response() {
        let body: Value = serde_json::from_str(
            &std::fs::read_to_string(fixtures().join("wham-usage.json")).unwrap(),
        )
        .unwrap();
        let http = MockHttp::with(USAGE_URL, body);
        let r = read(&fixtures().join("home"), true, &http);
        assert_eq!(r.limits[0].source, LimitSource::Live);
        assert_eq!(r.limits[0].used_percent, 30.0);
        assert_eq!(
            r.limits[1].resets_at,
            now().checked_add_signed(chrono::Duration::seconds(86_400))
        );
        let calls = http.calls.lock().unwrap();
        assert!(calls[0]
            .1
            .iter()
            .any(|(k, v)| k == "ChatGPT-Account-Id" && v == "acct-fixture-1"));
    }

    #[test]
    fn api_key_login() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".codex")).unwrap();
        std::fs::write(
            dir.path().join(".codex/auth.json"),
            r#"{"OPENAI_API_KEY":"sk-test","tokens":null}"#,
        )
        .unwrap();
        let r = read(dir.path(), false, &NoNetwork);
        assert_eq!(r.credential, CredentialState::ApiKey);
        assert!(r.warnings.is_empty());
    }
}
