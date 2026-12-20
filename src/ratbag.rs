//! Onboard mouse settings through ratbagd (the libratbag daemon).
//!
//! Everything here talks to the system bus `org.freedesktop.ratbag1`. Settings are
//! read into plain structs, changed in the window, and written back with
//! [`apply`], which sets only what differs and then calls `Commit()`: the mouse
//! stores the result in its own memory.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use zbus::blocking::{fdo::PropertiesProxy, Connection, Proxy};
use zbus::names::InterfaceName;
use zbus::zvariant::{OwnedValue, StructureBuilder, Value};

const BUS: &str = "org.freedesktop.ratbag1";
const ROOT: &str = "/org/freedesktop/ratbag1";
/// The only API version this code understands (ratbagd has no compatibility guarantees).
pub const API_VERSION: i32 = 2;

pub const CAP_DISABLE: u32 = 2;
pub const SPECIAL_BASE: u32 = 0x4000_0000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Device {
    #[serde(skip)]
    pub path: String,
    pub name: String,
    pub model: String,
    pub firmware: String,
    pub profiles: Vec<Profile>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    #[serde(skip)]
    pub path: String,
    pub index: u32,
    pub name: String,
    /// The mouse lets the profile be renamed (ratbagd reports an empty name otherwise).
    pub renamable: bool,
    pub disabled: bool,
    pub active: bool,
    pub report_rate: u32,
    pub report_rates: Vec<u32>,
    /// 1/0, or -1 if not supported.
    pub angle_snapping: i32,
    /// ms, or -1 if not supported.
    pub debounce: i32,
    pub debounces: Vec<u32>,
    pub resolutions: Vec<Resolution>,
    pub buttons: Vec<Button>,
    pub leds: Vec<Led>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Resolution {
    #[serde(skip)]
    pub path: String,
    pub index: u32,
    pub caps: Vec<u32>,
    pub active: bool,
    pub default: bool,
    pub disabled: bool,
    /// DPI on x (and y when the mouse supports separate axes).
    pub x: u32,
    pub y: Option<u32>,
    pub allowed: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Button {
    #[serde(skip)]
    pub path: String,
    pub index: u32,
    pub types: Vec<u32>,
    pub action: Action,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Action {
    None,
    /// Logical button number (1 = left, 2 = right, 3 = middle, ...).
    Button { n: u32 },
    /// One of [`SPECIALS`], stored without the 0x40000000 base.
    Special { n: u32 },
    /// evdev key code.
    Key { code: u32 },
    /// (1 = press / 0 = release, evdev key code).
    Macro { events: Vec<(u32, u32)> },
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Led {
    #[serde(skip)]
    pub path: String,
    pub index: u32,
    pub mode: u32,
    pub modes: Vec<u32>,
    pub color: (u32, u32, u32),
    /// 0 monochrome, 1 = 8 bits per color, 2 = 1 bit per color.
    pub depth: u32,
    pub duration: u32,
    pub brightness: u32,
}

pub const ACTION_NONE: u32 = 0;
pub const ACTION_BUTTON: u32 = 1;
pub const ACTION_SPECIAL: u32 = 2;
pub const ACTION_KEY: u32 = 3;
pub const ACTION_MACRO: u32 = 4;

/// Special functions (offset from 0x40000000, label).
pub const SPECIALS: [(u32, &str); 18] = [
    (1, "Double click"),
    (2, "Wheel left"),
    (3, "Wheel right"),
    (4, "Wheel up"),
    (5, "Wheel down"),
    (6, "Ratchet mode switch"),
    (7, "DPI cycle up"),
    (8, "DPI cycle down"),
    (9, "DPI up"),
    (10, "DPI down"),
    (11, "DPI shift (hold)"),
    (12, "DPI default"),
    (13, "Profile cycle up"),
    (14, "Profile cycle down"),
    (15, "Profile up"),
    (16, "Profile down"),
    (17, "Second mode (G-Shift)"),
    (18, "Battery level"),
];

pub fn special_name(n: u32) -> String {
    SPECIALS.iter().find(|s| s.0 == n).map_or_else(|| format!("Special {n}"), |s| s.1.to_string())
}

/// Names of the logical buttons, as most mice label them.
pub fn button_name(n: u32) -> String {
    match n {
        1 => "Left click".into(),
        2 => "Right click".into(),
        3 => "Middle click".into(),
        4 => "Back".into(),
        5 => "Forward".into(),
        _ => format!("Button {n}"),
    }
}

/// Where a physical button usually sits (ratbagd indexes from 0).
pub fn physical_name(i: u32) -> String {
    match i {
        0 => "Left button".into(),
        1 => "Right button".into(),
        2 => "Wheel click".into(),
        3 => "Side button, back".into(),
        4 => "Side button, front".into(),
        _ => format!("Button {}", i + 1),
    }
}

pub const LED_MODES: [(u32, &str); 4] = [(0, "Off"), (1, "Solid"), (2, "Color cycle"), (3, "Breathing")];

pub fn led_mode_name(m: u32) -> String {
    LED_MODES.iter().find(|x| x.0 == m).map_or_else(|| format!("Mode {m}"), |x| x.1.to_string())
}

// ------------------------------------------------------------------ value helpers

fn unwrap<'a>(v: &'a Value<'a>) -> &'a Value<'a> {
    match v {
        Value::Value(b) => unwrap(b),
        v => v,
    }
}

fn v_u32(v: &Value) -> u32 {
    match unwrap(v) {
        Value::U32(x) => *x,
        Value::I32(x) => *x as u32,
        _ => 0,
    }
}

fn v_i32(v: &Value) -> i32 {
    match unwrap(v) {
        Value::I32(x) => *x,
        Value::U32(x) => *x as i32,
        _ => -1,
    }
}

fn v_bool(v: &Value) -> bool {
    matches!(unwrap(v), Value::Bool(true))
}

fn v_str(v: &Value) -> String {
    match unwrap(v) {
        Value::Str(s) => s.as_str().to_string(),
        _ => String::new(),
    }
}

fn v_paths(v: &Value) -> Vec<String> {
    match unwrap(v) {
        Value::Array(a) => a
            .iter()
            .filter_map(|x| match x {
                Value::ObjectPath(p) => Some(p.as_str().to_string()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn v_u32s(v: &Value) -> Vec<u32> {
    match unwrap(v) {
        Value::Array(a) => a.iter().map(v_u32).collect(),
        _ => Vec::new(),
    }
}

fn v_fields<'a>(v: &'a Value<'a>) -> &'a [Value<'a>] {
    match unwrap(v) {
        Value::Structure(s) => s.fields(),
        _ => &[],
    }
}

// ------------------------------------------------------------------ bus access

pub struct Bus {
    conn: Connection,
}

type Props = HashMap<String, OwnedValue>;

impl Bus {
    pub fn new() -> zbus::Result<Bus> {
        Ok(Bus { conn: Connection::system()? })
    }

    fn props(&self, path: &str) -> zbus::Result<PropertiesProxy<'_>> {
        PropertiesProxy::builder(&self.conn).destination(BUS)?.path(path.to_string())?.build()
    }

    fn get_all(&self, path: &str, iface: &str) -> zbus::Result<Props> {
        let p = self.props(path)?;
        Ok(p.get_all(InterfaceName::try_from(format!("{BUS}.{iface}"))?.into())?)
    }

    fn set(&self, path: &str, iface: &str, name: &str, value: Value<'_>) -> zbus::Result<()> {
        let p = self.props(path)?;
        let iface = InterfaceName::try_from(format!("{BUS}.{iface}"))?;
        p.set(iface.into(), name, value).map_err(Into::into)
    }

    fn call(&self, path: &str, iface: &str, method: &str) -> zbus::Result<()> {
        let p = Proxy::new(&self.conn, BUS, path.to_string(), format!("{BUS}.{iface}"))?;
        let _: zbus::message::Body = p.call_method(method, &())?.body();
        Ok(())
    }

    /// API version of the running ratbagd, Err if ratbagd is not available.
    pub fn api_version(&self) -> zbus::Result<i32> {
        let m = self.get_all(ROOT, "Manager")?;
        Ok(m.get("APIVersion").map_or(-1, |v| v_i32(v)))
    }

    pub fn device_paths(&self) -> zbus::Result<Vec<String>> {
        let m = self.get_all(ROOT, "Manager")?;
        Ok(m.get("Devices").map(|v| v_paths(v)).unwrap_or_default())
    }

    pub fn devices(&self) -> zbus::Result<Vec<Device>> {
        let mut out = Vec::new();
        for p in self.device_paths()? {
            match self.device(&p) {
                Ok(d) => out.push(d),
                Err(e) => eprintln!("quickmap: cannot read {p}: {e}"),
            }
        }
        Ok(out)
    }

    pub fn device(&self, path: &str) -> zbus::Result<Device> {
        let d = self.get_all(path, "Device")?;
        let g = |k: &str| d.get(k).map(|v| v_str(v)).unwrap_or_default();
        let mut profiles = Vec::new();
        for p in d.get("Profiles").map(|v| v_paths(v)).unwrap_or_default() {
            profiles.push(self.profile(&p)?);
        }
        profiles.sort_by_key(|p| p.index);
        Ok(Device { path: path.to_string(), name: g("Name"), model: g("Model"), firmware: g("FirmwareVersion"), profiles })
    }

    fn profile(&self, path: &str) -> zbus::Result<Profile> {
        let p = self.get_all(path, "Profile")?;
        let u = |k: &str| p.get(k).map_or(0, |v| v_u32(v));
        let i = |k: &str| p.get(k).map_or(-1, |v| v_i32(v));
        let b = |k: &str| p.get(k).is_some_and(|v| v_bool(v));
        let list = |k: &str| p.get(k).map(|v| v_u32s(v)).unwrap_or_default();
        let paths = |k: &str| p.get(k).map(|v| v_paths(v)).unwrap_or_default();
        let name = p.get("Name").map(|v| v_str(v)).unwrap_or_default();
        let mut resolutions = Vec::new();
        for r in paths("Resolutions") {
            resolutions.push(self.resolution(&r)?);
        }
        resolutions.sort_by_key(|r| r.index);
        let mut buttons = Vec::new();
        for r in paths("Buttons") {
            buttons.push(self.button(&r)?);
        }
        buttons.sort_by_key(|r| r.index);
        let mut leds = Vec::new();
        for r in paths("Leds") {
            leds.push(self.led(&r)?);
        }
        leds.sort_by_key(|r| r.index);
        Ok(Profile {
            path: path.to_string(),
            index: u("Index"),
            renamable: !name.is_empty(),
            name,
            disabled: b("Disabled"),
            active: b("IsActive"),
            report_rate: u("ReportRate"),
            report_rates: list("ReportRates"),
            angle_snapping: i("AngleSnapping"),
            debounce: i("Debounce"),
            debounces: list("Debounces"),
            resolutions,
            buttons,
            leds,
        })
    }

    fn resolution(&self, path: &str) -> zbus::Result<Resolution> {
        let p = self.get_all(path, "Resolution")?;
        let b = |k: &str| p.get(k).is_some_and(|v| v_bool(v));
        let (x, y) = match p.get("Resolution") {
            Some(v) => {
                let f = v_fields(v);
                if f.len() == 2 { (v_u32(&f[0]), Some(v_u32(&f[1]))) } else { (v_u32(v), None) }
            }
            None => (0, None),
        };
        Ok(Resolution {
            path: path.to_string(),
            index: p.get("Index").map_or(0, |v| v_u32(v)),
            caps: p.get("Capabilities").map(|v| v_u32s(v)).unwrap_or_default(),
            active: b("IsActive"),
            default: b("IsDefault"),
            disabled: b("IsDisabled"),
            x,
            y,
            allowed: p.get("Resolutions").map(|v| v_u32s(v)).unwrap_or_default(),
        })
    }

    fn button(&self, path: &str) -> zbus::Result<Button> {
        let p = self.get_all(path, "Button")?;
        let action = match p.get("Mapping") {
            Some(v) => {
                let f = v_fields(v);
                if f.len() == 2 {
                    let val = unwrap(&f[1]);
                    match v_u32(&f[0]) {
                        ACTION_NONE => Action::None,
                        ACTION_BUTTON => Action::Button { n: v_u32(val) },
                        ACTION_SPECIAL => Action::Special { n: v_u32(val).wrapping_sub(SPECIAL_BASE) },
                        ACTION_KEY => Action::Key { code: v_u32(val) },
                        ACTION_MACRO => Action::Macro {
                            events: match val {
                                Value::Array(a) => a
                                    .iter()
                                    .filter_map(|e| {
                                        let f = v_fields(e);
                                        (f.len() == 2).then(|| (v_u32(&f[0]), v_u32(&f[1])))
                                    })
                                    .collect(),
                                _ => Vec::new(),
                            },
                        },
                        _ => Action::Unknown,
                    }
                } else {
                    Action::Unknown
                }
            }
            None => Action::Unknown,
        };
        Ok(Button {
            path: path.to_string(),
            index: p.get("Index").map_or(0, |v| v_u32(v)),
            types: p.get("ActionTypes").map(|v| v_u32s(v)).unwrap_or_default(),
            action,
        })
    }

    fn led(&self, path: &str) -> zbus::Result<Led> {
        let p = self.get_all(path, "Led")?;
        let u = |k: &str| p.get(k).map_or(0, |v| v_u32(v));
        let color = p
            .get("Color")
            .map(|v| {
                let f = v_fields(v);
                if f.len() == 3 { (v_u32(&f[0]), v_u32(&f[1]), v_u32(&f[2])) } else { (0, 0, 0) }
            })
            .unwrap_or((0, 0, 0));
        Ok(Led {
            path: path.to_string(),
            index: u("Index"),
            mode: u("Mode"),
            modes: p.get("Modes").map(|v| v_u32s(v)).unwrap_or_default(),
            color,
            depth: u("ColorDepth"),
            duration: u("EffectDuration"),
            brightness: u("Brightness"),
        })
    }

    /// Writes the differences between `old` (as read from ratbagd) and `new`, then
    /// commits them to the mouse. ratbagd writes asynchronously: errors that happen
    /// while writing to the mouse show up later as a `Resync` signal.
    pub fn apply(&self, old: &Device, new: &Device) -> zbus::Result<()> {
        for (op, np) in old.profiles.iter().zip(&new.profiles) {
            let path = &np.path;
            if op.disabled != np.disabled {
                self.set(path, "Profile", "Disabled", Value::Bool(np.disabled))?;
            }
            if np.renamable && op.name != np.name {
                self.set(path, "Profile", "Name", Value::from(np.name.as_str()))?;
            }
            if op.report_rate != np.report_rate {
                self.set(path, "Profile", "ReportRate", Value::U32(np.report_rate))?;
            }
            if op.angle_snapping != np.angle_snapping && np.angle_snapping >= 0 {
                self.set(path, "Profile", "AngleSnapping", Value::I32(np.angle_snapping))?;
            }
            if op.debounce != np.debounce && np.debounce >= 0 {
                self.set(path, "Profile", "Debounce", Value::I32(np.debounce))?;
            }
            for (or, nr) in op.resolutions.iter().zip(&np.resolutions) {
                // enable before changing the value, disable last (a disabled level may refuse changes)
                if or.disabled && !nr.disabled {
                    self.set(&nr.path, "Resolution", "IsDisabled", Value::Bool(false))?;
                }
                if (or.x, or.y) != (nr.x, nr.y) {
                    let inner = match nr.y {
                        Some(y) => Value::from((nr.x, y)),
                        None => Value::U32(nr.x),
                    };
                    self.set(&nr.path, "Resolution", "Resolution", Value::Value(Box::new(inner)))?;
                }
                if nr.default && !or.default {
                    self.call(&nr.path, "Resolution", "SetDefault")?;
                }
                if nr.active && !or.active {
                    self.call(&nr.path, "Resolution", "SetActive")?;
                }
            }
            for (or, nr) in op.resolutions.iter().zip(&np.resolutions) {
                if !or.disabled && nr.disabled {
                    self.set(&nr.path, "Resolution", "IsDisabled", Value::Bool(true))?;
                }
            }
            for (ob, nb) in op.buttons.iter().zip(&np.buttons) {
                if ob.action != nb.action {
                    if let Some(v) = mapping_value(&nb.action) {
                        self.set(&nb.path, "Button", "Mapping", v)?;
                    }
                }
            }
            for (ol, nl) in op.leds.iter().zip(&np.leds) {
                if ol.mode != nl.mode {
                    self.set(&nl.path, "Led", "Mode", Value::U32(nl.mode))?;
                }
                if ol.color != nl.color {
                    self.set(&nl.path, "Led", "Color", Value::from(nl.color))?;
                }
                if ol.duration != nl.duration {
                    self.set(&nl.path, "Led", "EffectDuration", Value::U32(nl.duration))?;
                }
                if ol.brightness != nl.brightness {
                    self.set(&nl.path, "Led", "Brightness", Value::U32(nl.brightness))?;
                }
            }
        }
        // the active profile last, so the values above go to the right one
        for (op, np) in old.profiles.iter().zip(&new.profiles) {
            if np.active && !op.active {
                self.call(&np.path, "Profile", "SetActive")?;
            }
        }
        self.call(&new.path, "Device", "Commit")
    }

    /// Blocks until ratbagd reports a change worth rereading: a device added or
    /// removed, a value changed by any client (ratbagctl, other apps, this one), or a
    /// `Resync` after a failed write. Returns on error too.
    pub fn wait_for_change(&self) {
        let Ok(rule) = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(BUS).map(|b| b.build())
        else {
            return;
        };
        let Ok(mut it) = zbus::blocking::MessageIterator::for_match_rule(rule, &self.conn, Some(64)) else { return };
        while let Some(Ok(msg)) = it.next() {
            let h = msg.header();
            let member = h.member().map(|m| m.as_str().to_string()).unwrap_or_default();
            if member == "Resync" || member == "PropertiesChanged" {
                return;
            }
        }
    }
}

fn mapping_value(a: &Action) -> Option<Value<'static>> {
    let (t, inner): (u32, Value) = match a {
        Action::None => (ACTION_NONE, Value::U32(0)),
        Action::Button { n } => (ACTION_BUTTON, Value::U32(*n)),
        Action::Special { n } => (ACTION_SPECIAL, Value::U32(SPECIAL_BASE + n)),
        Action::Key { code } => (ACTION_KEY, Value::U32(*code)),
        Action::Macro { events } => (ACTION_MACRO, Value::from(events.clone())),
        Action::Unknown => return None,
    };
    StructureBuilder::new().add_field(t).append_field(Value::Value(Box::new(inner))).build().ok().map(Value::Structure)
}

/// Copy for comparisons: ratbagd may read back a macro with only its key
/// presses (Ctrl+C written as press/release pairs comes back as two presses).
pub fn normalized(d: &Device) -> Device {
    let mut d = d.clone();
    for b in d.profiles.iter_mut().flat_map(|p| p.buttons.iter_mut()) {
        if let Action::Macro { events } = &mut b.action {
            events.retain(|e| e.0 == 1);
        }
    }
    d
}

/// The allowed value closest to `v` (the list is sorted, as ratbagd guarantees).
pub fn snap(allowed: &[u32], v: u32) -> u32 {
    allowed.iter().copied().min_by_key(|&a| a.abs_diff(v)).unwrap_or(v)
}

/// The next allowed value above (dir > 0) or below `v`.
pub fn step(allowed: &[u32], v: u32, dir: i32) -> u32 {
    if dir > 0 {
        allowed.iter().copied().find(|&a| a > v).unwrap_or(v)
    } else {
        allowed.iter().rev().copied().find(|&a| a < v).unwrap_or(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapping() {
        let a = [200, 400, 800, 1600];
        assert_eq!(snap(&a, 700), 800);
        assert_eq!(snap(&a, 50), 200);
        assert_eq!(step(&a, 800, 1), 1600);
        assert_eq!(step(&a, 800, -1), 400);
        assert_eq!(step(&a, 1600, 1), 1600);
        assert_eq!(step(&a, 700, -1), 400);
    }

    #[test]
    fn mapping_signature() {
        let v = mapping_value(&Action::Special { n: 7 }).unwrap();
        assert_eq!(v.value_signature().to_string(), "(uv)");
        let v = mapping_value(&Action::Macro { events: vec![(1, 30), (0, 30)] }).unwrap();
        assert_eq!(v.value_signature().to_string(), "(uv)");
    }

    /// Writes to the first real mouse and restores it (needs ratbagd; writes the
    /// mouse memory twice, so it only runs when asked for):
    /// `QM_RATBAG_WRITE=1 cargo test --release -- --ignored ratbag_write`
    #[test]
    #[ignore]
    fn ratbag_write() {
        if std::env::var_os("QM_RATBAG_WRITE").is_none() {
            eprintln!("skipped: set QM_RATBAG_WRITE=1 to write to the mouse");
            return;
        }
        let bus = Bus::new().unwrap();
        let orig = bus.devices().unwrap().remove(0);
        let mut new = orig.clone();
        let p = &mut new.profiles[0];
        let r = &mut p.resolutions[0];
        r.x = step(&r.allowed, r.x, 1);
        if let Some(&rate) = p.report_rates.iter().find(|&&x| x != p.report_rate) {
            p.report_rate = rate;
        }
        if let Some(b) = p.buttons.iter_mut().find(|b| matches!(b.action, Action::Special { n: 7 })) {
            b.action = Action::Special { n: 8 };
        }
        if let Some(b) = p.buttons.get_mut(3).filter(|b| b.types.contains(&ACTION_KEY)) {
            b.action = Action::Key { code: 30 };
        }
        if let Some(b) = p.buttons.get_mut(4).filter(|b| b.types.contains(&ACTION_MACRO)) {
            b.action = Action::Macro { events: vec![(1, 29), (1, 46), (0, 46), (0, 29)] };
        }
        bus.apply(&orig, &new).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(2));
        let read = bus.device(&orig.path).unwrap();
        // restore before checking, so a failure does not leave the mouse changed
        bus.apply(&read, &orig).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(2));
        let back = bus.device(&orig.path).unwrap();
        assert_eq!(normalized(&read), normalized(&new), "values written");
        assert_eq!(back, orig, "values restored");
    }

    /// Reads the real devices (needs ratbagd): `cargo test -- --ignored ratbag_read`
    #[test]
    #[ignore]
    fn ratbag_read() {
        let bus = Bus::new().unwrap();
        let Ok(v) = bus.api_version() else {
            eprintln!("skipped: ratbagd is not running");
            return;
        };
        assert_eq!(v, API_VERSION);
        let devs = bus.devices().unwrap();
        println!("{devs:#?}");
        assert!(!devs.is_empty());
    }
}
