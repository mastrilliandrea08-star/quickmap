//! Icona nel system tray (StatusNotifierItem, nativo su KDE Plasma).

use crate::config::{self, Config};
use crate::engine::{Ctrl, EngineHandle};
use std::sync::{Arc, Mutex};

pub struct Tray {
    pub cfg: Config,
    pub engine: EngineHandle,
    pub gui: Gui,
}

/// PID della finestra aperta (None se chiusa).
pub type Gui = Arc<Mutex<Option<u32>>>;

pub fn open_gui(gui: &Gui) {
    let mut g = gui.lock().unwrap();
    if g.is_some() {
        return; // già aperta
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let Ok(mut child) = std::process::Command::new(exe).arg("--gui").spawn() else { return };
    let pid = child.id();
    *g = Some(pid);
    // raccoglie il processo appena la finestra si chiude (niente zombie)
    let gui = gui.clone();
    std::thread::spawn(move || {
        let _ = child.wait();
        let mut g = gui.lock().unwrap();
        if *g == Some(pid) {
            *g = None;
        }
    });
}

/// Chiude la finestra se è aperta.
pub fn close_gui(gui: &Gui) {
    if let Some(pid) = *gui.lock().unwrap() {
        unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) };
    }
}

impl Tray {
    fn apply(&mut self) {
        let _ = config::save(&self.cfg);
        self.engine.send(Ctrl::Reload);
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "quickmap".into()
    }
    fn title(&self) -> String {
        "QuickMap".into()
    }
    fn icon_name(&self) -> String {
        "input-mouse".into()
    }
    fn overlay_icon_name(&self) -> String {
        let any = self.cfg.enabled && self.cfg.profiles.iter().any(|p| p.active);
        if any { String::new() } else { "media-playback-pause".into() }
    }
    fn category(&self) -> ksni::Category {
        ksni::Category::Hardware
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        let active: Vec<&str> = self
            .cfg
            .profiles
            .iter()
            .filter(|p| p.active)
            .map(|p| p.name.as_str())
            .collect();
        let description = if !self.cfg.enabled {
            "Rimappatura disattivata".to_string()
        } else if active.is_empty() {
            "Nessun profilo attivo".to_string()
        } else {
            format!("Attivi: {}", active.join(", "))
        };
        ksni::ToolTip { title: "QuickMap".into(), description, icon_name: "input-mouse".into(), ..Default::default() }
    }
    fn activate(&mut self, _x: i32, _y: i32) {
        open_gui(&self.gui);
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;
        let mut items: Vec<ksni::MenuItem<Self>> = vec![
            CheckmarkItem {
                label: "Rimappatura attiva".into(),
                checked: self.cfg.enabled,
                activate: Box::new(|t: &mut Self| {
                    t.cfg.enabled = !t.cfg.enabled;
                    t.apply();
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
        ];
        if self.cfg.profiles.is_empty() {
            items.push(StandardItem { label: "Nessun profilo salvato".into(), enabled: false, ..Default::default() }.into());
        }
        for (i, p) in self.cfg.profiles.iter().enumerate() {
            items.push(
                CheckmarkItem {
                    label: if p.device.is_empty() { p.name.clone() } else { format!("{}  —  {}", p.name, p.device) },
                    checked: p.active,
                    enabled: self.cfg.enabled,
                    activate: Box::new(move |t: &mut Self| {
                        let on = !t.cfg.profiles[i].active;
                        let dev = t.cfg.profiles[i].device.clone();
                        if on {
                            // un solo profilo attivo per mouse
                            for p in t.cfg.profiles.iter_mut().filter(|p| p.device == dev) {
                                p.active = false;
                            }
                        }
                        t.cfg.profiles[i].active = on;
                        t.apply();
                    }),
                    ..Default::default()
                }
                .into(),
            );
        }
        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: "Apri QuickMap…".into(),
                icon_name: "configure".into(),
                activate: Box::new(|t: &mut Self| open_gui(&t.gui)),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            StandardItem {
                label: "Sblocca tasti".into(),
                icon_name: "edit-clear".into(),
                activate: Box::new(|t: &mut Self| t.engine.send(Ctrl::Unstick)),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            StandardItem {
                label: "Esci".into(),
                icon_name: "application-exit".into(),
                activate: Box::new(|t: &mut Self| {
                    close_gui(&t.gui);
                    t.engine.send(Ctrl::Quit);
                }),
                ..Default::default()
            }
            .into(),
        );
        items
    }
}
