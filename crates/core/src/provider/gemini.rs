//! Gemini CLI and Qwen Code (a Gemini CLI fork with the same on-disk layout).
//!
//! Reads (per environment, including WSL):
//! * `~/.gemini/oauth_creds.json` (`~/.qwen/oauth_creds.json`): `id_token` claims (email),
//!   `expiry_date`; the `access_token` only with live refresh (Gemini only).
//! * `~/.gemini/tmp/<project hash>/chats/*.json` (`~/.qwen/tmp/...`): recorded sessions. Only
//!   `sessionId`, and per message `id`, `type`, `timestamp`, `model` and `tokens` are parsed;
//!   message content is skipped.
//!
//! Live refresh (Gemini, opt-in):
//! `POST https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist` (finds the project),
//! then `POST https://cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota`. Note: Google
//! stopped serving this for personal Google accounts in 2026; Workspace and Code Assist
//! Standard/Enterprise accounts still get quota buckets.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{system_time, Provider, ProviderError, ReadContext};
use crate::config::Config;
use crate::jsonl::find_files;
use crate::model::{
    AccountInfo, CredentialState, Environment, LimitScope, LimitSource, LimitWindow, ProviderId,
    ProviderReading, TokenTotals, UsageEvent,
};
use crate::timefmt::{from_epoch_millis, parse_rfc3339};

pub const LOAD_URL: &str = "https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist";
pub const QUOTA_URL: &str = "https://cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota";

pub struct GeminiLike {
    pub id: ProviderId,
    pub dir_name: &'static str,
    pub has_quota_api: bool,
}

pub const GEMINI: GeminiLike = GeminiLike {
    id: ProviderId::Gemini,
    dir_name: ".gemini",
    has_quota_api: true,
};
pub const QWEN: GeminiLike = GeminiLike {
    id: ProviderId::Qwen,
    dir_name: ".qwen",
    has_quota_api: false,
};

#[derive(Deserialize)]
struct Session {
    #[serde(rename = "sessionId")]
    session_id: Option<String>,
    #[serde(default)]
    messages: Vec<Message>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<String>,
    model: Option<String>,
    tokens: Option<Tokens>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Tokens {
    input: u64,
    output: u64,
    cached: u64,
    thoughts: u64,
    tool: u64,
}

/// Usage events from one recorded session file.
pub fn parse_session(text: &str, file_stem: &str) -> Vec<UsageEvent> {
    let Ok(s) = serde_json::from_str::<Session>(text) else {
        return Vec::new();
    };
    let sid = s.session_id.unwrap_or_else(|| file_stem.to_string());
    s.messages
        .into_iter()
        .enumerate()
        .filter_map(|(i, m)| {
            if !matches!(
                m.kind.as_deref(),
                Some("gemini") | Some("qwen") | Some("assistant")
            ) {
                return None;
            }
            let t = m.tokens?;
            let ts = parse_rfc3339(m.timestamp.as_deref()?)?;
            let tokens = TokenTotals {
                // Gemini reports prompt tokens including cached ones.
                input: (t.input + t.tool).saturating_sub(t.cached),
                output: t.output + t.thoughts,
                cache_write: 0,
                cache_write_1h: 0,
                cache_read: t.cached,
                reasoning: t.thoughts,
            };
            (tokens.total() > 0).then(|| UsageEvent {
                ts,
                model: m.model.unwrap_or_else(|| "unknown".into()),
                tokens,
                dedup: format!("{sid}:{}", m.id.unwrap_or_else(|| i.to_string())),
                project: None,
                cost_usd: None,
            })
        })
        .collect()
}

/// Quota buckets from `retrieveUserQuota`: one window per model (highest use wins).
pub fn parse_quota(v: &Value, now: DateTime<Utc>) -> Vec<LimitWindow> {
    let mut by_model: Vec<LimitWindow> = Vec::new();
    for b in v
        .get("buckets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(frac) = b.get("remainingFraction").and_then(Value::as_f64) else {
            continue;
        };
        let model = b
            .get("modelId")
            .and_then(Value::as_str)
            .unwrap_or("all models")
            .to_string();
        let used = ((1.0 - frac) * 100.0).clamp(0.0, 100.0);
        let resets_at = b
            .get("resetTime")
            .and_then(Value::as_str)
            .and_then(parse_rfc3339);
        let window_seconds = resets_at.map(|r| {
            if (r - now).num_hours() <= 24 {
                86_400
            } else {
                7 * 86_400
            }
        });
        match by_model
            .iter_mut()
            .find(|w| w.model.as_deref() == Some(model.as_str()))
        {
            Some(w) if w.used_percent >= used => {}
            Some(w) => {
                w.used_percent = used;
                w.resets_at = resets_at;
            }
            None => by_model.push(LimitWindow {
                key: format!("quota_{}", model.replace(['.', ' '], "_")),
                label: format!("{model} (daily)"),
                scope: LimitScope::Other,
                model: Some(model),
                used_percent: used,
                resets_at,
                window_seconds,
                source: LimitSource::Live,
                observed_at: now,
                rolled_over: false,
            }),
        }
    }
    by_model
}

impl Provider for GeminiLike {
    fn id(&self) -> ProviderId {
        self.id
    }

    fn discover(&self, env: &Environment, _cfg: &Config) -> Vec<PathBuf> {
        let dir = env.home.join(self.dir_name);
        if dir.join("oauth_creds.json").is_file() || dir.join("tmp").is_dir() {
            vec![dir]
        } else {
            Vec::new()
        }
    }

    fn read(
        &self,
        env: &Environment,
        dir: &Path,
        ctx: &ReadContext,
    ) -> Result<ProviderReading, ProviderError> {
        let mut warnings = Vec::new();
        let creds: Option<Value> = crate::paths::read_json(&dir.join("oauth_creds.json"));
        let claims = creds
            .as_ref()
            .and_then(|c| c.get("id_token"))
            .and_then(Value::as_str)
            .and_then(crate::jwt::claims);
        let email = claims
            .as_ref()
            .and_then(|c| c.get("email"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let sub = claims
            .as_ref()
            .and_then(|c| c.get("sub"))
            .and_then(Value::as_str);
        let account = match (sub, &email) {
            (Some(s), _) => AccountInfo::hashed(self.id, s, email.clone(), None),
            (None, Some(e)) => AccountInfo::hashed(self.id, e, email.clone(), None),
            _ => AccountInfo::from_path(self.id, &env.id, dir),
        };
        let token = creds
            .as_ref()
            .and_then(|c| c.get("access_token"))
            .and_then(Value::as_str);
        let expired = creds
            .as_ref()
            .and_then(|c| c.get("expiry_date"))
            .and_then(Value::as_i64)
            .and_then(from_epoch_millis)
            .map(|e| e <= ctx.now)
            .unwrap_or(false);
        let credential = match (token, expired) {
            (None, _) => CredentialState::Missing,
            (Some(_), true) => CredentialState::Expired,
            _ => CredentialState::Present,
        };

        let mut limits = Vec::new();
        if self.has_quota_api && ctx.live && credential == CredentialState::Present {
            let auth = format!("Bearer {}", token.unwrap_or_default());
            let headers = [("Authorization", auth.as_str())];
            let load = ctx.http.post_json(
                LOAD_URL,
                &headers,
                &json!({"metadata": {"ideType": "GEMINI_CLI", "pluginType": "GEMINI"}}),
            );
            let project = load.as_ref().ok().and_then(|v| {
                v.get("cloudaicompanionProject").and_then(|p| {
                    p.as_str()
                        .map(str::to_string)
                        .or_else(|| p.get("id").and_then(Value::as_str).map(str::to_string))
                })
            });
            let body = match &project {
                Some(p) => json!({ "project": p }),
                None => json!({}),
            };
            match ctx.http.post_json(QUOTA_URL, &headers, &body) {
                Ok(v) => limits = parse_quota(&v, ctx.now),
                Err(e) => warnings.push(format!("live refresh failed ({e}); personal Google accounts no longer get CLI quota data")),
            }
        }

        let since = system_time(ctx.since);
        let mut events = Vec::new();
        for file in find_files(&dir.join("tmp"), ".json", Some(since), 4) {
            if !file.parent().map(|p| p.ends_with("chats")).unwrap_or(false) {
                continue;
            }
            let stem = file
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            if let Ok(text) = std::fs::read_to_string(&file) {
                events.extend(
                    parse_session(&text, &stem)
                        .into_iter()
                        .filter(|e| e.ts >= ctx.since)
                        .map(|mut e| {
                            e.dedup = format!("{}:{}", self.id.as_str(), e.dedup);
                            e
                        }),
                );
            }
        }

        Ok(ProviderReading {
            provider: self.id,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::mock::MockHttp;
    use crate::jsonl::FileCache;
    use crate::model::{EnvKind, EnvOs};
    use chrono::TimeZone;

    fn fixtures() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/gemini")
    }
    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 20, 23, 0, 0).unwrap()
    }

    #[test]
    fn session_tokens() {
        let text = std::fs::read_to_string(
            fixtures().join("home/.gemini/tmp/abc123/chats/session-2026-11-20.json"),
        )
        .unwrap();
        let ev = parse_session(&text, "s");
        assert_eq!(ev.len(), 2, "user messages are skipped");
        assert_eq!(ev[0].model, "gemini-2.5-pro");
        assert_eq!(ev[0].tokens.input, 1200 + 50 - 800);
        assert_eq!(ev[0].tokens.cache_read, 800);
        assert_eq!(ev[0].tokens.output, 300 + 120);
        assert_eq!(ev[0].dedup, "sess-1:m2");
    }

    #[test]
    fn quota_buckets() {
        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(fixtures().join("quota.json")).unwrap())
                .unwrap();
        let l = parse_quota(&v, now());
        assert_eq!(l.len(), 2);
        let pro = l
            .iter()
            .find(|w| w.model.as_deref() == Some("gemini-2.5-pro"))
            .unwrap();
        assert!(
            (pro.used_percent - 40.0).abs() < 1e-9,
            "highest use of the model's buckets"
        );
        assert_eq!(pro.window_seconds, Some(86_400));
    }

    #[test]
    fn reads_home_with_live_quota() {
        let env = Environment {
            id: "linux".into(),
            label: "Linux".into(),
            kind: EnvKind::Native,
            os: EnvOs::Linux,
            home: fixtures().join("home"),
        };
        let dirs = GEMINI.discover(&env, &Config::default());
        assert_eq!(dirs.len(), 1);
        let mut http = MockHttp::with(LOAD_URL, json!({"cloudaicompanionProject": "proj-1"}));
        http.responses.insert(
            QUOTA_URL.into(),
            serde_json::from_str(&std::fs::read_to_string(fixtures().join("quota.json")).unwrap())
                .unwrap(),
        );
        let (ec, rc) = (FileCache::new(), FileCache::new());
        let ctx = ReadContext {
            now: now(),
            since: now() - chrono::Duration::days(8),
            live: true,
            http: &http,
            events_cache: &ec,
            records_cache: &rc,
        };
        let r = GEMINI.read(&env, &dirs[0], &ctx).unwrap();
        assert_eq!(r.account.label.as_deref(), Some("dev@example.com"));
        assert_eq!(r.credential, CredentialState::Present);
        assert_eq!(r.limits.len(), 2);
        assert_eq!(r.events.len(), 2);
        // Qwen uses the same parser but no quota API and its own directory.
        assert!(QWEN.discover(&env, &Config::default()).is_empty());
    }
}
