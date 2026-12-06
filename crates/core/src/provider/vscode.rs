//! VS Code agent extensions that bring your own API key: Cline, Roo Code and Kilo Code.
//!
//! Each keeps one folder per task under the editor's global storage:
//! `<config>/<Editor>/User/globalStorage/<extension id>/tasks/<task id>/ui_messages.json`.
//! Every API request is a `say: "api_req_started"` message whose `text` is a JSON object with
//! `tokensIn`, `tokensOut`, `cacheWrites`, `cacheReads` and the `cost` the extension computed.
//! Only those numbers are parsed; the request text and the conversation are skipped. Cline also
//! writes `task_metadata.json` with the model used, which names the model when present.
//!
//! The editors searched: VS Code, VS Code Insiders, VSCodium, Cursor and Windsurf. These are
//! your own API keys, so there is no plan limit; Tracker shows tokens and cost.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::{system_time, Provider, ProviderError, ReadContext};
use crate::config::Config;
use crate::model::{
    AccountInfo, CredentialState, EnvOs, Environment, ProviderId, ProviderReading, TokenTotals,
    UsageEvent,
};

/// One extension, found in any of the supported editors.
pub struct VsCodeAgent {
    id: ProviderId,
    extension: &'static str,
}

pub const CLINE: VsCodeAgent = VsCodeAgent {
    id: ProviderId::Cline,
    extension: "saoudrizwan.claude-dev",
};
pub const ROO: VsCodeAgent = VsCodeAgent {
    id: ProviderId::RooCode,
    extension: "rooveterinaryinc.roo-cline",
};
pub const KILO: VsCodeAgent = VsCodeAgent {
    id: ProviderId::KiloCode,
    extension: "kilocode.kilo-code",
};

const EDITORS: [&str; 5] = ["Code", "Code - Insiders", "VSCodium", "Cursor", "Windsurf"];

fn config_base(env: &Environment) -> PathBuf {
    match env.os {
        EnvOs::Windows => env.home.join("AppData").join("Roaming"),
        EnvOs::Macos => env.home.join("Library").join("Application Support"),
        EnvOs::Linux => env.home.join(".config"),
    }
}

#[derive(Deserialize)]
struct UiMessage {
    ts: Option<i64>,
    say: Option<String>,
    text: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ApiReq {
    tokens_in: u64,
    tokens_out: u64,
    cache_writes: u64,
    cache_reads: u64,
    cost: Option<f64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Metadata {
    model_usage: Vec<ModelUse>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ModelUse {
    ts: i64,
    model_id: String,
}

/// The model in use at `ts`, from Cline's task metadata (the last entry at or before `ts`).
fn model_at(meta: &Metadata, ts: i64) -> Option<&str> {
    meta.model_usage
        .iter()
        .filter(|m| m.ts <= ts && !m.model_id.is_empty())
        .max_by_key(|m| m.ts)
        .or_else(|| meta.model_usage.iter().find(|m| !m.model_id.is_empty()))
        .map(|m| m.model_id.as_str())
}

/// Usage events of one task folder.
pub fn parse_task(
    provider: ProviderId,
    task_id: &str,
    ui_messages: &str,
    metadata: Option<&str>,
) -> Vec<UsageEvent> {
    let Ok(msgs) = serde_json::from_str::<Vec<UiMessage>>(ui_messages) else {
        return Vec::new();
    };
    let meta: Metadata = metadata
        .and_then(|m| serde_json::from_str(m).ok())
        .unwrap_or_default();
    msgs.into_iter()
        .filter(|m| m.say.as_deref() == Some("api_req_started"))
        .filter_map(|m| {
            let ts_ms = m.ts?;
            let req: ApiReq = serde_json::from_str(m.text.as_deref()?).ok()?;
            let tokens = TokenTotals {
                input: req.tokens_in,
                output: req.tokens_out,
                cache_write: req.cache_writes,
                cache_write_1h: 0,
                cache_read: req.cache_reads,
                reasoning: 0,
            };
            if tokens.total() == 0 {
                return None;
            }
            Some(UsageEvent {
                ts: crate::timefmt::from_epoch_millis(ts_ms)?,
                model: model_at(&meta, ts_ms).unwrap_or("unknown").to_string(),
                tokens,
                dedup: format!("{}:{task_id}:{ts_ms}", provider.as_str()),
                project: None,
                cost_usd: req.cost.filter(|c| c.is_finite() && *c >= 0.0),
            })
        })
        .collect()
}

impl Provider for VsCodeAgent {
    fn id(&self) -> ProviderId {
        self.id
    }

    fn discover(&self, env: &Environment, _cfg: &Config) -> Vec<PathBuf> {
        let base = config_base(env);
        EDITORS
            .iter()
            .map(|e| {
                base.join(e)
                    .join("User")
                    .join("globalStorage")
                    .join(self.extension)
            })
            .filter(|d| d.join("tasks").is_dir())
            .collect()
    }

    fn read(
        &self,
        env: &Environment,
        dir: &Path,
        ctx: &ReadContext,
    ) -> Result<ProviderReading, ProviderError> {
        let since = system_time(ctx.since);
        let mut events = Vec::new();
        if let Ok(tasks) = std::fs::read_dir(dir.join("tasks")) {
            for task in tasks.flatten() {
                let ui = task.path().join("ui_messages.json");
                let fresh = std::fs::metadata(&ui)
                    .and_then(|m| m.modified())
                    .map(|t| t >= since)
                    .unwrap_or(false);
                if !fresh {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&ui) else {
                    continue;
                };
                let meta = std::fs::read_to_string(task.path().join("task_metadata.json")).ok();
                let id = task.file_name().to_string_lossy().into_owned();
                events.extend(
                    parse_task(self.id, &id, &text, meta.as_deref())
                        .into_iter()
                        .filter(|e| e.ts >= ctx.since),
                );
            }
        }
        let mut account = AccountInfo::from_path(self.id, &env.id, dir);
        // Name the editor when it isn't plain VS Code, e.g. "Cursor".
        account.label = dir
            .parent()
            .and_then(Path::parent)
            .and_then(Path::parent)
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| n != "Code")
            .map(|n| format!("in {n}"));
        account.plan = Some("your API keys".into());
        Ok(ProviderReading {
            provider: self.id,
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
    use crate::model::EnvKind;
    use chrono::{DateTime, TimeZone, Utc};

    const UI: &str = r#"[
      {"ts": 1795600000000, "type": "say", "say": "task", "text": "refactor the parser"},
      {"ts": 1795600001000, "type": "say", "say": "api_req_started",
       "text": "{\"request\":\"<task>refactor the parser</task>\",\"tokensIn\":1200,\"tokensOut\":340,\"cacheWrites\":5000,\"cacheReads\":0,\"cost\":0.0291}"},
      {"ts": 1795600009000, "type": "say", "say": "text", "text": "Done."},
      {"ts": 1795600020000, "type": "say", "say": "api_req_started",
       "text": "{\"request\":\"next\",\"tokensIn\":80,\"tokensOut\":60,\"cacheWrites\":0,\"cacheReads\":5000,\"cost\":0.0036}"},
      {"ts": 1795600030000, "type": "say", "say": "api_req_started", "text": "{\"request\":\"cancelled\"}"}
    ]"#;
    const META: &str = r#"{"files_in_context":[],"model_usage":[
      {"ts":1795599999000,"model_id":"claude-sonnet-5-5","model_provider_id":"anthropic","mode":"act"}]}"#;

    #[test]
    fn parses_requests_with_reported_cost_and_model() {
        let ev = parse_task(ProviderId::Cline, "t1", UI, Some(META));
        assert_eq!(
            ev.len(),
            2,
            "task text, replies and empty requests are skipped"
        );
        assert_eq!(ev[0].model, "claude-sonnet-5-5");
        assert_eq!(ev[0].tokens.cache_write, 5000);
        assert_eq!(ev[0].cost_usd, Some(0.0291));
        assert_eq!(ev[1].tokens.cache_read, 5000);
        assert_eq!(ev[1].dedup, "cline:t1:1795600020000");
        let roo = parse_task(ProviderId::RooCode, "t1", UI, None);
        assert_eq!(
            roo[0].model, "unknown",
            "no metadata: model unknown, cost still reported"
        );
        assert_eq!(roo[0].cost_usd, Some(0.0291));
    }

    #[test]
    fn finds_extensions_in_several_editors() {
        let home = std::env::temp_dir().join(format!("tracker-vscode-{}", std::process::id()));
        for editor in ["Code", "Cursor"] {
            let task = home
                .join(".config")
                .join(editor)
                .join("User/globalStorage/saoudrizwan.claude-dev/tasks/t1");
            std::fs::create_dir_all(&task).unwrap();
            std::fs::write(task.join("ui_messages.json"), UI).unwrap();
            std::fs::write(task.join("task_metadata.json"), META).unwrap();
        }
        let env = Environment {
            id: "linux".into(),
            label: "Linux".into(),
            kind: EnvKind::Native,
            os: EnvOs::Linux,
            home: home.clone(),
        };
        let dirs = CLINE.discover(&env, &Config::default());
        assert_eq!(dirs.len(), 2);
        assert!(ROO.discover(&env, &Config::default()).is_empty());
        let now: DateTime<Utc> = Utc::now();
        let (ec, rc) = (FileCache::new(), FileCache::new());
        let ctx = ReadContext {
            now,
            since: Utc.with_ymd_and_hms(2026, 11, 1, 0, 0, 0).unwrap(),
            live: false,
            http: &NoNetwork,
            events_cache: &ec,
            records_cache: &rc,
        };
        let readings: Vec<_> = dirs
            .iter()
            .map(|d| CLINE.read(&env, d, &ctx).unwrap())
            .collect();
        assert!(readings.iter().all(|r| r.events.len() == 2));
        assert!(readings
            .iter()
            .any(|r| r.account.label.as_deref() == Some("in Cursor")));
        assert_ne!(readings[0].account.id, readings[1].account.id);
        std::fs::remove_dir_all(home).ok();
    }
}
