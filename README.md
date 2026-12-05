# Tracker

[![CI](https://github.com/getquietbuilds/usage-tracker/actions/workflows/ci.yml/badge.svg)](https://github.com/getquietbuilds/usage-tracker/actions/workflows/ci.yml)
[![Desktop app](https://github.com/getquietbuilds/usage-tracker/actions/workflows/desktop.yml/badge.svg)](https://github.com/getquietbuilds/usage-tracker/actions/workflows/desktop.yml)
[![Rust](https://img.shields.io/badge/built%20with-Rust-black.svg?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![MIT](https://img.shields.io/badge/licence-MIT-black.svg)](LICENSE)
[![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20WSL-black.svg)](#install)

**Claude Code, Codex and Cursor limits, side by side in your tray — Windows, WSL and Linux.**

Tracker reads the usage files your AI coding tools already write, so you can see how much of each
limit you have used, when it resets, and whether you will make it to the reset. It warns you before
you hit the wall instead of after.

**Built in Rust, on Tauri.** No Electron, no bundled browser, no Node at runtime — the app uses the
WebView your OS already ships. That is why the Windows installer is **3.5 MB**, the `.deb` is
**5 MB**, and the CLI is a single **4 MB** binary that does nothing but read files and print a
number. The core is a plain synchronous Rust library with unit tests for every parser, the tray
icon is drawn in Rust, and there is no async runtime in the dependency graph.

<p align="center"><img src="assets/logo.png" alt="Tracker" width="104"></p>

## What it shows

- **5-hour session, weekly, and per-model weekly** limits for Claude Code, Codex and Cursor, with
  several accounts each, side by side.
- **Pace and projection** — how fast you are burning, and the percent you will be at when the window
  resets.
- **Windows + WSL together.** Every running WSL distro is read as well: usage is shown per
  environment *and* as one correct combined total, because it is one subscription.
- **7-day token and cost breakdown** per tool, model and project.
- **Agent-readable.** `~/.tracker/status.json` and `tracker status --json` for hooks, prompts, tmux
  status lines and Waybar.
- **Local and private.** It reads files already on your machine. No account, no telemetry. Network
  is used only for optional update checks and an optional live refresh.

Tray on **Windows 10/11**, **GNOME (AppIndicator)**, **KDE** and **XFCE**. A Waybar module is in
`contrib/`.

## Install

| Platform | |
|---|---|
| Windows 10/11 | [Tracker-x.y.z-x64.msi](https://tracker.quietbuilds.com/download/windows) |
| WSL | install the Windows app; WSL distros are picked up automatically |
| Debian / Ubuntu | `.deb` from [Releases](https://github.com/getquietbuilds/usage-tracker/releases) |
| Fedora | `.rpm` from [Releases](https://github.com/getquietbuilds/usage-tracker/releases) |
| Any Linux | `.AppImage` from [Releases](https://github.com/getquietbuilds/usage-tracker/releases) |
| CLI only | `cargo install --path crates/cli` |

Windows and WSL from a shell:

```powershell
irm https://tracker.quietbuilds.com/install.ps1 | iex
```

## Free

Tracker is free and MIT licensed, whole client. No account, nothing to activate.
There is nothing to buy — if a hosted team version ever exists it will be a separate product, and it
will not take anything away from this one.

## Status for agents

```json
$ tracker status --json
{
  "tool": "claude",
  "session": { "used_percent": 62.0, "resets_at": "2026-12-05T18:00:00Z" },
  "weekly":  { "used_percent": 41.0, "resets_at": "2026-12-09T00:00:00Z" }
}
```

`~/.tracker/status.json` is rewritten on the same cadence for anything that cannot run the CLI.
See [`docs/STATUS_JSON.md`](docs/STATUS_JSON.md).

## Privacy

Tracker reads local files written by Claude Code, Codex and Cursor. It never sends usage anywhere.
See [`site/privacy.html`](site/privacy.html).

## Build from source

Rust stable and Node 20+.

```bash
cargo test --workspace                 # core, cli
npm --prefix apps/desktop/ui ci
npm --prefix apps/desktop/ui run build
cargo run -p tracker-desktop
```

Windows builds need the MSVC build tools; see [`docs/PACKAGING.md`](docs/PACKAGING.md) for the full
matrix, and `scripts/xcheck-windows.sh` to type-check the Windows target from Linux or WSL.

## Contributing

Issues and PRs are welcome — especially **provider support** and **Windows/WSL edge cases**, which
are the hardest to cover from one machine. Start with [CONTRIBUTING.md](CONTRIBUTING.md); it has the
setup, the style rules and how to add a provider. `docs/PROVIDERS.md` has the details.

By taking part you agree to the [Code of Conduct](CODE_OF_CONDUCT.md). Security reports go to
support@quietbuilds.com, not a public issue — see [SECURITY.md](SECURITY.md).

## Licence

MIT. See [LICENSE](LICENSE).
