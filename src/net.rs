//! What Setup › Network shows: how this computer reaches the rack right now, what it sees of the
//! local network (its own connection, each device and how fast it answers), and what Tailscale
//! says (this computer and the head in the tailnet, a direct path or a relay). It reads only.

use crate::rack::{self, Rack, Way};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

/// This computer's connection towards the rack's local network.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    /// The network card (`wlp0s20f3`), Wi-Fi or a cable, this computer's address on it.
    pub name: String,
    pub wifi: bool,
    pub address: String,
    /// Its speed as the card says it (`680 Mbit/s`), and the Wi-Fi network's name.
    pub speed: String,
    pub ssid: String,
}

/// One device of the rack, asked at its local address.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub name: String,
    pub address: String,
    /// A ping's round trip in milliseconds; `None`: no answer to a ping.
    pub ms: Option<f32>,
}

/// What Tailscale says on this computer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tail {
    /// Tailscale is installed here, and running (logged in, connected).
    pub installed: bool,
    pub running: bool,
    /// This computer in the tailnet: its name and address.
    pub name: String,
    pub address: String,
    /// The head in the tailnet: found, online, its name (`head.tail….ts.net`), the path to it
    /// (`direct 192.168.1.20:41641` or `relay fra`), and a ping's round trip over Tailscale.
    pub head_found: bool,
    pub head_online: bool,
    pub head_name: String,
    pub head_path: String,
    pub head_ms: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct Look {
    pub looking: bool,
    /// This computer is in the rack's local network now (a device answered at its local address).
    pub in_local: Option<bool>,
    /// The way the head is reached right now (see `rack::way`).
    pub now: Option<Way>,
    pub card: Option<Card>,
    pub devices: Vec<Seen>,
    pub tail: Tail,
}

pub type Shared = Arc<Mutex<Look>>;

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// One ping, its round trip in milliseconds.
fn ping(at: &str) -> Option<f32> {
    #[cfg(target_os = "macos")]
    let said = run("ping", &["-c", "1", "-W", "1000", "-n", at])?;
    #[cfg(not(target_os = "macos"))]
    let said = run("ping", &["-c", "1", "-W", "1", "-n", at])?;
    said.split("time=").nth(1)?.split_whitespace().next()?.parse().ok()
}

/// The card this computer would use for an address, from `route -n get`. None when the address
/// is not in a network this computer is in itself (the way goes through a router: a gateway).
#[cfg(target_os = "macos")]
fn card_for(address: &str) -> Option<Card> {
    let said = run("route", &["-n", "get", address])?;
    // A way through a router (not a directly attached network): not this computer's card.
    if said.lines().any(|l| l.trim_start().starts_with("gateway:") && !l.contains("link#")) {
        return None;
    }
    let name = said.lines().find_map(|l| l.trim().strip_prefix("interface:")).map(|s| s.trim().to_string())?;
    if name.is_empty() {
        return None;
    }
    let own = run("ipconfig", &["getifaddr", &name]).map(|s| s.trim().to_string()).unwrap_or_default();
    // Wi-Fi: the airport network this card is on, when it is one.
    let airport = run("networksetup", &["-getairportnetwork", &name]).unwrap_or_default();
    let wifi = airport.contains("Current Wi-Fi Network");
    let ssid = if wifi { airport.split(':').nth(1).map(|s| s.trim().to_string()).unwrap_or_default() } else { String::new() };
    Some(Card { name, wifi, address: own, speed: String::new(), ssid })
}

/// The card this computer would use for an address, from `ip route get`. None when the address
/// is not in a network this computer is in itself (the way goes through a router: `via`).
#[cfg(not(target_os = "macos"))]
fn card_for(address: &str) -> Option<Card> {
    let said = run("ip", &["-o", "route", "get", address])?;
    let words: Vec<&str> = said.split_whitespace().collect();
    if words.contains(&"via") {
        return None;
    }
    let after = |k: &str| words.iter().position(|w| *w == k).and_then(|i| words.get(i + 1)).map(|s| s.to_string()).unwrap_or_default();
    let name = after("dev");
    if name.is_empty() {
        return None;
    }
    let wifi = std::path::Path::new(&format!("/sys/class/net/{name}/wireless")).exists();
    let (mut speed, mut ssid) = (String::new(), String::new());
    if wifi {
        // `iw` where it is installed: the network's name and the speed it sends at.
        if let Some(link) = run("iw", &["dev", &name, "link"]) {
            ssid = link.lines().find_map(|l| l.trim().strip_prefix("SSID: ")).unwrap_or("").trim().to_string();
            speed = link.lines().find_map(|l| l.trim().strip_prefix("tx bitrate: ")).and_then(|r| r.split_whitespace().next()).and_then(|n| n.parse::<f32>().ok()).map(rate).unwrap_or_default();
        }
    } else if let Some(mbps) = std::fs::read_to_string(format!("/sys/class/net/{name}/speed")).ok().and_then(|s| s.trim().parse::<i64>().ok()).filter(|m| *m > 0) {
        speed = rate(mbps as f32);
    }
    Some(Card { name, wifi, address: after("src"), speed, ssid })
}

/// A speed in Mbit/s as people read it: `680 Mbit/s`, `1.9 Gbit/s`, `10 Gbit/s`.
#[cfg(any(not(target_os = "macos"), test))]
fn rate(mbps: f32) -> String {
    if mbps >= 1000.0 {
        let g = mbps / 1000.0;
        if (g - g.round()).abs() < 0.05 { format!("{:.0} Gbit/s", g) } else { format!("{g:.1} Gbit/s") }
    } else {
        format!("{mbps:.0} Mbit/s")
    }
}

/// The tailscale command on this computer: on PATH, or where the macOS app keeps it
/// (a GUI app gets a minimal PATH without /usr/local/bin).
pub(crate) fn tailscale_bin() -> Option<String> {
    if run("sh", &["-c", "command -v tailscale"]).is_some() {
        return Some("tailscale".to_string());
    }
    #[cfg(target_os = "macos")]
    for p in ["/usr/local/bin/tailscale", "/opt/homebrew/bin/tailscale", "/Applications/Tailscale.app/Contents/MacOS/Tailscale"] {
        if std::path::Path::new(p).is_file() {
            return Some(p.to_string());
        }
    }
    None
}

/// Tailscale's own view, from `tailscale status --json`.
fn tail(head_tailscale: &str) -> Tail {
    let bin = tailscale_bin();
    let mut t = Tail { installed: bin.is_some(), ..Tail::default() };
    let Some(bin) = bin else { return t };
    let Some(v) = run(&bin, &["status", "--json"]).and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()) else { return t };
    t.running = v["BackendState"].as_str() == Some("Running");
    let first_ip = |p: &serde_json::Value| p["TailscaleIPs"].as_array().and_then(|a| a.iter().filter_map(|x| x.as_str()).find(|x| x.contains('.'))).unwrap_or("").to_string();
    let dns = |p: &serde_json::Value| p["DNSName"].as_str().unwrap_or("").trim_end_matches('.').to_string();
    t.name = dns(&v["Self"]);
    t.address = first_ip(&v["Self"]);
    if let Some(head) = v["Peer"].as_object().and_then(|peers| peers.values().find(|p| !head_tailscale.is_empty() && first_ip(p) == head_tailscale)) {
        t.head_found = true;
        t.head_online = head["Online"].as_bool().unwrap_or(false);
        t.head_name = dns(head);
        let direct = head["CurAddr"].as_str().unwrap_or("");
        let relay = head["Relay"].as_str().unwrap_or("");
        t.head_path = if !direct.is_empty() { format!("direct ({direct})") } else if !relay.is_empty() { format!("through Tailscale's relay {relay:?}") } else { String::new() };
    }
    if t.running && t.head_found && t.head_online {
        t.head_ms = ping(head_tailscale);
    }
    t
}

/// Looks once, in the background: what is shown stays until the new answers are in.
pub fn look(shared: &Shared, rack: &Rack) {
    {
        let mut l = shared.lock().unwrap();
        if l.looking {
            return;
        }
        l.looking = true;
    }
    let (out, rack) = (shared.clone(), rack.clone());
    std::thread::spawn(move || {
        let card = card_for(&rack.head);
        let devices: Vec<Seen> = std::thread::scope(|s| {
            let asks: Vec<_> = rack.device.iter().filter(|d| !d.this).map(|d| s.spawn(move || Seen { name: if d.name.is_empty() { d.address.clone() } else { d.name.clone() }, address: d.address.clone(), ms: ping(&d.address) })).collect();
            asks.into_iter().filter_map(|a| a.join().ok()).collect()
        });
        let tail = tail(&rack.head_tailscale);
        let in_local = rack::in_local_network();
        let now = Some(rack::way(&rack.head));
        *out.lock().unwrap() = Look { looking: false, in_local, now, card, devices, tail };
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_computers_own_card_is_found() {
        // The loopback address is always there, without a router between.
        #[cfg(target_os = "macos")]
        let want = "lo0";
        #[cfg(not(target_os = "macos"))]
        let want = "lo";
        let c = card_for("127.0.0.1").expect("a card");
        assert_eq!((c.name.as_str(), c.wifi), (want, false));
        assert!(ping("127.0.0.1").is_some_and(|ms| ms >= 0.0));
        assert_eq!((rate(680.5), rate(1922.0), rate(10000.0), rate(2500.0)), ("680 Mbit/s".to_string(), "1.9 Gbit/s".to_string(), "10 Gbit/s".to_string(), "2.5 Gbit/s".to_string()));
    }
}
