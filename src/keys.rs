//! Readable names for evdev codes and the wheel pseudo-codes.

use evdev::KeyCode;

pub const WHEEL_UP: u16 = 0x1000;
pub const WHEEL_DOWN: u16 = 0x1001;
pub const WHEEL_LEFT: u16 = 0x1002;
pub const WHEEL_RIGHT: u16 = 0x1003;

pub const BTN_LEFT: u16 = 0x110;

pub fn is_wheel(code: u16) -> bool {
    (WHEEL_UP..=WHEEL_RIGHT).contains(&code)
}

/// Mouse buttons (BTN_MOUSE..BTN_JOYSTICK).
pub fn is_mouse_button(code: u16) -> bool {
    (0x110..0x120).contains(&code)
}

pub fn is_modifier(code: u16) -> bool {
    matches!(code, 29 | 97 | 42 | 54 | 56 | 100 | 125 | 126)
}

pub fn name(code: u16) -> String {
    let fixed = match code {
        WHEEL_UP => "Wheel up",
        WHEEL_DOWN => "Wheel down",
        WHEEL_LEFT => "Wheel left",
        WHEEL_RIGHT => "Wheel right",
        0x110 => "Left",
        0x111 => "Right",
        0x112 => "Middle",
        0x113 => "Back",
        0x114 => "Forward",
        0x115 => "Forward 2",
        0x116 => "Back 2",
        0x117 => "Task",
        29 => "Ctrl",
        97 => "Right Ctrl",
        42 => "Shift",
        54 => "Right Shift",
        56 => "Alt",
        100 => "AltGr",
        125 => "Meta",
        126 => "Right Meta",
        1 => "Esc",
        14 => "Backspace",
        15 => "Tab",
        28 => "Enter",
        57 => "Space",
        58 => "Caps Lock",
        103 => "↑",
        108 => "↓",
        105 => "←",
        106 => "→",
        102 => "Home",
        107 => "End",
        104 => "Page ↑",
        109 => "Page ↓",
        110 => "Ins",
        111 => "Delete",
        99 => "Print",
        113 => "Mute",
        114 => "Volume −",
        115 => "Volume +",
        164 => "Play/Pause",
        163 => "Next track",
        165 => "Previous track",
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
        224 => "Brightness −",
        225 => "Brightness +",
        158 => "Browser back",
        159 => "Browser forward",
        172 => "Home page",
        140 => "Calculator",
        155 => "Mail",
        150 => "Browser",
        217 => "Search",
        128 => "Stop (app)",
        142 => "Sleep",
        _ => "",
    };
    if !fixed.is_empty() {
        return fixed.to_string();
    }
    if (0x118..0x120).contains(&code) {
        return format!("Mouse button {}", code - 0x110 + 1);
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

/// Keys offered in the "Special" menu (not always easy to press).
pub const SPECIAL: &[u16] = &[
    0x110, 0x111, 0x112, 0x113, 0x114, WHEEL_UP, WHEEL_DOWN, WHEEL_LEFT, WHEEL_RIGHT,
    164, 163, 165, 166, 115, 114, 113, // multimedia
    224, 225, // brightness
    125, 29, 42, 56, 100, // modifiers
    1, 15, 28, 57, 14, 111, 110, 102, 107, 104, 109, 103, 108, 105, 106, 99,
    183, 184, 185, 186, 187, 188, 189, 190, 191, 192, 193, 194, // F13-F24
    158, 159, 172, 140, 155, 150, 217, 128, 142, // web/app: back, forward, homepage, calc, mail, www, search, stop, sleep
];
