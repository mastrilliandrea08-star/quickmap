#!/bin/sh
# Builds and installs QuickMap for the current user (no root needed).
set -e
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --release
BIN="$HOME/.local/bin/quickmap"
mkdir -p "$HOME/.local/bin" "$HOME/.local/share/applications" \
         "$HOME/.local/share/icons/hicolor/scalable/apps" "$HOME/.config/autostart"
install -m755 target/release/quickmap "$BIN.new" && mv "$BIN.new" "$BIN"
install -m644 packaging/quickmap.svg "$HOME/.local/share/icons/hicolor/scalable/apps/quickmap.svg"
sed "s#@BIN@#$BIN#" packaging/quickmap.desktop > "$HOME/.local/share/applications/quickmap.desktop"
# autostart: tray only
sed "s#@BIN@#$BIN --tray#; s#^Name=QuickMap#Name=QuickMap (tray)#" packaging/quickmap.desktop \
  > "$HOME/.config/autostart/quickmap.desktop"
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
# KDE: without this the window shows a generic icon until the cache is refreshed
kbuildsycoca6 >/dev/null 2>&1 || true
# restart the service with the new version
pkill -x quickmap 2>/dev/null && sleep 0.3 || true
setsid "$BIN" --tray >/dev/null 2>&1 < /dev/null &
echo "QuickMap installed to $BIN (running in the tray, starts automatically at login)."
groups | grep -qw input || echo "Warning: your user is not in the 'input' group (needed for /dev/input and /dev/uinput)."
