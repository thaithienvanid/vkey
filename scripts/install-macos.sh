#!/bin/sh
# Installs vkey's input source into ~/Library/Input Methods and enables it,
# without opening the vkey app. For developers and scripted setups.
#   scripts/install-macos.sh                 # from target/macos/vkey.app
#   scripts/install-macos.sh path/to/vkey.app
set -eu

APP=${1:-"$(dirname "$0")/../target/macos/vkey.app"}
SRC="$APP"
# The vkey app carries the input source zipped; unzip it to a temporary folder.
if [ -f "$APP/Contents/Resources/InputMethod.zip" ]; then
  TMP=$(mktemp -d)
  trap 'rm -rf "$TMP"' EXIT
  ditto -x -k "$APP/Contents/Resources/InputMethod.zip" "$TMP"
  SRC="$TMP/vkey.app"
fi
if [ ! -x "$SRC/Contents/MacOS/vkey" ]; then
  echo "No vkey input source at $APP. Build it with scripts/bundle-macos.sh or pass its path." >&2
  exit 1
fi

DEST="$HOME/Library/Input Methods"
mkdir -p "$DEST"
# Stop a running copy; macOS starts the new one on the next key press.
pkill -x vkey 2>/dev/null || true
rm -rf "$DEST/vkey.app"
ditto "$SRC" "$DEST/vkey.app"
# A downloaded build is quarantined; input sources cannot ask the user to approve it.
xattr -dr com.apple.quarantine "$DEST/vkey.app" 2>/dev/null || true

if "$DEST/vkey.app/Contents/MacOS/vkey" --register; then
  echo "Done. Choose “vkey – Vietnamese” from the input menu in the menu bar."
else
  echo "Installed. If vkey is not in the input menu yet, log out and back in, then add it in"
  echo "System Settings → Keyboard → Input Sources → Edit… → + → search “vkey”."
fi
