//! Environment discovery: the native home directory, every WSL distribution (on Windows), and
//! optionally the Windows profile when running inside WSL.
//!
//! The parsing helpers are pure and unit-tested; the parts that spawn `wsl.exe` or touch
//! `\\wsl.localhost` are thin wrappers around them.

use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::model::{EnvKind, EnvOs, Environment};

/// All environments to scan, native first.
pub fn discover(cfg: &Config) -> Vec<Environment> {
    // Test/debug knob: scan only this directory as the native home.
    if let Some(h) = std::env::var_os("TRACKER_SCAN_HOME").filter(|h| !h.is_empty()) {
        return vec![native(PathBuf::from(h))];
    }
    let mut envs = Vec::new();
    if let Some(home) = dirs::home_dir() {
        envs.push(native(home));
    }
    #[cfg(windows)]
    if cfg.wsl.enabled {
        envs.extend(wsl_environments(cfg));
    }
    #[cfg(target_os = "linux")]
    if cfg.include_windows_host && running_in_wsl() {
        envs.extend(windows_host_environments(Path::new("/mnt/c/Users")));
    }
    let _ = cfg;
    envs
}

pub fn native(home: PathBuf) -> Environment {
    let (id, label, os) = if cfg!(windows) {
        ("windows", "Windows", EnvOs::Windows)
    } else if cfg!(target_os = "macos") {
        ("macos", "macOS", EnvOs::Macos)
    } else {
        ("linux", "Linux", EnvOs::Linux)
    };
    Environment {
        id: id.into(),
        label: label.into(),
        kind: EnvKind::Native,
        os,
        home,
    }
}

/// Decode the output of `wsl.exe -l -q`, which is UTF-16LE (sometimes with a BOM) on most
/// Windows builds and UTF-8 when `WSL_UTF8=1` is set.
pub fn decode_wsl_list(bytes: &[u8]) -> Vec<String> {
    let looks_utf16 = bytes.len() >= 2
        && (bytes.starts_with(&[0xFF, 0xFE])
            || bytes.iter().skip(1).step_by(2).take(8).all(|b| *b == 0));
    let text = if looks_utf16 {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    text.lines()
        .map(|l| l.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}' || c == '\0'))
        .filter(|l| !l.is_empty())
        // `wsl -l` (without -q) marks the default distro with "(Default)"; strip it defensively.
        .map(|l| l.trim_end_matches("(Default)").trim().to_string())
        .collect()
}

/// A login user found in a distro's `/etc/passwd`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasswdUser {
    pub name: String,
    pub uid: u32,
    pub home: String,
}

/// Regular login users (uid 1000-59999 with a real shell) plus root.
pub fn parse_passwd(text: &str) -> Vec<PasswdUser> {
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let f: Vec<&str> = l.split(':').collect();
            if f.len() < 7 {
                return None;
            }
            let uid: u32 = f[2].parse().ok()?;
            let shell = f[6];
            let login = !shell.ends_with("nologin") && !shell.ends_with("false");
            let regular = (1000..60000).contains(&uid) && login;
            (regular || uid == 0).then(|| PasswdUser {
                name: f[0].to_string(),
                uid,
                home: f[5].to_string(),
            })
        })
        .collect()
}

/// Build environments for one distro given its root as seen from Windows.
pub fn distro_environments(distro: &str, root: &Path, passwd: &str) -> Vec<Environment> {
    let users = parse_passwd(passwd);
    let regular: Vec<&PasswdUser> = users.iter().filter(|u| u.uid != 0).collect();
    let multi = regular.len() > 1;
    users
        .iter()
        .filter_map(|u| {
            let rel = u.home.trim_start_matches('/');
            let home = rel
                .split('/')
                .fold(root.to_path_buf(), |p, seg| p.join(seg));
            // Root only counts when it actually has AI tool data, to avoid noise.
            if u.uid == 0 && !has_any_tool_dir(&home) {
                return None;
            }
            let label = if multi || u.uid == 0 {
                format!("WSL · {distro} ({})", u.name)
            } else {
                format!("WSL · {distro}")
            };
            Some(Environment {
                id: format!("wsl:{distro}:{}", u.name),
                label,
                kind: EnvKind::Wsl {
                    distro: distro.to_string(),
                    user: u.name.clone(),
                },
                os: EnvOs::Linux,
                home,
            })
        })
        .collect()
}

fn has_any_tool_dir(home: &Path) -> bool {
    [".claude", ".codex", ".config/claude"]
        .iter()
        .any(|d| home.join(d).is_dir())
}

#[cfg(windows)]
fn wsl_environments(cfg: &Config) -> Vec<Environment> {
    let mut out = Vec::new();
    for distro in list_distros(cfg.wsl.include_stopped) {
        if cfg
            .wsl
            .exclude
            .iter()
            .any(|x| x.eq_ignore_ascii_case(&distro))
        {
            continue;
        }
        for prefix in [r"\\wsl.localhost\", r"\\wsl$\"] {
            let root = PathBuf::from(format!("{prefix}{distro}"));
            if let Ok(passwd) = std::fs::read_to_string(root.join("etc").join("passwd")) {
                out.extend(distro_environments(&distro, &root, &passwd));
                break;
            }
        }
    }
    out
}

/// Names of WSL distributions (running only unless `include_stopped`).
#[cfg(windows)]
pub fn list_distros(include_stopped: bool) -> Vec<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = std::process::Command::new("wsl.exe");
    cmd.arg("--list").arg("--quiet");
    if !include_stopped {
        cmd.arg("--running");
    }
    cmd.creation_flags(CREATE_NO_WINDOW);
    match cmd.output() {
        Ok(o) if o.status.success() => decode_wsl_list(&o.stdout),
        _ => Vec::new(),
    }
}

/// True when this Linux process runs inside WSL.
pub fn running_in_wsl() -> bool {
    std::env::var_os("WSL_DISTRO_NAME").is_some()
        || std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .map(|s| s.to_ascii_lowercase().contains("microsoft"))
            .unwrap_or(false)
}

/// Windows profiles under `/mnt/c/Users` that hold AI tool data.
pub fn windows_host_environments(users_root: &Path) -> Vec<Environment> {
    const SKIP: [&str; 5] = [
        "Public",
        "Default",
        "Default User",
        "All Users",
        "DefaultAppPool",
    ];
    let Ok(rd) = std::fs::read_dir(users_root) else {
        return Vec::new();
    };
    let mut out: Vec<Environment> = rd
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if SKIP.contains(&name.as_str()) || !has_any_tool_dir(&e.path()) {
                return None;
            }
            Some(Environment {
                id: format!("windows-host:{name}"),
                label: format!("Windows ({name})"),
                kind: EnvKind::WindowsHost { user: name },
                os: EnvOs::Windows,
                home: e.path(),
            })
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(s: &str, bom: bool) -> Vec<u8> {
        let mut v = if bom { vec![0xFF, 0xFE] } else { vec![] };
        for u in s.encode_utf16() {
            v.extend_from_slice(&u.to_le_bytes());
        }
        v
    }

    #[test]
    fn decodes_utf16_wsl_list() {
        let raw = utf16("Ubuntu-24.04\r\nDebian\r\n\r\n", false);
        assert_eq!(decode_wsl_list(&raw), vec!["Ubuntu-24.04", "Debian"]);
        let raw = utf16("Ubuntu\r\n", true);
        assert_eq!(decode_wsl_list(&raw), vec!["Ubuntu"]);
    }

    #[test]
    fn decodes_utf8_wsl_list() {
        assert_eq!(
            decode_wsl_list(b"Ubuntu (Default)\nkali-linux\n"),
            vec!["Ubuntu", "kali-linux"]
        );
        assert!(decode_wsl_list(b"").is_empty());
    }

    #[test]
    fn fixture_wsl_list_output() {
        let raw = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/wsl/list-quiet-utf16.bin"
        ))
        .unwrap();
        assert_eq!(
            decode_wsl_list(&raw),
            vec!["Ubuntu-24.04", "Debian", "docker-desktop"]
        );
    }

    #[test]
    fn passwd_users() {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/wsl/passwd"
        ))
        .unwrap();
        let users = parse_passwd(&text);
        let names: Vec<&str> = users.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(names, vec!["root", "dev", "second"]);
    }

    #[test]
    fn distro_envs_from_root() {
        let dir = tempfile::tempdir().unwrap();
        let passwd = "root:x:0:0:root:/root:/bin/bash\ndev:x:1000:1000::/home/dev:/bin/bash\n";
        let envs = distro_environments("Ubuntu", dir.path(), passwd);
        assert_eq!(envs.len(), 1, "root without tool dirs is skipped");
        assert_eq!(envs[0].id, "wsl:Ubuntu:dev");
        assert_eq!(envs[0].label, "WSL · Ubuntu");
        assert_eq!(envs[0].home, dir.path().join("home").join("dev"));

        std::fs::create_dir_all(dir.path().join("root/.claude")).unwrap();
        let envs = distro_environments("Ubuntu", dir.path(), passwd);
        assert_eq!(envs.len(), 2);
        assert_eq!(envs[0].label, "WSL · Ubuntu (root)");
    }

    #[test]
    fn windows_host_profiles() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("Public/.claude")).unwrap();
        std::fs::create_dir_all(dir.path().join("Ana/.codex")).unwrap();
        std::fs::create_dir_all(dir.path().join("Empty")).unwrap();
        let envs = windows_host_environments(dir.path());
        assert_eq!(envs.len(), 1);
        assert_eq!(envs[0].id, "windows-host:Ana");
    }
}
