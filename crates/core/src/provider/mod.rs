//! Providers turn one vendor's local files into [`ProviderReading`]s.
//!
//! # Adding a provider
//! 1. Add a variant to [`ProviderId`] (and a `ProviderSettings` field in `Config`).
//! 2. Create `provider/<name>.rs` implementing [`Provider`].
//! 3. Add it to [`registry`].
//! 4. Add fixtures under `tests/fixtures/<name>/` and document the files it reads in
//!    `docs/PROVIDERS.md`.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use crate::config::Config;
use crate::http::HttpClient;
use crate::jsonl::FileCache;
use crate::model::{Environment, ProviderId, ProviderReading, UsageEvent};

pub mod claude;
pub mod codex;
pub mod continue_dev;
pub mod copilot;
pub mod crush;
pub mod cursor;
pub mod gemini;
pub mod goose;
pub mod keyed;
pub mod opencode;
pub mod vscode;

#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("not signed in")]
    NotFound,
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("could not parse {what}: {msg}")]
    Parse { what: String, msg: String },
}

/// Everything a provider may use while reading.
pub struct ReadContext<'a> {
    pub now: DateTime<Utc>,
    /// Only usage events at or after this instant are needed (7 days + today).
    pub since: DateTime<Utc>,
    /// Whether live refresh is allowed for this read (enabled by the user and not throttled).
    pub live: bool,
    pub http: &'a dyn HttpClient,
    /// Shared parse cache for JSONL logs.
    pub events_cache: &'a FileCache<UsageEvent>,
    /// Shared parse cache for provider-specific log records (e.g. Codex rate-limit snapshots).
    pub records_cache: &'a FileCache<serde_json::Value>,
}

pub trait Provider: Send + Sync {
    fn id(&self) -> ProviderId;

    /// Vendor directories in `env` that may hold one account each. Must be cheap (stat calls
    /// only) and must not read file contents.
    fn discover(&self, env: &Environment, cfg: &Config) -> Vec<PathBuf>;

    /// Read one account from a directory returned by [`Provider::discover`].
    fn read(
        &self,
        env: &Environment,
        dir: &Path,
        ctx: &ReadContext,
    ) -> Result<ProviderReading, ProviderError>;
}

/// All built-in providers.
pub fn registry() -> Vec<Box<dyn Provider>> {
    vec![
        Box::new(claude::Claude),
        Box::new(codex::Codex),
        Box::new(cursor::Cursor),
        Box::new(copilot::Copilot),
        Box::new(gemini::GEMINI),
        Box::new(gemini::QWEN),
        Box::new(opencode::OpenCode),
        Box::new(vscode::CLINE),
        Box::new(vscode::ROO),
        Box::new(vscode::KILO),
        Box::new(continue_dev::Continue),
        Box::new(crush::Crush),
        Box::new(goose::Goose),
        Box::new(keyed::ZAI),
        Box::new(keyed::KIMI),
        Box::new(keyed::OPENROUTER),
    ]
}

/// Sibling directories like `~/.claude-work`, `~/.codex-personal` that users create for extra
/// accounts (each pointed at with `CLAUDE_CONFIG_DIR` / `CODEX_HOME`).
pub(crate) fn sibling_dirs(home: &Path, base: &str, marker: &str) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(home) else {
        return Vec::new();
    };
    let prefix = format!("{base}-");
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(&prefix))
        .map(|e| e.path())
        .filter(|p| p.is_dir() && p.join(marker).exists())
        .collect();
    v.sort();
    v
}

pub(crate) fn push_unique(v: &mut Vec<PathBuf>, p: PathBuf) {
    let canon = |x: &Path| std::fs::canonicalize(x).unwrap_or_else(|_| x.to_path_buf());
    let c = canon(&p);
    if !v.iter().any(|q| canon(q) == c) {
        v.push(p);
    }
}

/// The last component of a working-directory path, works for both `/` and `\\` separators.
/// Only this name is kept; full paths are never stored.
pub(crate) fn project_name(cwd: &str) -> Option<String> {
    cwd.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub(crate) fn system_time(dt: DateTime<Utc>) -> std::time::SystemTime {
    let secs = dt.timestamp().max(0) as u64;
    std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs)
}
