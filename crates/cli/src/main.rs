//! `tracker` command-line interface.
//!
//! Every command reads the same local files as the desktop app (see `tracker sources`) and never
//! modifies vendor data. `status --json` prints the same document the app writes to
//! `~/.tracker/status.json` (schema in docs/STATUS_JSON.md).

use std::io::IsTerminal;
use std::process::ExitCode;

use chrono::Utc;
use clap::{Parser, Subcommand};
use tracker_core::aggregate::AccountView;
use tracker_core::config::Config;
use tracker_core::engine::{Engine, RefreshOptions};
use tracker_core::paths::Paths;
use tracker_core::projection::Level;
use tracker_core::status::StatusDocument;
use tracker_core::timefmt::human_duration;
use tracker_core::{brand, model::ProviderId};

mod hooks;
mod render;

#[derive(Parser)]
#[command(
    name = "tracker",
    version,
    about = "Usage limits for AI coding tools, read from local files."
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Cmd>,
    /// Data directory (default ~/.tracker, or $TRACKER_HOME).
    #[arg(long, global = true)]
    home: Option<std::path::PathBuf>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show every account's limits, reset times, pace and usage.
    Status {
        /// Print the status.json document instead of text.
        #[arg(long)]
        json: bool,
        /// One short line for shell prompts and tmux, e.g. "claude 42% · codex 23%".
        #[arg(long, conflicts_with = "json")]
        line: bool,
        /// Read ~/.tracker/status.json written by the app instead of scanning (fast).
        #[arg(long)]
        cached: bool,
        /// Only this provider (claude, codex, cursor, openrouter, ...).
        #[arg(long)]
        provider: Option<String>,
        /// Never call vendor endpoints, even if live refresh is enabled.
        #[arg(long)]
        offline: bool,
    },
    /// List detected accounts per environment.
    Accounts {
        #[arg(long)]
        json: bool,
    },
    /// List every vendor directory that is read, per environment.
    Sources,
    /// Waybar custom-module output (JSON with text, tooltip, class, percentage).
    Waybar {
        /// Read ~/.tracker/status.json instead of scanning.
        #[arg(long)]
        cached: bool,
    },
    /// Keep ~/.tracker/status.json up to date without the desktop app (headless / servers).
    Watch {
        /// Seconds between refreshes (default: refresh interval from config).
        #[arg(long)]
        interval: Option<u64>,
        /// Print alerts to stderr as they fire.
        #[arg(long)]
        alerts: bool,
    },
    /// Print the config file path and current settings.
    Config,
    /// Spending guard for Claude Code: install the hook, or check the current budget.
    Guard {
        #[command(subcommand)]
        action: GuardCmd,
    },
    /// Put Tracker's one-line status in Claude Code's status line.
    Statusline {
        #[command(subcommand)]
        action: StatuslineCmd,
    },
}

#[derive(Subcommand)]
enum GuardCmd {
    /// Add a PreToolUse hook that warns and then blocks at the configured caps.
    Install,
    /// Remove the hook, leaving the rest of settings.json alone.
    Uninstall,
    /// Show whether the hook is installed and what the caps are.
    Status,
    /// Decide now: exit 0 to allow, 2 to block (what the hook runs).
    Check {
        /// Scan tool logs instead of reading ~/.tracker/status.json (slower).
        #[arg(long)]
        scan: bool,
    },
}

#[derive(Subcommand)]
enum StatuslineCmd {
    /// Point Claude Code's statusLine at `tracker status --line --cached`.
    Install,
    /// Remove it again.
    Uninstall,
    /// Show whether it is installed.
    Status,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let paths = cli
        .home
        .clone()
        .map(Paths::new)
        .unwrap_or_else(Paths::default_location);
    let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    match run(
        cli.command.unwrap_or(Cmd::Status {
            json: false,
            line: false,
            cached: false,
            provider: None,
            offline: false,
        }),
        paths,
        color,
    ) {
        Ok(code) => ExitCode::from(code as u8),
        Err(e) => {
            eprintln!("{}: {e}", brand::APP_SLUG);
            ExitCode::FAILURE
        }
    }
}

fn load_cached(paths: &Paths) -> Result<StatusDocument, String> {
    tracker_core::paths::read_json(&paths.status_json()).ok_or_else(|| {
        format!(
            "no status file at {} (is the app running? use `tracker watch` on headless machines)",
            paths.status_json().display()
        )
    })
}

fn fresh(paths: &Paths, offline: bool) -> StatusDocument {
    let mut engine = Engine::new(paths.clone());
    let opts = RefreshOptions {
        allow_live: !offline,
        ..RefreshOptions::CLI
    };
    engine.refresh(Utc::now(), opts).status
}

fn run(cmd: Cmd, paths: Paths, color: bool) -> Result<i32, String> {
    match cmd {
        Cmd::Status {
            json,
            line,
            cached,
            provider,
            offline,
        } => {
            let mut doc = if cached {
                load_cached(&paths)?
            } else {
                fresh(&paths, offline)
            };
            if let Some(p) = provider {
                let id = ProviderId::parse(&p)
                    .ok_or_else(|| format!("unknown provider `{p}` (claude, codex, cursor)"))?;
                doc.accounts.retain(|a| a.provider == id);
                doc.highest = tracker_core::status::highest(&doc.accounts);
            }
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?
                );
            } else if line {
                println!("{}", doc.one_line());
            } else {
                print!("{}", render::status_text(&doc, color, Utc::now()));
            }
            Ok(0)
        }
        Cmd::Accounts { json } => {
            let doc = fresh(&paths, true);
            if json {
                let list: Vec<_> = doc
                    .accounts
                    .iter()
                    .map(|a| {
                        serde_json::json!({
                            "provider": a.provider,
                            "account": a.account,
                            "credential": a.credential,
                            "environments": a.environments.iter().map(|e| serde_json::json!({"env_id": e.env_id, "env_label": e.env_label, "source_dir": e.source_dir})).collect::<Vec<_>>(),
                        })
                    })
                    .collect();
                println!(
                    "{}",
                    serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?
                );
            } else {
                print!("{}", render::accounts_text(&doc));
            }
            Ok(0)
        }
        Cmd::Sources => {
            let engine = Engine::new(paths);
            let sources = engine.sources();
            if sources.is_empty() {
                println!("No Claude Code, Codex or Cursor sign-ins found.");
            }
            for (env, provider, dir) in sources {
                println!(
                    "{:<22} {:<12} {}",
                    env.label,
                    provider.display_name(),
                    dir.display()
                );
            }
            println!("\nOnly usage numbers, account ids, plan names and token expiry are read. See docs/PROVIDERS.md.");
            Ok(0)
        }
        Cmd::Waybar { cached } => {
            let doc = if cached {
                load_cached(&paths)?
            } else {
                fresh(&paths, false)
            };
            println!("{}", waybar(&doc));
            Ok(0)
        }
        Cmd::Watch { interval, alerts } => {
            let mut engine = Engine::new(paths.clone());
            let every = interval
                .unwrap_or(engine.config().refresh_interval_secs)
                .max(5);
            eprintln!(
                "{}: writing {} every {every}s (Ctrl+C to stop)",
                brand::APP_SLUG,
                paths.status_json().display()
            );
            loop {
                let opts = RefreshOptions {
                    fire_alerts: alerts,
                    persist: true,
                    allow_live: true,
                };
                let out = engine.refresh(Utc::now(), opts);
                for a in out.alerts {
                    eprintln!("[alert] {} - {}", a.title, a.body);
                }
                std::thread::sleep(std::time::Duration::from_secs(every));
            }
        }
        Cmd::Config => {
            let engine = Engine::new(paths.clone());
            println!("# {}", paths.config_json().display());
            println!(
                "{}",
                serde_json::to_string_pretty(engine.config()).map_err(|e| e.to_string())?
            );
            Ok(0)
        }
        Cmd::Guard { action } => match action {
            GuardCmd::Install => {
                let p = hooks::install_guard()?;
                let cfg = Config::load(&paths.config_json());
                println!("Guard hook installed in {}", p.display());
                println!(
                    "Caps: warn at ${:.2}, stop at ${:.2} for the last 5 hours; stop at {:.0}% of \
                     the 5-hour limit and {:.0}% of the weekly limit.",
                    cfg.guard.warn_session_usd,
                    cfg.guard.stop_session_usd,
                    cfg.guard.stop_session_percent,
                    cfg.guard.stop_weekly_percent
                );
                println!(
                    "Change them under \"guard\" in {}.",
                    paths.config_json().display()
                );
                Ok(0)
            }
            GuardCmd::Uninstall => {
                let p = hooks::uninstall_guard()?;
                println!("Guard hook removed from {}.", p.display());
                Ok(0)
            }
            GuardCmd::Status => {
                println!("{}", hooks::report());
                let cfg = Config::load(&paths.config_json());
                println!(
                    "Caps: warn ${:.2} / stop ${:.2} per 5 hours, {:.0}% session, {:.0}% weekly ({}).",
                    cfg.guard.warn_session_usd,
                    cfg.guard.stop_session_usd,
                    cfg.guard.stop_session_percent,
                    cfg.guard.stop_weekly_percent,
                    if cfg.guard.enabled { "on" } else { "off" }
                );
                Ok(0)
            }
            GuardCmd::Check { scan } => Ok(hooks::check(&paths, scan)),
        },
        Cmd::Statusline { action } => match action {
            StatuslineCmd::Install => {
                let p = hooks::install_statusline()?;
                println!(
                    "Status line installed in {}. Restart Claude Code if it does not appear.",
                    p.display()
                );
                Ok(0)
            }
            StatuslineCmd::Uninstall => {
                let p = hooks::uninstall_statusline()?;
                println!("Status line removed from {}.", p.display());
                Ok(0)
            }
            StatuslineCmd::Status => {
                println!("{}", hooks::report());
                Ok(0)
            }
        },
    }
}

/// Waybar `custom` module JSON. `class` is ok / warn / critical / locked / empty.
pub fn waybar(doc: &StatusDocument) -> String {
    let (text, class, pct) = match &doc.highest {
        None => ("–".to_string(), "empty", 0.0),
        Some(h) => (
            format!("{:.0}%", h.used_percent),
            match h.level {
                Level::Ok => "ok",
                Level::Warn => "warn",
                Level::Critical => "critical",
            },
            h.used_percent,
        ),
    };
    let tooltip: Vec<String> = doc.accounts.iter().map(tooltip_line).collect();
    serde_json::json!({
        "text": text,
        "alt": class,
        "class": class,
        "percentage": pct.round().clamp(0.0, 100.0) as u64,
        "tooltip": if tooltip.is_empty() { "No accounts found".to_string() } else { tooltip.join("\n") },
    })
    .to_string()
}

fn tooltip_line(a: &AccountView) -> String {
    let who = a
        .account
        .label
        .clone()
        .unwrap_or_else(|| a.account.id.clone());
    let limits: Vec<String> = a
        .limits
        .iter()
        .map(|l| {
            let reset = l
                .projection
                .seconds_to_reset
                .map(|s| format!(" ({})", human_duration(s)))
                .unwrap_or_default();
            format!("{} {:.0}%{reset}", l.window.label, l.window.used_percent)
        })
        .collect();
    format!(
        "{} · {who}: {}",
        a.provider_name,
        if limits.is_empty() {
            "no limit data".into()
        } else {
            limits.join(", ")
        }
    )
}
