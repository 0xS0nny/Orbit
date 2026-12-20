//! The rack's model at this computer's own address. On a computer that is not the rack's head, a
//! small service of the owner's (no root) keeps an SSH tunnel from 127.0.0.1:18080 here to the
//! door on the head, to its side for the head's own programs: that side asks no key, the app's SSH
//! login stands for it. A head without the door: to Vade's own address there. Programs here then find the rack the way they find a model server of their
//! own, at the address Vade itself uses on the head: Hermes with its model left blank (it asks
//! which model runs at each new session), or anything else that reads `/v1/models`. With no model
//! running the door says so, and such a program finds none.
//!
//! The way to the head is chosen anew at each connection (`rack::way`), so the tunnel follows this
//! computer from home to away. The app puts the service up while it runs and takes it away again
//! when this computer is the head or the rack has none; the uninstall removes it.

use crate::rack::{self, Rack};
use std::path::PathBuf;

pub const PORT: u16 = 18080;
#[cfg(not(target_os = "macos"))]
const UNIT_NAME: &str = "orbit-app-rack.service";
/// On a Mac a launch agent of the owner's does what the systemd user service does on Linux.
#[cfg(target_os = "macos")]
const UNIT_NAME: &str = "com.github.0xS0nny.orbit.rack";

#[cfg(target_os = "macos")]
fn unit(program: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n\t<key>Label</key>\n\t<string>{UNIT_NAME}</string>\n\t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>{program}</string>\n\t\t<string>--rack-here</string>\n\t</array>\n\t<key>RunAtLoad</key>\n\t<true/>\n\t<key>KeepAlive</key>\n\t<true/>\n\t<key>ThrottleInterval</key>\n\t<integer>10</integer>\n</dict>\n</plist>\n"
    )
}

#[cfg(not(target_os = "macos"))]
fn unit(program: &str) -> String {
    format!(
        "[Unit]\nDescription=Orbit app: the rack's model at 127.0.0.1:{PORT} on this computer\nAfter=network-online.target tailscaled.service\n\n[Service]\nExecStart={program} --rack-here\nRestart=always\nRestartSec=10\n\n[Install]\nWantedBy=default.target\n"
    )
}

#[cfg(target_os = "macos")]
fn unit_file() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute())?;
    Some(home.join("Library/LaunchAgents").join(format!("{UNIT_NAME}.plist")))
}

#[cfg(not(target_os = "macos"))]
fn unit_file() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute())?;
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(".config"));
    Some(config.join("systemd/user").join(UNIT_NAME))
}

/// This program, when it is the installed one: a build tried from elsewhere leaves the service
/// as it is (an older installed program would not know `--rack-here`).
fn program() -> Option<String> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let me = std::env::current_exe().ok()?.canonicalize().ok()?;
    let installed = [home.join(".local/bin/orbit-app"), PathBuf::from("/usr/bin/orbit-app")].into_iter().filter_map(|p| p.canonicalize().ok()).any(|p| p == me);
    let p = me.display().to_string();
    (installed && !p.chars().any(|c| c.is_whitespace() || c == '"' || c == '\\' || c == '%' || c == '<' || c == '>' || c == '&')).then_some(p)
}

/// The head to keep the tunnel to (its address and login), or none: this computer is the head,
/// the head is not prepared yet, or the app runs a second profile (it would take the same port).
fn wanted(rack: &Rack) -> Option<(String, String)> {
    if std::env::var_os("ORBIT_APP_HOME").is_some() || rack.head.is_empty() || rack.device.iter().any(|d| d.this && d.address == rack.head) {
        return None;
    }
    let user = rack.device.iter().find(|d| d.address == rack.head).map(|d| d.user.clone()).filter(|u| !u.is_empty())?;
    Some((rack.head.clone(), user))
}

/// Puts the service up, or takes it away, as the rack says. Cheap when nothing changes (one small
/// file is compared); systemd (on a Mac, launchd) is asked only when something does, in a thread of its own.
pub fn keep_up(rack: Option<&Rack>) {
    if std::env::var_os("ORBIT_APP_HOME").is_some() {
        return;
    }
    let Some(file) = unit_file() else { return };
    let have = std::fs::read_to_string(&file).ok();
    let want = match rack.and_then(wanted) {
        Some(_) => match program() {
            Some(p) => Some(unit(&p)),
            None => return,
        },
        None => None,
    };
    if have == want {
        return;
    }
    std::thread::spawn(move || match want {
        Some(text) => {
            let put = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&file, text));
            if put.is_ok() && start(&file) {
                crate::note::note(&format!("the rack's model is at 127.0.0.1:{PORT} on this computer now ({UNIT_NAME})"));
            }
        }
        None => {
            stop(&file);
            crate::note::note(&format!("{UNIT_NAME} taken away: this computer has no head to reach"));
        }
    });
}

fn quiet(program: &str, args: &[&str]) -> bool {
    std::process::Command::new(program).args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success())
}

#[cfg(not(target_os = "macos"))]
fn start(_file: &std::path::Path) -> bool {
    quiet("systemctl", &["--user", "daemon-reload"]) && quiet("systemctl", &["--user", "enable", UNIT_NAME]) && quiet("systemctl", &["--user", "restart", UNIT_NAME])
}

#[cfg(not(target_os = "macos"))]
fn stop(file: &std::path::Path) {
    quiet("systemctl", &["--user", "disable", "--now", UNIT_NAME]);
    let _ = std::fs::remove_file(file);
    quiet("systemctl", &["--user", "daemon-reload"]);
}

/// The owner's own launchd domain (`gui/<uid>`), where a launch agent lives.
#[cfg(target_os = "macos")]
fn domain() -> Option<String> {
    let out = std::process::Command::new("id").arg("-u").output().ok()?;
    let uid = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!uid.is_empty() && uid.chars().all(|c| c.is_ascii_digit())).then(|| format!("gui/{uid}"))
}

#[cfg(target_os = "macos")]
fn start(file: &std::path::Path) -> bool {
    let (Some(domain), Some(file)) = (domain(), file.to_str()) else { return false };
    // The one that runs goes first (it holds the port); launchd needs a moment to let it go.
    quiet("launchctl", &["bootout", &format!("{domain}/{UNIT_NAME}")]);
    for _ in 0..8 {
        if quiet("launchctl", &["bootstrap", &domain, file]) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    false
}

#[cfg(target_os = "macos")]
fn stop(file: &std::path::Path) {
    if let Some(domain) = domain() {
        quiet("launchctl", &["bootout", &format!("{domain}/{UNIT_NAME}")]);
    }
    let _ = std::fs::remove_file(file);
}

/// `orbit-app --rack-here`, the service's own program: the tunnel, until it ends. systemd (launchd) starts
/// it again ten seconds later, by the way that fits then.
pub fn run() -> i32 {
    let Some((head, user)) = rack::load().as_ref().and_then(wanted) else {
        // Nothing to reach: quiet for a while (the app takes the service away when it runs).
        std::thread::sleep(std::time::Duration::from_secs(300));
        return 0;
    };
    // The door where the head has it (it counts the tokens live), else Vade's own address there.
    let door = crate::prep::ssh(&head, &user).arg("systemctl --user is-active -q orbit-app-gateway.service").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    let to = match door {
        Ok(s) if s.success() => crate::remote::PORT,
        Ok(s) if s.code() == Some(255) => return 255,
        Err(_) => return 1,
        Ok(_) => PORT,
    };
    let forward = format!("127.0.0.1:{PORT}:127.0.0.1:{to}");
    let mut ssh = crate::prep::ssh_with(&head, &user, &["-N", "-o", "ExitOnForwardFailure=yes", "-L", &forward]);
    match ssh.status() {
        Ok(s) => s.code().filter(|c| *c != 0).unwrap_or(1),
        Err(e) => {
            eprintln!("ssh could not be started: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rack::{Access, Device, Energy};

    fn device(address: &str, user: &str, this: bool) -> Device {
        Device { name: String::new(), address: address.into(), mac: String::new(), kind: "computer".into(), this, user: user.into(), ssh: String::new(), models: String::new(), own: String::new(), drawing: String::new() }
    }

    fn rack(head: &str, device: Vec<Device>) -> Rack {
        Rack { network: "local".into(), way: String::new(), head: head.into(), energy: Energy::default(), head_tailscale: String::new(), remote: Access::default(), device }
    }

    #[test]
    fn the_tunnel_is_kept_only_from_a_computer_that_is_not_the_head() {
        let mut rack = rack("192.168.1.2", vec![device("192.168.1.2", "owner", false), device("192.168.1.3", "", true)]);
        assert_eq!(wanted(&rack), Some(("192.168.1.2".into(), "owner".into())));
        rack.device[0].this = true;
        assert_eq!(wanted(&rack), None, "this computer is the head");
        rack.device[0].this = false;
        rack.device[0].user.clear();
        assert_eq!(wanted(&rack), None, "the head is not prepared yet");
        assert_eq!(wanted(&self::rack("", vec![])), None, "no head at all");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_launch_agent_runs_the_installed_program_and_starts_again() {
        let u = unit("/Users/o/Applications/Orbit.app/Contents/MacOS/orbit-app");
        assert!(u.contains("<string>/Users/o/Applications/Orbit.app/Contents/MacOS/orbit-app</string>\n\t\t<string>--rack-here</string>"));
        assert!(u.contains("<key>KeepAlive</key>\n\t<true/>") && u.contains(&format!("<string>{UNIT_NAME}</string>")));
        assert!(unit_file().unwrap().ends_with(format!("Library/LaunchAgents/{UNIT_NAME}.plist")));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn the_service_runs_the_installed_program_and_starts_again() {
        let u = unit("/home/o/.local/bin/orbit-app");
        assert!(u.contains("ExecStart=/home/o/.local/bin/orbit-app --rack-here\n"));
        assert!(u.contains("Restart=always\n") && u.contains("WantedBy=default.target"));
    }
}
