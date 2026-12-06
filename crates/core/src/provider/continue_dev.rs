//! Continue (continuedev/continue), the open-source assistant for VS Code and JetBrains.
//!
//! Continue logs every model call to `~/.continue/dev_data/<schema>/tokensGenerated.jsonl` by
//! default (`LOCAL_DEV_DATA_VERSION` 0.2.0; 0.1.0 is also read). Each line has `timestamp`,
//! `model`, `provider`, `promptTokens` and `generatedTokens` (schema in
//! `packages/config-yaml/src/schemas/data/tokensGenerated`). Nothing else is read. Continue
//! uses your own API keys, so there is no plan limit; Tracker shows tokens and cost.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::{Provider, ProviderError, ReadContext};
use crate::config::Config;
use crate::model::{
    AccountInfo, CredentialState, Environment, ProviderId, ProviderReading, TokenTotals, UsageEvent,
};

pub struct Continue;

const SCHEMAS: [&str; 2] = ["0.2.0", "0.1.0"];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    timestamp: Option<String>,
    model: Option<String>,
    #[serde(default)]
    prompt_tokens: u64,
    #[serde(default)]
    generated_tokens: u64,
}

/// One usage event per line; lines without a timestamp (schema 0.1.0 omits it) are skipped
/// because they can't be placed in a window.
pub fn parse_line(line: &str, n: usize) -> Option<UsageEvent> {
    let l: Line = serde_json::from_str(line).ok()?;
    let ts = chrono::DateTime::parse_from_rfc3339(l.timestamp.as_deref()?)
        .ok()?
        .with_timezone(&chrono::Utc);
    let tokens = TokenTotals {
        input: l.prompt_tokens,
        output: l.generated_tokens,
        ..Default::default()
    };
    if tokens.total() == 0 {
        return None;
    }
    Some(UsageEvent {
        ts,
        model: l
            .model
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| "unknown".into()),
        dedup: format!("continue:{}:{n}", ts.timestamp_millis()),
        tokens,
        project: None,
        cost_usd: None,
    })
}

impl Provider for Continue {
    fn id(&self) -> ProviderId {
        ProviderId::Continue
    }

    fn discover(&self, env: &Environment, _cfg: &Config) -> Vec<PathBuf> {
        let dir = env.home.join(".continue").join("dev_data");
        if SCHEMAS
            .iter()
            .any(|s| dir.join(s).join("tokensGenerated.jsonl").is_file())
        {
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
        let mut events = Vec::new();
        for schema in SCHEMAS {
            let Ok(text) = std::fs::read_to_string(dir.join(schema).join("tokensGenerated.jsonl"))
            else {
                continue;
            };
            events.extend(
                text.lines()
                    .enumerate()
                    .filter_map(|(n, l)| parse_line(l, n))
                    .filter(|e| e.ts >= ctx.since),
            );
        }
        let mut account = AccountInfo::from_path(ProviderId::Continue, &env.id, dir);
        account.plan = Some("your API keys".into());
        Ok(ProviderReading {
            provider: ProviderId::Continue,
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
    use chrono::{TimeZone, Utc};

    const LOG: &str = concat!(
        r#"{"eventName":"tokensGenerated","schema":"0.2.0","timestamp":"2026-11-27T10:00:00.000Z","userId":"u","userAgent":"VSCode","selectedProfileId":"local","model":"claude-sonnet-5-5","provider":"anthropic","promptTokens":4200,"generatedTokens":380}"#,
        "\n",
        r#"{"eventName":"tokensGenerated","schema":"0.2.0","timestamp":"2026-11-27T10:00:00.000Z","model":"gpt-5.1","provider":"openai","promptTokens":900,"generatedTokens":120}"#,
        "\n",
        r#"{"eventName":"tokensGenerated","schema":"0.2.0","timestamp":"2026-11-27T10:05:00.000Z","model":"x","promptTokens":0,"generatedTokens":0}"#,
        "\nnot json\n"
    );

    #[test]
    fn reads_dev_data_log() {
        let home = std::env::temp_dir().join(format!("tracker-continue-{}", std::process::id()));
        let dir = home.join(".continue/dev_data/0.2.0");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("tokensGenerated.jsonl"), LOG).unwrap();
        let env = Environment {
            id: "linux".into(),
            label: "Linux".into(),
            kind: EnvKind::Native,
            os: EnvOs::Linux,
            home: home.clone(),
        };
        let dirs = Continue.discover(&env, &Config::default());
        assert_eq!(dirs.len(), 1);
        let now = Utc.with_ymd_and_hms(2026, 11, 28, 0, 0, 0).unwrap();
        let (ec, rc) = (FileCache::new(), FileCache::new());
        let ctx = ReadContext {
            now,
            since: now - chrono::Duration::days(8),
            live: false,
            http: &NoNetwork,
            events_cache: &ec,
            records_cache: &rc,
        };
        let r = Continue.read(&env, &dirs[0], &ctx).unwrap();
        assert_eq!(
            r.events.len(),
            2,
            "two calls in the same millisecond both count; empty and broken lines skipped"
        );
        assert_ne!(r.events[0].dedup, r.events[1].dedup);
        assert_eq!(r.events[0].model, "claude-sonnet-5-5");
        assert_eq!(r.events[0].tokens.input, 4200);
        assert_eq!(r.events[1].tokens.output, 120);
        std::fs::remove_dir_all(home).ok();
    }
}
