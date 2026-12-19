//! What the owner declared: which devices belong to the rack, what each one is, which one runs
//! it, and over which network the app reaches it. Kept in the app's own folder,
//! `~/.config/orbit-app/` (never `~/.vade` or `~/.config/vade`: those are Vade's).

use crate::scan::{Found, Kind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The program's name where a file, folder or command needs one. On screen it is "Orbit".
pub const APP: &str = "orbit-app";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Device {
    pub name: String,
    pub address: String,
    pub mac: String,
    /// spark, storage, switch or computer.
    pub kind: String,
    /// The computer the app ran on when this was written.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub this: bool,    /// The login the app's key was added for, once the device is prepared.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub user: String,
    /// Storage only: how the head types it after `ssh`, and the folder that holds the models
    /// there (as `<folder>/<publisher>/<model>`), so weights can be copied instead of downloaded.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ssh: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub models: String,
    /// How this computer itself already gets in (a name from its own `~/.ssh/config`, or a
    /// login@address), for a device the app's key cannot be added to.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub own: String,
    /// What it looks like, as the device itself says once it is prepared (laptop, mac, desktop).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub drawing: String,
}

/// What the owner pays for power, to turn kWh into money.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Energy {
    /// The price of one kWh, in the currency below (0: not said yet).
    #[serde(default)]
    pub price: f32,
    /// "EUR" or "USD".
    #[serde(default)]
    pub currency: String,
    /// Watts for everything the Sparks' own reading does not cover (switch, storage, the head,
    /// the Sparks' other parts): the owner's estimate.
    #[serde(default)]
    pub other_watts: f32,
}

impl Energy {
    pub fn sign(&self) -> &'static str {
        if self.currency == "USD" { "$" } else { "€" }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Rack {
    /// Where the head's remote access (the gateway, see `remote`) can be reached from: "local"
    /// (the local network) or "tailscale". Before `way` was kept, it also said how this app
    /// reaches the rack.
    pub network: String,
    /// How this computer reaches the rack: "auto" (the local network when this computer is in
    /// it, Tailscale when it is not), "local" or "tailscale" (Tailscale always). Kept on this
    /// computer only; nothing on the head changes. Empty: as `network` said (see `mode`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub way: String,
    /// The address of the device that runs the rack (Vade's controller).
    pub head: String,
    #[serde(default)]
    pub energy: Energy,
    /// The head's Tailscale address, as the head says it (empty: not known, or no Tailscale there).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub head_tailscale: String,
    /// The head's remote access as it was found last: where it answers and its key (see `remote`).
    #[serde(default, skip_serializing_if = "Access::is_off")]
    pub remote: Access,
    pub device: Vec<Device>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Access {
    pub url: String,
    pub key: String,
}

impl Rack {
    /// How this computer reaches the rack: "auto", "local" or "tailscale".
    pub fn mode(&self) -> &str {
        match self.way.as_str() {
            "auto" | "local" | "tailscale" => &self.way,
            // A rack from before: Tailscale chosen meant the local network at home, Tailscale away.
            _ if self.network == "tailscale" => "auto",
            _ => "local",
        }
    }
}

impl Access {
    pub fn is_off(&self) -> bool {
        self.url.is_empty()
    }
}

/// How the app gets to a device from where this computer is right now.
#[derive(Clone, Debug, PartialEq)]
pub enum Way {
    /// By its address in the local network.
    Direct,
    /// The head, by its Tailscale address.
    Head(String),
    /// Through the head (its login, Tailscale address and local address), which reaches the
    /// device in the local network.
    Through(String, String, String),
}

/// The way to a device, as `Rack::mode` says. Automatic: this computer looks whether it is in the
/// rack's local network (one of the rack's devices answers at its local address; the head is only
/// pinged, as its firewall may count new connections); if not, the head is reached by its
/// Tailscale address and everything else through it. That answer is kept a minute for every
/// program of the app. Tailscale always: so, wherever this computer is.
pub fn way(address: &str) -> Way {
    let Some(rack) = cached() else { return Way::Direct };
    let mode = rack.mode();
    if mode == "local" || rack.head_tailscale.is_empty() || rack.device.iter().any(|d| d.this && d.address == rack.head) || (mode == "auto" && at_home(&rack)) {
        return Way::Direct;
    }
    if address == rack.head {
        return Way::Head(rack.head_tailscale.clone());
    }
    let user = rack.device.iter().find(|d| d.address == rack.head).map(|d| d.user.clone()).unwrap_or_default();
    if user.is_empty() { Way::Direct } else { Way::Through(user, rack.head_tailscale.clone(), rack.head.clone()) }
}

static KEPT: std::sync::Mutex<Option<(std::time::Instant, Option<Rack>)>> = std::sync::Mutex::new(None);

/// The rack file is read anew at the next connection (its way was just changed).
pub fn forget_cached() {
    *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if let Some(f) = load().and_then(|rack| home_file(&rack.head)) {
        let _ = std::fs::remove_file(f);
    }
}

fn home_file(head: &str) -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_dir()).map(|d| d.join(format!("orbit-app-home-{head}")))
}

/// Whether this computer is in the rack's local network now (kept a minute, see `way`).
pub fn in_local_network() -> Option<bool> {
    cached().map(|r| at_home(&r))
}

/// The rack file, read at most every ten seconds (it is asked for on every connection).
fn cached() -> Option<Rack> {
    use std::time::{Duration, Instant};
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, rack)) = kept.as_ref().filter(|(at, _)| at.elapsed() < Duration::from_secs(10)) {
        let _ = at;
        return rack.clone();
    }
    let file = folder().join("rack.toml");
    let rack = std::fs::read_to_string(file).ok().and_then(|t| toml::from_str::<Rack>(&t).ok());
    *kept = Some((Instant::now(), rack.clone()));
    rack
}

fn at_home(rack: &Rack) -> bool {
    use std::time::Duration;
    let file = home_file(&rack.head);
    if let Some(f) = &file {
        if let Ok(age) = std::fs::metadata(f).and_then(|m| m.modified()).map(|m| m.elapsed().unwrap_or_default()) {
            if age < Duration::from_secs(60) {
                return std::fs::read_to_string(f).unwrap_or_default().trim() == "home";
            }
        }
    }
    // Any device of the rack at its home address, all asked at once: an answer, even a refusal,
    // means home. Not one Spark alone: with the Sparks off this computer would think itself away
    // and look for everything through a head that may be off too. The head is only pinged (its
    // firewall may count new SSH connections).
    let home = std::thread::scope(|s| {
        let asks: Vec<_> = rack
            .device
            .iter()
            .filter(|d| !d.this)
            .map(|d| {
                let (ip, head) = (d.address.clone(), d.address == rack.head);
                s.spawn(move || {
                    let ping = std::process::Command::new("ping").args(["-c", "1", "-W", "1", "-n", "-q", &ip]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
                    ping || (!head && format!("{ip}:22").parse::<std::net::SocketAddr>().ok().is_some_and(|at| match std::net::TcpStream::connect_timeout(&at, Duration::from_millis(900)) {
                        Ok(_) => true,
                        Err(e) => e.kind() == std::io::ErrorKind::ConnectionRefused,
                    }))
                })
            })
            .collect();
        asks.into_iter().any(|a| a.join().unwrap_or(false))
    });
    if let Some(f) = file {
        let _ = std::fs::write(f, if home { "home" } else { "away" });
    }
    home
}

pub fn kind_word(k: Kind) -> &'static str {
    match k {
        Kind::Spark => "spark",
        Kind::Storage => "storage",
        Kind::Switch => "switch",
        Kind::Computer | Kind::Other => "computer",
    }
}

/// The app's folder. `ORBIT_APP_HOME` names another one: a fresh profile, to go through setup
/// as on a first start without touching the real one.
pub fn folder() -> PathBuf {
    if let Some(p) = std::env::var_os("ORBIT_APP_HOME").map(PathBuf::from).filter(|p| p.is_absolute()) {
        return p;
    }
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
    let dir = base.join(APP);
    // The app was called vade-app for a few days: what it kept then moves along, once.
    let before = base.join("vade-app");
    if !dir.exists() && before.join("rack.toml").exists() {
        let _ = std::fs::rename(&before, &dir);
    }
    dir
}

pub fn build(found: &[&Found], roles: &BTreeMap<String, Kind>, head: &str, tailscale: bool) -> Rack {
    Rack {
        network: if tailscale { "tailscale" } else { "local" }.to_string(),
        way: if tailscale { "auto" } else { "local" }.to_string(),
        head: head.to_string(),
        energy: Energy::default(),
        head_tailscale: String::new(),
        remote: Access::default(),
        device: found.iter().map(|f| Device { name: f.name.clone(), address: f.ip.clone(), mac: f.mac.clone(), kind: kind_word(roles.get(&f.ip).copied().unwrap_or(f.kind)).to_string(), this: f.this, user: String::new(), ssh: String::new(), models: String::new(), own: String::new(), drawing: String::new() }).collect(),
    }
}

/// Writes `rack.toml`; an earlier one is kept beside it as `rack.toml.before`.
/// A MikroTik switch's name from its board (`CRS312-4C+8XG` → `MikroTik CRS312`).
pub fn switch_name(board: &str) -> Option<String> {
    let model = board.split(['-', ' ']).next().unwrap_or("").trim();
    (!model.is_empty() && model.chars().all(|c| c.is_ascii_alphanumeric())).then(|| format!("MikroTik {model}"))
}

pub fn save(rack: &Rack) -> Result<PathBuf, String> {
    let dir = folder();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not make {}: {e}", dir.display()))?;
    let file = dir.join("rack.toml");
    if file.exists() {
        let before = dir.join("rack.toml.before");
        let _ = std::fs::copy(&file, &before);
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&before, std::fs::Permissions::from_mode(0o600));
    }
    let text = toml::to_string(rack).map_err(|e| e.to_string())?;
    let new = dir.join("rack.toml.new");
    // It can hold the remote access key: for this user only.
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&new).and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes())).and_then(|_| std::fs::rename(&new, &file)).map_err(|e| format!("Could not write {}: {e}", file.display()))?;
    Ok(file)
}

pub fn load() -> Option<Rack> {
    let file = folder().join("rack.toml");
    let text = std::fs::read_to_string(&file).ok()?;
    match toml::from_str(&text) {
        Ok(rack) => Some(rack),
        Err(e) => {
            // Not a first start: the file is kept aside, so a new setup does not write over it.
            let aside = folder().join(format!("rack.toml.unreadable-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)));
            let _ = std::fs::copy(&file, &aside);
            eprintln!("{} could not be read ({e}); a copy is in {}", file.display(), aside.display());
            None
        }
    }
}

/// Whether Vade's own build runs on this computer: it is published for Linux on arm64 only.
pub fn this_can_run() -> bool {
    cfg!(all(target_os = "linux", target_arch = "aarch64"))
}

/// Whether this computer already drives Sparks with Vade (it has a controller setup of Vade's).
/// Asked while the window waits: a login shell or a `vade` that hangs counts as no after five seconds.
pub fn vade_runs_from_here() -> bool {
    #[cfg(target_os = "linux")]
    let out = std::process::Command::new("timeout").args(["5", "bash", "-lc", "vade config --json 2>/dev/null"]).output();
    #[cfg(not(target_os = "linux"))]
    let out = std::process::Command::new("bash").args(["-lc", "vade config --json 2>/dev/null"]).output();
    out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("\"setup\":\"controller\""))
}

/// This computer's Tailscale address, when Tailscale is up here.
pub fn tailscale_here() -> Option<String> {
    let bin = crate::net::tailscale_bin()?;
    let out = std::process::Command::new(&bin).args(["ip", "-4"]).output().ok()?;
    let ip = String::from_utf8_lossy(&out.stdout).lines().next()?.trim().to_string();
    (out.status.success() && !ip.is_empty()).then_some(ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_computers_way_carries_over_from_before() {
        let mut r = Rack { network: "tailscale".into(), way: String::new(), head: "h".into(), energy: Energy::default(), head_tailscale: String::new(), remote: Access::default(), device: vec![] };
        // Tailscale chosen before meant: Local in the local network, Tailscale elsewhere.
        assert_eq!(r.mode(), "auto");
        r.network = "local".into();
        assert_eq!(r.mode(), "local");
        // Chosen on this computer: the API's network does not change it.
        r.way = "tailscale".into();
        assert_eq!(r.mode(), "tailscale");
        r.network = "tailscale".into();
        assert_eq!(r.mode(), "tailscale");
        r.way = "nonsense".into();
        assert_eq!(r.mode(), "auto");
    }

    #[test]
    fn a_rack_reads_back_as_it_was_written() {
        let rack = Rack { network: "local".into(), way: String::new(), head: "10.0.0.2".into(), energy: Energy::default(), head_tailscale: String::new(), remote: Access::default(), device: vec![Device { name: "spark-a".into(), address: "10.0.0.2".into(), mac: "4c:bb:47:00:00:01".into(), kind: "spark".into(), this: false, user: String::new(), ssh: String::new(), models: String::new(), own: String::new(), drawing: String::new() }] };
        let text = toml::to_string(&rack).unwrap();
        assert_eq!(toml::from_str::<Rack>(&text).unwrap(), rack);
        assert!(!text.contains("this"));
    }
}
