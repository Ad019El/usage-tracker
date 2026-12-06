# Tracker

[![CI](https://github.com/Ad019El/usage-tracker/actions/workflows/ci.yml/badge.svg)](https://github.com/Ad019El/usage-tracker/actions/workflows/ci.yml)
[![Desktop app](https://github.com/Ad019El/usage-tracker/actions/workflows/desktop.yml/badge.svg)](https://github.com/Ad019El/usage-tracker/actions/workflows/desktop.yml)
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
- **Pace and projection** — how fast you are burning, the percent you will be at when the window
  resets, and a tick on each bar where an even pace would be by now.
- **Windows + WSL together.** Every running WSL distro is read as well: usage is shown per
  environment *and* as one correct combined total, because it is one subscription.
- **What needs you first.** Used up, running out, burning fast and "use it or lose it" at the top,
  with an All clear line when there is nothing to do. A weekly limit that resets within 24 hours
  with more than half left gets a nudge before it goes to waste.
- **Balances as well as limits.** Credit balances and spend for key-based plans (OpenRouter
  management keys, z.ai, Kimi Code), not just percentages.
- **Plan value.** Set what a plan costs per month and see whether the last 7 days of usage were
  worth it, as a multiple of the weekly price.
- **7-day token and cost breakdown** per tool, model and project.
- **Share a card.** Copy any account as a PNG for a chat or an issue, without your email in it.
- **Privacy mode.** The tray shows the logo instead of a number and account emails disappear, for
  screen sharing.
- **Agent-readable.** `~/.tracker/status.json` and `tracker status --json` for hooks, prompts, tmux
  status lines and Waybar.
- **A spending guard for Claude Code.** `tracker guard install` warns and then blocks tool calls at
  a dollar or percentage cap, so a loop cannot burn the week in an afternoon.
- **Local and private.** It reads files already on your machine. No account, no telemetry. Network
  is used only for optional update checks and an optional live refresh.

Tray on **Windows 10/11**, **GNOME (AppIndicator)**, **KDE** and **XFCE**. A Waybar module is in
`contrib/`.

## Install

| Platform | |
|---|---|
| Windows 10/11 | [Tracker-x.y.z-x64.msi](https://tracker.quietbuilds.com/download/windows) |
| WSL | install the Windows app; WSL distros are picked up automatically |
| Debian / Ubuntu | `.deb` from [Releases](https://github.com/Ad019El/usage-tracker/releases) |
| Fedora | `.rpm` from [Releases](https://github.com/Ad019El/usage-tracker/releases) |
| Any Linux | `.AppImage` from [Releases](https://github.com/Ad019El/usage-tracker/releases) |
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

## Guard: stop a runaway session

Claude Code can spend a week's limit in one loop. The guard is a `PreToolUse` hook that checks the
same numbers the tray shows before each tool call:

```bash
tracker guard install     # adds the hook to ~/.claude/settings.json, with a backup
tracker guard status      # installed? what are the caps?
tracker guard check       # what the hook runs: exit 0 allow, 2 block
tracker guard uninstall
```

Defaults: warn at $5 of the last 5 hours, block at $15, and block at 95% of the 5-hour or weekly
limit. Change them under `"guard"` in `~/.tracker/config.json`. The hook trusts `status.json` only
while it is under 10 minutes old, so keep the app or `tracker watch` running.

Run `install` from a `tracker` you keep (the `.deb`/MSI install, or `cargo install --path
crates/cli`); an AppImage runs from a temporary mount path that changes on every update.

The status line is one command:

```bash
tracker statusline install    # statusLine -> tracker status --line --cached
```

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
