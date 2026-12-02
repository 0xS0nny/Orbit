//! The switch, read through the head: its ports with their speeds, and which device of the
//! rack is on which port. MikroTik RouterOS is the one kind read so far. It reads only.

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
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Switch {
    pub board: String,
    pub version: String,
    pub uptime: String,
    pub ports: Vec<Port>,
}

const ASK: &str = "/interface ethernet monitor [find where running] once; /interface bridge host print terse where !local; /system resource print";

fn parse(text: &str) -> Switch {
    let mut sw = Switch::default();
    let (mut names, mut rates): (Vec<String>, Vec<String>) = (vec![], vec![]);
    let mut seen: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some((key, rest)) = line.split_once(": ") {
            let words = || rest.split_whitespace().map(str::to_string).collect::<Vec<_>>();
            match key.trim() {
                "name" => names = words(),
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
    sw.ports = names.into_iter().enumerate().map(|(i, name)| Port { rate: rates.get(i).cloned().unwrap_or_default(), macs: seen.remove(&name).unwrap_or_default(), name }).collect();
    sw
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mikrotiks_answer_is_read() {
        let text = "                      name: combo1          combo3          ether1\n                    status: link-ok         link-ok         link-ok\n                      rate: 10Gbps          2.5Gbps         10Gbps\n 0 DE mac-address=00:1D:63:00:00:02 interface=combo3 bridge=bridge on-interface=combo3\n12 DE mac-address=4C:BB:47:00:00:01 interface=ether1 bridge=bridge on-interface=ether1\n                   uptime: 4d6h39m49s         \n                  version: 7.25.2             \n               board-name: CRS312-4C+8XG\n";
        let sw = parse(text);
        assert_eq!((sw.board.as_str(), sw.version.as_str(), sw.uptime.as_str()), ("CRS312-4C+8XG", "7.25.2", "4d6h39m49s"));
        assert_eq!(sw.ports.len(), 3);
        assert_eq!(sw.ports[1], Port { name: "combo3".into(), rate: "2.5Gbps".into(), macs: vec!["00:1d:63:00:00:02".into()] });
        assert_eq!(sw.ports[2].macs, vec!["4c:bb:47:00:00:01"]);
        assert!(sw.ports[0].macs.is_empty());
    }
}
