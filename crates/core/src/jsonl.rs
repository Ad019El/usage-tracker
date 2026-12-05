//! Incremental reading of append-only JSONL logs.
//!
//! Vendor logs can be hundreds of megabytes. [`FileCache`] remembers, per file, how far we have
//! read and what we extracted, so a refresh only parses newly appended lines. Only the values a
//! provider's `extract` callback returns are kept (numbers and model names, never content).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

#[derive(Debug, Clone)]
struct Entry<T> {
    len: u64,
    modified: Option<SystemTime>,
    offset: u64,
    items: Vec<T>,
    /// Provider-specific state carried between chunks (e.g. "current model").
    carry: String,
}

/// Thread-safe cache of parsed items per file.
#[derive(Debug, Default)]
pub struct FileCache<T: Clone> {
    inner: Mutex<HashMap<PathBuf, Entry<T>>>,
}

impl<T: Clone> FileCache<T> {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(HashMap::new()),
        }
    }

    /// Return all items extracted from `path`, parsing only what changed since the last call.
    ///
    /// `extract(line, carry)` is called for every complete line; `carry` is a scratch string
    /// that persists across lines and refreshes of the same file.
    pub fn read<F>(&self, path: &Path, mut extract: F) -> std::io::Result<Vec<T>>
    where
        F: FnMut(&str, &mut String) -> Option<T>,
    {
        let meta = std::fs::metadata(path)?;
        let len = meta.len();
        let modified = meta.modified().ok();
        let mut map = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let entry = map.entry(path.to_path_buf()).or_insert_with(|| Entry {
            len: 0,
            modified: None,
            offset: 0,
            items: Vec::new(),
            carry: String::new(),
        });
        if entry.len == len && entry.modified == modified {
            return Ok(entry.items.clone());
        }
        if len < entry.offset {
            // Truncated or replaced: start over.
            entry.offset = 0;
            entry.items.clear();
            entry.carry.clear();
        }
        let mut file = std::fs::File::open(path)?;
        file.seek(SeekFrom::Start(entry.offset))?;
        let mut reader = BufReader::new(file.take(len - entry.offset));
        let mut buf = Vec::new();
        loop {
            buf.clear();
            let n = reader.read_until(b'\n', &mut buf)?;
            if n == 0 {
                break;
            }
            if buf.last() != Some(&b'\n') {
                // Partial last line (the vendor tool is still writing it); retry next time.
                break;
            }
            entry.offset += n as u64;
            if let Ok(line) = std::str::from_utf8(&buf) {
                let line = line.trim();
                if !line.is_empty() {
                    if let Some(item) = extract(line, &mut entry.carry) {
                        entry.items.push(item);
                    }
                }
            }
        }
        entry.len = len;
        entry.modified = modified;
        Ok(entry.items.clone())
    }

    /// Forget files that no longer exist or were not touched by the last scan.
    pub fn retain(&self, keep: &dyn Fn(&Path) -> bool) {
        let mut map = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        map.retain(|p, _| keep(p));
    }

    pub fn len(&self) -> usize {
        self.inner.lock().map(|m| m.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Recursively list files under `root` whose name ends with `suffix` and that were modified at
/// or after `since`. Does not follow symlinks. Missing roots yield an empty list.
pub fn find_files(
    root: &Path,
    suffix: &str,
    since: Option<SystemTime>,
    max_depth: usize,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            let p = e.path();
            if ft.is_dir() {
                if depth < max_depth {
                    stack.push((p, depth + 1));
                }
            } else if ft.is_file() && p.to_string_lossy().ends_with(suffix) {
                if let Some(since) = since {
                    let recent = e
                        .metadata()
                        .and_then(|m| m.modified())
                        .map(|m| m >= since)
                        .unwrap_or(true);
                    if !recent {
                        continue;
                    }
                }
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn reads_incrementally_and_skips_partial_lines() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("log.jsonl");
        let mut f = std::fs::File::create(&p).unwrap();
        writeln!(f, "{{\"n\":1}}").unwrap();
        write!(f, "{{\"n\":2").unwrap(); // partial
        f.flush().unwrap();

        let cache: FileCache<i64> = FileCache::new();
        let mut calls = 0;
        let parse = |l: &str, _c: &mut String| {
            serde_json::from_str::<serde_json::Value>(l).ok()?["n"].as_i64()
        };
        let items = cache
            .read(&p, |l, c| {
                calls += 1;
                parse(l, c)
            })
            .unwrap();
        assert_eq!(items, vec![1]);
        assert_eq!(calls, 1);

        writeln!(f, "}}").unwrap();
        writeln!(f, "{{\"n\":3}}").unwrap();
        f.flush().unwrap();
        let mut calls2 = 0;
        let items = cache
            .read(&p, |l, c| {
                calls2 += 1;
                parse(l, c)
            })
            .unwrap();
        assert_eq!(items, vec![1, 2, 3]);
        assert_eq!(calls2, 2, "only new lines are parsed");
    }

    #[test]
    fn truncation_resets() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("log.jsonl");
        std::fs::write(&p, "1\n2\n3\n").unwrap();
        let cache: FileCache<String> = FileCache::new();
        let r = |l: &str, _: &mut String| Some(l.to_string());
        assert_eq!(cache.read(&p, r).unwrap().len(), 3);
        std::fs::write(&p, "9\n").unwrap();
        assert_eq!(cache.read(&p, r).unwrap(), vec!["9".to_string()]);
    }

    #[test]
    fn finds_files_recursively() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
        std::fs::write(dir.path().join("a/b/x.jsonl"), "").unwrap();
        std::fs::write(dir.path().join("a/y.txt"), "").unwrap();
        let files = find_files(dir.path(), ".jsonl", None, 5);
        assert_eq!(files.len(), 1);
        assert!(find_files(&dir.path().join("missing"), ".jsonl", None, 5).is_empty());
    }
}
