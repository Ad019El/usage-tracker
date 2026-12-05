# Packaging and releases

## Outputs

| OS | Artifacts | Built by |
|---|---|---|
| Windows x64 | NSIS `.exe` (per-user install), `.msi` | `windows-latest` |
| Linux x64 | `.deb` (depends on `libayatana-appindicator3-1`), `.AppImage` | `ubuntu-22.04` (older glibc = wider compatibility) |
| Both | `tracker` CLI binary | release workflow attaches `tracker-windows-x64.exe`, `tracker-linux-x64` |
| Windows x64 (Store) | unsigned `.msix` (app + CLI as `tracker.exe` alias), signed by the Store | `store.yml`, manual; see [STORE.md](STORE.md) |

ARM64 Windows and Linux are later: add `aarch64-pc-windows-msvc` / an ARM runner to the matrix.

## Local builds

Windows: Rust (MSVC toolchain), Visual Studio Build Tools ("Desktop development with C++"),
WebView2 (preinstalled on Windows 10/11), Node 20+.

Linux (Ubuntu/Debian):

```sh
sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libdbus-1-dev build-essential pkg-config
```

Fedora: `webkit2gtk4.1-devel libappindicator-gtk3-devel librsvg2-devel libxdo-devel dbus-devel`.
Arch: `webkit2gtk-4.1 libappindicator-gtk3 librsvg xdotool dbus base-devel`.

```sh
cd apps/desktop
npm ci
npx tauri build                      # all bundles for this OS
npx tauri build --bundles appimage   # one format
```

Outputs land in `target/release/bundle/` at the repo root.

## Release (CI)

1. Bump the version in `Cargo.toml` (`workspace.package.version`), `apps/desktop/package.json`
   and `apps/desktop/src-tauri/tauri.conf.json`.
2. Tag `vX.Y.Z` and push. `.github/workflows/release.yml` builds on both OSes with the updater
   enabled and signed, and creates a **draft** GitHub release with installers, `.sig` files,
   `latest.json` and the CLI binaries.
3. Copy `latest.json` and the artifacts to `https://tracker.quietbuilds.com/updates/` (or point the
   updater endpoint at GitHub releases), then publish the release and update the site's download
   links.

Repository secrets: see `.env.example`.

## Updater signing (required)

```sh
npx tauri signer generate -w ~/.tauri/tracker.key   # keep the private key out of the repo
```

* `TAURI_SIGNING_PRIVATE_KEY` (+ `_PASSWORD`) secret: private key content.
* `TAURI_UPDATER_PUBKEY` secret: the public key; the release workflow injects it into
  `plugins.updater.pubkey` with `--config`.
* Endpoint (in `tauri.conf.json`):
  `https://tracker.quietbuilds.com/updates/{{target}}-{{arch}}/{{current_version}}.json`, returning
  the Tauri static/dynamic update JSON (`version`, `notes`, `pub_date`, `platforms.<target>.{url,signature}`),
  or `204` when there is no update.

Losing the private key means existing installs can no longer be updated; back it up offline.

## Windows code signing (later step)

Unsigned installers trigger SmartScreen ("Windows protected your PC") until reputation builds.
The Microsoft Store package avoids this without a certificate (the Store signs it; see
[STORE.md](STORE.md)). For the direct-download installer, the plan:

1. Get a certificate: **Azure Trusted Signing** (cheapest, no hardware token; needs a verified
   organisation or individual identity) or an OV/EV code-signing cert from a CA (EV clears
   SmartScreen immediately; OV builds reputation over time).
2. Configure `bundle.windows.signCommand` in `tauri.conf.json`, e.g. for Trusted Signing:
   `"signCommand": "trusted-signing-cli -e <endpoint> -a <account> -c <profile> %1"`,
   or for a PFX: `bundle.windows.certificateThumbprint` + `digestAlgorithm: "sha256"` +
   `timestampUrl: "http://timestamp.digicert.com"`.
3. Add the credentials as CI secrets (`AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET`, `AZURE_TENANT_ID`, …).
   Both the NSIS/MSI installer and the app `.exe` get signed.

## Linux notes

* GNOME needs the **AppIndicator and KStatusNotifierItem Support** extension (enabled by default
  on Ubuntu; Fedora: `gnome-shell-extension-appindicator`). Without it there is no tray on GNOME;
  the CLI and Waybar module still work.
* AppImage on Ubuntu 22.04+ needs `libfuse2` to run (`sudo apt install libfuse2`).
* Autostart writes `~/.config/autostart/tracker-desktop.desktop`.
* Flatpak / AUR: later. An AUR `-bin` package can wrap the AppImage or `.deb`.
