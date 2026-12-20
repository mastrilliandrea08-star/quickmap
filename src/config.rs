//! Configuration stored in ~/.config/quickmap/config.json.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Config {
    /// Master switch (also in the tray).
    pub enabled: bool,
    pub profiles: Vec<Profile>,
    pub macros: Vec<Macro>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    /// evdev name of the mouse it applies to.
    pub device: String,
    pub active: bool,
    pub mappings: Vec<Mapping>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Mapping {
    /// evdev code of the button (or wheel pseudo-code, see keys.rs).
    pub trigger: u16,
    pub action: Action,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Action {
    /// Key or combination (mouse buttons too), held while the button is pressed.
    Keys { keys: Vec<u16> },
    Macro { id: u32 },
    Command { cmd: String },
    Disabled,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Macro {
    pub id: u32,
    pub name: String,
    /// Repeats the macro while the button is held.
    pub repeat: bool,
    pub steps: Vec<Step>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Step {
    /// Keys pressed together (in order), released in reverse order.
    pub keys: Vec<u16>,
    /// How long the keys are held, in ms.
    pub hold: u32,
    /// Delay after release, in ms.
    pub delay: u32,
}

impl Config {
    pub fn macro_by_id(&self, id: u32) -> Option<&Macro> {
        self.macros.iter().find(|m| m.id == id)
    }
    pub fn next_macro_id(&self) -> u32 {
        self.macros.iter().map(|m| m.id).max().unwrap_or(0) + 1
    }
}

pub fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"))
}

pub fn path() -> PathBuf {
    config_dir().join("quickmap").join("config.json")
}

pub fn load() -> Config {
    match std::fs::read(path()) {
        Ok(data) => serde_json::from_slice(&data).unwrap_or_else(|e| {
            eprintln!("quickmap: invalid config ({e}), using an empty one");
            Config { enabled: true, ..Default::default() }
        }),
        Err(_) => Config { enabled: true, ..Default::default() },
    }
}

pub fn save(cfg: &Config) -> std::io::Result<()> {
    let p = path();
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(cfg)?)?;
    std::fs::rename(tmp, p)
}
