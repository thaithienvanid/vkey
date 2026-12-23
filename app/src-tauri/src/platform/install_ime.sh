# Usage: sh install_ime.sh STAGE DESTINATION
# Runs as root after the administrator prompt. Nothing is touched before the new copy is complete.
set -e
PATH=/usr/bin:/bin:/usr/sbin:/sbin
export PATH
stage=$1
dst=$2
dir=$(dirname "$dst")
new="$dir/.vkey-ime.incoming"

mkdir -p "$dir"
rm -rf "$new"
cp -R "$stage" "$new"
if [ "$(id -u)" = 0 ]; then chown -R 0:0 "$new"; fi
chmod -R a+rX,go-w "$new"
if command -v xattr >/dev/null; then xattr -cr "$new"; fi

if [ -d "$dst" ] && [ ! -L "$dst" ]; then
    # Update file by file and keep the bundle's folder: macOS can stop offering an input method
    # whose folder was exchanged until the user adds it again. A copy put there by hand can belong
    # to a user, who could then replace what root and other users run.
    if [ "$(id -u)" = 0 ]; then
        chown -hR 0:0 "$dst"
        chmod -R go-w "$dst"
    fi
    (cd "$dst" && find . -type f -exec sh -c \
        'new=$0; for f; do [ -e "$new/$f" ] || rm -f "$f" || exit 1; done' "$new" {} +)
    (cd "$new" && find . -type d -exec sh -c \
        'dst=$0; for d; do mkdir -p "$dst/$d" || exit 1; done' "$dst" {} +)
    (cd "$new" && find . -type f -exec sh -c \
        'dst=$0; for f; do mv -f "$f" "$dst/$f" || exit 1; done' "$dst" {} +)
    rm -rf "$new"
    touch "$dst"
else
    rm -rf "$dst"
    mv "$new" "$dst"
fi
rm -rf "$dir/vkey.app"

# Only root can refresh the system-wide list of input sources, which sandboxed apps read. Without
# this they do not find a new input method before the next login.
"$dst/Contents/MacOS/vkey-ime" --register-input-source >/dev/null 2>&1 || true
