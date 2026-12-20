#!/bin/sh
# Compila e installa QuickMap per l'utente corrente (niente root).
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
# avvio automatico solo nel tray
sed "s#@BIN@#$BIN --tray#; s#^Name=QuickMap#Name=QuickMap (tray)#" packaging/quickmap.desktop \
  > "$HOME/.config/autostart/quickmap.desktop"
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
# KDE: senza questo la finestra mostra l'icona generica finché la cache non si aggiorna
kbuildsycoca6 >/dev/null 2>&1 || true
# riavvia il servizio con la nuova versione
pkill -x quickmap 2>/dev/null && sleep 0.3 || true
setsid "$BIN" --tray >/dev/null 2>&1 < /dev/null &
echo "QuickMap installato in $BIN (avviato nel tray, parte da solo al login)."
groups | grep -qw input || echo "Attenzione: l'utente non è nel gruppo 'input' (serve per /dev/input e /dev/uinput)."
