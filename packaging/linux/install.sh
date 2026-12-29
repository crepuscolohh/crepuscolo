#!/bin/sh
# Installs Crepuscolo for the current user (no root needed):
# binary in ~/.local/bin, desktop entry and icons in ~/.local/share.
# Run `./install.sh --uninstall` to remove it.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
bin="${XDG_BIN_HOME:-$HOME/.local/bin}"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
entry="$data/applications/crepuscolo.desktop"

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$bin/crepuscolo" "$entry"
    for sz in 16 24 32 48 64 128 256; do
        rm -f "$data/icons/hicolor/${sz}x${sz}/apps/crepuscolo.png"
    done
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$data/applications" || true
    command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -f -t "$data/icons/hicolor" >/dev/null 2>&1 || true
    echo "Crepuscolo uninstalled. Your settings and login stay in ~/.config/crepuscolo,"
    echo "~/.cache/crepuscolo and your keyring until you delete them."
    exit 0
fi

mkdir -p "$bin" "$(dirname "$entry")"
install -m 755 "$here/crepuscolo" "$bin/crepuscolo"

for sz in 16 24 32 48 64 128 256; do
    if [ -f "$here/icons/icon-${sz}.png" ]; then
        mkdir -p "$data/icons/hicolor/${sz}x${sz}/apps"
        install -m 644 "$here/icons/icon-${sz}.png" "$data/icons/hicolor/${sz}x${sz}/apps/crepuscolo.png"
    fi
done
if [ -f "$here/crepuscolo.png" ] && [ ! -f "$data/icons/hicolor/256x256/apps/crepuscolo.png" ]; then
    mkdir -p "$data/icons/hicolor/256x256/apps"
    install -m 644 "$here/crepuscolo.png" "$data/icons/hicolor/256x256/apps/crepuscolo.png"
fi

sed "s|^Exec=.*|Exec=\"$bin/crepuscolo\"|" "$here/crepuscolo.desktop" > "$entry"
chmod 644 "$entry"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$data/applications" || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -f -t "$data/icons/hicolor" >/dev/null 2>&1 || true

echo "Crepuscolo is installed: find it in your app menu, or run $bin/crepuscolo"
