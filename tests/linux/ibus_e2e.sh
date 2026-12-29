#!/usr/bin/env bash
# End-to-end check of vkey-ibus against a real ibus-daemon, in an isolated session.
#
#   sudo apt-get install -y ibus dbus python3-gi
#   cargo build -p vkey-linux-ibus
#   tests/linux/ibus_e2e.sh [path/to/vkey-ibus]
set -euo pipefail
source "$(dirname "$0")/lib.sh"

bin=$(realpath "${1:-${CARGO_TARGET_DIR:-$root/target}/debug/vkey-ibus}")
[[ -x $bin ]] || { echo "vkey-ibus not found at $bin (build it first)" >&2; exit 2; }

mkdir "$work/component"
sed -e "s|@VKEY_IBUS_EXEC@|$bin|" -e "s|@VKEY_VERSION@|0|" \
    "$root/platforms/linux-ibus/data/vkey.xml.in" > "$work/component/vkey.xml"

export IBUS_COMPONENT_PATH="$work/component" VKEY_E2E_BIN="$bin"
run_isolated "$root/tests/linux/ibus_e2e.py"
