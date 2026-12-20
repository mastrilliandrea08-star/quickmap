# QuickMap

Rimappatura dei tasti del mouse per Linux (Wayland e X11), con macro e icona nel system tray.
Ispirato a input-remapper, ma più semplice e solo per i mouse. Pensato per KDE Plasma.

## Cosa fa
- **Mappature**: qualunque tasto del mouse (laterali, centrale, destro, rotella su/giù/sx/dx)
  diventa un tasto, una scorciatoia (es. Ctrl+Shift+T), un altro tasto del mouse, una macro,
  un comando di shell, oppure viene disattivato.
- **Profili**: uno per mouse attivo alla volta, attivabili e disattivabili dal tray.
- **Macro**: registrazione dalla tastiera oppure inserimento manuale. Ogni passo ha tasti
  (anche combinazioni), *durata della pressione* e *attesa dopo*. Opzione "ripeti finché il
  tasto è premuto".
- **Salvataggio esplicito**: le modifiche restano nella finestra finché non premi **Salva**,
  così puoi preparare una macro con calma senza che il servizio cambi nulla a metà.
  C'è anche il pulsante per annullare le modifiche, e chiudendo la finestra con modifiche
  in sospeso QuickMap chiede se salvarle.
- **Stesse impostazioni del mouse**: su KDE l'accelerazione, la velocità e lo scorrimento del
  mouse fisico vengono copiati in automatico sul mouse rimappato (vedi sotto).
- **Aspetto**: colori e font letti da `~/.config/kdeglobals` (tema di Plasma, chiaro o scuro).

## Requisiti
- Utente nel gruppo `input` (per `/dev/input/event*` e `/dev/uinput`).
- Rust (rustup) per compilare.
- Per i test: `python-evdev`.

## Installazione
```sh
./install.sh
```
Compila, installa in `~/.local/bin/quickmap`, aggiunge la voce nel menu delle applicazioni
e l'avvio automatico nel tray al login, poi (ri)avvia il servizio.

### Disinstallazione
```sh
pkill -x quickmap
rm ~/.local/bin/quickmap ~/.local/share/applications/quickmap.desktop \
   ~/.config/autostart/quickmap.desktop \
   ~/.local/share/icons/hicolor/scalable/apps/quickmap.svg
rm -r ~/.config/quickmap   # solo se vuoi cancellare anche profili e macro
```

## Uso
| Comando | Cosa fa |
|---|---|
| `quickmap` | avvia il servizio (se non è già attivo) e apre la finestra |
| `quickmap --tray` | avvia solo il servizio nel tray (usato al login) |
| `quickmap --gui` | apre solo la finestra |
| `quickmap --unstick` | sblocca Ctrl/Alt/Shift/Meta rimasti "premuti" |

- **All'avvio la rimappatura è spenta**: quando il servizio parte da zero (login o primo
  avvio) i mouse restano normali. Si accende da «Rimappatura attiva» nel tray o
  dall'interruttore in basso a sinistra nella finestra. Se il servizio è già attivo,
  rilanciare l'app non la spegne.
- **Tray**: clic sull'icona apre la finestra. Menu: interruttore generale, profili,
  «Apri QuickMap…», «Sblocca tasti», «Esci».
- **Chiudere la finestra** non ferma il servizio: le mappature continuano a funzionare.
- **«Esci» dal tray** chiude tutto: servizio, finestra, dispositivo virtuale; il mouse torna libero.

### Se i clic smettono di funzionare
Se il cursore si muove ma i clic non fanno nulla (anche dal touchpad), per KDE è rimasto
"premuto" un modificatore. Usa «Sblocca tasti» nel tray oppure `quickmap --unstick`
(conviene assegnarlo a una scorciatoia da tastiera in Impostazioni di sistema → Scorciatoie).
In alternativa premi e rilascia Ctrl, Shift e Alt di entrambi i lati e il tasto Meta.

## Come funziona
- **Servizio** (`quickmap --tray`): un solo thread con `poll()` sui mouse. Un mouse viene
  preso in esclusiva (EVIOCGRAB) solo se ha un profilo attivo; gli eventi non rimappati
  vanno subito al dispositivo virtuale uinput "QuickMap". Le macro girano in thread a parte.
  I mouse collegati a caldo vengono riconosciuti via inotify.
- **Ricaricamento**: al salvataggio il servizio aggiorna solo la tabella delle mappature,
  senza rilasciare e riprendere il mouse. Ricorda quali dispositivi sono mouse, perché aprire
  un nodo evdev costa 4-16 ms: riaprirli tutti bloccava il cursore per ~225 ms (ora ~0,2 ms).
- **Uscita pulita**: con «Esci», SIGTERM, SIGINT o SIGHUP il servizio rilascia i tasti
  premuti e il mouse prima di chiudersi.
- **Finestra** (`quickmap --gui`, renderer software Slint): processo separato, aperto solo
  quando serve. Al salvataggio scrive `~/.config/quickmap/config.json` e avvisa il servizio
  tramite il socket `$XDG_RUNTIME_DIR/quickmap.sock`.
- Mentre si sceglie il tasto da rimappare il servizio rilascia il mouse; il tasto
  sinistro è escluso dalla cattura (serve per cliccare "Annulla").

### Il mouse virtuale e le impostazioni di KDE
Quando un mouse è rimappato, il sistema vede il dispositivo virtuale "QuickMap" al posto del
mouse vero (succede anche con input-remapper). KWin applica accelerazione e scorrimento per
dispositivo, quindi "QuickMap" avrebbe le impostazioni predefinite (accelerazione adattiva)
e la sensibilità cambierebbe. Per evitarlo il servizio copia via D-Bus di KWin profilo di
accelerazione, velocità, fattore di scorrimento, scorrimento naturale, mancino ed emulazione
del tasto centrale dal mouse fisico al dispositivo virtuale: quando prende il mouse e a ogni
salvataggio. Se cambi le impostazioni del mouse mentre è rimappato, spegni e riaccendi la
rimappatura per ricopiarle.

## Risorse (misurate)
| | RAM | CPU |
|---|---|---|
| Servizio a riposo | ~9 MB (6 MB PSS) | 0% |
| Servizio, mouse a 1000 Hz in movimento continuo | ~7 MB | ~2,6% di un core |
| Finestra aperta | ~26 MB (14 MB PSS) | 0% da ferma |

Latenza di inoltro degli eventi: mediana ~0,01-0,02 ms.

## Note
- I nomi dei mouse sono quelli di evdev; più dispositivi con lo stesso nome usano lo stesso profilo.
- Se input-remapper ha un preset attivo sullo stesso mouse, QuickMap non riesce a prenderlo (EBUSY).

## Test
```sh
cargo test --release -- --ignored   # cattura da tastiera/mouse virtuali (F21-F24)
./tests/run_engine_test.sh          # motore con mouse virtuale
```
`run_engine_test.sh` usa una configurazione e un socket temporanei e un dispositivo virtuale
chiamato "QuickMap Test", quindi funziona anche con il servizio vero in esecuzione e non
tocca la configurazione reale. Controlla inoltro, mappature, macro, rotella, comandi,
latenza, ricaricamento senza riprendere il mouse, ritardo del cursore durante il
ricaricamento e «Sblocca tasti». I tasti emessi sono F21-F24 (innocui) e i modificatori.

Variabili usate dai test: `QM_VIRTUAL_NAME` (nome del dispositivo virtuale),
`QM_KEEP_ENABLED=1` (non spegnere la rimappatura all'avvio).
