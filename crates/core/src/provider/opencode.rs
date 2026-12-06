//! OpenCode (sst/opencode).
//!
//! Reads `~/.local/share/opencode/storage/message/<session>/<message>.json` (also under WSL).
//! Only assistant messages' `id`, `sessionID`, `modelID`, `time.created` and `tokens` are
//! parsed. OpenCode talks to many model vendors with your own keys, so there is no plan limit;
//! Tracker shows tokens and cost.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::{system_time, Provider, ProviderError, ReadContext};
use crate::config::Config;
use crate::jsonl::find_files;
use crate::model::{
    AccountInfo, CredentialState, Environment, ProviderId, ProviderReading, TokenTotals, UsageEvent,
};

pub struct OpenCode;

#[derive(Deserialize)]
struct Msg {
    id: Option<String>,
    #[serde(rename = "sessionID")]
    session_id: Option<String>,
    role: Option<String>,
    #[serde(rename = "modelID")]
    model_id: Option<String>,
    time: Option<Time>,
    tokens: Option<Tok>,
    path: Option<MsgPath>,
}

#[derive(Deserialize)]
struct MsgPath {
    cwd: Option<String>,
}

#[derive(Deserialize)]
struct Time {
    created: Option<i64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Tok {
    input: u64,
    output: u64,
    reasoning: u64,
    cache: Cache,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Cache {
    read: u64,
    write: u64,
}

pub fn parse_message(text: &str) -> Option<UsageEvent> {
    let m: Msg = serde_json::from_str(text).ok()?;
    if m.role.as_deref() != Some("assistant") {
        return None;
    }
    let t = m.tokens?;
    let ts = crate::timefmt::from_epoch_millis(m.time?.created?)?;
    let tokens = TokenTotals {
        input: t.input,
        output: t.output + t.reasoning,
        cache_write: t.cache.write,
        cache_write_1h: 0,
        cache_read: t.cache.read,
        reasoning: t.reasoning,
    };
    (tokens.total() > 0).then(|| UsageEvent {
        ts,
        model: m.model_id.unwrap_or_else(|| "unknown".into()),
        tokens,
        dedup: format!(
            "opencode:{}:{}",
            m.session_id.unwrap_or_default(),
            m.id.unwrap_or_default()
        ),
        project: m
            .path
            .and_then(|p| p.cwd)
            .as_deref()
            .and_then(super::project_name),
        cost_usd: None,
    })
}

impl Provider for OpenCode {
    fn id(&self) -> ProviderId {
        ProviderId::OpenCode
    }

    fn discover(&self, env: &Environment, _cfg: &Config) -> Vec<PathBuf> {
        let dir = env.home.join(".local").join("share").join("opencode");
        if dir.join("storage").join("message").is_dir() {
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
        let since = system_time(ctx.since);
        let events = find_files(
            &dir.join("storage").join("message"),
            ".json",
            Some(since),
            2,
        )
        .into_iter()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .filter_map(|t| parse_message(&t))
        .filter(|e| e.ts >= ctx.since)
        .collect();
        let mut account = AccountInfo::from_path(ProviderId::OpenCode, &env.id, dir);
        account.plan = Some("your API keys".into());
        Ok(ProviderReading {
            provider: ProviderId::OpenCode,
            env_id: env.id.clone(),
            source_dir: dir.to_path_buf(),
            account,
            credential: CredentialState::ApiKey,
            limits: Vec::new(),
            events,
            warnings: Vec::new(),
            balances: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::NoNetwork;
    use crate::jsonl::FileCache;
    use crate::model::{EnvKind, EnvOs};
    use chrono::{DateTime, TimeZone, Utc};

    #[test]
    fn reads_message_store() {
        let home = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/opencode/home");
        let env = Environment {
            id: "linux".into(),
            label: "Linux".into(),
            kind: EnvKind::Native,
            os: EnvOs::Linux,
            home,
        };
        let dirs = OpenCode.discover(&env, &Config::default());
        assert_eq!(dirs.len(), 1);
        let now: DateTime<Utc> = Utc.with_ymd_and_hms(2026, 11, 20, 23, 0, 0).unwrap();
        let (ec, rc) = (FileCache::new(), FileCache::new());
        let ctx = ReadContext {
            now,
            since: now - chrono::Duration::days(8),
            live: false,
            http: &NoNetwork,
            events_cache: &ec,
            records_cache: &rc,
        };
        let r = OpenCode.read(&env, &dirs[0], &ctx).unwrap();
        assert_eq!(r.events.len(), 1, "user message skipped");
        let e = &r.events[0];
        assert_eq!(e.model, "claude-sonnet-5-5");
        assert_eq!(e.tokens.cache_read, 4000);
        assert_eq!(e.tokens.cache_write, 100);
        assert_eq!(e.tokens.output, 250 + 50);
    }
}
