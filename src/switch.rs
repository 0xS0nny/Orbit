//! The switch: its ports with their speeds, and which device of the rack is on which port. It reads only.
//!
//! A MikroTik (RouterOS) is asked itself, through the head or the app's own way in. Any other
//! switch, or one the app has no way into, is found from the other side: most managed switches
//! announce themselves on every port (LLDP), and a device that listens (`lldpd`, as on a Spark)
//! knows the switch's name and the port it is plugged into. The speed is the device's own card's.

use crate::engine::{on_head, safe};
use crate::prep::{self, output};
use crate::rack::Device;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Port {
    pub name: String,
    /// The speed it runs at, as the switch says it (`10Gbps`).
    pub rate: String,
    /// Network cards seen on it.
    pub macs: Vec<String>,
    /// A combo port whose SFP+ cage is the one in use (RouterOS's `combo-state`), not its RJ45 socket.
    pub sfp: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Switch {
    /// Its own name, as it announces it (LLDP); empty when read from RouterOS.
    pub name: String,
    /// Found from its neighbours' side (LLDP), not asked itself.
    pub heard: bool,
    /// It is a MikroTik: it answered as RouterOS, or announces itself as one. Only then does the
    /// app put the maker's name to it, or draw a front it knows.
    pub mikrotik: bool,
    pub board: String,
    pub version: String,
    pub uptime: String,
    pub ports: Vec<Port>,
}

const ASK: &str = "/interface ethernet monitor [find where running] once; /interface bridge host print terse where !local; /system resource print";

fn parse(text: &str) -> Switch {
    let mut sw = Switch { mikrotik: true, ..Switch::default() };
    let (mut names, mut rates): (Vec<String>, Vec<String>) = (vec![], vec![]);
    // Where each port's column starts: `combo-state` has words under the combo ports only.
    let mut columns: Vec<usize> = vec![];
    let mut sfp: Vec<String> = vec![];
    let mut seen: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some((key, rest)) = line.split_once(": ") {
            let words = || rest.split_whitespace().map(str::to_string).collect::<Vec<_>>();
            match key.trim() {
                "name" => {
                    names = words();
                    // Each column's start, counted from where the values start (the keys are right-aligned).
                    columns = rest.char_indices().filter(|(i, c)| !c.is_whitespace() && (*i == 0 || rest[..*i].ends_with(' '))).map(|(i, _)| i).collect();
                }
                // The word that starts right at each column; none where the column is empty.
                "combo-state" => sfp = columns.iter().map(|&c| rest.get(c..).filter(|r| r.starts_with(|ch: char| !ch.is_whitespace()) && (c == 0 || rest[..c].ends_with(' '))).and_then(|r| r.split_whitespace().next()).unwrap_or("").to_string()).collect(),
                "rate" => rates = words(),
                "version" => sw.version = rest.split_whitespace().next().unwrap_or("").to_string(),
                "board-name" => sw.board = rest.trim().to_string(),
                "uptime" => sw.uptime = rest.trim().to_string(),
                _ => {}
            }
        }
        // One line per network card the switch has seen: `mac-address=… on-interface=…`.
        let field = |k: &str| line.split_whitespace().find_map(|w| w.strip_prefix(k));
        if let (Some(mac), Some(port)) = (field("mac-address="), field("on-interface=")) {
            seen.entry(port.to_string()).or_default().push(mac.to_lowercase());
        }
    }
    sw.ports = names.into_iter().enumerate().map(|(i, name)| Port { rate: rates.get(i).cloned().unwrap_or_default(), macs: seen.remove(&name).unwrap_or_default(), sfp: sfp.get(i).is_some_and(|w| !w.is_empty() && w != "copper"), name }).collect();
    sw
}

/// The ports that are up and their speed, from `/interface ethernet monitor … once`: a wide
/// table may come in several blocks of `name:` and `rate:` lines, read one after the other.
pub(crate) fn rates(text: &str) -> Vec<(String, String)> {
    let (mut names, mut rates): (Vec<String>, Vec<String>) = (vec![], vec![]);
    for line in text.lines() {
        if let Some((key, rest)) = line.trim().split_once(": ") {
            match key.trim() {
                "name" => names.extend(rest.split_whitespace().map(str::to_string)),
                "rate" => rates.extend(rest.split_whitespace().map(str::to_string)),
                _ => {}
            }
        }
    }
    names.into_iter().zip(rates).collect()
}

/// Asks the switch through the head, which reaches it as `switch.ssh`.
pub fn read(head: &Device, switch: &Device) -> Result<Switch, String> {
    // The way the app itself has into it comes first; an older setting reads it through the head.
    if !switch.own.is_empty() || !switch.user.is_empty() {
        let sw = parse(&prep::switch_ask(switch, ASK).map_err(|e| format!("Could not query it: {e}"))?);
        return if sw.ports.is_empty() { Err("It answered, but not with ports: only MikroTik RouterOS is supported so far.".into()) } else { Ok(sw) };
    }
    if !safe(&switch.ssh) {
        return Err("The app has no way into this switch yet.".into());
    }
    // The switch drops a connection now and then: once more before giving up.
    let ask = format!("ssh -o BatchMode=yes -o ConnectTimeout=6 {} \"{ASK}\"", switch.ssh);
    let said = output(&mut on_head(head, &ask), None).or_else(|_| output(&mut on_head(head, &ask), None)).map_err(|e| format!("The head could not ask it: {e}"))?;
    let sw = parse(&said);
    if sw.ports.is_empty() { Err("It answered, but not with ports: only MikroTik RouterOS is supported so far.".into()) } else { Ok(sw) }
}

/// What a device that listens for its neighbours says, and its own cards: `lldpctl` and /sys.
const HEAR: &str = r#"lldpctl -f keyvalue 2>/dev/null; for i in /sys/class/net/*; do n=${i##*/}; echo "card.$n.mac=$(cat $i/address 2>/dev/null)"; echo "card.$n.speed=$(cat $i/speed 2>/dev/null)"; done"#;

/// One switch port a device is on, as that device hears it.
#[derive(Clone, Debug, PartialEq)]
struct Heard {
    /// The switch: its own address on the wire (to tell switches apart), name, description.
    chassis: String,
    name: String,
    descr: String,
    port: String,
    /// The card of the device on that port, and its speed in Mb/s.
    mac: String,
    speed: u32,
}

fn hear(text: &str) -> Vec<Heard> {
    let card = |c: &str, k: &str| text.lines().find_map(|l| l.strip_prefix(&format!("card.{c}.{k}="))).unwrap_or("").trim().to_string();
    // One neighbour after another, each starting with its `lldp.<card>.via=` line: a card can
    // hear several (a Spark hears the others over its fast cables, too).
    let mut neighbours: Vec<(String, BTreeMap<String, String>)> = vec![];
    for line in text.lines() {
        let Some((key, value)) = line.strip_prefix("lldp.").and_then(|l| l.split_once('=')) else { continue };
        let Some((c, field)) = key.split_once('.') else { continue };
        if field == "via" || neighbours.last().is_none_or(|(last, _)| last != c) {
            neighbours.push((c.to_string(), BTreeMap::new()));
        }
        if let Some((_, fields)) = neighbours.last_mut() {
            fields.entry(field.to_string()).or_insert_with(|| value.trim().to_string());
        }
    }
    neighbours
        .into_iter()
        .filter_map(|(c, f)| {
            let at = |k: &str| f.get(k).cloned().unwrap_or_default();
            let port = [at("port.ifname"), at("port.id"), at("port.descr")].into_iter().find(|p| !p.is_empty())?;
            Some(Heard { chassis: at("chassis.mac").to_lowercase(), name: at("chassis.name"), descr: at("chassis.descr"), port, mac: card(&c, "mac").to_lowercase(), speed: card(&c, "speed").parse().unwrap_or(0) })
        })
        .filter(|h| !h.chassis.is_empty() && !h.mac.is_empty())
        .collect()
}

/// A speed as switches write it: `10Gbps`, `2.5Gbps`, `100Mbps`.
fn rate(mbps: u32) -> String {
    match mbps {
        0 => String::new(),
        m if m >= 1000 && m % 1000 == 0 => format!("{}Gbps", m / 1000),
        m if m >= 1000 => format!("{}Gbps", m as f32 / 1000.0),
        m => format!("{m}Mbps"),
    }
}

/// The model in a switch's description: a MikroTik says it last (`… CRS312-4C+8XG`), others
/// are kept short.
fn model(descr: &str) -> String {
    if descr.starts_with("MikroTik") {
        return descr.split_whitespace().last().unwrap_or("").to_string();
    }
    let first = descr.split([',', '\n']).next().unwrap_or("").trim();
    first.chars().take(40).collect()
}

/// The switch the rack's devices are plugged into, from what they hear: the one most of their
/// own cards (the rack's addresses) are on, with every port a device of the rack is on.
fn gather(heard: &[Heard], rack_macs: &[String]) -> Option<Switch> {
    let on_rack = |h: &Heard| rack_macs.iter().any(|m| m.eq_ignore_ascii_case(&h.mac));
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for h in heard.iter().filter(|h| on_rack(h)) {
        *counts.entry(h.chassis.as_str()).or_default() += 1;
    }
    let chassis = counts.into_iter().max_by_key(|(_, n)| *n)?.0.to_string();
    let mine: Vec<&Heard> = heard.iter().filter(|h| h.chassis == chassis).collect();
    let first = mine.first()?;
    let mut ports: Vec<Port> = vec![];
    for h in &mine {
        match ports.iter_mut().find(|p| p.name == h.port) {
            Some(p) => p.macs.push(h.mac.clone()),
            None => ports.push(Port { name: h.port.clone(), rate: rate(h.speed), macs: vec![h.mac.clone()], sfp: false }),
        }
    }
    // In the switch's own order: ether2 before ether10.
    let key = |n: &str| {
        let digits: String = n.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
        (n[..n.len() - digits.len()].to_string(), digits.parse::<u32>().unwrap_or(0))
    };
    ports.sort_by_key(|p| key(&p.name));
    // Its name as it gives it; a switch that gives none is just a switch.
    let name = if first.name.is_empty() { "Switch".to_string() } else { first.name.clone() };
    Some(Switch { name, heard: true, mikrotik: first.descr.starts_with("MikroTik"), board: model(&first.descr), ports, ..Switch::default() })
}

/// The switch as the rack's devices hear it: each device the app can log in to is asked at once
/// (a Spark listens; others may not, and then say nothing). `None` when none hears one.
pub fn heard(devices: &[Device]) -> Option<Switch> {
    let rack_macs: Vec<String> = devices.iter().filter(|d| !d.mac.is_empty()).map(|d| d.mac.to_lowercase()).collect();
    let all: Vec<Heard> = std::thread::scope(|s| {
        let asks: Vec<_> = devices
            .iter()
            .filter(|d| d.kind != "switch" && (d.this || !d.user.is_empty()))
            .map(|d| s.spawn(move || output(&mut on_head(d, &format!("timeout 8 sh -c '{}'", HEAR.replace('\'', r"'\''"))), None).map(|t| hear(&t)).unwrap_or_default()))
            .collect();
        asks.into_iter().flat_map(|a| a.join().unwrap_or_default()).collect()
    });
    gather(&all, &rack_macs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_is_heard_from_its_neighbours() {
        let spark = |card: &str, mac: &str, port: &str| format!("lldp.{card}.via=LLDP\nlldp.{card}.chassis.mac=02:00:00:00:00:01\nlldp.{card}.chassis.name=CRS312\nlldp.{card}.chassis.descr=MikroTik RouterOS 7.25.2 2026-11-20 11:11:10 CRS312-4C+8XG\nlldp.{card}.port.ifname={port}\nlldp.{card}.port.descr=bridge/{port}\ncard.{card}.mac={mac}\ncard.{card}.speed=10000\ncard.lo.mac=00:00:00:00:00:00\ncard.lo.speed=\n");
        // The fast card hears two other Sparks: two neighbours on one card, each read whole.
        let fast = "lldp.np0.via=LLDP\nlldp.np0.chassis.mac=4c:bb:47:00:00:0a\nlldp.np0.chassis.name=spark-a\nlldp.np0.port.ifname=np0\nlldp.np0.via=LLDP\nlldp.np0.chassis.mac=4c:bb:47:00:00:0b\nlldp.np0.chassis.name=spark-b\nlldp.np0.port.ifname=np1\ncard.np0.mac=4c:bb:47:00:00:0c\ncard.np0.speed=200000\n";
        let two = hear(fast);
        assert_eq!(two.iter().map(|h| (h.name.as_str(), h.port.as_str(), h.speed)).collect::<Vec<_>>(), vec![("spark-a", "np0", 200000), ("spark-b", "np1", 200000)]);
        let a = hear(&spark("enP7s7", "4c:bb:47:00:00:01", "ether2"));
        assert_eq!(a, vec![Heard { chassis: "02:00:00:00:00:01".into(), name: "CRS312".into(), descr: "MikroTik RouterOS 7.25.2 2026-11-20 11:11:10 CRS312-4C+8XG".into(), port: "ether2".into(), mac: "4c:bb:47:00:00:01".into(), speed: 10000 }]);
        let mut all = a;
        all.extend(hear(&spark("enP7s7", "4c:bb:47:00:00:02", "ether10")));
        all.extend(hear(&spark("eno1", "00:11:22:33:44:55", "ether1")));
        // Another switch, heard on a card that is not the rack's address: not the rack's switch.
        all.push(Heard { chassis: "aa:aa:aa:aa:aa:aa".into(), name: "other".into(), descr: String::new(), port: "1".into(), mac: "4c:bb:47:00:00:09".into(), speed: 200000 });
        let sw = gather(&all, &["4c:bb:47:00:00:01".into(), "4C:BB:47:00:00:02".into()]).unwrap();
        assert_eq!((sw.name.as_str(), sw.board.as_str(), sw.heard, sw.mikrotik), ("CRS312", "CRS312-4C+8XG", true, true));
        // Another maker: its own name, never the MikroTik's; none given, just a switch.
        let other = |name: &str| format!("lldp.e0.via=LLDP\nlldp.e0.chassis.mac=00:1b:21:00:00:01\nlldp.e0.chassis.name={name}\nlldp.e0.chassis.descr=GS724T Smart Switch\nlldp.e0.port.ifname=g3\ncard.e0.mac=4c:bb:47:00:00:01\ncard.e0.speed=1000\n");
        let office = gather(&hear(&other("office-sw")), &["4c:bb:47:00:00:01".into()]).unwrap();
        assert_eq!((office.name.as_str(), office.board.as_str(), office.mikrotik, office.ports[0].rate.as_str()), ("office-sw", "GS724T Smart Switch", false, "1Gbps"));
        assert_eq!(gather(&hear(&other("")), &["4c:bb:47:00:00:01".into()]).unwrap().name, "Switch");
        assert_eq!(sw.ports.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["ether1", "ether2", "ether10"]);
        assert_eq!((sw.ports[1].rate.as_str(), sw.ports[1].macs.clone()), ("10Gbps", vec!["4c:bb:47:00:00:01".to_string()]));
        assert!(gather(&all, &["ff:ff:ff:ff:ff:ff".into()]).is_none());
        assert_eq!((rate(2500), rate(200000), rate(100), rate(0)), ("2.5Gbps".to_string(), "200Gbps".to_string(), "100Mbps".to_string(), String::new()));
        assert_eq!(model("Cisco IOS Software, C2960 Software (C2960-LANBASEK9-M)"), "Cisco IOS Software");
        assert!(std::process::Command::new("sh").args(["-n", "-c", HEAR]).status().unwrap().success());
    }

    #[test]
    fn port_speeds_are_read_across_blocks() {
        let text = "  name: combo1   combo3\n  rate: 10Gbps   2.5Gbps\n\n  name: ether1\n  rate: 5Gbps\n";
        assert_eq!(rates(text), vec![("combo1".to_string(), "10Gbps".to_string()), ("combo3".into(), "2.5Gbps".into()), ("ether1".into(), "5Gbps".into())]);
    }

    #[test]
    fn a_mikrotiks_answer_is_read() {
        let text = "                      name: combo1          combo3          ether1\n                    status: link-ok         link-ok         link-ok\n                      rate: 10Gbps          2.5Gbps         10Gbps\n 0 DE mac-address=00:1D:63:00:00:02 interface=combo3 bridge=bridge on-interface=combo3\n12 DE mac-address=4C:BB:47:00:00:01 interface=ether1 bridge=bridge on-interface=ether1\n                   uptime: 4d6h39m49s         \n                  version: 7.25.2             \n               board-name: CRS312-4C+8XG\n";
        let sw = parse(text);
        assert_eq!((sw.board.as_str(), sw.version.as_str(), sw.uptime.as_str()), ("CRS312-4C+8XG", "7.25.2", "4d6h39m49s"));
        assert_eq!(sw.ports.len(), 3);
        assert_eq!(sw.ports[1], Port { name: "combo3".into(), rate: "2.5Gbps".into(), macs: vec!["00:1d:63:00:00:02".into()], sfp: false });
        assert_eq!(sw.ports[2].macs, vec!["4c:bb:47:00:00:01"]);
        assert!(sw.ports[0].macs.is_empty());
        // `combo-state` stands under the combo ports only: an SFP+ cage in use is told apart from the RJ45 socket.
        let text = "                      name: ether1          combo1          combo4\n                      rate: 10Gbps          10Gbps          10Gbps\n               combo-state:                 fiber           copper\n";
        let sw = parse(text);
        assert_eq!(sw.ports.iter().map(|p| p.sfp).collect::<Vec<_>>(), vec![false, true, false]);
    }

    /// Against the real rack in `ORBIT_APP_HOME`: `cargo test heard_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn heard_live() {
        let rack = crate::rack::load().expect("a rack");
        println!("{:#?}", heard(&rack.device));
    }
}
