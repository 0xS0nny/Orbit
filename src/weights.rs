//! Where a storage box keeps the models: Orbit looks for them itself. It searches the box's
//! usual places for folders named like the models Vade runs, and offers the folder that holds
//! them. Picking one also lets the head log in to the box, because a copy runs from the head.

use crate::engine::{on_head, safe};
use crate::prep::{self, output};
use crate::rack::Device;
use crate::run::KNOWN;
use std::process::Command;
use std::sync::{Arc, Mutex};

/// A folder that holds models as `<folder>/<publisher>/<model>`, and which of Vade's it holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub dir: String,
    pub models: Vec<&'static str>,
}

#[derive(Clone, Debug, Default)]
pub struct Search {
    pub looking: bool,
    pub done: bool,
    pub places: Vec<Place>,
    pub doing: Option<String>,
    /// What the last step said: an error, or how the head now reaches the box.
    pub said: Option<String>,
    /// Set when a folder was settled: the folder, and how the head types the box after ssh.
    pub settled: Option<(String, String)>,
}

pub type Shared = Arc<Mutex<Search>>;

/// A command on the box over the way the app has into it.
fn on(d: &Device, script: &str) -> Command {
    let mut cmd = if !d.own.is_empty() { prep::own_ssh(&d.own) } else { prep::ssh(&d.address, &d.user) };
    cmd.arg(script);
    cmd
}

/// Looks through the places a storage box usually keeps shares in, six folders deep at most.
fn find_script() -> String {
    let names: Vec<String> = KNOWN.iter().map(|k| format!("-name '{}'", k.repo.rsplit('/').next().unwrap_or(""))).collect();
    format!(
        "for r in /volume* /share* /mnt /srv /data /media /nas /opt \"$HOME\" /home; do [ -d \"$r\" ] && timeout 40 find \"$r\" -maxdepth 6 -type d \\( {} \\) -print 2>/dev/null; done | sort -u | head -n 200; true",
        names.join(" -o ")
    )
}

/// Groups the folders found by the folder that holds them as `<publisher>/<model>`.
pub fn places(text: &str) -> Vec<Place> {
    let mut out: Vec<Place> = vec![];
    for line in text.lines().map(str::trim).filter(|l| l.starts_with('/')) {
        for k in KNOWN.iter() {
            if let Some(dir) = line.strip_suffix(&format!("/{}", k.repo)) {
                let dir = if dir.is_empty() { "/" } else { dir };
                match out.iter_mut().find(|p| p.dir == dir) {
                    Some(p) if !p.models.contains(&k.title) => p.models.push(k.title),
                    Some(_) => {}
                    None => out.push(Place { dir: dir.to_string(), models: vec![k.title] }),
                }
            }
        }
    }
    out.sort_by(|a, b| b.models.len().cmp(&a.models.len()).then(a.dir.cmp(&b.dir)));
    out
}

/// Starts looking on the box. Reads only.
pub fn find(d: &Device) -> Shared {
    let shared: Shared = Arc::new(Mutex::new(Search { looking: true, ..Search::default() }));
    let (out, d) = (shared.clone(), d.clone());
    std::thread::spawn(move || {
        let said = output(&mut on(&d, &find_script()), None);
        let mut s = out.lock().unwrap();
        (s.looking, s.done) = (false, true);
        match said {
            Ok(text) => s.places = places(&text),
            Err(e) => s.said = Some(format!("Could not search the box: {e}")),
        }
    });
    shared
}

/// Settles a folder: checks it is there, and makes sure the head can log in to the box without
/// a password (the head's own key is added on the box, the box's SSH key made known to the head),
/// as Vade's guide has it done by hand for the Sparks.
pub fn settle(shared: &Shared, head: &Device, d: &Device, dir: String) {
    // The same characters the copy and the download take (see run.rs `plain`): a folder they
    // would refuse is refused here, not kept and then never used.
    let ok = dir.starts_with('/') && dir.len() < 300 && dir.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b)) && !dir.contains("..");
    if !ok {
        shared.lock().unwrap().said = Some("That folder's name has unusual characters. Enter it as a full path, like /volume1/models.".into());
        return;
    }
    shared.lock().unwrap().doing = Some("Checking the folder".into());
    let (shared, head, d) = (shared.clone(), head.clone(), d.clone());
    std::thread::spawn(move || {
        let done = (|| -> Result<String, String> {
            output(&mut on(&d, &format!("test -d '{dir}'")), None).map_err(|_| format!("{dir} is not a folder on {}.", d.name))?;
            // How the head types the box: on the head itself the user's own name for it works as it is.
            if head.this && !d.own.is_empty() {
                return Ok(d.own.clone());
            }
            let user = if !d.user.is_empty() { d.user.clone() } else { output(Command::new("ssh").args(["-G", &d.own]), None).ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("user ").map(str::to_string))).unwrap_or_default() };
            if !safe(&user) {
                return Err("The app has no login name for this box yet: give it a way in first (Access, below).".into());
            }
            shared.lock().unwrap().doing = Some(format!("Letting {} log in to {}", head.name, d.name));
            let key = output(&mut on_head(&head, "umask 077; mkdir -p ~/.ssh; test -f ~/.ssh/id_ed25519 || ssh-keygen -q -t ed25519 -N \"\" -f ~/.ssh/id_ed25519; cat ~/.ssh/id_ed25519.pub"), None)?;
            let key = key.trim().to_string();
            let blob = key.split_whitespace().nth(1).unwrap_or("").to_string();
            if !key.starts_with("ssh-ed25519 ") || blob.is_empty() || key.contains('\'') || key.contains('"') || key.lines().count() != 1 {
                return Err("The head's key looks unusual; nothing was changed.".into());
            }
            output(&mut on(&d, &format!("umask 077; mkdir -p ~/.ssh && touch ~/.ssh/authorized_keys && (grep -qF '{blob}' ~/.ssh/authorized_keys || printf '%s\\n' '{key}' >> ~/.ssh/authorized_keys)")), None)?;
            // The box's SSH key, as the head will see it, made known to the head once.
            let target = format!("{user}@{}", d.address);
            output(&mut on_head(&head, &format!("ssh-keygen -F {ip} >/dev/null 2>&1 || ssh-keyscan -T 4 -t ed25519,ecdsa,rsa {ip} 2>/dev/null >> ~/.ssh/known_hosts; ssh -o BatchMode=yes -o ConnectTimeout=6 {target} true", ip = d.address)), None).map_err(|e| format!("{} still cannot log in to {}: {e}", head.name, d.name))?;
            Ok(target)
        })();
        let mut s = shared.lock().unwrap();
        s.doing = None;
        match done {
            Ok(target) => {
                s.said = None;
                s.settled = Some((dir, target));
            }
            Err(e) => s.said = Some(e),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn found_folders_are_grouped_by_the_folder_that_holds_them() {
        let text = "/volume1/archive/thinkingmachines/Inkling-2-Small\n/volume1/archive/thinkingmachines/Inkling-2-Mini\n/volume1/other/Inkling-2-Mini\n/home/u/models/nvidia/GLM-5.3-Flash-FP4-Local\nnoise\n";
        let p = places(text);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0], Place { dir: "/volume1/archive".into(), models: vec!["Inkling 2 Small", "Inkling 2 Mini"] });
        assert_eq!(p[1].dir, "/home/u/models");
        assert!(std::process::Command::new("bash").args(["-n", "-c", &find_script()]).status().unwrap().success());
    }
}
