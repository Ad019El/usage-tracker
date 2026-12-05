# Contributing to Tracker

Thanks for wanting to help. Tracker is a small, local-first tool, and the most useful
contributions are the boring ones: a provider that reads a new tool's logs, a Windows or WSL edge
case, a bug with a clear reproduction.

## What is most wanted

1. **New providers.** A tool that writes usage to disk and is not listed in `docs/PROVIDERS.md`.
2. **Windows + WSL reports.** The combination is the hardest to test and the least covered by other
   tools. A screenshot and the output of `tracker sources` on a failing machine is gold.
3. **Bug fixes with a fixture.** A redacted log that reproduces the bug becomes a test.
4. **Translations of the site** are welcome too, but open an issue first.

Not wanted: telemetry, accounts, cloud calls, a new UI framework, or anything that reads prompt or
code content.

## Set up

Prerequisites: Rust stable (`rustup`), Node 20+, and the Tauri system dependencies for your OS.

```bash
git clone https://github.com/getquietbuilds/usage-tracker
cd usage-tracker

cargo test --workspace            # core + CLI
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check

npm --prefix apps/desktop/ui ci
npm --prefix apps/desktop/ui run build
cargo run -p tracker-desktop      # needs the Tauri system libraries
```

Windows needs the MSVC build tools; on Debian/Ubuntu the desktop app needs
`libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf`. Details in
`docs/PACKAGING.md`. You do not need the desktop app to work on the core or the CLI — CI checks
those on every pull request.

## Adding a provider

Read `docs/PROVIDERS.md` first. In short:

1. Add a `Provider` implementation under `crates/core/src/provider/`.
2. Add a redacted fixture under `crates/core/tests/fixtures/<tool>/` and a test that asserts the
   parsed numbers. **Never commit real logs, tokens or account ids.**
3. Register it in `provider::registry()` and list it in `docs/PROVIDERS.md`.
4. Make sure `cargo test --workspace` and `cargo clippy -- -D warnings` pass.

If a tool only exposes usage over the network, put it behind `live` and document the endpoint.

## Style

- `cargo fmt` and `cargo clippy -- -D warnings` are not suggestions.
- Comments explain *why*, not *what*. A decision that is not obvious belongs in
  `docs/DECISIONS.md` as a new `D<n>` entry.
- No new dependency without a reason in the pull request. The core has no async runtime and we
  would like to keep it that way.
- Never log tokens, prompts, code or full paths from a user's machine.

## Pull requests

- One thing per pull request. Small diffs get reviewed in hours; large ones sit.
- Say what you changed and how you tested it. "Tested on Windows 11 + two WSL distros" is perfect.
- Link the issue it fixes (`Fixes #12`).
- CI must be green: tests, clippy, rustfmt, and the UI type-check. A maintainer reviews after that.
- Draft pull requests are welcome if you want early feedback.

## Commit messages

Imperative mood, one line under 72 characters, a scope when it helps:

```
provider: read Qwen Code usage
wsl: skip distros that are not running
```

## Licence

By contributing you agree that your contribution is licensed under the MIT licence of the project.
There is no CLA and no copyright assignment.
