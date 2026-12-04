//! The fast cables between the Sparks: which port of which Spark goes where (each Spark is
//! asked which network cards it sees on each fast port), and whether every cable has what
//! Vade's network guide asks for: an address at both ends in a subnet of its own, MTU 9000,
//! the same speed. For cables that have no addresses the app proposes them by the guide's
//! rule (each rail of each cable its own /24; the port-0 end is `.1`, the port-1 end `.2`)
//! and sets them through the helper, when the owner asks.

use crate::prep::{self, output};
use crate::rack::Device;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Port {
    /// The Spark's address and name, and the port's name there (`enp1s0f0np0`).
    pub spark: String,
    pub host: String,
    pub name: String,
    pub up: bool,
    /// Mb/s.
    pub speed: u32,
    pub mtu: u32,
    pub mac: String,
    /// Its address with prefix (`10.20.0.11/24`), if it has one.
    pub ip: String,
    /// Network cards it sees at the other end.
    pub sees: Vec<String>,
}

impl Port {
    /// 0 or 1: which of the Spark's two fast sockets (the name ends in `np0` or `np1`).
    pub fn socket(&self) -> u8 {
        self.name.ends_with('1') as u8
    }

    /// 0 or 1: which of the socket's two rails. One socket carries two network cards (the
    /// names start `enp…` and `enP…`), and each sees both cards at the other end.
    pub fn rail(&self) -> u8 {
        !self.name.starts_with("enp") as u8
    }

    fn subnet(&self) -> Option<String> {
        let (ip, bits) = self.ip.split_once('/')?;
        (bits == "24").then(|| ip.rsplit_once('.').map(|(net, _)| net.to_string())).flatten()
    }
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub looking: bool,
    pub ports: Vec<Port>,
    /// Pairs of ports joined by a cable (one pair per rail).
    pub links: Vec<(usize, usize)>,
    /// Subnets in use on any Spark, as `a.b.c`.
    pub taken: BTreeSet<String>,
    /// Sparks (by address) that have the helper, which setting addresses needs.
    pub helper: BTreeSet<String>,
    pub error: Option<String>,
    pub doing: Option<String>,
    pub said: Option<String>,
}

pub type Shared = Arc<Mutex<View>>;

const ASK: &str = r#"for i in /sys/class/net/en*; do n=$(basename "$i"); case $n in *np0|*np1) ;; *) continue ;; esac
ping -6 -c 1 -w 1 "ff02::1%$n" >/dev/null 2>&1
echo "port $n $(cat "$i/operstate") $(cat "$i/speed" 2>/dev/null || echo 0) $(cat "$i/mtu") $(cat "$i/address") $(ip -4 -o addr show dev "$n" | awk '{print $4}' | head -1)"
ip -6 neigh show dev "$n" | awk -v n="$n" '{for (i = 1; i < NF; i++) if ($i == "lladdr") print "sees", n, $(i + 1)}'
done
ip -4 route show | awk '{print "route", $1}'
sudo -n /usr/local/sbin/orbit-app-helper status >/dev/null 2>&1 && echo helper
true"#;

fn parse(d: &Device, text: &str, v: &mut View) {
    for line in text.lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        match w.first().copied() {
            Some("port") if w.len() >= 6 => v.ports.push(Port {
                spark: d.address.clone(),
                host: d.name.clone(),
                name: w[1].to_string(),
                up: w[2] == "up",
                speed: w[3].parse().unwrap_or(0),
                mtu: w[4].parse().unwrap_or(0),
                mac: w[5].to_lowercase(),
                ip: w.get(6).unwrap_or(&"").to_string(),
                sees: vec![],
            }),
            Some("sees") if w.len() >= 3 => {
                if let Some(p) = v.ports.iter_mut().rev().find(|p| p.spark == d.address && p.name == w[1]) {
                    p.sees.push(w[2].to_lowercase());
                }
            }
            Some("route") if w.len() >= 2 => {
                if let Some((net, _)) = w[1].split('/').next().and_then(|ip| ip.rsplit_once('.')) {
                    v.taken.insert(net.to_string());
                }
            }
            Some("helper") => {
                v.helper.insert(d.address.clone());
            }
            _ => {}
        }
    }
}

/// A cable joins two ports when one sees the other's network card. Each rail is paired with
/// the same rail at the other end, as Vade's guide lays the addresses out.
fn link(ports: &[Port]) -> Vec<(usize, usize)> {
    let mut out = BTreeSet::new();
    for (i, p) in ports.iter().enumerate() {
        for mac in &p.sees {
            if let Some(j) = ports.iter().position(|q| q.mac == *mac && q.spark != p.spark && q.rail() == p.rail()) {
                out.insert((i.min(j), i.max(j)));
            }
        }
    }
    out.into_iter().collect()
}

/// Whether a cable has what Vade asks for; else what is missing, in a few words.
pub fn verdict(a: &Port, b: &Port) -> Result<(), String> {
    if !a.up || !b.up {
        return Err("the link is down".into());
    }
    match (a.subnet(), b.subnet()) {
        (Some(x), Some(y)) if x == y => {}
        (Some(_), Some(_)) => return Err("the two ends are in different subnets".into()),
        _ => return Err("no address yet".into()),
    }
    if a.mtu != 9000 || b.mtu != 9000 {
        return Err(format!("MTU {} and {}, Vade wants 9000", a.mtu, b.mtu));
    }
    if a.speed != b.speed {
        return Err("the two ends run at different speeds".into());
    }
    Ok(())
}

/// Addresses for every cable that has none, by the guide's rule: a /24 of its own for each
/// rail of each cable (`10.<second>.<n>`, skipping what is in use), `.1` at the port-0 end
/// and `.2` at the port-1 end. Per Spark address: the `<port> <address/24>` pairs to set.
pub fn propose(v: &View, second: u8) -> BTreeMap<String, Vec<(String, String)>> {
    let mut out: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut n = 0u32;
    for (i, j) in &v.links {
        let (a, b) = (&v.ports[*i], &v.ports[*j]);
        if !a.ip.is_empty() || !b.ip.is_empty() {
            continue;
        }
        let net = loop {
            let net = format!("10.{second}.{n}");
            n += 1;
            if !v.taken.contains(&net) || n > 250 {
                break net;
            }
        };
        // The port-0 end is .1; two ends on the same socket number: the first found is .1.
        let (one, two) = if a.socket() <= b.socket() { (a, b) } else { (b, a) };
        out.entry(one.spark.clone()).or_default().push((one.name.clone(), format!("{net}.1/24")));
        out.entry(two.spark.clone()).or_default().push((two.name.clone(), format!("{net}.2/24")));
    }
    out
}

fn read(shared: &Shared, sparks: &[Device]) {
    let mut v = View::default();
    // Every Spark at once (one that is off would otherwise hold up the others by its timeout),
    // read in the rack's order.
    let asks: Vec<_> = sparks
        .iter()
        .cloned()
        .map(|d| std::thread::spawn(move || {
            let said = if d.this { output(std::process::Command::new("bash").args(["-c", ASK]), None) } else { output(prep::ssh(&d.address, &d.user).arg(ASK), None) };
            (d, said)
        }))
        .collect();
    for a in asks {
        let Ok((d, said)) = a.join() else { continue };
        match said {
            Ok(text) => parse(&d, &text, &mut v),
            Err(e) => v.error = Some(format!("{}: {e}", d.name)),
        }
    }
    v.links = link(&v.ports);
    let mut s = shared.lock().unwrap();
    (v.doing, v.said) = (s.doing.take(), s.said.take());
    *s = v;
}

/// Starts asking every Spark about its fast ports. Reads only (one ping to all neighbours per port).
pub fn look(sparks: Vec<Device>) -> Shared {
    let shared: Shared = Arc::new(Mutex::new(View { looking: true, ..View::default() }));
    let out = shared.clone();
    std::thread::spawn(move || read(&out, &sparks));
    shared
}

/// Sets the proposed addresses, with MTU 9000, through each Spark's helper.
pub fn apply(shared: &Shared, sparks: Vec<Device>, plan: BTreeMap<String, Vec<(String, String)>>) {
    let name_ok = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'/');
    if !plan.values().flatten().all(|(port, ip)| name_ok(port) && name_ok(ip)) {
        return;
    }
    shared.lock().unwrap().doing = Some("Setting the addresses".into());
    let shared = shared.clone();
    std::thread::spawn(move || {
        let mut said = Ok("The addresses are set.".to_string());
        for d in sparks.iter().filter(|d| plan.contains_key(&d.address)) {
            let words: Vec<String> = plan[&d.address].iter().flat_map(|(port, ip)| [port.clone(), ip.clone()]).collect();
            let set = format!("sudo -n /usr/local/sbin/orbit-app-helper ring-up 9000 {} 2>&1", words.join(" "));
            // The Spark the app runs on is set here, the others over SSH (as they are read).
            let done = if d.this { output(std::process::Command::new("bash").args(["-c", &set]), None) } else { output(prep::ssh(&d.address, &d.user).arg(&set), None) };
            if let Err(e) = done {
                said = Err(format!("{}: {e}", d.name));
                break;
            }
        }
        {
            let mut v = shared.lock().unwrap();
            (v.doing, v.said) = (None, Some(said.unwrap_or_else(|e| e)));
        }
        read(&shared, &sparks);
    });
}

/// What moves on the cables right now, how healthy each port is, and the speed tests: read while
/// the Cables view is open. Keyed by (Spark address, port name).
#[derive(Clone, Debug, Default)]
pub struct Live {
    /// Bytes a second in and out.
    pub rates: BTreeMap<(String, String), (f64, f64)>,
    /// Errors counted since the Spark started, and how often the link went down.
    pub health: BTreeMap<(String, String), (u64, u64)>,
    /// A speed test per cable (keyed by both ends), and the one under way.
    pub tests: BTreeMap<String, String>,
    pub testing: Option<String>,
}

pub type LiveShared = Arc<Mutex<Live>>;

const COUNT: &str = r#"for i in /sys/class/net/en*; do n=$(basename "$i"); case $n in *np0|*np1) ;; *) continue ;; esac
s="$i/statistics"; echo "count $n $(cat $s/rx_bytes) $(cat $s/tx_bytes) $(( $(cat $s/rx_errors) + $(cat $s/tx_errors) )) $(cat $i/carrier_changes 2>/dev/null || echo 0)"
done"#;

fn on(d: &Device, script: &str) -> Result<String, String> {
    if d.this { output(std::process::Command::new("bash").args(["-c", script]), None) } else { output(prep::ssh(&d.address, &d.user).arg(script), None) }
}

/// Reads every Spark's cable counters every two seconds while `alive`, turning them into rates.
pub fn watch(sparks: Vec<Device>, alive: Arc<std::sync::atomic::AtomicBool>) -> LiveShared {
    let shared: LiveShared = Arc::new(Mutex::new(Live::default()));
    for d in sparks {
        let (out, alive) = (shared.clone(), alive.clone());
        std::thread::spawn(move || {
            let mut before: BTreeMap<String, (u64, u64, std::time::Instant)> = BTreeMap::new();
            while alive.load(std::sync::atomic::Ordering::Relaxed) {
                if let Ok(text) = on(&d, COUNT) {
                    let now = std::time::Instant::now();
                    let mut l = out.lock().unwrap();
                    for w in text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>()).filter(|w| w.len() == 6 && w[0] == "count") {
                        let n = |k: usize| w[k].parse::<u64>().unwrap_or(0);
                        let (rx, tx) = (n(2), n(3));
                        if let Some((r0, t0, at)) = before.get(w[1]) {
                            let secs = now.duration_since(*at).as_secs_f64().max(0.1);
                            l.rates.insert((d.address.clone(), w[1].to_string()), (rx.saturating_sub(*r0) as f64 / secs, tx.saturating_sub(*t0) as f64 / secs));
                        }
                        l.health.insert((d.address.clone(), w[1].to_string()), (n(4), n(5)));
                        before.insert(w[1].to_string(), (rx, tx, now));
                    }
                }
                std::thread::sleep(std::time::Duration::from_secs(2));
            }
        });
    }
    shared
}

/// Vade's own verdict on the cabling (`vade cable --json`, run on the head): the order of the
/// Sparks it found, how many links, and the faults in its words.
#[derive(Clone, Debug, Default)]
pub struct VadeCable {
    pub ok: bool,
    pub order: Vec<String>,
    pub links: usize,
    pub faults: Vec<String>,
}

pub fn parse_vade_cable(text: &str) -> Option<VadeCable> {
    let v: serde_json::Value = serde_json::from_str(text.trim()).ok()?;
    (v["schema"].as_str() == Some("vade.cable.v1")).then(|| VadeCable {
        ok: v["ok"].as_bool().unwrap_or(false),
        order: v["order"].as_array().into_iter().flatten().filter_map(|o| o.as_str().map(str::to_string)).collect(),
        links: v["links"].as_array().map_or(0, |l| l.len()),
        faults: v["faults"].as_array().into_iter().flatten().map(|f| f.as_str().map(str::to_string).unwrap_or_else(|| f.to_string())).collect(),
    })
}

/// Asks Vade on the head for its cable check, in the background. Reads only.
pub fn vade_cable(head: &Device) -> Arc<Mutex<Option<Result<VadeCable, String>>>> {
    let out = Arc::new(Mutex::new(None));
    let (o, head) = (out.clone(), head.clone());
    std::thread::spawn(move || {
        let said = output(&mut crate::engine::on_head(&head, "timeout 120 vade cable --json 2>/dev/null"), None);
        *o.lock().unwrap() = Some(match said.as_deref().ok().and_then(parse_vade_cable) {
            Some(c) => Ok(c),
            None => Err(said.err().unwrap_or_else(|| "Vade gave no cable report (an older Vade, or no setup of several Sparks yet).".into())),
        });
    });
    out
}

/// The key of a cable's speed test: both ends.
pub fn test_key(a: &Port, b: &Port) -> String {
    format!("{}/{}-{}/{}", a.spark, a.name, b.spark, b.name)
}

/// Sends 4 GiB of zeros from `from` to `to` over the cable (to `to_ip`), nothing written to disk,
/// and says how fast: the receiver listens first (checked with `ss`), and stops after.
pub fn speed_test(live: &LiveShared, from: Device, to: Device, to_ip: String, key: String) {
    if !to_ip.bytes().all(|b| b.is_ascii_digit() || b == b'.') || to_ip.is_empty() {
        return;
    }
    live.lock().unwrap().testing = Some(key.clone());
    let live = live.clone();
    std::thread::spawn(move || {
        const PORT: u16 = 29981;
        // The listener takes the test only on the cable's address, not on every network.
        let to_ip_listen = to_ip.clone();
        let said = (|| -> Result<String, String> {
            let listen = std::thread::spawn({
                let to = to.clone();
                move || on(&to, &format!("timeout 60 nc -l {ip} {PORT} > /dev/null", ip = to_ip_listen))
            });
            let mut up = false;
            for _ in 0..40 {
                if on(&to, &format!("ss -ltnH 'sport = :{PORT}'")).is_ok_and(|t| !t.trim().is_empty()) {
                    up = true;
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            if !up {
                return Err(format!("{} did not start listening.", to.name));
            }
            let t = on(&from, &format!("a=$(date +%s.%N); dd if=/dev/zero bs=1M count=4096 2>/dev/null | nc -N {to_ip} {PORT} && b=$(date +%s.%N) && echo \"$a $b\""))?;
            let _ = listen.join();
            let w: Vec<f64> = t.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            match w.as_slice() {
                [a, b] if b > a => Ok(format!("{:.1} GB/s", 4096.0 * 1048576.0 / (b - a) / 1e9)),
                _ => Err("no time came back".into()),
            }
        })();
        let _ = on(&to, &format!("pkill -f 'nc -l [0-9.]* [{}]{}'", &PORT.to_string()[..1], &PORT.to_string()[1..]));
        let mut l = live.lock().unwrap();
        l.testing = None;
        l.tests.insert(key, said.unwrap_or_else(|e| format!("failed: {e}")));
    });
}

/// What the cabling allows, for models that span Sparks: the pairs joined by a cable whose ends
/// match, and whether all of them form one closed ring.
pub fn allows(v: &View) -> (Vec<(String, String)>, Option<usize>) {
    let mut pairs: Vec<(String, String)> = vec![];
    for (i, j) in &v.links {
        let (a, b) = (&v.ports[*i], &v.ports[*j]);
        if verdict(a, b).is_ok() {
            let p = if a.host < b.host { (a.host.clone(), b.host.clone()) } else { (b.host.clone(), a.host.clone()) };
            if !pairs.contains(&p) {
                pairs.push(p);
            }
        }
    }
    let hosts: BTreeSet<String> = pairs.iter().flat_map(|(a, b)| [a.clone(), b.clone()]).collect();
    // A ring: every Spark has exactly two partners, and walking them visits all.
    let partners = |h: &String| pairs.iter().filter(|(a, b)| a == h || b == h).count();
    let ring = (hosts.len() >= 3 && hosts.iter().all(|h| partners(h) == 2)).then(|| {
        let start = hosts.iter().next().unwrap();
        let (mut seen, mut at) = (vec![start.clone()], start.clone());
        while let Some(next) = pairs.iter().filter_map(|(a, b)| if *a == at { Some(b) } else if *b == at { Some(a) } else { None }).find(|h| !seen.contains(h)) {
            seen.push(next.clone());
            at = next.clone();
        }
        seen.len()
    });
    let ring = ring.filter(|n| *n == hosts.len());
    (pairs, ring)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spark(n: u8) -> Device {
        Device { name: format!("s{n}"), address: format!("192.168.1.{n}"), mac: String::new(), kind: "spark".into(), this: false, user: "u".into(), ssh: String::new(), models: String::new(), own: String::new(), drawing: String::new() }
    }

    #[test]
    fn cables_are_found_judged_and_given_addresses() {
        let mut v = View::default();
        parse(&spark(1), "port enp1s0f0np0 up 200000 1500 aa:00:00:00:00:10\nsees enp1s0f0np0 aa:00:00:00:00:21\nsees enp1s0f0np0 aa:00:00:00:00:25\nport enP2p1s0f0np0 up 200000 1500 aa:00:00:00:00:14\nsees enP2p1s0f0np0 aa:00:00:00:00:25\nroute default\nroute 10.77.0.0/24\nroute 192.168.1.0/24\nhelper\n", &mut v);
        parse(&spark(2), "port enp1s0f1np1 up 200000 1500 aa:00:00:00:00:21\nsees enp1s0f1np1 aa:00:00:00:00:10\nport enP2p1s0f1np1 up 200000 1500 aa:00:00:00:00:25\n", &mut v);
        v.links = link(&v.ports);
        assert_eq!(v.links, vec![(0, 2), (1, 3)]);
        assert_eq!(verdict(&v.ports[0], &v.ports[2]), Err("no address yet".into()));
        assert!(v.helper.contains("192.168.1.1") && v.taken.contains("10.77.0"));
        // 10.77.0 is in use: the first cable gets 10.77.1, the second 10.77.2.
        let plan = propose(&v, 77);
        assert_eq!(plan["192.168.1.1"], vec![("enp1s0f0np0".to_string(), "10.77.1.1/24".to_string()), ("enP2p1s0f0np0".to_string(), "10.77.2.1/24".to_string())]);
        assert_eq!(plan["192.168.1.2"][0], ("enp1s0f1np1".to_string(), "10.77.1.2/24".to_string()));
        let (mut a, mut b) = (v.ports[0].clone(), v.ports[2].clone());
        (a.ip, b.ip, a.mtu, b.mtu) = ("10.77.1.1/24".into(), "10.77.1.2/24".into(), 9000, 9000);
        assert_eq!(verdict(&a, &b), Ok(()));
        b.mtu = 1500;
        assert!(verdict(&a, &b).unwrap_err().contains("9000"));
        assert!(std::process::Command::new("sh").args(["-n", "-c", ASK]).status().unwrap().success());
        assert!(std::process::Command::new("sh").args(["-n", "-c", COUNT]).status().unwrap().success());
    }

    #[test]
    fn vades_cable_report_is_read() {
        let c = parse_vade_cable(r#"{"schema":"vade.cable.v1","ok":true,"links":[{"a":"x","b":"y"},{"a":"y","b":"z"}],"order":["spark-a1","spark-b2"],"reordered":false,"faults":[]}"#).unwrap();
        assert!(c.ok && c.links == 2 && c.order == ["spark-a1", "spark-b2"] && c.faults.is_empty());
        assert!(parse_vade_cable("not json").is_none() && parse_vade_cable(r#"{"schema":"other"}"#).is_none());
    }

    #[test]
    fn a_ring_and_its_pairs_are_seen() {
        let port = |spark: &str, name: &str, ip: &str| Port { spark: spark.into(), host: spark.into(), name: name.into(), up: true, speed: 200000, mtu: 9000, mac: String::new(), ip: ip.into(), sees: vec![] };
        // a-b, b-c, c-d, d-a: one rail each.
        let ends = [("a", "b", "10.1.0"), ("b", "c", "10.1.1"), ("c", "d", "10.1.2"), ("d", "a", "10.1.3")];
        let mut v = View::default();
        for (x, y, net) in ends {
            v.ports.push(port(x, "enp1s0f0np0", &format!("{net}.1/24")));
            v.ports.push(port(y, "enp1s0f1np1", &format!("{net}.2/24")));
            v.links.push((v.ports.len() - 2, v.ports.len() - 1));
        }
        let (pairs, ring) = allows(&v);
        assert_eq!((pairs.len(), ring), (4, Some(4)));
        // Without one cable: three pairs, no ring.
        v.links.pop();
        let (pairs, ring) = allows(&v);
        assert_eq!((pairs.len(), ring), (3, None));
    }
}
