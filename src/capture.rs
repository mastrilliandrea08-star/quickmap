//! Lettura diretta da evdev per la finestra: impara un tasto del mouse,
//! registra combinazioni o macro intere dalla tastiera (senza grab).

use crate::engine::{event_paths, is_mouse, set_nonblocking, VIRTUAL_NAME};
use crate::keys;
use evdev::raw_stream::RawDevice;
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::SystemTime;

pub enum CapEvent {
    /// Tasti tenuti finora nella combinazione in corso.
    Preview(Vec<u16>),
    /// Combinazione completata (tutti i tasti rilasciati).
    Chord { keys: Vec<u16>, start: SystemTime, end: SystemTime },
}

/// Ferma la cattura quando viene eliminato.
pub struct Capture(Arc<AtomicBool>);

impl Drop for Capture {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn is_keyboard_code(code: u16) -> bool {
    // esclude tutti i BTN_* (mouse, joystick, touch)
    code < 0x100 || code >= 0x160
}

fn spawn(
    devices: Vec<RawDevice>,
    mut on_event: impl FnMut(u16, u16, i32, SystemTime) -> bool + Send + 'static,
) -> Capture {
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    std::thread::spawn(move || {
        let mut devices = devices;
        for d in &devices {
            let _ = set_nonblocking(d.as_raw_fd());
        }
        let mut fds: Vec<libc::pollfd> = devices
            .iter()
            .map(|d| libc::pollfd { fd: d.as_raw_fd(), events: libc::POLLIN, revents: 0 })
            .collect();
        while !s.load(Ordering::Relaxed) {
            let r = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, 100) };
            if r <= 0 {
                continue;
            }
            for (i, pfd) in fds.iter_mut().enumerate() {
                if pfd.revents & libc::POLLIN == 0 {
                    continue;
                }
                pfd.revents = 0;
                let evs: Vec<_> = match devices[i].fetch_events() {
                    Ok(it) => it.collect(),
                    Err(_) => continue,
                };
                for ev in evs {
                    if s.load(Ordering::Relaxed) {
                        return;
                    }
                    if !on_event(ev.event_type().0, ev.code(), ev.value(), ev.timestamp()) {
                        s.store(true, Ordering::Relaxed);
                        return;
                    }
                }
            }
        }
    });
    Capture(stop)
}

/// Aspetta il primo tasto del mouse (escluso il sinistro) o uno scatto di rotella.
pub fn learn_mouse(device: &str, cb: impl Fn(u16) + Send + 'static) -> Capture {
    let devices: Vec<RawDevice> = event_paths()
        .into_iter()
        .filter_map(|p| RawDevice::open(p).ok())
        .filter(|d| is_mouse(d) && (device.is_empty() || d.name() == Some(device)))
        .collect();
    spawn(devices, move |t, code, val, _| {
        let hit = match (t, code) {
            (1, c) if val == 1 && keys::is_mouse_button(c) && c != keys::BTN_LEFT => Some(c),
            (2, 8) if val > 0 => Some(keys::WHEEL_UP),
            (2, 8) if val < 0 => Some(keys::WHEEL_DOWN),
            (2, 6) if val < 0 => Some(keys::WHEEL_LEFT),
            (2, 6) if val > 0 => Some(keys::WHEEL_RIGHT),
            _ => None,
        };
        match hit {
            Some(c) => {
                cb(c);
                false
            }
            None => true,
        }
    })
}

/// Registra combinazioni dalla tastiera. Con `continuous` continua finché non viene fermata.
pub fn chords(continuous: bool, cb: impl Fn(CapEvent) + Send + 'static) -> Capture {
    let devices: Vec<RawDevice> = event_paths()
        .into_iter()
        .filter_map(|p| RawDevice::open(p).ok())
        .filter(|d| d.name() != Some(VIRTUAL_NAME) && d.supported_keys().is_some_and(|k| k.iter().any(|c| is_keyboard_code(c.0))))
        .collect();
    let mut held: Vec<u16> = Vec::new();
    let mut chord: Vec<u16> = Vec::new();
    let mut start = SystemTime::now();
    spawn(devices, move |t, code, val, ts| {
        if t != 1 || val == 2 || !is_keyboard_code(code) {
            return true;
        }
        if val == 1 {
            if held.is_empty() {
                chord.clear();
                start = ts;
            }
            if !held.contains(&code) {
                held.push(code);
            }
            if !chord.contains(&code) {
                chord.push(code);
            }
            cb(CapEvent::Preview(chord.clone()));
        } else {
            if !held.contains(&code) {
                return true; // rilascio di un tasto premuto prima della cattura
            }
            held.retain(|&c| c != code);
            if held.is_empty() && !chord.is_empty() {
                cb(CapEvent::Chord { keys: std::mem::take(&mut chord), start, end: ts });
                return continuous;
            }
        }
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use evdev::uinput::VirtualDevice;
    use evdev::{AttributeSet, InputEvent, KeyCode, RelativeAxisCode};
    use std::sync::mpsc;
    use std::time::Duration;

    fn key(d: &mut VirtualDevice, c: u16, v: i32) {
        d.emit(&[InputEvent::new(1, c, v)]).unwrap();
    }

    /// Tastiera virtuale: combinazioni e registrazione continua (usa solo F21-F24).
    #[test]
    #[ignore = "richiede /dev/uinput"]
    fn chords_from_virtual_keyboard() {
        let mut keys = AttributeSet::<KeyCode>::new();
        for c in [29u16, 42, 191, 192, 193, 194] {
            keys.insert(KeyCode::new(c));
        }
        let mut kb = VirtualDevice::builder().unwrap().name("QMTest Keyboard").with_keys(&keys).unwrap().build().unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let (tx, rx) = mpsc::channel();
        let cap = chords(true, move |e| {
            if let CapEvent::Chord { keys, start, end } = e {
                tx.send((keys, end.duration_since(start).unwrap().as_millis(), start)).unwrap();
            }
        });
        std::thread::sleep(Duration::from_millis(300));
        // Shift+F24 tenuti ~80 ms, poi pausa 100 ms, poi F23 ~40 ms
        key(&mut kb, 42, 1);
        key(&mut kb, 194, 1);
        std::thread::sleep(Duration::from_millis(80));
        key(&mut kb, 194, 0);
        key(&mut kb, 42, 0);
        std::thread::sleep(Duration::from_millis(100));
        key(&mut kb, 193, 1);
        std::thread::sleep(Duration::from_millis(40));
        key(&mut kb, 193, 0);
        let a = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let b = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        drop(cap);
        assert_eq!(a.0, vec![42, 194]);
        assert_eq!(b.0, vec![193]);
        assert!((75..=95).contains(&a.1), "durata {}", a.1);
        assert!((35..=55).contains(&b.1), "durata {}", b.1);
        let gap = b.2.duration_since(a.2).unwrap().as_millis() - a.1;
        assert!((95..=120).contains(&gap), "pausa {gap}");
    }

    /// Mouse virtuale: il primo tasto (non sinistro) viene riconosciuto.
    #[test]
    #[ignore = "richiede /dev/uinput"]
    fn learn_from_virtual_mouse() {
        let mut keys = AttributeSet::<KeyCode>::new();
        for c in [0x110u16, 0x111, 0x113] {
            keys.insert(KeyCode::new(c));
        }
        let mut rel = AttributeSet::<RelativeAxisCode>::new();
        rel.insert(RelativeAxisCode::REL_X);
        rel.insert(RelativeAxisCode::REL_Y);
        rel.insert(RelativeAxisCode::REL_WHEEL);
        let mut m = VirtualDevice::builder()
            .unwrap()
            .name("QMTest Learn Mouse")
            .with_keys(&keys)
            .unwrap()
            .with_relative_axes(&rel)
            .unwrap()
            .build()
            .unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let (tx, rx) = mpsc::channel();
        let _cap = learn_mouse("QMTest Learn Mouse", move |c| tx.send(c).unwrap());
        std::thread::sleep(Duration::from_millis(300));
        key(&mut m, 0x110, 1); // sinistro: ignorato
        key(&mut m, 0x110, 0);
        key(&mut m, 0x113, 1);
        key(&mut m, 0x113, 0);
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), 0x113);
    }
}
