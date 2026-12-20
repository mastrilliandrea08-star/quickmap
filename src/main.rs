mod config;
mod engine;
mod ipc;
mod keys;
mod kde;
mod tray;
mod gui;
mod theme;
mod capture;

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
        // sblocca i modificatori tramite il servizio (utile da una scorciatoia)
        if !ipc::send("unstick") {
            eprintln!("quickmap: servizio non attivo");
        }
        return;
    }
    if has("--help") || has("-h") {
        println!("quickmap            avvia il servizio (tray) e apre la finestra\nquickmap --tray     avvia solo il servizio nel tray\nquickmap --gui      apre solo la finestra\nquickmap --unstick  sblocca Ctrl/Alt/Shift/Meta rimasti premuti");
        return;
    }

    // istanza unica: se il servizio c'è già, gli chiedo di aprire la finestra
    if ipc::send(if has("--tray") { "reload" } else { "show" }) {
        return;
    }

    // all'avvio da zero la rimappatura parte spenta: si accende dal tray o dalla finestra
    // (QM_KEEP_ENABLED lascia lo stato salvato, serve ai test)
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
            eprintln!("quickmap: tray non disponibile ({e})");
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
        Err(e) => eprintln!("quickmap: socket non disponibile ({e})"),
    }

    if !has("--tray") {
        tray::open_gui(&gui);
    }

    if let Err(e) = engine::run(rx, handle) {
        eprintln!("quickmap: errore del motore: {e}\nServe accesso a /dev/uinput e /dev/input (gruppo input).");
        std::process::exit(1);
    }
    let _ = std::fs::remove_file(ipc::socket_path());
    tray::close_gui(&gui);
}
