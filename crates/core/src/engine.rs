//! The refresh loop shared by the CLI and the desktop app:
//! environments x providers -> readings -> merged account views -> projections -> alerts ->
//! `status.json`.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Offset, Utc};

use crate::aggregate;
use crate::alerts::{Alert, AlertState};
use crate::config::Config;
use crate::history::{self, History, Sample};
use crate::http::HttpClient;
use crate::jsonl::FileCache;
use crate::model::{Environment, LimitSource, LimitWindow, ProviderReading, UsageEvent};
use crate::paths::Paths;
use crate::provider::{self, Provider, ProviderError, ReadContext};
use crate::status::{self, StatusDocument, SCHEMA_VERSION};

#[derive(Debug, Clone, Copy)]
pub struct RefreshOptions {
    /// Evaluate and record alerts (the desktop app). The CLI only reads.
    pub fire_alerts: bool,
    /// Save history / alert state and write `status.json` (when enabled in config).
    pub persist: bool,
    /// Allow live vendor calls this round (still subject to per-provider settings and throttle).
    pub allow_live: bool,
}

impl RefreshOptions {
    pub const APP: Self = Self {
        fire_alerts: true,
        persist: true,
        allow_live: true,
    };
    pub const CLI: Self = Self {
        fire_alerts: false,
        persist: false,
        allow_live: true,
    };
}

pub struct RefreshOutcome {
    pub status: StatusDocument,
    pub alerts: Vec<Alert>,
}

pub struct Engine {
    pub paths: Paths,
    config: Config,
    providers: Vec<Box<dyn Provider>>,
    http: Box<dyn HttpClient>,
    events_cache: FileCache<UsageEvent>,
    records_cache: FileCache<serde_json::Value>,
    history: History,
    alerts: AlertState,
    last_live: HashMap<String, (DateTime<Utc>, Vec<LimitWindow>)>,
    env_override: Option<Vec<Environment>>,
}

fn default_http() -> Box<dyn HttpClient> {
    #[cfg(feature = "live")]
    {
        Box::new(crate::http::UreqClient::default())
    }
    #[cfg(not(feature = "live"))]
    {
        Box::new(crate::http::NoNetwork)
    }
}

impl Engine {
    /// Engine for the current user, using `~/.tracker` (or `$TRACKER_HOME`).
    pub fn new(paths: Paths) -> Self {
        let config = Config::load(&paths.config_json());
        Self::with_parts(paths, config, provider::registry(), default_http(), None)
    }

    pub fn with_parts(
        paths: Paths,
        config: Config,
        providers: Vec<Box<dyn Provider>>,
        http: Box<dyn HttpClient>,
        env_override: Option<Vec<Environment>>,
    ) -> Self {
        Self {
            history: crate::paths::read_json(&paths.history_json()).unwrap_or_default(),
            alerts: AlertState::load(&paths.alert_state_json()),
            paths,
            config: config.sanitized(),
            providers,
            http,
            events_cache: FileCache::new(),
            records_cache: FileCache::new(),
            last_live: HashMap::new(),
            env_override,
        }
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn set_config(&mut self, c: Config) -> std::io::Result<()> {
        self.config = c.sanitized();
        self.config.save(&self.paths.config_json())
    }

    pub fn environments(&self) -> Vec<Environment> {
        match &self.env_override {
            Some(e) => e.clone(),
            None => crate::env::discover(&self.config),
        }
    }

    /// Every vendor directory that would be read, per environment and provider.
    pub fn sources(&self) -> Vec<(Environment, crate::model::ProviderId, std::path::PathBuf)> {
        let mut out = Vec::new();
        for env in self.environments() {
            for p in &self.providers {
                if !self.config.provider(p.id()).enabled {
                    continue;
                }
                for d in p.discover(&env, &self.config) {
                    out.push((env.clone(), p.id(), d));
                }
            }
        }
        out
    }

    pub fn refresh(&mut self, now: DateTime<Utc>, opts: RefreshOptions) -> RefreshOutcome {
        let envs = self.environments();
        let mut readings: Vec<ProviderReading> = Vec::new();
        let mut errors = Vec::new();
        let since = now - Duration::days(8);
        let live_gap = Duration::seconds(self.config.live_min_interval_secs as i64);
        for env in &envs {
            for p in &self.providers {
                let settings = self.config.provider(p.id());
                if !settings.enabled {
                    continue;
                }
                for dir in p.discover(env, &self.config) {
                    let live_key = format!("{}|{}|{}", p.id().as_str(), env.id, dir.display());
                    let last = self.last_live.get(&live_key);
                    let live = opts.allow_live
                        && settings.live_refresh
                        && last.map(|(t, _)| now - *t >= live_gap).unwrap_or(true);
                    let ctx = ReadContext {
                        now,
                        since,
                        live,
                        http: self.http.as_ref(),
                        events_cache: &self.events_cache,
                        records_cache: &self.records_cache,
                    };
                    match p.read(env, &dir, &ctx) {
                        Ok(mut r) => {
                            if live && r.limits.iter().any(|l| l.source == LimitSource::Live) {
                                self.last_live.insert(live_key, (now, r.limits.clone()));
                            } else if let Some((_, prev)) = self.last_live.get(&live_key) {
                                overlay_newer(&mut r.limits, prev);
                            }
                            readings.push(r);
                        }
                        Err(ProviderError::NotFound) => {}
                        Err(e) => {
                            errors.push(format!("{} in {}: {e}", p.id().display_name(), env.label))
                        }
                    }
                }
            }
        }

        // Respect visibility settings. Privacy mode hides labels everywhere: panel, menu, tray
        // tooltip and status.json.
        readings.retain(|r| !self.config.hidden_accounts.contains(&r.account.id));
        if !self.config.show_account_labels || self.config.privacy_mode {
            for r in &mut readings {
                r.account.label = None;
            }
        }

        // History first, so projections see the current reading's predecessors.
        for r in &readings {
            for l in &r.limits {
                self.history.record(
                    &history::key(&r.account.id, &l.key),
                    Sample {
                        at: l.observed_at,
                        used: l.used_percent,
                        resets_at: l.resets_at,
                    },
                );
            }
        }
        self.history.prune(now);

        let tz = chrono::Local::now().offset().fix();
        let mut accounts = aggregate::merge(&readings, &envs, &self.history, now, tz);
        apply_plans(&mut accounts, &self.config.plan_prices);
        let alerts = if opts.fire_alerts {
            self.alerts.evaluate(
                &accounts,
                &self.config.alerts,
                self.config.show_account_labels,
                now,
            )
        } else {
            Vec::new()
        };
        let doc = StatusDocument {
            schema_version: SCHEMA_VERSION,
            generated_at: now,
            app: status::app_info(),
            environments: envs,
            totals: aggregate::totals(&accounts),
            highest: status::highest(&accounts),
            accounts,
            recent_alerts: self.alerts.recent.clone(),
            errors,
        };

        if opts.persist {
            let _ = crate::paths::write_json(&self.paths.history_json(), &self.history);
            let _ = self.alerts.save(&self.paths.alert_state_json());
            if self.config.write_status_json {
                if let Err(e) = crate::paths::write_json(&self.paths.status_json(), &doc) {
                    log::warn!("could not write status.json: {e}");
                }
            }
        }
        RefreshOutcome {
            status: doc,
            alerts,
        }
    }
}

/// Attach the configured plan price and "usage vs what you pay" multiple. The price is keyed by
/// account id first, then by provider, so one plan price covers every account of a provider.
fn apply_plans(
    accounts: &mut [aggregate::AccountView],
    prices: &std::collections::BTreeMap<String, f64>,
) {
    for a in accounts {
        let price = prices
            .get(&a.account.id)
            .or_else(|| prices.get(a.provider.as_str()))
            .copied()
            .filter(|p| *p > 0.0);
        let Some(price) = price else { continue };
        a.plan_price_usd = Some(price);
        let weekly_price = price * 7.0 / 30.44;
        if a.usage.last_7d_cost_usd > 0.0 && weekly_price > 0.0 {
            a.plan_value_multiple = Some(a.usage.last_7d_cost_usd / weekly_price);
        }
    }
}

/// Replace readings with a newer live observation of the same limit, so a throttled round does
/// not fall back to an older cached value.
fn overlay_newer(limits: &mut Vec<LimitWindow>, live: &[LimitWindow]) {
    for l in live {
        match limits.iter_mut().find(|x| x.key == l.key) {
            Some(x) if l.observed_at > x.observed_at => *x = l.clone(),
            Some(_) => {}
            None => limits.push(l.clone()),
        }
    }
}

impl Default for Engine {
    fn default() -> Self {
        Self::new(Paths::default_location())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::NoNetwork;
    use crate::model::{EnvKind, EnvOs, ProviderId};
    use chrono::TimeZone;
    use std::path::PathBuf;

    fn fixture_home(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
            .join("home")
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 20, 23, 0, 0).unwrap()
    }

    fn engine(dir: &std::path::Path, envs: Vec<Environment>) -> Engine {
        let paths = Paths::new(dir.to_path_buf());
        Engine::with_parts(
            paths,
            Config::default(),
            provider::registry(),
            Box::new(NoNetwork),
            Some(envs),
        )
    }

    #[test]
    fn end_to_end_windows_plus_wsl() {
        // Windows home has Claude; the WSL distro has the same Claude account and Codex.
        let windows = Environment {
            id: "windows".into(),
            label: "Windows".into(),
            kind: EnvKind::Native,
            os: EnvOs::Windows,
            home: fixture_home("claude"),
        };
        let tmp = tempfile::tempdir().unwrap();
        let wsl_home = tmp.path().join("wslhome");
        copy_dir(&fixture_home("claude"), &wsl_home);
        copy_dir(&fixture_home("codex"), &wsl_home);
        let wsl = Environment {
            id: "wsl:Ubuntu:dev".into(),
            label: "WSL · Ubuntu".into(),
            kind: EnvKind::Wsl {
                distro: "Ubuntu".into(),
                user: "dev".into(),
            },
            os: EnvOs::Linux,
            home: wsl_home,
        };
        let state = tempfile::tempdir().unwrap();
        let mut e = engine(state.path(), vec![windows, wsl]);
        let out = e.refresh(now(), RefreshOptions::APP);
        let doc = out.status;
        assert_eq!(doc.schema_version, 2);
        let claude: Vec<_> = doc
            .accounts
            .iter()
            .filter(|a| a.provider == ProviderId::Claude)
            .collect();
        assert_eq!(
            claude.len(),
            1,
            "same Claude account on both sides is one account"
        );
        assert_eq!(claude[0].environments.len(), 2);
        // The same log file exists on both sides: combined total counts each call once.
        let per_env = claude[0].environments[0].usage.last_7d.total();
        assert_eq!(claude[0].usage.last_7d.total(), per_env);
        let codex: Vec<_> = doc
            .accounts
            .iter()
            .filter(|a| a.provider == ProviderId::Codex)
            .collect();
        assert_eq!(codex.len(), 1);
        assert_eq!(codex[0].environments[0].env_label, "WSL · Ubuntu");
        assert!(doc.highest.is_some());
        assert!(state.path().join("status.json").is_file());
        let parsed: StatusDocument =
            crate::paths::read_json(&state.path().join("status.json")).unwrap();
        assert_eq!(parsed.accounts.len(), doc.accounts.len());
        assert!(doc.one_line().contains("claude"));
    }

    #[test]
    fn hidden_accounts_and_labels() {
        let env = Environment {
            id: "linux".into(),
            label: "Linux".into(),
            kind: EnvKind::Native,
            os: EnvOs::Linux,
            home: fixture_home("claude"),
        };
        let state = tempfile::tempdir().unwrap();
        let mut e = engine(state.path(), vec![env]);
        let c = Config {
            show_account_labels: false,
            plan_prices: [("claude".to_string(), 20.0)].into_iter().collect(),
            ..Config::default()
        };
        e.set_config(c.clone()).unwrap();
        let doc = e.refresh(now(), RefreshOptions::CLI).status;
        assert_eq!(doc.accounts.len(), 1);
        assert!(doc.accounts[0].account.label.is_none());
        assert_eq!(doc.accounts[0].plan_price_usd, Some(20.0));
        assert!(
            doc.accounts[0]
                .plan_value_multiple
                .is_some_and(|m| m >= 0.0),
            "usage in the fixture is priced and compared with the plan"
        );

        // Privacy mode hides labels on its own.
        let mut c = Config {
            show_account_labels: true,
            privacy_mode: true,
            ..Config::default()
        };
        e.set_config(c.clone()).unwrap();
        let doc = e.refresh(now(), RefreshOptions::CLI).status;
        assert!(doc.accounts[0].account.label.is_none());
        c.privacy_mode = false;
        c.hidden_accounts.push(doc.accounts[0].account.id.clone());
        e.set_config(c).unwrap();
        assert!(e
            .refresh(now(), RefreshOptions::CLI)
            .status
            .accounts
            .is_empty());
    }

    fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap().flatten() {
            let dst = to.join(e.file_name());
            if e.file_type().unwrap().is_dir() {
                copy_dir(&e.path(), &dst);
            } else {
                std::fs::copy(e.path(), dst).unwrap();
            }
        }
    }
}
