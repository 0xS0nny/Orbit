//! Looking after a Spark: restart and power off, cool mode, the memory kept for a screen,
//! and the system's updates. These need root, so a small helper is installed once with the
//! owner's password: a root-owned file with a fixed list of actions, and a sudo rule for that
//! one file. Reading (is the helper there, how many updates wait) needs neither.

use crate::prep::output;
use crate::rack::Device;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const HELPER: &str = include_str!("spark/orbit-app-helper");
const SETUP: &str = include_str!("spark/setup.sh");
const PATH: &str = "/usr/local/sbin/orbit-app-helper";
/// The cool mode's ceiling for the graphics card's clock, in MHz.
pub const COOL_MHZ: u32 = 2200;

#[derive(Clone, Debug, Default)]
pub struct Care {
    pub looking: bool,
    /// What the helper reports; empty when it is not installed.
    pub helper: BTreeMap<String, String>,
    /// Packages the system would update, and whether it waits for a restart.
    pub updates: Option<u32>,
    pub restart_needed: bool,
    /// The action under way, and what the last one said.
    pub doing: Option<String>,
    pub said: Option<String>,
    /// The end of the update log, while updates install and after.
    pub log: Vec<String>,
    /// How far the update log has come: packages unpacked and set up so far.
    pub unpacked: u32,
    pub set_up: u32,
    /// What the last action said, whole: its name first, then every line it printed.
    pub out: Vec<String>,
}

impl Care {
    pub fn installed(&self) -> bool {
        self.helper.contains_key("helper")
    }

    pub fn cool(&self) -> bool {
        self.helper.get("clock_cap").is_some_and(|c| c != "off")
    }

    pub fn updating(&self) -> bool {
        self.helper.contains_key("upgrading")
    }

    /// The memory kept for a screen, in MiB, where the firmware says.
    pub fn reserve(&self) -> Option<u32> {
        self.helper.get("display_reserve_mib").and_then(|m| m.parse().ok())
    }
}

pub type Shared = Arc<Mutex<Care>>;

const LOOK: &str = r#"sudo -n /usr/local/sbin/orbit-app-helper status 2>/dev/null
echo "updates=$(apt-get -s dist-upgrade 2>/dev/null | grep -c '^Inst ')"
test -f /var/run/reboot-required && echo "restart_needed=1"
echo "unpacked=$(grep -c '^Unpacking ' /var/log/orbit-app-upgrade.log 2>/dev/null)"
echo "set_up=$(grep -c '^Setting up ' /var/log/orbit-app-upgrade.log 2>/dev/null)"
echo "==log"; tail -n 60 /var/log/orbit-app-upgrade.log 2>/dev/null
true"#;

fn read(shared: &Shared, d: &Device) {
    let said = output(&mut crate::engine::on_head(&d, &LOOK), None).unwrap_or_default();
    let (top, log) = said.split_once("==log\n").unwrap_or((said.as_str(), ""));
    let facts: BTreeMap<String, String> = top.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect();
    let mut c = shared.lock().unwrap();
    c.log = log.lines().filter(|l| !l.trim().is_empty()).map(|l| l.chars().take(150).collect()).collect();
    c.updates = facts.get("updates").and_then(|u| u.parse().ok());
    c.restart_needed = facts.contains_key("restart_needed");
    let count = |k: &str| facts.get(k).and_then(|n| n.parse().ok()).unwrap_or(0);
    (c.unpacked, c.set_up) = (count("unpacked"), count("set_up"));
    c.helper = facts.into_iter().filter(|(k, _)| !["updates", "restart_needed", "unpacked", "set_up"].contains(&k.as_str())).collect();
    c.looking = false;
}

/// Reads again into the same state (while updates install, to follow them).
pub fn again(shared: &Shared, d: &Device) {
    let (out, d) = (shared.clone(), d.clone());
    std::thread::spawn(move || read(&out, &d));
}

/// Starts reading how a Spark is looked after. Reads only.
pub fn look(d: &Device) -> Shared {
    let shared: Shared = Arc::new(Mutex::new(Care { looking: true, ..Care::default() }));
    let (out, d) = (shared.clone(), d.clone());
    std::thread::spawn(move || read(&out, &d));
    shared
}

fn doing(shared: &Shared, what: &str) {
    let mut c = shared.lock().unwrap();
    (c.doing, c.said) = (Some(what.to_string()), None);
    c.out = vec![what.to_string()];
}

fn done(shared: &Shared, d: &Device, said: Result<String, String>) {
    finish(shared, d, said, true);
}

/// `look`: whether the Spark is read again now. Not after a restart or power-off that worked: it is
/// going down, and a read then would find nothing (the page would lose its helper until reopened).
fn finish(shared: &Shared, d: &Device, said: Result<String, String>, look: bool) {
    if look {
        read(shared, d);
    }
    let mut c = shared.lock().unwrap();
    c.doing = None;
    let text = match &said {
        Ok(t) | Err(t) => t.clone(),
    };
    c.out.extend(text.lines().filter(|l| !l.trim().is_empty()).map(|l| l.chars().take(200).collect::<String>()));
    c.out.push(if said.is_ok() { "done".into() } else { "it did not work".into() });
    c.said = Some(match said {
        Ok(text) => text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("Done.").trim().to_string(),
        Err(e) => e,
    });
}

/// Installs the helper: the two files go to `~/.orbit-app/setup` on the Spark, then its setup
/// runs once with sudo. The password goes to sudo on that one connection and is not kept.
pub fn install(shared: &Shared, d: &Device, password: String) {
    doing(shared, "Installing the helper");
    let (shared, d) = (shared.clone(), d.clone());
    std::thread::spawn(move || {
        let said = (|| -> Result<String, String> {
            let put = |name: &str, body: &str| output(&mut crate::engine::on_head(&d, &format!("umask 077; mkdir -p ~/.orbit-app/setup && cat > ~/.orbit-app/setup/{name}")), Some(body.as_bytes()));
            put("orbit-app-helper", HELPER)?;
            put("setup.sh", SETUP)?;
            output(&mut crate::engine::on_head(&d, &"sudo -S -p '' bash ~/.orbit-app/setup/setup.sh 2>&1"), Some(format!("{password}\n").as_bytes()))
                .map(|_| "The helper is installed.".to_string())
                .map_err(|e| if e.contains("incorrect password") || e.contains("try again") || e.contains("password is required") || e.contains("no password was provided") { "sudo did not accept that password.".to_string() } else { e })
        })();
        if said.is_ok() {
            // Known at once, not at the next look: the bar offers restart and power off now, and
            // the app counts the helper in (updates, restarts).
            crate::power::remember(&d.address, Some(&crate::power::Way::Helper));
            crate::updates::look_devices_now();
        }
        done(&shared, &d, said);
    });
}

/// Restart or power off, waiting for the answer (the bar's command). A cut connection is the
/// action working; a refusal (no helper, sudo) is not.
pub fn power(d: &Device, word: &'static str) -> Result<String, String> {
    let said = output(&mut crate::engine::on_head(&d, &format!("sudo -n {PATH} {word} 2>&1")), None);
    let refused = said.as_ref().err().is_some_and(|e| ["sudo", "password", "not found", "No such file", "timed out", "No route", "refused", "Could not resolve"].iter().any(|w| e.contains(w)));
    if refused {
        return Err(format!("{} refused: {}. Install the helper from the Spark's frame in the app.", d.name, said.err().unwrap_or_default()));
    }
    Ok(if word == "reboot" { format!("{} is restarting; it will be back in a minute or two.", d.name) } else { format!("{} is powering off.", d.name) })
}

/// One of the helper's fixed actions. The words are the app's own, never typed by anybody.
pub fn act(shared: &Shared, d: &Device, what: &str, words: &'static [&'static str]) {
    doing(shared, what);
    let (shared, d) = (shared.clone(), d.clone());
    std::thread::spawn(move || {
        let said = output(&mut crate::engine::on_head(&d, &format!("sudo -n {PATH} {} 2>&1", words.join(" "))), None);
        // A restart or power-off cuts the connection: that is the action working. A refusal
        // (sudo, the helper gone, the Spark not reached) is not.
        let gone = words.first().is_some_and(|w| *w == "reboot" || *w == "poweroff");
        let refused = said.as_ref().err().is_some_and(|e| ["sudo", "password", "not found", "No such file", "timed out", "No route", "refused", "Could not resolve"].iter().any(|w| e.contains(w)));
        let going = gone && !refused;
        finish(&shared, &d, if going { Ok(if words[0] == "reboot" { "Restarting. It will be back in a minute or two.".into() } else { "Powering off.".into() }) } else { said }, !going);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_helper_and_its_setup_are_valid_scripts() {
        for script in [HELPER, SETUP, LOOK] {
            assert!(std::process::Command::new("bash").args(["-n", "-c", script]).status().unwrap().success());
        }
        assert!(SETUP.contains("NOPASSWD: /usr/local/sbin/orbit-app-helper") && HELPER.contains("VERSION=1"));
        // Not the names of the first Orbit, which keeps its own helper on the Sparks.
        assert!(!HELPER.contains("orbit-helper") && !SETUP.contains("orbit-helper") && !SETUP.contains("orbit-setup"));
    }

    #[test]
    fn what_the_helper_says_is_read() {
        let mut c = Care::default();
        assert!(!c.installed() && !c.cool());
        c.helper = [("helper", "1"), ("clock_cap", "2200"), ("display_reserve_mib", "512")].into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        assert!(c.installed() && c.cool() && c.reserve() == Some(512) && !c.updating());
    }
}
