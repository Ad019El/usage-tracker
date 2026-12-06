//! Cursor.
//!
//! Reads (native environment only; Cursor runs on the host even when editing inside WSL):
//! * Windows: `%APPDATA%\Cursor\User\globalStorage\state.vscdb`
//! * Linux:   `~/.config/Cursor/User/globalStorage/state.vscdb`
//!
//! From the SQLite table `ItemTable` only the keys `cursorAuth/accessToken`,
//! `cursorAuth/cachedEmail` and `cursorAuth/stripeMembershipType` are read (read-only).
//!
//! Cursor keeps no usage numbers on disk, so limits need live refresh (opt-in):
//! `GET https://cursor.com/api/usage-summary`, falling back to `GET https://cursor.com/api/usage`.
//! The session cookie is built from the local sign-in token; no browser cookies are read.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Months, Utc};
use serde_json::Value;

use super::{Provider, ProviderError, ReadContext};
use crate::config::Config;
use crate::model::{
    AccountInfo, CredentialState, EnvOs, Environment, LimitScope, LimitSource, LimitWindow,
    ProviderId, ProviderReading,
};
use crate::timefmt::{from_epoch_secs, parse_rfc3339};

pub const USAGE_SUMMARY_URL: &str = "https://cursor.com/api/usage-summary";
pub const LEGACY_USAGE_URL: &str = "https://cursor.com/api/usage";

pub struct Cursor;

/// The `globalStorage` directory for an environment.
pub fn storage_dir(env: &Environment) -> PathBuf {
    let base = match env.os {
        EnvOs::Windows => env.home.join("AppData").join("Roaming"),
        EnvOs::Macos => env.home.join("Library").join("Application Support"),
        EnvOs::Linux => env.home.join(".config"),
    };
    base.join("Cursor").join("User").join("globalStorage")
}

/// Values read from Cursor's local state.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LocalAuth {
    pub access_token: Option<String>,
    pub email: Option<String>,
    pub membership: Option<String>,
}

impl Provider for Cursor {
    fn id(&self) -> ProviderId {
        ProviderId::Cursor
    }

    fn discover(&self, env: &Environment, _cfg: &Config) -> Vec<PathBuf> {
        if !env.is_native() {
            return Vec::new();
        }
        let dir = storage_dir(env);
        if dir.join("state.vscdb").is_file() {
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
        let local = read_local_auth(&dir.join("state.vscdb"))?;
        let claims = local.access_token.as_deref().and_then(crate::jwt::claims);
        let sub = claims
            .as_ref()
            .and_then(|c| c.get("sub"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let exp = claims
            .as_ref()
            .and_then(|c| c.get("exp"))
            .and_then(Value::as_i64)
            .and_then(from_epoch_secs);
        let credential = match (&local.access_token, exp) {
            (None, _) => CredentialState::Missing,
            (Some(_), Some(e)) if e <= ctx.now => CredentialState::Expired,
            _ => CredentialState::Present,
        };
        let account = match &sub {
            Some(s) => AccountInfo::hashed(
                ProviderId::Cursor,
                s,
                local.email.clone(),
                local.membership.clone(),
            ),
            None => {
                let mut a = AccountInfo::from_path(ProviderId::Cursor, &env.id, dir);
                a.label = local.email.clone();
                a.plan = local.membership.clone();
                a
            }
        };

        let mut limits = Vec::new();
        if credential == CredentialState::Present && ctx.live {
            let token = local.access_token.as_deref().unwrap_or_default();
            let user = sub.as_deref().map(user_id_from_sub).unwrap_or_default();
            let cookie = format!("WorkosCursorSessionToken={user}%3A%3A{token}");
            let headers = [("Cookie", cookie.as_str())];
            match ctx.http.get_json(USAGE_SUMMARY_URL, &headers) {
                Ok(v) => limits = parse_usage_summary(&v, ctx.now),
                Err(_) => {
                    let url = format!("{LEGACY_USAGE_URL}?user={user}");
                    match ctx.http.get_json(&url, &headers) {
                        Ok(v) => limits = parse_legacy_usage(&v, ctx.now),
                        Err(e) => warnings.push(format!("live refresh failed ({e})")),
                    }
                }
            }
        } else if credential == CredentialState::Present {
            warnings.push("Cursor keeps no usage numbers on disk; enable live refresh for Cursor to see limits".into());
        }
        if credential == CredentialState::Expired {
            warnings.push("Cursor sign-in expired; open Cursor to refresh it".into());
        }

        Ok(ProviderReading {
            provider: ProviderId::Cursor,
            env_id: env.id.clone(),
            source_dir: dir.to_path_buf(),
            account,
            credential,
            limits,
            events: Vec::new(),
            warnings,
            balances: Vec::new(),
        })
    }
}

/// `auth0|user_01ABC` -> `user_01ABC`.
pub fn user_id_from_sub(sub: &str) -> &str {
    sub.rsplit('|').next().unwrap_or(sub)
}

#[cfg(feature = "cursor")]
pub fn read_local_auth(db: &Path) -> Result<LocalAuth, ProviderError> {
    use rusqlite::{Connection, OpenFlags};
    let conn = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| ProviderError::Parse {
        what: "state.vscdb".into(),
        msg: e.to_string(),
    })?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(500));
    let get = |key: &str| -> Option<String> {
        conn.query_row("SELECT value FROM ItemTable WHERE key = ?1", [key], |r| {
            // Values are TEXT in current versions, BLOB in some older ones.
            r.get::<_, String>(0).or_else(|_| {
                r.get::<_, Vec<u8>>(0)
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
            })
        })
        .ok()
        .map(|s| s.trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
    };
    Ok(LocalAuth {
        access_token: get("cursorAuth/accessToken"),
        email: get("cursorAuth/cachedEmail"),
        membership: get("cursorAuth/stripeMembershipType"),
    })
}

#[cfg(not(feature = "cursor"))]
pub fn read_local_auth(_db: &Path) -> Result<LocalAuth, ProviderError> {
    Err(ProviderError::Parse {
        what: "state.vscdb".into(),
        msg: "built without the `cursor` feature".into(),
    })
}

fn window(
    key: &str,
    label: &str,
    used: f64,
    start: Option<DateTime<Utc>>,
    end: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> LimitWindow {
    LimitWindow {
        key: key.into(),
        label: label.into(),
        scope: LimitScope::Monthly,
        model: None,
        used_percent: used,
        resets_at: end,
        window_seconds: match (start, end) {
            (Some(s), Some(e)) if e > s => Some((e - s).num_seconds()),
            _ => None,
        },
        source: LimitSource::Live,
        observed_at: now,
        rolled_over: false,
    }
}

/// Parse `GET /api/usage-summary` (usage-based plans): `individualUsage.plan.{used,limit}` and,
/// when enabled with a cap, `individualUsage.onDemand`.
pub fn parse_usage_summary(v: &Value, now: DateTime<Utc>) -> Vec<LimitWindow> {
    let start = v
        .get("billingCycleStart")
        .and_then(Value::as_str)
        .and_then(parse_rfc3339);
    let end = v
        .get("billingCycleEnd")
        .and_then(Value::as_str)
        .and_then(parse_rfc3339);
    let mut out = Vec::new();
    let pct = |o: &Value| -> Option<f64> {
        let used = o.get("used")?.as_f64()?;
        let limit = o.get("limit")?.as_f64()?;
        (limit > 0.0).then(|| used / limit * 100.0)
    };
    if let Some(plan) = v.pointer("/individualUsage/plan") {
        if let Some(p) = pct(plan) {
            out.push(window(
                "monthly",
                "Included usage (billing cycle)",
                p,
                start,
                end,
                now,
            ));
        }
    }
    if let Some(od) = v.pointer("/individualUsage/onDemand") {
        if od.get("enabled").and_then(Value::as_bool) == Some(true) {
            if let Some(p) = pct(od) {
                out.push(window(
                    "on_demand",
                    "On-demand spend cap",
                    p,
                    start,
                    end,
                    now,
                ));
            }
        }
    }
    out
}

/// Parse the legacy request-count response `GET /api/usage?user=...`:
/// `{"gpt-4": {"numRequests": n, "maxRequestUsage": m}, "startOfMonth": "..."}`.
pub fn parse_legacy_usage(v: &Value, now: DateTime<Utc>) -> Vec<LimitWindow> {
    let start = v
        .get("startOfMonth")
        .and_then(Value::as_str)
        .and_then(parse_rfc3339);
    let end = start.and_then(|s| s.checked_add_months(Months::new(1)));
    let Some(g) = v.get("gpt-4") else {
        return Vec::new();
    };
    let (Some(n), Some(m)) = (
        g.get("numRequests").and_then(Value::as_f64),
        g.get("maxRequestUsage").and_then(Value::as_f64),
    ) else {
        return Vec::new();
    };
    if m <= 0.0 {
        return Vec::new();
    }
    vec![window(
        "monthly",
        "Premium requests (month)",
        n / m * 100.0,
        start,
        end,
        now,
    )]
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn fixtures() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cursor")
    }
    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 20, 23, 0, 0).unwrap()
    }
    fn json(name: &str) -> Value {
        serde_json::from_str(&std::fs::read_to_string(fixtures().join(name)).unwrap()).unwrap()
    }

    #[test]
    fn usage_summary() {
        let l = parse_usage_summary(&json("usage-summary.json"), now());
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].key, "monthly");
        assert!((l[0].used_percent - 62.5).abs() < 1e-9);
        assert_eq!(
            l[0].resets_at.unwrap().to_rfc3339(),
            "2026-12-01T00:00:00+00:00"
        );
        assert_eq!(l[0].window_seconds, Some(30 * 86_400));
        assert_eq!(l[1].key, "on_demand");
        assert!((l[1].used_percent - 20.0).abs() < 1e-9);
    }

    #[test]
    fn legacy_usage() {
        let l = parse_legacy_usage(&json("usage-legacy.json"), now());
        assert_eq!(l.len(), 1);
        assert!((l[0].used_percent - 24.0).abs() < 1e-9);
        assert_eq!(
            l[0].resets_at.unwrap().to_rfc3339(),
            "2026-12-05T10:00:00+00:00"
        );
    }

    #[test]
    fn sub_to_user_id() {
        assert_eq!(user_id_from_sub("auth0|user_01ABC"), "user_01ABC");
        assert_eq!(user_id_from_sub("user_01ABC"), "user_01ABC");
    }

    #[cfg(feature = "cursor")]
    #[test]
    fn reads_local_sign_in_from_sqlite() {
        use crate::http::mock::MockHttp;
        use crate::jsonl::FileCache;
        use crate::model::EnvKind;

        let home = tempfile::tempdir().unwrap();
        let env = Environment {
            id: "linux".into(),
            label: "Linux".into(),
            kind: EnvKind::Native,
            os: EnvOs::Linux,
            home: home.path().to_path_buf(),
        };
        let dir = storage_dir(&env);
        std::fs::create_dir_all(&dir).unwrap();
        let conn = rusqlite::Connection::open(dir.join("state.vscdb")).unwrap();
        conn.execute_batch(&std::fs::read_to_string(fixtures().join("state.sql")).unwrap())
            .unwrap();
        drop(conn);

        assert_eq!(Cursor.discover(&env, &Config::default()), vec![dir.clone()]);
        let ec = FileCache::new();
        let rc = FileCache::new();
        let http = MockHttp::with(USAGE_SUMMARY_URL, json("usage-summary.json"));
        let ctx = ReadContext {
            now: now(),
            since: now(),
            live: true,
            http: &http,
            events_cache: &ec,
            records_cache: &rc,
        };
        let r = Cursor.read(&env, &dir, &ctx).unwrap();
        assert_eq!(r.account.label.as_deref(), Some("dev@example.com"));
        assert_eq!(r.account.plan.as_deref(), Some("pro"));
        assert_eq!(r.credential, CredentialState::Present);
        assert_eq!(r.limits.len(), 2);
        let calls = http.calls.lock().unwrap();
        let cookie = &calls[0].1[0].1;
        assert!(
            cookie.starts_with("WorkosCursorSessionToken=user_01FIXTURE%3A%3A"),
            "{cookie}"
        );

        // Offline: account only, with a hint.
        let ctx = ReadContext {
            now: now(),
            since: now(),
            live: false,
            http: &http,
            events_cache: &ec,
            records_cache: &rc,
        };
        let r = Cursor.read(&env, &dir, &ctx).unwrap();
        assert!(r.limits.is_empty());
        assert_eq!(r.warnings.len(), 1);
    }
}
