//! End-to-end tests of the `tracker` binary against fixture homes.

use assert_cmd::Command;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures")
}

fn copy_dir(from: &Path, to: &Path) {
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

fn tracker(home: &Path, state: &Path) -> Command {
    let mut c = Command::cargo_bin("tracker").unwrap();
    c.env("TRACKER_SCAN_HOME", home)
        .env("TRACKER_HOME", state)
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CODEX_HOME")
        .env("NO_COLOR", "1");
    c
}

fn home_with_everything() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    copy_dir(&fixtures().join("claude/home"), d.path());
    copy_dir(&fixtures().join("codex/home"), d.path());
    d
}

#[test]
fn status_json_has_stable_schema() {
    let home = home_with_everything();
    let state = tempfile::tempdir().unwrap();
    let out = tracker(home.path(), state.path())
        .args(["status", "--json", "--offline"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["schema_version"], 2);
    assert_eq!(v["app"]["name"], "Tracker");
    let accounts = v["accounts"].as_array().unwrap();
    let providers: Vec<&str> = accounts
        .iter()
        .map(|a| a["provider"].as_str().unwrap())
        .collect();
    assert!(
        providers.contains(&"claude") && providers.contains(&"codex"),
        "{providers:?}"
    );
    for a in accounts {
        assert!(a["limits"].is_array());
        assert_eq!(a["usage"]["daily"].as_array().unwrap().len(), 7);
    }
    // The CLI only reads: it must not write status.json.
    assert!(!state.path().join("status.json").exists());
}

#[test]
fn text_status_and_line() {
    let home = home_with_everything();
    let state = tempfile::tempdir().unwrap();
    let out = tracker(home.path(), state.path())
        .args(["status", "--offline"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("Claude Code · dev@example.com (max 5x)"),
        "{text}"
    );
    assert!(text.contains("Codex · dev@example.com (plus)"), "{text}");
    let out = tracker(home.path(), state.path())
        .args(["status", "--line", "--offline"])
        .output()
        .unwrap();
    let line = String::from_utf8_lossy(&out.stdout);
    assert!(
        line.starts_with("claude ") || line.starts_with("no data"),
        "{line}"
    );
}

#[test]
fn provider_filter_and_unknown_provider() {
    let home = home_with_everything();
    let state = tempfile::tempdir().unwrap();
    let out = tracker(home.path(), state.path())
        .args(["status", "--json", "--offline", "--provider", "codex"])
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(v["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .all(|a| a["provider"] == "codex"));
    let out = tracker(home.path(), state.path())
        .args(["status", "--provider", "nope"])
        .output()
        .unwrap();
    assert!(!out.status.success());
}

#[test]
fn waybar_output() {
    let home = home_with_everything();
    let state = tempfile::tempdir().unwrap();
    let out = tracker(home.path(), state.path())
        .arg("waybar")
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    for k in ["text", "tooltip", "class", "percentage"] {
        assert!(v.get(k).is_some(), "missing {k}");
    }
}

#[test]
fn sources_and_accounts() {
    let home = home_with_everything();
    let state = tempfile::tempdir().unwrap();
    let out = tracker(home.path(), state.path())
        .arg("sources")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("Claude Code") && text.contains("Codex"),
        "{text}"
    );
    let out = tracker(home.path(), state.path())
        .args(["accounts", "--json"])
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v.as_array().unwrap().len(), 2);
}

#[test]
fn cached_status_requires_file() {
    let home = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let out = tracker(home.path(), state.path())
        .args(["status", "--cached"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("tracker watch"));
}
