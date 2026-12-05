#!/bin/sh
# Installs the Tracker command-line tool (`tracker`) for the current user on Linux (x86_64).
#   curl -fsSL https://tracker.quietbuilds.com/install.sh | sh
# Puts it in ~/.local/bin (override with TRACKER_BIN_DIR). No root needed.
# Uninstall: rm ~/.local/bin/tracker
set -eu

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64 | Linux-amd64) ;;
  *) echo "Sorry, the Tracker command is available for Linux x86_64 and Windows only." >&2; exit 1 ;;
esac

dir="${TRACKER_BIN_DIR:-$HOME/.local/bin}"
mkdir -p "$dir"
tmp="$dir/.tracker.download"
echo "Downloading the Tracker command..."
if command -v curl >/dev/null 2>&1; then
  curl -fsSL https://tracker.quietbuilds.com/download/cli-linux -o "$tmp"
else
  wget -qO "$tmp" https://tracker.quietbuilds.com/download/cli-linux
fi
chmod +x "$tmp"
mv -f "$tmp" "$dir/tracker"
echo "Installed: $dir/tracker"
"$dir/tracker" status --line || true

case ":$PATH:" in
  *":$dir:"*) echo "Done. Try: tracker status" ;;
  *)
    echo ""
    echo "Done. $dir is not on your PATH yet. Add it with:"
    echo "  echo 'export PATH=\"$dir:\$PATH\"' >> ~/.bashrc && . ~/.bashrc"
    ;;
esac
