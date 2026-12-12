# Decisions

Decisions taken while building v1, newest context first. Each entry says what was decided and
why, so it can be revisited deliberately rather than by accident.

---

## Day-1 spike: tray, menu, notification, autostart, shortcut, readout window

### How the spike was run

The spike is implemented as the real app shell (`apps/desktop`), not as throwaway code: every
capability below is a feature v1 ships with.

The development machine for this session was **WSL2 (Ubuntu 24.04) on Windows**, with no Rust or
MSVC toolchain on the Windows side and no WebKitGTK / sudo inside WSL. That shaped what could be
proven directly:

| Check | How | Result |
|---|---|---|
| Rust core + CLI build and test on Linux | `cargo test --workspace` in WSL | **pass** (86 tests) |
| Desktop crate compiles for **Windows** (`x86_64-pc-windows-msvc`), incl. every Tauri plugin | `scripts/xcheck-windows.sh` (`cargo check` + `clippy -D warnings`, no linking) | **pass** |
| UI type-check + production build | `npm run typecheck && npm run build` | **pass** |
| Tray icon drawing (digits, ring, colours per level, light/dark taskbar) | unit tests on the RGBA renderer (`crates/core/src/icon.rs`) | **pass** |
| Desktop crate compiles + links on **Linux** | needs `libwebkit2gtk-4.1-dev` (no sudo here) | **CI** (`ubuntu-latest`) |
| Full Windows build + installers, Linux `.deb` / AppImage | CI `bundle` job uploads installers as artifacts | **CI** |
| Installed app on real Windows 11 (CI installer) | silent per-user install, launch, process + WebView2 + status.json checks, uninstall | **pass** (tray icon not observable: session locked) |
| Runtime behaviour (does the icon appear, does the toast show) | needs an unlocked desktop session | **manual**, checklist below |

WSLg was considered for the Linux runtime check and rejected: WSLg has no StatusNotifierItem
host and no notification daemon, so a tray icon cannot appear there at all. A real GNOME / KDE /
XFCE session (VM or bare metal) is needed; the CI artifacts make that a download-and-run.

Status: the code paths for (a)–(f) exist on both OSes and compile for Windows. **Runtime
confirmation on a real Windows desktop and a real Linux desktop is still open** and is the first
item in `docs/STATUS.md`. The table below is what the APIs guarantee plus what we chose where they
do not.

### Results and fallbacks per OS

| Capability | Windows 10/11 | Linux (GNOME + AppIndicator ext., KDE, XFCE) | Fallback |
|---|---|---|---|
| (a) Tray icon with a drawn percentage | `TrayIcon::set_icon` with a 32×32 RGBA image redrawn on every refresh. Colours follow the taskbar theme (`SystemUsesLightTheme`). | Same image via libayatana-appindicator (written to a temp PNG by Tauri). **Plus** the percentage as the indicator *label* (`set_title`), which GNOME's AppIndicator extension and KDE show next to the icon. | Stock GNOME without the AppIndicator extension shows no tray at all: we document installing it (Ubuntu ships it enabled). `tracker` CLI / Waybar module work without any tray. |
| (b) Menu + click | Left click → flyout; right click → menu (`show_menu_on_left_click(false)`). | **Menu only**: AppIndicator delivers no click events, so every readout line lives *in the menu* (provider, account, each limit with % and reset). Clicking a readout row opens the panel. | n/a, the menu is the primary UI on Linux by design. |
| (c) Notification | Toast via `notify-rust`/WinRT. No sound name → `<audio silent="true"/>`. Installed builds use the app's AppUserModelID; dev builds fall back to the PowerShell id. | freedesktop notification with the `suppress-sound` hint. | If no notification daemon is running, alerts still show in the panel (`recent_alerts`) and `status.json`. |
| (d) Autostart | `tauri-plugin-autostart`: `HKCU\…\Run` entry with `--background`. | `~/.config/autostart/tracker-desktop.desktop` with `--background`. | Toggle in Settings; off by default. |
| (e) Global shortcut Ctrl+Shift+U | `tauri-plugin-global-shortcut` (RegisterHotKey). If another app owns it, Settings says so. | Works on **X11** (XGrabKey). **Wayland: not registered** (no global key grabs for apps). | Wayland: the tray menu item, plus `tracker-desktop --toggle`, which the single-instance plugin forwards to the running app; users bind it as a custom shortcut in GNOME/KDE settings. |
| (f) Frameless always-on-top readout beside the tray | Two forms: the **flyout** (frameless, transparent, rounded, positioned from the tray icon rect inside the monitor work area, hides on blur), and an optional **mini readout** (tiny always-on-top window docked above the tray, toggled from the menu). | Not used: tray rects are not reported and always-on-top is compositor-dependent. The panel is a normal, resizable, decorated window. | Linux uses menu-first + normal panel window. |

### Manual verification checklist (run once per OS before v1.0)

Use the installers from the CI `bundle` job (or `npm run tauri build` locally).

1. Start the app. A ring icon appears; within a few seconds it shows a number.
2. Windows: left-click the icon → flyout above the icon; click elsewhere → it hides; click the
   icon twice quickly → it toggles, not flickers. Right-click → menu.
   Linux: click the icon → menu with one line per limit. GNOME/KDE: "42%" label next to icon.
3. Menu → *Mini readout beside the tray* (Windows) → small always-on-top box bottom-right.
4. Settings → Alerts → thresholds `1` → wait one refresh → a **silent** notification appears.
5. Settings → *Start at login* on → check `shell:startup`/Run key (Windows) or
   `~/.config/autostart/` (Linux) → log out/in → app starts without opening a window.
6. Press Ctrl+Shift+U (X11/Windows) → panel toggles. On Wayland: Settings shows the fallback text;
   bind `tracker-desktop --toggle` in system shortcuts and check it toggles.
7. Switch OS light/dark → panel follows; taskbar light/dark (Windows) → icon colours follow
   within 10 minutes (theme is cached).
8. Turn on *reduce motion* in the OS → meters stop animating.

Record the results (pass/fail + OS version + desktop environment) in `docs/STATUS.md`.

---

## Product and data decisions

### D1. Core first, spike runtime check deferred to CI/manual
The spike was coded first but its runtime check needs a real desktop. Rather than block, the core
crate (which every UI depends on) was built and tested in parallel. Nothing in the core depends
on spike outcomes; the tray layer is thin.

### D2. Strictly local by default; live refresh is opt-in per tool
The brief says "sends nothing anywhere except update checks". Limit percentages turned out
to be available locally for the two main tools:
* **Claude Code** caches the server's usage-limit response in `~/.claude.json`
  (`cachedUsageUtilization`, with `fetchedAtMs`).
* **Codex** writes the server's `rate_limits` snapshot into every `token_count` event of its
  session logs.

So the default build makes **no network calls** for usage. Readings are as fresh as the last time
the vendor tool talked to its server, which is exactly when usage changes. Windows whose reset time
has passed are shown as 0% / "new window" until the next reading.

**Finding from real data (resolved by D27):** on the dev machine Claude Code's
`cachedUsageUtilization` was **29 days old** although Claude Code was in daily use; it is only
refreshed occasionally (e.g. by `/usage`). Codex logs, by contrast, carry a fresh snapshot every
turn. So with everything offline, Claude limits are often stale or missing. The app now flags a
cached reading older than 6 hours ("…is 3d old; turn on live refresh"). The owner approved
turning live refresh on by default for Claude Code and Cursor (D27).

Live refresh (calling the vendor's own endpoint with the token the vendor tool stored) is a
per-tool toggle, off by default. Cursor keeps no usage on disk, so Cursor limits need it; Settings
says so. Network destinations are listed in `docs/PROVIDERS.md`. With update checks (D14)
this makes two possible destinations: vendor endpoints (opt-in) and update checks (daily, toggle).

### D3. Never refresh or write vendor credentials
Refreshing an OAuth token rotates the refresh token and can sign the user out of the vendor tool.
We only *read* tokens and treat expired ones as "run the tool once to refresh". We never write any
vendor file.

### D4. Logs are parsed for numbers only
Transcripts contain prompts, code and outputs. Parsers pre-filter lines by a marker
(`"usage"` / `"token_count"`) and deserialise into structs that only have usage fields, so serde
skips everything else. Nothing but numbers, model ids and timestamps is kept in memory, cached or
written. Fixtures include "secret" strings to keep this honest in review.

### D5. WSL: running distros only by default; `\\wsl.localhost`
`wsl.exe --list --quiet --running` (UTF-16LE output, decoded either way) → for each distro read
`/etc/passwd` via `\\wsl.localhost\<distro>` (fallback `\\wsl$`) → one environment per login user
(uid 1000–59999 with a login shell; root only if it has AI tool data). Stopped distros are skipped
by default because touching their filesystem boots the VM; opt-in via `wsl.include_stopped`.
`docker-desktop*` distros are excluded. `CLAUDE_CONFIG_DIR` / `CODEX_HOME` set *inside* a distro
cannot be seen from Windows; the default locations and `~/.claude-*` siblings are used there.

### D6. Combined totals: merge by account, union of events
* Same vendor account (same account id) on Windows and in WSL → **one account card** with an
  environment breakdown.
* **Limits** are account-wide on the vendor side, so the freshest reading from any environment
  wins. It already includes every environment's usage. Summing percentages would double count.
* **Token usage** comes from per-environment logs: the combined total is the union of all
  environments' events, de-duplicated by event id (Claude: message id + request id; Codex:
  session file + running total). This is the fix for tools that only read Windows logs.
* Accounts whose id cannot be determined are never merged (keyed by path).

### D7. Multi-account = multiple vendor config directories
Claude Code and Codex support one login per config dir (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`).
We auto-discover `~/.claude-*` (with `.credentials.json`) and `~/.codex-*` (with `auth.json`)
siblings, honour the env vars, and accept `extra_dirs` in config. Each becomes its own account
with its own limits and reset times. Included in the base price.

### D8. Account ids are hashed
`<provider>:<12 hex of sha256(provider:vendor account id)>`. Stable across environments for
de-duplication, not reversible, safe to show in `status.json`. Emails are shown locally (needed to
tell accounts apart) and can be hidden (`show_account_labels`).

### D9. Costs are "API-equivalent" estimates
Subscriptions are not billed per token. Cost uses `crates/core/data/pricing.json` (Claude prices
from Anthropic's model table, cached 2026-11-03; OpenAI prices are estimates and marked as such).
Longest model-id match wins. Unknown models are counted as `unpriced_tokens_7d`, not guessed.

### D10. Projections
Pace = used% ÷ elapsed share of the window. Burn rate = least-squares slope over the last 90
minutes of readings of the same window (needs ≥10 minutes of span), else the window average.
Projected % at reset and time-to-limit follow from the burn rate. Windows that already rolled
over show only the reset countdown (no fake pace). History (percentages + timestamps only) is
kept 8 days in `~/.tracker/history.json`.

### D11. Alerts
* Threshold alerts fire once per crossing per window; if several thresholds are crossed between
  two readings only the highest fires.
* **First sighting is silent**: being at 85% when the app is installed is not a crossing.
* Reset alert when a window that had alerted starts a new cycle (reset time moved by >15 min, or
  usage dropped by ≥30 points to <5%). Reset-time jitter of a few seconds is ignored.
* Burn-rate alert ("at this pace you hit the limit in 1h 20m") once per cycle when time-to-limit
  is within the horizon (default 90 min), before the reset, and usage ≥20%. Re-arms when the pace
  falls back below 1.5× the horizon.
* State persists in `~/.tracker/alert-state.json`, so restarts never repeat alerts.
* Sound off by default (silent toasts / `suppress-sound`).

### D12. Tray icon is drawn in Rust, not in the webview
A pure RGBA renderer in `tracker-core` (3×5 pixel digits scaled to the icon, a supersampled ring)
keeps the tray independent from the webview, is unit-tested, and works for any future tray API.
Modes: highest % number (default), ring, 5-hour only, weekly only, logo only. 100%+ shows "!" on
a full red ring.

### D13. UI: plain TypeScript + Vite, no framework
The whole UI is ~16 KB of JS. Text is inserted via text nodes only (no `innerHTML`), so account
labels and paths cannot inject markup. The webview gets only the app's own commands
(`core:default` + window dragging); no fs/shell/http plugins are exposed to it. External links are
limited to our domain and the support mailto.

### D14. Updates are checked daily but installed only on request
Tauri updater with signed artifacts. The check sends only version + target to
`tracker.quietbuilds.com`. When an update exists the tray menu shows "Install update x.y.z and
restart"; nothing installs silently. The updater is compiled in only for release builds
(`TRACKER_UPDATER=1`) so dev builds never phone home. Toggle: *Check for updates daily*.

### D16. Linux panel is a normal window; Windows panel is a flyout
Linux tray APIs give no icon position and always-on-top/skip-taskbar behave differently per
compositor. A calm, resizable, decorated window is predictable on GNOME, KDE and XFCE. Closing the
panel hides it; the app keeps running in the tray.

### D17. The CLI never writes state
`tracker status` / `waybar` / `accounts` only read (no `status.json`, no history, no alert state),
so they can't race the app. `tracker watch` is the headless writer for machines without the app.

### D18. Product name in one place
`crates/core/src/brand.rs` holds name, slug, id, domain, support email and data dir. Text that
cannot import Rust also names the product. **Renaming checklist:** `brand.rs`;
`apps/desktop/src-tauri/tauri.conf.json` (`productName`, `identifier`, updater URL);
`apps/desktop/ui/index.html` `<title>`; `site/` (title, copy, `og:` tags); `README.md`; docs; CLI
binary name in `crates/cli/Cargo.toml` (`[[bin]] name`).

### D19. Logo is the gauge
Tracker uses the gauge icon from quietbuilds.com: a Lucide-style 24-unit line icon (arc plus
needle, `stroke-width: 2`, round caps). Geometry lives in `crates/core/src/brand_art.rs` so the app
icon, web favicons and tray logo share it. Generate icons with
`cargo run -p tracker-core --example gen_icons -- apps/desktop/src-tauri/icons`, then
`npx tauri icon apps/desktop/src-tauri/icons/source.png`; web assets with
`cargo run -p tracker-core --example gen_favicons -- site`. Tray "ring" styles stay ring meters;
only the static logo (logo mode, privacy mode, no-data states) is the gauge.

### D20. Fonts are bundled from the official `geist` npm package
`apps/desktop/scripts/copy-fonts.mjs` copies the variable woff2 files and the SIL OFL licence into
the app and the site. No font CDN.

### D21. macOS is not targeted but not blocked
No macOS-specific code beyond `cfg` branches that keep compiling (paths in `Cursor::storage_dir`,
autostart `MacosLauncher`). Claude Code on macOS keeps credentials in the Keychain, which a future
macOS provider will need to read.

### D23. More tools: Copilot, Gemini CLI, Qwen Code, OpenCode, z.ai, Kimi Code
Chosen from what the open-source trackers (CodexBar, ccusage) support, limited to sources that
need no browser cookies (brief: no cookie pasting): Copilot via the editor plugins' own login
file; Gemini/Qwen via their session recordings (+ Gemini quota API); OpenCode via its message
store; z.ai and Kimi via their documented key-based usage APIs. Amp, Factory, Windsurf and
similar were skipped because their usage is only reachable with browser cookies.

### D24. Features from developer complaints
Research of Reddit/HN/forum threads (Nov 2026) showed: weekly limits drained much faster than
expected with no warning (Anthropic acknowledged it; some traced it to a broken prompt cache);
no way to see where the weekly window started; Copilot premium requests hard to find; people
juggling several Codex logins. Added: a prompt-cache-reuse readout with a warning when reuse
collapses compared with the user's own 7-day norm; usage per project (folder name only, from
the `cwd` field) to see which repo burns the limit; the window start next to every weekly reset.
We deliberately did not add automatic account rotation (vendors treat that as evading limits).

### D25. Monochrome accent
The amber accent was replaced by a monochrome one matching the gauge logo (owner feedback). Amber
remains only as the 70–90% meter band, in a cleaner golden tone in light mode.

### D27. Live refresh on by default for Claude Code and Cursor
Real-machine check: Claude Code's cached limit reading was 29 days old although Claude Code was
in daily use, so the offline-only default showed stale or empty limits. With the owner's
approval, live refresh is now on by default for Claude Code and Cursor (only the vendor's own
endpoint, with the login the vendor's tool saved; nothing goes to us). Codex stays offline by
default because its session logs carry a fresh reading every turn. Verified on the dev machine:
live refresh returned current 5-hour and weekly numbers and a correct burn-rate warning.


### D28. What needs you first, and use-it-or-lose-it
Research against OpenUsage (macOS) and the newer tray trackers showed the same gap everywhere:
a list of meters is not a decision. Added, without new data sources:

* a **Priority** block above the cards (used up, running out, burning fast, use it or lose it),
  with an **All clear** state, derived from `used_percent` and the existing projection;
* a **pace mark** on each bar at `elapsed_fraction` (the number was already computed, only shown
  as text);
* a **Use it or lose it** alert: a window of at least a day that resets within 24 hours with more
  than half left. Once per window, no sound, excluded for the 5-hour session. The rule matches
  what people actually complain about (a Max week expiring at 40% used), and is cheap because
  `window_seconds` is already on every reading.

### D29. Guard, status line, balances, plan value, share, privacy
The category moved from "show limits" to "spend and do something about it". These are additions
that need no account, no cookie and no new log parser:

* `tracker guard install` writes a Claude Code `PreToolUse` hook running `tracker guard check`.
  It exits 2 at a dollar cap on the last 5 hours or at a percentage cap, and trusts
  `status.json` only while it is under 10 minutes old. Rationale: a readout cannot stop a loop,
  and the loop is what costs a week. Caps are `warn_session_usd` 5, `stop_session_usd` 15,
  95% session, 95% weekly, all editable; `guard.enabled=false` disables it.
* `tracker statusline install` is the same one-liner for Claude Code's status line. Both edit
  `~/.claude/settings.json`, keep `settings.json.tracker-backup` once, and are idempotent.
* **Balances** are a separate `Balance` type, not a `LimitWindow`: a credit balance has no
  "used percent" and must never drive the tray, thresholds or projections. OpenRouter is the
  first provider to use it (management key for credits, any key for its spend), and it unblocks
  Amp, Copilot org billing and prepaid balances later.
* **Plan value** is a number the user types in (`plan_prices`, by provider or account id).
  `plan_value_multiple` compares 7 days of API-equivalent usage with a week of that price, and
  is labelled as an estimate; it is not a bill.
* **Share as PNG** is drawn in the webview on a canvas (no dependency, no Rust, no upload) and
  copied to the clipboard, falling back to a download where `ClipboardItem` is missing. Account
  emails are left out unless `show_account_labels`.
* **Privacy mode** strips labels in the engine (so panel, menu, tray tooltip and status.json all
  agree) and forces the tray icon to the logo. It is a manual switch, not screen-share
  detection: detection is unreliable on Windows and absent on Wayland.
