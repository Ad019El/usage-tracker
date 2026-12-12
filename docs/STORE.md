# Microsoft Store (MSIX)

Tracker is listed in the Microsoft Store as **QuietBuilds Usage Tracker**. The Store signs the
package, so Store installs get no SmartScreen warning and no code-signing certificate is needed.
The direct-download NSIS installer (`release.yml`) is unchanged and keeps its own updater.

| Piece | Where |
|---|---|
| Manifest template | `apps/desktop/packaging/msix/Package.appxmanifest.template` |
| Packaging script | `apps/desktop/packaging/msix/build-msix.ps1` (winapp CLI) |
| Workflow | `.github/workflows/store.yml` (manual only, `workflow_dispatch`) |
| Store-only code | `apps/desktop/src-tauri/src/store.rs`, enabled by `TRACKER_STORE=1` at build time |

Packaging follows Microsoft's winapp CLI Tauri sample
([samples/tauri-app](https://github.com/microsoft/winappCli/blob/main/samples/tauri-app/README.md),
[guide](https://github.com/microsoft/winappCli/blob/main/docs/guides/tauri.md)): a staging folder
with the exes and the manifest, `winapp manifest update-assets` for the logos, and
`winapp pack <folder> --no-sign` for an unsigned Store-upload package.

## What the Store build does differently

* **No auto-updater.** Built without `TRACKER_UPDATER`, and `TRACKER_STORE=1` also forces it off
  and leaves out the updater plugin. There is no "Check for updates" setting and no "Install
  update" tray item. The Store updates the app.
* **Start at login** uses the package's `windows.startupTask` (task `TrackerStartup`, off at
  install) instead of the autostart plugin's `HKCU\...\Run` key. The Settings toggle asks Windows
  to turn the task on or off and then shows what Windows actually did. If the user turned it off
  in Windows (Settings > Apps > Startup, or Task Manager), only they can turn it back on there,
  and Settings says so. At launch the app copies Windows' state into the setting.
* **CLI not included.** The Store rejects a second, hidden app in the package ("headless app",
  needs Microsoft's HeadlessAppBypass waiver), which an App Execution Alias for the CLI needs.
  The CLI stays a separate install: `irm https://tracker.quietbuilds.com/install.ps1 | iex`.
* **Notifications** use the package's AppUserModelID (`<PackageFamilyName>!Tracker`).
* Tracker is free and MIT licensed. The Store build is the same app as the direct download.

## 1. Get the identity values from Partner Center

[Partner Center](https://partner.microsoft.com/dashboard) > **Apps and games** > **QuietBuilds
Usage Tracker** > **Product management** > **Product identity**. Copy three values:

| Partner Center label | Looks like | GitHub variable |
|---|---|---|
| Package/Identity/Name | `12345QuietBuilds.QuietBuildsUsageTracker` | `MSIX_IDENTITY_NAME` |
| Package/Identity/Publisher | `CN=XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX` | `MSIX_PUBLISHER` |
| Package/Properties/PublisherDisplayName | `quietbuilds` (your developer account's display name) | `MSIX_PUBLISHER_DISPLAY_NAME` |

Copy them exactly (case, dots, the whole `CN=...` string). The Store rejects a package whose
identity differs by a single character.

## 2. Put them in GitHub

Repository **Settings** > **Secrets and variables** > **Actions** > **Variables** tab > **New
repository variable**, once for each of the three names above. They are not secret (they end up
in the public package), so variables are fine; secrets with the same names also work.

The workflow stops with an error if any of the three identity values are missing (unless you tick the test
option below).

## 3. Build the package

1. Make sure `version` in `apps/desktop/src-tauri/tauri.conf.json` is the version you want to
   ship. The package version is that plus `.0` (`0.2.0` → `0.2.0.0`; the Store reserves the
   last part, so it must be 0).
2. **Actions** > **Microsoft Store package** > **Run workflow**, branch `main`.
   * `version`: leave blank, or give a four-part version ending in `.0` (for example to
     resubmit a fixed package as `0.1.5.0`). Every upload must have a higher version than the
     last one published.
   * `allow_placeholders`: leave off. On, it builds even without the values above, with
     placeholder identity; that artifact is called
     `store-msix-TEST-NOT-FOR-UPLOAD`, the file ends in `_NOT-FOR-UPLOAD.msix`, and Partner
     Center will reject it. Only for checking that the build works.
3. When it finishes, download the artifact **store-msix-&lt;version&gt;** from the run's summary page.
   It holds `QuietBuildsUsageTracker_<version>_x64.msix` (unsigned) and, for reference, the
   rendered `staging/Package.appxmanifest`.

## 4. (Optional, recommended the first time) Try it before submitting

The unsigned package cannot be installed as is. To try it on a Windows PC with the
[winapp CLI](https://github.com/microsoft/winappCli) (`winget install Microsoft.winappcli --source winget`),
sign a **copy** with a throwaway certificate (keep the unsigned original for upload):

```powershell
Expand-Archive store-msix-0.2.0.0.zip store; cd store
Copy-Item QuietBuildsUsageTracker_0.2.0.0_x64.msix test.msix
winapp cert generate --manifest .\staging\Package.appxmanifest   # devcert.pfx, same publisher
winapp cert install .\devcert.pfx                        # once, as administrator
winapp sign .\test.msix .\devcert.pfx
Add-AppxPackage .\test.msix
```

Uninstall it (Start > right-click > Uninstall) before installing the Store version, and remove
the test certificate from *Local Machine > Trusted People* (`certlm.msc`) afterwards.

## 5. Submit in Partner Center

QuietBuilds Usage Tracker > **Start your submission** (or **Update** for a new version):

1. **Pricing and availability**: price **Free**. There is nothing to buy anywhere. Markets as
   you like.
2. **Properties**: category *Developer tools*. Privacy policy URL:
   `https://tracker.quietbuilds.com/privacy.html` (required: the app talks to the AI providers
   when the user turns live refresh on). Support contact as on the site.
   Go through the product declarations; the app is useful only alongside the AI coding tools it
   reads, but does not need any of them to install or start.
3. **Age ratings**: fill in the questionnaire (no user-generated content, no chat, no data
   collection).
4. **Packages**: drag in `QuietBuildsUsageTracker_<version>_x64.msix`. Device family: Desktop.
   Partner Center validates the identity here; a mismatch is reported immediately.
5. **Store listings** (English): description that states plainly *"Free and open source
   (MIT). No account, no subscription."*, at least one screenshot (no people or faces, per
   BRAND.md), the 300×300 Store logo (render `icons/source.png`).
6. **Submission options** > **Restricted capabilities**: the package declares `runFullTrust`.
   Explain: *"Desktop tray app built with Tauri. Runs as a full-trust desktop app to read the
   usage logs that AI coding tools (Claude Code, Codex, Cursor, VS Code extensions) keep under
   the user's profile and in WSL distributions, and to show a tray icon and a global shortcut."*
7. **Submit to the Store**. Certification usually takes up to a few business days.

Later versions: bump the version, run the workflow, **Update** the submission, replace the
package, submit.

## 6. Test on a real install

The packaging was built and checked on Linux only (manifest rendered and parsed, Windows
type-check). These need a real install (test-signed as in step 4, or the Store build once
published):

* **Start menu** shows "QuietBuilds Usage Tracker" with the gauge logo; tiles and taskbar icon
  look right on light and dark themes.
* **Tray icon** appears, left-click flyout and right-click menu work; no "Install update" item.
* **Global shortcut** Ctrl+Shift+U opens the readout.
* **Notifications** appear (Settings > Alerts > Notifications, cross a threshold) and are
  attributed to QuietBuilds Usage Tracker, not PowerShell.
* **Start at login**: toggle on → listed and enabled in Settings > Apps > Startup; sign out and
  in → the app starts (in the tray only). Turn it off there → reopen Tracker Settings: the
  toggle is off with the explanation; turning it on does not override the user.
* **Reading other tools' files** (the app is full-trust, so this should work; packaged apps get
  a merged view of AppData): Claude Code `%USERPROFILE%\.claude`, Codex `.codex`, Cursor and
  VS Code under `%APPDATA%\Cursor` / `%APPDATA%\Code`, Crush `%LOCALAPPDATA%\crush`, Goose
  `%APPDATA%\Block\goose`.
* **WSL**: distros found (`wsl.exe -l` runs from the package) and their files read through
  `\\wsl.localhost\<distro>`.
* **Own data** stays in `%USERPROFILE%\.tracker` (not under AppData, so not virtualised), shared
  with the direct-download app and the CLI. Check Settings > Write status.json path.
* **WebView data** (the UI's cache) goes under AppData and is redirected into the package's
  private folder; it is removed on uninstall. Harmless, but check the UI loads.
* **CLI** (installed separately with install.ps1): `tracker status --line` reads the same
  `%USERPROFILE%\.tracker` as the Store app.
  If the direct-download CLI is also on PATH, whichever comes first in PATH wins.
* **Free**: no account and nothing to activate; Settings has no Licence section.
* **Uninstall** removes the app and startup entry; `%USERPROFILE%\.tracker` stays.

## Store policy notes (check before submitting)

Not legal advice; the policies change, so read the current
[Microsoft Store Policies](https://learn.microsoft.com/windows/apps/publish/store-policies).

* **No self-updating.** The Store build contains no updater (policy: updates come through the
  Store).
* **Start at login** is off until the user turns it on.
* **Privacy policy** must cover the optional live refreshes. `site/privacy.html` says the app
  sends nothing about the user; reread it for anything Store-specific.
* **runFullTrust** is a restricted capability; the justification above is usually accepted for
  desktop apps but may be queried.

## Open questions

1. The three identity values (step 1). Nothing is hard-coded until you set them.
3. Arm64: the package is x64 only (runs emulated on Arm64 Windows). An Arm64 slice would need an
   `aarch64-pc-windows-msvc` build and `winapp pack <x64> <arm64>` for an `.msixbundle`.
4. Minimum Windows: the manifest keeps the sample's `MinVersion` 10.0.18362.0 (Windows 10 1903).
   WebView2 is built into Windows 11 and current Windows 10; a very old Windows 10 without it
   would show a blank window. Raise `MinVersion` if that matters.
5. Store logo for the listing (300×300) and screenshots are uploaded by hand in Partner Center;
   the package's own logos are generated from `icons/source.png` at build time.
6. Should the direct-download site point Windows users to the Store once it is live?
