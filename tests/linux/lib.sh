# Shared by the end-to-end scripts: an isolated $work directory and a Python that has PyGObject.

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)

# python3-gi is built for the distribution's own interpreter, which may not be the default one.
python=
for candidate in "${PYTHON:-python3}" /usr/bin/python3 /usr/bin/python3.*[0-9]; do
    if "$candidate" -c 'from gi.repository import Gio' 2>/dev/null; then
        python=$candidate
        break
    fi
done
[[ -n $python ]] || { echo "python3-gi is required" >&2; exit 2; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work"/{home,config/vkey,cache,data,run}
chmod 700 "$work/run"

# Run a Python driver in a private D-Bus session with no access to the real desktop.
run_isolated() {
    env -u DISPLAY -u WAYLAND_DISPLAY -u IBUS_ADDRESS \
        HOME="$work/home" XDG_CONFIG_HOME="$work/config" XDG_CACHE_HOME="$work/cache" \
        XDG_DATA_HOME="$work/data" XDG_RUNTIME_DIR="$work/run" VKEY_E2E_DIR="$work" \
        dbus-run-session -- "$python" "$@"
}
