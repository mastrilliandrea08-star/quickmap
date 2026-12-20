//! "Device" page: settings stored in the mouse itself, through ratbagd.
//!
//! The window keeps three copies of every mouse: `rb` (what ratbagd reports),
//! `orig` (the same, with the active profile and DPI level read from the mouse,
//! see hidpp.rs) and `cur` (what the window shows). Apply writes the differences
//! between `rb` and `cur` and commits them. All D-Bus and HID traffic runs in
//! worker threads, never in the UI thread.

use super::{ss, strings, update_dirty, win, with, App};
use super::{LedRow, ObButtonRow, DpiRow};
use crate::config;
use crate::hidpp;
use crate::keys;
use crate::ratbag::{self, Action, Bus, Device, Profile};
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

pub struct Mouse {
    /// As ratbagd reports it: it reads the mouse only once, so after the DPI
    /// button is pressed its active level is out of date.
    pub rb: Device,
    pub orig: Device,
    pub cur: Device,
}

#[derive(Default)]
pub struct DevState {
    pub mice: Vec<Mouse>,
    pub mouse: Option<usize>,
    pub profile: usize,
    /// See App.dev-state.
    pub status: i32,
    pub message: String,
    pub busy: usize,
    pub error: String,
    pub note: String,
    pub presets: Vec<Preset>,
}

impl DevState {
    pub fn dirty(&self) -> bool {
        self.mice.iter().any(|m| m.orig != m.cur)
    }
}

/// Writes still running (the window waits for them before the process exits).
static PENDING: AtomicUsize = AtomicUsize::new(0);

pub fn wait_pending() {
    for _ in 0..100 {
        if PENDING.load(Ordering::SeqCst) == 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

// ------------------------------------------------------------------ loading

enum Loaded {
    /// (as ratbagd reports it, with the real active level)
    Ok(Vec<(Device, Device)>),
    Fail(i32, String),
}

fn read_all() -> Loaded {
    let bus = match Bus::new() {
        Ok(b) => b,
        Err(e) => return Loaded::Fail(1, format!("Cannot connect to the system bus ({e}).")),
    };
    match bus.api_version() {
        Err(_) => {
            return Loaded::Fail(
                1,
                "QuickMap uses ratbagd (from libratbag) to change the settings stored in the mouse.\nInstall libratbag and start it with: sudo systemctl enable --now ratbagd"
                    .into(),
            )
        }
        Ok(v) if v != ratbag::API_VERSION => {
            return Loaded::Fail(1, format!("This ratbagd speaks API version {v}, QuickMap understands version {}.", ratbag::API_VERSION))
        }
        Ok(_) => {}
    }
    match bus.devices() {
        Ok(d) => Loaded::Ok(d.into_iter().map(with_real_state).collect()),
        Err(e) => Loaded::Fail(1, format!("ratbagd error: {e}")),
    }
}

/// Pairs a device as ratbagd reports it with a copy that has the active
/// profile and DPI level read from the mouse (when the mouse can be asked).
fn with_real_state(raw: Device) -> (Device, Device) {
    let mut real = raw.clone();
    if let Some(a) = hidpp::active(&raw.path) {
        hidpp::correct(&mut real, a);
    }
    (raw, real)
}

/// Rereads every mouse from ratbagd in the background.
pub fn load_async() {
    std::thread::spawn(|| {
        let r = read_all();
        let _ = slint::invoke_from_event_loop(move || on_loaded(r));
    });
}

fn on_loaded(r: Loaded) {
    with(|s| {
        let d = &mut s.dev;
        match r {
            Loaded::Fail(status, msg) => {
                d.status = status;
                d.message = msg;
                d.mice.clear();
                d.mouse = None;
            }
            Loaded::Ok(devs) => {
                let selected = d.mouse.and_then(|i| d.mice.get(i)).map(|m| m.orig.path.clone());
                let mut old = std::mem::take(&mut d.mice);
                for (rb, dev) in devs {
                    // a mouse with unsaved changes keeps them, if it still has the same layout
                    let keep = old.iter().position(|m| m.orig.path == dev.path).map(|i| old.swap_remove(i)).and_then(|m| {
                        (m.orig != m.cur && same_layout(&m.cur, &dev)).then_some(m.cur)
                    });
                    d.mice.push(Mouse { cur: keep.unwrap_or_else(|| dev.clone()), orig: dev, rb });
                }
                d.mouse = selected.clone()
                    .and_then(|p| d.mice.iter().position(|m| m.orig.path == p))
                    .or(if d.mice.is_empty() { None } else { Some(0) });
                if let Some(m) = d.mouse.map(|i| &d.mice[i]) {
                    if d.profile >= m.cur.profiles.len() || selected.as_deref() != Some(m.orig.path.as_str()) {
                        d.profile = m.cur.profiles.iter().position(|p| p.active).unwrap_or(0);
                    }
                }
                d.status = if d.mice.is_empty() { 2 } else { 3 };
                d.message = "No mouse supported by libratbag is connected.\nQuickMap supports the mice libratbag supports: mostly Logitech, SteelSeries, ASUS ROG and Roccat models.".into();
            }
        }
    });
    load_presets();
    refresh();
    update_dirty();
}

fn same_layout(a: &Device, b: &Device) -> bool {
    a.profiles.len() == b.profiles.len()
        && a.profiles.iter().zip(&b.profiles).all(|(x, y)| {
            x.resolutions.len() == y.resolutions.len() && x.buttons.len() == y.buttons.len() && x.leds.len() == y.leds.len()
        })
}

/// Rereads the mice whenever ratbagd reports a change (mouse plugged in or
/// removed, failed write).
pub fn watch() {
    std::thread::spawn(|| loop {
        if let Ok(bus) = Bus::new() {
            bus.wait_for_change();
            // a write sets many values at once: wait for the burst to end
            std::thread::sleep(Duration::from_millis(400));
            let _ = slint::invoke_from_event_loop(|| {
                if with(|s| s.dev.busy) == 0 {
                    load_async();
                }
            });
        }
        std::thread::sleep(Duration::from_millis(1500));
    });
}

// ------------------------------------------------------------------ saving

/// Writes every mouse with pending changes. The window takes the new values as
/// saved right away; when the write finishes the mouse is reread.
pub fn apply_all() {
    let jobs: Vec<(Device, Device)> = with(|s| {
        s.dev.error.clear();
        s.dev.note.clear();
        let jobs: Vec<_> = s.dev.mice.iter_mut().filter(|m| m.orig != m.cur).map(|m| {
            let job = (m.rb.clone(), m.cur.clone());
            m.orig = m.cur.clone();
            m.rb = m.cur.clone();
            job
        }).collect();
        s.dev.busy += jobs.len();
        jobs
    });
    if jobs.is_empty() {
        return;
    }
    refresh_status();
    for (old, new) in jobs {
        PENDING.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(move || {
            let r = Bus::new().and_then(|b| b.apply(&old, &new).map(|_| b.device(&new.path)));
            let r = match r {
                Ok(Ok(d)) => Ok(with_real_state(d)),
                Ok(Err(e)) | Err(e) => Err(e.to_string()),
            };
            PENDING.fetch_sub(1, Ordering::SeqCst);
            let _ = slint::invoke_from_event_loop(move || on_applied(new, r));
        });
    }
}

fn on_applied(wanted: Device, r: Result<(Device, Device), String>) {
    with(|s| {
        let d = &mut s.dev;
        d.busy = d.busy.saturating_sub(1);
        match r {
            Err(e) => d.error = format!("Writing to {} failed: {e}", wanted.name),
            Ok((rb, read)) => {
                if ratbag::normalized(&read) != ratbag::normalized(&wanted) {
                    d.note = format!("{}: some values were not accepted, the window shows what the mouse stored.", read.name);
                } else {
                    let note = format!("Saved to {}.", read.name);
                    d.note = note.clone();
                    // the confirmation goes away by itself
                    slint::Timer::single_shot(Duration::from_secs(4), move || {
                        with(|s| {
                            if s.dev.note == note {
                                s.dev.note.clear();
                            }
                        });
                        refresh_status();
                    });
                }
                if let Some(m) = d.mice.iter_mut().find(|m| m.orig.path == read.path) {
                    let untouched = m.cur == m.orig;
                    m.rb = rb;
                    m.orig = read.clone();
                    if untouched {
                        m.cur = read;
                    }
                }
            }
        }
    });
    refresh();
    update_dirty();
}

/// A poll is running (at most one at a time).
static POLLING: AtomicBool = AtomicBool::new(false);

/// While the Device page is open, asks the mouse shown which DPI level and
/// profile are active, so a press of the DPI button shows up in the window.
pub fn start_polling() -> slint::Timer {
    let t = slint::Timer::default();
    t.start(slint::TimerMode::Repeated, Duration::from_millis(1500), || {
        if win().global::<App>().get_page() != 2 || POLLING.load(Ordering::SeqCst) {
            return;
        }
        let Some(path) = with(|s| {
            let d = &s.dev;
            if d.busy > 0 { None } else { d.mouse.and_then(|i| d.mice.get(i)).map(|m| m.orig.path.clone()) }
        }) else {
            return;
        };
        POLLING.store(true, Ordering::SeqCst);
        std::thread::spawn(move || {
            let a = hidpp::active(&path);
            POLLING.store(false, Ordering::SeqCst);
            if let Some(a) = a {
                let _ = slint::invoke_from_event_loop(move || on_polled(path, a));
            }
        });
    });
    t
}

fn on_polled(path: String, a: hidpp::Active) {
    let changed = with(|s| {
        let d = &mut s.dev;
        if d.busy > 0 {
            return false;
        }
        let Some(m) = d.mice.iter_mut().find(|m| m.orig.path == path) else { return false };
        // the shown values follow the mouse, unless the user picked another level
        let follow = hidpp::state_of(&m.cur) == hidpp::state_of(&m.orig);
        let changed = hidpp::correct(&mut m.orig, a);
        if changed && follow {
            hidpp::correct(&mut m.cur, a);
            if let Some(p) = m.cur.profiles.iter().position(|p| p.active) {
                d.profile = p;
            }
        }
        changed
    });
    if changed {
        refresh();
        update_dirty();
    }
}

pub fn revert() {
    with(|s| {
        for m in &mut s.dev.mice {
            m.cur = m.orig.clone();
        }
    });
    refresh();
}

// ------------------------------------------------------------------ UI refresh

const KIND_NAMES: [&str; 5] = ["Disabled", "Mouse button", "Special", "Key", "Macro"];

fn action_type(a: &Action) -> i32 {
    match a {
        Action::None => 0,
        Action::Button { .. } => 1,
        Action::Special { .. } => 2,
        Action::Key { .. } => 3,
        Action::Macro { .. } => 4,
        Action::Unknown => 5,
    }
}

/// The action types a button accepts that this window knows.
fn kinds(b: &ratbag::Button) -> Vec<u32> {
    b.types.iter().copied().filter(|&t| t <= ratbag::ACTION_MACRO).collect()
}

/// Readable macro: the chords in order, e.g. "Ctrl + C, Ctrl + V".
pub fn macro_text(events: &[(u32, u32)]) -> String {
    let mut held: Vec<u16> = Vec::new();
    let mut chords = Vec::new();
    let mut fresh = false;
    for &(press, code) in events {
        if press == 1 {
            held.push(code as u16);
            fresh = true;
        } else {
            if fresh {
                chords.push(keys::combo_name(&held));
                fresh = false;
            }
            held.retain(|&k| k != code as u16);
        }
    }
    if fresh {
        chords.push(keys::combo_name(&held));
    }
    chords.join(", ")
}

/// Presses the keys of each step in order and releases them in reverse order.
fn events_from(steps: &[Vec<u16>]) -> Vec<(u32, u32)> {
    let mut ev = Vec::new();
    for k in steps {
        ev.extend(k.iter().map(|&c| (1, c as u32)));
        ev.extend(k.iter().rev().map(|&c| (0, c as u32)));
    }
    ev
}

fn color_of(l: &ratbag::Led) -> (u8, u8, u8) {
    let f = |v: u32| if l.depth == 2 { if v > 0 { 255 } else { 0 } } else { v.min(255) as u8 };
    (f(l.color.0), f(l.color.1), f(l.color.2))
}

fn mouse_label(d: &Device) -> String {
    d.name.clone()
}

fn mouse_info(d: &Device) -> String {
    let mut parts = Vec::new();
    let m: Vec<&str> = d.model.split(':').collect();
    if m.len() >= 3 {
        parts.push(format!("{} {}:{}", m[0].to_uppercase(), m[1], m[2]));
    }
    if !d.firmware.is_empty() {
        parts.push(format!("firmware {}", d.firmware));
    }
    let n = d.profiles.len();
    parts.push(format!("{n} onboard {}", if n == 1 { "profile" } else { "profiles" }));
    parts.push("settings are stored in the mouse".into());
    parts.join(" · ")
}

pub fn refresh() {
    let ui = win();
    let app = ui.global::<App>();
    with(|s| {
        let d = &s.dev;
        app.set_dev_state(d.status);
        app.set_dev_message(ss(&d.message));
        app.set_mice(strings(d.mice.iter().map(|m| mouse_label(&m.cur))));
        app.set_mouse(d.mouse.map_or(-1, |i| i as i32));
        let Some(m) = d.mouse.map(|i| &d.mice[i]) else {
            app.set_mouse_info(ss("Onboard settings: DPI, polling rate, buttons and lighting"));
            return;
        };
        let dev = &m.cur;
        app.set_mouse_info(ss(mouse_info(dev)));
        app.set_ob_profiles(strings(dev.profiles.iter().map(|p| {
            let mut l = if p.name.is_empty() { format!("Profile {}", p.index + 1) } else { p.name.clone() };
            if p.active {
                l.push_str("  ●");
            } else if p.disabled {
                l.push_str(" (disabled)");
            }
            l
        })));
        let pi = d.profile.min(dev.profiles.len().saturating_sub(1));
        app.set_ob_profile(pi as i32);
        let Some(p) = dev.profiles.get(pi) else { return };
        app.set_ob_profile_name(ss(&p.name));
        app.set_ob_profile_renamable(p.renamable);
        app.set_ob_profile_active(p.active);
        app.set_ob_profile_enabled(!p.disabled);

        app.set_report_rates(strings(p.report_rates.iter().map(|r| format!("{r} Hz"))));
        app.set_report_rate(p.report_rates.iter().position(|&r| r == p.report_rate).map_or(-1, |i| i as i32));
        app.set_debounces(strings(p.debounces.iter().map(|r| format!("{r} ms"))));
        app.set_debounce(p.debounces.iter().position(|&r| r as i32 == p.debounce).map_or(-1, |i| i as i32));
        app.set_angle_snapping(p.angle_snapping);

        let rows: Vec<DpiRow> = p
            .resolutions
            .iter()
            .map(|r| DpiRow {
                x: r.x as i32,
                y: r.y.unwrap_or(r.x) as i32,
                separate: r.y.is_some(),
                can_disable: r.caps.contains(&ratbag::CAP_DISABLE),
                enabled: !r.disabled,
                active: r.active,
                default: r.default,
            })
            .collect();
        app.set_dpi_has_default(p.resolutions.iter().any(|r| r.default));
        app.set_dpi_separate(p.resolutions.iter().any(|r| r.y.is_some()));
        app.set_dpi_can_disable(p.resolutions.iter().any(|r| r.caps.contains(&ratbag::CAP_DISABLE)));
        app.set_dpi_rows(ModelRc::new(VecModel::from(rows)));

        let buttons: Vec<ObButtonRow> = p
            .buttons
            .iter()
            .map(|b| {
                let ks = kinds(b);
                let t = action_type(&b.action);
                let (target, text) = match &b.action {
                    Action::Button { n } => (*n as i32 - 1, ratbag::button_name(*n)),
                    Action::Special { n } => (
                        ratbag::SPECIALS.iter().position(|x| x.0 == *n).map_or(-1, |i| i as i32),
                        ratbag::special_name(*n),
                    ),
                    Action::Key { code } if *code > 0 => (-1, keys::name(*code as u16)),
                    Action::Macro { events } => (-1, macro_text(events)),
                    _ => (-1, String::new()),
                };
                ObButtonRow {
                    label: ss(ratbag::physical_name(b.index)),
                    kinds: strings(ks.iter().map(|&k| KIND_NAMES[k as usize].to_string())),
                    kind: ks.iter().position(|&k| k as i32 == t).map_or(-1, |i| i as i32),
                    r#type: t,
                    target,
                    text: ss(text),
                }
            })
            .collect();
        let n = p.buttons.len().max(5) as u32;
        app.set_button_targets(strings((1..=n).map(ratbag::button_name)));
        app.set_specials(strings(ratbag::SPECIALS.iter().map(|x| x.1.to_string())));
        app.set_ob_buttons(ModelRc::new(VecModel::from(buttons)));

        let leds: Vec<LedRow> = p
            .leds
            .iter()
            .map(|l| {
                let (r, g, b) = color_of(l);
                LedRow {
                    label: ss(match l.index {
                        0 => "Logo / main light".to_string(),
                        i => format!("Light {}", i + 1),
                    }),
                    modes: strings(l.modes.iter().map(|&m| ratbag::led_mode_name(m))),
                    mode: l.modes.iter().position(|&m| m == l.mode).map_or(-1, |i| i as i32),
                    has_color: l.depth != 0 && matches!(l.mode, 1 | 3),
                    has_duration: matches!(l.mode, 2 | 3),
                    color: slint::Color::from_rgb_u8(r, g, b),
                    hex: ss(format!("{r:02x}{g:02x}{b:02x}")),
                    duration: l.duration as i32,
                    brightness: l.brightness as i32,
                }
            })
            .collect();
        app.set_leds(ModelRc::new(VecModel::from(leds)));
        let tab = app.get_dev_tab();
        if (tab == 1 && p.buttons.is_empty()) || (tab == 2 && p.leds.is_empty()) {
            app.set_dev_tab(0);
        }
        app.set_presets(strings(d.presets.iter().map(|p| p.name.clone())));
    });
    refresh_status();
}

fn refresh_status() {
    let ui = win();
    let app = ui.global::<App>();
    with(|s| {
        app.set_dev_busy(s.dev.busy > 0);
        app.set_dev_error(ss(&s.dev.error));
        app.set_dev_note(ss(&s.dev.note));
    });
}

// ------------------------------------------------------------------ editing

/// Changes the onboard profile shown in the window, then refreshes. An Err is
/// shown as a note (a refused change or extra information).
fn edit(f: impl FnOnce(&mut Profile) -> Result<(), String>) {
    with(|s| {
        let d = &mut s.dev;
        let p = d.mouse.and_then(|i| d.mice.get_mut(i)).and_then(|m| m.cur.profiles.get_mut(d.profile));
        d.note = p.map_or(Ok(()), f).err().unwrap_or_default();
        d.error.clear();
    });
    refresh();
    update_dirty();
}

fn edit_device(f: impl FnOnce(&mut Device, usize)) {
    with(|s| {
        let d = &mut s.dev;
        let pi = d.profile;
        if let Some(m) = d.mouse.and_then(|i| d.mice.get_mut(i)) {
            f(&mut m.cur, pi);
        }
        d.note.clear();
    });
    refresh();
    update_dirty();
}

/// Captured keys for button `i`: one key becomes a Key action, more keys a macro.
pub fn on_chord(i: usize, k: Vec<u16>) {
    edit(|p| {
        let Some(b) = p.buttons.get_mut(i) else { return Ok(()) };
        let ks = kinds(b);
        let want_macro = matches!(b.action, Action::Macro { .. }) || k.len() > 1;
        if want_macro && ks.contains(&ratbag::ACTION_MACRO) {
            // each capture replaces the whole macro
            b.action = Action::Macro { events: events_from(&[k]) };
            Ok(())
        } else if ks.contains(&ratbag::ACTION_KEY) {
            let code = k.iter().copied().rfind(|&c| !keys::is_modifier(c)).or(k.last().copied()).unwrap_or(0);
            b.action = Action::Key { code: code as u32 };
            if k.len() > 1 { Err("This button cannot store combinations: only the last key was kept.".into()) } else { Ok(()) }
        } else {
            Err("This button cannot be mapped to keys.".into())
        }
    });
}

fn first_enabled(p: &Profile) -> Option<usize> {
    p.resolutions.iter().position(|r| !r.disabled)
}

pub fn connect(app: &App) {
    app.on_reload_mouse(|| {
        with(|s| {
            // rereading drops the unsaved changes of the mouse shown
            if let Some(m) = s.dev.mouse.and_then(|i| s.dev.mice.get_mut(i)) {
                m.cur = m.orig.clone();
            }
            s.dev.note.clear();
            s.dev.error.clear();
        });
        load_async();
    });
    app.on_select_mouse(|i| {
        with(|s| {
            s.dev.mouse = Some(i as usize);
            s.dev.profile = s.dev.mice.get(i as usize).and_then(|m| m.cur.profiles.iter().position(|p| p.active)).unwrap_or(0);
        });
        load_presets();
        refresh();
    });
    app.on_select_ob_profile(|i| {
        with(|s| s.dev.profile = i as usize);
        refresh();
    });
    app.on_rename_ob_profile(|t| {
        with(|s| {
            let d = &mut s.dev;
            if let Some(p) = d.mouse.and_then(|i| d.mice.get_mut(i)).and_then(|m| m.cur.profiles.get_mut(d.profile)) {
                p.name = t.to_string();
            }
        });
        update_dirty();
    });
    app.on_activate_ob_profile(|| {
        edit_device(|d, pi| {
            for (i, p) in d.profiles.iter_mut().enumerate() {
                p.active = i == pi;
            }
        })
    });
    app.on_enable_ob_profile(|v| {
        edit(|p| {
            if !v && p.active {
                return Err("The active profile cannot be disabled.".into());
            }
            p.disabled = !v;
            Ok(())
        })
    });
    app.on_set_report_rate(|i| {
        edit(|p| {
            if let Some(&r) = p.report_rates.get(i as usize) {
                p.report_rate = r;
            }
            Ok(())
        })
    });
    app.on_set_debounce(|i| {
        edit(|p| {
            if let Some(&r) = p.debounces.get(i as usize) {
                p.debounce = r as i32;
            }
            Ok(())
        })
    });
    app.on_set_angle_snapping(|v| {
        edit(|p| {
            p.angle_snapping = v as i32;
            Ok(())
        })
    });
    fn set_dpi(i: i32, axis: i32, f: impl Fn(&[u32], u32) -> u32) {
        edit(|p| {
            let Some(r) = p.resolutions.get_mut(i as usize) else { return Ok(()) };
            if axis == 1 {
                if let Some(y) = r.y {
                    r.y = Some(f(&r.allowed, y));
                }
            } else {
                r.x = f(&r.allowed, r.x);
            }
            Ok(())
        })
    }
    app.on_dpi_step(|i, axis, dir| set_dpi(i, axis, |a, v| ratbag::step(a, v, dir)));
    app.on_dpi_set(|i, axis, val| set_dpi(i, axis, |a, _| ratbag::snap(a, val.max(0) as u32)));
    app.on_dpi_enable(|i, v| {
        edit(|p| {
            let i = i as usize;
            let enabled = p.resolutions.iter().filter(|r| !r.disabled).count();
            let Some(r) = p.resolutions.get_mut(i) else { return Ok(()) };
            if !v {
                if r.active {
                    return Err("The active level cannot be disabled: make another level active first.".into());
                }
                if r.default {
                    return Err("The default level cannot be disabled: choose another default first.".into());
                }
                if enabled <= 1 {
                    return Err("At least one level must stay enabled.".into());
                }
            }
            r.disabled = !v;
            Ok(())
        })
    });
    app.on_dpi_active(|i| {
        edit(|p| {
            if p.resolutions.get(i as usize).is_none_or(|r| r.disabled) {
                return Ok(());
            }
            for (j, r) in p.resolutions.iter_mut().enumerate() {
                r.active = j == i as usize;
            }
            Ok(())
        })
    });
    app.on_dpi_default(|i| {
        edit(|p| {
            if p.resolutions.get(i as usize).is_none_or(|r| r.disabled) {
                return Ok(());
            }
            for (j, r) in p.resolutions.iter_mut().enumerate() {
                r.default = j == i as usize;
            }
            Ok(())
        })
    });

    app.on_ob_set_kind(|i, k| {
        let mut capture = false;
        edit(|p| {
            let Some(b) = p.buttons.get_mut(i as usize) else { return Ok(()) };
            let Some(&t) = kinds(b).get(k as usize) else { return Ok(()) };
            if action_type(&b.action) == t as i32 {
                return Ok(());
            }
            b.action = match t {
                ratbag::ACTION_NONE => Action::None,
                ratbag::ACTION_BUTTON => Action::Button { n: b.index + 1 },
                ratbag::ACTION_SPECIAL => Action::Special { n: 7 },
                ratbag::ACTION_KEY => Action::Key { code: 0 },
                _ => Action::Macro { events: Vec::new() },
            };
            capture = matches!(t, ratbag::ACTION_KEY | ratbag::ACTION_MACRO);
            Ok(())
        });
        if capture {
            super::start_capture(super::Target::ObKeys(i as usize));
        }
    });
    app.on_ob_set_target(|i, t| {
        edit(|p| {
            let Some(b) = p.buttons.get_mut(i as usize) else { return Ok(()) };
            match b.action {
                Action::Button { .. } => b.action = Action::Button { n: t as u32 + 1 },
                Action::Special { .. } => {
                    if let Some(s) = ratbag::SPECIALS.get(t as usize) {
                        b.action = Action::Special { n: s.0 };
                    }
                }
                _ => {}
            }
            Ok(())
        })
    });
    app.on_ob_capture(|i| super::start_capture(super::Target::ObKeys(i as usize)));
    app.on_ob_from_macro(|i, m| {
        let steps: Option<Vec<Vec<u16>>> =
            with(|s| s.cfg.macros.get(m as usize).map(|m| m.steps.iter().map(|st| st.keys.clone()).collect()));
        let Some(steps) = steps else { return };
        edit(|p| {
            let Some(b) = p.buttons.get_mut(i as usize) else { return Ok(()) };
            b.action = Action::Macro { events: events_from(&steps) };
            Err("Macro copied: the mouse keeps the keys in order but not the hold times and delays.".into())
        });
    });

    app.on_led_mode(|i, m| {
        edit(|p| {
            if let Some(l) = p.leds.get_mut(i as usize) {
                if let Some(&mode) = l.modes.get(m as usize) {
                    l.mode = mode;
                }
            }
            Ok(())
        })
    });
    app.on_led_hex(|i, t| {
        let t = t.trim().trim_start_matches('#').to_string();
        let parsed = (t.len() == 6)
            .then(|| u32::from_str_radix(&t, 16).ok())
            .flatten()
            .map(|v| ((v >> 16) & 255, (v >> 8) & 255, v & 255));
        edit(|p| {
            let Some(l) = p.leds.get_mut(i as usize) else { return Ok(()) };
            let Some((r, g, b)) = parsed else { return Err("Write the color as six hex digits, e.g. ff8000.".into()) };
            l.color = if l.depth == 2 { ((r >= 128) as u32, (g >= 128) as u32, (b >= 128) as u32) } else { (r, g, b) };
            Ok(())
        })
    });
    app.on_led_duration(|i, v| {
        edit(|p| {
            if let Some(l) = p.leds.get_mut(i as usize) {
                l.duration = v.clamp(0, 10000) as u32;
            }
            Ok(())
        })
    });
    app.on_led_brightness(|i, v| {
        edit(|p| {
            if let Some(l) = p.leds.get_mut(i as usize) {
                l.brightness = v.clamp(0, 255) as u32;
            }
            Ok(())
        })
    });

    app.on_preset_save(preset_save);
    app.on_preset_load(preset_load);
    app.on_preset_delete(preset_delete);
}

// ------------------------------------------------------------------ presets

#[derive(Serialize, Deserialize, Clone)]
pub struct Preset {
    pub name: String,
    pub model: String,
    pub profile: Profile,
    #[serde(skip)]
    pub file: PathBuf,
}

fn presets_dir() -> PathBuf {
    config::config_dir().join("quickmap").join("presets")
}

fn current_model() -> Option<String> {
    with(|s| s.dev.mouse.and_then(|i| s.dev.mice.get(i)).map(|m| m.cur.model.clone()))
}

fn load_presets() {
    let model = current_model();
    let mut list: Vec<Preset> = std::fs::read_dir(presets_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let data = std::fs::read(e.path()).ok()?;
            let mut p: Preset = serde_json::from_slice(&data).ok()?;
            p.file = e.path();
            Some(p)
        })
        .filter(|p| Some(&p.model) == model.as_ref())
        .collect();
    list.sort_by_key(|p| p.name.to_lowercase());
    with(|s| s.dev.presets = list);
}

fn preset_save() {
    let ui = win();
    let app = ui.global::<App>();
    let name = app.get_preset_name().trim().to_string();
    if name.is_empty() {
        return;
    }
    let r = with(|s| {
        let d = &s.dev;
        let m = d.mouse.and_then(|i| d.mice.get(i))?;
        let p = m.cur.profiles.get(d.profile)?;
        Some(Preset { name: name.clone(), model: m.cur.model.clone(), profile: p.clone(), file: PathBuf::new() })
    });
    let Some(preset) = r else { return };
    let safe: String = format!("{}-{}", preset.model, name)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let dir = presets_dir();
    let res = std::fs::create_dir_all(&dir)
        .and_then(|_| serde_json::to_vec_pretty(&preset).map_err(std::io::Error::other))
        .and_then(|data| std::fs::write(dir.join(format!("{safe}.json")), data));
    with(|s| match res {
        Ok(()) => s.dev.note = format!("Preset “{name}” saved."),
        Err(e) => s.dev.error = format!("Cannot save the preset: {e}"),
    });
    app.set_preset_name(ss(""));
    load_presets();
    refresh();
}

/// Copies the values of a preset into the onboard profile shown, keeping only
/// what the mouse supports.
fn merge(dst: &mut Profile, src: &Profile) {
    if dst.report_rates.contains(&src.report_rate) {
        dst.report_rate = src.report_rate;
    }
    if dst.angle_snapping >= 0 && src.angle_snapping >= 0 {
        dst.angle_snapping = src.angle_snapping;
    }
    if dst.debounce >= 0 && dst.debounces.contains(&(src.debounce.max(0) as u32)) {
        dst.debounce = src.debounce;
    }
    for (d, s) in dst.resolutions.iter_mut().zip(&src.resolutions) {
        d.x = ratbag::snap(&d.allowed, s.x);
        if let (Some(_), Some(y)) = (d.y, s.y) {
            d.y = Some(ratbag::snap(&d.allowed, y));
        }
        if d.caps.contains(&ratbag::CAP_DISABLE) {
            d.disabled = s.disabled;
        }
        d.active = s.active;
        d.default = s.default;
    }
    // keep the active/default level on an enabled one
    if !dst.resolutions.iter().any(|r| r.active && !r.disabled) {
        if let Some(i) = first_enabled(dst) {
            for (j, r) in dst.resolutions.iter_mut().enumerate() {
                r.active = j == i;
            }
        }
    }
    for (d, s) in dst.buttons.iter_mut().zip(&src.buttons) {
        if d.types.contains(&(action_type(&s.action) as u32)) {
            d.action = s.action.clone();
        }
    }
    for (d, s) in dst.leds.iter_mut().zip(&src.leds) {
        if d.modes.contains(&s.mode) {
            d.mode = s.mode;
        }
        d.color = s.color;
        d.duration = s.duration;
        d.brightness = s.brightness;
    }
}

fn preset_load(i: i32) {
    let Some(p) = with(|s| s.dev.presets.get(i as usize).cloned()) else { return };
    edit(|dst| {
        merge(dst, &p.profile);
        Err(format!("Preset “{}” loaded: press Apply to write it to the mouse.", p.name))
    });
}

fn preset_delete(i: i32) {
    let Some(p) = with(|s| s.dev.presets.get(i as usize).cloned()) else { return };
    let _ = std::fs::remove_file(&p.file);
    load_presets();
    refresh();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macro_text_chords() {
        let ev = events_from(&[vec![29, 46], vec![30]]);
        assert_eq!(ev, vec![(1, 29), (1, 46), (0, 46), (0, 29), (1, 30), (0, 30)]);
        assert_eq!(macro_text(&ev), "Ctrl + C, A");
    }
}
