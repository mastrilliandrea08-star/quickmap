//! Socket Unix tra finestra e servizio: comandi di una riga ("reload", "pause", "resume", "show").

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::Duration;

pub fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir());
    dir.join("quickmap.sock")
}

/// Invia un comando al servizio; false se non è in esecuzione.
pub fn send(cmd: &str) -> bool {
    let Ok(mut s) = UnixStream::connect(socket_path()) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
    if s.write_all(format!("{cmd}\n").as_bytes()).is_err() {
        return false;
    }
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).is_ok()
}

pub fn listen() -> std::io::Result<UnixListener> {
    let p = socket_path();
    let _ = std::fs::remove_file(&p);
    UnixListener::bind(p)
}

/// Serve le connessioni chiamando `handle` per ogni comando.
pub fn serve(listener: UnixListener, handle: impl Fn(&str) + Send + 'static) {
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut r = BufReader::new(&stream);
            let mut line = String::new();
            if r.read_line(&mut line).is_ok() {
                handle(line.trim());
                let _ = (&stream).write_all(b"ok\n");
            }
        }
    });
}
