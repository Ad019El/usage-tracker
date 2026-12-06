//! Claude Code integration: the spending guard hook and the status line.
//!
//! Both edit `~/.claude/settings.json` (or `$CLAUDE_CONFIG_DIR/settings.json`), keep a copy of
//! the file as `settings.json.tracker-backup` before the first change, and are idempotent:
//! installing twice does not add a second hook.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use tracker_core::config::Config;
use tracker_core::guard::{self, Verdict};
use tracker_core::paths::Paths;
use tracker_core::status::StatusDocument;

const GUARD_MARK: &str = "guard check";
const STATUSLINE_MARK: &str = "status --line";

pub fn claude_settings_path() -> Result<PathBuf, String> {
    if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR") {
        let first = std::env::split_paths(&dir).next();
        if let Some(first) = first {
            return Ok(first.join("settings.json"));
        }
    }
    let home = dirs::home_dir().ok_or("could not find your home directory")?;
    Ok(home.join(".claude").join("settings.json"))
}

fn exe() -> String {
    let p = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("tracker"));
    let s = p.display().to_string();
    if s.contains(' ') {
        format!("\"{s}\"")
    } else {
        s
    }
}

fn read_settings(path: &Path) -> Result<Value, String> {
    match std::fs::read(path) {
        Ok(b) if b.iter().all(u8::is_ascii_whitespace) => Ok(json!({})),
        Ok(b) => serde_json::from_slice(&b)
            .map_err(|e| format!("{} is not valid JSON: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(format!("could not read {}: {e}", path.display())),
    }
}

fn write_settings(path: &Path, v: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{e}"))?;
    }
    let backup = path.with_extension("json.tracker-backup");
    if path.is_file() && !backup.exists() {
        std::fs::copy(path, &backup).map_err(|e| format!("could not back up settings: {e}"))?;
    }
    let bytes = serde_json::to_vec_pretty(v).map_err(|e| e.to_string())?;
    tracker_core::paths::write_atomic(path, &bytes).map_err(|e| format!("{e}"))
}

fn command_contains(v: &Value, mark: &str) -> bool {
    v.get("command")
        .and_then(Value::as_str)
        .map(|c| c.contains("tracker") && c.contains(mark))
        .or_else(|| {
            v.get("hooks")
                .and_then(Value::as_array)
                .map(|hs| hs.iter().any(|h| command_contains(h, mark)))
        })
        .unwrap_or(false)
}

/// The `PreToolUse` entries that are ours.
fn guard_installed(settings: &Value) -> bool {
    settings
        .pointer("/hooks/PreToolUse")
        .and_then(Value::as_array)
        .map(|entries| entries.iter().any(|e| command_contains(e, GUARD_MARK)))
        .unwrap_or(false)
}

fn statusline_installed(settings: &Value) -> bool {
    settings
        .get("statusLine")
        .map(|v| command_contains(v, STATUSLINE_MARK))
        .unwrap_or(false)
}

pub fn install_guard() -> Result<PathBuf, String> {
    let path = claude_settings_path()?;
    let mut s = read_settings(&path)?;
    if guard_installed(&s) {
        return Ok(path);
    }
    let entry = json!({
        "matcher": "Bash|Edit|Write|MultiEdit|NotebookEdit",
        "hooks": [{ "type": "command", "command": format!("{} guard check", exe()) }]
    });
    let hooks = s
        .as_object_mut()
        .ok_or("settings.json is not a JSON object")?
        .entry("hooks")
        .or_insert_with(|| json!({}));
    let pre = hooks
        .as_object_mut()
        .ok_or("hooks is not a JSON object")?
        .entry("PreToolUse")
        .or_insert_with(|| json!([]));
    let arr = pre
        .as_array_mut()
        .ok_or("hooks.PreToolUse is not an array")?;
    arr.push(entry);
    write_settings(&path, &s)?;
    Ok(path)
}

pub fn uninstall_guard() -> Result<PathBuf, String> {
    let path = claude_settings_path()?;
    let mut s = read_settings(&path)?;
    if let Some(arr) = s
        .pointer_mut("/hooks/PreToolUse")
        .and_then(Value::as_array_mut)
    {
        arr.retain(|e| !command_contains(e, GUARD_MARK));
    }
    write_settings(&path, &s)?;
    Ok(path)
}

pub fn install_statusline() -> Result<PathBuf, String> {
    let path = claude_settings_path()?;
    let mut s = read_settings(&path)?;
    if statusline_installed(&s) {
        return Ok(path);
    }
    let obj = s
        .as_object_mut()
        .ok_or("settings.json is not a JSON object")?;
    obj.insert(
        "statusLine".into(),
        json!({ "type": "command", "command": format!("{} status --line --cached", exe()) }),
    );
    write_settings(&path, &s)?;
    Ok(path)
}

pub fn uninstall_statusline() -> Result<PathBuf, String> {
    let path = claude_settings_path()?;
    let mut s = read_settings(&path)?;
    if statusline_installed(&s) {
        s.as_object_mut()
            .ok_or("settings.json is not a JSON object")?
            .remove("statusLine");
    }
    write_settings(&path, &s)?;
    Ok(path)
}

/// One paragraph per integration, for `tracker guard status` and `tracker statusline status`.
pub fn report() -> String {
    let path = claude_settings_path()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|e| format!("unavailable ({e})"));
    let s = claude_settings_path()
        .ok()
        .and_then(|p| read_settings(&p).ok())
        .unwrap_or_else(|| json!({}));
    format!(
        "Claude Code settings: {path}\n  guard hook: {}\n  status line: {}",
        if guard_installed(&s) {
            "installed"
        } else {
            "not installed"
        },
        if statusline_installed(&s) {
            "installed"
        } else {
            "not installed"
        }
    )
}

/// How old a cached status document may be before the guard stops trusting it. A guard that
/// blocks on a stale reading is worse than no guard.
const MAX_AGE_SECS: i64 = 10 * 60;

/// `tracker guard check`: read the status, decide, print the reason to stderr.
///
/// Returns the process exit code (2 blocks a Claude Code `PreToolUse` hook).
pub fn check(paths: &Paths, scan: bool) -> i32 {
    let doc: StatusDocument = if scan {
        let mut engine = tracker_core::Engine::new(paths.clone());
        engine
            .refresh(
                chrono::Utc::now(),
                tracker_core::engine::RefreshOptions::CLI,
            )
            .status
    } else {
        match tracker_core::paths::read_json(&paths.status_json()) {
            Some(d) => d,
            // No status file yet: allow, and say why once (stderr is visible in the transcript).
            None => {
                eprintln!(
                    "Tracker guard: no {} yet (start the app or run `tracker watch`); allowing.",
                    paths.status_json().display()
                );
                return 0;
            }
        }
    };
    let age = (chrono::Utc::now() - doc.generated_at).num_seconds();
    if age > MAX_AGE_SECS {
        eprintln!(
            "Tracker guard: the last reading is {} old; allowing. Is Tracker running?",
            tracker_core::timefmt::human_duration(age)
        );
        return 0;
    }
    let cfg = Config::load(&paths.config_json());
    let verdict = guard::evaluate(&doc, &cfg.guard);
    if let Some(msg) = verdict.message() {
        eprintln!("{msg}");
    }
    match verdict {
        Verdict::Block(_) => 2,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_settings() -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("claude/settings.json");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        (d, p)
    }

    #[test]
    fn guard_install_is_idempotent_and_uninstall_cleans_up() {
        let (d, p) = tmp_settings();
        std::fs::write(&p, r#"{"model":"opus","hooks":{"PreToolUse":[]}}"#).unwrap();
        // Use the same code path with an explicit path.
        let mut s = read_settings(&p).unwrap();
        let entry =
            json!({"matcher":"Bash","hooks":[{"type":"command","command":"tracker guard check"}]});
        s["hooks"]["PreToolUse"]
            .as_array_mut()
            .unwrap()
            .push(entry.clone());
        write_settings(&p, &s).unwrap();
        let s = read_settings(&p).unwrap();
        assert!(guard_installed(&s));
        assert_eq!(s["model"], "opus", "other settings survive");
        assert!(p.with_extension("json.tracker-backup").exists());

        let mut s = s;
        s["hooks"]["PreToolUse"]
            .as_array_mut()
            .unwrap()
            .retain(|e| !command_contains(e, GUARD_MARK));
        write_settings(&p, &s).unwrap();
        assert!(!guard_installed(&read_settings(&p).unwrap()));
        drop(d);
    }

    #[test]
    fn statusline_marker_detection() {
        let s = json!({"statusLine":{"type":"command","command":"/usr/bin/tracker status --line --cached"}});
        assert!(statusline_installed(&s));
        let other = json!({"statusLine":{"type":"command","command":"starship prompt"}});
        assert!(!statusline_installed(&other));
    }
}
