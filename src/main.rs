mod config;
mod engine;
mod ipc;
mod keys;
mod kde;
mod tray;
mod gui;
mod theme;
mod capture;
mod ratbag;
mod hidpp;

use ksni::blocking::TrayMethods;
use std::sync::{Arc, Mutex};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);

    if has("--gui") {
        gui::run();
        return;
    }
    if has("--unstick") {
        // release stuck modifiers through the service (handy from a keyboard shortcut)
        if !ipc::send("unstick") {
            eprintln!("quickmap: service not running");
        }
        return;
    }
    if has("--help") || has("-h") {
        println!("quickmap            start the service (tray) and open the window\nquickmap --tray     start only the tray service\nquickmap --gui      open only the window\nquickmap --unstick  release stuck Ctrl/Alt/Shift/Meta keys");
        return;
    }

    // single instance: if the service is already running, ask it to open the window
    if ipc::send(if has("--tray") { "reload" } else { "show" }) {
        return;
    }

    // on a fresh start remapping is off: it is turned on from the tray or the window
    // (QM_KEEP_ENABLED keeps the saved state, used by the tests)
    if std::env::var_os("QM_KEEP_ENABLED").is_none() {
        let mut cfg = config::load();
        if cfg.enabled {
            cfg.enabled = false;
            let _ = config::save(&cfg);
        }
    }

    let (handle, rx) = engine::channel();
    let gui: tray::Gui = Arc::new(Mutex::new(None));

    let tray = tray::Tray { cfg: config::load(), engine: handle.clone(), gui: gui.clone() };
    let tray_handle = match tray.spawn() {
        Ok(h) => Some(Arc::new(h)),
        Err(e) => {
            eprintln!("quickmap: tray not available ({e})");
            None
        }
    };

    match ipc::listen() {
        Ok(listener) => {
            let (h, g, th) = (handle.clone(), gui.clone(), tray_handle.clone());
            ipc::serve(listener, move |cmd| match cmd {
                "reload" => {
                    h.send(engine::Ctrl::Reload);
                    if let Some(t) = &th {
                        t.update(|t| t.cfg = config::load());
                    }
                }
                "pause" => h.send(engine::Ctrl::Pause),
                "resume" => h.send(engine::Ctrl::Resume),
                "unstick" => h.send(engine::Ctrl::Unstick),
                "show" => tray::open_gui(&g),
                _ => {}
            });
        }
        Err(e) => eprintln!("quickmap: socket not available ({e})"),
    }

    if !has("--tray") {
        tray::open_gui(&gui);
    }

    if let Err(e) = engine::run(rx, handle) {
        eprintln!("quickmap: engine error: {e}\nAccess to /dev/uinput and /dev/input is required (input group).");
        std::process::exit(1);
    }
    let _ = std::fs::remove_file(ipc::socket_path());
    tray::close_gui(&gui);
}
