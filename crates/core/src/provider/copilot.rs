//! GitHub Copilot.
//!
//! Reads (native environment; Copilot runs in the editor on the host):
//! * `~/.config/github-copilot/apps.json` and `hosts.json` (Linux),
//!   `%LOCALAPPDATA%\github-copilot\apps.json` / `hosts.json` (Windows). These are written by the
//!   Copilot editor plugins (VS Code, JetBrains, Neovim, Visual Studio). Only the `user` and
//!   `oauth_token` fields of the `github.com` entry are used.
//!
//! Copilot keeps no usage numbers on disk, so limits need live refresh (opt-in):
//! `GET https://api.github.com/copilot_internal/user`, the endpoint the editors use for the
//! quota panel. Premium requests reset on the 1st of each month (UTC).

use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
use serde_json::Value;

use super::{Provider, ProviderError, ReadContext};
use crate::config::Config;
use crate::model::{
    AccountInfo, CredentialState, EnvOs, Environment, LimitScope, LimitSource, LimitWindow,
    ProviderId, ProviderReading,
};

pub const USER_URL: &str = "https://api.github.com/copilot_internal/user";

pub struct Copilot;

pub fn config_dir(env: &Environment) -> PathBuf {
    match env.os {
        EnvOs::Windows => env
            .home
            .join("AppData")
            .join("Local")
            .join("github-copilot"),
        _ => env.home.join(".config").join("github-copilot"),
    }
}

/// `(user, token)` from apps.json / hosts.json.
pub fn local_login(dir: &Path) -> Option<(Option<String>, String)> {
    for file in ["apps.json", "hosts.json"] {
        let Some(v) = crate::paths::read_json::<Value>(&dir.join(file)) else {
            continue;
        };
        let Some(obj) = v.as_object() else { continue };
        // apps.json keys look like "github.com:Iv1.b507a08c87ecfe98"; hosts.json uses "github.com".
        for (k, entry) in obj {
            if !(k == "github.com" || k.starts_with("github.com:")) {
                continue;
            }
            if let Some(tok) = entry.get("oauth_token").and_then(Value::as_str) {
                let user = entry
                    .get("user")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                return Some((user, tok.to_string()));
            }
        }
    }
    None
}

impl Provider for Copilot {
    fn id(&self) -> ProviderId {
        ProviderId::Copilot
    }

    fn discover(&self, env: &Environment, _cfg: &Config) -> Vec<PathBuf> {
        if !env.is_native() {
            return Vec::new();
        }
        let dir = config_dir(env);
        if dir.join("apps.json").is_file() || dir.join("hosts.json").is_file() {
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
        let login = local_login(dir);
        let (account, credential) = match &login {
            Some((Some(user), _)) => (
                AccountInfo::hashed(
                    ProviderId::Copilot,
                    &user.to_ascii_lowercase(),
                    Some(user.clone()),
                    None,
                ),
                CredentialState::Present,
            ),
            Some((None, _)) => (
                AccountInfo::from_path(ProviderId::Copilot, &env.id, dir),
                CredentialState::Present,
            ),
            None => (
                AccountInfo::from_path(ProviderId::Copilot, &env.id, dir),
                CredentialState::Missing,
            ),
        };
        let mut account = account;
        let mut limits = Vec::new();
        if let (Some((_, token)), true) = (&login, ctx.live) {
            let auth = format!("token {token}");
            let headers = [
                ("Authorization", auth.as_str()),
                ("Editor-Version", "vscode/1.96.2"),
                ("Editor-Plugin-Version", "copilot-chat/0.26.7"),
                ("X-Github-Api-Version", "2025-04-01"),
            ];
            match ctx.http.get_json(USER_URL, &headers) {
                Ok(v) => {
                    account.plan = v
                        .get("copilot_plan")
                        .or_else(|| v.get("copilotPlan"))
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    limits = parse_user(&v, ctx.now);
                    if v.get("access_type_sku").and_then(Value::as_str)
                        == Some("subscription_ended")
                    {
                        warnings.push("Copilot subscription has ended".into());
                    }
                }
                Err(e) => warnings.push(format!("live refresh failed ({e})")),
            }
        } else if login.is_some() {
            warnings.push("Copilot keeps no usage numbers on disk; enable live refresh for Copilot to see premium requests".into());
        }
        Ok(ProviderReading {
            provider: ProviderId::Copilot,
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

fn reset_date(v: &Value, now: DateTime<Utc>) -> DateTime<Utc> {
    let raw = v
        .get("quota_reset_date")
        .or_else(|| v.get("quotaResetDate"))
        .and_then(Value::as_str);
    if let Some(r) = raw {
        if let Some(t) = crate::timefmt::parse_rfc3339(r) {
            return t;
        }
        if let Ok(d) = NaiveDate::parse_from_str(r, "%Y-%m-%d") {
            return Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).unwrap_or_default());
        }
    }
    // Documented behaviour: counters reset on the 1st of each month at 00:00 UTC.
    let (y, m) = if now.month() == 12 {
        (now.year() + 1, 1)
    } else {
        (now.year(), now.month() + 1)
    };
    Utc.with_ymd_and_hms(y, m, 1, 0, 0, 0)
        .single()
        .unwrap_or(now)
}

/// Parse `copilot_internal/user`: one window per non-unlimited quota snapshot.
pub fn parse_user(v: &Value, now: DateTime<Utc>) -> Vec<LimitWindow> {
    let snaps = v.get("quota_snapshots").or_else(|| v.get("quotaSnapshots"));
    let Some(snaps) = snaps.and_then(Value::as_object) else {
        return Vec::new();
    };
    let resets = reset_date(v, now);
    let mut out = Vec::new();
    for (key, label) in [
        ("premium_interactions", "Premium requests (month)"),
        ("chat", "Chat (month)"),
        ("completions", "Completions (month)"),
    ] {
        let camel = match key {
            "premium_interactions" => "premiumInteractions",
            k => k,
        };
        let Some(s) = snaps.get(key).or_else(|| snaps.get(camel)) else {
            continue;
        };
        if s.get("unlimited").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let num = |k: &str| s.get(k).and_then(Value::as_f64);
        let used = match (
            num("percent_remaining").or_else(|| num("percentRemaining")),
            num("entitlement"),
            num("remaining"),
        ) {
            (Some(p), _, _) => 100.0 - p,
            (None, Some(e), Some(r)) if e > 0.0 => (e - r) / e * 100.0,
            _ => continue,
        };
        out.push(LimitWindow {
            key: format!("copilot_{key}"),
            label: label.into(),
            scope: LimitScope::Monthly,
            model: None,
            used_percent: used.max(0.0),
            resets_at: Some(resets),
            window_seconds: Some(30 * 86_400),
            source: LimitSource::Live,
            observed_at: now,
            rolled_over: false,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::mock::MockHttp;
    use crate::jsonl::FileCache;
    use crate::model::EnvKind;

    fn fixtures() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/copilot")
    }
    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 20, 23, 0, 0).unwrap()
    }

    #[test]
    fn parses_quota_snapshots() {
        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(fixtures().join("user.json")).unwrap())
                .unwrap();
        let l = parse_user(&v, now());
        assert_eq!(l.len(), 1, "unlimited chat/completions are skipped");
        assert_eq!(l[0].key, "copilot_premium_interactions");
        assert!((l[0].used_percent - 62.0).abs() < 1e-9);
        assert_eq!(
            l[0].resets_at.unwrap().to_rfc3339(),
            "2026-12-01T00:00:00+00:00"
        );
    }

    #[test]
    fn falls_back_to_entitlement_and_first_of_month() {
        let v = serde_json::json!({"quota_snapshots": {"premium_interactions": {"entitlement": 300, "remaining": 75, "unlimited": false}}});
        let l = parse_user(&v, now());
        assert!((l[0].used_percent - 75.0).abs() < 1e-9);
        assert_eq!(
            l[0].resets_at.unwrap().to_rfc3339(),
            "2026-12-01T00:00:00+00:00"
        );
    }

    #[test]
    fn reads_login_and_calls_endpoint() {
        let home = tempfile::tempdir().unwrap();
        let env = Environment {
            id: "linux".into(),
            label: "Linux".into(),
            kind: EnvKind::Native,
            os: EnvOs::Linux,
            home: home.path().into(),
        };
        let dir = config_dir(&env);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(fixtures().join("apps.json"), dir.join("apps.json")).unwrap();
        assert_eq!(
            Copilot.discover(&env, &Config::default()),
            vec![dir.clone()]
        );
        let body: Value =
            serde_json::from_str(&std::fs::read_to_string(fixtures().join("user.json")).unwrap())
                .unwrap();
        let http = MockHttp::with(USER_URL, body);
        let (ec, rc) = (FileCache::new(), FileCache::new());
        let ctx = ReadContext {
            now: now(),
            since: now(),
            live: true,
            http: &http,
            events_cache: &ec,
            records_cache: &rc,
        };
        let r = Copilot.read(&env, &dir, &ctx).unwrap();
        assert_eq!(r.account.label.as_deref(), Some("octodev"));
        assert_eq!(r.account.plan.as_deref(), Some("individual_pro"));
        assert_eq!(r.limits.len(), 1);
        let calls = http.calls.lock().unwrap();
        assert!(calls[0]
            .1
            .iter()
            .any(|(k, v)| k == "Authorization" && v == "token gho_fixture_token"));
    }
}
