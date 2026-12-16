#!/bin/sh
# Builds vkey for Apple silicon:
#   target/macos/vkey.app        the vkey app (settings + onboarding), with the
#                                input source zipped in Resources/InputMethod.zip
#   target/macos/vkey-macos.dmg  drag-to-Applications disk image
#   target/macos/vkey-macos.zip  the same app, zipped
# Needs Rust with the aarch64-apple-darwin and wasm32-unknown-unknown targets, and trunk.
set -eu

cd "$(dirname "$0")/.."
TARGET=aarch64-apple-darwin
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
OUT=target/macos
IME="$OUT/ime/vkey.app"
APP="$OUT/vkey.app"
RES=platforms/macos-imk/resources
export MACOSX_DEPLOYMENT_TARGET=13.0
# Every build gets its own version, so opening a new build always replaces
# the installed input source (see vkey_config::BUILD_VERSION).
BUILD=$(git rev-parse --short HEAD 2>/dev/null || date +%Y%m%d%H%M%S)
export VKEY_BUILD_VERSION="$VERSION+$BUILD"

sign() {
  # Ad-hoc signature with hardened runtime. Releases will use Developer ID + notarisation.
  codesign --force --options runtime --sign - "$1"
  codesign --verify --strict --verbose=2 "$1"
}

# 1. The input source.
cargo build --release --locked --target "$TARGET" -p vkey-macos-imk
rm -rf "$IME"
mkdir -p "$IME/Contents/MacOS" "$IME/Contents/Resources/en.lproj" "$IME/Contents/Resources/vi.lproj"
cp "target/$TARGET/release/vkey" "$IME/Contents/MacOS/vkey"
sed -e "s/@VERSION@/$VERSION/g" -e "s/@BUILD_VERSION@/$VKEY_BUILD_VERSION/g" "$RES/Info.plist" > "$IME/Contents/Info.plist"
cp "$RES/InfoPlist.strings" "$IME/Contents/Resources/en.lproj/InfoPlist.strings"
cp "$RES/vi.lproj/InfoPlist.strings" "$IME/Contents/Resources/vi.lproj/InfoPlist.strings"
cp "$RES/AppIcon.icns" "$IME/Contents/Resources/AppIcon.icns"
for mode in vi en; do
  tiffutil -cathidpicheck "$RES/$mode.png" "$RES/$mode@2x.png" -out "$IME/Contents/Resources/$mode.tiff" >/dev/null
done
plutil -lint "$IME/Contents/Info.plist"
sign "$IME"

# 2. The settings app: web UI, then the Tauri binary with the UI embedded.
(cd app/ui && trunk build --release)
cargo build --release --locked --target "$TARGET" -p vkey-settings --features custom-protocol

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "target/$TARGET/release/vkey-settings" "$APP/Contents/MacOS/vkey-settings"
sed "s/@VERSION@/$VERSION/g" app/macos/Info.plist > "$APP/Contents/Info.plist"
cp "$RES/AppIcon.icns" "$APP/Contents/Resources/AppIcon.icns"
# Zipped, not as a bundle: a second, launchable copy with the same bundle ID
# would let macOS start the wrong one. The app unzips it when installing.
ditto -c -k --keepParent "$IME" "$APP/Contents/Resources/InputMethod.zip"
unzip -l "$APP/Contents/Resources/InputMethod.zip" | grep -q "vkey.app/Contents/MacOS/vkey"
plutil -lint "$APP/Contents/Info.plist"
sign "$APP"

# 3. Disk image and zip.
STAGE="$OUT/dmg"
rm -rf "$STAGE" "$OUT/vkey-macos.dmg" "$OUT/vkey-macos.zip"
mkdir -p "$STAGE"
ditto "$APP" "$STAGE/vkey.app"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "vkey $VERSION" -srcfolder "$STAGE" -ov -format UDZO "$OUT/vkey-macos.dmg" >/dev/null
(cd "$OUT" && ditto -c -k --keepParent vkey.app vkey-macos.zip)
echo "Built $APP, $OUT/vkey-macos.dmg and $OUT/vkey-macos.zip (version $VKEY_BUILD_VERSION)"
