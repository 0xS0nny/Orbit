//! Restart and power off for every device of the rack, each the way it allows:
//! a Spark through the app's helper, a MikroTik switch with RouterOS's own `/system reboot` /
//! `/system shutdown` (when its login may reboot), a storage box or another computer with its
//! own `poweroff` when sudo allows that one command without a password, or through the system's
//! login manager when that allows it. What a device allows is looked at in the background (it
//! reads only) and written down, so the bar knows it also while the app is closed.
//! This computer itself is left to the desktop's own menu.

use crate::prep::{self, output};
use crate::rack::{self, Device};
use std::collections::BTreeMap;
use std::process::Command;

/// How a device can be restarted or powered off.
#[derive(Clone, Debug, PartialEq)]
pub enum Way {
    /// The Sparks' helper (installed from the Spark's frame).
    Helper,
    /// RouterOS, for a login whose group has the reboot right.
    RouterOs,
    /// `sudo -n <program>`: `poweroff` (restart = `--reboot`) or `systemctl`.
    Sudo(String),
    /// Root already, or the login manager says yes: `systemctl` itself.
    Systemctl,
}

impl Way {
    fn word(&self) -> String {
        match self {
            Way::Helper => "helper".into(),
            Way::RouterOs => "routeros".into(),
            Way::Sudo(p) => format!("sudo {p}"),
            Way::Systemctl => "systemctl".into(),
        }
    }

    fn from_word(w: &str) -> Option<Way> {
        match w.trim() {
            "helper" => Some(Way::Helper),
            "routeros" => Some(Way::RouterOs),
            "systemctl" => Some(Way::Systemctl),
            w => w.strip_prefix("sudo /").filter(|p| p.bytes().all(|b| b.is_ascii_alphanumeric() || b"/_-.".contains(&b))).map(|p| Way::Sudo(format!("/{p}"))),
        }
    }
}

/// What a Linux device is asked: which way to power it it allows, without a password.
const LOOK: &str = r#"if [ "$(id -u)" = 0 ]; then echo way=systemctl; exit 0; fi
# Only a rule that needs no password counts (`sudo -l CMD` also says yes for rules that ask one).
l=$(sudo -n -l 2>/dev/null | tr -s ' \t' '  ' | grep 'NOPASSWD:')
for p in /usr/sbin/poweroff /sbin/poweroff /usr/bin/poweroff /usr/bin/systemctl /bin/systemctl; do
  [ -x "$p" ] && printf '%s\n' "$l" | grep -qE "(: ALL( *,|$)|, ALL( *,|$)|$p( *,|$)|$p (poweroff|reboot))" && { echo "way=sudo $p"; exit 0; }
done
r=$(busctl call org.freedesktop.login1 /org/freedesktop/login1 org.freedesktop.login1.Manager CanReboot 2>/dev/null)
case "$r" in *'"yes"'*) echo way=systemctl ;; esac
true"#;

/// A command on the device itself, by the way the app has into it.
fn on(d: &Device, script: &str) -> Option<Command> {
    if d.this {
        return None;
    }
    if !d.own.is_empty() {
        let mut c = prep::own_ssh(&d.own);
        c.arg(script);
        Some(c)
    } else if !d.user.is_empty() {
        let mut c = prep::ssh(&d.address, &d.user);
        c.arg(script);
        Some(c)
    } else {
        None
    }
}

/// The login a switch is asked with: the rack's, else what this computer's ssh uses for its alias.
fn switch_login(d: &Device) -> Option<String> {
    if !d.user.is_empty() {
        return Some(d.user.clone());
    }
    let said = output(Command::new("ssh").args(["-G", &d.own]), None).ok()?;
    said.lines().find_map(|l| l.strip_prefix("user ")).map(|u| u.trim().to_string()).filter(|u| crate::engine::safe(u))
}

/// Whether a RouterOS group's policy line holds the reboot right (`…;reboot;…`, not `!reboot`).
fn may_reboot(policy: &str) -> bool {
    policy.trim().split([';', ',']).any(|p| p.trim() == "reboot")
}

/// Looks at how a device can be powered (reads only). `helper` says whether a Spark has the helper.
pub fn look(d: &Device, helper: bool) -> Option<Way> {
    match d.kind.as_str() {
        "spark" => helper.then_some(Way::Helper),
        "switch" if !d.own.is_empty() || !d.user.is_empty() => {
            let login = switch_login(d)?;
            let policy = prep::switch_ask(d, &format!(":put [/user group get [/user get [find name=\"{login}\"] group] policy]")).ok()?;
            may_reboot(&policy).then_some(Way::RouterOs)
        }
        "switch" => None,
        _ => {
            let said = output(&mut on(d, LOOK)?, None).ok()?;
            said.lines().find_map(|l| l.strip_prefix("way=")).and_then(Way::from_word)
        }
    }
}

fn file() -> std::path::PathBuf {
    rack::folder().join("power-ways")
}

/// The ways looked at last, by address.
pub fn known() -> BTreeMap<String, Way> {
    std::fs::read_to_string(file()).unwrap_or_default().lines().filter_map(|l| l.split_once(' ')).filter_map(|(a, w)| Some((a.to_string(), Way::from_word(w)?))).collect()
}

/// Writes one device's way down (or that it has none).
pub fn remember(address: &str, way: Option<&Way>) {
    let mut all = known();
    match way {
        Some(w) => all.insert(address.to_string(), w.clone()),
        None => all.remove(address),
    };
    let text: String = all.iter().map(|(a, w)| format!("{a} {}\n", w.word())).collect();
    let tmp = file().with_extension("new");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, file());
    }
}

/// The rule for restart and power off, written by root on the device (see `allow`).
const ALLOW: &str = r#"s=$(command -v systemctl) || { echo "It has no systemctl." >&2; exit 3; }
u=$(id -un); l="$u ALL=(root) NOPASSWD: $s poweroff, $s reboot"
sudo -S -p '' sh -c 'printf "%s\n" "$1" > "$2.new" && chmod 0440 "$2.new" && visudo -cf "$2.new" >/dev/null && mv -f "$2.new" "$2"' sh "$l" /etc/sudoers.d/orbit-app-power 2>&1 && echo "Restart and power off are allowed now.""#;

/// Allows restart and power off on a computer or storage box whose sudo asks for a password:
/// one rule for the login the app uses there, for `systemctl poweroff` and `systemctl reboot`
/// only, checked with `visudo` before it is put in place. The password is used once, not kept.
pub fn allow(d: &Device, password: &str) -> Result<String, String> {

    let name = if d.name.is_empty() { d.address.clone() } else { d.name.clone() };
    let mut cmd = on(d, ALLOW).ok_or_else(|| format!("The app has no way into {name}."))?;
    output(&mut cmd, Some(format!("{password}\n").as_bytes())).map_err(|e| if e.contains("incorrect password") || e.contains("try again") || e.contains("password is required") { "sudo did not accept that password.".to_string() } else { e })
}

/// Restarts (`restart`) or powers off a device by its way. A cut connection is the action working.
pub fn act(d: &Device, way: &Way, restart: bool) -> Result<String, String> {
    let name = if d.name.is_empty() { d.address.clone() } else { d.name.clone() };
    let ok = || Ok(if restart { format!("{name} is restarting; it will be back in a few minutes.") } else { format!("{name} is powering off.") });
    if *way == Way::Helper {
        return crate::care::power(d, if restart { "reboot" } else { "poweroff" });
    }
    let (script, input): (String, Option<&[u8]>) = match way {
        // RouterOS asks "yes? [y/N]" before it goes.
        Way::RouterOs => ((if restart { "/system reboot" } else { "/system shutdown" }).to_string(), Some(b"y\n")),
        Way::Sudo(p) if p.ends_with("systemctl") => (format!("sudo -n {p} {}", if restart { "reboot" } else { "poweroff" }), None),
        Way::Sudo(p) => (format!("sudo -n {p}{}", if restart { " --reboot" } else { "" }), None),
        _ => (format!("systemctl {}", if restart { "reboot" } else { "poweroff" }), None),
    };
    let mut cmd = on(d, &script).ok_or_else(|| format!("The app has no way into {name}."))?;
    match output(&mut cmd, input) {
        Ok(_) => ok(),
        // The device going away mid-answer closes the connection: that is it working.
        Err(e) if ["closed by remote", "Connection reset", "broken pipe", "Broken pipe", "Connection to"].iter().any(|w| e.contains(w)) || e.trim().is_empty() => ok(),
        Err(e) => Err(format!("{name} refused: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ways_are_written_and_read_back() {
        for w in [Way::Helper, Way::RouterOs, Way::Systemctl, Way::Sudo("/usr/sbin/poweroff".into())] {
            assert_eq!(Way::from_word(&w.word()), Some(w));
        }
        assert_eq!(Way::from_word("sudo /bin/x;rm"), None);
        assert!(may_reboot("ssh;ftp;reboot;read;!policy") && !may_reboot("ssh;read;!reboot"));
        assert!(Command::new("sh").args(["-n", "-c", LOOK]).status().unwrap().success());
        assert!(Command::new("sh").args(["-n", "-c", ALLOW]).status().unwrap().success());
    }
}
