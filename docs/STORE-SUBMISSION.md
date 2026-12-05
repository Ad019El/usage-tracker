# Microsoft Store submission: what to fill in

Partner Center → Apps and games → **QuietBuilds Usage Tracker** → **Start your submission**.
Fill the sections in this order. Text in boxes is ready to paste.

---

## 1. Pricing and availability

| Field | Choose |
|---|---|
| Markets | All markets (default) |
| Visibility | **Public audience** (or "Private audience" / hidden if you want to test first) |
| Pricing → Base price | **Free** (the app is free and MIT licensed; nothing is sold) |
| Free trial | Not applicable |
| Sale pricing | none |

---

## 2. Properties

| Field | Value |
|---|---|
| Category | **Developer tools** |
| Subcategory | leave empty |
| Privacy policy URL | `https://tracker.quietbuilds.com/privacy` |
| Website | `https://tracker.quietbuilds.com` |
| Support contact info | `support@quietbuilds.com` |
| Product declarations | leave all unchecked |
| System requirements | Minimum: **Windows 10 version 1903** or later, x64 |

---

## 3. Age ratings

Start the questionnaire (IARC). Category: **App** (not a game). Answer:

* Violence, fear, sexuality, gambling, language, drugs: **No**
* Does the app allow users to interact or exchange content: **No**
* Does the app share the user's current location: **No**
* Does the app allow purchases of digital goods: **No**
* Is it a web browser or search engine: **No**

Expected result: suitable for everyone (3+).

---

## 4. Packages

Drag in the `.msix` from the "Microsoft Store package" workflow artifact
(e.g. `QuietBuildsUsageTracker_0.2.0.0_x64.msix`). Device family: **Desktop** only.
Partner Center validates it (a minute or two). A warning that `runFullTrust` needs approval is
expected; the justification goes in section 6. (An error about a "headless app" means an old
package with the command-line alias: delete it and upload a package built after that fix.)

---

## 5. Store listings → English (United States)

**Description**
```
Know how much of your AI coding limits you've used, before you hit them.

QuietBuilds Usage Tracker sits in your Windows tray and shows your 5-hour, weekly and monthly usage limits for AI coding tools, with reset times, pace and a warning before you run out. It reads the files your tools already keep on your computer, including every running WSL distro, so usage inside WSL counts too.

Supported tools: Claude Code, Codex, Cursor, GitHub Copilot, Gemini CLI, Qwen Code, OpenCode, z.ai GLM Coding Plan, Kimi Code, Cline, Roo Code, Kilo Code, Continue, Crush and Goose.

• Every account and limit in one readout, with reset times and pace
• Windows and WSL combined, each distro on its own line
• Alerts at 70% and 90%, before a burst would hit the limit, and when a limit resets (silent by default)
• Customizable tray icons: follow one tool or all, show % used, % left, time until reset or today's cost
• Usage by project and a warning when prompt caching stops working
• A status.json file for your own scripts and agents, and an optional `tracker` command (free download on our website)

Private by design: Tracker reads only usage numbers, never your code or conversations. No account, no telemetry.

Free and open source (MIT). Every feature, every tool, no account, no subscription.
```

**What's new in this version**
```
First Microsoft Store release. Customizable tray icons, 15 supported tools, and free and open source for everyone.
```

**Product features** (one per line, up to 20)
```
5-hour, weekly and monthly limits with reset times
Pace and "limit in" warnings before you run out
Windows and WSL usage combined
15 AI coding tools supported
Customizable tray icons, up to three
Silent alerts at 70% and 90%
Usage and cost by project
status.json and an optional command-line tool for scripts
Reads local files only; no account, no telemetry
Free and open source (MIT)
```

**Screenshots** (required, at least 1; PNG, 1366×768 or larger)
Take these on your PC with the app open (Win+Shift+S):
1. The panel with your tools and limits
2. Settings → Display with the tray icon editor
3. The tray with one or more icons and the tooltip
4. The tray menu (right-click the icon)

**Store logos**: optional; the package already includes them. Skip.

**Short description** (if asked)
```
Your AI coding usage limits, in the tray. Claude Code, Codex, Cursor, Copilot and more.
```

**Search terms** (up to 7)
```
Claude Code
Codex
Cursor
usage limit
AI coding
WSL
tray
```

**Copyright and trademark info**
```
© 2026 quietbuilds
```

**Additional license terms**
```
Free and open source under the MIT licence. Source: https://github.com/getquietbuilds/usage-tracker. Terms: https://tracker.quietbuilds.com/terms
```

**Applicable license**: Standard application license terms.

---

## 6. Submission options

**Publishing hold options**: "Publish this submission as soon as it passes certification"
(or "Manually publish" if you want to decide the moment).

**Notes for certification**
```
Tracker is a tray app that reads usage-limit data that AI coding tools (Claude Code, Codex, Cursor, etc.) already store in the user's profile, and shows it in the tray. Without any of those tools installed it shows "no sign-in found", which is expected.

Free: the app is free and open source (MIT), with no account and nothing to buy. Nothing is collected.

To test: launch "QuietBuilds Usage Tracker" from Start; a ring icon appears in the tray. Left-click it to open the panel, right-click for the menu. Settings is in the menu.
```

**Restricted capabilities → runFullTrust justification**
```
Tracker is a desktop tray app (Tauri/Win32). It needs full trust to read usage files that other developer tools keep in the user's profile (%USERPROFILE%\.claude, %USERPROFILE%\.codex, %APPDATA%\Cursor, VS Code extension storage) and in the user's WSL distributions (\\wsl.localhost), to run wsl.exe to list running distributions, and to show a tray icon with notifications. It only reads; it never modifies other applications' files.
```

---

## After you press "Submit to the Store"

Certification usually takes 1–3 business days. You'll get an email if anything needs changing.
For later versions: run the "Microsoft Store package" workflow, then in Partner Center
**Update** the submission and upload only the new package (the rest is kept).
