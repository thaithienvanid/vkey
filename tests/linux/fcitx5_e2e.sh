#!/usr/bin/env bash
# End-to-end check of the Fcitx5 addon inside a real fcitx5 process, in an isolated session.
#
#   sudo apt-get install -y fcitx5 libfcitx5core-dev extra-cmake-modules cmake dbus python3-gi
#   cargo build -p vkey-linux-fcitx5
#   tests/linux/fcitx5_e2e.sh [path/to/libvkey_fcitx5.a]
set -euo pipefail
source "$(dirname "$0")/lib.sh"

lib=$(realpath "${1:-${CARGO_TARGET_DIR:-$root/target}/debug/libvkey_fcitx5.a}")
[[ -f $lib ]] || { echo "libvkey_fcitx5.a not found at $lib (build it first)" >&2; exit 2; }

cmake -S "$root/platforms/linux-fcitx5" -B "$work/build" -DVKEY_RUST_LIB="$lib" > "$work/cmake.log" \
    || { cat "$work/cmake.log"; exit 1; }
cmake --build "$work/build"

mkdir -p "$work"/data/fcitx5/{addon,inputmethod} "$work/config/fcitx5"
cp "$work/build/vkey-addon.conf" "$work/data/fcitx5/addon/vkey.conf"
cp "$root/platforms/linux-fcitx5/data/vkey.conf" "$work/data/fcitx5/inputmethod/"
# VKey is not in the group yet: the driver adds it the way the settings app does.
cat > "$work/config/fcitx5/profile" <<'PROFILE'
[Groups/0]
Name=Default
Default Layout=us
DefaultIM=keyboard-us

[Groups/0/Items/0]
Name=keyboard-us
Layout=

[GroupOrder]
0=Default
PROFILE

mkdir "$work/bin"
printf '#!/bin/sh\ntouch "%s/settings-opened"\n' "$work" > "$work/bin/vkey-settings"
chmod +x "$work/bin/vkey-settings"
export PATH="$work/bin:$PATH"

system_addons=$(pkg-config --variable=libdir Fcitx5Core)/fcitx5
export FCITX_ADDON_DIRS="$work/build:$system_addons"
run_isolated "$root/tests/linux/fcitx5_e2e.py"
