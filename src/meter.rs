//! The meter: the rack's power at the wall. The Sparks report their graphics cards only; a plug
//! or a meter the whole rack hangs on says what it really draws. Three ways, all on the head:
//!
//! - a Matter plug that measures (Orbit joins it as one more controller with the code its app
//!   gives in pairing mode; a small reader, `meter.mjs`, stays connected as the owner's service),
//! - a Shelly or a Tasmota, asked over the local network by its address,
//! - any other meter: a small script, `~/.orbit-app/meter-command`, that prints the watts (an
//!   agent can write it; Orbit gives the words to ask with).
//!
//! The keeper writes the watts into the history once a minute. Orbit only ever reads a meter:
//! nothing here switches it.

use crate::engine::on_head;
use crate::keep::{job, Shared};
use crate::prep::output;
use crate::rack::Device;

pub const READER: &str = include_str!("spark/meter.mjs");
/// The reader's two libraries, at the versions it was written and tested with.
const PACKAGE: &str = r#"{ "name": "orbit-app-meter", "private": true, "type": "module", "dependencies": { "@matter/main": "0.18.1", "@project-chip/matter.js": "0.18.1" } }
"#;

/// What measures the rack, as the head says it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meter {
    /// "matter" (the reader on the head) or "command" (a script that prints the watts).
    pub kind: String,
    /// What measures: the plug's name, or what the script says it reads.
    pub source: String,
    /// The watts now; none while it does not answer.
    pub watts: Option<f32>,
    /// Just connected: its first reading is not in yet.
    pub waiting: bool,
    /// The mains voltage and the current (a Matter plug says them), today's kWh at the wall so
    /// far, and the plug's own energy counter.
    pub volts: Option<f32>,
    pub amps: Option<f32>,
    pub today: Option<f64>,
    pub counter: Option<f64>,
}

/// What the head says about its meter, a `meter…=` line each; nothing where there is none.
pub const LOOK: &str = r#"o=~/.orbit-app
if [ -d "$o/meter/store" ]; then echo "meter=matter"; f="$o/meter.json"
  [ -s "$f" ] || echo "meter.waiting=1"
  if [ -s "$f" ]; then echo "meter.source=$(sed -n 's/.*"source":"\([^"]*\)".*/\1/p' "$f")"
    [ $(( $(date +%s) - $(stat -c %Y "$f") )) -lt 120 ] && echo "meter.watts=$(sed -n 's/.*"watts":\([0-9.]*\).*/\1/p' "$f")" && echo "meter.volts=$(sed -n 's/.*"volts":\([0-9.]*\).*/\1/p' "$f")" && echo "meter.amps=$(sed -n 's/.*"amps":\([0-9.]*\).*/\1/p' "$f")" && echo "meter.counter=$(sed -n 's/.*"kwh":\([0-9.]*\).*/\1/p' "$f")"; fi
  m=1
elif [ -x "$o/meter-command" ]; then echo "meter=command"; echo "meter.source=$(sed -n 's/^# meter: //p' "$o/meter-command" | head -1)"
  echo "meter.watts=$(timeout 8 "$o/meter-command" 2>/dev/null | grep -oE '[0-9]+(\.[0-9]+)?' | head -1)"; m=1; fi
# Today at the wall so far (the head's own day): the keeper's lines since midnight, as History counts them.
[ -n "${m:-}" ] && tail -n 1600 "$o/history" 2>/dev/null | awk -v m="$(date -d 'today 00:00' +%s)" 'NR > 1 && $1 >= m && NF >= 7 && $7 != "-" { dt = $1 - pa; if (dt > 120) dt = 120; if (dt > 0) k += $7 * dt / 3600000 } { pa = $1 } END { printf "meter.today=%.4f\n", k }'
true"#;

/// The meter from the head's `meter…=` lines.
pub fn parse(text: &str) -> Option<Meter> {
    let get = |k: &str| text.lines().find_map(|l| l.trim().strip_prefix(k)).map(|v| v.trim().to_string());
    let kind = get("meter=").filter(|k| k == "matter" || k == "command")?;
    let fallback = if kind == "matter" { "a Matter plug" } else { "your meter" };
    let source = get("meter.source=").filter(|s| !s.is_empty()).unwrap_or_else(|| fallback.to_string());
    let watts = get("meter.watts=").and_then(|w| w.parse::<f32>().ok()).filter(|w| w.is_finite() && *w >= 0.0);
    let waiting = get("meter.waiting=").is_some();
    let volts = get("meter.volts=").and_then(|v| v.parse::<f32>().ok()).filter(|v| *v > 0.0);
    let today = get("meter.today=").and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite() && *v >= 0.0);
    let amps = get("meter.amps=").and_then(|v| v.parse::<f32>().ok()).filter(|v| *v > 0.0);
    let counter = get("meter.counter=").and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite() && *v >= 0.0);
    Some(Meter { kind, source, watts, waiting, volts, amps, today, counter })
}

/// The meter alone, asked again (History asks every few seconds while it is open).
pub fn now(shared: &Shared, head: &Device) {
    let (shared, head) = (shared.clone(), head.clone());
    std::thread::spawn(move || {
        if let Ok(text) = output(&mut on_head(&head, LOOK), None) {
            shared.lock().unwrap().meter = parse(&text);
        }
    });
}

/// A pairing code as the plug's app gives it: the 11 or 21 digits (dashes and spaces allowed),
/// or the QR code's text ("MT:…"). Only these characters reach the head.
fn code(text: &str) -> Option<String> {
    let t = text.trim();
    if let Some(rest) = t.strip_prefix("MT:") {
        return (!rest.is_empty() && rest.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'.' || b == b'-')).then(|| t.to_string());
    }
    let digits: String = t.chars().filter(char::is_ascii_digit).collect();
    let rest_ok = t.chars().all(|c| c.is_ascii_digit() || c == '-' || c == ' ');
    (rest_ok && matches!(digits.len(), 11 | 21)).then_some(digits)
}

/// An address on the local network: a name or an IP, a port allowed.
fn address(text: &str) -> Option<String> {
    let t = text.trim().trim_start_matches("http://").trim_end_matches('/');
    (!t.is_empty() && t.len() <= 100 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b))).then(|| t.to_string())
}

/// The reader's install and pairing on the head; its last line says how it went.
fn pair_script(code: &str, head_name: &str) -> String {
    format!(
        r#"set -e; umask 077; export PATH="$HOME/.orbit-app/meter/node/bin:$HOME/.local/bin:$PATH"
{node}
cd ~/.orbit-app/meter
echo "Installing the Matter reader…"
npm install --no-fund --no-audit --loglevel=error >/dev/null 2>npm.log || {{ echo "The Matter reader could not be installed: $(tail -n 1 npm.log)"; exit 1; }}
systemctl --user stop orbit-app-meter.service >/dev/null 2>&1 || true
# A plug paired before: it forgets Orbit first, so no stale controller stays on it.
[ -d store ] && timeout 60 node meter.mjs forget >/dev/null 2>&1 || true
rm -rf store
echo "Pairing with the plug…"
said=$(timeout 300 node meter.mjs pair '{code}' 2>pair.log) || {{ rm -rf store; echo "The plug did not pair: $(grep -v WARN pair.log | tail -n 1). Is its pairing mode on, with a fresh code?"; exit 1; }}
echo "Starting the reader…"
n=$(command -v node); mkdir -p ~/.config/systemd/user
printf '[Unit]\nDescription=Orbit app: the rack%ss power at the wall\nAfter=network-online.target\n\n[Service]\nExecStart=%s %%h/.orbit-app/meter/meter.mjs run\nRestart=always\nRestartSec=20\n\n[Install]\nWantedBy=default.target\n' "'" "$n" > ~/.config/systemd/user/orbit-app-meter.service
systemctl --user daemon-reload; systemctl --user enable --now orbit-app-meter.service >/dev/null 2>&1
{linger} || true
rm -f ~/.orbit-app/meter-command
echo "$said It is read every 10 seconds; the keeper writes it down once a minute.""#,
        linger = crate::uninstall::LINGER,
        node = node_script(NODE_DIST, head_name),
    )
}

/// Where Node.js comes from when the head has none: its own long-term version, from nodejs.org.
const NODE_DIST: &str = "https://nodejs.org/dist/latest-v22.x";

/// Node.js for the reader: the head's own when it has 20 or newer, else the official build put
/// into ~/.orbit-app/meter/node (no root; it goes with Disconnect), its checksum checked first.
fn node_script(dist: &str, head_name: &str) -> String {
    format!(
        r#"if ! command -v node >/dev/null 2>&1 || [ "$(node -p 'process.versions.node.split(".")[0]' 2>/dev/null || echo 0)" -lt 20 ]; then
  echo "Installing Node.js on {head_name}…"
  case "$(uname -m)" in aarch64 | arm64) a=arm64 ;; x86_64 | amd64) a=x64 ;; *) echo "Node.js could not be installed on {head_name}: no build for $(uname -m). Install Node.js 20 or newer there."; exit 1 ;; esac
  command -v curl >/dev/null 2>&1 || {{ echo "Node.js could not be installed on {head_name}: curl is missing there. Install Node.js 20 or newer, or curl."; exit 1; }}
  d=~/.orbit-app/meter; mkdir -p "$d"; t=$(mktemp -d "$d/.node.XXXXXX")
  sums=$(curl -fsSL -m 60 '{dist}/SHASUMS256.txt') || sums=""
  f=$(printf '%s\n' "$sums" | grep -oE "node-v[0-9.]+-linux-$a\.tar\.gz" | head -n 1)
  {{ [ -n "$f" ] && curl -fsSL -m 600 -o "$t/$f" "{dist}/$f" \
    && printf '%s\n' "$sums" | grep "  $f\$" | (cd "$t" && sha256sum -c --status -) \
    && tar -xzf "$t/$f" -C "$t" && rm -rf "$d/node" && mv "$t/${{f%.tar.gz}}" "$d/node"; }} \
    || {{ rm -rf "$t"; echo "Node.js could not be installed on {head_name} (the download or its checksum failed). Install Node.js 20 or newer there."; exit 1; }}
  rm -rf "$t"
  node -v >/dev/null 2>&1 || {{ echo "Node.js could not be started on {head_name}. Install Node.js 20 or newer there."; exit 1; }}
fi"#
    )
}

/// The meter command for a Shelly (its newer and its first generation) or a Tasmota at an address.
fn shelly_tasmota(address: &str) -> String {
    format!(
        r#"#!/bin/sh
# meter: the meter at {address}
# Written by Orbit: prints the watts of the Shelly or Tasmota at {address}. It only reads.
a='{address}'
w=$(curl -fsS -m 5 "http://$a/rpc/Switch.GetStatus?id=0" 2>/dev/null | grep -oE '"apower": *[0-9.]+' | grep -oE '[0-9.]+$') && [ -n "$w" ] && {{ echo "$w"; exit 0; }}
w=$(curl -fsS -m 5 "http://$a/meter/0" 2>/dev/null | grep -oE '"power": *[0-9.]+' | grep -oE '[0-9.]+$') && [ -n "$w" ] && {{ echo "$w"; exit 0; }}
w=$(curl -fsS -m 5 "http://$a/cm?cmnd=Status%208" 2>/dev/null | grep -oE '"Power": *[0-9.]+' | head -n 1 | grep -oE '[0-9.]+$') && [ -n "$w" ] && {{ echo "$w"; exit 0; }}
exit 1
"#
    )
}

/// Pairs a Matter plug that measures, with the code its app gives in pairing mode.
pub fn pair(shared: &Shared, head: &Device, typed: &str) -> Result<(), String> {
    let code = code(typed).ok_or("That is not a pairing code: it has 11 digits (like 1234-567-8901), or starts with MT:.")?;
    let (h, name, steps) = (head.clone(), if head.name.is_empty() { head.address.clone() } else { head.name.clone() }, shared.clone());
    job(shared, head, "Copying the Matter reader", move || {
        let put = |file: &str, body: &str| output(&mut on_head(&h, &format!("umask 077; mkdir -p ~/.orbit-app/meter && cat > {file}")), Some(body.as_bytes()));
        put("~/.orbit-app/meter/package.json", PACKAGE)?;
        put("~/.orbit-app/meter/meter.mjs", READER)?;
        let mut run = on_head(&h, &pair_script(&code, &name));
        let mut child = run.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().map_err(|e| e.to_string())?;
        // Each step as the head says it ("Pairing with the plug…"), on the page while it runs.
        let mut said = String::new();
        for line in std::io::BufRead::lines(std::io::BufReader::new(child.stdout.take().unwrap())).map_while(Result::ok) {
            if let Some(step) = line.trim().strip_suffix('…') {
                steps.lock().unwrap().doing = Some(step.to_string());
            }
            said.push_str(&line);
            said.push('\n');
        }
        let ok = child.wait().map_err(|e| e.to_string())?.success();
        if ok { Ok(said) } else { Err(said.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("The plug did not pair.").to_string()) }
    });
    Ok(())
}

/// Reads a Shelly or a Tasmota at an address; kept only when it answers.
pub fn connect(shared: &Shared, head: &Device, typed: &str) -> Result<(), String> {
    let at = address(typed).ok_or("That is not an address: an IP like 192.168.1.50, or a name.")?;
    let h = head.clone();
    job(shared, head, "Asking the meter", move || {
        output(&mut on_head(&h, "umask 022; mkdir -p ~/.orbit-app && cat > ~/.orbit-app/meter-command.new && chmod 755 ~/.orbit-app/meter-command.new"), Some(shelly_tasmota(&at).as_bytes()))?;
        let check = format!(
            "w=$(timeout 20 ~/.orbit-app/meter-command.new) && [ -n \"$w\" ] || {{ rm -f ~/.orbit-app/meter-command.new; echo \"No Shelly or Tasmota answered at {at}.\"; exit 1; }}\nmv ~/.orbit-app/meter-command.new ~/.orbit-app/meter-command; echo \"Measured at the wall by the meter at {at}: $w W now.\""
        );
        let out = on_head(&h, &check).stdin(std::process::Stdio::null()).output().map_err(|e| e.to_string())?;
        let said = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if out.status.success() { Ok(said) } else { Err(said) }
    });
    Ok(())
}

/// The meter goes: a Matter plug is told to forget Orbit first; the history keeps what it measured.
pub fn disconnect(shared: &Shared, head: &Device) {
    let h = head.clone();
    job(shared, head, "Disconnecting the meter", move || {
        output(&mut on_head(&h, r#"export PATH="$HOME/.orbit-app/meter/node/bin:$HOME/.local/bin:$PATH"; o=~/.orbit-app
systemctl --user disable --now orbit-app-meter.service >/dev/null 2>&1
note=""
if [ -d "$o/meter/store" ]; then (cd "$o/meter" && timeout 60 node meter.mjs forget >/dev/null 2>&1) || note=" The plug could not be told: remove “Orbit” from it in its app."; fi
rm -rf "$o/meter" "$o/meter.json" "$o/meter-command" ~/.config/systemd/user/orbit-app-meter.service
systemctl --user daemon-reload >/dev/null 2>&1
echo "The meter is disconnected; the history keeps what it measured.$note""#), None)
    });
}

/// What to ask an agent (Pi, OpenCode, …) for any other meter: the script the keeper runs.
pub fn prompt(head_name: &str) -> String {
    format!(
        "On {head_name} (the computer that runs my Orbit rack), write an executable shell script at ~/.orbit-app/meter-command.\n\
         When it runs, it prints the power my whole rack draws right now, in watts, as one number (for example 289.5), and exits 0, within 5 seconds. \
         If it cannot read the meter, it prints nothing and exits 1.\n\
         Its second line is a comment naming the meter: # meter: <brand and model>\n\
         The power comes from: <describe your meter here: brand, model, and how it is reached (its address, an API, Home Assistant …)>.\n\
         Only read the meter: never switch it or change its settings. Keep any password or token in a file only I can read (chmod 600), not in the script.\n\
         Run it twice to check it, and show me what it printed. Orbit's keeper runs it once a minute and writes the watts into the rack's history."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_addresses_are_checked() {
        assert_eq!(code("3497-011-2332").as_deref(), Some("34970112332"));
        assert_eq!(code(" 34970112332 ").as_deref(), Some("34970112332"));
        assert_eq!(code("MT:Y.K90AFN00KA0648G00").as_deref(), Some("MT:Y.K90AFN00KA0648G00"));
        assert_eq!(code("1234'; rm -rf ~"), None);
        assert_eq!(code("123"), None);
        assert_eq!(address("192.168.1.60").as_deref(), Some("192.168.1.60"));
        assert_eq!(address("http://plug.local/").as_deref(), Some("plug.local"));
        assert_eq!(address("a b"), None);
        assert_eq!(address("x;reboot"), None);
    }

    #[test]
    fn the_scripts_are_sound() {
        for s in [pair_script("34970112332", "head"), shelly_tasmota("192.168.1.5"), LOOK.to_string()] {
            assert!(std::process::Command::new("bash").args(["-n", "-c", &s]).status().unwrap().success(), "{s}");
        }
        // The service's unit, as the script writes it.
        let s = pair_script("34970112332", "head");
        let unit = std::process::Command::new("bash").args(["-c", &format!("n=/usr/bin/node; {}", s.lines().find(|l| l.starts_with("printf '[Unit]")).unwrap().replace(" > ~/.config/systemd/user/orbit-app-meter.service", ""))]).output().unwrap();
        let unit = String::from_utf8_lossy(&unit.stdout);
        assert!(unit.contains("Description=Orbit app: the rack's power at the wall") && unit.contains("ExecStart=/usr/bin/node %h/.orbit-app/meter/meter.mjs run"), "{unit}");
    }

    // The scripts under test run on Linux (the head, the Sparks) and use GNU tools.
    #[cfg(target_os = "linux")]
    #[test]
    fn node_is_installed_only_where_it_is_missing() {
        // A fake download place (file://) with one fake build and its checksum: no network.
        let dir = std::env::temp_dir().join(format!("orbit-app-node-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
        let name = format!("node-v22.99.0-linux-{a}");
        let (dist, home, bin) = (dir.join("dist"), dir.join("home"), dir.join("bin"));
        std::fs::create_dir_all(dist.join(&name).join("bin")).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        let fake = dist.join(&name).join("bin/node");
        std::fs::write(&fake, "#!/bin/sh\ncase \"$1\" in -p) echo 22 ;; *) echo v22.99.0 ;; esac\n").unwrap();
        std::process::Command::new("chmod").arg("755").arg(&fake).status().unwrap();
        let sh = |c: &str| assert!(std::process::Command::new("sh").args(["-c", c]).current_dir(&dist).status().unwrap().success(), "{c}");
        sh(&format!("tar -czf {name}.tar.gz {name} && sha256sum {name}.tar.gz > SHASUMS256.txt && rm -rf {name}"));
        // The tools the script needs, and no node of the system's.
        for t in ["curl", "sha256sum", "tar", "gzip", "grep", "mktemp", "rm", "mv", "mkdir", "uname", "head", "cat", "sh"] {
            if let Some(p) = ["/usr/bin", "/bin"].iter().map(|d| std::path::Path::new(d).join(t)).find(|p| p.exists()) {
                let _ = std::os::unix::fs::symlink(p, bin.join(t));
            }
        }
        let run = |dist_url: &str| {
            let script = format!("set -e; export PATH=\"$HOME/.orbit-app/meter/node/bin:{}\"\n{}\necho node=$(command -v node)", bin.display(), node_script(dist_url, "head"));
            let out = std::process::Command::new("bash").args(["-c", &script]).env("HOME", &home).env_remove("BASH_ENV").output().unwrap();
            (out.status.success(), String::from_utf8_lossy(&out.stdout).to_string())
        };
        let url = format!("file://{}", dist.display());
        let (ok, said) = run(&url);
        assert!(ok && said.contains("Installing Node.js on head…") && said.contains(".orbit-app/meter/node/bin/node"), "{said}");
        // Installed now: a second run downloads nothing.
        let (ok, said) = run("file:///nowhere");
        assert!(ok && !said.contains("Installing"), "{said}");
        // A build that does not match its checksum is not used.
        std::fs::remove_dir_all(home.join(".orbit-app")).unwrap();
        sh(&format!("echo tampered >> {name}.tar.gz"));
        let (ok, said) = run(&url);
        assert!(!ok && said.contains("checksum failed") && !home.join(".orbit-app/meter/node").exists(), "{said}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_heads_meter_is_read() {
        assert_eq!(parse("active=active\n"), None);
        assert_eq!(parse("meter=matter\nmeter.source=LEDVANCE MATTER PLUG EU WH 1\nmeter.watts=286.4\n"), Some(Meter { kind: "matter".into(), source: "LEDVANCE MATTER PLUG EU WH 1".into(), watts: Some(286.4), waiting: false, volts: None, amps: None, today: None, counter: None }));
        // Not answering: known, no watts.
        assert_eq!(parse("meter=matter\nmeter.source=\n"), Some(Meter { kind: "matter".into(), source: "a Matter plug".into(), watts: None, waiting: false, volts: None, amps: None, today: None, counter: None }));
        assert_eq!(parse("meter=command\nmeter.source=the meter at 1.2.3.4\nmeter.watts=\n").map(|m| m.watts), Some(None));
        let m = parse("meter=matter\nmeter.source=x\nmeter.watts=263.1\nmeter.volts=237.6\nmeter.amps=1.394\nmeter.counter=1\nmeter.today=1.2345\n").unwrap();
        assert_eq!((m.volts, m.amps, m.today, m.counter), (Some(237.6), Some(1.394), Some(1.2345), Some(1.0)));
        // Just paired: waiting for the first reading.
        assert!(parse("meter=matter\nmeter.waiting=1\n").is_some_and(|m| m.waiting && m.watts.is_none()));
    }

    #[test]
    fn a_shelly_and_a_tasmota_are_read() {
        // Each answers as the real ones do; the command finds the watts in either.
        let dir = std::env::temp_dir().join(format!("orbit-app-meter-test-{}", std::process::id()));
        for (name, page, body) in [("shelly", "rpc/Switch.GetStatus", r#"{"id":0,"source":"init","output":true,"apower":289.4,"voltage":236.1}"#), ("tasmota", "cm", r#"{"StatusSNS":{"Time":"2026-12-04T19:00:00","ENERGY":{"Total":12.5,"Power":287,"Voltage":235}}}"#)] {
            let root = dir.join(name);
            let file = root.join(page);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, body).unwrap();
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            // A tiny server: whatever is asked, the one page (the query does not matter here).
            let body = body.to_string();
            std::thread::spawn(move || {
                for stream in listener.incoming().take(3).flatten() {
                    let mut s = stream;
                    let mut buf = [0u8; 1024];
                    let n = std::io::Read::read(&mut s, &mut buf).unwrap_or(0);
                    let asked = String::from_utf8_lossy(&buf[..n]).to_string();
                    let hit = (name == "shelly" && asked.contains("/rpc/Switch.GetStatus")) || (name == "tasmota" && asked.contains("/cm?"));
                    let reply = if hit { format!("HTTP/1.0 200 OK\r\nContent-Type: application/json\r\n\r\n{body}") } else { "HTTP/1.0 404 Not Found\r\n\r\n".to_string() };
                    let _ = std::io::Write::write_all(&mut s, reply.as_bytes());
                }
            });
            let out = std::process::Command::new("sh").args(["-c", &shelly_tasmota(&format!("127.0.0.1:{port}"))]).output().unwrap();
            let said = String::from_utf8_lossy(&out.stdout).trim().to_string();
            assert_eq!(said, if name == "shelly" { "289.4" } else { "287" }, "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
        // Nobody there: nothing printed, a failure.
        let out = std::process::Command::new("sh").args(["-c", &shelly_tasmota("127.0.0.1:9")]).output().unwrap();
        assert!(!out.status.success() && out.stdout.is_empty());
    }
}
