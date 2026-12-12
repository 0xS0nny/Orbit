//! Vade on the rack, done Vade's own way (docs/INSTALL.md): its one-line installer on each
//! Spark, and one device, the head, that reaches the Sparks over SSH and runs Vade's commands.
//! The head is a Spark or any other computer; both are first-class.
//!
//! Reading is free; what changes a device runs only when the owner asks: `install` (Vade's
//! installer on one Spark), `install_head` (Vade's published build on a head that is not a
//! Spark) and `grant` (the head's key onto the Sparks).

use crate::prep::{self, output};
use crate::rack::{Device, Rack};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

/// Vade's installer, as its guide gives it. It asks no questions and needs no sudo.
pub const INSTALLER: &str = "curl -fsSL https://vade.lol/install.sh | sh";
/// What the step before Vade's installer says when the graphics card is in use.
const BUSY: &str = "orbit-app: graphics card in use";
/// Where Vade publishes its builds, and which one is newest.
const BUILDS: &str = "https://dl.vade.lol/vade/main";

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Checking,
    /// Vade is there and is the newest build.
    Current,
    /// Vade is there, an older build.
    Old,
    Missing,
    Working(String),
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Access {
    /// The head itself, or nothing to ask.
    None,
    Checking,
    /// The head reaches it, typing this after `ssh` (a plain `user@address`, or its own alias).
    Yes(String),
    No(String),
    /// Nothing answers the head at its address: it is switched off, or not on the network.
    Off,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub device: Device,
    /// What `vade version` says there, like `vade 0.2.2 (2fb7f35)`.
    pub vade: String,
    /// Programs using its graphics card right now.
    pub busy: u32,
    pub state: State,
    /// Whether the head reaches it over SSH with no password.
    pub access: Access,
}

/// The engine build the head's Vade starts on the Sparks (what `vade install` on the head last
/// staged there), beside the head's own Vade. An update of Vade does not change the first:
/// only `vade install` on the head does.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stage {
    /// The commit the staged engine was built from (Vade's own record of its active generation).
    pub engine: String,
    /// The commit and version of the head's Vade (`vade version --json`).
    pub cli: String,
    pub version: String,
}

impl Stage {
    pub fn behind(&self) -> bool {
        !self.engine.is_empty() && !self.cli.is_empty() && self.engine != self.cli
    }
}

/// The newest published build.
#[derive(Clone, Debug, PartialEq)]
pub struct Latest {
    pub version: String,
    /// The first seven letters of its commit, as `vade version` prints them.
    pub short: String,
    file: String,
    sha256: String,
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub latest: Option<Latest>,
    pub nodes: Vec<Node>,
    pub head: Option<Device>,
    /// Vade on a head that is not a Spark: what is there, its system (`Linux aarch64`), its state.
    pub head_vade: String,
    pub head_system: String,
    pub head_state: Option<State>,
    /// The step the head's access is at while it is being given, and what went wrong if it did.
    pub granting: Option<String>,
    pub grant_error: Option<String>,
    /// What the installs said, line by line, newest last.
    pub log: Vec<String>,
    /// The engine the head starts on the Sparks (none where the head has staged none), whether it
    /// is being looked at, and `vade install` on the head while it runs or when it failed.
    pub stage: Option<Stage>,
    pub stage_looking: bool,
    pub stage_state: Option<State>,
    /// The head's own names for the Sparks in its Vade setup (an alias like `spark-a1b2` in its
    /// SSH config), by the address each stands for.
    pub head_names: BTreeMap<String, String>,
}

impl View {
    /// Whether a device with this state and this Vade is behind the newest build. An update that
    /// was refused (a model using the graphics card) or broke off leaves it behind: it stays to
    /// be done and does not drop out of the lists. Not where the app cannot log in.
    pub fn is_behind(&self, state: &State, vade: &str) -> bool {
        match state {
            State::Old => true,
            State::Failed(why) => !why.starts_with("The app cannot") && judge(vade, &self.latest) == State::Old,
            _ => false,
        }
    }

    /// Every device where Vade is behind, with the Vade it has: the Sparks, then a head that is not one.
    pub fn behind(&self) -> Vec<(String, String)> {
        let mut all: Vec<(String, String)> = self.nodes.iter().filter(|n| self.is_behind(&n.state, &n.vade)).map(|n| (n.device.address.clone(), n.vade.clone())).collect();
        if let (Some(state), Some(h)) = (&self.head_state, &self.head) {
            if self.is_behind(state, &self.head_vade) && !all.iter().any(|(a, _)| *a == h.address) {
                all.push((h.address.clone(), self.head_vade.clone()));
            }
        }
        all
    }

    /// Whether the engine the head starts on the Sparks is an older build than the head's Vade.
    pub fn stage_behind(&self) -> bool {
        self.stage.as_ref().is_some_and(Stage::behind)
    }

    pub fn head_is_spark(&self) -> bool {
        self.head.as_ref().is_some_and(|h| h.kind == "spark")
    }

    /// Whether Vade's published build runs on the head: Linux on arm64, as on a Spark.
    pub fn head_takes_build(&self) -> bool {
        self.head_system == "Linux aarch64"
    }
}

pub type Shared = Arc<Mutex<View>>;

fn node(shared: &Shared, ip: &str, f: impl FnOnce(&mut Node)) {
    if let Some(n) = shared.lock().unwrap().nodes.iter_mut().find(|n| n.device.address == ip) {
        f(n);
    }
}

/// A command on the head: here when the head is this computer, else over the app's SSH.
/// It runs in a login shell, because that is where `vade` is on the path.
pub(crate) fn on_head(head: &Device, script: &str) -> Command {
    let quoted = format!("bash -lc '{}'", script.replace('\'', r"'\''"));
    if head.this {
        let mut cmd = Command::new("bash");
        cmd.args(["-lc", script]);
        cmd
    } else {
        let mut cmd = prep::ssh(&head.address, &head.user);
        cmd.arg(quoted);
        cmd
    }
}

pub(crate) fn safe(s: &str) -> bool {
    !s.is_empty() && s.len() < 200 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-@".contains(&b)) && !s.starts_with('-')
}

/// Whether a Vade (as `vade version` prints it: "vade 0.4.2 (e5c9504)") is at least `want`.
pub(crate) fn at_least(vade: &str, want: [u32; 3]) -> bool {
    let Some(v) = vade.split_whitespace().nth(1) else { return false };
    let parts: Vec<u32> = v.split('.').map_while(|p| p.parse().ok()).collect();
    parts.len() == 3 && [parts[0], parts[1], parts[2]] >= want
}

/// Vade 0.4.2 serves a request that names any model with the one it runs (`--accept-any-model`):
/// clients that send their own model name (Claude Code, Codex, an IDE) need no other setting.
pub(crate) fn takes_any_model(vade: &str) -> bool {
    at_least(vade, [0, 4, 2])
}

fn parse_latest(text: &str) -> Option<Latest> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let file = v["file"].as_str()?.to_string();
    let version = file.strip_prefix("vade-")?.split('-').next()?.to_string();
    let short: String = v["sha"].as_str()?.chars().take(7).collect();
    let sha256 = v["sha256"].as_str().unwrap_or("").to_string();
    (!version.is_empty() && short.len() == 7 && safe(&file) && file.ends_with(".tar.gz")).then_some(Latest { version, short, file, sha256 })
}

/// The newest build on Vade's download server: the one Vade's installer takes.
pub(crate) fn latest() -> Option<Latest> {
    parse_latest(&output(Command::new("curl").args(["-fsSL", "--max-time", "10", &format!("{BUILDS}/latest.json")]), None).ok()?)
}

/// A newest build seen later (the background look asks Vade's download server every half hour):
/// what the Sparks and the head run is judged against it again. A device being looked at,
/// installed or that failed keeps its state.
pub fn newer_build(shared: &Shared, l: Latest) {
    let mut v = shared.lock().unwrap();
    if v.latest.as_ref() == Some(&l) {
        return;
    }
    let latest = Some(l);
    for n in v.nodes.iter_mut().filter(|n| matches!(n.state, State::Current | State::Old)) {
        n.state = judge(&n.vade, &latest);
    }
    if matches!(v.head_state, Some(State::Current | State::Old)) {
        let state = judge(&v.head_vade, &latest);
        v.head_state = Some(state);
    }
    v.latest = latest;
}

fn judge(vade: &str, latest: &Option<Latest>) -> State {
    match (vade.is_empty(), latest) {
        (true, _) => State::Missing,
        (false, Some(l)) if !vade.contains(l.short.as_str()) => State::Old,
        _ => State::Current,
    }
}

fn look_at(shared: &Shared, d: &Device) {
    let ip = d.address.as_str();
    // The Spark the app runs on is looked at here, the others over SSH.
    let looked = if d.this { output(&mut on_head(d, prep::LOOK), None).map(|t| t.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.to_string(), v.trim().to_string())).collect::<Vec<_>>()) } else { prep::look(ip, &d.user) };
    match looked {
        Ok(facts) => {
            let get = |k: &str| facts.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone()).unwrap_or_default();
            let latest = shared.lock().unwrap().latest.clone();
            let vade = get("vade");
            node(shared, ip, |n| (n.busy, n.state, n.vade) = (get("busy").parse().unwrap_or(0), judge(&vade, &latest), vade));
        }
        Err(e) => node(shared, ip, |n| n.state = State::Failed(format!("The app cannot log in there: {e}"))),
    }
}

fn look_at_head(shared: &Shared, head: &Device) {
    let said = output(&mut on_head(head, "echo \"system=$(uname -sm)\"; echo \"vade=$(vade version 2>/dev/null | head -1)\""), None);
    let latest = shared.lock().unwrap().latest.clone();
    let mut v = shared.lock().unwrap();
    match said {
        Ok(text) => {
            let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).unwrap_or("").trim().to_string();
            (v.head_system, v.head_vade) = (get("system"), get("vade"));
            v.head_state = Some(judge(&v.head_vade, &latest));
        }
        Err(e) => v.head_state = Some(State::Failed(format!("The app cannot run commands there: {e}"))),
    }
}

/// What the head says about its Vade and the engine it last staged: `vade version --json`, and
/// the engine commit in Vade's record of its active generation (read only).
const STAGE_LOOK: &str = r#"echo "cli=$(vade version --json 2>/dev/null | head -1)"
g=$(sed -n "s/^generation=//p" ~/.vade/controller/state/build.conf 2>/dev/null | head -1)
case "$g" in ""|*[!0-9a-f]*) ;; *) echo "engine=$(sed -n "s/^engine_sha=//p" ~/.vade/controller/stage/builds/$g/build.conf 2>/dev/null | head -1)";; esac"#;

/// Reads what `STAGE_LOOK` printed: nothing where the head has staged no engine.
fn read_stage(text: &str) -> Option<Stage> {
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).unwrap_or("").trim().to_string();
    let engine = get("engine");
    let cli: serde_json::Value = serde_json::from_str(&get("cli")).unwrap_or_default();
    let hex = |x: &str| x.len() >= 7 && x.bytes().all(|b| b.is_ascii_hexdigit());
    let (sha, version) = (cli["sha"].as_str().unwrap_or("").to_string(), cli["version"].as_str().unwrap_or("").to_string());
    (hex(&engine) && hex(&sha)).then_some(Stage { engine, cli: sha, version })
}

/// Looks at the engine the head starts on the Sparks.
fn look_at_stage(shared: &Shared) {
    let head = shared.lock().unwrap().head.clone();
    let stage = head.and_then(|h| output(&mut on_head(&h, STAGE_LOOK), None).ok()).and_then(|t| read_stage(&t));
    let mut v = shared.lock().unwrap();
    (v.stage, v.stage_looking) = (stage, false);
}

/// Vade's own step after an update: `vade install` on the head stages the engine of the head's
/// Vade on every Spark of its setup, as a new generation. Not while a model runs (the app asks
/// that before; a running engine keeps its own build either way).
pub fn install_stage(shared: &Shared) {
    let Some(head) = shared.lock().unwrap().head.clone() else { return };
    let shared = shared.clone();
    shared.lock().unwrap().stage_state = Some(State::Working("Starting vade install".into()));
    note(&shared, format!("— {}: vade install (the engine it starts on the Sparks) —", head.name));
    std::thread::spawn(move || {
        let done = follow(on_head(&head, "vade install 2>&1"), |line| {
            note(&shared, line.clone());
            shared.lock().unwrap().stage_state = Some(State::Working(line));
        });
        {
            let mut v = shared.lock().unwrap();
            v.stage_looking = true;
            v.stage_state = match done {
                Ok(()) => None,
                Err(last) => Some(State::Failed(format!("vade install stopped: {last}"))),
            };
        }
        look_at_stage(&shared);
    });
}

/// The names the head's own Vade setup uses for its machines, by the address each resolves to
/// (`ssh -G` on the head): a head set up before may reach a Spark by an alias with its own key.
fn head_names(head: &Device) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Ok(text) = output(&mut on_head(head, "vade config --json 2>/dev/null"), None) else { return map };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text.trim()) else { return map };
    for name in v["settings"]["machines"].as_array().into_iter().flatten().filter_map(|m| m.as_str()).filter(|m| safe(m)) {
        if let Ok(said) = output(&mut on_head(head, &format!("ssh -G {name} 2>/dev/null | sed -n \"s/^hostname //p\"")), None) {
            map.insert(said.trim().to_string(), name.to_string());
        }
    }
    map
}

/// From the head, the way Vade connects: no prompt, the head's own keys and trusted list.
fn head_reaches(head: &Device, other: &Device, names: &BTreeMap<String, String>) -> Access {
    let ask = |dest: &str| output(&mut on_head(head, &format!("ssh -o BatchMode=yes -o ConnectTimeout=5 {dest} true")), None);
    let plain = format!("{}@{}", other.user, other.address);
    let first = match ask(&plain) {
        Ok(_) => return Access::Yes(plain),
        Err(e) => e,
    };
    // Nothing answered at the Spark's address (not at the head's: then the head is what is off).
    if crate::prep::no_answer(&first) && first.contains(&format!("host {} ", other.address)) {
        return Access::Off;
    }
    if let Some(name) = names.get(&other.address) {
        if ask(name).is_ok() {
            return Access::Yes(name.clone());
        }
    }
    Access::No(if first.contains("Host key verification failed") {
        "it does not know this Spark's SSH key yet".into()
    } else if first.contains("Permission denied") {
        "this Spark does not have its key yet".into()
    } else {
        first
    })
}

fn check_access(shared: &Shared) {
    let (head, others): (Option<Device>, Vec<Device>) = {
        let v = shared.lock().unwrap();
        (v.head.clone(), v.nodes.iter().filter(|n| Some(&n.device.address) != v.head.as_ref().map(|h| &h.address)).map(|n| n.device.clone()).collect())
    };
    let Some(head) = head else { return };
    for other in &others {
        node(shared, &other.address, |n| n.access = Access::Checking);
    }
    let shared = shared.clone();
    std::thread::spawn(move || {
        let names = Arc::new(head_names(&head));
        shared.lock().unwrap().head_names = (*names).clone();
        for other in others {
            let (shared, head, names) = (shared.clone(), head.clone(), names.clone());
            std::thread::spawn(move || {
                let access = head_reaches(&head, &other, &names);
                node(&shared, &other.address, |n| n.access = access);
            });
        }
    });
}

/// Starts looking at Vade on every Spark and on the head, and at the head's reach. Reads only.
pub fn check(rack: &Rack) -> Shared {
    let sparks: Vec<Device> = rack.device.iter().filter(|d| d.kind == "spark").cloned().collect();
    let head = rack.device.iter().find(|d| d.address == rack.head).cloned();
    let other_head = head.clone().filter(|h| h.kind != "spark");
    let view = View {
        // Every Spark but the head is still to be asked whether the head reaches it.
        nodes: sparks.iter().map(|d| Node { device: d.clone(), vade: String::new(), busy: 0, state: State::Checking, access: if head.as_ref().is_some_and(|h| h.address == d.address) { Access::None } else { Access::Checking } }).collect(),
        head,
        head_state: other_head.as_ref().map(|_| State::Checking),
        stage_looking: true,
        ..View::default()
    };
    let shared: Shared = Arc::new(Mutex::new(view));
    let out = shared.clone();
    std::thread::spawn(move || {
        let newest = latest();
        out.lock().unwrap().latest = newest;
        let mut workers: Vec<_> = sparks
            .into_iter()
            .map(|d| {
                let out = out.clone();
                std::thread::spawn(move || look_at(&out, &d))
            })
            .collect();
        if let Some(h) = other_head {
            let out = out.clone();
            workers.push(std::thread::spawn(move || look_at_head(&out, &h)));
        }
        for w in workers {
            let _ = w.join();
        }
        look_at_stage(&out);
        check_access(&out);
    });
    shared
}

/// Adds a line to the install log (the last few hundred are kept).
fn note(shared: &Shared, line: String) {
    let mut v = shared.lock().unwrap();
    v.log.push(line);
    if v.log.len() > 400 {
        v.log.remove(0);
    }
}

/// Runs a command and hands each line it prints to `each`; says whether it ended well.
fn follow(mut cmd: Command, mut each: impl FnMut(String)) -> Result<(), String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut last = String::new();
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    if let Some(pipe) = child.stdout.take() {
        for line in BufReader::new(pipe).lines().map_while(Result::ok) {
            let line = line.trim().to_string();
            if !line.is_empty() {
                last = line.chars().take(110).collect();
                each(last.clone());
            }
        }
    }
    if child.wait().map(|s| s.success()).unwrap_or(false) { Ok(()) } else { Err(last) }
}

/// What runs Vade's installer on a Spark. Whether the graphics card is in use is asked then, on
/// the Spark, not taken from the last look (a model stopped since then has freed it).
fn installer_run() -> String {
    format!("bash -c 'set -o pipefail; n=$(nvidia-smi --query-compute-apps=pid --format=csv,noheader 2>/dev/null | grep -c .); if [ \"$n\" -gt 0 ]; then echo {BUSY}; exit 3; fi; {INSTALLER}' 2>&1")
}

/// Runs Vade's installer on one Spark (first install and update are the same command).
pub fn install(shared: &Shared, ip: &str) {
    let Some(n) = shared.lock().unwrap().nodes.iter().find(|n| n.device.address == ip).cloned() else { return };
    let (shared, ip) = (shared.clone(), ip.to_string());
    node(&shared, &ip, |n| n.state = State::Working("Starting Vade's installer".into()));
    std::thread::spawn(move || {
        // With pipefail, a download that fails is a failure (else `sh` runs nothing and says all is well).
        // The Spark the app runs on gets it here, the others over SSH.
        let run = installer_run();
        let cmd = if n.device.this {
            let mut c = Command::new("bash");
            c.args(["-c", &run]);
            c
        } else {
            let mut c = prep::ssh(&ip, &n.device.user);
            c.arg(run);
            c
        };
        note(&shared, format!("— {}: Vade's installer —", n.device.name));
        // Vade's installer falls back to building from source when its ready-made build does not
        // go in; on a Spark without the build tools that cannot work, and its last line hides why.
        let mut why = String::new();
        let mut in_use = false;
        let done = follow(cmd, |line| {
            if line == BUSY {
                in_use = true;
                return;
            }
            if line.contains("building from source") || line.contains("install failed") {
                why = line.clone();
            }
            note(&shared, line.clone());
            node(&shared, &ip, |n| n.state = State::Working(line))
        });
        match done {
            Ok(()) => {
                shared.lock().unwrap().stage_looking = true;
                node(&shared, &ip, |n| n.state = State::Checking);
                look_at(&shared, &n.device);
                look_at_stage(&shared);
            }
            Err(_) if in_use => node(&shared, &ip, |n| (n.busy, n.state) = (n.busy.max(1), State::Failed("A program is using its graphics card. Vade's installer needs it idle: stop the model first.".into()))),
            Err(last) if !why.is_empty() => node(&shared, &ip, |n| n.state = State::Failed(format!("Vade's installer could not use its ready-made build here and tried to build from source, which this Spark has no tools for. Vade said: {why} Often the Spark holds no model that runs on one Spark: copy one to it (Models) and update again. Last line: {last}"))),
            Err(last) => node(&shared, &ip, |n| n.state = State::Failed(format!("Vade's installer stopped: {last}"))),
        }
    });
}

/// What puts Vade's published build on a head that is not a Spark. Vade's installer refuses
/// such a computer (it asks for a GB10 and its driver), so these are the installer's own steps
/// without those two checks: the build named in `latest.json`, checked against its hash,
/// unpacked into `~/.vade/bundles`, and the two small launchers the installer writes.
fn head_script(l: &Latest) -> Option<String> {
    let stem = l.file.strip_suffix(".tar.gz")?;
    if !safe(stem) || l.sha256.len() != 64 || !l.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!(
        r#"set -e; umask 077; home="$HOME/.vade"; mkdir -p "$home/bundles" "$home/bin" "$HOME/.local/bin"
t=$(mktemp -d "$home/bundles/.get.XXXXXX"); trap 'rm -rf "$t"' EXIT; cd "$t"
echo "Downloading {file}"
curl -fsSL --proto '=https' --tlsv1.2 -o bundle.tgz '{base}/{file}'
echo "Checking it against Vade's hash"
echo '{sum}  bundle.tgz' | sha256sum -c - >/dev/null
if tar -tzf bundle.tgz | grep -qv '^{stem}/'; then echo "The archive has files outside {stem}/"; exit 1; fi
echo "Unpacking"
tar -xzf bundle.tgz; test -x '{stem}/vade'
rm -rf "$home/bundles/{stem}"; mv '{stem}' "$home/bundles/"
printf '#!/bin/sh\nexec '"'"'%s'"'"' "$@"\n' "$home/bundles/{stem}/vade" > "$home/bin/vade.new"; chmod 755 "$home/bin/vade.new"; mv "$home/bin/vade.new" "$home/bin/vade"
if [ ! -e "$HOME/.local/bin/vade" ]; then printf '#!/bin/sh\n# Written by the Vade installer. vade-path-shim-v1\nexec "$HOME/.vade/bin/vade" "$@"\n' > "$HOME/.local/bin/vade"; chmod 755 "$HOME/.local/bin/vade"; fi
"$home/bin/vade" version | head -1"#,
        file = l.file,
        base = BUILDS,
        sum = l.sha256,
        stem = stem
    ))
}

/// The head's update: Vade's own `vade upgrade` to the version the Sparks get, where the head's
/// Vade has it and its dry run takes this computer (from 0.2.10 on it keeps the Vade it replaces,
/// for `vade upgrade --rollback`); else, or when it does not go through, the steps of `head_script`.
fn head_upgrade(l: &Latest) -> Option<String> {
    let own = head_script(l)?;
    let v = &l.version;
    safe(v).then(|| {
        format!(
            r#"if vade upgrade --dry-run --version {v} >/dev/null 2>&1 && echo "vade upgrade --version {v}" && vade upgrade --version {v}; then vade version | head -1
else echo "Vade's upgrade does not take this computer: its published build instead"; (
{own}
); fi"#
        )
    })
}

/// Puts Vade's newest published build on a head that is not a Spark (Linux on arm64 only).
pub fn install_head(shared: &Shared) {
    let (head, latest, fits) = {
        let v = shared.lock().unwrap();
        (v.head.clone(), v.latest.clone(), v.head_takes_build())
    };
    let first = matches!(shared.lock().unwrap().head_state, Some(State::Missing));
    let (Some(head), Some(script)) = (head.filter(|h| h.kind != "spark"), latest.as_ref().and_then(if first { head_script } else { head_upgrade })) else { return };
    if !fits {
        return;
    }
    let shared = shared.clone();
    shared.lock().unwrap().head_state = Some(State::Working("Starting".into()));
    note(&shared, format!("— {}: Vade's build —", head.name));
    std::thread::spawn(move || match follow(on_head(&head, &format!("{{ {script}\n}} 2>&1")), |line| {
        note(&shared, line.clone());
        shared.lock().unwrap().head_state = Some(State::Working(line))
    }) {
        Ok(()) => {
            shared.lock().unwrap().stage_looking = true;
            look_at_head(&shared, &head);
            look_at_stage(&shared);
        }
        Err(last) => shared.lock().unwrap().head_state = Some(State::Failed(format!("It stopped: {last}"))),
    });
}

/// Gives the head what Vade needs to reach the Sparks, as Vade's guide has the owner do by
/// hand (`ssh-keygen`, `ssh-copy-id`, checking the host key): the head's own key (made if it
/// has none), added on each Spark it cannot reach, and each such Spark's SSH key (the one the
/// app already trusts) made known to the head. On the head this writes in its `~/.ssh`.
pub fn grant(shared: &Shared) {
    let (head, others): (Option<Device>, Vec<Device>) = {
        let v = shared.lock().unwrap();
        (v.head.clone(), v.nodes.iter().filter(|n| matches!(n.access, Access::No(_))).map(|n| n.device.clone()).collect())
    };
    let Some(head) = head else { return };
    let shared = shared.clone();
    shared.lock().unwrap().granting = Some("Reading the head's key".into());
    std::thread::spawn(move || {
        let done = (|| -> Result<(), String> {
            let key = output(&mut on_head(&head, "umask 077; mkdir -p ~/.ssh; test -f ~/.ssh/id_ed25519 || ssh-keygen -q -t ed25519 -N \"\" -f ~/.ssh/id_ed25519; cat ~/.ssh/id_ed25519.pub"), None)?;
            let key = key.trim().to_string();
            let blob = key.split_whitespace().nth(1).unwrap_or("").to_string();
            if !key.starts_with("ssh-ed25519 ") || blob.is_empty() || key.contains('\'') || key.contains('"') || key.lines().count() != 1 {
                return Err("The head's key looks unusual; nothing was changed.".into());
            }
            for other in &others {
                shared.lock().unwrap().granting = Some(format!("Adding the head's key on {}", other.name));
                let add = format!("umask 077; mkdir -p ~/.ssh && touch ~/.ssh/authorized_keys && (grep -qF '{blob}' ~/.ssh/authorized_keys || printf '%s\\n' '{key}' >> ~/.ssh/authorized_keys)");
                // The Spark the app runs on is changed here; the app never logged in to it, so its
                // SSH key is read from its own file, not from the app's trusted list.
                let theirs = if other.this {
                    output(&mut on_head(other, &add), None).map_err(|e| format!("{}: {e}", other.name))?;
                    std::fs::read_to_string("/etc/ssh/ssh_host_ed25519_key.pub").ok().and_then(|l| l.split_whitespace().nth(1).map(str::to_string))
                } else {
                    output(prep::ssh(&other.address, &other.user).arg(add), None).map_err(|e| format!("{}: {e}", other.name))?;
                    prep::trusted(&other.address).into_iter().next()
                };
                let Some(theirs) = theirs.filter(|b| safe(&b.replace(['+', '/', '='], ""))) else { return Err(format!("The app has no trusted key for {}.", other.name)) };
                // A different key known for that address (the Spark was set up anew) is replaced by the one the app trusts.
                let know = format!("ssh-keygen -F {ip} 2>/dev/null | grep -qF \"{theirs}\" || {{ ssh-keygen -R {ip} >/dev/null 2>&1; printf \"%s\\n\" \"{ip} ssh-ed25519 {theirs}\" >> ~/.ssh/known_hosts; }}", ip = other.address);
                output(&mut on_head(&head, &know), None).map_err(|e| format!("{}: {e}", head.name))?;
            }
            Ok(())
        })();
        {
            let mut v = shared.lock().unwrap();
            (v.granting, v.grant_error) = (None, done.err());
        }
        check_access(&shared);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_model_name_is_asked_for_from_vade_0_4_2_on() {
        assert!(takes_any_model("vade 0.4.2 (e5c9504)") && takes_any_model("vade 0.5.0 (1234567)") && takes_any_model("vade 1.0.0"));
        assert!(!takes_any_model("vade 0.4.1 (1a54c05)") && !takes_any_model("vade 0.3.10 (07c266e)"));
        assert!(!takes_any_model("") && !takes_any_model("vade") && !takes_any_model("vade 0.4"));
    }

    #[test]
    fn the_staged_engine_is_read_from_vades_own_record_and_compared_with_the_heads_vade() {
        assert!(Command::new("bash").args(["-n", "-c", STAGE_LOOK]).status().unwrap().success());
        let cli = r#"cli={"schema":"vade.version.v1","version":"0.2.9","sha":"ac460eb574d2bb3daefc900df3bbf59f442a9b71","modified":false}"#;
        let old = read_stage(&format!("{cli}\nengine=c1f69e4aa0b6c0ffee0000000000000000000000")).unwrap();
        assert!(old.behind() && old.version == "0.2.9");
        assert!(!read_stage(&format!("{cli}\nengine=ac460eb574d2bb3daefc900df3bbf59f442a9b71")).unwrap().behind());
        // A head that staged nothing, or an older Vade without the JSON answer: nothing to compare.
        assert!(read_stage(cli).is_none() && read_stage("cli=\nengine=ac460eb574d2bb3daefc900df3bbf59f442a9b71").is_none());
    }

    const FILE: &str = r#"{ "sha": "b1423263334cb7b93e111dab5bc98980724f2f0c", "file": "vade-0.2.3-b142326-linux-aarch64-gb10.tar.gz", "sha256": "6e87399265459876231eee2f6a9f50cfad8f7ea7273226f0ce9d5c4353d2b6f0", "min_driver": "580" }"#;

    #[test]
    fn the_newest_build_is_read_from_vades_file() {
        let latest = parse_latest(FILE);
        assert_eq!(latest.as_ref().map(|l| (l.version.as_str(), l.short.as_str())), Some(("0.2.3", "b142326")));
        assert_eq!(judge("vade 0.2.2 (2fb7f35)", &latest), State::Old);
        assert_eq!(judge("vade 0.2.3 (b142326)", &latest), State::Current);
        assert_eq!(judge("", &latest), State::Missing);
        assert_eq!(judge("vade 0.2.2 (2fb7f35)", &None), State::Current);
        assert!(parse_latest(&FILE.replace("vade-0.2.3-b142326-linux-aarch64-gb10.tar.gz", "x; rm -rf ~.tar.gz")).is_none());
    }

    #[test]
    fn a_later_newest_build_marks_the_sparks_old() {
        let spark = |vade: &str, state: State| Node { device: serde_json::from_value(serde_json::json!({ "name": "", "address": "", "mac": "", "kind": "spark" })).unwrap(), vade: vade.into(), busy: 0, state, access: Access::None };
        let shared: Shared = Arc::new(Mutex::new(View { latest: parse_latest(FILE), nodes: vec![spark("vade 0.2.3 (b142326)", State::Current), spark("", State::Missing), spark("vade 0.2.3 (b142326)", State::Working("installing".into()))], ..View::default() }));
        let next = parse_latest(&FILE.replace("b1423263334cb7b93e111dab5bc98980724f2f0c", "5cc028e2f1d0708abb8c45af9c3e365621d05993").replace("0.2.3-b142326", "0.2.4-5cc028e")).unwrap();
        newer_build(&shared, next);
        let v = shared.lock().unwrap();
        assert_eq!(v.latest.as_ref().map(|l| l.version.as_str()), Some("0.2.4"));
        assert_eq!(v.nodes.iter().map(|n| n.state.clone()).collect::<Vec<_>>(), vec![State::Old, State::Missing, State::Working("installing".into())]);
    }

    #[test]
    fn an_update_that_did_not_go_through_stays_to_be_done() {
        let spark = |ip: &str, vade: &str, state: State| Node { device: serde_json::from_value(serde_json::json!({ "name": "", "address": ip, "mac": "", "kind": "spark" })).unwrap(), vade: vade.into(), busy: 0, state, access: Access::None };
        let old = "vade 0.2.2 (2fb7f35)";
        let v = View {
            latest: parse_latest(FILE),
            nodes: vec![
                spark("a", old, State::Old),
                spark("b", old, State::Failed("A program is using its graphics card. Vade's installer needs it idle: stop the model first.".into())),
                spark("c", old, State::Failed("The app cannot log in there: no route".into())),
                spark("d", "vade 0.2.3 (b142326)", State::Failed("something else".into())),
                spark("e", "vade 0.2.3 (b142326)", State::Current),
            ],
            ..View::default()
        };
        assert_eq!(v.behind(), vec![("a".to_string(), old.to_string()), ("b".to_string(), old.to_string())]);
    }

    #[test]
    fn vades_installer_waits_for_an_idle_graphics_card() {
        // A graphics card in use: the step before the installer says so and ends; the installer never runs.
        let dir = std::env::temp_dir().join(format!("orbit-app-busy-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (tool, body) in [("nvidia-smi", "#!/bin/sh\necho 4242\n"), ("curl", "#!/bin/sh\necho CURL-RAN\n")] {
            std::fs::write(dir.join(tool), body).unwrap();
            std::process::Command::new("chmod").arg("755").arg(dir.join(tool)).status().unwrap();
        }
        let run = |path: String| std::process::Command::new("bash").args(["-c", &installer_run()]).env("PATH", path).output().unwrap();
        let out = run(format!("{}:/usr/bin:/bin", dir.display()));
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(said.trim() == BUSY && out.status.code() == Some(3), "{said}");
        // An idle one: the installer is what runs (here the fake download).
        std::fs::write(dir.join("nvidia-smi"), "#!/bin/sh\n").unwrap();
        let said = String::from_utf8_lossy(&run(format!("{}:/usr/bin:/bin", dir.display())).stdout).to_string();
        assert!(said.contains("CURL-RAN") && !said.contains(BUSY), "{said}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_heads_install_is_a_valid_script() {
        let script = head_script(&parse_latest(FILE).unwrap()).unwrap();
        assert!(script.contains("6e87399265459876231eee2f6a9f50cfad8f7ea7273226f0ce9d5c4353d2b6f0  bundle.tgz"));
        assert!(Command::new("bash").args(["-n", "-c", &script]).status().unwrap().success());
        let update = head_upgrade(&parse_latest(FILE).unwrap()).unwrap();
        assert!(update.starts_with("if vade upgrade --dry-run --version "));
        assert!(Command::new("bash").args(["-n", "-c", &update]).status().unwrap().success());
    }
}
