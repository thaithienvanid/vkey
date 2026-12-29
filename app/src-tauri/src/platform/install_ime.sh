# Usage: sh install_ime.sh STAGE DESTINATION [DIGEST]
#        sh install_ime.sh --digest STAGE
# Runs as root after the administrator prompt. Nothing is touched before the new copy is complete.
#
# STAGE belongs to the user, so another program can change it while the prompt is open. DIGEST is
# part of the approved command: it is compared with a copy that only root can change, before
# anything of it is installed or run.
set -e
PATH=/usr/bin:/bin:/usr/sbin:/sbin
export PATH
umask 022

sha256() { if command -v sha256sum >/dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi; }

# One digest for the names and contents of all files below a folder that holds nothing but files
# and folders; nothing at all for any other.
digest_of() (
    [ -d "$1" ] && [ ! -L "$1" ] && cd "$1" || exit 1
    [ -z "$(find . ! -type f ! -type d)" ] || exit 1
    find . -type f | LC_ALL=C sort | while IFS= read -r f; do
        sum=$(sha256 <"$f") && printf '%s %s\n' "$sum" "$f" || exit 1
    done | sha256 | cut -d ' ' -f 1
)

if [ "$1" = --digest ]; then
    digest_of "$2"
    exit
fi

stage=$1
dst=$2
expected=${3-}
dir=$(dirname "$dst")
# If the user could write to this folder, the settings app would not have asked for a password.
new="$dir/.vkey-ime.incoming"

# Give a file or folder to root alone. Access lists, which only macOS has here, can grant more than
# the mode shows.
lock() {
    chown -hR 0:0 "$1"
    chmod -RN "$1" 2>/dev/null || true
    chmod -R go-w,ug-s "$1"
}

mkdir -p "$dir"
rm -rf "$new"
cp -R "$stage" "$new"
if [ "$(id -u)" = 0 ]; then lock "$new"; fi
if [ -n "$expected" ] && [ "$(digest_of "$new")" != "$expected" ]; then
    rm -rf "$new"
    echo "The files to install were changed. Nothing was installed." >&2
    exit 1
fi
chmod -R a+rX,go-w "$new"
if command -v xattr >/dev/null; then xattr -cr "$new"; fi

if [ -d "$dst" ] && [ ! -L "$dst" ]; then
    # Update file by file and keep the bundle's folder: macOS can stop offering an input method
    # whose folder was exchanged until the user adds it again. A copy put there by hand can belong
    # to a user, who could then replace what root and other users run.
    if [ "$(id -u)" = 0 ]; then lock "$dst"; fi
    # A link to a folder would lead the new files out of the bundle.
    find "$dst" ! -type f ! -type d -exec rm -f {} +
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
