//! Motore di rimappatura: un solo thread, poll() su tutti i mouse presi in carico.
//!
//! Il mouse fisico viene "grabbato" (EVIOCGRAB) solo se ha un profilo attivo;
//! gli eventi non rimappati sono inoltrati subito al dispositivo virtuale uinput
//! "QuickMap", quelli rimappati diventano tasti, macro o comandi.

use crate::config::{self, Action, Config, Macro};
use crate::keys;
use evdev::raw_stream::RawDevice;
use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, BusType, InputEvent, InputId, KeyCode, RelativeAxisCode};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const VIRTUAL_NAME: &str = "QuickMap";

/// Nome del dispositivo virtuale; i test ne usano uno diverso (QM_VIRTUAL_NAME)
/// per non confondersi con il servizio vero se è in esecuzione.
fn virtual_name() -> String {
    std::env::var("QM_VIRTUAL_NAME").unwrap_or_else(|_| VIRTUAL_NAME.into())
}

/// Dispositivi virtuali di QuickMap (anche quelli dei test): mai rimappati né catturati.
pub fn is_own_virtual(name: Option<&str>) -> bool {
    name.is_some_and(|n| n.starts_with(VIRTUAL_NAME))
}

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_REL: u16 = 2;
const EV_MSC: u16 = 4;
const SYN_REPORT: u16 = 0;
const SYN_DROPPED: u16 = 3;
const REL_HWHEEL: u16 = 6;
const REL_WHEEL: u16 = 8;
const REL_WHEEL_HI_RES: u16 = 11;
const REL_HWHEEL_HI_RES: u16 = 12;

pub enum Ctrl {
    Reload,
    /// Preme e rilascia tutti i modificatori: sblocca KWin se uno è rimasto "premuto".
    Unstick,
    Pause,
    Resume,
    Quit,
}

/// Canale verso il motore; sveglia il poll() con un eventfd.
#[derive(Clone)]
pub struct EngineHandle {
    tx: Sender<Ctrl>,
    wake: Arc<OwnedFd>,
}

impl EngineHandle {
    pub fn send(&self, c: Ctrl) {
        let _ = self.tx.send(c);
        let one: u64 = 1;
        unsafe { libc::write(self.wake.as_raw_fd(), &one as *const u64 as *const _, 8) };
    }
}

/// eventfd del motore e richiesta di uscita, usati dal gestore dei segnali.
static WAKE_FD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
static QUIT: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    QUIT.store(true, Ordering::SeqCst);
    let fd = WAKE_FD.load(Ordering::SeqCst);
    if fd >= 0 {
        let one: u64 = 1;
        unsafe { libc::write(fd, &one as *const u64 as *const _, 8) };
    }
}

/// SIGTERM/SIGINT/SIGHUP fanno uscire il motore in modo pulito (rilascia tasti e mouse).
fn install_signal_handlers(wake: RawFd) {
    WAKE_FD.store(wake, Ordering::SeqCst);
    for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        unsafe { libc::signal(sig, on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t) };
    }
}

pub fn channel() -> (EngineHandle, Receiver<Ctrl>) {
    let (tx, rx) = mpsc::channel();
    let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
    assert!(fd >= 0, "eventfd fallito");
    let wake = Arc::new(unsafe { OwnedFd::from_raw_fd(fd) });
    (EngineHandle { tx, wake }, rx)
}

type Out = Arc<Mutex<VirtualDevice>>;

fn create_virtual() -> std::io::Result<VirtualDevice> {
    let mut keys = AttributeSet::<KeyCode>::new();
    // Tastiera, tasti del mouse e tasti multimediali; niente joystick/gamepad
    // per non far classificare il dispositivo come controller.
    for c in (1u16..=248).chain(0x110..=0x117).chain(0x160..=0x21f).chain(0x224..=0x2bf) {
        keys.insert(KeyCode::new(c));
    }
    let mut rel = AttributeSet::<RelativeAxisCode>::new();
    for c in [0u16, 1, REL_HWHEEL, REL_WHEEL, REL_WHEEL_HI_RES, REL_HWHEEL_HI_RES] {
        rel.insert(RelativeAxisCode(c));
    }
    VirtualDevice::builder()?
        .name(&virtual_name())
        .input_id(InputId::new(BusType::BUS_VIRTUAL, 0x1d6b, 0x0514, 1))
        .with_keys(&keys)?
        .with_relative_axes(&rel)?
        .build()
}

pub fn set_nonblocking(fd: RawFd) -> std::io::Result<()> {
    let fl = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if fl < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, fl | libc::O_NONBLOCK) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

pub fn is_mouse(d: &RawDevice) -> bool {
    if is_own_virtual(d.name()) {
        return false;
    }
    let rel_ok = d
        .supported_relative_axes()
        .is_some_and(|r| r.contains(RelativeAxisCode::REL_X) && r.contains(RelativeAxisCode::REL_Y));
    rel_ok && d.supported_keys().is_some_and(|k| k.contains(KeyCode::BTN_LEFT))
}

pub fn event_paths() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir("/dev/input")
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("event")))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Nomi dei mouse collegati (senza duplicati).
pub fn list_mice() -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for p in event_paths() {
        if let Ok(d) = RawDevice::open(&p) {
            if is_mouse(&d) {
                let n = d.name().unwrap_or("Mouse").to_string();
                if !names.contains(&n) {
                    names.push(n);
                }
            }
        }
    }
    names
}

// ---------------------------------------------------------------- emissione

fn emit_key(out: &Out, code: u16, down: bool) {
    let mut o = out.lock().unwrap();
    if keys::is_wheel(code) {
        if !down {
            return;
        }
        let (axis, hi, v) = match code {
            keys::WHEEL_UP => (REL_WHEEL, REL_WHEEL_HI_RES, 1),
            keys::WHEEL_DOWN => (REL_WHEEL, REL_WHEEL_HI_RES, -1),
            keys::WHEEL_LEFT => (REL_HWHEEL, REL_HWHEEL_HI_RES, -1),
            _ => (REL_HWHEEL, REL_HWHEEL_HI_RES, 1),
        };
        let _ = o.emit(&[InputEvent::new(EV_REL, hi, v * 120), InputEvent::new(EV_REL, axis, v)]);
    } else {
        let _ = o.emit(&[InputEvent::new(EV_KEY, code, down as i32)]);
    }
}

fn press_keys(out: &Out, keys: &[u16]) {
    for &k in keys {
        emit_key(out, k, true);
    }
}

fn release_keys(out: &Out, keys: &[u16]) {
    for &k in keys.iter().rev() {
        emit_key(out, k, false);
    }
}

const MODIFIERS: [u16; 8] = [29, 97, 42, 54, 56, 100, 125, 126];

/// Preme tutti i modificatori e poi li rilascia: KWin aggiorna lo stato anche per
/// quelli rimasti "premuti" da un altro dispositivo. Premendoli insieme, il tasto
/// Meta non apre il menu delle applicazioni.
fn unstick(out: &Out) {
    for &k in &MODIFIERS {
        emit_key(out, k, true);
    }
    std::thread::sleep(Duration::from_millis(20));
    for &k in MODIFIERS.iter().rev() {
        emit_key(out, k, false);
    }
}

fn sleep_ms(ms: u32) {
    if ms > 0 {
        std::thread::sleep(Duration::from_millis(ms as u64));
    }
}

/// Esegue una macro in un thread suo; `running` va a false quando il tasto si rilascia.
fn play_macro(m: Arc<Macro>, running: Arc<AtomicBool>, out: Out) {
    std::thread::spawn(move || loop {
        let mut total = 0;
        for s in &m.steps {
            press_keys(&out, &s.keys);
            sleep_ms(s.hold);
            release_keys(&out, &s.keys);
            sleep_ms(s.delay);
            total += s.hold + s.delay;
        }
        if !m.repeat || !running.load(Ordering::Relaxed) {
            break;
        }
        if total == 0 {
            std::thread::sleep(Duration::from_millis(10));
        }
    });
}

fn run_command(cmd: &str) {
    use std::os::unix::process::CommandExt;
    let child = std::process::Command::new("sh")
        .arg("-c")
        .arg(cmd)
        .stdin(std::process::Stdio::null())
        .process_group(0)
        .spawn();
    if let Ok(mut c) = child {
        std::thread::spawn(move || {
            let _ = c.wait();
        });
    }
}

// ---------------------------------------------------------------- dispositivi

enum Act {
    Keys(Vec<u16>),
    Macro(Arc<Macro>),
    Command(String),
    Disabled,
}

struct Dev {
    path: PathBuf,
    dev: RawDevice,
    map: Vec<(u16, Act)>,
    /// Rotella mappata: (su, giù, sinistra, destra).
    wheel: [bool; 4],
    frame: Vec<InputEvent>,
    /// Trigger attualmente premuti (per rilasciare tutto se il dispositivo sparisce).
    pressed: Vec<u16>,
    /// Tasti inoltrati e ancora premuti.
    fwd_down: Vec<u16>,
    macros: Vec<(u16, Arc<AtomicBool>)>,
}

impl Dev {
    fn act(&self, code: u16) -> Option<usize> {
        self.map.iter().position(|(c, _)| *c == code)
    }

    fn trigger(&mut self, idx: usize, pressed: bool, out: &Out) {
        let code = self.map[idx].0;
        match &self.map[idx].1 {
            Act::Keys(k) => {
                if pressed {
                    press_keys(out, k)
                } else {
                    release_keys(out, k)
                }
            }
            Act::Macro(m) => {
                if pressed {
                    let flag = Arc::new(AtomicBool::new(true));
                    self.macros.push((code, flag.clone()));
                    play_macro(m.clone(), flag, out.clone());
                } else {
                    self.macros.retain(|(c, f)| {
                        if *c == code {
                            f.store(false, Ordering::Relaxed);
                        }
                        *c != code
                    });
                }
            }
            Act::Command(c) => {
                if pressed {
                    run_command(c)
                }
            }
            Act::Disabled => {}
        }
        if pressed {
            self.pressed.push(code);
        } else {
            self.pressed.retain(|&c| c != code);
        }
    }

    fn wheel(&mut self, code: u16, out: &Out) {
        if let Some(i) = self.act(code) {
            self.trigger(i, true, out);
            self.trigger(i, false, out);
        }
    }

    /// Legge ed elabora gli eventi disponibili. Restituisce false se il dispositivo è sparito.
    fn process(&mut self, out: &Out) -> bool {
        let events: Vec<InputEvent> = match self.dev.fetch_events() {
            Ok(it) => it.collect(),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return true,
            Err(_) => return false,
        };
        for ev in events {
            let (t, code, val) = (ev.event_type().0, ev.code(), ev.value());
            match t {
                EV_SYN => {
                    if code == SYN_REPORT {
                        if !self.frame.is_empty() {
                            let _ = out.lock().unwrap().emit(&self.frame);
                            self.frame.clear();
                        }
                    } else if code == SYN_DROPPED {
                        self.frame.clear();
                    }
                }
                EV_KEY => {
                    if val == 2 {
                        continue;
                    }
                    if let Some(i) = self.act(code) {
                        let pressed = val == 1;
                        // ignora rilasci senza pressione (tasto già giù al momento del grab)
                        if pressed || self.pressed.contains(&code) {
                            self.trigger(i, pressed, out);
                        }
                    } else {
                        if val == 1 {
                            self.fwd_down.push(code);
                        } else {
                            self.fwd_down.retain(|&c| c != code);
                        }
                        self.frame.push(ev);
                    }
                }
                EV_REL => {
                    let [up, down, left, right] = self.wheel;
                    match code {
                        REL_WHEEL if (val > 0 && up) || (val < 0 && down) => {
                            let c = if val > 0 { keys::WHEEL_UP } else { keys::WHEEL_DOWN };
                            for _ in 0..val.unsigned_abs() {
                                self.wheel(c, out);
                            }
                        }
                        REL_WHEEL_HI_RES if (val > 0 && up) || (val < 0 && down) => {}
                        REL_HWHEEL if (val < 0 && left) || (val > 0 && right) => {
                            let c = if val < 0 { keys::WHEEL_LEFT } else { keys::WHEEL_RIGHT };
                            for _ in 0..val.unsigned_abs() {
                                self.wheel(c, out);
                            }
                        }
                        REL_HWHEEL_HI_RES if (val < 0 && left) || (val > 0 && right) => {}
                        _ => self.frame.push(ev),
                    }
                }
                EV_MSC => {}
                _ => self.frame.push(ev),
            }
        }
        true
    }

    /// Ferma le macro e rilascia i tasti delle mappature (il mouse resta preso).
    fn release_mapped(&mut self, out: &Out) {
        for (_, f) in self.macros.drain(..) {
            f.store(false, Ordering::Relaxed);
        }
        for code in std::mem::take(&mut self.pressed) {
            if let Some(i) = self.act(code) {
                if let Act::Keys(k) = &self.map[i].1 {
                    release_keys(out, k);
                }
            }
        }
    }

    fn set_map(&mut self, map: Vec<(u16, Act)>) {
        let has = |c| map.iter().any(|(t, _)| *t == c);
        self.wheel = [has(keys::WHEEL_UP), has(keys::WHEEL_DOWN), has(keys::WHEEL_LEFT), has(keys::WHEEL_RIGHT)];
        self.map = map;
    }

    /// Rilascia tutto ciò che è rimasto premuto sul dispositivo virtuale.
    fn release_all(&mut self, out: &Out) {
        self.release_mapped(out);
        for code in std::mem::take(&mut self.fwd_down) {
            emit_key(out, code, false);
        }
        let _ = self.dev.ungrab();
    }
}

fn compile(cfg: &Config, name: &str) -> Vec<(u16, Act)> {
    let Some(p) = cfg.profiles.iter().find(|p| p.active && p.device == name) else {
        return Vec::new();
    };
    p.mappings
        .iter()
        .filter_map(|m| {
            let a = match &m.action {
                Action::Keys { keys } if keys.is_empty() => return None,
                Action::Keys { keys } => Act::Keys(keys.clone()),
                Action::Macro { id } => Act::Macro(Arc::new(cfg.macro_by_id(*id)?.clone())),
                Action::Command { cmd } if cmd.trim().is_empty() => return None,
                Action::Command { cmd } => Act::Command(cmd.clone()),
                Action::Disabled => Act::Disabled,
            };
            Some((m.trigger, a))
        })
        .collect()
}

struct Engine {
    cfg: Config,
    devs: Vec<Dev>,
    /// Dispositivi già esaminati: Some(nome) se è un mouse, None altrimenti.
    /// Aprire un nodo evdev costa 4-16 ms: senza questa cache ogni ricarica
    /// della config riaprirebbe tutto e bloccherebbe il cursore per ~200 ms.
    known: std::collections::HashMap<PathBuf, Option<String>>,
    /// Nodo del dispositivo virtuale (es. "event31"), per copiarvi le impostazioni di KDE.
    virt_sys: Option<String>,
    paused: bool,
    out: Out,
}

fn sys_name(p: &Path) -> Option<String> {
    p.file_name().and_then(|n| n.to_str()).map(String::from)
}

impl Engine {
    /// Copia accelerazione e scorrimento di KDE dal mouse fisico al dispositivo virtuale.
    fn sync_kde(&self, path: &Path) {
        if let (Some(from), Some(to)) = (sys_name(path), self.virt_sys.clone()) {
            crate::kde::sync_async(from, to);
        }
    }

    fn clear(&mut self) {
        for mut d in self.devs.drain(..) {
            d.release_all(&self.out);
        }
    }

    /// Ricarica la configurazione. I mouse che restano rimappati non vengono
    /// rilasciati e ripresi: cambia solo la tabella delle mappature.
    fn rebuild(&mut self) {
        self.cfg = config::load();
        if self.paused || !self.cfg.enabled {
            self.clear();
            return;
        }
        let mut i = 0;
        while i < self.devs.len() {
            let name = self.devs[i].dev.name().unwrap_or("").to_string();
            let map = compile(&self.cfg, &name);
            let d = &mut self.devs[i];
            d.release_mapped(&self.out);
            if map.is_empty() {
                let mut d = self.devs.remove(i);
                d.release_all(&self.out);
                eprintln!("quickmap: rilascio {name}");
            } else {
                d.set_map(map);
                let p = d.path.clone();
                self.sync_kde(&p);
                i += 1;
            }
        }
        for p in event_paths() {
            self.try_open(&p);
        }
    }

    fn try_open(&mut self, path: &Path) {
        if self.paused || !self.cfg.enabled || self.devs.iter().any(|d| d.path == path) {
            return;
        }
        let name = match self.known.get(path) {
            Some(None) => return, // non è un mouse
            Some(Some(n)) => n.clone(),
            None => {
                let Ok(d) = RawDevice::open(path) else { return };
                let n = is_mouse(&d).then(|| d.name().unwrap_or("").to_string());
                self.known.insert(path.to_path_buf(), n.clone());
                match n {
                    Some(n) => n,
                    None => return,
                }
            }
        };
        let map = compile(&self.cfg, &name);
        if map.is_empty() {
            return;
        }
        let Ok(mut dev) = RawDevice::open(path) else {
            self.known.remove(path);
            return;
        };
        if set_nonblocking(dev.as_raw_fd()).is_err() {
            return;
        }
        if let Err(e) = dev.grab() {
            eprintln!("quickmap: impossibile prendere {name}: {e}");
            return;
        }
        eprintln!("quickmap: rimappo {name} ({})", path.display());
        let mut d = Dev {
            path: path.to_path_buf(),
            dev,
            map: Vec::new(),
            wheel: [false; 4],
            frame: Vec::with_capacity(16),
            pressed: Vec::new(),
            fwd_down: Vec::new(),
            macros: Vec::new(),
        };
        d.set_map(map);
        self.sync_kde(path);
        self.devs.push(d);
    }
}

fn pollfd(fd: RawFd) -> libc::pollfd {
    libc::pollfd { fd, events: libc::POLLIN, revents: 0 }
}

/// Ciclo principale del motore (blocca il thread chiamante).
pub fn run(rx: Receiver<Ctrl>, handle: EngineHandle) -> std::io::Result<()> {
    let mut vdev = create_virtual()?;
    let virt_sys = vdev
        .enumerate_dev_nodes_blocking()
        .ok()
        .and_then(|mut it| it.find_map(|p| p.ok()))
        .and_then(|p| sys_name(&p));
    let out: Out = Arc::new(Mutex::new(vdev));
    let mut eng =
        Engine { cfg: Config::default(), devs: Vec::new(), known: Default::default(), virt_sys, paused: false, out };
    install_signal_handlers(handle.wake.as_raw_fd());
    eng.rebuild();

    let mut ino = inotify::Inotify::init()?;
    ino.watches()
        .add("/dev/input", inotify::WatchMask::CREATE | inotify::WatchMask::ATTRIB | inotify::WatchMask::DELETE)?;
    let mut buf = [0u8; 4096];
    let mut fds: Vec<libc::pollfd> = Vec::new();

    loop {
        fds.clear();
        fds.push(pollfd(handle.wake.as_raw_fd()));
        fds.push(pollfd(ino.as_raw_fd()));
        fds.extend(eng.devs.iter().map(|d| pollfd(d.dev.as_raw_fd())));
        let r = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, -1) };
        if r < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(std::io::Error::last_os_error());
        }

        // eventi dei mouse prima di tutto: latenza minima
        let mut gone = Vec::new();
        for (i, pfd) in fds[2..].iter().enumerate() {
            if pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
                gone.push(i);
            } else if pfd.revents & libc::POLLIN != 0 && !eng.devs[i].process(&eng.out) {
                gone.push(i);
            }
        }
        for i in gone.into_iter().rev() {
            let mut d = eng.devs.remove(i);
            eprintln!("quickmap: {} scollegato", d.path.display());
            d.release_all(&eng.out);
        }

        if fds[1].revents & libc::POLLIN != 0 {
            let mut new_paths = Vec::new();
            if let Ok(events) = ino.read_events(&mut buf) {
                for e in events {
                    if let Some(n) = e.name.and_then(|n| n.to_str()) {
                        if n.starts_with("event") {
                            let p = Path::new("/dev/input").join(n);
                            // nodo nuovo, cambiato o rimosso: va riesaminato
                            eng.known.remove(&p);
                            if !e.mask.contains(inotify::EventMask::DELETE) {
                                new_paths.push(p);
                            }
                        }
                    }
                }
            }
            for p in new_paths {
                eng.try_open(&p);
            }
        }

        if fds[0].revents & libc::POLLIN != 0 {
            let mut v: u64 = 0;
            unsafe { libc::read(handle.wake.as_raw_fd(), &mut v as *mut u64 as *mut _, 8) };
            if QUIT.load(Ordering::SeqCst) {
                eng.clear();
                return Ok(());
            }
            while let Ok(c) = rx.try_recv() {
                match c {
                    Ctrl::Reload => eng.rebuild(),
                    Ctrl::Unstick => unstick(&eng.out),
                    Ctrl::Pause => {
                        eng.paused = true;
                        eng.clear();
                    }
                    Ctrl::Resume => {
                        eng.paused = false;
                        eng.rebuild();
                    }
                    Ctrl::Quit => {
                        eng.clear();
                        return Ok(());
                    }
                }
            }
        }
    }
}
