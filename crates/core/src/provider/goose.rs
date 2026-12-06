//! Goose (aaif-goose/goose, formerly block/goose), the open-source agent (CLI and desktop).
//!
//! Sessions live in one SQLite database (documented in `documentation/docs/guides/logs.md`):
//! `~/.local/share/goose/sessions/sessions.db` on Linux and macOS,
//! `%APPDATA%\Block\goose\data\sessions\sessions.db` on Windows. The `sessions` table holds
//! running totals per session: `accumulated_input_tokens`, `accumulated_output_tokens`,
//! `accumulated_cache_read_tokens`, `accumulated_cache_write_tokens`, `accumulated_cost`, plus
//! `updated_at`, `working_dir` and `model_config_json` (schema in
//! `crates/goose/src/session/session_manager.rs`). Older databases lack some columns; only the
//! ones present are read. Messages are never read.
//!
//! Totals are per session, so a session counts at its last update. Your own API keys: no plan
//! limit, Tracker shows tokens and cost.

use std::path::{Path, PathBuf};

use super::{Provider, ProviderError, ReadContext};
use crate::config::Config;
use crate::model::{
    AccountInfo, CredentialState, EnvOs, Environment, ProviderId, ProviderReading, UsageEvent,
};

pub struct Goose;

fn db_path(env: &Environment) -> PathBuf {
    match env.os {
        EnvOs::Windows => env
            .home
            .join("AppData/Roaming/Block/goose/data/sessions/sessions.db"),
        _ => env.home.join(".local/share/goose/sessions/sessions.db"),
    }
}

/// `updated_at` as Goose writes it: RFC 3339 from the app, or SQLite's `CURRENT_TIMESTAMP`
/// (`YYYY-MM-DD HH:MM:SS`, UTC).
fn parse_ts(s: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    if let Ok(t) = chrono::DateTime::parse_from_rfc3339(s) {
        return Some(t.with_timezone(&chrono::Utc));
    }
    let t = s.replace('T', " ");
    let t = t.trim_end_matches('Z');
    let t = t.split('+').next().unwrap_or(t);
    chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S%.f")
        .ok()
        .map(|n| n.and_utc())
}

fn model_name(json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    v.get("model_name")?
        .as_str()
        .filter(|m| !m.is_empty())
        .map(str::to_string)
}

#[cfg(feature = "cursor")]
fn read_sessions(db: &Path) -> Result<Vec<UsageEvent>, String> {
    use rusqlite::{Connection, OpenFlags};
    let conn = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| e.to_string())?;
    let cols: std::collections::HashSet<String> = {
        let mut st = conn
            .prepare("PRAGMA table_info(sessions)")
            .map_err(|e| e.to_string())?;
        let names = st
            .query_map([], |r| r.get::<_, String>(1))
            .map_err(|e| e.to_string())?;
        names.flatten().collect()
    };
    let col = |c: &str, fallback: &str| {
        if cols.contains(c) {
            c.to_string()
        } else {
            fallback.to_string()
        }
    };
    let sql = format!(
        "SELECT id, {}, {}, {}, {}, {}, CAST(updated_at AS TEXT), {}, {} FROM sessions",
        col("accumulated_input_tokens", "input_tokens"),
        col("accumulated_output_tokens", "output_tokens"),
        col("accumulated_cache_read_tokens", "NULL"),
        col("accumulated_cache_write_tokens", "NULL"),
        col("accumulated_cost", "NULL"),
        col("working_dir", "NULL"),
        col("model_config_json", "NULL"),
    );
    let mut st = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = st
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                r.get::<_, Option<f64>>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, Option<String>>(8)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    Ok(rows
        .flatten()
        .filter_map(
            |(id, input, output, cache_read, cache_write, cost, updated, dir, model)| {
                let n = |v: i64| v.max(0) as u64;
                // Goose's input count includes cached input; keep the uncached part as input.
                let tokens = crate::model::TokenTotals {
                    input: n(input).saturating_sub(n(cache_read) + n(cache_write)),
                    output: n(output),
                    cache_read: n(cache_read),
                    cache_write: n(cache_write),
                    ..Default::default()
                };
                if tokens.total() == 0 {
                    return None;
                }
                Some(UsageEvent {
                    ts: parse_ts(updated.as_deref()?)?,
                    model: model
                        .as_deref()
                        .and_then(model_name)
                        .unwrap_or_else(|| "unknown".into()),
                    tokens,
                    dedup: format!("goose:{id}"),
                    project: dir.as_deref().and_then(super::project_name),
                    cost_usd: cost.filter(|c| c.is_finite() && *c > 0.0),
                })
            },
        )
        .collect())
}

#[cfg(not(feature = "cursor"))]
fn read_sessions(_db: &Path) -> Result<Vec<UsageEvent>, String> {
    Err("built without SQLite support".into())
}

impl Provider for Goose {
    fn id(&self) -> ProviderId {
        ProviderId::Goose
    }

    fn discover(&self, env: &Environment, _cfg: &Config) -> Vec<PathBuf> {
        let db = db_path(env);
        match db.parent() {
            Some(dir) if db.is_file() => vec![dir.to_path_buf()],
            _ => Vec::new(),
        }
    }

    fn read(
        &self,
        env: &Environment,
        dir: &Path,
        ctx: &ReadContext,
    ) -> Result<ProviderReading, ProviderError> {
        let mut warnings = Vec::new();
        let events = match read_sessions(&dir.join("sessions.db")) {
            Ok(e) => e.into_iter().filter(|e| e.ts >= ctx.since).collect(),
            Err(e) => {
                warnings.push(format!("Couldn't read Goose sessions: {e}"));
                Vec::new()
            }
        };
        let mut account = AccountInfo::from_path(ProviderId::Goose, &env.id, dir);
        account.plan = Some("your API keys".into());
        Ok(ProviderReading {
            provider: ProviderId::Goose,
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

    fn env(home: &Path) -> Environment {
        Environment {
            id: "linux".into(),
            label: "Linux".into(),
            kind: EnvKind::Native,
            os: EnvOs::Linux,
            home: home.to_path_buf(),
        }
    }

    #[test]
    fn reads_current_schema() {
        let home = std::env::temp_dir().join(format!("tracker-goose-{}", std::process::id()));
        let dir = home.join(".local/share/goose/sessions");
        std::fs::create_dir_all(&dir).unwrap();
        let conn = rusqlite::Connection::open(dir.join("sessions.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id TEXT PRIMARY KEY, name TEXT NOT NULL DEFAULT '', working_dir TEXT NOT NULL,
               created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP, updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
               total_tokens INTEGER, input_tokens INTEGER, output_tokens INTEGER,
               accumulated_total_tokens INTEGER, accumulated_input_tokens INTEGER, accumulated_output_tokens INTEGER,
               accumulated_cache_read_tokens INTEGER, accumulated_cache_write_tokens INTEGER, accumulated_cost REAL,
               provider_name TEXT, model_config_json TEXT);
             INSERT INTO sessions (id, working_dir, updated_at, accumulated_input_tokens, accumulated_output_tokens,
               accumulated_cache_read_tokens, accumulated_cache_write_tokens, accumulated_cost, model_config_json)
               VALUES ('20261127_1', '/home/u/code/web', '2026-11-27 10:00:00', 60000, 2000, 40000, 5000, 0.12,
                       '{\"model_name\":\"claude-sonnet-5-5\",\"context_limit\":200000}');
             INSERT INTO sessions (id, working_dir, updated_at, accumulated_input_tokens, accumulated_output_tokens)
               VALUES ('20261127_2', '/home/u/x', '2026-11-27T11:30:00.5+00:00', 1000, 100);
             INSERT INTO sessions (id, working_dir, updated_at, accumulated_input_tokens, accumulated_output_tokens)
               VALUES ('20261001_1', '/home/u/x', '2026-10-01 10:00:00', 1000, 100);",
        )
        .unwrap();
        drop(conn);
        let e = env(&home);
        let dirs = Goose.discover(&e, &Config::default());
        assert_eq!(dirs, vec![dir.clone()]);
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
        let r = Goose.read(&e, &dirs[0], &ctx).unwrap();
        assert_eq!(r.events.len(), 2, "old session outside the window");
        let a = r
            .events
            .iter()
            .find(|e| e.dedup == "goose:20261127_1")
            .unwrap();
        assert_eq!(a.model, "claude-sonnet-5-5");
        assert_eq!(a.tokens.input, 15000, "cached input split out");
        assert_eq!(a.tokens.cache_read, 40000);
        assert_eq!(a.cost_usd, Some(0.12));
        assert_eq!(a.project.as_deref(), Some("web"));
        let b = r
            .events
            .iter()
            .find(|e| e.dedup == "goose:20261127_2")
            .unwrap();
        assert_eq!(b.model, "unknown");
        assert_eq!(b.cost_usd, None, "no cost recorded: price table is used");
        std::fs::remove_dir_all(home).ok();
    }

    #[test]
    fn reads_old_schema_without_accumulated_columns() {
        let home = std::env::temp_dir().join(format!("tracker-goose-old-{}", std::process::id()));
        let dir = home.join(".local/share/goose/sessions");
        std::fs::create_dir_all(&dir).unwrap();
        let conn = rusqlite::Connection::open(dir.join("sessions.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id TEXT PRIMARY KEY, working_dir TEXT NOT NULL, updated_at TIMESTAMP,
               input_tokens INTEGER, output_tokens INTEGER);
             INSERT INTO sessions VALUES ('s', '/w', '2026-11-27 10:00:00', 500, 50);",
        )
        .unwrap();
        drop(conn);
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
        let r = Goose.read(&env(&home), &dir, &ctx).unwrap();
        assert_eq!(r.events.len(), 1);
        assert_eq!(r.events[0].tokens.input, 500);
        assert!(r.warnings.is_empty());
        std::fs::remove_dir_all(home).ok();
    }
}
