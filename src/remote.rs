//! Remote access: the model the rack runs, for other computers, the way the first Orbit's hub
//! offered it. A small gateway (`spark/gateway.py`) runs on the head as the owner's own service
//! (no root) and passes requests to Vade's engine there, only with the rack's key. It listens on
//! the head's Tailscale address (reachable from anywhere in the tailnet; Tailscale's own rules
//! let it past the head's firewall) or on its address at home (the head's firewall has to let
//! the home network in: the app does that with the owner's password, once). It keeps running
//! when this app is closed or this computer is off.

use crate::engine::on_head;
use crate::prep::output;
use crate::rack::Device;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SCRIPT: &str = include_str!("spark/gateway.py");
pub const PORT: u16 = 18181;
const UNIT_NAME: &str = "orbit-app-gateway.service";

fn unit(listen: &str, port: u16, engine: (&str, u16)) -> String {
    format!(
        "[Unit]\nDescription=Orbit app: the rack's model for other computers, behind a key\nAfter=network-online.target tailscaled.service\n\n[Service]\nExecStart=/usr/bin/env python3 %h/.orbit-app/gateway.py {listen} {port} {} {}\nRestart=always\nRestartSec=10\n\n[Install]\nWantedBy=default.target\n",
        engine.0, engine.1
    )
}

/// What the head says about its remote access.
#[derive(Clone, Debug, Default)]
pub struct Remote {
    pub looking: bool,
    /// Remote access is on (the door listens beyond the head), and the door runs at all (it also
    /// counts the tokens live, on the head itself).
    pub on: bool,
    pub door: bool,
    /// Where it listens, and the key it asks for.
    pub listen: String,
    pub port: u16,
    pub key: String,
    /// The head's Tailscale address (empty: Tailscale is not on the head).
    pub tailscale: String,
    /// The head has python3 (the gateway needs it).
    pub python: bool,
    /// The head's firewall is ufw and it is on; and whether it lets the gateway's port in.
    pub firewall: bool,
    pub firewall_open: bool,
    /// Whether the gateway answers from this computer: the models it serves, or why not.
    pub answers: Option<Result<String, String>>,
    pub doing: Option<String>,
    pub said: Option<String>,
}

impl Remote {
    pub fn url(&self) -> String {
        format!("http://{}:{}/v1", self.listen, self.port)
    }
}

pub type Shared = Arc<Mutex<Remote>>;

const ASK: &str = r#"systemctl --user is-active orbit-app-gateway.service 2>/dev/null | sed "s/^/active=/"
sed -n 's/^ExecStart=.*gateway.py \([^ ]*\) \([0-9]*\) .*/listen=\1\nport=\2/p' ~/.config/systemd/user/orbit-app-gateway.service 2>/dev/null
sed -n 's/^ExecStart=.*gateway.py [^ ]* [0-9]* \([^ ]*\) \([0-9]*\).*/engine=\1:\2/p' ~/.config/systemd/user/orbit-app-gateway.service 2>/dev/null
echo "version=$(sed -n 's/^DOOR = \([0-9]*\).*/\1/p' ~/.orbit-app/gateway.py 2>/dev/null)"
curl -s -m 1 http://127.0.0.1:18181/orbit/live 2>/dev/null | grep -q '"streams": \[\]' && echo idle=1
echo "key=$(cat ~/.orbit-app/gateway.key 2>/dev/null)"
t=$(tailscale ip -4 2>/dev/null | head -1); echo "tailscale=$t"
command -v python3 >/dev/null 2>&1 && echo python=1
if command -v ufw >/dev/null 2>&1 && systemctl is-active -q ufw 2>/dev/null; then echo firewall=1; grep -q -- "--dport 18181 " /etc/ufw/user.rules 2>/dev/null && echo firewall_open=1; fi
true"#;

/// Asks the gateway from this computer, with the key: the models it serves, or why not.
pub fn check(url: &str, key: &str) -> Result<String, String> {
    let r = ureq::get(&format!("{url}/models")).set("Authorization", &format!("Bearer {key}")).timeout(Duration::from_secs(4)).call();
    match r {
        Ok(resp) => {
            let v: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
            let names: Vec<String> = v["data"].as_array().map(|a| a.iter().filter_map(|m| m["id"].as_str().map(str::to_string)).collect()).unwrap_or_default();
            Ok(if names.is_empty() { "answers; no model listed".into() } else { names.join(", ") })
        }
        Err(ureq::Error::Status(503, _)) => Ok("answers; no model is running right now".into()),
        Err(ureq::Error::Status(401, _)) => Err("it answers, but refuses this key".into()),
        Err(ureq::Error::Status(code, _)) => Err(format!("it answered with {code}")),
        Err(e) => Err(if e.to_string().contains("timed out") { "no answer from here (a firewall, or this computer is not in that network)".into() } else { format!("no answer from here: {e}") }),
    }
}

fn read(shared: &Shared, head: &Device) {
    let said = output(&mut on_head(head, ASK), None).unwrap_or_default();
    let field = |k: &str| said.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").trim().to_string();
    let mut r = shared.lock().unwrap().clone();
    r.door = said.lines().any(|l| l.trim() == "active=active");
    r.listen = field("listen=");
    r.on = r.door && !r.listen.is_empty() && r.listen != "-";
    r.port = field("port=").parse().unwrap_or(PORT);
    r.key = field("key=");
    r.tailscale = field("tailscale=");
    r.python = said.contains("python=1");
    r.firewall = said.contains("firewall=1");
    r.firewall_open = said.contains("firewall_open=1");
    r.answers = (r.on && !r.key.is_empty() && !r.listen.is_empty()).then(|| check(&r.url(), &r.key));
    r.looking = false;
    *shared.lock().unwrap() = r;
}

/// Starts looking at the head's remote access (reads only).
pub fn look(head: &Device) -> Shared {
    let shared: Shared = Arc::new(Mutex::new(Remote { looking: true, ..Remote::default() }));
    let (out, head) = (shared.clone(), head.clone());
    std::thread::spawn(move || read(&out, &head));
    shared
}

fn job(shared: &Shared, head: &Device, what: &str, work: impl FnOnce() -> Result<String, String> + Send + 'static) {
    {
        let mut r = shared.lock().unwrap();
        (r.doing, r.said) = (Some(what.to_string()), None);
    }
    // Each change to the head's remote access is in the app's log: what was asked, and how it ended.
    crate::note::note(&format!("remote access: {what}"));
    let (shared, head) = (shared.clone(), head.clone());
    std::thread::spawn(move || {
        let said = work();
        // The gateway needs a moment to listen after a (re)start.
        std::thread::sleep(Duration::from_millis(1500));
        read(&shared, &head);
        let said = match said {
            Ok(text) => text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("Done.").trim().to_string(),
            Err(e) => e,
        };
        crate::note::note(&format!("remote access: {said}"));
        let mut r = shared.lock().unwrap();
        r.doing = None;
        r.said = Some(said);
    });
}

/// A new random key, as 40 hexadecimal letters.
pub fn new_key() -> String {
    use std::io::Read;
    let mut b = [0u8; 20];
    let _ = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b));
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn plain(s: &str) -> bool {
    s == "-" || !s.is_empty() && s.len() < 64 && s.bytes().all(|b| b.is_ascii_hexdigit() || b".:".contains(&b))
}

/// Puts the gateway on the head (or moves it to another address) and starts it. The key is the
/// one there, or a new one. Vade's engine is asked at `engine` on the head.
pub fn install(shared: &Shared, head: &Device, listen: String, engine: (String, u16)) {
    if !plain(&listen) || !plain(&engine.0) {
        shared.lock().unwrap().said = Some("The address to listen on is not a plain address.".into());
        return;
    }
    let h = head.clone();
    let word = if listen == "-" { "Switching remote access off" } else { "Switching remote access on" };
    job(shared, head, word, move || put_up(&h, &listen, &engine));
}

/// The gateway written to the head, listening at `listen` ("-": the head itself only), and (re)started.
fn put_up(h: &Device, listen: &str, engine: &(String, u16)) -> Result<String, String> {
    let put = |file: &str, body: &str| output(&mut on_head(h, &format!("mkdir -p ~/.orbit-app ~/.config/systemd/user && cat > {file}")), Some(body.as_bytes()));
    put("~/.orbit-app/gateway.py", SCRIPT)?;
    put("~/.config/systemd/user/orbit-app-gateway.service", &unit(listen, PORT, (&engine.0, engine.1)))?;
    // The key goes through standard input, never on a command line others can read.
    output(&mut on_head(h, "umask 077; mkdir -p ~/.orbit-app; [ -s ~/.orbit-app/gateway.key ] || cat > ~/.orbit-app/gateway.key"), Some(new_key().as_bytes()))?;
    output(&mut on_head(h, &format!("systemctl --user daemon-reload && systemctl --user enable {UNIT_NAME} >/dev/null 2>&1 && systemctl --user restart {UNIT_NAME} 2>&1 && {{ {}; echo \"{}\"; }}", crate::uninstall::LINGER, if listen == "-" { "Only this rack's head reaches the door now: remote access is off, the live count goes on." } else { "Remote access is on." })), None)
}

/// Remote access off: the door listens on the head itself only (it keeps counting the tokens).
pub fn remove(shared: &Shared, head: &Device, engine: (String, u16)) {
    install(shared, head, "-".into(), engine);
}

/// Orbit's door on the head, for the live count, only where it does not run: a door that runs is
/// left as it is (also its remote access, and the answers going through it), and one that stopped
/// starts again where it listened. Only a head without it gets the door on the head itself.
pub fn door(shared: &Shared, head: &Device, engine: (String, u16)) {
    if !plain(&engine.0) {
        return;
    }
    let h = head.clone();
    job(shared, head, "Setting up the live count", move || {
        let said = output(&mut on_head(&h, ASK), None)?;
        let (running, listen) = door_there(&said);
        if running {
            return Ok("Orbit's door already runs on the head: nothing changed.".into());
        }
        put_up(&h, &listen, &engine)
    });
}

/// From the head's answer to `ASK`: whether the door runs, and where a new one listens (where the
/// one there listened, else the head itself only).
fn door_there(said: &str) -> (bool, String) {
    let running = said.lines().any(|l| l.trim() == "active=active");
    let listen = said.lines().find_map(|l| l.strip_prefix("listen=")).map(str::trim).filter(|l| !l.is_empty() && plain(l)).unwrap_or("-");
    (running, listen.to_string())
}

/// This app's door: its `DOOR` version line.
fn version() -> u32 {
    SCRIPT.lines().find_map(|l| l.strip_prefix("DOOR = ")).and_then(|v| v.split_whitespace().next()?.parse().ok()).unwrap_or(0)
}

/// What to do about the door on the head, from its answer to `ASK`.
#[derive(Debug, PartialEq)]
enum Renewal {
    /// None runs, or it is this app's own.
    Nothing,
    /// One from an older Orbit runs and no answer goes through it: put up anew where it listened,
    /// asking the same engine.
    Now(String, (String, u16)),
    /// One from an older Orbit runs, but answers go through it now (or its settings are not
    /// plain): later.
    Later,
}

fn renewal(said: &str) -> Renewal {
    let (running, listen) = door_there(said);
    let field = |k: &str| said.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").trim().to_string();
    if !running || field("version=").parse::<u32>().unwrap_or(0) >= version() {
        return Renewal::Nothing;
    }
    let engine = field("engine=");
    let engine = engine.rsplit_once(':').and_then(|(h, p)| Some((h.to_string(), p.parse::<u16>().ok()?))).filter(|(h, _)| plain(h));
    match engine {
        Some(engine) if said.lines().any(|l| l.trim() == "idle=1") => Renewal::Now(listen, engine),
        _ => Renewal::Later,
    }
}

/// The head's door is kept this app's own: one from an older Orbit is put up anew (where it
/// listened, with its key) once no answer goes through it. Asked at most once at a time; once it
/// is current, not again while the app runs.
pub fn keep_current(head: &Device) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static CURRENT: AtomicBool = AtomicBool::new(false);
    static ASKING: AtomicBool = AtomicBool::new(false);
    if CURRENT.load(Ordering::Acquire) || ASKING.swap(true, Ordering::AcqRel) {
        return;
    }
    let h = head.clone();
    std::thread::spawn(move || {
        let done = match output(&mut on_head(&h, ASK), None).map(|said| renewal(&said)) {
            Ok(Renewal::Nothing) => true,
            Ok(Renewal::Now(listen, engine)) => {
                let said = put_up(&h, &listen, &engine);
                crate::note::note(&format!("remote access: the door from an older Orbit put up anew: {}", said.as_deref().unwrap_or_else(|e| e).trim()));
                said.is_ok()
            }
            Ok(Renewal::Later) | Err(_) => false,
        };
        CURRENT.store(done, Ordering::Release);
        ASKING.store(false, Ordering::Release);
    });
}

/// A new key: the old one stops working at once (the gateway reads the key on each connection).
pub fn renew(shared: &Shared, head: &Device) {
    let h = head.clone();
    job(shared, head, "Making a new key", move || output(&mut on_head(&h, "umask 077; mkdir -p ~/.orbit-app; cat > ~/.orbit-app/gateway.key.new && mv -f ~/.orbit-app/gateway.key.new ~/.orbit-app/gateway.key && echo \"A new key. The old one no longer works.\""), Some(new_key().as_bytes())));
}

/// Lets the home network in through the head's firewall (ufw), for the gateway's port only,
/// with the owner's password (used once, not kept).
pub fn open_firewall(shared: &Shared, head: &Device, password: String) {
    let net = head.address.rsplit_once('.').map(|(a, _)| format!("{a}.0/24")).unwrap_or_default();
    if !plain(&head.address) || net.is_empty() {
        return;
    }
    let (h, listen) = (head.clone(), head.address.clone());
    job(shared, head, "Opening the firewall for the local network", move || {
        output(&mut on_head(&h, &format!("sudo -S -p '' ufw allow proto tcp from {net} to {listen} port {PORT} comment orbit-remote-access 2>&1 && echo \"The local network can reach port {PORT} now.\"")), Some(format!("{password}\n").as_bytes()))
            .map_err(|e| if e.contains("incorrect password") || e.contains("try again") { "sudo did not accept that password.".to_string() } else { e })
    });
}

/// Another computer's way to the gateway, kept by `orbit connect URL KEY` where no rack is set up.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default)]
pub struct Saved {
    pub url: String,
    pub key: String,
}

pub fn saved() -> Option<Saved> {
    toml::from_str(&std::fs::read_to_string(crate::rack::folder().join("remote.toml")).ok()?).ok()
}

/// `orbit connect URL KEY`: checks and keeps the way, for `orbit code` on this computer.
pub fn connect_cmd(url: &str, key: &str) -> i32 {
    let url = url.trim_end_matches('/').to_string();
    let url = if url.ends_with("/v1") { url } else { format!("{url}/v1") };
    if !url.starts_with("http://") && !url.starts_with("https://") || key.is_empty() {
        eprintln!("Usage: orbit connect http://ADDRESS:{PORT}/v1 KEY (both are shown under Remote access on the rack page).");
        return 2;
    }
    match check(&url, key) {
        Ok(models) => println!("It answers: {models}."),
        // A refused key is not kept: it would never work.
        Err(e) if e.contains("refuses this key") => {
            eprintln!("The rack answers, but does not accept this key: check it (Remote access on the rack page shows it).");
            return 1;
        }
        Err(e) => eprintln!("Saved anyway: {e}. It will be used once the rack answers."),
    }
    use std::os::unix::fs::OpenOptionsExt;
    let file = crate::rack::folder().join("remote.toml");
    let _ = std::fs::create_dir_all(crate::rack::folder());
    let text = toml::to_string(&Saved { url, key: key.to_string() }).unwrap_or_default();
    let written = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&file).and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()));
    match written {
        Ok(()) => {
            println!("Kept in {}. `orbit code` on this computer uses it now.", file.display());
            0
        }
        Err(e) => {
            eprintln!("Could not write {}: {e}", file.display());
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_live_count_never_takes_remote_access_away() {
        assert_eq!(door_there("active=active\nlisten=100.1.2.3\nport=18181\n"), (true, "100.1.2.3".to_string()));
        assert_eq!(door_there("active=inactive\nlisten=100.1.2.3\nport=18181\n"), (false, "100.1.2.3".to_string()));
        assert_eq!(door_there("active=inactive\nkey=\n"), (false, "-".to_string()));
        assert_eq!(door_there("active=failed\nlisten=-\n"), (false, "-".to_string()));
    }

    #[test]
    fn the_gateway_and_its_unit_are_sound() {
        assert!(std::process::Command::new("python3").args(["-c", &format!("import ast; ast.parse(open('{}/src/spark/gateway.py').read())", env!("CARGO_MANIFEST_DIR"))]).status().unwrap().success());
        assert!(std::process::Command::new("bash").args(["-n", "-c", ASK]).status().unwrap().success());
        assert!(unit("100.1.2.3", PORT, ("127.0.0.1", 18080)).contains("gateway.py 100.1.2.3 18181 127.0.0.1 18080"));
        assert_eq!(new_key().len(), 40);
        assert!(plain("100.64.0.7") && !plain("1.2.3.4; rm"));
    }

    #[test]
    fn a_door_from_an_older_orbit_is_put_up_anew_when_no_answer_goes_through_it() {
        assert_eq!(version(), 3);
        let old = "active=active\nlisten=100.1.2.3\nport=18181\nengine=127.0.0.1:18080\nversion=\n";
        assert_eq!(renewal(&format!("{old}idle=1\n")), Renewal::Now("100.1.2.3".into(), ("127.0.0.1".into(), 18080)));
        assert_eq!(renewal(old), Renewal::Later);
        // The door of Orbit 0.1.32 (it renamed the model itself): put up anew too.
        assert_eq!(renewal("active=active\nlisten=100.1.2.3\nengine=127.0.0.1:18080\nversion=2\nidle=1\n"), Renewal::Now("100.1.2.3".into(), ("127.0.0.1".into(), 18080)));
        assert_eq!(renewal("active=active\nlisten=-\nengine=127.0.0.1:18080\nversion=3\nidle=1\n"), Renewal::Nothing);
        assert_eq!(renewal("active=inactive\nlisten=100.1.2.3\nversion=\nidle=1\n"), Renewal::Nothing);
        assert_eq!(renewal("active=active\nlisten=-\nengine=1.2.3.4; rm:80\nversion=1\nidle=1\n"), Renewal::Later);
    }

    #[test]
    fn the_door_passes_any_model_name_on_and_waits_through_a_switch() {
        let dir = env!("CARGO_MANIFEST_DIR");
        let ok = std::process::Command::new("python3").args(["-I", &format!("{dir}/src/spark/gateway_test.py"), &format!("{dir}/src/spark/gateway.py")]).status().unwrap().success();
        assert!(ok);
    }
}
