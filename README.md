# QuickMap

Mouse button remapping for Linux (Wayland and X11), with macros and a system tray icon.
Inspired by input-remapper, but simpler and for mice only. Built for KDE Plasma.

## Features
- **Mappings**: any mouse button (side buttons, middle, right, wheel up/down/left/right)
  can become a key, a shortcut (e.g. Ctrl+Shift+T), another mouse button, a macro,
  a shell command, or be disabled.
- **Profiles**: one active profile per mouse, switchable from the tray.
- **Macros**: record them from the keyboard or enter them by hand. Each step has keys
  (combinations too), a *hold time* and a *delay after*. Optional "repeat while the
  button is held".
- **Explicit saving**: changes stay in the window until you press **Apply** (always in the sidebar), so you can
  build a macro calmly without the service changing anything halfway. You can also
  discard changes, and closing the window with unsaved changes asks whether to save them.
- **Same pointer feel**: on KDE, the acceleration, speed and scrolling settings of the
  physical mouse are copied automatically to the remapped mouse (see below).
- **Native look**: colors and font are read from `~/.config/kdeglobals` (Plasma theme,
  light or dark).

## Requirements
- Your user must be in the `input` group (for `/dev/input/event*` and `/dev/uinput`).
- Rust (rustup) to build.
- For the tests: `python-evdev`.

## Installation
```sh
./install.sh
```
Builds the app, installs it to `~/.local/bin/quickmap`, adds an application menu entry,
then (re)starts the service. QuickMap does **not** start at login: launch it from the
application menu when you need it.

### Uninstall
```sh
pkill -x quickmap
rm ~/.local/bin/quickmap ~/.local/share/applications/quickmap.desktop \
   ~/.local/share/icons/hicolor/scalable/apps/quickmap.svg
rm -r ~/.config/quickmap   # only if you also want to delete profiles and macros
```

## Usage
| Command | What it does |
|---|---|
| `quickmap` | starts the service (if not running) and opens the window |
| `quickmap --tray` | starts only the tray service |
| `quickmap --gui` | opens only the window |
| `quickmap --unstick` | releases Ctrl/Alt/Shift/Meta keys stuck "pressed" |

- **Remapping is off at startup**: when the service starts from scratch your mice behave
  normally. Turn it on with "Remapping enabled" in the tray or
  the switch at the bottom left of the window. If the service is already running,
  launching the app again does not turn it off.
- **Tray**: clicking the icon opens the window. Menu: master switch, profiles,
  "Open QuickMap…", "Release stuck keys", "Quit".
- **Closing the window** does not stop the service: mappings keep working.
- **"Quit" in the tray** closes everything: service, window and virtual device; the mouse
  is released.

### If clicks stop working
If the cursor moves but clicks do nothing (even on the touchpad), KDE thinks a modifier
key is still pressed. Use "Release stuck keys" in the tray or run `quickmap --unstick`
(worth binding to a keyboard shortcut in System Settings → Shortcuts). Alternatively,
press and release Ctrl, Shift and Alt on both sides and the Meta key.

## How it works
- **Service** (`quickmap --tray`): a single thread with `poll()` over the mice. A mouse is
  grabbed exclusively (EVIOCGRAB) only if it has an active profile; events that are not
  remapped go straight to the uinput virtual device "QuickMap". Macros run in their own
  threads. Hot-plugged mice are detected through inotify.
- **Reloading**: on save the service only swaps the mapping table, without releasing and
  re-grabbing the mouse. It remembers which devices are mice, because opening an evdev
  node takes 4-16 ms: reopening all of them used to freeze the cursor for ~225 ms
  (now ~0.2 ms).
- **Clean exit**: on "Quit", SIGTERM, SIGINT or SIGHUP the service releases held keys and
  the mouse before exiting.
- **Window** (`quickmap --gui`, Slint software renderer): a separate process, opened only
  when needed. On save it writes `~/.config/quickmap/config.json` and notifies the service
  through the socket `$XDG_RUNTIME_DIR/quickmap.sock`.
- While you pick the button to remap, the service releases the mouse; the left button is
  excluded from capture (you need it to click "Cancel").

### The virtual mouse and KDE settings
While a mouse is remapped, the system sees the virtual device "QuickMap" instead of the
real mouse (input-remapper works the same way). KWin applies acceleration and scrolling
per device, so "QuickMap" would get the default settings (adaptive acceleration) and the
pointer would feel different. To avoid this, the service copies the acceleration profile,
speed, scroll factor, natural scrolling, left-handed mode and middle-button emulation
from the physical mouse to the virtual device over KWin's D-Bus interface: when it grabs
the mouse and on every save. If you change your mouse settings while it is remapped,
turn remapping off and on again to copy them over.

## Resource usage (measured)
| | RAM | CPU |
|---|---|---|
| Service, idle | ~9 MB (6 MB PSS) | 0% |
| Service, 1000 Hz mouse moving continuously | ~7 MB | ~2.6% of one core |
| Window open | ~26 MB (14 MB PSS) | 0% when idle |

Event forwarding latency: median ~0.01-0.02 ms.

## Notes
- Mouse names are the evdev ones; several devices with the same name share a profile.
- If input-remapper has an active preset on the same mouse, QuickMap cannot grab it (EBUSY).

## Tests
```sh
cargo test --release -- --ignored   # capture from virtual keyboard/mouse (F21-F24)
./tests/run_engine_test.sh          # engine with a virtual mouse
```
`run_engine_test.sh` uses a temporary config and socket and a virtual device named
"QuickMap Test", so it works while the real service is running and never touches your
configuration. It checks forwarding, mappings, macros, the wheel, commands, latency,
reloading without re-grabbing the mouse, cursor delay during a reload and "Release stuck
keys". Emitted keys are F21-F24 (harmless) and the modifiers.

Environment variables used by the tests: `QM_VIRTUAL_NAME` (virtual device name),
`QM_KEEP_ENABLED=1` (do not turn remapping off at startup).
