//! Minimal HID++ 2.0 reads for Logitech mice.
//!
//! ratbagd reads a mouse only once, when it appears: when the DPI button on the
//! mouse changes level, ratbagd keeps reporting the old one. For Logitech mice
//! (most of the models libratbag supports) the real active DPI level and onboard
//! profile are read here directly, through the receiver's hidraw node, which
//! the logged-in user can open. Other mice simply return None.

use crate::ratbag::Device;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const LONG: u8 = 0x11;
const SW_ID: u8 = 0x0B;
const ONBOARD_PROFILES: u16 = 0x8100;
const GET_MODE: u8 = 0x20;
const GET_CURRENT_PROFILE: u8 = 0x40;
const GET_CURRENT_DPI_INDEX: u8 = 0xB0;
const MODE_ONBOARD: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Active {
    /// Index of the active onboard profile (from 0), if the mouse reports it.
    pub profile: Option<usize>,
    /// Index of the active DPI level in that profile (from 0).
    pub dpi: usize,
}

/// The HID++ node and device index for a ratbagd device path
/// (".../device/hidraw7"): a mouse paired to a receiver is reached through the
/// receiver's node with its pairing index, a wired one through its own node.
fn locate(ratbag_path: &str) -> Option<(String, u8)> {
    let node = ratbag_path.rsplit('/').next()?;
    let dev = Path::new("/sys/class/hidraw").join(node).join("device");
    let uevent = std::fs::read_to_string(dev.join("uevent")).ok()?;
    let phys = uevent.lines().find_map(|l| l.strip_prefix("HID_PHYS="))?;
    // "usb-0000:00:14.0-1/input2:1": the number after the last ':' is the pairing index
    let index = phys.rsplit_once('/').and_then(|(_, tail)| tail.split_once(':')).and_then(|(_, n)| n.parse::<u8>().ok());
    match index {
        Some(i) => {
            let parent = dev.canonicalize().ok()?.parent()?.join("hidraw");
            let receiver = std::fs::read_dir(parent).ok()?.flatten().next()?.file_name();
            Some((format!("/dev/{}", receiver.to_string_lossy()), i))
        }
        None => Some((format!("/dev/{node}"), 0xFF)),
    }
}

struct Conn {
    f: File,
    dev: u8,
}

impl Conn {
    /// Sends a long HID++ 2.0 request and waits for its answer (None on error or timeout).
    fn call(&mut self, feature: u8, function: u8, params: &[u8]) -> Option<[u8; 16]> {
        let mut msg = [0u8; 20];
        msg[0] = LONG;
        msg[1] = self.dev;
        msg[2] = feature;
        msg[3] = (function & 0xF0) | SW_ID;
        msg[4..4 + params.len()].copy_from_slice(params);
        self.f.write_all(&msg).ok()?;
        let end = Instant::now() + Duration::from_millis(400);
        let mut buf = [0u8; 64];
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            let mut pfd = libc::pollfd { fd: self.f.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            if unsafe { libc::poll(&mut pfd, 1, left.as_millis() as i32) } <= 0 {
                return None;
            }
            let n = self.f.read(&mut buf).ok()?;
            if n < 20 || buf[0] != LONG || buf[1] != self.dev {
                continue; // other traffic on the receiver (mouse movement, other devices)
            }
            if buf[2] == 0xFF && buf[3] == feature {
                return None; // HID++ error for our request
            }
            if buf[2] == feature && buf[3] == msg[3] {
                let mut out = [0u8; 16];
                out.copy_from_slice(&buf[4..20]);
                return Some(out);
            }
        }
        None
    }

    fn feature_index(&mut self, id: u16) -> Option<u8> {
        let r = self.call(0, 0, &id.to_be_bytes())?;
        (r[0] != 0).then_some(r[0])
    }
}

/// Node, device index and feature index of each mouse already found, so a
/// periodic check costs two short requests.
static FOUND: Mutex<Option<HashMap<String, (String, u8, u8)>>> = Mutex::new(None);

fn find(ratbag_path: &str) -> Option<(Conn, u8)> {
    if let Some(&(ref node, dev, feat)) = FOUND.lock().ok()?.get_or_insert_with(HashMap::new).get(ratbag_path) {
        let f = OpenOptions::new().read(true).write(true).open(node).ok()?;
        return Some((Conn { f, dev }, feat));
    }
    let (node, dev) = locate(ratbag_path)?;
    let f = OpenOptions::new().read(true).write(true).open(&node).ok()?;
    let mut c = Conn { f, dev };
    // a second try: a wireless mouse that was asleep may miss the first request
    let feat = c.feature_index(ONBOARD_PROFILES).or_else(|| c.feature_index(ONBOARD_PROFILES))?;
    // in host mode the levels stored in the mouse are not in use
    if c.call(feat, GET_MODE, &[])?[0] != MODE_ONBOARD {
        return None;
    }
    FOUND.lock().ok()?.get_or_insert_with(HashMap::new).insert(ratbag_path.to_string(), (node, dev, feat));
    Some((c, feat))
}

/// Reads the active onboard profile and DPI level of a mouse known to ratbagd.
pub fn active(ratbag_path: &str) -> Option<Active> {
    let (mut c, feat) = find(ratbag_path)?;
    let Some(dpi) = c.call(feat, GET_CURRENT_DPI_INDEX, &[]) else {
        // asleep, turned off or paired again: look it up from scratch next time
        if let Ok(mut m) = FOUND.lock() {
            m.get_or_insert_with(HashMap::new).remove(ratbag_path);
        }
        return None;
    };
    let dpi = dpi[0] as usize;
    let profile = c.call(feat, GET_CURRENT_PROFILE, &[]).and_then(|r| (r[1] as usize).checked_sub(1));
    Some(Active { profile, dpi })
}

/// Marks the active profile and DPI level of `d` as the mouse reports them.
/// Returns true if something changed.
pub fn correct(d: &mut Device, a: Active) -> bool {
    let before = d.clone();
    if let Some(p) = a.profile.filter(|&p| p < d.profiles.len()) {
        for (i, x) in d.profiles.iter_mut().enumerate() {
            x.active = i == p;
        }
    }
    if let Some(p) = d.profiles.iter_mut().find(|p| p.active) {
        if a.dpi < p.resolutions.len() {
            for (i, r) in p.resolutions.iter_mut().enumerate() {
                r.active = i == a.dpi;
            }
        }
    }
    *d != before
}

/// The active state as `d` reports it (to compare with [`active`]).
pub fn state_of(d: &Device) -> Option<Active> {
    let pi = d.profiles.iter().position(|p| p.active)?;
    let dpi = d.profiles[pi].resolutions.iter().position(|r| r.active)?;
    Some(Active { profile: Some(pi), dpi })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads the real mouse (needs ratbagd and a Logitech mouse): `cargo test -- --ignored hidpp_read`
    #[test]
    #[ignore]
    fn hidpp_read() {
        let Ok(devs) = crate::ratbag::Bus::new().and_then(|b| b.devices()) else { return };
        for d in devs {
            println!("locate: {:?}", locate(&d.path));
            println!("{}: {:?} (ratbagd says {:?})", d.name, active(&d.path), state_of(&d));
        }
    }
}
