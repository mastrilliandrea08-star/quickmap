# QuickMap

Mouse button remapping for Linux, with macros, a system tray icon and
the settings stored in the mouse itself (DPI, polling rate, onboard buttons, lighting).
Built for KDE Plasma, for mice only.

| Mappings | Macros |
|---|---|
| ![Mappings page](docs/screenshots/mappings.png) | ![Macros page](docs/screenshots/macros.png) |
| **Device: DPI and polling rate** | **Device: buttons stored in the mouse** |
| ![Device page, DPI levels](docs/screenshots/device-dpi.png) | ![Device page, onboard buttons](docs/screenshots/device-buttons.png) |

> **Tested on:** Arch Linux, KDE Plasma 6 on Wayland, with a Logitech G305 (Lightspeed
> receiver). Other distributions, desktops and mice have not been tried yet: see
> [Compatibility](#compatibility) for what should work, and please report problems.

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
QuickMap is built from source with `./install.sh`. It needs:

1. **Rust**, installed with [rustup](https://rustup.rs) (`curl https://sh.rustup.rs -sSf | sh`).
   The Rust packaged by many distributions (Debian, Ubuntu LTS) is too old for Slint.
2. **A C compiler, `pkg-config` and the fontconfig development files**:

   | Distribution | Command |
   |---|---|
   | Arch, Manjaro, EndeavourOS | `sudo pacman -S --needed base-devel fontconfig` |
   | Debian, Ubuntu, Linux Mint, Pop!_OS | `sudo apt install build-essential pkg-config libfontconfig-dev` |
   | Fedora | `sudo dnf install gcc pkgconf-pkg-config fontconfig-devel` |
   | openSUSE | `sudo zypper install gcc pkg-config fontconfig-devel` |

3. **Access to the input devices.** QuickMap reads the mice (`/dev/input/event*`) and
   creates a virtual mouse (`/dev/uinput`). Add your user to the `input` group, then log
   out and back in:
   ```sh
   sudo usermod -aG input "$USER"
   ```
   On most distributions `/dev/uinput` belongs to root only, even for the `input` group.
   Check with `ls -l /dev/uinput`: if it does not show `root input` with `crw-rw----`,
   add this udev rule and reboot (or reload udev):
   ```sh
   echo 'KERNEL=="uinput", GROUP="input", MODE="0660", OPTIONS+="static_node=uinput"' \
     | sudo tee /etc/udev/rules.d/99-uinput.rules
   echo uinput | sudo tee /etc/modules-load.d/uinput.conf
   sudo udevadm control --reload && sudo udevadm trigger
   ```
   Note: members of the `input` group can read every input device, keyboards included.
   This is the same access other remapping tools need.
4. **Optional, for the Device page**: the `ratbagd` service from libratbag. The rest of
   the app works without it.

   | Distribution | Command |
   |---|---|
   | Arch | `sudo pacman -S libratbag` |
   | Debian, Ubuntu | `sudo apt install ratbagd` |
   | Fedora | `sudo dnf install libratbag-ratbagd` |

   Then start it: `sudo systemctl enable --now ratbagd`.
5. **Optional, for the tests**: python-evdev (`python-evdev` on Arch, `python3-evdev` on
   Debian, Ubuntu and Fedora).

## Compatibility
| | Status |
|---|---|
| Distribution | Should work on any recent distribution with udev (x86_64 or ARM). Only Arch has been tested. |
| Wayland | Works (tested on KDE Plasma 6). Remapping happens below the compositor, so it works the same on every Wayland desktop. |
| X11 | Works. The window uses Wayland when available and X11 otherwise; it was tested as an X11 window through XWayland, not yet in a full Xorg session. Remapping happens below the display server, so it is the same as on Wayland. |
| KDE Plasma | Fully supported: native colors and font, tray icon, and the pointer settings (acceleration, speed, scrolling) are copied to the virtual mouse. |
| GNOME | Should work. The tray icon needs the [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/) (already included in Ubuntu); without it, open QuickMap from the application menu. The window uses a light theme. |
| Other desktops (Xfce, Cinnamon, Sway, Hyprland…) | Should work. The tray icon needs a StatusNotifierItem tray. |
| Mice | Remapping and macros: any mouse. Device page: only mice [supported by libratbag](https://github.com/libratbag/libratbag/tree/master/data/devices) (mostly Logitech, SteelSeries, ASUS ROG, Roccat). Following the DPI button live works only on Logitech mice. |

Known limitations outside KDE Plasma:
- **Pointer feel while remapping**: on KDE the acceleration and speed of the real mouse
  are copied to the virtual mouse automatically. Other desktops usually apply one setting
  to every mouse, so nothing changes; if yours sets them per device, set them for the
  "QuickMap" device too.
- **Colors**: they are read from the Plasma theme (`~/.config/kdeglobals`). Without it the
  window uses Breeze Light.
- **Another program using the mouse exclusively** (for example another remapper) makes
  QuickMap fail to grab it (EBUSY).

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
