//! Which of the rack's devices are there right now: switched on and on the network. Every device
//! is asked every few seconds, lightly: a ping, and when a device does not answer pings, a knock
//! at its SSH or web port (an answer or a refusal both mean it is there). Away from home, the
//! devices behind the head are asked by the head, in one question.
//!
//! The head is never knocked at on its SSH port from here: its firewall may count new SSH
//! connections, and the app's own work there goes over one shared connection anyway.
//! It reads only.

use crate::engine::{on_head, safe};
use crate::prep::output;
use crate::rack::{self, Device, Way};
use std::collections::BTreeMap;
use std::net::{TcpStream, ToSocketAddrs};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Whether each device is there, by address. A device not in the map is not known yet
/// (the first answer is out, or the head that would ask it does not answer itself).
pub type Shared = Arc<Mutex<BTreeMap<String, bool>>>;

/// How often a device is asked.
const EVERY: Duration = Duration::from_secs(3);

/// Missed answers in a row before a device counts as gone: one lost ping (a busy moment on the
/// network) does not make a device that is there look switched off.
const MISSES: u32 = 2;

/// Whether a device counts as there after this answer, given the missed answers before it in a
/// row (counted here); `None`: not decided yet (a first miss).
fn settle(misses: &mut u32, yes: bool) -> Option<bool> {
    if yes {
        *misses = 0;
        return Some(true);
    }
    *misses += 1;
    (*misses >= MISSES).then_some(false)
}

/// One ping, a second at most.
fn ping(at: &str) -> bool {
    Command::new("ping").args(["-c", "1", "-W", "1", "-n", "-q", at]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// A knock at a port: a connection, or a refusal, both say something answers at that address.
fn knock(at: &str, port: u16) -> bool {
    let Some(addr) = (at, port).to_socket_addrs().ok().and_then(|mut a| a.next()) else { return false };
    match TcpStream::connect_timeout(&addr, Duration::from_millis(900)) {
        Ok(_) => true,
        Err(e) => e.kind() == std::io::ErrorKind::ConnectionRefused,
    }
}

/// Whether a device answers at this address. The head only to pings (see above).
pub(crate) fn there(at: &str, head: bool) -> bool {
    ping(at) || (!head && std::thread::scope(|s| [22, 80, 443].map(|p| s.spawn(move || knock(at, p))).into_iter().any(|k| k.join().unwrap_or(false))))
}

/// What the head runs to ask the devices behind it: one line `address 1|0` each.
fn ask_script(addresses: &[String]) -> String {
    let mut s = String::from("k(){ ping -c1 -W1 -n -q \"$1\" >/dev/null 2>&1 && return 0; for p in 22 80 443; do e=$(timeout 1 bash -c \"exec 3<>/dev/tcp/$1/$p\" 2>&1) && return 0; case \"$e\" in *refused*) return 0;; esac; done; return 1; }; ");
    for a in addresses.iter().filter(|a| safe(a)) {
        s.push_str(&format!("(k {a} && echo '{a} 1' || echo '{a} 0') & "));
    }
    s.push_str("wait");
    s
}

fn parse(text: &str) -> Vec<(String, bool)> {
    text.lines().filter_map(|l| l.trim().split_once(' ')).filter(|(a, v)| safe(a) && matches!(*v, "0" | "1")).map(|(a, v)| (a.to_string(), v == "1")).collect()
}

/// Keeps asking until `alive` is put out. This computer itself is always there.
pub fn watch(devices: Vec<Device>, head: Option<Device>, alive: Arc<AtomicBool>) -> Shared {
    let shared: Shared = Arc::new(Mutex::new(BTreeMap::new()));
    for d in devices.iter().filter(|d| d.this) {
        shared.lock().unwrap().insert(d.address.clone(), true);
    }
    let head_address = head.as_ref().map(|h| h.address.clone()).unwrap_or_default();
    // Each device apart, so one that does not answer holds up no other.
    for d in devices.iter().filter(|d| !d.this).cloned() {
        let (out, alive, is_head) = (shared.clone(), alive.clone(), d.address == head_address);
        std::thread::spawn(move || {
            let mut misses = 0;
            while alive.load(Ordering::Relaxed) {
                let at = match rack::way(&d.address) {
                    Way::Direct => Some(d.address.clone()),
                    Way::Head(ts) => Some(ts),
                    // Asked by the head, below.
                    Way::Through(..) => None,
                };
                if let Some(at) = at
                    && let Some(yes) = settle(&mut misses, there(&at, is_head))
                {
                    let before = out.lock().unwrap().insert(d.address.clone(), yes);
                    changed(&d, before, yes);
                }
                sleep(&alive, EVERY);
            }
        });
    }
    // Away from home: the head asks for the rest, while it answers itself.
    if let Some(h) = head.filter(|h| !h.this) {
        let (out, alive) = (shared.clone(), alive.clone());
        let behind: Vec<String> = devices.iter().filter(|d| !d.this && d.address != h.address).map(|d| d.address.clone()).collect();
        std::thread::spawn(move || {
            let mut misses: BTreeMap<String, u32> = BTreeMap::new();
            while alive.load(Ordering::Relaxed) {
                let away: Vec<String> = behind.iter().filter(|a| matches!(rack::way(a), Way::Through(..))).cloned().collect();
                if !away.is_empty() {
                    let head_there = out.lock().unwrap().get(&h.address).copied() == Some(true);
                    let said = if head_there { output(&mut on_head(&h, &format!("timeout 6 bash -c '{}'", ask_script(&away).replace('\'', r"'\''"))), None).ok() } else { None };
                    let mut m = out.lock().unwrap();
                    match said {
                        Some(text) => {
                            for (a, yes) in parse(&text) {
                                if let Some(yes) = settle(misses.entry(a.clone()).or_default(), yes) {
                                    m.insert(a, yes);
                                }
                            }
                        }
                        // The head does not answer: what is behind it is not known.
                        None => away.iter().for_each(|a| {
                            m.remove(a);
                        }),
                    }
                }
                sleep(&alive, EVERY);
            }
        });
    }
    shared
}

/// A device gone or back, in the app's diary.
fn changed(d: &Device, before: Option<bool>, now: bool) {
    if before.is_some_and(|b| b != now) {
        let name = if d.name.is_empty() { d.address.as_str() } else { d.name.as_str() };
        crate::note::note(&format!("{name} {}", if now { "answers again" } else { "does not answer (ping, ports 22/80/443)" }));
    }
}

/// One look at every device at once, for the bar while the app is not open. Devices behind the
/// head (away from home) are left unknown: the bar asks the head little enough already.
pub fn once(devices: &[Device], head: &str) -> BTreeMap<String, bool> {
    std::thread::scope(|s| {
        let asks: Vec<_> = devices
            .iter()
            .map(|d| {
                s.spawn(move || {
                    if d.this {
                        return Some((d.address.clone(), true));
                    }
                    let at = match rack::way(&d.address) {
                        Way::Direct => d.address.clone(),
                        Way::Head(ts) => ts,
                        Way::Through(..) => return None,
                    };
                    Some((d.address.clone(), there(&at, d.address == head)))
                })
            })
            .collect();
        asks.into_iter().filter_map(|a| a.join().ok().flatten()).collect()
    })
}

fn sleep(alive: &AtomicBool, d: Duration) {
    let end = std::time::Instant::now() + d;
    while std::time::Instant::now() < end && alive.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_means_something_is_there() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        assert!(knock("127.0.0.1", port));
        drop(l);
        // Nothing listens there any more: refused, so the address still answers.
        assert!(knock("127.0.0.1", port));
        assert!(there("127.0.0.1", false));
    }

    #[test]
    fn one_missed_answer_is_not_gone() {
        let mut n = 0;
        assert_eq!(settle(&mut n, false), None);
        assert_eq!(settle(&mut n, true), Some(true));
        assert_eq!(settle(&mut n, false), None);
        assert_eq!(settle(&mut n, false), Some(false));
        assert_eq!(settle(&mut n, false), Some(false));
        assert_eq!(settle(&mut n, true), Some(true));
    }

    #[test]
    fn the_heads_answer_is_read() {
        assert_eq!(parse("10.0.0.2 1\n10.0.0.3 0\nnoise\n10.0.0.4 2\n"), vec![("10.0.0.2".to_string(), true), ("10.0.0.3".to_string(), false)]);
        let s = ask_script(&["10.0.0.2".into(), "bad;rm".into()]);
        assert!(s.contains("k 10.0.0.2") && !s.contains("bad;rm"));
        assert!(Command::new("bash").args(["-n", "-c", &s]).status().unwrap().success());
    }
}
