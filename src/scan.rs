//! Looking through the local network for what could belong to a rack. It only reads: one ping per
//! address, the neighbour table, the first line an SSH server says, and a name look-up.
//! Nothing is logged in to and nothing is changed.

use std::collections::BTreeSet;
use std::io::Read;
use std::net::{SocketAddr, TcpStream};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    Spark,
    Switch,
    Storage,
    Computer,
    /// Answers, but nothing says it could be part of a rack (a router, a phone, a printer).
    Other,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Spark => "DGX Spark",
            Kind::Switch => "Switch",
            Kind::Storage => "Storage",
            Kind::Computer => "Computer",
            Kind::Other => "Other",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Found {
    pub ip: String,
    pub mac: String,
    pub name: String,
    pub kind: Kind,
    /// Why it was taken for this kind, in a few words.
    pub why: String,
    /// The computer the app runs on.
    pub this: bool,
    /// Seconds after the search began.
    pub at: f32,
    /// Other addresses the same device answers at.
    pub also: Vec<String>,
}

#[derive(Default)]
pub struct Scan {
    /// The networks looked through, like `192.168.1.0/24`.
    pub nets: Vec<String>,
    pub done: usize,
    pub total: usize,
    pub found: Vec<Found>,
    pub finished: bool,
    pub error: Option<String>,
}

/// Network cards of DGX Sparks start with this.
pub(crate) const SPARK_MAC: &str = "4c:bb:47";
/// Makers of storage boxes, by the start of their network cards' addresses.
const STORAGE_MACS: [(&str, &str); 6] = [("6c:1f:f7", "UGREEN"), ("00:11:32", "Synology"), ("90:09:d0", "Synology"), ("24:5e:be", "QNAP"), ("00:08:9b", "QNAP"), ("00:50:43", "QNAP")];
/// MikroTik's network cards (Routerboard.com, IEEE registry): a switch or router of theirs,
/// even where its SSH is not reachable from here (it answers a ping, and its card says who made it).
const MIKROTIK_MACS: [&str; 23] = ["00:0c:42", "04:f4:1c", "08:55:31", "18:fd:74", "24:d9:76", "2c:c8:1b", "38:32:7a", "48:8f:5a", "48:a9:8a", "4c:5e:0c", "64:d1:54", "6c:3b:6b", "74:4d:28", "78:9a:18", "b8:69:f4", "c4:ad:34", "cc:2d:e0", "d0:ea:11", "d4:01:c3", "d4:ca:6d", "dc:2c:6e", "e4:8d:8c", "f4:1e:57"];

/// A MAC as `aa:bb:cc:dd:ee:ff`, lower case, each part two digits (`arp` on macOS does not pad).
fn norm_mac(mac: &str) -> String {
    mac.split(':').map(|o| format!("{:0>2}", o.trim().to_lowercase())).collect::<Vec<_>>().join(":")
}

fn mikrotik(mac: &str) -> bool {
    MIKROTIK_MACS.iter().any(|p| mac.starts_with(p))
}

fn run(cmd: &str, args: &[&str]) -> Option<(bool, String)> {
    let out = Command::new(cmd).args(args).output().ok()?;
    Some((out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned()))
}

/// The prefix length of a netmask, as hex (`0xffffff00`) or dotted (`255.255.255.0`).
#[cfg(target_os = "macos")]
fn netmask_bits(mask: &str) -> u8 {
    if let Some(hex) = mask.strip_prefix("0x") {
        u32::from_str_radix(hex, 16).map(|m| m.count_ones() as u8).unwrap_or(24)
    } else {
        mask.split('.').filter_map(|o| o.parse::<u8>().ok()).map(|o| o.count_ones() as u8).sum()
    }
}

/// This computer's local networks as (`a.b.c`, own address), from `ifconfig`, and every
/// address it has there (cable and Wi-Fi in the same network are one computer).
#[cfg(target_os = "macos")]
fn networks() -> (Vec<(String, String)>, BTreeSet<String>) {
    let mut all = BTreeSet::new();
    let Some((_, text)) = run("ifconfig", &[]) else { return (vec![], all) };
    let mut out: Vec<(String, String)> = vec![];
    let mut card = String::new();
    for line in text.lines() {
        if !line.starts_with(char::is_whitespace) {
            card = line.split(':').next().unwrap_or("").to_string();
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some(i) = words.iter().position(|w| *w == "inet") else { continue };
        // Tunnels and container bridges are not the rack's network.
        if ["tailscale", "docker", "br-", "veth", "virbr", "wg", "tun", "zt", "utun", "bridge", "awdl", "llw", "lo", "gif", "stf"].iter().any(|p| card.starts_with(p)) {
            continue;
        }
        let Some(ip) = words.get(i + 1) else { continue };
        let bits = words.iter().position(|w| *w == "netmask").and_then(|j| words.get(j + 1)).map(|m| netmask_bits(m)).unwrap_or(24);
        if bits < 16 {
            continue;
        }
        let parts: Vec<&str> = ip.split('.').collect();
        if parts.len() != 4 {
            continue;
        }
        // A larger network is looked through only around this computer's own address.
        let prefix = parts[..3].join(".");
        all.insert(ip.to_string());
        if !out.iter().any(|(p, _)| *p == prefix) {
            out.push((prefix, ip.to_string()));
        }
    }
    (out, all)
}

/// This computer's local networks as (`a.b.c`, own address), from `ip -4 -o addr`, and every
/// address it has there (cable and Wi-Fi in the same network are one computer).
#[cfg(not(target_os = "macos"))]
fn networks() -> (Vec<(String, String)>, BTreeSet<String>) {
    let mut all = BTreeSet::new();
    let Some((_, text)) = run("ip", &["-4", "-o", "addr", "show", "scope", "global"]) else { return (vec![], all) };
    let mut out: Vec<(String, String)> = vec![];
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let (Some(card), Some(i)) = (words.get(1), words.iter().position(|w| *w == "inet")) else { continue };
        // Tunnels and container bridges are not the rack's network.
        if ["tailscale", "docker", "br-", "veth", "virbr", "wg", "tun", "zt"].iter().any(|p| card.starts_with(p)) {
            continue;
        }
        let Some((ip, bits)) = words.get(i + 1).and_then(|a| a.split_once('/')) else { continue };
        let parts: Vec<&str> = ip.split('.').collect();
        if parts.len() != 4 || bits.parse::<u8>().map_or(true, |b| b < 16) {
            continue;
        }
        // A larger network is looked through only around this computer's own address.
        let prefix = parts[..3].join(".");
        all.insert(ip.to_string());
        if !out.iter().any(|(p, _)| *p == prefix) {
            out.push((prefix, ip.to_string()));
        }
    }
    (out, all)
}

#[cfg(target_os = "macos")]
fn own_mac(ip: &str) -> String {
    let text = run("ifconfig", &[]).map(|r| r.1).unwrap_or_default();
    let mut card = String::new();
    for line in text.lines() {
        if !line.starts_with(char::is_whitespace) {
            card = line.split(':').next().unwrap_or("").to_string();
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.first() == Some(&"inet") && words.get(1) == Some(&ip) {
            return run("ifconfig", &[&card]).map(|r| r.1).and_then(|t| t.lines().find_map(|l| l.trim().strip_prefix("ether ").map(|m| norm_mac(m.trim())))).unwrap_or_default();
        }
    }
    String::new()
}

#[cfg(not(target_os = "macos"))]
fn own_mac(ip: &str) -> String {
    let text = run("ip", &["-4", "-o", "addr", "show"]).map(|r| r.1).unwrap_or_default();
    let card = text.lines().find(|l| l.split_whitespace().any(|w| w.split('/').next() == Some(ip))).and_then(|l| l.split_whitespace().nth(1)).unwrap_or("").to_string();
    std::fs::read_to_string(format!("/sys/class/net/{card}/address")).map(|m| norm_mac(m.trim())).unwrap_or_default()
}

/// The network card the neighbour table has for an address, and whether that entry is fresh:
/// an old entry (STALE) can outlive a device that left or changed its address.
#[cfg(target_os = "macos")]
fn mac_of(ip: &str) -> (String, bool) {
    let text = run("arp", &["-n", ip]).map(|r| r.1).unwrap_or_default();
    // `? (192.168.178.47) at 4c:bb:47:… on en0 ifscope [ethernet]`, or `(incomplete)`.
    let mac = text.split(" at ").nth(1).and_then(|r| r.split_whitespace().next()).filter(|m| *m != "(incomplete)").map(norm_mac).unwrap_or_default();
    (mac.clone(), !mac.is_empty())
}

#[cfg(not(target_os = "macos"))]
fn mac_of(ip: &str) -> (String, bool) {
    let text = run("ip", &["-4", "neigh", "show", ip]).map(|r| r.1).unwrap_or_default();
    let line = text.lines().find(|l| l.contains("lladdr") && !l.contains("FAILED") && !l.contains("INCOMPLETE")).unwrap_or("");
    let fresh = ["REACHABLE", "DELAY", "PROBE", "PERMANENT"].iter().any(|s| text.lines().any(|l| l.contains("lladdr") && l.contains(s)));
    (line.split_whitespace().skip_while(|w| *w != "lladdr").nth(1).map(norm_mac).unwrap_or_default(), fresh)
}

/// One device can have several addresses here (cable and Wi-Fi, an old lease beside a new one):
/// it is one card. The same network card, or the same name for the same kind of device, is the
/// same device; its other addresses are noted on it.
fn merge(found: &mut Vec<Found>, new: Found) {
    let same = |f: &Found| (!new.mac.is_empty() && f.mac == new.mac) || (!new.name.is_empty() && f.name == new.name && f.kind == new.kind && f.kind != Kind::Other);
    match found.iter_mut().find(|f| same(f)) {
        Some(f) => {
            // The computer the app runs on, then the lower address, stays the card's own.
            let keep_new = new.this && !f.this;
            let other = if keep_new { std::mem::replace(f, new) } else { new };
            let mut also = std::mem::take(&mut f.also);
            also.push(other.ip);
            also.extend(other.also);
            also.sort();
            also.dedup();
            f.also = also;
        }
        None => found.push(new),
    }
}

/// The first line an SSH server sends, like `SSH-2.0-OpenSSH_9.6p1 Ubuntu-3ubuntu13`.
fn ssh_hello(ip: &str) -> String {
    let Ok(addr) = format!("{ip}:22").parse::<SocketAddr>() else { return String::new() };
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(900)) else { return String::new() };
    let _ = s.set_read_timeout(Some(Duration::from_millis(900)));
    let mut buf = [0u8; 96];
    let n = s.read(&mut buf).unwrap_or(0);
    String::from_utf8_lossy(&buf[..n]).lines().next().unwrap_or("").trim().to_string()
}

/// Runs a command for at most `ms` milliseconds; one that takes longer is ended and counts as silent.
/// (A name look-up for a device that sleeps can otherwise wait for half a minute and more.)
fn run_for(cmd: &str, args: &[&str], ms: u64) -> String {
    let Ok(mut child) = Command::new(cmd).args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn() else { return String::new() };
    let began = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if began.elapsed() < Duration::from_millis(ms) => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return String::new();
            }
        }
    }
    let mut text = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_string(&mut text);
    }
    text
}

#[cfg(target_os = "macos")]
fn name_of(ip: &str) -> String {
    // `dscacheutil -q host -a ip_address 192.168.178.47` → `name: magen.fritz.box`
    let text = run_for("dscacheutil", &["-q", "host", "-a", "ip_address", ip], 1500);
    let name = text.lines().find_map(|l| l.trim().strip_prefix("name:")).map(|n| n.trim()).unwrap_or("");
    // Home routers add their own ending; the short name is what people know.
    name.split('.').next().unwrap_or("").to_string()
}

#[cfg(not(target_os = "macos"))]
fn name_of(ip: &str) -> String {
    let text = run_for("getent", &["hosts", ip], 1500);
    let name = text.split_whitespace().nth(1).unwrap_or("");
    // Home routers add their own ending; the short name is what people know.
    name.split('.').next().unwrap_or("").to_string()
}

fn look(ip: &str, mac: String, own: &BTreeSet<String>, began: Instant) -> Found {
    let this = own.contains(ip);
    // This computer's own network card, by the one that carries this address.
    let mac = if this { own_mac(ip) } else { mac };
    let hello = if this { String::new() } else { ssh_hello(ip) };
    let mut name = if this { run("hostname", &[]).map(|r| r.1.trim().to_string()).unwrap_or_default() } else { name_of(ip) };
    let (kind, why) = if mac.starts_with(SPARK_MAC) {
        if name.is_empty() {
            name = format!("spark-{}", mac.split(':').skip(4).collect::<String>());
        }
        (Kind::Spark, if hello.is_empty() { "A Spark's network card; it does not answer on SSH yet.".to_string() } else { "A Spark's network card, and SSH answers.".to_string() })
    } else if hello.contains("ROSSSH") {
        if name.is_empty() {
            name = "MikroTik".to_string();
        }
        (Kind::Switch, "MikroTik RouterOS answers on SSH.".to_string())
    } else if mikrotik(&mac) {
        if name.is_empty() {
            name = "MikroTik".to_string();
        }
        (Kind::Switch, if hello.is_empty() { "A network card made by MikroTik; SSH does not answer from here.".to_string() } else { "A network card made by MikroTik, and SSH answers.".to_string() })
    } else if let Some((_, maker)) = STORAGE_MACS.iter().find(|(m, _)| mac.starts_with(m)) {
        (Kind::Storage, format!("A network card made by {maker}{}.", if hello.is_empty() { "; SSH does not answer" } else { ", and SSH answers" }))
    } else if this {
        (Kind::Computer, "This computer.".to_string())
    } else if hello.contains("OpenSSH") {
        (Kind::Computer, "SSH answers.".to_string())
    } else {
        (Kind::Other, String::new())
    };
    Found { ip: ip.to_string(), mac, name, kind, why, this, at: began.elapsed().as_secs_f32(), also: vec![] }
}

/// Starts a search in the background; the caller reads the shared state as it fills.
pub fn start() -> Arc<Mutex<Scan>> {
    let shared = Arc::new(Mutex::new(Scan::default()));
    let out = shared.clone();
    std::thread::spawn(move || {
        let began = Instant::now();
        let (nets, mine) = networks();
        if nets.is_empty() {
            let mut s = out.lock().unwrap();
            s.error = Some("This computer has no local network to look through.".into());
            s.finished = true;
            return;
        }
        let own: BTreeSet<String> = nets.iter().map(|(_, ip)| ip.clone()).collect();
        let addresses: Arc<Vec<String>> = Arc::new(nets.iter().flat_map(|(p, _)| (1..=254).map(move |i| format!("{p}.{i}"))).collect());
        {
            let mut s = out.lock().unwrap();
            s.nets = nets.iter().map(|(p, _)| format!("{p}.0/24")).collect();
            s.total = addresses.len();
        }
        let next = Arc::new(AtomicUsize::new(0));
        let seen: Arc<Mutex<BTreeSet<String>>> = Arc::new(Mutex::new(BTreeSet::new()));
        let (own, mine) = (Arc::new(own), Arc::new(mine));
        let workers: Vec<_> = (0..48)
            .map(|_| {
                let (addresses, next, out, seen, own, mine) = (addresses.clone(), next.clone(), out.clone(), seen.clone(), own.clone(), mine.clone());
                std::thread::spawn(move || loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(ip) = addresses.get(i) else { break };
                    // This computer's second address in the same network is not another device.
                    if mine.contains(ip) && !own.contains(ip) {
                        out.lock().unwrap().done += 1;
                        continue;
                    }
                    #[cfg(target_os = "macos")]
                    let ping_args = ["-c", "1", "-W", "1000", ip.as_str()];
                    #[cfg(not(target_os = "macos"))]
                    let ping_args = ["-c", "1", "-W", "1", ip.as_str()];
                    let answered = own.contains(ip) || run("ping", &ping_args).is_some_and(|r| r.0);
                    // Some devices never answer a ping but do show their network card.
                    let (mac, fresh) = if own.contains(ip) { (String::new(), false) } else { mac_of(ip) };
                    if answered || (fresh && !mac.is_empty()) {
                        let found = look(ip, mac, &own, began);
                        seen.lock().unwrap().insert(ip.clone());
                        merge(&mut out.lock().unwrap().found, found);
                    }
                    out.lock().unwrap().done += 1;
                })
            })
            .collect();
        for w in workers {
            let _ = w.join();
        }
        let mut s = out.lock().unwrap();
        s.found.sort_by(|a, b| (a.kind, octet(&a.ip)).cmp(&(b.kind, octet(&b.ip))));
        s.finished = true;
    });
    shared
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(ip: &str, mac: &str, name: &str, kind: Kind) -> Found {
        Found { ip: ip.into(), mac: mac.into(), name: name.into(), kind, why: String::new(), this: false, at: 0.0, also: vec![] }
    }

    #[test]
    fn mikrotik_cards_are_switches() {
        for oui in MIKROTIK_MACS {
            assert!(mikrotik(&format!("{oui}:1f:79:ce")), "{oui}");
        }
        assert!(!mikrotik("4c:bb:47:e9:87:1c"));
        assert!(!mikrotik("6c:1f:f7:ab:5a:79"));
        assert!(!mikrotik(""));
    }

    #[test]
    fn macs_are_normalized() {
        assert_eq!(norm_mac("4:f4:1c:1f:79:ce"), "04:f4:1c:1f:79:ce");
        assert_eq!(norm_mac("AA:BB:CC:DD:EE:FF"), "aa:bb:cc:dd:ee:ff");
        assert_eq!(norm_mac("04:f4:1c:1f:79:ce"), "04:f4:1c:1f:79:ce");
    }

    // End-to-end on the rack's own network: the switch answers a ping but not SSH from here.
    // Run with: ORBIT_TEST_SWITCH=192.168.178.10 cargo test -- --ignored scan_finds
    #[test]
    #[ignore]
    fn scan_finds_the_switch() {
        let Ok(want) = std::env::var("ORBIT_TEST_SWITCH") else { return };
        let scan = start();
        let until = Instant::now() + Duration::from_secs(120);
        loop {
            {
                let s = scan.lock().unwrap();
                if s.finished {
                    let f = s.found.iter().find(|f| f.ip == want).unwrap_or_else(|| panic!("{want} not found in {:?}", s.found.iter().map(|f| (&f.ip, &f.kind)).collect::<Vec<_>>()));
                    assert_eq!(f.kind, Kind::Switch, "{want} found as {:?} ({})", f.kind, f.why);
                    return;
                }
            }
            assert!(Instant::now() < until, "the search did not finish in time");
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    #[test]
    fn a_device_with_several_addresses_is_one_card() {
        let mut list = vec![];
        merge(&mut list, found("10.0.0.5", "aa:01", "box", Kind::Computer));
        // Cable and Wi-Fi: another card, the same name.
        merge(&mut list, found("10.0.0.9", "aa:02", "box", Kind::Computer));
        // An old lease: the same card at another address.
        merge(&mut list, found("10.0.0.7", "aa:01", "", Kind::Computer));
        // Another device, and two unnamed things that are not merged by their empty names.
        merge(&mut list, found("10.0.0.6", "bb:01", "spark-1", Kind::Spark));
        merge(&mut list, found("10.0.0.20", "cc:01", "", Kind::Other));
        merge(&mut list, found("10.0.0.21", "cc:02", "", Kind::Other));
        assert_eq!(list.len(), 4);
        assert_eq!((list[0].ip.as_str(), list[0].also.clone()), ("10.0.0.5", vec!["10.0.0.7".to_string(), "10.0.0.9".to_string()]));
    }
}

fn octet(ip: &str) -> u32 {
    ip.split('.').filter_map(|p| p.parse::<u32>().ok()).fold(0, |a, p| a * 256 + p)
}
