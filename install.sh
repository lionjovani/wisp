#!/bin/sh
# Installs (or updates) Wisp:
#   curl -fsSL https://raw.githubusercontent.com/lionjovani/wisp/main/install.sh | sh
set -eu

URL="https://github.com/lionjovani/wisp/releases/latest/download/Wisp.zip"

if [ "$(uname -s)" != "Darwin" ]; then
  echo "Wisp is a macOS app." >&2
  exit 1
fi

DEST="/Applications"
[ -w "$DEST" ] || DEST="$HOME/Applications"
mkdir -p "$DEST"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

echo "Downloading Wisp…"
curl -fsSL "$URL" -o "$TMP/Wisp.zip"
ditto -x -k "$TMP/Wisp.zip" "$TMP"

# Quit a running copy before replacing it.
if pgrep -f "/Wisp.app/Contents/MacOS/" >/dev/null 2>&1; then
  osascript -e 'tell application "Wisp" to quit' >/dev/null 2>&1 || true
  sleep 1
  pkill -f "/Wisp.app/Contents/MacOS/" 2>/dev/null || true
fi

rm -rf "$DEST/Wisp.app"
mv "$TMP/Wisp.app" "$DEST/Wisp.app"
xattr -dr com.apple.quarantine "$DEST/Wisp.app" 2>/dev/null || true

open "$DEST/Wisp.app"
echo "Installed $DEST/Wisp.app. Press ⌥Space to open it."
