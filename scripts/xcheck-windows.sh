#!/bin/sh
# Type-check (cargo check / clippy) the whole workspace, including the Tauri app, for the
# Windows target from Linux or WSL without a Windows toolchain. Nothing is linked: the stub
# C compiler, archiver and resource compiler in scripts/xcheck only create empty outputs so
# build scripts succeed. Real Windows builds run in CI (windows-latest).
#
#   rustup target add x86_64-pc-windows-msvc
#   scripts/xcheck-windows.sh            # cargo check
#   scripts/xcheck-windows.sh clippy     # cargo clippy -D warnings
set -eu
here=$(cd "$(dirname "$0")" && pwd)
export PATH="$here/xcheck:$PATH"
export CC_x86_64_pc_windows_msvc="$here/xcheck/fake-cl"
export AR_x86_64_pc_windows_msvc="$here/xcheck/fake-lib"
cmd=${1:-check}
if [ "$cmd" = clippy ]; then
  exec cargo clippy --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings
else
  exec cargo check --workspace --all-targets --target x86_64-pc-windows-msvc
fi
