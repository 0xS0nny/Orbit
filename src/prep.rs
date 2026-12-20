//! Preparing the declared devices so the app can work with them: trusting each one's SSH key,
//! logging in once with the owner's login to add the app's own key, and looking each one over.
//!
//! Everything the app needs for this is its own and lives in its folder: the key
//! (`id_ed25519`), the list of trusted devices (`known_hosts`). The owner's `~/.ssh` is never
//! read or written, and a password is used once and not kept.

use crate::rack::{self, Device};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Checking,
    /// The app's key is not on it yet: the owner's login is needed once.
    NeedsLogin,
    /// Nothing answers at its address: it is switched off, or not on the network.
    Offline,
    Working(String),
    Ready,
    Failed(String),
    /// Nothing to prepare, and why.
    Skipped(String),
}

#[derive(Clone, Debug)]
pub struct Prep {
    pub device: Device,
    /// Its SSH key's fingerprint as it answers now, and whether the app trusted one before.
    pub fingerprint: String,
    pub trusted: Trust,
    key_line: String,
    pub state: State,
    /// What the look-over found: machine, system, Vade, graphics card, free disk.
    pub facts: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trust {
    Unknown,
    New,
    Same,
    /// The app trusted another key for this address before.
    Different,
}

impl Prep {
    pub fn fact(&self, key: &str) -> Option<&str> {
        self.facts.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()).filter(|v| !v.is_empty())
    }
}

pub type Shared = Arc<Mutex<Vec<Prep>>>;

fn path(name: &str) -> PathBuf {
    rack::folder().join(name)
}

fn safe_user(s: &str) -> bool {
    !s.is_empty() && s.len() <= 32 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.') && !s.starts_with('-')
}

fn plain_ip(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.len() <= 3 && p.parse::<u8>().is_ok())
}

fn last_line(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("failed").trim().to_string()
}

/// Whether ssh's error says nothing answered at that address at all: the device is switched off
/// or not on the network. Not a refused login, and not a device that is on while its SSH has not
/// started yet ("Connection refused").
pub(crate) fn no_answer(e: &str) -> bool {
    ["No route to host", "Host is down", "Network is unreachable", "Connection timed out", "Operation timed out"].iter().any(|w| e.contains(w))
}

pub(crate) fn output(cmd: &mut Command, input: Option<&[u8]>) -> Result<String, String> {
    cmd.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        let _ = stdin.write_all(text);
    }
    // Both pipes are read on their own threads, so a child that fills one cannot block on it.
    let mut out_pipe = child.stdout.take().expect("stdout is piped");
    let mut err_pipe = child.stderr.take().expect("stderr is piped");
    let out_reader = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = std::io::Read::read_to_end(&mut out_pipe, &mut v);
        v
    });
    let err_reader = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = std::io::Read::read_to_end(&mut err_pipe, &mut v);
        v
    });
    // Ten minutes: longer than anything the app waits for (a search through a large storage box
    // takes several); a child that outlives it is stopped, so its thread is not held for ever.
    // A connection that went quiet is noticed much sooner by ssh's own keep-alive (15 seconds).
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(600);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = out_reader.join();
                    let _ = err_reader.join();
                    return Err("It did not answer in ten minutes; it was stopped.".to_string());
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    let out = std::process::Output { status, stdout: out_reader.join().unwrap_or_default(), stderr: err_reader.join().unwrap_or_default() };
    // A refused connection starts the silence for that device.
    if !out.status.success() && String::from_utf8_lossy(&out.stderr).contains("Connection refused") {
        if let Some(ip) = cmd.get_envs().find(|(k, _)| *k == "ORBIT_APP_TARGET").and_then(|(_, v)| v).and_then(|v| v.to_str()) {
            refused(ip);
        }
    }
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else if out.stderr.iter().any(|b| !b.is_ascii_whitespace()) {
        Err(last_line(&out.stderr))
    } else {
        // A command run with `2>&1` says what went wrong on its standard output.
        Err(last_line(&out.stdout))
    }
}

/// The app's own key; made on first use. Returns the public line.
pub fn own_key() -> Result<String, String> {
    let key = path("id_ed25519");
    if !key.exists() {
        std::fs::create_dir_all(rack::folder()).map_err(|e| e.to_string())?;
        output(Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-C", rack::APP, "-f"]).arg(&key), None).map_err(|e| format!("Could not make the app's key: {e}"))?;
    }
    let line = std::fs::read_to_string(path("id_ed25519.pub")).map_err(|e| format!("The app's key is incomplete: {e}"))?;
    let line = line.trim().to_string();
    if line.split_whitespace().count() < 2 || line.contains('\'') || !line.starts_with("ssh-ed25519 ") {
        return Err("The app's key looks unusual; nothing was changed.".into());
    }
    Ok(line)
}

/// The ED25519 key line `ip ssh-ed25519 AAAA…` a device offers, and its fingerprint.
fn host_key(ip: &str) -> Option<(String, String)> {
    if held_off(ip).is_some() {
        return None;
    }
    // A key the app trusts already is not asked for again: every scan is a connection.
    if let Some(known) = std::fs::read_to_string(path("known_hosts")).ok().and_then(|t| t.lines().find(|l| l.split_whitespace().next() == Some(ip)).map(str::to_string)) {
        if let Ok(said) = output(Command::new("ssh-keygen").args(["-lf", "-"]), Some(format!("{known}\n").as_bytes())) {
            if let Some(fp) = said.split_whitespace().nth(1) {
                return Some((known.clone(), fp.to_string()));
            }
        }
    }
    // A switch may offer an RSA key only.
    // One kind at a time (each is a connection of its own), the usual one first.
    let line = [("ed25519", " ssh-ed25519 "), ("ecdsa", " ecdsa-sha2-"), ("rsa", " ssh-rsa ")].iter().find_map(|(kind, mark)| {
        let out = output(Command::new("ssh-keyscan").args(["-T", "3", "-t", kind, ip]), None).ok()?;
        out.lines().find(|l| !l.starts_with('#') && l.contains(mark)).map(|l| l.trim().to_string())
    })?;
    let said = output(Command::new("ssh-keygen").args(["-lf", "-"]), Some(format!("{line}\n").as_bytes())).ok()?;
    Some((line.clone(), said.split_whitespace().nth(1)?.to_string()))
}

fn blob(line: &str) -> &str {
    line.split_whitespace().nth(2).unwrap_or("")
}

/// The key blobs the app trusts for an address.
pub(crate) fn trusted(ip: &str) -> Vec<String> {
    let text = std::fs::read_to_string(path("known_hosts")).unwrap_or_default();
    text.lines().filter(|l| l.split_whitespace().next() == Some(ip)).map(|l| blob(l).to_string()).collect()
}

fn trust(ip: &str, line: &str) -> Result<(), String> {
    if trusted(ip).iter().any(|b| b == blob(line)) {
        return Ok(());
    }
    let file = path("known_hosts");
    let mut f = std::fs::OpenOptions::new().append(true).create(true).open(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let kind = line.split_whitespace().nth(1).unwrap_or("ssh-ed25519");
    f.write_all(format!("{ip} {kind} {}\n", blob(line)).as_bytes()).map_err(|e| e.to_string())
}

/// An SSH call that uses only the app's key and the app's trusted list, and never asks.
pub(crate) fn ssh(ip: &str, user: &str) -> Command {
    ssh_with(ip, user, &[])
}

/// The same, with more options before the destination (a tunnel, for one).
pub(crate) fn ssh_with(ip: &str, user: &str, more: &[&str]) -> Command {
    // A device that just refused a connection is left alone for a while (see `refused`).
    if let Some(left) = held_off(ip) {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", &format!("echo 'It refused new connections a moment ago (a firewall that limits them). The app waits {left} more seconds before it asks again.' >&2; exit 75")]);
        return cmd;
    }
    let mut cmd = Command::new("ssh");
    cmd.env("ORBIT_APP_TARGET", ip);
    cmd.args(["-F", "/dev/null", "-o", "BatchMode=yes", "-o", "IdentitiesOnly=yes", "-o", "StrictHostKeyChecking=yes", "-o", "ConnectTimeout=6"]);
    cmd.args(["-o", "ServerAliveInterval=5", "-o", "ServerAliveCountMax=3", "-o", "LogLevel=ERROR"]);
    cmd.arg("-i").arg(path("id_ed25519")).arg("-o").arg(format!("UserKnownHostsFile={}", path("known_hosts").display()));
    cmd.args(route(ip));
    // One connection per device, shared by the app's many short questions and kept for two
    // minutes after the last one. A firewall that limits how fast new SSH connections may come
    // (ufw's `limit`, the default on some systems: six in thirty seconds) would otherwise refuse
    // the app after a few seconds. A tunnel keeps a connection of its own.
    match mux_path().filter(|_| !more.contains(&"-L")) {
        Some(path) => {
            // A terminal (`-t`) is opened from the window itself: it must not wait here.
            if more.is_empty() {
                warm(ip, user, &path);
            }
            cmd.args(["-o", "ControlMaster=auto", "-o", "ControlPersist=120"]).arg("-o").arg(format!("ControlPath={path}"))
        }
        None => cmd.args(["-o", "ControlMaster=no", "-o", "ControlPath=none"]),
    };
    cmd.args(more);
    cmd.arg(format!("{user}@{ip}"));
    cmd
}

/// How long a device is left alone after it refused a connection. A firewall that limits new
/// connections (ufw's `limit`) counts refused tries too: asking again every few seconds keeps
/// the door shut for ever, while half a minute of silence opens it.
const HOLD_OFF: u64 = 40;

fn hold_file(ip: &str) -> Option<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_dir())?;
    plain_ip(ip).then(|| dir.join(format!("orbit-app-wait-{ip}")))
}

/// Seconds still to wait before a device that refused is asked again. Kept in a file, so the
/// bar's short-lived `--status` calls keep the same silence as the open app.
fn held_off(ip: &str) -> Option<u64> {
    let age = std::fs::metadata(hold_file(ip)?).ok()?.modified().ok()?.elapsed().ok()?.as_secs();
    (age < HOLD_OFF).then(|| HOLD_OFF - age)
}

pub(crate) fn refused(ip: &str) {
    if held_off(ip).is_none() {
        crate::note::note(&format!("{ip} refused a new SSH connection (a firewall or sshd limit): the app waits {HOLD_OFF} s before it asks there again"));
    }
    if let Some(file) = hold_file(ip) {
        let _ = std::fs::write(file, "");
    }
}

/// Makes sure one shared connection to the device is up before work starts on it. Without
/// this, threads that ask the same device at the same moment each open a connection of their
/// own (ssh lets only one of them become the shared one). One at a time, for all devices.
fn warm(ip: &str, user: &str, path: &str) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let base = |c: &mut Command| {
        c.args(["-F", "/dev/null", "-o", "BatchMode=yes", "-o", "IdentitiesOnly=yes", "-o", "StrictHostKeyChecking=yes", "-o", "ConnectTimeout=6", "-o", "LogLevel=ERROR"]);
        // The shared connection itself notices a device that went away (the commands on it cannot:
        // their own keep-alive options do nothing on a shared connection).
        c.args(["-o", "ServerAliveInterval=5", "-o", "ServerAliveCountMax=3"]);
        c.arg("-i").arg(self::path("id_ed25519")).arg("-o").arg(format!("UserKnownHostsFile={}", self::path("known_hosts").display()));
        c.arg("-o").arg(format!("ControlPath={path}"));
        c.args(route(ip));
    };
    let mut check = Command::new("ssh");
    base(&mut check);
    check.args(["-O", "check", &format!("{user}@{ip}")]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if check.status().is_ok_and(|s| s.success()) {
        return;
    }
    let mut open = Command::new("ssh");
    base(&mut open);
    open.args(["-o", "ControlMaster=yes", "-o", "ControlPersist=120", "-f", "-N", &format!("{user}@{ip}")]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    if let Ok(out) = open.output() {
        if String::from_utf8_lossy(&out.stderr).contains("Connection refused") {
            refused(ip);
        }
    }
}

/// Away from home with Tailscale chosen (see `rack::way`): the head by its Tailscale address, the
/// rest through the head, over the one shared connection to it. The device keeps its own name for
/// the trusted keys and the shared connection.
fn route(ip: &str) -> Vec<String> {
    use crate::rack::Way;
    let o = |s: String| ["-o".to_string(), s];
    match crate::rack::way(ip) {
        Way::Direct => vec![],
        Way::Head(ts) => [o(format!("HostName={ts}")), o(format!("HostKeyAlias={ip}"))].concat(),
        Way::Through(user, ts, head) => {
            // ssh reads %-words in this line itself: the socket's own %C is written %%C.
            let mux = mux_path().map(|p| format!(" -o ControlMaster=auto -o ControlPersist=120 -o ControlPath='{}'", p.replace('%', "%%"))).unwrap_or_default();
            let proxy = format!(
                "ssh -F /dev/null -o BatchMode=yes -o IdentitiesOnly=yes -o StrictHostKeyChecking=yes -o ConnectTimeout=8 -o ServerAliveInterval=5 -o ServerAliveCountMax=3 -o LogLevel=ERROR -i '{}' -o UserKnownHostsFile='{}' -o HostName={ts} -o HostKeyAlias={head}{mux} -W %h:%p {user}@{head}",
                path("id_ed25519").display(),
                path("known_hosts").display()
            );
            o(format!("ProxyCommand={proxy}")).to_vec()
        }
    }
}

/// Where the shared connections' sockets live: a short path (a socket's path may not be long),
/// private to this user, apart for each profile of the app.
fn mux_path() -> Option<String> {
    use std::hash::{Hash, Hasher};
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_dir())?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path("").hash(&mut h);
    let path = format!("{}/orbit-app-{:08x}-%C", dir.display(), h.finish() as u32);
    (path.len() < 60).then_some(path)
}

/// Ends every shared connection the app keeps open (see `ssh_with`): the next question opens a
/// new one, the way the rack is reached now (after this computer's way to the rack changed).
pub(crate) fn close_all() {
    let Some(pattern) = mux_path() else { return };
    let Some((dir, prefix)) = pattern.trim_end_matches("%C").rsplit_once('/') else { return };
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with(prefix) && name.len() > prefix.len() {
            let socket = format!("{dir}/{name}");
            let _ = Command::new("ssh").args(["-F", "/dev/null", "-o", &format!("ControlPath={socket}"), "-O", "exit", "orbit-app"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
    }
}

/// What is read from a device once the key works. It changes nothing there.
/// Which known web page listens on the device (see `web`): the first of NVIDIA's DGX Dashboard
/// (a Spark), UGREEN's UGOS (its port 80 forwards to it), Synology's DSM, and a plain one on port
/// 80. `web=PORT` when the network reaches it, `web=local:PORT` when only the device itself does.
macro_rules! web_look {
    () => {
        r#"w=$(ss -Hltn 2>/dev/null | awk '{print $4}'); for p in 11000 9999 5000 80; do a=$(printf '%s\n' "$w" | grep -E ":$p\$"); [ -n "$a" ] || continue; if printf '%s\n' "$a" | grep -qvE '^(127\.|\[::1\])'; then echo "web=$p"; else echo "web=local:$p"; fi; break; done
"#
    };
}

#[cfg(test)]
pub(crate) const WEB_LOOK: &str = web_look!();

pub(crate) const LOOK: &str = concat!(r#"
echo "host=$(hostname)"; echo "machine=$(uname -m)"
t=$(tailscale ip -4 2>/dev/null | head -1); [ -n "$t" ] && echo "tailscale=$t"
echo "system=$(. /etc/os-release 2>/dev/null; echo "$PRETTY_NAME")"
v=""; for b in "$HOME/.local/bin/vade" "$HOME/.vade/bin/vade"; do [ -x "$b" ] && { v=$("$b" version 2>/dev/null | head -1); break; }; done; echo "vade=$v"
m=$(tr -d '\0' < /proc/device-tree/model 2>/dev/null) || m=$(cat /sys/class/dmi/id/product_name 2>/dev/null); echo "model=$m"
echo "chassis=$(cat /sys/class/dmi/id/chassis_type 2>/dev/null)"; ls /sys/class/power_supply 2>/dev/null | grep -q '^BAT' && echo "battery=1"
command -v nvidia-smi >/dev/null 2>&1 && echo "gpu=$(nvidia-smi --query-gpu=name,driver_version --format=csv,noheader 2>/dev/null | head -1)"
command -v nvidia-smi >/dev/null 2>&1 && echo "busy=$(nvidia-smi --query-compute-apps=pid --format=csv,noheader 2>/dev/null | grep -c .)"
echo "disk=$(df -BG --output=avail "$HOME" 2>/dev/null | tail -1 | tr -dc 0-9)"
"#, web_look!(), r#"# Vade's prompt cache (0.4.2 on: Vade's own count, and the limit it keeps it to), else its folder's size.
# The last line: a device without saved prompts still ends the look well (its exit is the look's).
c=""; for b in "$HOME/.local/bin/vade" "$HOME/.vade/bin/vade"; do [ -x "$b" ] && { c=$("$b" cache status --json 2>/dev/null | tr -d '\n'); break; }; done
t=$(printf '%s' "$c" | grep -o '"total_bytes": *[0-9]*' | head -1 | tr -dc 0-9); l=$(printf '%s' "$c" | grep -o '"budget_bytes": *[0-9]*' | head -1 | tr -dc 0-9)
p="$HOME/.vade/cache/prefix"; if [ -n "$t" ]; then echo "prompts=$((t / 1073741824))"; [ -n "$l" ] && echo "prompts_limit=$((l / 1073741824))"; true; elif [ -d "$p" ]; then echo "prompts=$(du -s -BG "$p" 2>/dev/null | cut -f1 | tr -dc 0-9)"; fi
"#);

/// What a switch is asked (MikroTik RouterOS), and what its answer says.
const SWITCH_LOOK: &str = "/system resource print";

fn switch_facts(text: &str) -> Vec<(String, String)> {
    let field = |k: &str| text.lines().find_map(|l| l.trim().strip_prefix(k)).map(|v| v.trim().to_string());
    match (field("version:"), field("board-name:")) {
        (Some(v), board) => vec![("system".into(), format!("RouterOS {}", v.split_whitespace().next().unwrap_or(""))), ("machine".into(), board.unwrap_or_default())],
        _ => vec![],
    }
}

/// This computer's own ssh, as the user would type it: its settings, its keys, no question asked.
pub(crate) fn own_ssh(target: &str) -> Command {
    let mut cmd = Command::new("ssh");
    // Alive checks: a device that restarts under a command ends it in seconds, not never.
    cmd.args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=6", "-o", "ServerAliveInterval=5", "-o", "ServerAliveCountMax=3", "-o", "LogLevel=ERROR", target]);
    cmd
}

/// Copies a file onto a device, as `name` in its home, the way the app has into it: its own
/// access (an SSH name this computer has) or the app's key, as `ssh` goes.
pub(crate) fn copy_to(d: &Device, local: &Path, name: &str) -> Command {
    let mut cmd = Command::new("scp");
    cmd.args(["-q", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10", "-o", "LogLevel=ERROR"]);
    if !d.own.is_empty() {
        cmd.arg(local).arg(format!("{}:{name}", d.own));
        return cmd;
    }
    cmd.args(["-F", "/dev/null", "-o", "IdentitiesOnly=yes", "-o", "StrictHostKeyChecking=yes"]);
    cmd.arg("-i").arg(path("id_ed25519")).arg("-o").arg(format!("UserKnownHostsFile={}", path("known_hosts").display()));
    cmd.args(route(&d.address));
    cmd.arg(local).arg(format!("{}@{}:{name}", d.user, d.address));
    cmd
}

/// Asks a switch something over the way the app has into it; once more when the connection drops.
pub(crate) fn switch_ask(d: &Device, what: &str) -> Result<String, String> {
    let ask = || if !d.own.is_empty() { output(own_ssh(&d.own).arg(what), None) } else { output(ssh(&d.address, &d.user).arg(what), None) };
    ask().or_else(|_| ask())
}

/// A switch's own web page (RouterOS WebFig), when it is turned on there: `web=PORT`, as the look
/// of a device with a shell says it (see `web`). Nothing when it is off or the switch does not answer.
const SWITCH_WEB: &str = r#"/ip service print terse where name="www" and disabled=no"#;

fn switch_web_facts(text: &str) -> Vec<(String, String)> {
    let port = text.split_whitespace().find_map(|w| w.strip_prefix("port=")).and_then(|p| p.trim().parse::<u16>().ok());
    port.map(|p| vec![("web".to_string(), p.to_string())]).unwrap_or_default()
}

pub(crate) fn switch_web(d: &Device) -> Vec<(String, String)> {
    switch_ask(d, SWITCH_WEB).map(|t| switch_web_facts(&t)).unwrap_or_default()
}

pub(crate) fn look(ip: &str, user: &str) -> Result<Vec<(String, String)>, String> {
    let said = output(ssh(ip, user).arg(LOOK), None)?;
    Ok(said.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.to_string(), v.trim().to_string())).collect())
}

/// Vade's own work on a Spark's saved prompts (Vade 0.4.2, `vade cache`): `prune` trims them to its
/// limit, the oldest first; `clear --yes` removes them all. No answer changes either way: a prompt
/// that is gone is read in full again.
fn cache_script(what: &str) -> String {
    format!(
        r#"for b in "$HOME/.local/bin/vade" "$HOME/.vade/bin/vade"; do [ -x "$b" ] && exec "$b" cache {what}; done
echo "Vade is not installed there." >&2; exit 1"#
    )
}

/// Trims a Spark's saved prompts to Vade's limit, or clears them all, then looks at it again.
pub(crate) fn cache(ip: &str, user: &str, all: bool) -> Result<Vec<(String, String)>, String> {
    let (what, doing) = if all { ("clear --yes", "clear") } else { ("prune", "trim") };
    output(ssh(ip, user).arg(cache_script(what)), None).map_err(|e| format!("Vade could not {doing} the saved prompts: {}", e.trim()))?;
    look(ip, user)
}

fn set(shared: &Shared, ip: &str, f: impl FnOnce(&mut Prep)) {
    if let Some(p) = shared.lock().unwrap().iter_mut().find(|p| p.device.address == ip) {
        f(p);
    }
}

/// A small program ssh calls for the password, which it reads from its own environment.
fn askpass() -> Result<PathBuf, String> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = path("askpass");
    let body = "#!/bin/sh\nprintf '%s\\n' \"$ORBIT_APP_PASSWORD\"\n";
    if std::fs::read_to_string(&file).ok().as_deref() != Some(body) {
        let _ = std::fs::remove_file(&file);
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o700).open(&file).map_err(|e| e.to_string())?;
        f.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(file)
}

/// The login a device was prepared with before, else the name of who runs the app.
/// The login a device was prepared with before, else the one typed in the form, else the
/// name of who runs the app.
fn user_for(d: &Device, typed: &str) -> String {
    if !d.user.is_empty() {
        d.user.clone()
    } else if safe_user(typed) {
        typed.to_string()
    } else {
        std::env::var("USER").unwrap_or_default()
    }
}

fn check_one(shared: &Shared, d: &Device, typed: &str) {
    let ip = d.address.as_str();
    let Some((line, fp)) = host_key(ip) else {
        let state = if held_off(ip).is_none() && !crate::here::there(ip, false) { State::Offline } else { State::Failed("It does not answer on SSH.".into()) };
        set(shared, ip, |p| p.state = state);
        return;
    };
    let before = trusted(ip);
    let how = if before.is_empty() { Trust::New } else if before.iter().any(|b| b == blob(&line)) { Trust::Same } else { Trust::Different };
    set(shared, ip, |p| (p.fingerprint, p.trusted, p.key_line) = (fp, how, line.clone()));
    if d.kind == "switch" {
        // A switch runs no shell: it is asked in its own words, over the way saved for it.
        let has_way = !d.own.is_empty() || (!d.user.is_empty() && how == Trust::Same);
        let said = if has_way { switch_ask(d, SWITCH_LOOK).map(|t| switch_facts(&t)) } else { Ok(vec![]) };
        set(shared, ip, |p| match said {
            Err(e) if no_answer(&e) => p.state = State::Offline,
            Ok(facts) if !facts.is_empty() => (p.facts, p.state) = (facts, State::Ready),
            _ => p.state = State::NeedsLogin,
        });
        return;
    }
    let user = user_for(d, typed);
    if how == Trust::New {
        // The app's key may be there already, added by hand (a device that takes no password
        // logins): then the key it shows is trusted as it would be at a login, and it is ready.
        let known = path(&format!("first-{ip}"));
        let _ = std::fs::write(&known, format!("{line}\n"));
        let mut cmd = Command::new("ssh");
        cmd.args(["-F", "/dev/null", "-o", "BatchMode=yes", "-o", "IdentitiesOnly=yes", "-o", "StrictHostKeyChecking=yes", "-o", "ConnectTimeout=6", "-o", "LogLevel=ERROR"]);
        cmd.arg("-i").arg(path("id_ed25519")).arg("-o").arg(format!("UserKnownHostsFile={}", known.display())).arg(format!("{user}@{ip}")).arg("true");
        let said = output(&mut cmd, None);
        let _ = std::fs::remove_file(&known);
        if said.as_ref().is_err_and(|e| no_answer(e)) {
            set(shared, ip, |p| p.state = State::Offline);
            return;
        }
        let works = said.is_ok();
        if works && trust(ip, &line).is_ok() {
            match look(ip, &user) {
                Ok(facts) => set(shared, ip, |p| (p.facts, p.state, p.trusted, p.device.user) = (facts, State::Ready, Trust::Same, user)),
                Err(e) => set(shared, ip, |p| p.state = State::Failed(e)),
            }
            return;
        }
    }
    if how != Trust::Same {
        set(shared, ip, |p| p.state = if how == Trust::Different { State::Failed(format!("Its SSH key is not the one the app trusted before. If the device was reinstalled, remove its line from {} and look again.", path("known_hosts").display())) } else { State::NeedsLogin });
        return;
    }
    match look(ip, &user) {
        Ok(facts) => set(shared, ip, |p| (p.facts, p.state, p.device.user) = (facts, State::Ready, user)),
        // A key it trusts already, and no answer: it is off, not missing the app's key.
        Err(e) if no_answer(&e) => set(shared, ip, |p| p.state = State::Offline),
        Err(_) => set(shared, ip, |p| p.state = State::NeedsLogin),
    }
}

/// Starts looking at every device that is to be prepared. Reads only.
pub fn check(devices: &[Device], typed: &str) -> Shared {
    // The app's key exists from the first look on, so that it can also be added by hand.
    let _ = own_key();
    let list: Vec<Prep> = devices
        .iter()
        .map(|d| {
            let state = if d.this {
                State::Skipped("This computer: nothing to prepare.".into())
            } else if !plain_ip(&d.address) {
                State::Failed("Its address is not a plain IPv4 address.".into())
            } else {
                State::Checking
            };
            Prep { device: d.clone(), fingerprint: String::new(), trusted: Trust::Unknown, key_line: String::new(), state, facts: vec![] }
        })
        .collect();
    let shared: Shared = Arc::new(Mutex::new(list));
    for d in devices.iter().filter(|d| !d.this && plain_ip(&d.address)).cloned() {
        let (shared, typed) = (shared.clone(), typed.to_string());
        std::thread::spawn(move || check_one(&shared, &d, &typed));
    }
    shared
}

fn login_one(shared: &Shared, p: &Prep, user: &str, password: &str, own: &str, askpass: &std::path::Path) -> Result<Vec<(String, String)>, String> {
    let ip = p.device.address.as_str();
    let step = |s: &str| set(shared, ip, |p| p.state = State::Working(s.to_string()));
    step("Checking its SSH key");
    let (line, fp) = host_key(ip).ok_or("It does not answer on SSH.")?;
    if fp != p.fingerprint {
        return Err(format!("Its SSH key is not the one shown ({fp}). Nothing was changed; look again."));
    }
    step("Logging in with your password");
    // Only the key just shown is accepted for this one login.
    let known = path(&format!("login-{ip}"));
    std::fs::write(&known, format!("{line}\n")).map_err(|e| e.to_string())?;
    if p.device.kind == "switch" {
        // MikroTik's own way: the key file is copied to the switch and imported for that login.
        let options = |cmd: &mut Command| {
            cmd.args(["-F", "/dev/null", "-o", "ConnectTimeout=8", "-o", "LogLevel=ERROR", "-o", "StrictHostKeyChecking=yes", "-o", "PubkeyAuthentication=no"]);
            cmd.args(["-o", "PreferredAuthentications=password,keyboard-interactive", "-o", "NumberOfPasswordPrompts=1"]);
            cmd.arg("-o").arg(format!("UserKnownHostsFile={}", known.display()));
            cmd.env("SSH_ASKPASS", askpass).env("SSH_ASKPASS_REQUIRE", "force").env("ORBIT_APP_PASSWORD", password);
        };
        let mut copy = Command::new("scp");
        options(&mut copy);
        copy.arg(path("id_ed25519.pub")).arg(format!("{user}@{ip}:orbit-app.pub"));
        let mut import = Command::new("ssh");
        options(&mut import);
        import.arg(format!("{user}@{ip}")).arg(format!("/user ssh-keys import public-key-file=orbit-app.pub user={user}"));
        let said = output(&mut copy, None).and_then(|_| output(&mut import, None));
        let _ = std::fs::remove_file(&known);
        said.map_err(|e| if e.contains("Permission denied") { "It did not accept that login and password.".to_string() } else { format!("The switch did not take the key: {e}") })?;
        step("Trusting its key");
        trust(ip, &line)?;
        let facts = output(ssh(ip, user).arg(SWITCH_LOOK), None).map(|t| switch_facts(&t)).map_err(|e| format!("The key was imported, but logging in with it failed: {e}"))?;
        return if facts.is_empty() { Err("It answered, but not like a MikroTik switch: only RouterOS is supported so far.".into()) } else { Ok(facts) };
    }
    let key = own.split_whitespace().nth(1).unwrap_or("");
    let add = format!("umask 077; mkdir -p ~/.ssh && touch ~/.ssh/authorized_keys && (grep -qF '{key}' ~/.ssh/authorized_keys || printf '%s\\n' '{own}' >> ~/.ssh/authorized_keys)");
    let mut cmd = Command::new("ssh");
    cmd.args(["-F", "/dev/null", "-o", "ConnectTimeout=8", "-o", "LogLevel=ERROR", "-o", "StrictHostKeyChecking=yes", "-o", "PubkeyAuthentication=no"]);
    cmd.args(["-o", "PreferredAuthentications=password,keyboard-interactive", "-o", "NumberOfPasswordPrompts=1"]);
    cmd.arg("-o").arg(format!("UserKnownHostsFile={}", known.display())).arg(format!("{user}@{ip}")).arg(add);
    cmd.env("SSH_ASKPASS", askpass).env("SSH_ASKPASS_REQUIRE", "force").env("ORBIT_APP_PASSWORD", password);
    let said = output(&mut cmd, None);
    let _ = std::fs::remove_file(&known);
    // ssh names the ways the device offers: one that lists no password way takes none at all.
    said.map_err(|e| {
        if e.contains("Permission denied (") && !e.contains("password") && !e.contains("keyboard-interactive") {
            "It takes no password logins at all, only keys.".to_string()
        } else if e.contains("Permission denied") {
            "It did not accept that login and password.".to_string()
        } else {
            format!("Login failed: {e}")
        }
    })?;
    step("Trusting its key");
    trust(ip, &line)?;
    step("Looking it over");
    look(ip, user).map_err(|e| format!("The app's key was added, but logging in with it failed: {e}"))
}

/// The ways this computer itself already reaches an address over SSH: the names in the user's
/// own SSH settings that lead there, each with the login it uses, then the plain address with
/// the login typed. Reading only.
pub fn own_routes(ip: &str, typed: &str, key: &str) -> Vec<(String, String)> {
    let home = std::env::var("HOME").unwrap_or_default();
    let config = std::fs::read_to_string(format!("{home}/.ssh/config")).unwrap_or_default();
    let names = config.lines().map(str::trim).filter(|l| l.len() > 5 && l[..5].eq_ignore_ascii_case("host ")).flat_map(|l| l[5..].split_whitespace()).filter(|n| !n.contains(['*', '?', '!']) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)));
    let mut routes: Vec<(String, String)> = vec![];
    for name in names.take(200) {
        let Ok(said) = output(Command::new("ssh").args(["-G", name]), None) else { continue };
        let field = |k: &str| said.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").trim().to_string();
        let host = field("hostname ");
        // The same device under another address (a Tailscale one, a name): this computer already
        // knows that address by the very SSH key the device showed.
        let same = host == ip || (key.len() > 20 && !host.is_empty() && output(Command::new("ssh-keygen").args(["-F", &host]), None).is_ok_and(|known| known.contains(key)));
        if same && !routes.iter().any(|(n, _)| n == name) {
            routes.push((name.to_string(), field("user ")));
        }
    }
    // Then the plain address: with the typed login, and with this computer's own login name.
    let me = std::env::var("USER").unwrap_or_default();
    for user in [typed, me.as_str()] {
        if safe_user(user) && !routes.iter().any(|(n, _)| *n == format!("{user}@{ip}")) {
            routes.push((format!("{user}@{ip}"), user.to_string()));
        }
    }
    routes
}

fn own_one(shared: &Shared, p: &Prep, typed: &str, own: &str) -> Result<(String, Vec<(String, String)>, String), String> {
    let ip = p.device.address.as_str();
    let step = |s: &str| set(shared, ip, |p| p.state = State::Working(s.to_string()));
    step("Trying this computer's own access");
    let (line, fp) = host_key(ip).ok_or("It does not answer on SSH.")?;
    if fp != p.fingerprint {
        return Err(format!("Its SSH key is not the one shown ({fp}). Nothing was changed; look again."));
    }
    let key = own.split_whitespace().nth(1).unwrap_or("");
    let add = format!("umask 077; mkdir -p ~/.ssh && touch ~/.ssh/authorized_keys && (grep -qF '{key}' ~/.ssh/authorized_keys || printf '%s\\n' '{own}' >> ~/.ssh/authorized_keys)");
    let mut tried: Vec<String> = vec![];
    for (target, user) in own_routes(ip, typed, blob(&line)) {
        tried.push(target.clone());
        if p.device.kind == "switch" {
            // No key of the app goes onto a switch this way: the way itself is remembered.
            let facts = output(own_ssh(&target).arg(SWITCH_LOOK), None).map(|t| switch_facts(&t)).unwrap_or_default();
            if !facts.is_empty() {
                return Ok((String::new(), facts, target));
            }
            continue;
        }
        // The user's own settings and keys, and no question asked: it works or it does not.
        if output(Command::new("ssh").args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=6", "-o", "LogLevel=ERROR", &target, &add]), None).is_ok() {
            let user = if user.is_empty() { std::env::var("USER").unwrap_or_default() } else { user };
            step("Trusting its key");
            trust(ip, &line)?;
            step("Looking it over");
            return look(ip, &user).map(|facts| (user, facts, String::new())).map_err(|e| format!("The app's key was added, but logging in with it failed: {e}"));
        }
    }
    Err(format!("This computer could not log in to it by itself (tried: {}). If you log in to it under another name, type that login and press the button again.", if tried.is_empty() { "nothing, no login name is known".to_string() } else { tried.join(", ") }))
}

/// For every waiting device: the app's key is added through this computer's own SSH access.
/// The devices that still wait for a login: all of them, or the one named.
fn waiting(shared: &Shared, only: Option<&str>) -> Vec<Prep> {
    shared.lock().unwrap().iter().filter(|p| only.is_none_or(|ip| p.device.address == ip)).filter(|p| matches!(p.state, State::NeedsLogin | State::Failed(_)) && !p.fingerprint.is_empty() && p.trusted != Trust::Different).cloned().collect()
}

pub fn own(shared: &Shared, typed: String, only: Option<&str>) {
    let waiting = waiting(shared, only);
    let Ok(key) = own_key() else { return };
    for p in waiting {
        let (shared, typed, key) = (shared.clone(), typed.clone(), key.clone());
        set(&shared, &p.device.address, |p| p.state = State::Working("Starting".into()));
        std::thread::spawn(move || match own_one(&shared, &p, &typed, &key) {
            Ok((user, facts, way)) => set(&shared, &p.device.address, |q| (q.facts, q.state, q.trusted, q.device.user, q.device.own) = (facts, State::Ready, Trust::Same, user, way)),
            Err(e) => set(&shared, &p.device.address, |q| q.state = State::Failed(e)),
        });
    }
}

/// Logs in once on every device that still needs it and adds the app's key there.
/// The password is passed to ssh for these logins and not kept.
pub fn login(shared: &Shared, user: String, password: String, only: Option<&str>) {
    let waiting = waiting(shared, only);
    // The key and the small password program are made once, before the logins run side by side.
    let ready = own_key().and_then(|k| askpass().map(|a| (k, a)));
    let (own, askpass) = match ready {
        Ok(pair) if safe_user(&user) => pair,
        other => {
            let why = other.err().unwrap_or_else(|| "That login name has unusual characters.".into());
            for p in &waiting {
                set(shared, &p.device.address, |p| p.state = State::Failed(why.clone()));
            }
            return;
        }
    };
    for p in waiting {
        let (shared, user, password, own, askpass) = (shared.clone(), user.clone(), password.clone(), own.clone(), askpass.clone());
        set(&shared, &p.device.address, |p| p.state = State::Working("Starting".into()));
        std::thread::spawn(move || match login_one(&shared, &p, &user, &password, &own, &askpass) {
            Ok(facts) => set(&shared, &p.device.address, |q| (q.facts, q.state, q.trusted, q.device.user) = (facts, State::Ready, Trust::Same, user)),
            // A device that would not take the password may take keys only: the access this
            // computer already has to it is tried before giving up.
            // This computer's own access is tried by itself only when the device takes no password
            // at all; after a wrong password it would only add connections a firewall may count.
            Err(first) if !first.contains("keys") => set(&shared, &p.device.address, |q| q.state = State::Failed(first)),
            Err(first) => match own_one(&shared, &p, &user, &own) {
                Ok((user, facts, way)) => set(&shared, &p.device.address, |q| (q.facts, q.state, q.trusted, q.device.user, q.device.own) = (facts, State::Ready, Trust::Same, user, way)),
                Err(second) => set(&shared, &p.device.address, |q| q.state = State::Failed(if first.contains("keys") { second } else { first })),
            },
        });
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_switch_has_a_web_page_while_webfig_is_on() {
        let on = "0 name=www port=80 proto=tcp available-from=10.0.0.2/32 vrf=main max-sessions=20\r\n\r\n";
        assert_eq!(super::switch_web_facts(on), vec![("web".to_string(), "80".to_string())]);
        assert_eq!(super::switch_web_facts("\r\n"), vec![]);
    }

    use super::*;

    #[test]
    fn the_look_ends_well_on_a_device_without_vade_or_saved_prompts() {
        // A storage box or the head has no ~/.vade/cache/prefix: the look must not end in an
        // error there, or the app takes it for a refused login.
        let home = std::env::temp_dir().join(format!("orbit-look-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let out = Command::new("bash").arg("-c").arg(LOOK).env("HOME", &home).output().unwrap();
        let _ = std::fs::remove_dir_all(&home);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert!(String::from_utf8_lossy(&out.stdout).contains("host="));
    }

    #[test]
    fn saved_prompts_are_trimmed_or_cleared_by_vade_itself() {
        let home = std::env::temp_dir().join(format!("orbit-cache-{}", std::process::id()));
        let bin = home.join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("vade"), "#!/bin/sh\necho \"vade $*\"\n").unwrap();
        Command::new("chmod").arg("755").arg(bin.join("vade")).status().unwrap();
        let run = |what: &str, home: &std::path::Path| {
            let out = Command::new("bash").arg("-c").arg(cache_script(what)).env("HOME", home).output().unwrap();
            (out.status.success(), String::from_utf8_lossy(&out.stdout).trim().to_string(), String::from_utf8_lossy(&out.stderr).trim().to_string())
        };
        assert_eq!(run("clear --yes", &home), (true, "vade cache clear --yes".into(), String::new()));
        assert_eq!(run("prune", &home), (true, "vade cache prune".into(), String::new()));
        // A device without Vade: said, and a failure.
        let (ok, _, said) = run("prune", &std::env::temp_dir().join("orbit-no-such-home"));
        assert!(!ok && said == "Vade is not installed there.");
        let _ = std::fs::remove_dir_all(&home);
    }

    // The scripts under test run on Linux (the head, the Sparks) and use GNU tools.
    #[cfg(target_os = "linux")]
    #[test]
    fn saved_prompts_are_read_from_vades_own_count_with_its_limit() {
        let home = std::env::temp_dir().join(format!("orbit-look-cache-{}", std::process::id()));
        let bin = home.join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let look = |home: &std::path::Path| {
            let out = Command::new("bash").arg("-c").arg(LOOK).env("HOME", home).output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.starts_with("prompts")).map(str::to_string).collect::<Vec<_>>()
        };
        // Vade 0.4.2 on a Spark, as `vade cache status --json` answers there (one line).
        let said = r#"{"schema":"vade.cache.v1","action":"status","dry_run":false,"path":"/h/.vade/cache/prefix","total_bytes":1135318657287,"global_budget_bytes":68719476736,"machines":[{"name":"this computer","total_bytes":1135318657287,"files":1546,"budget_bytes":68719476736,"error":null}]}"#;
        std::fs::write(bin.join("vade"), format!("#!/bin/sh\n[ \"$1 $2\" = 'cache status' ] && echo '{said}'\n")).unwrap();
        Command::new("chmod").arg("755").arg(bin.join("vade")).status().unwrap();
        assert_eq!(look(&home), ["prompts=1057", "prompts_limit=64"]);
        // An older Vade without `vade cache`: the folder's size, no limit.
        std::fs::write(bin.join("vade"), "#!/bin/sh\necho 'unknown command' >&2; exit 2\n").unwrap();
        std::fs::create_dir_all(home.join(".vade/cache/prefix")).unwrap();
        assert_eq!(look(&home), ["prompts=0"]);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_device_that_does_not_answer_at_all_is_offline_not_waiting_for_a_login() {
        // As ssh says it, from here or from the head.
        assert!(no_answer("ssh: connect to host 192.168.178.38 port 22: No route to host"));
        assert!(no_answer("ssh: connect to host 10.0.0.5 port 22: Connection timed out"));
        assert!(no_answer("ssh: connect to host 10.0.0.5 port 22: Host is down"));
        // On, but its SSH not started yet, or the key not there: not offline.
        assert!(!no_answer("ssh: connect to host 10.0.0.5 port 22: Connection refused"));
        assert!(!no_answer("s0nny@10.0.0.5: Permission denied (publickey)."));
        assert!(!no_answer("Host key verification failed."));
    }

    #[test]
    fn names_and_addresses_are_checked() {
        assert!(safe_user("owner") && safe_user("first.last") && !safe_user("a b") && !safe_user("-x") && !safe_user("a;b"));
        assert!(plain_ip("192.168.1.20") && !plain_ip("192.168.1") && !plain_ip("host") && !plain_ip("1.2.3.999"));
    }

    #[test]
    fn a_device_that_refused_is_left_alone_for_a_while() {
        if std::env::var_os("XDG_RUNTIME_DIR").is_none() {
            return;
        }
        let ip = "10.255.255.254";
        assert!(held_off(ip).is_none());
        refused(ip);
        assert!(held_off(ip).is_some_and(|left| left > 30 && left <= HOLD_OFF));
        // Nothing is even started towards it meanwhile.
        let said = output(&mut ssh(ip, "nobody").arg("true"), None);
        assert!(said.is_err_and(|e| e.contains("waits")));
        std::fs::remove_file(hold_file(ip).unwrap()).unwrap();
    }

    #[test]
    fn the_look_over_is_a_valid_script() {
        let ok = Command::new("sh").args(["-n", "-c", LOOK]).status().unwrap();
        assert!(ok.success());
    }
}
