#!/bin/sh
# Installs or updates CedarHub.app. This is the one script that writes outside the repository:
# it replaces <destination>/CedarHub.app and nothing else.
#
#   scripts/install-app.sh            build this checkout and install it into /Applications
#   scripts/install-app.sh --pull     first take the newest commits (git pull --ff-only)
#   scripts/install-app.sh <folder>   install into another folder, such as ~/Applications
set -eu
cd "$(dirname "$0")/.."

dest=/Applications
for arg in "$@"; do
    case "$arg" in
        --pull) git pull --ff-only ;;
        -*) echo "usage: scripts/install-app.sh [--pull] [folder]" >&2; exit 2 ;;
        *) dest=$arg ;;
    esac
done

sh scripts/make-app.sh

target="$dest/CedarHub.app"
new="$dest/.CedarHub.app.new"
old="$dest/.CedarHub.app.old"
mkdir -p "$dest"
rm -rf "$new" "$old"
ditto dist/CedarHub.app "$new"
# Swapped by rename, so a running CedarHub (or its MCP server) keeps the files it started from
# until it is restarted.
if [ -e "$target" ]; then mv "$target" "$old"; fi
mv "$new" "$target"
rm -rf "$old"

echo "Installed $target ($("$target/Contents/MacOS/CedarHub" --version))"
if pgrep -f "$target/Contents/MacOS/CedarHub" >/dev/null 2>&1; then
    echo "CedarHub is running: quit and open it again (and restart MCP clients) to use the new build."
fi
