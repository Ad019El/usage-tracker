## What this changes

<!-- One or two sentences. Link the issue it fixes: Fixes #123 -->

## How it was tested

<!--
Examples that help:
- cargo test --workspace on Windows 11 with two WSL distros
- added fixture crates/core/tests/fixtures/<tool>/ and a test that asserts the numbers
- ran the desktop app, tray shows the new readout
-->

## Checklist

- [ ] `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings` pass
- [ ] `cargo test --workspace` passes
- [ ] No tokens, prompts, code or real account data in fixtures or logs
- [ ] `docs/` updated if behaviour or a provider changed
