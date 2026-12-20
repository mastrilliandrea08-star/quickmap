# QuickMap

Rimappatura dei tasti del mouse per Linux (Wayland e X11), con macro e icona nel system tray.
Ispirato a input-remapper, ma più semplice e solo per i mouse.

## Cosa fa
- **Mappature**: qualunque tasto del mouse (laterali, centrale, destro, rotella su/giù/sx/dx)
  diventa un tasto, una scorciatoia (es. Ctrl+Shift+T), un altro tasto del mouse, una macro,
  un comando di shell, oppure viene disattivato.
- **Profili**: uno per mouse attivo alla volta, attivabili e disattivabili dal tray.
- **Macro**: registrazione dalla tastiera oppure inserimento manuale. Ogni passo ha tasti
  (anche combinazioni), *durata della pressione* e *attesa dopo*. Opzione "ripeti finché il
  tasto è premuto".
- Colori e font letti da `~/.config/kdeglobals` (tema di Plasma).

## Installazione
```sh
./install.sh
```
Installa in `~/.local/bin/quickmap`, aggiunge la voce nel menu e l'avvio automatico nel tray.
Serve l'utente nel gruppo `input` (per `/dev/input/event*` e `/dev/uinput`).

## Uso
- `quickmap` avvia il servizio (se non è già attivo) e apre la finestra.
- `quickmap --tray` avvia solo il servizio nel tray (usato all'avvio).
- Quando il servizio parte da zero (login o primo avvio) la rimappatura è **spenta**:
  si accende dal tray («Rimappatura attiva») o dall'interruttore nella finestra.
- Clic sull'icona nel tray: apre la finestra. Menu: interruttore generale, profili, «Sblocca tasti», esci.
- Se Ctrl/Alt/Shift/Meta restano "premuti" (i clic non funzionano più): «Sblocca tasti» nel tray,
  oppure `quickmap --unstick` (si può assegnare a una scorciatoia di Plasma).

## Come funziona
- **Servizio** (`quickmap --tray`, ~10 MB RAM, 0% CPU a riposo): un solo thread con `poll()`
  sui mouse. Un mouse viene preso in esclusiva (EVIOCGRAB) solo se ha un profilo attivo;
  gli eventi non rimappati vanno subito al dispositivo virtuale uinput "QuickMap"
  (latenza misurata ~0,01 ms). Le macro girano in thread a parte. I mouse collegati
  a caldo vengono riconosciuti via inotify.
- **Finestra** (`quickmap --gui`, ~25 MB, renderer software Slint): processo separato
  aperto solo quando serve. Le modifiche restano nella finestra finché non si preme **Salva**;
  allora scrive `~/.config/quickmap/config.json` e avvisa il servizio
  tramite il socket `$XDG_RUNTIME_DIR/quickmap.sock`.
- Mentre si sceglie il tasto da rimappare il servizio rilascia il mouse; il tasto
  sinistro è escluso dalla cattura (serve per cliccare "Annulla").

## Note
- Il mouse rimappato appare al sistema come "QuickMap". Su KDE il servizio copia da solo
  (via D-Bus di KWin) accelerazione, velocità e scorrimento del mouse fisico sul dispositivo
  virtuale, quando prende il mouse e a ogni salvataggio. Se cambi le impostazioni del mouse
  mentre è rimappato, spegni e riaccendi la rimappatura (tray o finestra) per ricopiarle.
- I nomi dei mouse sono quelli di evdev; più dispositivi con lo stesso nome usano lo stesso profilo.

## Test
```sh
cargo test --release -- --ignored   # cattura da tastiera/mouse virtuali (F21-F24)
./tests/run_engine_test.sh          # motore con mouse virtuale, latenza
```
