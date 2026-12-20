//! A device's own web page in the browser: a Spark's DGX Dashboard, a storage box's admin page.
//!
//! The device's look (`prep::LOOK`) says which of the known pages listens there, and whether only
//! the device itself reaches it (DGX Dashboard listens on 127.0.0.1). Such a page comes through an
//! SSH tunnel to the device, the way the app has into it. A page the network reaches is opened at
//! the device's address; from away, through a tunnel to the head, which reaches it at home.
//! A tunnel stays while the app runs (it ends with the app) and is used again for the same page.

use crate::rack::{self, Device, Way};
use std::net::{TcpListener, TcpStream};
#[cfg(target_os = "linux")]
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The page the look found: its port, and whether only the device itself reaches it.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub port: u16,
    pub local: bool,
}

/// From the look's `web=PORT` (the network reaches it) or `web=local:PORT`.
pub fn page(seen: &[(String, String)]) -> Option<Page> {
    let v = seen.iter().find(|(k, _)| k == "web")?.1.as_str();
    let (local, port) = match v.strip_prefix("local:") {
        Some(p) => (true, p),
        None => (false, v),
    };
    port.parse().ok().filter(|p| *p > 0).map(|port| Page { port, local })
}

/// The tunnels the app holds open: the page they lead to, the port here, and ssh itself.
#[derive(Default)]
pub struct Tunnels(Vec<(String, u16, Child)>);

impl Drop for Tunnels {
    fn drop(&mut self) {
        for (_, _, c) in &mut self.0 {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// What went wrong, for the app to say (it takes it from here).
pub type Said = Arc<Mutex<Option<String>>>;

/// Opens the page in the browser. Called from the app's own thread: a tunnel's ssh is told to end
/// when the thread that started it does (the app's), so none is left behind.
pub fn open(tunnels: &mut Tunnels, d: &Device, head: Option<&Device>, p: &Page, said: &Said) {
    let name = if d.name.is_empty() { d.address.clone() } else { d.name.clone() };
    // The page as the network reaches it, from here: no tunnel.
    if d.this || !p.local {
        let at = match (d.this, rack::way(&d.address)) {
            (true, _) => Some("127.0.0.1".to_string()),
            (false, Way::Direct) => Some(d.address.clone()),
            (false, Way::Head(ts)) => Some(ts),
            (false, Way::Through(..)) => None,
        };
        if let Some(at) = at {
            browse(&format!("http://{at}:{}/", p.port), said);
            return;
        }
    }
    // Through a tunnel: to the device itself for a page only it reaches, else to the head.
    let (via, to) = if p.local { (d, "127.0.0.1".to_string()) } else {
        match head {
            Some(h) => (h, d.address.clone()),
            None => {
                *said.lock().unwrap() = Some(format!("{name}'s page cannot be reached from here."));
                return;
            }
        }
    };
    let key = format!("{}:{}:{to}:{}", via.address, via.own, p.port);
    tunnels.0.retain_mut(|(_, _, c)| matches!(c.try_wait(), Ok(None)));
    if let Some((_, here, _)) = tunnels.0.iter().find(|(k, _, _)| *k == key) {
        browse(&format!("http://127.0.0.1:{here}/"), said);
        return;
    }
    let Some(here) = TcpListener::bind("127.0.0.1:0").ok().and_then(|l| l.local_addr().ok()).map(|a| a.port()) else {
        *said.lock().unwrap() = Some("No free port on this computer for the tunnel.".into());
        return;
    };
    let forward = format!("127.0.0.1:{here}:{to}:{}", p.port);
    let mut cmd = if !via.own.is_empty() {
        let mut c = Command::new("ssh");
        c.args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "-o", "ServerAliveInterval=5", "-o", "ServerAliveCountMax=3", "-o", "LogLevel=ERROR"]);
        c.args(["-o", "ExitOnForwardFailure=yes", "-N", "-L", &forward, &via.own]);
        c
    } else if !via.user.is_empty() {
        crate::prep::ssh_with(&via.address, &via.user, &["-o", "ExitOnForwardFailure=yes", "-N", "-L", &forward])
    } else {
        *said.lock().unwrap() = Some(format!("The app has no way into {name} yet."));
        return;
    };
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // SAFETY: prctl only sets a flag of the new process, between fork and exec.
    #[cfg(target_os = "linux")]
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    match cmd.spawn() {
        Ok(child) => tunnels.0.push((key, here, child)),
        Err(e) => {
            *said.lock().unwrap() = Some(format!("The tunnel to {name} did not start: {e}"));
            return;
        }
    }
    // The browser once the tunnel answers here.
    let said = said.clone();
    std::thread::spawn(move || {
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            if TcpStream::connect_timeout(&([127, 0, 0, 1], here).into(), Duration::from_millis(500)).is_ok() {
                browse(&format!("http://127.0.0.1:{here}/"), &said);
                return;
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        *said.lock().unwrap() = Some(format!("The tunnel to {name}'s page did not open (its SSH may not allow tunnels)."));
    });
}

/// The desktop's browser, at this address.
fn browse(url: &str, said: &Said) {
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(not(target_os = "macos"))]
    let opener = "xdg-open";
    if Command::new(opener).arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_err() {
        *said.lock().unwrap() = Some(format!("No browser could be opened: {url}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_devices_page_is_read_from_its_look() {
        let seen = |v: &str| vec![("host".to_string(), "x".to_string()), ("web".to_string(), v.to_string())];
        assert_eq!(page(&seen("local:11000")), Some(Page { port: 11000, local: true }));
        assert_eq!(page(&seen("9999")), Some(Page { port: 9999, local: false }));
        assert_eq!(page(&seen("")), None);
        assert_eq!(page(&[("host".to_string(), "x".to_string())]), None);
    }

    #[test]
    fn the_look_finds_the_first_known_page_and_whether_only_the_device_reaches_it() {
        let run = |listening: &str| {
            let script = format!("ss() {{ for a in {listening}; do echo \"LISTEN 0 4096 $a 0.0.0.0:*\"; done; }}\n{}", crate::prep::WEB_LOOK);
            String::from_utf8(Command::new("bash").arg("-c").arg(script).output().unwrap().stdout).unwrap()
        };
        assert_eq!(run("127.0.0.1:631 127.0.0.1:11000 0.0.0.0:22"), "web=local:11000\n");
        assert_eq!(run("0.0.0.0:80 0.0.0.0:9999 [::]:9999"), "web=9999\n");
        assert_eq!(run("[::1]:5000"), "web=local:5000\n");
        assert_eq!(run("0.0.0.0:22 0.0.0.0:8443"), "");
    }
}
