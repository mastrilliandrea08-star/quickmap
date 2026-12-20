//! Impostazioni del puntatore di KDE sul dispositivo virtuale.
//!
//! KWin applica accelerazione, velocità e scorrimento per dispositivo: quando il mouse
//! è preso in carico, il sistema vede solo "QuickMap", che avrebbe le impostazioni
//! predefinite (accelerazione adattiva). Qui le copio dal mouse fisico via D-Bus.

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

/// Copia le impostazioni da `from` a `to` (nomi dei nodi, es. "event18").
/// Restituisce false se KWin non c'è o non conosce ancora uno dei due dispositivi.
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

/// Come sopra, in un thread a parte e con qualche tentativo: KWin registra i
/// dispositivi nuovi con un piccolo ritardo. Non blocca mai il motore.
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
