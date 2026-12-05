# Status

## After the MVP (2026-11-28)

### Verified

| Area | Windows | Linux | Evidence |
|---|---|---|---|
| Core library: 9 providers, WSL discovery, multi-account, merge/dedupe, projections, alerts, cache-reuse warning, per-project usage | CI (windows-latest) green | CI (ubuntu-latest) green, 104 tests | `cargo test`, fixtures for every parser |
| CLI on real data | **Native Windows run**: found the Windows profile and the running WSL distro by itself; the same Claude account on both sides showed as one account with Windows 125.1M + WSL 222.1M = 347.2M combined; Copilot, Gemini CLI and OpenCode detected | Real data in WSL, about 0.2 s per scan | manual run of the CI-built `tracker.exe` and the local build |
| Live refresh (Claude Code) | n/a | Returned current 5-hour 44% / weekly 74% and a burn-rate warning ("limit in 1h 29m") | manual run |
| Packaged desktop app runs | | CI-built AppImage launched under WSLg: ran its refresh loop with no crash and wrote `status.json`, history; found Claude Code, Gemini CLI and OpenCode | manual run (tray itself not visible in WSLg) |
| Installed desktop app on real Windows 11 | CI-built NSIS installer installed silently per-user; the app started, created its panel window (6 WebView2 processes), scanned Windows and WSL by itself and wrote `status.json` with the Claude account merged across Windows and WSL Ubuntu, plus Codex, Copilot, Gemini CLI and OpenCode; then uninstalled cleanly (no autostart entry left) | | manual run (session was locked, so the tray icon could not be screenshotted) |
| Desktop app build + installers | CI: NSIS `Tracker_0.1.0_x64-setup.exe` | CI: `.deb` and AppImage (ubuntu-22.04) | "Desktop app" workflow run 46098647328 |
| App UI (panel, settings, light/dark) | Rendered with real data in headless Edge | same UI | screenshots |
| Landing page | Rendered dark and light | n/a | screenshots |

### Not yet verified

1. **Seeing the tray icon itself.** The installed app runs on Windows, but the tray icon, the
   flyout position, the toast and Ctrl+Shift+U could not be observed (locked session during
   the test; WSLg has no tray). Run the checklist in `DECISIONS.md` once on an unlocked Windows
   desktop and on a Linux desktop (GNOME with AppIndicator, KDE, XFCE).
2. Live refresh for Codex, Cursor, Copilot, Gemini, z.ai and Kimi against real accounts. The
   parsers are fixture-tested against the documented or observed response shapes.

### Owner to-dos

* **Hosting (Coolify) and domains:** serve `site/`. Wire `/download/*` to the release assets and
  `/updates/...` to the updater JSON.
* **Release signing:** `npx tauri signer generate` and the secrets in `PACKAGING.md`. Windows
  code signing is a later step.

### Known limits

* Claude Code refreshes its own cached limit reading only occasionally. With live refresh off,
  Claude limits can be days old; the app says so.
* Copilot, Cursor, z.ai and Kimi need live refresh (no usage on disk). Their endpoints are
  undocumented or vendor-specific and may change; failures fall back to a note in the readout.
* Gemini CLI quota is only served to Workspace / Code Assist accounts since 2026; personal
  accounts get tokens and cost only.
* Wayland: no global shortcut (use `tracker-desktop --toggle`). Stock GNOME needs the AppIndicator
  extension for any tray icon.
* Tracker is free and MIT licensed; there is no account, licence or server.
