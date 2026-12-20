//! Settings window (a separate process, opened only when needed).

use crate::capture::{self, CapEvent, Capture};
use crate::config::{self, Action, Config, Macro, Mapping, Profile, Step};
use crate::{engine, ipc, keys, theme};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::sync::mpsc::Sender;
use std::time::{Duration, SystemTime};

slint::include_modules!();

mod device;

#[derive(Clone, Copy, PartialEq)]
enum Target {
    None,
    Learn,
    MappingKeys(usize),
    StepAdd,
    StepReplace(usize),
    Record,
    /// Keys for a button stored in the mouse (Device page).
    ObKeys(usize),
}

struct State {
    cfg: Config,
    profile: Option<usize>,
    macro_idx: Option<usize>,
    devices: Vec<String>,
    capture: Option<Capture>,
    target: Target,
    last_end: Option<SystemTime>,
    file_mtime: Option<SystemTime>,
    /// The configuration as last saved (JSON): the window has unsaved changes
    /// only when the current one differs from it.
    saved: String,
    /// Unsaved changes (the service does not see them until Apply is pressed).
    dirty: bool,
    ipc: Sender<&'static str>,
    /// Mice and their onboard settings (Device page).
    dev: device::DevState,
}

thread_local! {
    static ST: RefCell<Option<State>> = const { RefCell::new(None) };
    static UI: RefCell<Option<slint::Weak<AppWindow>>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    ST.with(|s| f(s.borrow_mut().as_mut().expect("state")))
}

fn win() -> AppWindow {
    UI.with(|u| u.borrow().as_ref().and_then(|w| w.upgrade())).expect("window")
}

fn ss(s: impl AsRef<str>) -> SharedString {
    SharedString::from(s.as_ref())
}

fn strings(v: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(v.into_iter().map(SharedString::from).collect::<Vec<_>>()))
}

fn mtime() -> Option<SystemTime> {
    std::fs::metadata(config::path()).and_then(|m| m.modified()).ok()
}

/// Puts modifiers before the other keys (Ctrl + Shift + C).
fn sort_combo(mut k: Vec<u16>) -> Vec<u16> {
    k.sort_by_key(|&c| !keys::is_modifier(c));
    k
}

// ------------------------------------------------------------------ saving

fn snapshot(cfg: &Config) -> String {
    serde_json::to_string(cfg).unwrap_or_default()
}

/// Recomputes the unsaved-changes flag by comparing with the saved configuration.
fn update_dirty() {
    let v = with(|s| {
        s.dirty = snapshot(&s.cfg) != s.saved || s.dev.dirty();
        s.dirty
    });
    win().global::<App>().set_dirty(v);
}

/// Takes the current configuration as the saved one.
fn mark_saved() {
    with(|s| s.saved = snapshot(&s.cfg));
    update_dirty();
}

/// Writes the configuration and notifies the service, and writes the pending
/// onboard settings to the mice. Returns false if saving the configuration fails.
fn save() -> bool {
    device::apply_all();
    let ok = with(|s| {
        if snapshot(&s.cfg) == s.saved {
            return true;
        }
        let ok = config::save(&s.cfg).is_ok();
        if ok {
            s.file_mtime = mtime();
            let _ = s.ipc.send("reload");
        }
        ok
    });
    if ok {
        mark_saved();
    }
    ok
}

/// After a change: it stays in the window until Apply is pressed.
fn save_soon() {
    update_dirty();
}

/// Discards the changes and reloads the saved configuration.
fn revert() {
    with(|s| {
        s.cfg = config::load();
        s.file_mtime = mtime();
    });
    device::revert();
    mark_saved();
    refresh_all();
}

// ------------------------------------------------------------------ UI refresh

fn refresh_profiles() {
    let ui = win();
    let app = ui.global::<App>();
    with(|s| {
        if s.profile.is_some_and(|i| i >= s.cfg.profiles.len()) || (s.profile.is_none() && !s.cfg.profiles.is_empty()) {
            s.profile = if s.cfg.profiles.is_empty() { None } else { Some(0) };
        }
        app.set_enabled(s.cfg.enabled);
        app.set_profiles(strings(s.cfg.profiles.iter().map(|p| {
            if p.active { format!("{}  ●", p.name) } else { p.name.clone() }
        })));
        app.set_profile(s.profile.map_or(-1, |i| i as i32));
        let p = s.profile.map(|i| &s.cfg.profiles[i]);
        app.set_profile_name(ss(p.map_or("", |p| p.name.as_str())));
        app.set_profile_active(p.is_some_and(|p| p.active));

        let mut devs = s.devices.clone();
        if let Some(p) = p {
            if !p.device.is_empty() && !devs.contains(&p.device) {
                devs.push(p.device.clone());
            }
        }
        let labels: Vec<String> = devs
            .iter()
            .map(|d| if s.devices.contains(d) { d.clone() } else { format!("{d} (disconnected)") })
            .collect();
        app.set_device(p.and_then(|p| devs.iter().position(|d| *d == p.device)).map_or(-1, |i| i as i32));
        app.set_devices(strings(labels));
    });
    refresh_mappings();
}

fn refresh_mappings() {
    let ui = win();
    let app = ui.global::<App>();
    with(|s| {
        let rows: Vec<MappingRow> = s
            .profile
            .map(|i| &s.cfg.profiles[i].mappings)
            .into_iter()
            .flatten()
            .map(|m| {
                let mut r = MappingRow { trigger: ss(keys::name(m.trigger)), kind: 0, keys: ss(""), macro_index: -1, command: ss("") };
                match &m.action {
                    Action::Keys { keys: k } => r.keys = ss(keys::combo_name(k)),
                    Action::Macro { id } => {
                        r.kind = 1;
                        r.macro_index = s.cfg.macros.iter().position(|x| x.id == *id).map_or(-1, |i| i as i32);
                    }
                    Action::Command { cmd } => {
                        r.kind = 2;
                        r.command = ss(cmd);
                    }
                    Action::Disabled => r.kind = 3,
                }
                r
            })
            .collect();
        app.set_mappings(ModelRc::new(VecModel::from(rows)));
    });
}

fn step_row(st: &Step) -> StepRow {
    StepRow { keys: ss(keys::combo_name(&st.keys)), hold: st.hold as i32, delay: st.delay as i32 }
}

fn refresh_macros() {
    let ui = win();
    let app = ui.global::<App>();
    with(|s| {
        if s.macro_idx.is_some_and(|i| i >= s.cfg.macros.len()) {
            s.macro_idx = s.cfg.macros.len().checked_sub(1);
        }
        app.set_macro_names(strings(s.cfg.macros.iter().map(|m| m.name.clone())));
        app.set_macro(s.macro_idx.map_or(-1, |i| i as i32));
        let m = s.macro_idx.map(|i| &s.cfg.macros[i]);
        app.set_macro_name(ss(m.map_or("", |m| m.name.as_str())));
        app.set_macro_repeat(m.is_some_and(|m| m.repeat));
        let rows: Vec<StepRow> = m.map(|m| m.steps.iter().map(step_row).collect()).unwrap_or_default();
        app.set_steps(ModelRc::new(VecModel::from(rows)));
    });
    refresh_total();
}

fn refresh_total() {
    let ui = win();
    with(|s| {
        let txt = s.macro_idx.map(|i| &s.cfg.macros[i]).map_or(String::new(), |m| {
            let t: u32 = m.steps.iter().map(|x| x.hold + x.delay).sum();
            let n = m.steps.len();
            format!("{n} {} · total duration {t} ms", if n == 1 { "step" } else { "steps" })
        });
        ui.global::<App>().set_macro_total(ss(txt));
    });
}

fn refresh_all() {
    refresh_profiles();
    refresh_macros();
}

// ------------------------------------------------------------------ capture

fn stop_capture() {
    let was_learn = with(|s| {
        s.capture = None;
        let t = s.target;
        s.target = Target::None;
        t == Target::Learn
    });
    if was_learn {
        with(|s| {
            let _ = s.ipc.send("resume");
        });
    }
    let ui = win();
    ui.global::<App>().set_capture_mode(0);
    ui.global::<App>().set_capture_preview(ss(""));
}

fn start_capture(target: Target) {
    stop_capture();
    let ui = win();
    let app = ui.global::<App>();
    let weak = ui.as_weak();
    let cap = match target {
        Target::Learn => {
            let dev = with(|s| {
                let _ = s.ipc.send("pause");
                s.profile.map(|i| s.cfg.profiles[i].device.clone()).unwrap_or_default()
            });
            app.set_capture_mode(1);
            capture::learn_mouse(&dev, move |code| {
                let _ = weak.upgrade_in_event_loop(move |_| on_learned(code));
            })
        }
        Target::Record => {
            app.set_capture_mode(3);
            with(|s| s.last_end = None);
            capture::chords(true, move |ev| {
                let _ = weak.upgrade_in_event_loop(move |_| on_chord(ev));
            })
        }
        _ => {
            app.set_capture_mode(2);
            capture::chords(false, move |ev| {
                let _ = weak.upgrade_in_event_loop(move |_| on_chord(ev));
            })
        }
    };
    with(|s| {
        s.capture = Some(cap);
        s.target = target;
    });
    ui.invoke_focus_catcher();
}

fn on_learned(code: u16) {
    if with(|s| s.target) != Target::Learn {
        return;
    }
    stop_capture();
    with(|s| {
        if let Some(p) = s.profile {
            let maps = &mut s.cfg.profiles[p].mappings;
            if !maps.iter().any(|m| m.trigger == code) {
                maps.push(Mapping { trigger: code, action: Action::Keys { keys: Vec::new() } });
            }
        }
    });
    refresh_mappings();
    save_soon();
}

fn on_chord(ev: CapEvent) {
    let target = with(|s| s.target);
    let ui = win();
    let app = ui.global::<App>();
    match ev {
        CapEvent::Preview(k) => {
            let txt = keys::combo_name(&k);
            app.set_capture_preview(ss(if target == Target::Record { format!("● {txt}") } else { txt }));
        }
        CapEvent::Chord { keys: k, start, end } => match target {
            Target::MappingKeys(i) => {
                stop_capture();
                with(|s| {
                    if let Some(m) = s.profile.and_then(|p| s.cfg.profiles[p].mappings.get_mut(i)) {
                        m.action = Action::Keys { keys: sort_combo(k) };
                    }
                });
                refresh_mappings();
                save_soon();
            }
            Target::ObKeys(i) => {
                stop_capture();
                device::on_chord(i, k);
            }
            Target::StepAdd | Target::StepReplace(_) => {
                stop_capture();
                with(|s| {
                    if let Some(m) = s.macro_idx.map(|i| &mut s.cfg.macros[i]) {
                        match target {
                            Target::StepReplace(j) if j < m.steps.len() => m.steps[j].keys = k,
                            _ => m.steps.push(Step { keys: k, hold: 50, delay: 50 }),
                        }
                    }
                });
                refresh_macros();
                save_soon();
            }
            Target::Record => {
                let ms = |a: SystemTime, b: SystemTime| b.duration_since(a).map_or(0, |d| d.as_millis() as u32);
                let row = with(|s| {
                    let last_end = s.last_end.replace(end);
                    let m = &mut s.cfg.macros[s.macro_idx?];
                    if let (Some(prev), Some(le)) = (m.steps.last_mut(), last_end) {
                        prev.delay = ms(le, start);
                    }
                    let st = Step { keys: k, hold: ms(start, end).max(1), delay: 0 };
                    m.steps.push(st.clone());
                    Some(st)
                });
                // only update the last row and append the new one: no list rebuild
                if let Some(st) = row {
                    let steps = app.get_steps();
                    if let Some(vm) = steps.as_any().downcast_ref::<VecModel<StepRow>>() {
                        let n = vm.row_count();
                        if n > 0 {
                            let prev = with(|s| s.cfg.macros[s.macro_idx.unwrap()].steps[n - 1].clone());
                            vm.set_row_data(n - 1, step_row(&prev));
                        }
                        vm.push(step_row(&st));
                    }
                    app.set_capture_preview(ss(""));
                    refresh_total();
                }
            }
            _ => {}
        },
    }
}

// ------------------------------------------------------------------ callback

fn connect(ui: &AppWindow) {
    let app = ui.global::<App>();

    // the master switch acts immediately but only saves itself:
    // other pending changes still need Save
    app.on_set_enabled(|v| {
        with(|s| {
            s.cfg.enabled = v;
            if let Ok(mut saved) = serde_json::from_str::<Config>(&s.saved) {
                saved.enabled = v;
                s.saved = snapshot(&saved);
            }
            let mut disk = config::load();
            disk.enabled = v;
            if config::save(&disk).is_ok() {
                s.file_mtime = mtime();
                let _ = s.ipc.send("reload");
            }
        });
        win().global::<App>().set_enabled(v);
    });
    app.on_save(|| {
        save();
    });
    app.on_revert(revert);
    app.on_close_cancel(|| win().global::<App>().set_confirm_close(false));
    app.on_close_discard(|| {
        with(|s| s.dirty = false);
        let ui = win();
        ui.global::<App>().set_confirm_close(false);
        let _ = ui.hide();
    });
    app.on_close_save(|| {
        let ui = win();
        ui.global::<App>().set_confirm_close(false);
        if save() {
            let _ = ui.hide();
        }
    });

    // profiles
    device::connect(&app);

    app.on_new_profile(|| {
        with(|s| {
            let n = s.cfg.profiles.len() + 1;
            let device = s.devices.first().cloned().unwrap_or_default();
            for p in s.cfg.profiles.iter_mut().filter(|p| p.device == device) {
                p.active = false;
            }
            s.cfg.profiles.push(Profile { name: format!("Profile {n}"), device, active: true, mappings: Vec::new() });
            s.profile = Some(s.cfg.profiles.len() - 1);
        });
        refresh_profiles();
        save_soon();
    });
    app.on_delete_profile(|| {
        with(|s| {
            if let Some(i) = s.profile {
                s.cfg.profiles.remove(i);
                s.profile = if s.cfg.profiles.is_empty() { None } else { Some(i.saturating_sub(1)) };
            }
        });
        refresh_profiles();
        save_soon();
    });
    app.on_select_profile(|i| {
        with(|s| s.profile = Some(i as usize));
        refresh_profiles();
    });
    app.on_rename_profile(|t| {
        let label = with(|s| {
            let i = s.profile?;
            let p = &mut s.cfg.profiles[i];
            p.name = t.to_string();
            Some((i, if p.active { format!("{}  ●", p.name) } else { p.name.clone() }))
        });
        if let Some((i, l)) = label {
            win().global::<App>().get_profiles().set_row_data(i, ss(l));
        }
        save_soon();
    });
    app.on_set_profile_active(|v| {
        with(|s| {
            if let Some(i) = s.profile {
                let dev = s.cfg.profiles[i].device.clone();
                if v {
                    for p in s.cfg.profiles.iter_mut().filter(|p| p.device == dev) {
                        p.active = false;
                    }
                }
                s.cfg.profiles[i].active = v;
            }
        });
        refresh_profiles();
        save_soon();
    });
    app.on_select_device(|i| {
        with(|s| {
            let Some(p) = s.profile else { return };
            let mut devs = s.devices.clone();
            let cur = s.cfg.profiles[p].device.clone();
            if !cur.is_empty() && !devs.contains(&cur) {
                devs.push(cur);
            }
            if let Some(d) = devs.get(i as usize) {
                s.cfg.profiles[p].device = d.clone();
            }
            if s.cfg.profiles[p].active {
                let dev = s.cfg.profiles[p].device.clone();
                for (j, q) in s.cfg.profiles.iter_mut().enumerate() {
                    if j != p && q.device == dev {
                        q.active = false;
                    }
                }
            }
        });
        refresh_profiles();
        save_soon();
    });
    app.on_refresh_devices(|| {
        with(|s| s.devices = engine::list_mice());
        refresh_profiles();
    });

    // mappings
    app.on_learn(|| {
        if with(|s| s.profile.is_some()) {
            start_capture(Target::Learn);
        }
    });
    app.on_cancel_capture(stop_capture);
    app.on_set_kind(|i, k| {
        with(|s| {
            let first_macro = s.cfg.macros.first().map(|m| m.id);
            let Some(m) = s.profile.and_then(|p| s.cfg.profiles[p].mappings.get_mut(i as usize)) else { return };
            m.action = match (k, &m.action) {
                (0, Action::Keys { .. }) | (1, Action::Macro { .. }) | (2, Action::Command { .. }) => return,
                (0, _) => Action::Keys { keys: Vec::new() },
                (1, _) => Action::Macro { id: first_macro.unwrap_or(0) },
                (2, _) => Action::Command { cmd: String::new() },
                _ => Action::Disabled,
            };
        });
        refresh_mappings();
        save_soon();
    });
    app.on_capture_keys(|i| start_capture(Target::MappingKeys(i as usize)));
    app.on_set_special(|i, k| {
        with(|s| {
            if let Some(m) = s.profile.and_then(|p| s.cfg.profiles[p].mappings.get_mut(i as usize)) {
                m.action = Action::Keys { keys: vec![keys::SPECIAL[k as usize]] };
            }
        });
        refresh_mappings();
        save_soon();
    });
    app.on_set_macro(|i, k| {
        with(|s| {
            let id = s.cfg.macros.get(k as usize).map(|m| m.id);
            if let (Some(m), Some(id)) = (s.profile.and_then(|p| s.cfg.profiles[p].mappings.get_mut(i as usize)), id) {
                m.action = Action::Macro { id };
            }
        });
        refresh_mappings();
        save_soon();
    });
    app.on_set_command(|i, t| {
        with(|s| {
            if let Some(m) = s.profile.and_then(|p| s.cfg.profiles[p].mappings.get_mut(i as usize)) {
                m.action = Action::Command { cmd: t.to_string() };
            }
        });
        save_soon();
    });
    app.on_delete_mapping(|i| {
        with(|s| {
            if let Some(p) = s.profile {
                let maps = &mut s.cfg.profiles[p].mappings;
                if (i as usize) < maps.len() {
                    maps.remove(i as usize);
                }
            }
        });
        refresh_mappings();
        save_soon();
    });

    // macro
    app.on_new_macro(|| {
        with(|s| {
            let id = s.cfg.next_macro_id();
            s.cfg.macros.push(Macro { id, name: format!("Macro {id}"), repeat: false, steps: Vec::new() });
            s.macro_idx = Some(s.cfg.macros.len() - 1);
        });
        refresh_macros();
        refresh_mappings();
        save_soon();
    });
    app.on_delete_macro(|| {
        stop_capture();
        with(|s| {
            if let Some(i) = s.macro_idx {
                s.cfg.macros.remove(i);
                s.macro_idx = s.cfg.macros.len().checked_sub(1).map(|n| i.min(n));
            }
        });
        refresh_macros();
        refresh_mappings();
        save_soon();
    });
    app.on_select_macro(|i| {
        if with(|s| s.target) == Target::Record {
            stop_capture();
        }
        with(|s| s.macro_idx = Some(i as usize));
        refresh_macros();
    });
    app.on_rename_macro(|t| {
        let i = with(|s| {
            let i = s.macro_idx?;
            s.cfg.macros[i].name = t.to_string();
            Some(i)
        });
        if let Some(i) = i {
            win().global::<App>().get_macro_names().set_row_data(i, t);
            refresh_mappings();
        }
        save_soon();
    });
    app.on_set_repeat(|v| {
        with(|s| {
            if let Some(i) = s.macro_idx {
                s.cfg.macros[i].repeat = v;
            }
        });
        win().global::<App>().set_macro_repeat(v);
        save_soon();
    });
    app.on_toggle_record(|| {
        if with(|s| s.target) == Target::Record {
            stop_capture();
            save_soon();
        } else if with(|s| s.macro_idx.is_some()) {
            start_capture(Target::Record);
        }
    });
    app.on_add_step(|| start_capture(Target::StepAdd));
    app.on_recapture_step(|i| {
        if with(|s| s.target) != Target::Record {
            start_capture(Target::StepReplace(i as usize));
        }
    });
    app.on_add_special_step(|k| {
        with(|s| {
            if let Some(i) = s.macro_idx {
                s.cfg.macros[i].steps.push(Step { keys: vec![keys::SPECIAL[k as usize]], hold: 50, delay: 50 });
            }
        });
        refresh_macros();
        save_soon();
    });
    fn edit_step(i: i32, f: impl FnOnce(&mut Step)) {
        let row = with(|s| {
            let st = s.macro_idx.and_then(|m| s.cfg.macros[m].steps.get_mut(i as usize))?;
            f(st);
            Some(step_row(st))
        });
        if let Some(r) = row {
            win().global::<App>().get_steps().set_row_data(i as usize, r);
            refresh_total();
            save_soon();
        }
    }
    app.on_set_hold(|i, v| edit_step(i, |s| s.hold = v.max(0) as u32));
    app.on_set_delay(|i, v| edit_step(i, |s| s.delay = v.max(0) as u32));
    app.on_move_step(|i, d| {
        with(|s| {
            if let Some(m) = s.macro_idx.map(|m| &mut s.cfg.macros[m]) {
                let j = i + d;
                if i >= 0 && j >= 0 && (j as usize) < m.steps.len() {
                    m.steps.swap(i as usize, j as usize);
                }
            }
        });
        refresh_macros();
        save_soon();
    });
    app.on_delete_step(|i| {
        with(|s| {
            if let Some(m) = s.macro_idx.map(|m| &mut s.cfg.macros[m]) {
                if (i as usize) < m.steps.len() {
                    m.steps.remove(i as usize);
                }
            }
        });
        refresh_macros();
        save_soon();
    });
    app.on_clear_steps(|| {
        stop_capture();
        with(|s| {
            if let Some(i) = s.macro_idx {
                s.cfg.macros[i].steps.clear();
            }
        });
        refresh_macros();
        save_soon();
    });
}

// ------------------------------------------------------------------ startup

fn apply_theme(ui: &AppWindow) {
    let t = theme::load();
    let c = |(r, g, b): theme::Rgb| slint::Color::from_rgb_u8(r, g, b);
    let g = ui.global::<Theme>();
    g.set_window(c(t.window));
    g.set_view(c(t.view));
    g.set_view_alt(c(t.view_alt));
    g.set_button(c(t.button));
    g.set_fg(c(t.fg));
    g.set_fg_dim(c(t.fg_dim));
    g.set_accent(c(t.accent));
    g.set_accent_fg(c(t.accent_fg));
    g.set_hover(c(t.hover));
    g.set_negative(c(t.negative));
    g.set_positive(c(t.positive));
    g.set_dark(theme::is_dark(t.window));
    if !t.font.is_empty() {
        g.set_font(ss(&t.font));
    }
    g.set_font_size(t.font_px);
}

pub fn run() {
    // a single thread for the service commands, so they stay in order
    let (tx, rx) = std::sync::mpsc::channel::<&'static str>();
    std::thread::spawn(move || {
        for cmd in rx {
            ipc::send(cmd);
        }
    });

    // start the service if it is not running (it stays in the tray after the window closes)
    let service = ipc::send("ping") || {
        use std::os::unix::process::CommandExt;
        let ok = std::env::current_exe()
            .ok()
            .and_then(|exe| std::process::Command::new(exe).arg("--tray").process_group(0).spawn().ok())
            .is_some();
        ok && (0..20).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            ipc::send("ping")
        })
    };

    let ui = AppWindow::new().expect("cannot create the window");
    // must be called after new() (needs the platform) and before run(): the compositor
    // uses the app_id to find quickmap.desktop and therefore the icon
    let _ = slint::set_xdg_app_id("quickmap");
    apply_theme(&ui);
    let app = ui.global::<App>();
    app.set_service(service);
    // for tests and screenshots: QM_PAGE=2 QM_TAB=1 opens the Device page on the Buttons tab
    let env_int = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<i32>().ok());
    if let Some(p) = env_int("QM_PAGE") {
        app.set_page(p);
    }
    if let Some(t) = env_int("QM_TAB") {
        app.set_dev_tab(t);
    }
    app.set_special_keys(strings(keys::SPECIAL.iter().map(|&k| keys::name(k))));

    UI.with(|u| *u.borrow_mut() = Some(ui.as_weak()));
    let cfg = config::load();
    let saved = snapshot(&cfg);
    ST.with(|s| {
        *s.borrow_mut() = Some(State {
            profile: if cfg.profiles.is_empty() { None } else { Some(0) },
            macro_idx: if cfg.macros.is_empty() { None } else { Some(0) },
            cfg,
            devices: engine::list_mice(),
            capture: None,
            target: Target::None,
            last_end: None,
            file_mtime: mtime(),
            saved,
            dirty: false,
            ipc: tx,
            dev: Default::default(),
        })
    });
    connect(&ui);
    refresh_all();
    device::refresh();
    device::load_async();
    device::watch();
    let _poll = device::start_polling();

    // external changes (e.g. from the tray): reload the configuration
    let watcher = slint::Timer::default();
    watcher.start(slint::TimerMode::Repeated, Duration::from_secs(1), || {
        let changed = with(|s| {
            let m = mtime();
            if m != s.file_mtime && s.capture.is_none() && !s.dirty {
                s.file_mtime = m;
                s.cfg = config::load();
                s.saved = snapshot(&s.cfg);
                true
            } else {
                false
            }
        });
        if changed {
            refresh_all();
        }
    });

    ui.window().on_close_requested(|| {
        stop_capture();
        if with(|s| s.dirty) {
            win().global::<App>().set_confirm_close(true);
            return slint::CloseRequestResponse::KeepWindowShown;
        }
        slint::CloseRequestResponse::HideWindow
    });

    ui.run().expect("window error");
    stop_capture();
    device::wait_pending();
    // give the IPC thread time to deliver the last "reload"
    std::thread::sleep(Duration::from_millis(100));
}
