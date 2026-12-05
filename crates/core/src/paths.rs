//! Where Tracker keeps its own files. Nothing here points at AI tool data; see `provider`.

use std::path::PathBuf;

use crate::brand;

/// `~/.tracker`, or `$TRACKER_HOME` when set.
pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os(brand::HOME_ENV) {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(brand::DATA_DIR_NAME)
}

#[derive(Debug, Clone)]
pub struct Paths {
    pub root: PathBuf,
}

impl Paths {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }
    pub fn default_location() -> Self {
        Self::new(data_dir())
    }
    pub fn status_json(&self) -> PathBuf {
        self.root.join("status.json")
    }
    pub fn config_json(&self) -> PathBuf {
        self.root.join("config.json")
    }
    pub fn history_json(&self) -> PathBuf {
        self.root.join("history.json")
    }
    pub fn alert_state_json(&self) -> PathBuf {
        self.root.join("alert-state.json")
    }
}

/// Write a file atomically (write to a sibling temp file, then rename) so readers such as
/// Waybar or a shell prompt never observe a half-written `status.json`.
pub fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            // On Windows rename fails if a reader holds the target open; fall back to copy.
            let r = std::fs::copy(&tmp, path).map(|_| ());
            let _ = std::fs::remove_file(&tmp);
            r.map_err(|_| e)
        }
    }
}

/// Read a JSON file into `T`, returning `None` when it is missing or unreadable.
pub fn read_json<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Option<T> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn write_json<T: serde::Serialize>(path: &std::path::Path, value: &T) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
    write_atomic(path, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a/b/status.json");
        write_json(&p, &serde_json::json!({"x": 1})).unwrap();
        let v: serde_json::Value = read_json(&p).unwrap();
        assert_eq!(v["x"], 1);
        write_json(&p, &serde_json::json!({"x": 2})).unwrap();
        let v: serde_json::Value = read_json(&p).unwrap();
        assert_eq!(v["x"], 2);
    }
}
