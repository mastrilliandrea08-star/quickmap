//! Colori e font di sistema letti da ~/.config/kdeglobals (con ripiego su Breeze chiaro).

use std::collections::HashMap;

pub type Rgb = (u8, u8, u8);

pub struct Theme {
    pub window: Rgb,
    pub view: Rgb,
    pub view_alt: Rgb,
    pub button: Rgb,
    pub fg: Rgb,
    pub fg_dim: Rgb,
    pub accent: Rgb,
    pub accent_fg: Rgb,
    pub hover: Rgb,
    pub negative: Rgb,
    pub positive: Rgb,
    pub font: String,
    pub font_px: f32,
}

fn parse_rgb(s: &str) -> Option<Rgb> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        let v = u32::from_str_radix(hex.get(hex.len().saturating_sub(6)..)?, 16).ok()?;
        return Some(((v >> 16) as u8, (v >> 8) as u8, v as u8));
    }
    let mut it = s.split(',').map(|p| p.trim().parse::<u8>());
    Some((it.next()?.ok()?, it.next()?.ok()?, it.next()?.ok()?))
}

fn read_ini(text: &str) -> HashMap<String, HashMap<String, String>> {
    let mut out: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut sec = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            sec = line[1..line.len() - 1].to_string();
        } else if let Some((k, v)) = line.split_once('=') {
            out.entry(sec.clone()).or_default().insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    out
}

pub fn load() -> Theme {
    let path = crate::config::config_dir().join("kdeglobals");
    let ini = read_ini(&std::fs::read_to_string(path).unwrap_or_default());
    let get = |sec: &str, key: &str, def: Rgb| -> Rgb {
        ini.get(sec).and_then(|s| s.get(key)).and_then(|v| parse_rgb(v)).unwrap_or(def)
    };
    let general = ini.get("General");
    let accent = general
        .and_then(|g| g.get("AccentColor"))
        .and_then(|v| parse_rgb(v))
        .unwrap_or_else(|| get("Colors:Selection", "BackgroundNormal", (61, 174, 233)));
    let (font, pt) = general
        .and_then(|g| g.get("font"))
        .map(|f| {
            let mut p = f.split(',');
            let fam = p.next().unwrap_or("").to_string();
            let pt = p.next().and_then(|x| x.parse::<f32>().ok()).unwrap_or(10.0);
            (fam, pt)
        })
        .unwrap_or_else(|| ("Noto Sans".into(), 10.0));
    Theme {
        window: get("Colors:Window", "BackgroundNormal", (239, 240, 241)),
        view: get("Colors:View", "BackgroundNormal", (255, 255, 255)),
        view_alt: get("Colors:View", "BackgroundAlternate", (247, 247, 247)),
        button: get("Colors:Button", "BackgroundNormal", (252, 252, 252)),
        fg: get("Colors:Window", "ForegroundNormal", (35, 38, 41)),
        fg_dim: get("Colors:Window", "ForegroundInactive", (112, 125, 138)),
        accent,
        accent_fg: get("Colors:Selection", "ForegroundNormal", (255, 255, 255)),
        hover: get("Colors:Button", "DecorationHover", accent),
        negative: get("Colors:View", "ForegroundNegative", (218, 68, 83)),
        positive: get("Colors:View", "ForegroundPositive", (39, 174, 96)),
        font,
        font_px: pt * 96.0 / 72.0,
    }
}

pub fn is_dark(c: Rgb) -> bool {
    (0.299 * c.0 as f32 + 0.587 * c.1 as f32 + 0.114 * c.2 as f32) < 128.0
}
