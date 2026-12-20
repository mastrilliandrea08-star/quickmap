//! KDE pointer settings on the virtual device.
//!
//! KWin applies acceleration, speed and scrolling per device: while a mouse is grabbed
//! the system only sees "QuickMap", which would get the default settings (adaptive
//! acceleration). Here they are copied from the physical mouse over D-Bus.

use zbus::blocking::{proxy::Builder, Connection, Proxy};
use zbus::proxy::CacheProperties;

const BOOLS: [&str; 5] = [
    "pointerAccelerationProfileFlat",
    "pointerAccelerationProfileAdaptive",
    "naturalScroll",
    "leftHanded",
    "middleEmulation",
];
const DOUBLES: [&str; 2] = ["pointerAcceleration", "scrollFactor"];

fn device<'a>(conn: &'a Connection, sys: &str) -> zbus::Result<Proxy<'a>> {
    Builder::new(conn)
        .destination("org.kde.KWin")?
        .path(format!("/org/kde/KWin/InputDevice/{sys}"))?
        .interface("org.kde.KWin.InputDevice")?
        .cache_properties(CacheProperties::No)
        .build()
}

/// Copies the settings from `from` to `to` (node names, e.g. "event18").
/// Returns false if KWin is not running or does not know one of the devices yet.
pub fn copy_pointer_settings(from: &str, to: &str) -> bool {
    let Ok(conn) = Connection::session() else { return false };
    let (Ok(src), Ok(dst)) = (device(&conn, from), device(&conn, to)) else { return false };
    if src.get_property::<String>("name").is_err() || dst.get_property::<String>("name").is_err() {
        return false;
    }
    for p in BOOLS {
        if let Ok(v) = src.get_property::<bool>(p) {
            let _ = dst.set_property(p, v);
        }
    }
    for p in DOUBLES {
        if let Ok(v) = src.get_property::<f64>(p) {
            let _ = dst.set_property(p, v);
        }
    }
    true
}

/// Same as above, in a separate thread with a few retries: KWin registers new
/// devices with a short delay. Never blocks the engine.
pub fn sync_async(from: String, to: String) {
    std::thread::spawn(move || {
        for _ in 0..30 {
            if copy_pointer_settings(&from, &to) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    });
}
