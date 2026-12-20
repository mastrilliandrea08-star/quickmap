# QuickMap

Mouse button remapping for Linux (Wayland and X11), with macros, a system tray icon and
the settings stored in the mouse itself (DPI, polling rate, onboard buttons, lighting).
Built for KDE Plasma, for mice only.

| Mappings | Macros |
|---|---|
| ![Mappings page](docs/screenshots/mappings.png) | ![Macros page](docs/screenshots/macros.png) |
| **Device: DPI and polling rate** | **Device: buttons stored in the mouse** |
| ![Device page, DPI levels](docs/screenshots/device-dpi.png) | ![Device page, onboard buttons](docs/screenshots/device-buttons.png) |

> **Tested on:** Arch Linux, KDE Plasma 6 on Wayland, with a Logitech G305 (Lightspeed
> receiver). Other desktops and other mice supported by libratbag should work but have
> not been tried yet: reports are welcome.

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
- **Device settings stored in the mouse** (the "Device" page), for every mouse supported
  by libratbag:
  - DPI levels: value (only the steps the mouse allows; separate X/Y where supported),
    enabled or disabled, the active level and the default level used at power-on. The
    DPI button on the mouse cycles through the enabled levels.
  - Polling rate, debounce time and angle snapping, where the mouse supports them.
  - Onboard profiles: choose, enable or disable, rename and make active.
  - Onboard button mappings (mouse button, special function such as "DPI cycle up", key
    or key macro): they work on any computer, even without QuickMap.
  - Lighting: mode, color, effect duration and brightness.
  - Presets: save the settings of an onboard profile on this computer and load them back.

## Requirements
- Your user must be in the `input` group (for `/dev/input/event*` and `/dev/uinput`).
- For the Device page: `ratbagd` from libratbag (`sudo pacman -S libratbag`, then
  `sudo systemctl enable --now ratbagd`). The rest of the app works without it.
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
real mouse. KWin applies acceleration and scrolling
per device, so "QuickMap" would get the default settings (adaptive acceleration) and the
pointer would feel different. To avoid this, the service copies the acceleration profile,
speed, scroll factor, natural scrolling, left-handed mode and middle-button emulation
from the physical mouse to the virtual device over KWin's D-Bus interface: when it grabs
the mouse and on every save. If you change your mouse settings while it is remapped,
turn remapping off and on again to copy them over.

### Device settings (ratbagd)
The Device page talks to `ratbagd`, the libratbag daemon, over the
system D-Bus (`org.freedesktop.ratbag1`). No root and no udev rules are needed. The page
is built from what each mouse reports (levels, allowed DPI steps, polling rates, button
action types, LEDs), so there is no model-specific code: a mouse that libratbag does not
support shows a message instead.

Changes stay in the window like everything else; **Apply** writes only the values that
changed and then commits them, so the mouse stores them in its own memory. The window
then rereads the mouse and tells you if a value was not accepted. It also rereads when
another program (for example `ratbagctl`) changes something or a mouse is plugged in.
ratbagd reads a mouse only once, when it appears, so it does not notice when the DPI
button on the mouse changes the active level. For Logitech mice QuickMap asks the mouse
directly (HID++ through the receiver, `src/hidpp.rs`): while the Device page is open,
the window follows the DPI button within a couple of seconds. Nothing is read from the
mouse while the window is closed. For other brands
the active level shown is the one ratbagd knows. Macros stored in the mouse keep the
order of the keys but not the delays (a libratbag limit).

## Resource usage (measured)
| | RAM | CPU |
|---|---|---|
| Service, idle | ~9 MB (6 MB PSS) | 0% |
| Service, 1000 Hz mouse moving continuously | ~7 MB | ~2.6% of one core |
| Window open, Mappings or Macros page | ~26 MB (15 MB PSS) | ~0.03% |
| Window open, Device page (checks the mouse every 1.5 s) | ~27 MB (15 MB PSS) | ~0.1% |

Event forwarding latency: median ~0.01-0.02 ms.

## Notes
- Mouse names are the evdev ones; several devices with the same name share a profile.
- If another program has grabbed the same mouse exclusively, QuickMap cannot grab it (EBUSY).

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

The `--ignored` tests also read the mice from ratbagd (read only). The test that writes to
the mouse memory and restores it runs only when asked for:
```sh
QM_RATBAG_WRITE=1 cargo test --release -- --ignored ratbag_write
```

Environment variables used by the tests: `QM_VIRTUAL_NAME` (virtual device name),
`QM_KEEP_ENABLED=1` (do not turn remapping off at startup), `QM_PAGE` / `QM_TAB` (open the
window on a page and tab, e.g. `QM_PAGE=2 QM_TAB=1 quickmap --gui` for the Device page,
Buttons tab).

## License
QuickMap is free software, released under the [GNU General Public License v3.0 or
later](LICENSE). It is built with [Slint](https://slint.dev) (used under its GPLv3
license), [evdev](https://crates.io/crates/evdev), [ksni](https://crates.io/crates/ksni),
[zbus](https://crates.io/crates/zbus) and [serde](https://serde.rs); the Device page uses
the `ratbagd` service from [libratbag](https://github.com/libratbag/libratbag).
