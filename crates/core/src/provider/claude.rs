//! Claude Code.
//!
//! Reads (per account directory, default `~/.claude`):
//! * `~/.claude.json` (or `<dir>/.claude.json` for a custom `CLAUDE_CONFIG_DIR`): the keys
//!   `oauthAccount` (account id, email) and `cachedUsageUtilization` (Claude Code's own cached
//!   copy of the usage-limit response, with its fetch time).
//! * `<dir>/.credentials.json`: the key `claudeAiOauth` for plan name and token expiry; the
//!   access token is used only when live refresh is enabled.
//! * `<dir>/projects/**/*.jsonl` and `~/.config/claude/projects/**/*.jsonl`: only the
//!   `timestamp`, `requestId`, `message.id`, `message.model` and `message.usage` fields of
//!   assistant lines. Message content is skipped by the parser and never stored.
//!
//! Live refresh (opt-in): `GET https://api.anthropic.com/api/oauth/usage`.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;

use super::{
    project_name, push_unique, sibling_dirs, system_time, Provider, ProviderError, ReadContext,
};
use crate::config::Config;
use crate::jsonl::find_files;
use crate::model::{
    AccountInfo, CredentialState, Environment, LimitScope, LimitSource, LimitWindow, ProviderId,
    ProviderReading, TokenTotals, UsageEvent,
};
use crate::timefmt::{from_epoch_millis, parse_rfc3339};

pub const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
pub const OAUTH_BETA: &str = "oauth-2025-04-20";

pub struct Claude;

const FIVE_HOURS: i64 = 5 * 3600;
/// A cached reading older than this is flagged as stale.
const STALE_CACHE_HOURS: i64 = 6;
const SEVEN_DAYS: i64 = 7 * 86_400;

impl Provider for Claude {
    fn id(&self) -> ProviderId {
        ProviderId::Claude
    }

    fn discover(&self, env: &Environment, cfg: &Config) -> Vec<PathBuf> {
        let home = &env.home;
        let mut out = Vec::new();
        let default = home.join(".claude");
        let xdg = home.join(".config").join("claude");
        if default.is_dir() {
            out.push(default);
        } else if xdg.is_dir() {
            out.push(xdg);
        }
        for d in sibling_dirs(home, ".claude", ".credentials.json") {
            push_unique(&mut out, d);
        }
        if env.is_native() {
            if let Some(d) = std::env::var_os("CLAUDE_CONFIG_DIR") {
                for part in std::env::split_paths(&d) {
                    if part.is_dir() {
                        push_unique(&mut out, part);
                    }
                }
            }
            for d in &cfg.claude.extra_dirs {
                if d.is_dir() {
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
        let home = &env.home;
        let is_default = dir == home.join(".claude") || dir == home.join(".config").join("claude");
        let mut warnings = Vec::new();

        // Account + cached limits.
        let state_candidates: Vec<PathBuf> = if is_default {
            vec![home.join(".claude.json"), dir.join(".claude.json")]
        } else {
            vec![dir.join(".claude.json")]
        };
        let state: Option<Value> = state_candidates
            .iter()
            .find_map(|p| crate::paths::read_json(p));
        let creds: Option<Value> = crate::paths::read_json(&dir.join(".credentials.json"));
        let oauth = creds.as_ref().and_then(|c| c.get("claudeAiOauth"));

        let account = account_info(state.as_ref(), oauth, &env.id, dir);
        let credential = credential_state(oauth, ctx.now);

        let mut limits = Vec::new();
        if ctx.live && credential == CredentialState::Present {
            if let Some(token) = oauth
                .and_then(|o| o.get("accessToken"))
                .and_then(Value::as_str)
            {
                let auth = format!("Bearer {token}");
                match ctx.http.get_json(
                    USAGE_URL,
                    &[("Authorization", &auth), ("anthropic-beta", OAUTH_BETA)],
                ) {
                    Ok(v) => limits = parse_utilization(&v, LimitSource::Live, ctx.now),
                    Err(e) => warnings.push(format!(
                        "live refresh failed ({e}); using Claude Code's cached reading"
                    )),
                }
            }
        }
        if limits.is_empty() {
            if let Some(cached) = state.as_ref().and_then(|s| s.get("cachedUsageUtilization")) {
                let same_account = match (
                    cached.get("accountUuid").and_then(Value::as_str),
                    state
                        .as_ref()
                        .and_then(|s| s.pointer("/oauthAccount/accountUuid"))
                        .and_then(Value::as_str),
                ) {
                    (Some(a), Some(b)) => a == b,
                    _ => true,
                };
                let observed = cached
                    .get("fetchedAtMs")
                    .and_then(Value::as_i64)
                    .and_then(from_epoch_millis)
                    .unwrap_or(ctx.now);
                if same_account {
                    if let Some(u) = cached.get("utilization") {
                        limits = parse_utilization(u, LimitSource::VendorCache, observed);
                    }
                    // Claude Code refreshes this cache only occasionally (e.g. on /usage), so
                    // it can be days old. Say so instead of presenting it as current.
                    let age = ctx.now - observed;
                    if !limits.is_empty() && age > chrono::Duration::hours(STALE_CACHE_HOURS) {
                        warnings.push(format!(
                            "Claude Code's cached limit reading is {} old; turn on live refresh \
                             for current numbers (or run /usage in Claude Code)",
                            crate::timefmt::human_duration(age.num_seconds())
                        ));
                    }
                }
            }
        }
        if limits.is_empty() && credential != CredentialState::ApiKey {
            warnings.push(
                "no limit reading yet; it appears after Claude Code runs (or enable live refresh)"
                    .into(),
            );
        }
        if credential == CredentialState::Expired {
            warnings
                .push("Claude Code login token expired; run `claude` once to refresh it".into());
        }

        // Token usage from logs.
        let mut roots = vec![dir.join("projects")];
        if is_default {
            for alt in [
                home.join(".claude").join("projects"),
                home.join(".config").join("claude").join("projects"),
            ] {
                if !roots.contains(&alt) {
                    roots.push(alt);
                }
            }
        }
        let since = system_time(ctx.since);
        let mut events = Vec::new();
        for root in roots.iter().filter(|r| r.is_dir()) {
            for file in find_files(root, ".jsonl", Some(since), 6) {
                match ctx.events_cache.read(&file, |line, _| parse_log_line(line)) {
                    Ok(evs) => events.extend(evs.into_iter().filter(|e| e.ts >= ctx.since)),
                    Err(e) => log::debug!("skip {}: {e}", file.display()),
                }
            }
        }

        Ok(ProviderReading {
            provider: ProviderId::Claude,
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

fn account_info(
    state: Option<&Value>,
    oauth: Option<&Value>,
    env_id: &str,
    dir: &Path,
) -> AccountInfo {
    let acct = state.and_then(|s| s.get("oauthAccount"));
    let uuid = acct
        .and_then(|a| a.get("accountUuid"))
        .and_then(Value::as_str)
        .or_else(|| {
            state
                .and_then(|s| s.pointer("/cachedUsageUtilization/accountUuid"))
                .and_then(Value::as_str)
        });
    let email = acct
        .and_then(|a| a.get("emailAddress"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let plan = plan_name(oauth);
    match uuid {
        Some(u) => AccountInfo::hashed(ProviderId::Claude, u, email, plan),
        None => {
            let mut a = AccountInfo::from_path(ProviderId::Claude, env_id, dir);
            a.label = email;
            a.plan = plan;
            a
        }
    }
}

fn plan_name(oauth: Option<&Value>) -> Option<String> {
    let o = oauth?;
    let sub = o.get("subscriptionType").and_then(Value::as_str)?;
    let tier = o.get("rateLimitTier").and_then(Value::as_str).unwrap_or("");
    let mult = ["20x", "5x"].into_iter().find(|m| tier.contains(m));
    Some(match mult {
        Some(m) => format!("{sub} {m}"),
        None => sub.to_string(),
    })
}

fn credential_state(oauth: Option<&Value>, now: DateTime<Utc>) -> CredentialState {
    let Some(o) = oauth else {
        return CredentialState::Missing;
    };
    if o.get("accessToken").and_then(Value::as_str).is_none() {
        return CredentialState::Missing;
    }
    match o
        .get("expiresAt")
        .and_then(Value::as_i64)
        .and_then(from_epoch_millis)
    {
        Some(exp) if exp <= now => CredentialState::Expired,
        _ => CredentialState::Present,
    }
}

/// Parse the usage-limit object (live response, or `cachedUsageUtilization.utilization`).
///
/// Known keys: `five_hour`, `seven_day`, and per-model weekly windows `seven_day_<model>`
/// (`opus`, `sonnet`, ...). Unknown or null keys are ignored. `utilization` is a percentage.
pub fn parse_utilization(
    v: &Value,
    source: LimitSource,
    observed_at: DateTime<Utc>,
) -> Vec<LimitWindow> {
    let mut out = Vec::new();
    let Some(obj) = v.as_object() else {
        return out;
    };
    let window = |key: &str,
                  label: String,
                  scope: LimitScope,
                  model: Option<String>,
                  secs: i64|
     -> Option<LimitWindow> {
        let w = obj.get(key)?;
        let used = w.get("utilization")?.as_f64()?;
        Some(LimitWindow {
            key: key.to_string(),
            label,
            scope,
            model,
            used_percent: used,
            resets_at: w
                .get("resets_at")
                .and_then(Value::as_str)
                .and_then(parse_rfc3339),
            window_seconds: Some(secs),
            source,
            observed_at,
            rolled_over: false,
        })
    };
    out.extend(window(
        "five_hour",
        "5-hour session".into(),
        LimitScope::Session,
        None,
        FIVE_HOURS,
    ));
    out.extend(window(
        "seven_day",
        "Weekly (all models)".into(),
        LimitScope::Weekly,
        None,
        SEVEN_DAYS,
    ));
    for model in ["opus", "sonnet", "haiku", "fable"] {
        let key = format!("seven_day_{model}");
        let label = format!("Weekly ({}{})", model[..1].to_uppercase(), &model[1..]);
        out.extend(window(
            &key,
            label,
            LimitScope::WeeklyModel,
            Some(model.to_string()),
            SEVEN_DAYS,
        ));
    }
    out
}

#[derive(Deserialize)]
struct LogLine {
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<String>,
    #[serde(rename = "requestId")]
    request_id: Option<String>,
    message: Option<LogMessage>,
    cwd: Option<String>,
}

#[derive(Deserialize)]
struct LogMessage {
    id: Option<String>,
    model: Option<String>,
    usage: Option<LogUsage>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct LogUsage {
    input_tokens: u64,
    output_tokens: u64,
    cache_creation_input_tokens: u64,
    cache_read_input_tokens: u64,
    cache_creation: Option<CacheCreation>,
    output_tokens_details: Option<OutputDetails>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CacheCreation {
    ephemeral_5m_input_tokens: u64,
    ephemeral_1h_input_tokens: u64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct OutputDetails {
    thinking_tokens: u64,
}

/// Extract one usage event from a Claude Code transcript line, or `None` for any line that is
/// not an assistant message with usage. Only numeric fields and the model id are kept.
pub fn parse_log_line(line: &str) -> Option<UsageEvent> {
    // Cheap pre-filter: most lines (user turns, tool results) have no usage block.
    if !line.contains("\"usage\"") {
        return None;
    }
    let l: LogLine = serde_json::from_str(line).ok()?;
    if l.kind.as_deref() != Some("assistant") {
        return None;
    }
    let msg = l.message?;
    let usage = msg.usage?;
    let model = msg.model.unwrap_or_else(|| "unknown".into());
    if model == "<synthetic>" {
        return None;
    }
    let ts = parse_rfc3339(l.timestamp.as_deref()?)?;
    let (w5, w1h) = match &usage.cache_creation {
        Some(c) if c.ephemeral_5m_input_tokens + c.ephemeral_1h_input_tokens > 0 => {
            (c.ephemeral_5m_input_tokens, c.ephemeral_1h_input_tokens)
        }
        _ => (usage.cache_creation_input_tokens, 0),
    };
    let tokens = TokenTotals {
        input: usage.input_tokens,
        output: usage.output_tokens,
        cache_write: w5,
        cache_write_1h: w1h,
        cache_read: usage.cache_read_input_tokens,
        reasoning: usage
            .output_tokens_details
            .map(|d| d.thinking_tokens)
            .unwrap_or(0),
    };
    if tokens.total() == 0 {
        return None;
    }
    // Claude Code writes one line per content block of the same API response, each carrying
    // the same usage. message.id + requestId identifies the response (as ccusage does).
    let dedup = match (msg.id, l.request_id) {
        (Some(m), Some(r)) => format!("claude:{m}:{r}"),
        (Some(m), None) => format!("claude:{m}"),
        _ => format!(
            "claude:{}:{}:{}",
            ts.timestamp_millis(),
            model,
            tokens.total()
        ),
    };
    Some(UsageEvent {
        ts,
        model,
        tokens,
        dedup,
        project: l.cwd.as_deref().and_then(project_name),
        cost_usd: None,
    })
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
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/claude")
    }

    fn env_at(home: PathBuf) -> Environment {
        Environment {
            id: "linux".into(),
            label: "Linux".into(),
            kind: EnvKind::Native,
            os: EnvOs::Linux,
            home,
        }
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 20, 23, 0, 0).unwrap()
    }

    fn read_fixture(
        home: &Path,
        live: bool,
        http: &dyn crate::http::HttpClient,
    ) -> ProviderReading {
        let env = env_at(home.to_path_buf());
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
        let dirs = Claude.discover(&env, &Config::default());
        assert_eq!(dirs.len(), 1, "{dirs:?}");
        Claude.read(&env, &dirs[0], &ctx).unwrap()
    }

    #[test]
    fn parses_assistant_usage_line() {
        let line = std::fs::read_to_string(fixtures().join("lines/assistant.jsonl")).unwrap();
        let ev = parse_log_line(line.trim()).unwrap();
        assert_eq!(ev.model, "claude-opus-5-5");
        assert_eq!(ev.tokens.input, 2);
        assert_eq!(ev.tokens.output, 362);
        assert_eq!(ev.tokens.cache_write, 0);
        assert_eq!(ev.tokens.cache_write_1h, 65573);
        assert_eq!(ev.tokens.cache_read, 25153);
        assert_eq!(ev.tokens.reasoning, 80);
        assert_eq!(ev.dedup, "claude:msg_01ABC:req_01XYZ");
    }

    #[test]
    fn legacy_usage_without_cache_breakdown() {
        let line = r#"{"type":"assistant","timestamp":"2025-08-01T10:00:00Z","requestId":"r","message":{"id":"m","model":"claude-sonnet-4-20250514","usage":{"input_tokens":10,"output_tokens":5,"cache_creation_input_tokens":100,"cache_read_input_tokens":7}}}"#;
        let ev = parse_log_line(line).unwrap();
        assert_eq!(ev.tokens.cache_write, 100);
        assert_eq!(ev.tokens.cache_write_1h, 0);
    }

    #[test]
    fn ignores_non_usage_lines() {
        for line in std::fs::read_to_string(fixtures().join("lines/ignored.jsonl"))
            .unwrap()
            .lines()
        {
            assert!(parse_log_line(line).is_none(), "{line}");
        }
    }

    #[test]
    fn parses_cached_utilization_with_per_model() {
        let v: Value = serde_json::from_str(
            &std::fs::read_to_string(fixtures().join("usage-response.json")).unwrap(),
        )
        .unwrap();
        let limits = parse_utilization(&v, LimitSource::Live, now());
        let keys: Vec<&str> = limits.iter().map(|l| l.key.as_str()).collect();
        assert_eq!(keys, vec!["five_hour", "seven_day", "seven_day_opus"]);
        assert_eq!(limits[0].used_percent, 37.0);
        assert_eq!(limits[0].scope, LimitScope::Session);
        assert_eq!(limits[2].model.as_deref(), Some("opus"));
        assert_eq!(
            limits[1].resets_at.unwrap().to_rfc3339(),
            "2026-11-24T08:00:00+00:00"
        );
    }

    #[test]
    fn reads_full_home_offline() {
        let r = read_fixture(&fixtures().join("home"), false, &NoNetwork);
        assert_eq!(r.account.label.as_deref(), Some("dev@example.com"));
        assert_eq!(r.account.plan.as_deref(), Some("max 5x"));
        assert!(r.account.identity_known);
        assert_eq!(r.credential, CredentialState::Present);
        assert_eq!(r.limits.len(), 2);
        assert_eq!(r.limits[0].source, LimitSource::VendorCache);
        assert_eq!(r.limits[0].used_percent, 42.0);
        assert_eq!(
            r.limits[0].observed_at,
            from_epoch_millis(1_795_215_600_000).unwrap()
        );
        // 3 usage lines, one duplicated (same message id + request id) and one too old.
        let mut d: Vec<_> = r.events.iter().map(|e| e.dedup.clone()).collect();
        d.sort();
        d.dedup();
        assert_eq!(d.len(), 2);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    }

    #[test]
    fn live_refresh_uses_endpoint_and_beta_header() {
        let body: Value = serde_json::from_str(
            &std::fs::read_to_string(fixtures().join("usage-response.json")).unwrap(),
        )
        .unwrap();
        let http = MockHttp::with(USAGE_URL, body);
        let r = read_fixture(&fixtures().join("home"), true, &http);
        assert_eq!(r.limits[0].source, LimitSource::Live);
        assert_eq!(r.limits[0].used_percent, 37.0);
        let calls = http.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert!(calls[0]
            .1
            .iter()
            .any(|(k, v)| k == "anthropic-beta" && v == OAUTH_BETA));
        assert!(calls[0]
            .1
            .iter()
            .any(|(k, v)| k == "Authorization" && v == "Bearer test-access-token"));
    }

    #[test]
    fn live_failure_falls_back_to_cache() {
        let http = MockHttp::default();
        let r = read_fixture(&fixtures().join("home"), true, &http);
        assert_eq!(r.limits[0].source, LimitSource::VendorCache);
        assert!(r.warnings.iter().any(|w| w.contains("live refresh failed")));
    }

    #[test]
    fn expired_token_never_used_live() {
        let dir = tempfile::tempdir().unwrap();
        let claude = dir.path().join(".claude");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::write(
            claude.join(".credentials.json"),
            r#"{"claudeAiOauth":{"accessToken":"t","expiresAt":1000,"subscriptionType":"pro"}}"#,
        )
        .unwrap();
        let http = MockHttp::default();
        let r = read_fixture(dir.path(), true, &http);
        assert_eq!(r.credential, CredentialState::Expired);
        assert!(http.calls.lock().unwrap().is_empty());
        assert!(!r.account.identity_known);
    }

    #[test]
    fn ignores_cache_of_other_account() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".claude")).unwrap();
        std::fs::write(
            dir.path().join(".claude.json"),
            r#"{"oauthAccount":{"accountUuid":"a"},"cachedUsageUtilization":{"accountUuid":"b","fetchedAtMs":1,"utilization":{"five_hour":{"utilization":50,"resets_at":null}}}}"#,
        )
        .unwrap();
        let r = read_fixture(dir.path(), false, &NoNetwork);
        assert!(r.limits.is_empty());
    }

    #[test]
    fn stale_cache_is_flagged() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".claude")).unwrap();
        // fetchedAtMs 2026-11-17T23:00Z: three days before now().
        std::fs::write(
            dir.path().join(".claude.json"),
            r#"{"oauthAccount":{"accountUuid":"a"},"cachedUsageUtilization":{"accountUuid":"a","fetchedAtMs":1794956400000,"utilization":{"seven_day":{"utilization":40,"resets_at":"2026-11-24T00:00:00Z"}}}}"#,
        )
        .unwrap();
        let r = read_fixture(dir.path(), false, &NoNetwork);
        assert_eq!(r.limits.len(), 1);
        assert!(
            r.warnings.iter().any(|w| w.contains("3d 0h old")),
            "{:?}",
            r.warnings
        );
    }

    #[test]
    fn discovers_sibling_account_dirs() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".claude")).unwrap();
        std::fs::create_dir_all(dir.path().join(".claude-work")).unwrap();
        std::fs::write(dir.path().join(".claude-work/.credentials.json"), "{}").unwrap();
        std::fs::create_dir_all(dir.path().join(".claude-nocreds")).unwrap();
        let env = env_at(dir.path().to_path_buf());
        let dirs = Claude.discover(&env, &Config::default());
        assert_eq!(dirs.len(), 2);
        assert!(dirs[1].ends_with(".claude-work"));
    }
}
