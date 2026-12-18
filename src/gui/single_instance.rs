//! One Lapse window at a time. The window holds a lock (a flock on
//! `lapse-gui.lock` in XDG_RUNTIME_DIR, or the bound localhost TCP port on Windows)
//! from the moment it starts and listens on a socket next to it. A second
//! `lapse --gui` (tray "Show", app menu, `lapse gui`) can't take the lock, so it
//! only asks the window to come to the front and exits, also while the window is
//! still starting. Quitting Lapse from the tray asks it to close.

use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[cfg(unix)]
fn socket_path() -> PathBuf {
    // LAPSE_TEST_RT: a test window keeps its own lock and open requests, apart from a
    // Lapse that is really open (never reusing its runtime folder, which would start a
    // second recorder).
    let dir = std::env::var_os("LAPSE_TEST_RT").or_else(|| std::env::var_os("XDG_RUNTIME_DIR")).map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    dir.join("lapse-gui.sock")
}

#[cfg(windows)]
fn port_path() -> PathBuf {
    if let Some(proj) = directories::ProjectDirs::from("com", "lapse", "lapse") {
        let dir = proj.config_dir();
        let _ = std::fs::create_dir_all(dir);
        return dir.join("gui.port");
    }
    std::env::temp_dir().join("lapse-gui.port")
}

#[cfg(windows)]
const DEFAULT_GUI_PORT: u16 = 41821;

#[cfg(windows)]
fn get_gui_port() -> u16 {
    let path = port_path();
    if let Ok(s) = std::fs::read_to_string(&path) {
        if let Ok(port) = s.trim().parse::<u16>() {
            return port;
        }
    }
    let _ = std::fs::write(&path, DEFAULT_GUI_PORT.to_string());
    DEFAULT_GUI_PORT
}

/// What other processes asked the open window to do.
#[derive(Default)]
pub struct Requests {
    pub raise: AtomicBool,
    pub quit: AtomicBool,
}

#[cfg(unix)]
fn send(message: &[u8]) -> bool {
    match UnixStream::connect(socket_path()) {
        Ok(mut s) => {
            let _ = s.write_all(message);
            true
        }
        Err(_) => false,
    }
}

#[cfg(windows)]
fn send(message: &[u8]) -> bool {
    use std::net::TcpStream;
    let port = get_gui_port();
    match TcpStream::connect(("127.0.0.1", port)) {
        Ok(mut s) => {
            let _ = s.write_all(message);
            true
        }
        Err(_) => false,
    }
}

/// Closes the open window, if any (Lapse is quitting).
#[allow(dead_code)]
pub fn close_window() {
    send(b"quit\n");
}

/// Proof that this process is the one Lapse window: keeps the lock and the listener.
pub struct Instance {
    #[cfg(unix)]
    _lock: std::fs::File,
    #[cfg(unix)]
    listener: UnixListener,
    #[cfg(windows)]
    listener: std::net::TcpListener,
}

#[cfg(unix)]
fn try_acquire() -> Option<Instance> {
    use std::os::unix::io::AsRawFd;
    let path = socket_path();
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_file_name("lapse-gui.lock"))
        .ok()?;
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return None;
    }
    // Only the lock holder gets here, so a socket file left behind is stale.
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).ok()?;
    Some(Instance { _lock: lock, listener })
}

#[cfg(windows)]
fn try_acquire() -> Option<Instance> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", get_gui_port())).ok()?;
    Some(Instance { listener })
}

/// Becomes the Lapse window, or returns None after asking the open one to show itself.
/// A window that is still starting may not answer yet, so this keeps trying for a few
/// seconds, and takes over if that window goes away meanwhile.
pub fn acquire() -> Option<Instance> {
    for _ in 0..50 {
        if let Some(instance) = try_acquire() {
            return Some(instance);
        }
        if send(b"show\n") {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    None
}

/// Starts listening for "show" and "quit" from other processes.
pub fn listen(instance: Instance, ctx: eframe::egui::Context) -> Arc<Requests> {
    let requests = Arc::new(Requests::default());
    let flags = Arc::clone(&requests);
    std::thread::spawn(move || {
        // Move the whole instance in, not just the listener, so the lock lasts as
        // long as the process.
        let instance = instance;
        for conn in instance.listener.incoming().flatten() {
            let mut line = String::new();
            let _ = BufReader::new(conn).read_line(&mut line);
            let flag = if line.trim() == "quit" { &flags.quit } else { &flags.raise };
            flag.store(true, Ordering::SeqCst);
            ctx.request_repaint();
        }
    });
    requests
}

/// Removes the socket when the window closes, so the next launch starts fresh.
pub fn cleanup() {
    #[cfg(unix)]
    let _ = std::fs::remove_file(socket_path());
    #[cfg(windows)]
    let _ = std::fs::remove_file(port_path());
}
