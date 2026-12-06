//! Crush (charmbracelet/crush), the terminal coding agent.
//!
//! Crush keeps one SQLite database per project (`<project>/.crush/crush.db`) and lists every
//! project it has opened in `projects.json` next to its global data file:
//! `~/.local/share/crush/` on Linux and macOS, `%LOCALAPPDATA%\crush\` on Windows.
//! Each `sessions` row holds running totals `prompt_tokens`, `completion_tokens` and `cost`
//! (what Crush computed) with `updated_at`. Tracker reads those totals and the model name of the
//! session's latest assistant message; message contents are never read.
//!
//! Crush records totals per session, not per call, so a session counts at its last update.
//! It uses your own API keys: no plan limit, Tracker shows tokens and cost.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::{Provider, ProviderError, ReadContext};
use crate::config::Config;
use crate::model::{
    AccountInfo, CredentialState, EnvOs, Environment, ProviderId, ProviderReading, UsageEvent,
};

pub struct Crush;

fn data_dir(env: &Environment) -> PathBuf {
    match env.os {
        EnvOs::Windows => env.home.join("AppData").join("Local").join("crush"),
        _ => env.home.join(".local").join("share").join("crush"),
    }
}

#[derive(Deserialize)]
struct ProjectList {
    #[serde(default)]
    projects: Vec<Project>,
}

#[derive(Deserialize)]
struct Project {
    #[serde(default)]
    path: String,
    #[serde(default)]
    data_dir: String,
}

/// The `crush.db` files `projects.json` points at. Paths written by Windows Crush are read
/// as-is on Windows; inside WSL a `C:\` path is mapped to `/mnt/c/`.
fn databases(env: &Environment, projects_json: &str) -> Vec<(PathBuf, String)> {
    let Ok(list) = serde_json::from_str::<ProjectList>(projects_json) else {
        return Vec::new();
    };
    list.projects
        .into_iter()
        .filter(|p| !p.data_dir.is_empty())
        .map(|p| {
            let dir = translate(env, &p.data_dir);
            let name = Path::new(&p.path.replace('\\', "/"))
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            (dir.join("crush.db"), name)
        })
        .filter(|(db, _)| db.is_file())
        .collect()
}

fn translate(env: &Environment, p: &str) -> PathBuf {
    let b = p.as_bytes();
    if env.os != EnvOs::Windows && b.len() > 2 && b[1] == b':' {
        let drive = (b[0] as char).to_ascii_lowercase();
        return PathBuf::from(format!("/mnt/{drive}{}", p[2..].replace('\\', "/")));
    }
    PathBuf::from(p)
}

#[cfg(feature = "cursor")]
fn read_sessions(db: &Path, project: &str, since_secs: i64) -> Result<Vec<UsageEvent>, String> {
    use rusqlite::{Connection, OpenFlags};
    let conn = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT s.id, s.prompt_tokens, s.completion_tokens, s.cost, s.updated_at,
                    (SELECT m.model FROM messages m WHERE m.session_id = s.id AND m.role = 'assistant'
                       AND m.model IS NOT NULL AND m.model != '' ORDER BY m.created_at DESC LIMIT 1)
             FROM sessions s WHERE s.updated_at >= ?1 AND (s.prompt_tokens + s.completion_tokens) > 0",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([since_secs], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, f64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    Ok(rows
        .flatten()
        .filter_map(|(id, prompt, completion, cost, updated, model)| {
            Some(UsageEvent {
                ts: chrono::DateTime::from_timestamp(updated, 0)?,
                model: model.unwrap_or_else(|| "unknown".into()),
                tokens: crate::model::TokenTotals {
                    input: prompt.max(0) as u64,
                    output: completion.max(0) as u64,
                    ..Default::default()
                },
                dedup: format!("crush:{id}"),
                project: (!project.is_empty()).then(|| project.to_string()),
                cost_usd: (cost.is_finite() && cost >= 0.0).then_some(cost),
            })
        })
        .collect())
}

#[cfg(not(feature = "cursor"))]
fn read_sessions(_db: &Path, _project: &str, _since: i64) -> Result<Vec<UsageEvent>, String> {
    Err("built without SQLite support".into())
}

impl Provider for Crush {
    fn id(&self) -> ProviderId {
        ProviderId::Crush
    }

    fn discover(&self, env: &Environment, _cfg: &Config) -> Vec<PathBuf> {
        let dir = data_dir(env);
        if dir.join("projects.json").is_file() {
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
        let text = std::fs::read_to_string(dir.join("projects.json")).unwrap_or_default();
        let mut events = Vec::new();
        let mut warnings = Vec::new();
        for (db, project) in databases(env, &text) {
            match read_sessions(&db, &project, ctx.since.timestamp()) {
                Ok(e) => events.extend(e),
                Err(e) => warnings.push(format!("Couldn't read Crush sessions for {project}: {e}")),
            }
        }
        let mut account = AccountInfo::from_path(ProviderId::Crush, &env.id, dir);
        account.plan = Some("your API keys".into());
        Ok(ProviderReading {
            provider: ProviderId::Crush,
            env_id: env.id.clone(),
            source_dir: dir.to_path_buf(),
            account,
            credential: CredentialState::ApiKey,
            limits: Vec::new(),
            events,
            warnings,
            balances: Vec::new(),
        })
    }
}

#[cfg(all(test, feature = "cursor"))]
mod tests {
    use super::*;
    use crate::http::NoNetwork;
    use crate::jsonl::FileCache;
    use crate::model::EnvKind;
    use chrono::{TimeZone, Utc};

    #[test]
    fn reads_sessions_of_every_known_project() {
        let home = std::env::temp_dir().join(format!("tracker-crush-{}", std::process::id()));
        let project = home.join("code/api");
        let data = project.join(".crush");
        std::fs::create_dir_all(&data).unwrap();
        let conn = rusqlite::Connection::open(data.join("crush.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id TEXT PRIMARY KEY, parent_session_id TEXT, title TEXT NOT NULL, message_count INTEGER NOT NULL DEFAULT 0,
               prompt_tokens INTEGER NOT NULL DEFAULT 0, completion_tokens INTEGER NOT NULL DEFAULT 0, cost REAL NOT NULL DEFAULT 0.0,
               updated_at INTEGER NOT NULL, created_at INTEGER NOT NULL);
             CREATE TABLE messages (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, role TEXT NOT NULL, parts TEXT NOT NULL DEFAULT '[]',
               model TEXT, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, finished_at INTEGER);
             INSERT INTO sessions VALUES ('s1', NULL, 'Fix the flaky test', 4, 52000, 3100, 0.21, 1795600000, 1795590000);
             INSERT INTO sessions VALUES ('old', NULL, 'Last month', 2, 9000, 100, 0.03, 1790000000, 1790000000);
             INSERT INTO sessions VALUES ('empty', NULL, 'New', 0, 0, 0, 0, 1795600000, 1795600000);
             INSERT INTO messages VALUES ('m1', 's1', 'user', '[{\"text\":\"secret prompt\"}]', NULL, 1795590000, 1795590000, NULL);
             INSERT INTO messages VALUES ('m2', 's1', 'assistant', '[]', 'claude-sonnet-5-5', 1795599000, 1795599000, 1795599000);",
        )
        .unwrap();
        drop(conn);
        let crush = home.join(".local/share/crush");
        std::fs::create_dir_all(&crush).unwrap();
        std::fs::write(
            crush.join("projects.json"),
            format!(
                r#"{{"projects":[{{"path":"{}","data_dir":"{}","last_accessed":"2026-11-27T10:00:00Z"}},{{"path":"/gone","data_dir":"/gone/.crush"}}]}}"#,
                project.display(),
                data.display()
            ),
        )
        .unwrap();
        let env = Environment {
            id: "linux".into(),
            label: "Linux".into(),
            kind: EnvKind::Native,
            os: EnvOs::Linux,
            home: home.clone(),
        };
        let dirs = Crush.discover(&env, &Config::default());
        assert_eq!(dirs, vec![crush.clone()]);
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
        let r = Crush.read(&env, &dirs[0], &ctx).unwrap();
        assert_eq!(
            r.events.len(),
            1,
            "old and empty sessions skipped; missing project ignored"
        );
        let e = &r.events[0];
        assert_eq!(e.model, "claude-sonnet-5-5");
        assert_eq!(e.tokens.input, 52000);
        assert_eq!(e.cost_usd, Some(0.21));
        assert_eq!(e.project.as_deref(), Some("api"));
        assert!(r.warnings.is_empty());
        std::fs::remove_dir_all(home).ok();
    }

    #[test]
    fn maps_windows_paths_inside_wsl() {
        let env = Environment {
            id: "wsl:Ubuntu".into(),
            label: "Ubuntu".into(),
            kind: EnvKind::Native,
            os: EnvOs::Linux,
            home: "/home/u".into(),
        };
        assert_eq!(
            translate(&env, r"C:\Users\u\code\.crush"),
            PathBuf::from("/mnt/c/Users/u/code/.crush")
        );
    }
}
