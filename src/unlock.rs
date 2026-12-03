//! A head whose disk is encrypted waits for its password after a restart, with a small SSH door
//! of its own (dropbear in its boot image), as a Mac running Linux may. This computer knows that door by a
//! name in its own `~/.ssh/config` (a name with "unlock" in it, e.g. `server-unlock`). Such a
//! door answers only while the disk is locked, and it answers as dropbear: that is how the app
//! tells that the head waits. Unlocking is typing the password there: the app opens a terminal
//! with this computer's own `ssh` to the door (the door takes only this computer's own key).

use std::io::Read;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The doors this computer's ssh knows: names with "unlock" in them, as `Host` lines give them.
pub fn doors() -> Vec<String> {
    // For trying it out: `ORBIT_APP_DOOR=name=127.0.0.1:2222` stands in for a door.
    if let Some((name, _)) = std::env::var("ORBIT_APP_DOOR").ok().as_deref().and_then(|d| d.split_once('=')) {
        return vec![name.to_string()];
    }
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    let text = std::fs::read_to_string(home.join(".ssh/config")).unwrap_or_default();
    names(&text)
}

fn names(config: &str) -> Vec<String> {
    let mut out: Vec<String> = config
        .lines()
        .filter_map(|l| {
            let l = l.trim();
            let (k, v) = l.split_once(char::is_whitespace)?;
            k.eq_ignore_ascii_case("host").then_some(v)
        })
        .flat_map(|v| v.split_whitespace())
        .filter(|n| n.to_lowercase().contains("unlock") && !n.contains(['*', '?', '!']) && crate::engine::safe(n))
        .map(str::to_string)
        .collect();
    out.dedup();
    out
}

/// Where a door name leads, as this computer's ssh would go there.
fn address(door: &str) -> Option<SocketAddr> {
    if let Some((_, at)) = std::env::var("ORBIT_APP_DOOR").ok().as_deref().and_then(|d| d.split_once('=')) {
        return at.parse().ok();
    }
    let out = Command::new("ssh").args(["-G", door]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let field = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string());
    let (host, port) = (field("hostname ")?, field("port ").and_then(|p| p.parse().ok()).unwrap_or(22u16));
    (host.as_str(), port).to_socket_addrs().ok()?.next()
}

/// Whether the door answers as a boot image's dropbear: then the disk behind it waits.
fn waits(at: SocketAddr) -> bool {
    let Ok(mut s) = TcpStream::connect_timeout(&at, Duration::from_millis(1500)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_millis(1500)));
    let mut banner = [0u8; 64];
    let n = s.read(&mut banner).unwrap_or(0);
    String::from_utf8_lossy(&banner[..n]).to_lowercase().contains("dropbear")
}

/// The first door that says its disk waits, if any.
pub fn waiting() -> Option<String> {
    doors().into_iter().find(|d| address(d).is_some_and(waits))
}

/// Looks every 3 seconds while `alive` is on: the door that waits, or none. A door is not the
/// head's own SSH (no firewall counts it), and the moment the password is taken should show at once.
pub fn watch(alive: Arc<AtomicBool>) -> Arc<Mutex<Option<String>>> {
    let out = Arc::new(Mutex::new(None));
    let shared = out.clone();
    std::thread::spawn(move || {
        if doors().is_empty() {
            return;
        }
        while alive.load(Ordering::Relaxed) {
            *shared.lock().unwrap() = waiting();
            for _ in 0..3 {
                std::thread::sleep(Duration::from_secs(1));
                if !alive.load(Ordering::Relaxed) {
                    return;
                }
            }
        }
    });
    out
}

/// A terminal at the door: the password is typed there.
pub fn open(door: &str) -> Result<(), String> {
    if !crate::engine::safe(door) {
        return Err("Not a door name.".into());
    }
    crate::term::local(&format!("echo 'Type the disk password of the device behind {door}. It starts once the password is accepted.'; ssh -t {door}"))
}

/// `orbit unlock`: the door that waits, in a terminal.
pub fn unlock_cmd() -> i32 {
    match waiting() {
        Some(door) => match open(&door) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{e}");
                1
            }
        },
        None => {
            let known = doors();
            if known.is_empty() {
                eprintln!("This computer knows of no unlock door (a Host in ~/.ssh/config with \"unlock\" in its name).");
            } else {
                eprintln!("No disk is waiting for its password (asked: {}).", known.join(", "));
            }
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doors_are_found_by_name() {
        let config = "Host server-unlock-ts\n  HostName 100.64.0.9\nHost server-unlock\n  HostName 192.168.1.250\nHost switch nas\nHost *-unlock\nhost other unlock-box\n";
        assert_eq!(names(config), vec!["server-unlock-ts", "server-unlock", "unlock-box"]);
    }

    #[test]
    fn a_door_that_answers_as_dropbear_waits() {
        use std::io::Write;
        let say = |banner: &'static str| {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let at = l.local_addr().unwrap();
            std::thread::spawn(move || {
                if let Ok((mut s, _)) = l.accept() {
                    let _ = s.write_all(banner.as_bytes());
                }
            });
            at
        };
        assert!(waits(say("SSH-2.0-dropbear_2025.88\r\n")));
        assert!(!waits(say("SSH-2.0-OpenSSH_10.2\r\n")));
    }
}
