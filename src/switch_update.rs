//! Updates a MikroTik switch from Orbit, the way MikroTik describes a manual upgrade. The switch
//! needs no way to the internet of its own (a rack switch often has none): this computer fetches
//! the package files of the newest stable RouterOS from MikroTik's download server, copies them
//! onto the switch, and restarts it; RouterOS installs them while it starts, and refuses a package
//! MikroTik did not sign. Then RouterBOOT, the boot firmware, follows in a step of its own (written
//! now, in use after one more restart). Last, every port's speed is compared with before: after a
//! restart a CRS312's copper ports can come back at 5G instead of 10G.
//!
//! It runs on a thread of its own and writes what it does, a line at a time, for the device's row
//! to show; each line also goes to Orbit's diary (`note`).

use crate::prep::{self, output};
use crate::rack::Device;
use crate::updates::newer;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A run: what it said so far, and how it ended (well or not) once it has.
#[derive(Clone, Debug, Default)]
pub struct Run {
    pub lines: Vec<String>,
    pub ended: Option<bool>,
    /// When it ended: what it said stays a while after.
    pub at: Option<Instant>,
}

pub type Shared = Arc<Mutex<Run>>;

/// Starts updating a switch; what it does is read from the run it gives back.
pub fn start(d: Device) -> Shared {
    let run: Shared = Arc::new(Mutex::new(Run::default()));
    let out = run.clone();
    std::thread::spawn(move || {
        let say = |line: &str| {
            crate::note::note(&format!("switch update: {line}"));
            out.lock().unwrap().lines.push(format!("{}  {line}", &crate::note::now()[11..]));
        };
        let ended = install(&d, &say);
        match &ended {
            Ok(words) => say(words),
            Err(e) => say(&format!("Stopped: {e}.")),
        }
        let mut r = out.lock().unwrap();
        r.ended = Some(ended.is_ok());
        r.at = Some(Instant::now());
    });
    run
}

/// The way into the switch: its own access (an SSH name this computer has) or the app's key.
fn ssh(d: &Device) -> Command {
    if !d.own.is_empty() {
        prep::own_ssh(&d.own)
    } else {
        prep::ssh(&d.address, &d.user)
    }
}

/// Runs a command that asks before it acts (a restart, the boot firmware) and answers it.
fn say_yes(d: &Device, what: &str) -> Result<String, String> {
    output(ssh(d).arg(what), Some(b"y\n"))
}

/// One look whether it answers, without a second try.
fn answers(d: &Device) -> bool {
    output(ssh(d).arg(":put up"), None).is_ok_and(|t| t.contains("up"))
}

/// `version: 7.25.2 (stable)` from `/system resource print` and the like: the value of a field.
fn field(text: &str, key: &str) -> String {
    text.lines().map(str::trim).find_map(|l| l.strip_prefix(key)).map(|v| v.trim().to_string()).unwrap_or_default()
}

/// `7.25.2 (stable)` → `7.25.2`.
fn word(v: &str) -> String {
    v.split_whitespace().next().unwrap_or("").to_string()
}

/// `12.3MiB`, `900.0KiB`: in MiB.
fn mib(v: &str) -> f64 {
    let v = v.trim();
    let n: f64 = v.trim_end_matches(|c: char| c.is_ascii_alphabetic()).trim().parse().unwrap_or(0.0);
    match v.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.') {
        "KiB" => n / 1024.0,
        "GiB" => n * 1024.0,
        "B" => n / 1_048_576.0,
        _ => n,
    }
}

/// The packages installed (`/system package print terse`): `routeros`, and any extra ones.
fn packages(text: &str) -> Vec<String> {
    let names: Vec<String> = text.lines().filter_map(|l| l.split_whitespace().find_map(|w| w.strip_prefix("name="))).map(str::to_string).collect();
    if names.is_empty() {
        vec!["routeros".into()]
    } else {
        names
    }
}

/// The newest stable RouterOS, from MikroTik's own list, asked from this computer.
pub fn newest() -> Option<String> {
    output(Command::new("curl").args(["-fsS", "-m", "8", "http://upgrade.mikrotik.com/routeros/NEWESTa7.stable"]), None).ok().and_then(|t| t.split_whitespace().next().map(str::to_string))
}

/// The ports that are up, with their speed.
fn rates(d: &Device) -> Vec<(String, String)> {
    prep::switch_ask(d, "/interface ethernet monitor [find where running] once").map(|t| crate::switch::rates(&t)).unwrap_or_default()
}

fn install(d: &Device, say: &dyn Fn(&str)) -> Result<String, String> {
    let name = if d.name.is_empty() { d.address.clone() } else { d.name.clone() };
    let res = prep::switch_ask(d, "/system resource print").map_err(|e| format!("the switch could not be asked: {}", e.trim()))?;
    let have = word(&field(&res, "version:"));
    let arch = field(&res, "architecture-name:");
    let wanted = newest().filter(|n| newer(&have, n));
    let before = rates(d);
    if !before.is_empty() {
        say(&format!("Ports up now: {}.", before.iter().map(|(p, r)| format!("{p} {r}")).collect::<Vec<_>>().join(", ")));
    }
    if let Some(wanted) = &wanted {
        if arch.is_empty() {
            return Err("the switch did not say which processor it has".into());
        }
        let pkgs = packages(&prep::switch_ask(d, "/system package print terse").unwrap_or_default());
        let free = mib(&field(&res, "free-hdd-space:"));
        say(&format!("{name} runs RouterOS {have} on {arch} ({}); RouterOS {wanted} is the newest.", pkgs.join(", ")));
        let work = std::env::temp_dir().join(format!("orbit-app-routeros-{wanted}-{}", std::process::id()));
        let fetched = fetch(&pkgs, wanted, &arch, &work, say);
        let copied = fetched.and_then(|files| {
            let total: f64 = files.iter().map(|(_, _, size)| *size as f64 / 1_048_576.0).sum();
            if free > 0.0 && total + 2.0 > free {
                return Err(format!("the switch has {free:.1} MiB free; the new packages need {total:.1} MiB"));
            }
            for (file, local, size) in &files {
                say(&format!("Copying {file} onto the switch…"));
                output(&mut prep::copy_to(d, local, file), None).map_err(|e| format!("copying {file} failed: {}", e.trim()))?;
                let listed = prep::switch_ask(d, &format!("/file print terse where name=\"{file}\"")).unwrap_or_default();
                if !listed.contains(file.as_str()) {
                    return Err(format!("{file} is not on the switch after copying it"));
                }
                say(&format!("{file} is on the switch ({:.1} MiB).", *size as f64 / 1_048_576.0));
            }
            Ok(())
        });
        let _ = std::fs::remove_dir_all(&work);
        copied?;
        say("Restarting the switch: it installs RouterOS while it starts. The rack's network is away for about two minutes.");
        restart_and_wait(d, say)?;
        let after = word(&field(&prep::switch_ask(d, "/system resource print").unwrap_or_default(), "version:"));
        say(&format!("It answers again, running RouterOS {after}."));
        if newer(&after, wanted) {
            let why = prep::switch_ask(d, "/log print terse where message~\"package|upgrade|install\"").unwrap_or_default();
            if let Some(l) = why.lines().rev().find(|l| !l.trim().is_empty()) {
                say(&format!("The switch's log: {}", l.trim()));
            }
            return Err(format!("it still runs {after}, not {wanted}"));
        }
    }
    // The boot firmware, which RouterOS brings along: written now, in use after one more restart.
    let rb = prep::switch_ask(d, "/system routerboard print").unwrap_or_default();
    let (fw_have, fw_new) = (word(&field(&rb, "current-firmware:")), word(&field(&rb, "upgrade-firmware:")));
    let firmware = newer(&fw_have, &fw_new);
    if firmware {
        say(&format!("Writing the boot firmware RouterBOOT {fw_new} (it has {fw_have})…"));
        let said = say_yes(d, "/system routerboard upgrade").unwrap_or_default();
        if said.contains("not enough permissions") {
            return Err("the switch does not let this login write its boot firmware (not enough permissions)".into());
        }
        // A moment to write it before the restart.
        std::thread::sleep(Duration::from_secs(10));
        say("Restarting the switch so it starts with the new boot firmware. The rack's network is away for about two minutes.");
        restart_and_wait(d, say)?;
        let now = word(&field(&prep::switch_ask(d, "/system routerboard print").unwrap_or_default(), "current-firmware:"));
        say(&format!("It answers again, started with RouterBOOT {now}."));
        if newer(&now, &fw_new) {
            return Err(format!("its boot firmware is still {now}, not {fw_new}"));
        }
    }
    if wanted.is_none() && !firmware {
        return Ok(format!("Nothing to update: {name} runs the newest RouterOS ({have}) and its boot firmware is current."));
    }
    // The links take a moment to come up; then each port is compared with before.
    std::thread::sleep(Duration::from_secs(20));
    let after = rates(d);
    let slower: Vec<String> = before
        .iter()
        .filter_map(|(port, rate)| match after.iter().find(|(p, _)| p == port) {
            Some((_, r)) if r == rate => None,
            Some((_, r)) => Some(format!("{port} {rate} → {r}")),
            None => Some(format!("{port} {rate} → down")),
        })
        .collect();
    if slower.is_empty() {
        say(&format!("Every port is back at its speed ({} up).", after.len()));
    } else {
        say(&format!("Ports not back at their speed: {}. If they stay so, switch the switch off at both power supplies and on again at the same moment.", slower.join(", ")));
    }
    let v = word(&field(&prep::switch_ask(d, "/system resource print").unwrap_or_default(), "version:"));
    Ok(format!("Done: {name} runs RouterOS {v}."))
}

/// The package files for a version from MikroTik's download server, into `work`: (file, path, size).
fn fetch(pkgs: &[String], wanted: &str, arch: &str, work: &std::path::Path, say: &dyn Fn(&str)) -> Result<Vec<(String, std::path::PathBuf, u64)>, String> {
    std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
    let mut files = vec![];
    for p in pkgs {
        let file = format!("{p}-{wanted}-{arch}.npk");
        let url = format!("https://download.mikrotik.com/routeros/{wanted}/{file}");
        say(&format!("Downloading {file} from MikroTik…"));
        let local = work.join(&file);
        output(Command::new("curl").args(["-fsSL", "--proto", "=https", "--max-time", "300", "-o"]).arg(&local).arg(&url), None).map_err(|e| format!("MikroTik's download server did not give {file}: {}", e.trim()))?;
        let size = std::fs::metadata(&local).map(|m| m.len()).unwrap_or(0);
        if size < 1_000_000 {
            return Err(format!("{file} came down too small ({size} bytes)"));
        }
        files.push((file, local, size));
    }
    Ok(files)
}

/// Restarts the switch and waits until it has gone away and answers again.
fn restart_and_wait(d: &Device, say: &dyn Fn(&str)) -> Result<(), String> {
    let said = say_yes(d, "/system reboot").unwrap_or_default();
    if said.contains("not enough permissions") {
        return Err("the switch does not let this login restart it (not enough permissions)".into());
    }
    // Away: three missed answers in a row (one alone can be a dropped connection).
    let mut missed = 0;
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_secs(180) {
        if answers(d) {
            missed = 0;
        } else {
            missed += 1;
            if missed >= 3 {
                say("The switch is restarting.");
                break;
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    if missed < 3 {
        return Err("the switch did not restart (it kept answering for three minutes)".into());
    }
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_secs(15 * 60) {
        std::thread::sleep(Duration::from_secs(5));
        if answers(d) {
            return Ok(());
        }
    }
    Err("the switch did not answer again within 15 minutes; look at it in the rack".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_mikrotik_says_is_read() {
        let res = "                   uptime: 4d00:05:28\n                  version: 7.25.2 (stable)\n           free-hdd-space: 4.9MiB\n        architecture-name: mipsbe\n";
        assert_eq!((word(&field(res, "version:")), field(res, "architecture-name:")), ("7.25.2".to_string(), "mipsbe".to_string()));
        assert!((mib(&field(res, "free-hdd-space:")) - 4.9).abs() < 1e-9);
        assert!((mib("512.0KiB") - 0.5).abs() < 1e-9);
        assert_eq!(packages(" 0   name=routeros version=7.25.2 build-time=2026-11-20 11:11:10 size=10.9MiB\n 1   name=wifi-qcom version=7.25.2\n"), vec!["routeros", "wifi-qcom"]);
        assert_eq!(packages(""), vec!["routeros"]);
        let rb = "       routerboard: yes\n  current-firmware: 7.25.1\n  upgrade-firmware: 7.25.2\n";
        assert!(newer(&word(&field(rb, "current-firmware:")), &word(&field(rb, "upgrade-firmware:"))));
    }

    /// Against the rack's own switch, reading only: what waits there, and its ports.
    #[test]
    #[ignore]
    fn the_switch_is_read_live() {
        let rack = crate::rack::load().expect("a rack");
        let d = rack.device.iter().find(|d| d.kind == "switch").expect("a switch").clone();
        let res = prep::switch_ask(&d, "/system resource print").expect("it answers");
        println!("runs {} on {}; newest {:?}; {:.1} MiB free", word(&field(&res, "version:")), field(&res, "architecture-name:"), newest(), mib(&field(&res, "free-hdd-space:")));
        println!("packages {:?}", packages(&prep::switch_ask(&d, "/system package print terse").unwrap_or_default()));
        println!("ports {:?}", rates(&d));
        println!("answers {}", answers(&d));
    }
}
