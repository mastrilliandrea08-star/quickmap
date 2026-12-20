//! Nomi leggibili dei codici evdev e pseudo-codici della rotella.

use evdev::KeyCode;

pub const WHEEL_UP: u16 = 0x1000;
pub const WHEEL_DOWN: u16 = 0x1001;
pub const WHEEL_LEFT: u16 = 0x1002;
pub const WHEEL_RIGHT: u16 = 0x1003;

pub const BTN_LEFT: u16 = 0x110;

pub fn is_wheel(code: u16) -> bool {
    (WHEEL_UP..=WHEEL_RIGHT).contains(&code)
}

/// Tasti del mouse (BTN_MOUSE..BTN_JOYSTICK).
pub fn is_mouse_button(code: u16) -> bool {
    (0x110..0x120).contains(&code)
}

pub fn is_modifier(code: u16) -> bool {
    matches!(code, 29 | 97 | 42 | 54 | 56 | 100 | 125 | 126)
}

pub fn name(code: u16) -> String {
    let fixed = match code {
        WHEEL_UP => "Rotella su",
        WHEEL_DOWN => "Rotella giù",
        WHEEL_LEFT => "Rotella sinistra",
        WHEEL_RIGHT => "Rotella destra",
        0x110 => "Sinistro",
        0x111 => "Destro",
        0x112 => "Centrale",
        0x113 => "Indietro",
        0x114 => "Avanti",
        0x115 => "Avanti 2",
        0x116 => "Indietro 2",
        0x117 => "Tasto task",
        29 => "Ctrl",
        97 => "Ctrl dx",
        42 => "Shift",
        54 => "Shift dx",
        56 => "Alt",
        100 => "AltGr",
        125 => "Meta",
        126 => "Meta dx",
        1 => "Esc",
        14 => "Backspace",
        15 => "Tab",
        28 => "Invio",
        57 => "Spazio",
        58 => "Bloc Maiusc",
        103 => "↑",
        108 => "↓",
        105 => "←",
        106 => "→",
        102 => "Home",
        107 => "Fine",
        104 => "Pag ↑",
        109 => "Pag ↓",
        110 => "Ins",
        111 => "Canc",
        99 => "Stamp",
        113 => "Muto",
        114 => "Volume −",
        115 => "Volume +",
        164 => "Play/Pausa",
        163 => "Traccia succ.",
        165 => "Traccia prec.",
        166 => "Stop",
        12 => "-",
        13 => "=",
        26 => "[",
        27 => "]",
        39 => ";",
        40 => "'",
        41 => "`",
        43 => "\\",
        51 => ",",
        52 => ".",
        53 => "/",
        86 => "<",
        224 => "Luminosità −",
        225 => "Luminosità +",
        158 => "Browser indietro",
        159 => "Browser avanti",
        172 => "Home page",
        140 => "Calcolatrice",
        155 => "Posta",
        150 => "Browser",
        217 => "Cerca",
        128 => "Stop (app)",
        142 => "Sospendi",
        _ => "",
    };
    if !fixed.is_empty() {
        return fixed.to_string();
    }
    if (0x118..0x120).contains(&code) {
        return format!("Tasto mouse {}", code - 0x110 + 1);
    }
    let raw = format!("{:?}", KeyCode::new(code));
    let s = raw.strip_prefix("KEY_").or_else(|| raw.strip_prefix("BTN_")).unwrap_or(&raw);
    if s.len() <= 1 {
        return s.to_string();
    }
    if let Some(n) = s.strip_prefix("KP") {
        return format!("Num {}", n.to_lowercase());
    }
    if s.starts_with('F') && s[1..].chars().all(|c| c.is_ascii_digit()) {
        return s.to_string();
    }
    let mut out = String::new();
    for (i, part) in s.split('_').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let mut c = part.chars();
        if let Some(f) = c.next() {
            out.push(f);
            out.extend(c.flat_map(|c| c.to_lowercase()));
        }
    }
    out
}

pub fn combo_name(keys: &[u16]) -> String {
    keys.iter().map(|&k| name(k)).collect::<Vec<_>>().join(" + ")
}

/// Tasti proposti nel menu "Speciali" (non sempre facili da premere).
pub const SPECIAL: &[u16] = &[
    0x110, 0x111, 0x112, 0x113, 0x114, WHEEL_UP, WHEEL_DOWN, WHEEL_LEFT, WHEEL_RIGHT,
    164, 163, 165, 166, 115, 114, 113, // multimedia
    224, 225, // luminosità
    125, 29, 42, 56, 100, // modificatori
    1, 15, 28, 57, 14, 111, 110, 102, 107, 104, 109, 103, 108, 105, 106, 99,
    183, 184, 185, 186, 187, 188, 189, 190, 191, 192, 193, 194, // F13-F24
    158, 159, 172, 140, 155, 150, 217, 128, 142, // web/app: back, forward, homepage, calc, mail, www, search, stop, sleep
];
