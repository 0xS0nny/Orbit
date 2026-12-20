//! What waits to be updated, on any device: looked at in the background, twice an hour.
//! Sparks: the system's own updates and whether a restart is waited for. A MikroTik switch:
//! a newer RouterOS than it runs. (Vade's own newer version is known from the Vade view.)
//! It reads only; installing stays a button in each device's frame.

use crate::prep::{self, output};
use crate::rack::Device;
use std::collections::BTreeMap;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Per device (by address): what waits there, each as a few words; and the Sparks that have
/// the helper (restart and power off from the bar need it).
#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub waits: BTreeMap<String, Vec<String>>,
    /// The same, one line per package (system updates) or system (a switch), to unfold.
    pub lists: BTreeMap<String, Vec<String>>,
    pub helper: std::collections::BTreeSet<String>,
    /// A newer Orbit than this one, by its version; or why this computer cannot look.
    pub app: Option<String>,
    pub app_why: Option<String>,
    /// This computer cannot see the releases itself; the head can, and fetches for it.
    pub app_via_head: bool,
    /// The newest Orbit released, as far as it could be seen, and the Orbit on each other device
    /// of the rack that has one installed (by address).
    pub newest: Option<String>,
    pub orbits: BTreeMap<String, String>,
    /// The devices that can be restarted and powered off from here (see `power`).
    pub power: std::collections::BTreeSet<String>,
    /// The newest Vade build on Vade's download server, asked every half hour.
    pub vade: Option<crate::engine::Latest>,
}

pub type Shared = Arc<Mutex<Seen>>;

const SPARK: &str = r#"s=$(apt-get -s dist-upgrade 2>/dev/null | grep '^Inst '); echo "updates=$(printf '%s' "$s" | grep -c '^Inst ')"; printf '%s\n' "$s"; test -f /var/run/reboot-required && echo restart=1; sudo -n /usr/local/sbin/orbit-app-helper status >/dev/null 2>&1 && echo helper=1; true"#;

/// One package of a simulated upgrade, in a line: `Inst libeot0 [0.01-5build3] (0.01-5+deb13u1 Ubuntu:24.04/noble-updates,
/// Ubuntu:24.04/noble-security [arm64])` → `libeot0 0.01-5build3 → 0.01-5+deb13u1 · security`.
fn package(line: &str) -> Option<String> {
    let rest = line.strip_prefix("Inst ")?;
    let (name, rest) = rest.split_once(' ')?;
    let (old, rest) = match rest.strip_prefix('[') {
        Some(r) => {
            let (old, r) = r.split_once("] ")?;
            (Some(old), r)
        }
        None => (None, rest),
    };
    let inner = rest.strip_prefix('(')?;
    let new = inner.split_whitespace().next()?;
    let security = inner.split(')').next().unwrap_or("").contains("-security");
    let tail = if security { " · security" } else { "" };
    Some(match old {
        Some(old) => format!("{name} {old} → {new}{tail}"),
        None => format!("{name} {new} (new){tail}"),
    })
}

/// `7.25.2` against `7.26`: whether the second is newer.
pub fn newer(have: &str, newest: &str) -> bool {
    let parts = |v: &str| v.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    let (a, b) = (parts(have), parts(newest));
    !b.is_empty() && !a.is_empty() && b > a
}

/// The Orbit installed on another device of the rack, if any: its version (asked of the program
/// itself; it reads nothing else).
const ORBIT_THERE: &str = r#"for b in "$HOME/.local/bin/orbit-app" "$(command -v orbit-app 2>/dev/null)"; do [ -n "$b" ] && [ -x "$b" ] && { timeout 25 "$b" --version 2>/dev/null | head -1; break; }; done; true"#;

fn orbit_there(d: &Device) -> Option<String> {
    if d.this || d.kind == "switch" || d.kind == "storage" {
        return None;
    }
    let mut cmd = if !d.own.is_empty() {
        let mut c = prep::own_ssh(&d.own);
        c.arg(ORBIT_THERE);
        c
    } else if !d.user.is_empty() {
        let mut c = prep::ssh(&d.address, &d.user);
        c.arg(ORBIT_THERE);
        c
    } else {
        return None;
    };
    let said = output(&mut cmd, None).ok()?;
    said.lines().find_map(|l| l.trim().strip_prefix("Orbit ")).map(|v| v.split_whitespace().next().unwrap_or("").to_string()).filter(|v| !v.is_empty())
}

/// What updates the Orbit on another device to a release: fetched there (its own GitHub login, else
/// plain), installed without touching its desktop bar (a bar that has Orbit's widget gets the new
/// widget files; its shell takes them when it starts next, so a locked screen is never disturbed).
/// In a subshell: a failed step ends only that, and the job's own last line still says how it ended.
pub fn remote_update_script(version: &str) -> String {
    format!(
        r#"( set -e; a=$(uname -m); t=$(mktemp -d); cd "$t"; f="orbit-app-$a.tar.gz"
echo "Getting Orbit {version} for $a…"
get() {{ if command -v gh >/dev/null 2>&1 && gh release download "v{version}" --repo {REPO} --pattern "$1" >/dev/null 2>&1; then :; else curl -fL -o "$1" "https://github.com/{REPO}/releases/download/v{version}/$1"; fi; }}
get "$f"; get {SUMS}
{VERIFY}
tar -xzf "$f"; "./orbit-app-$a/install.sh" --no-bar
p="${{XDG_CONFIG_HOME:-$HOME/.config}}/omarchy/plugins/orbit-app.bar"; [ -d "$p" ] && cp -r "./orbit-app-$a/orbit-app.bar/." "$p/" && echo "The bar widget files are updated; the bar shows them the next time its shell starts."
cd /; rm -rf "$t"; echo "Orbit {version} is installed there." )"#
    )
}

/// What waits on a device in short words, each package or system on its own line, and whether
/// its helper is there. None: it did not answer (off, restarting), so what was known stays.
fn look(d: &Device) -> Option<(Vec<String>, Vec<String>, bool)> {
    let mut out = vec![];
    let mut list = vec![];
    let mut helper = false;
    match d.kind.as_str() {
        "spark" if !d.user.is_empty() || d.this => {
            let said = if d.this { output(Command::new("sh").args(["-c", SPARK]), None).ok()? } else { output(prep::ssh(&d.address, &d.user).arg(SPARK), None).ok()? };
            let n: u32 = said.lines().find_map(|l| l.strip_prefix("updates=")).and_then(|n| n.trim().parse().ok()).unwrap_or(0);
            if n > 0 {
                out.push(format!("{n} system update{}", if n == 1 { "" } else { "s" }));
            }
            list.extend(said.lines().filter_map(package));
            if said.contains("restart=1") {
                out.push("needs a restart".into());
            }
            helper = said.contains("helper=1");
        }
        "switch" if !d.own.is_empty() || !d.user.is_empty() => {
            let said = prep::switch_ask(d, "/system resource print; /system routerboard print").ok()?;
            let field = |key: &str| said.lines().find_map(|l| l.trim().strip_prefix(key).map(|v| v.split_whitespace().next().unwrap_or("").to_string()));
            // MikroTik's own list of the newest stable release, asked from this computer.
            if let Some((have, newest)) = field("version:").zip(crate::switch_update::newest()).filter(|(h, n)| newer(h, n)) {
                out.push(format!("RouterOS {newest} is out (it runs {have})"));
                list.push(format!("RouterOS {have} → {newest}"));
            }
            // The boot firmware RouterOS brought along and has not been written yet.
            if let Some((have, new)) = field("current-firmware:").zip(field("upgrade-firmware:")).filter(|(h, n)| newer(h, n)) {
                out.push(format!("RouterBOOT {new} waits (it has {have})"));
                list.push(format!("RouterBOOT {have} → {new}"));
            }
        }
        _ => {}
    }
    Some((out, list, helper))
}

/// Where Orbit itself is published, and its newest release there (tags `v0.1.1` and on). Asked
/// with this computer's own git, so a private repository works where the owner is logged in.
pub const REPO: &str = "0xS0nny/orbit";

/// The newest release, or why this computer cannot see it. Each way this computer may be logged in
/// to GitHub is tried: its GitHub CLI, git over HTTPS (stored login), git over SSH (its key).
/// The highest version among tags: `<hash> refs/tags/v0.1.3` from git, `v0.1.3` from gh.
fn highest(tags: &str) -> Option<String> {
    tags.lines().map(|l| l.trim().rsplit("refs/tags/").next().unwrap_or("").trim_start_matches('v').to_string()).filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.')).max_by(|a, b| if newer(a, b) { std::cmp::Ordering::Less } else if newer(b, a) { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Equal })
}

/// The newest release as the head sees it (it may be logged in to GitHub where this computer is not).
pub fn newest_via(head: &Device) -> Option<String> {
    let ask = format!("gh release list --repo {REPO} --limit 20 --json tagName --jq '.[].tagName' 2>/dev/null || GIT_TERMINAL_PROMPT=0 git ls-remote --tags --refs https://github.com/{REPO} 2>/dev/null; true");
    highest(&output(&mut crate::engine::on_head(head, &ask), None).ok()?)
}

/// The list of checksums every release carries beside its packages (`sha256sum` lines).
const SUMS: &str = "SHA256SUMS";

/// The package `$f` must match the checksum its release lists for it, else nothing is installed.
const VERIFY: &str = r#"want=$(awk -v f="$f" '$2 == f || $2 == "*" f { print $1 }' SHA256SUMS 2>/dev/null)
[ -n "$want" ] || { echo "The release lists no checksum for $f: nothing is installed."; exit 1; }
[ "$(sha256sum "$f" 2>/dev/null | cut -d' ' -f1)" = "$want" ] || [ "$(shasum -a 256 "$f" 2>/dev/null | cut -d' ' -f1)" = "$want" ] || { echo "$f does not match the checksum its release lists: nothing is installed."; exit 1; }
echo "Its checksum matches the release's.""#;

/// The checksum a release's list gives for one file.
fn listed(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (sum, file) = l.split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name && sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit())).then(|| sum.to_ascii_lowercase())
    })
}

/// Fetches this computer's package of a release through the head, into a file here; returns it,
/// once it matches the checksum the release lists for it.
pub fn fetch_via(head: &Device, version: &str) -> Result<std::path::PathBuf, String> {
    #[cfg(target_os = "macos")]
    let arch = "arm64";
    #[cfg(not(target_os = "macos"))]
    let arch = std::env::consts::ARCH;
    let name = format!("orbit-app-{arch}.tar.gz");
    let who = if head.name.is_empty() { &head.address } else { &head.name };
    let get = |file: &str| -> Result<Vec<u8>, String> {
        let ask = format!("gh release download v{version} --repo {REPO} --pattern {file} --output - 2>/dev/null");
        let out = crate::engine::on_head(head, &ask).stdin(std::process::Stdio::null()).output().map_err(|e| e.to_string())?;
        if out.status.success() { Ok(out.stdout) } else { Err(format!("{who} could not fetch {file} of Orbit {version} either.")) }
    };
    let package = get(&name)?;
    if package.len() < 100_000 {
        return Err(format!("{who} could not fetch {name} of Orbit {version} either."));
    }
    let want = listed(&String::from_utf8_lossy(&get(SUMS)?), &name).ok_or_else(|| format!("Orbit {version} lists no checksum for {name}: nothing is installed."))?;
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let file = dir.join(&name);
    std::fs::write(&file, &package).map_err(|e| e.to_string())?;
    let (sum_cmd, sum_args): (&str, &[&str]) = if cfg!(target_os = "macos") { ("shasum", &["-a", "256"]) } else { ("sha256sum", &[]) };
    let have = Command::new(sum_cmd).args(sum_args).arg(&file).output().ok().and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().next().map(str::to_string)).unwrap_or_default();
    if have != want {
        let _ = std::fs::remove_file(&file);
        return Err(format!("{name} of Orbit {version} does not match the checksum its release lists: nothing is installed."));
    }
    Ok(file)
}

/// The install of a package that is already here, as a terminal runs it.
pub fn install_script(file: &std::path::Path, version: &str) -> String {
    around(&format!("set -e; t=$(mktemp -d); tar -xzf '{}' -C \"$t\"; \"$t/orbit-app-$(uname -m)/install.sh\"; rm -rf \"$t\"", file.display()), version)
}

pub fn newest_app_why() -> Result<String, String> {
    let mut ways: Vec<Command> = vec![];
    // As the first Orbit did: a checkout of Orbit on this computer asks its own `origin`, the way
    // that checkout was set up to reach GitHub (an SSH alias for its key, a stored login).
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    let mut checkouts: Vec<std::path::PathBuf> = vec![];
    if let Ok(saved) = std::fs::read_to_string(home.join(".config/orbit/source")) {
        checkouts.push(std::path::PathBuf::from(saved.trim()));
    }
    checkouts.extend([home.join(".local/share/orbit/src"), home.join("Projects/orbit")]);
    for dir in checkouts.into_iter().filter(|d| d.join(".git").exists()) {
        let mut git = Command::new("git");
        git.arg("-C").arg(&dir).args(["ls-remote", "--tags", "--refs", "origin"]).env("GIT_TERMINAL_PROMPT", "0").env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes -o ConnectTimeout=8");
        ways.push(git);
    }
    let mut gh = Command::new("gh");
    gh.args(["release", "list", "--repo", REPO, "--limit", "20", "--json", "tagName", "--jq", ".[].tagName"]);
    ways.push(gh);
    let mut https = Command::new("git");
    https.args(["ls-remote", "--tags", "--refs", &format!("https://github.com/{REPO}")]).env("GIT_TERMINAL_PROMPT", "0").env("GIT_ASKPASS", "true");
    ways.push(https);
    // A public repository answers anyone: GitHub's own list of releases, no login.
    let mut plain = Command::new("sh");
    plain.args(["-c", &format!("curl -fsS -m 10 https://api.github.com/repos/{REPO}/releases?per_page=20 | grep -o '\"tag_name\": *\"v[0-9.]*\"' | sed 's/.*\"v/v/; s/\"$//'")]);
    ways.push(plain);
    let mut ssh = Command::new("git");
    ssh.args(["ls-remote", "--tags", "--refs", &format!("git@github.com:{REPO}.git")]).env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes -o ConnectTimeout=8 -o StrictHostKeyChecking=accept-new");
    ways.push(ssh);
    for mut way in ways {
        if let Some(v) = output(&mut way, None).ok().as_deref().and_then(highest) {
            return Ok(v);
        }
    }
    Err(format!("this computer cannot see Orbit's releases on GitHub (github.com/{REPO}): no network there, or GitHub asks for a login this computer does not have (gh or git)"))
}

/// This program's own path. Once an install has replaced its file while it runs, the system names
/// it "<path> (deleted)": the path itself is where the program (the new one) is.
pub(crate) fn exe() -> String {
    let me = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "orbit-app".into());
    me.strip_suffix(" (deleted)").map(str::to_string).unwrap_or(me)
}

/// The update, as a terminal runs it: the release's package for this machine, unpacked and
/// installed with its own installer (which asks for nothing but what it always asks).
/// Around an install: the open Orbit is asked to close first (and waited for), and once the new
/// one is in place it is opened again, when it was open before.
fn around(body: &str, version: &str) -> String {
    let me = exe().replace('\'', "");
    #[cfg(target_os = "macos")]
    let sock = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(std::env::temp_dir).join("orbit-app.sock");
    #[cfg(not(target_os = "macos"))]
    let sock = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(|| std::path::PathBuf::from("/tmp")).join("orbit-app.sock");
    let sock = sock.display();
    #[cfg(target_os = "macos")]
    let find_pid = r#"lsof -t -- "$sock" 2>/dev/null | head -1"#;
    #[cfg(not(target_os = "macos"))]
    let find_pid = r#"ss -xlpn 2>/dev/null | grep -F " $sock " | sed -n 's/.*pid=\([0-9]*\).*/\1/p' | head -1"#;
    #[cfg(target_os = "macos")]
    let reopen = r#"(nohup "$1" >/dev/null 2>&1 < /dev/null &)"#;
    #[cfg(not(target_os = "macos"))]
    let reopen = r#"if command -v systemd-run >/dev/null 2>&1; then systemd-run --user --scope --quiet --collect --unit="orbit-app-$(date +%s)-$t" -- setsid -f "$1" >/dev/null 2>&1 < /dev/null || (setsid "$1" >/dev/null 2>&1 < /dev/null &)
    else (setsid "$1" >/dev/null 2>&1 < /dev/null &); fi"#;
    format!(
        r#"# Everything it says is kept too, so that an update that went wrong can be read afterwards.
logd="${{XDG_STATE_HOME:-$HOME/.local/state}}/orbit-app"; mkdir -p "$logd"; [ "$(wc -c < "$logd/update.log" 2>/dev/null || echo 0)" -gt 200000 ] && mv -f "$logd/update.log" "$logd/update.log.old"
exec > >(tee -a "$logd/update.log") 2>&1
echo "== $(date '+%F %T') · Orbit {version} · from {me}"
was=0; sock="{sock}"
if '{me}' --quit 2>/dev/null; then was=1; echo "Closing Orbit…"; for i in $(seq 40); do [ -S "$sock" ] || break; sleep 0.25; done
# An Orbit that did not close by itself (0.1.5 and older ignored the wish with a rack loaded):
# the one process that holds its socket is told to end. Orbit's other commands are not touched.
if [ -S "$sock" ]; then p=$({find_pid})
  echo "It did not close within 10 s; ending it (process ${{p:-unknown}})."
  if [ -n "$p" ]; then kill "$p" 2>/dev/null; for i in $(seq 20); do kill -0 "$p" 2>/dev/null || break; sleep 0.25; done; kill -0 "$p" 2>/dev/null && kill -9 "$p" 2>/dev/null; fi; rm -f "$sock"
else echo "It closed."; fi
sleep 0.5
else echo "No open Orbit window was found to close (it is not opened again afterwards)."; fi
# Opens Orbit again, in a unit of its own: not a part of this terminal (closing the terminal
# would take it along) nor of the old Orbit's. Then waits until it answers; once more if not.
reopen() {{ for t in 1 2; do
    {reopen}
    for i in $(seq 40); do [ -S "$sock" ] && {{ echo "Orbit is open again."; return 0; }}; sleep 0.25; done
    echo "Orbit did not answer within 10 s$([ $t = 1 ] && echo '; trying once more')."
  done; echo "Open Orbit from the launcher."; }}
# Not in an `||` list: there bash would ignore the body's own `set -e`, and a failed step would
# go on to "installed". No `exit` either: the terminal's pause after it must still come.
( {body} ); rc=$?
if [ "$rc" != 0 ]; then echo; echo "The update did not go through."; if [ "$was" = 1 ]; then reopen '{me}'; fi
else
echo "Orbit {version} is installed."
if [ "$was" = 1 ]; then echo "Opening Orbit {version}…"; n="$HOME/.local/bin/orbit-app"; [ -x "$n" ] || n=$(command -v orbit-app); reopen "$n"; fi
fi
[ "$rc" = 0 ]"#
    )
}

pub fn update_script(version: &str) -> String {
    around(&update_body(version), version)
}

fn update_body(version: &str) -> String {
    format!(
        r#"set -e; a=$(uname -m); t=$(mktemp -d); cd "$t"; f="orbit-app-$a.tar.gz"
echo "Getting Orbit {version} for $a…"
# The GitHub CLI where it is logged in; else a token from it or from git's stored login; else plain.
tok=$(gh auth token 2>/dev/null || printf 'protocol=https\nhost=github.com\n\n' | GIT_TERMINAL_PROMPT=0 git credential fill 2>/dev/null | sed -n 's/^password=//p')
get() {{ if command -v gh >/dev/null 2>&1 && gh release download "v{version}" --repo {REPO} --pattern "$1" >/dev/null 2>&1; then :
elif [ -n "$tok" ]; then
  id=$(curl -fsSL -H "Authorization: Bearer $tok" "https://api.github.com/repos/{REPO}/releases/tags/v{version}" | python3 -c 'import json,sys; print(next(a["id"] for a in json.load(sys.stdin)["assets"] if a["name"]==sys.argv[1]))' "$1")
  curl -fL -H "Authorization: Bearer $tok" -H "Accept: application/octet-stream" -o "$1" "https://api.github.com/repos/{REPO}/releases/assets/$id"
else curl -fL -o "$1" "https://github.com/{REPO}/releases/download/v{version}/$1"; fi; }}
get "$f"; get {SUMS}
{VERIFY}
tar -xzf "$f"; "./orbit-app-$a/install.sh"; cd /; rm -rf "$t""#
    )
}

/// Asked from outside (the window came to the front, "Look again"): the next look at Orbit's own
/// releases is now, not at its usual time. At most once a minute.
static ASK_NOW: AtomicBool = AtomicBool::new(false);
static DEVICES_NOW: AtomicBool = AtomicBool::new(false);
/// A look under way (Orbit's releases, or the devices), and how many watchers there are to
/// take up a look that was asked for.
static LOOKING_APP: AtomicBool = AtomicBool::new(false);
static LOOKING_DEVICES: AtomicBool = AtomicBool::new(false);
static WATCHERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Something is being looked at now, or was asked for and is about to be: "Look again" turns.
pub fn looking() -> bool {
    LOOKING_APP.load(Ordering::Relaxed) || LOOKING_DEVICES.load(Ordering::Relaxed) || (WATCHERS.load(Ordering::Relaxed) > 0 && (ASK_NOW.load(Ordering::Relaxed) || DEVICES_NOW.load(Ordering::Relaxed)))
}

/// Counts a watcher while it lives.
struct Watcher;
impl Watcher {
    fn new() -> Self {
        WATCHERS.fetch_add(1, Ordering::Relaxed);
        Watcher
    }
}
impl Drop for Watcher {
    fn drop(&mut self) {
        WATCHERS.fetch_sub(1, Ordering::Relaxed);
    }
}

/// What waits on the devices is looked at again now (after updates were installed).
pub fn look_devices_now() {
    DEVICES_NOW.store(true, Ordering::Relaxed);
}

pub fn ask_now() {
    ASK_NOW.store(true, Ordering::Relaxed);
}

/// Keeps looking until `alive` is put out: soon after the start, then every half hour for the
/// devices; Orbit's own releases every five minutes, and at once when asked (`ask_now`).
/// One device's look, written into what is seen. A device that did not answer keeps what was known.
fn look_one(out: &Shared, d: &Device) {
    let Some((found, list, helper)) = look(d) else { return };
    let orbit = orbit_there(d);
    let mut seen = out.lock().unwrap();
    match orbit {
        Some(v) => seen.orbits.insert(d.address.clone(), v),
        None => seen.orbits.remove(&d.address),
    };
    if found.is_empty() { seen.waits.remove(&d.address) } else { seen.waits.insert(d.address.clone(), found) };
    if list.is_empty() { seen.lists.remove(&d.address) } else { seen.lists.insert(d.address.clone(), list) };
    if helper { seen.helper.insert(d.address.clone()) } else { seen.helper.remove(&d.address) };
    drop(seen);
    // How it can be restarted or powered off, written down for the bar.
    let way = crate::power::look(d, helper);
    crate::power::remember(&d.address, way.as_ref());
    let mut seen = out.lock().unwrap();
    if way.is_some() { seen.power.insert(d.address.clone()) } else { seen.power.remove(&d.address) };
}

pub fn watch(devices: Vec<Device>, head: Option<Device>, alive: Arc<AtomicBool>) -> Shared {
    let shared: Shared = Arc::new(Mutex::new(Seen::default()));
    let out = shared.clone();
    let (app_out, app_alive) = (shared.clone(), alive.clone());
    std::thread::spawn(move || {
        let _w = Watcher::new();
        // Not looked yet: the first round looks at once. (An Instant an hour back does not exist
        // on a machine that started less than an hour ago.)
        let mut last: Option<std::time::Instant> = None;
        let mut last_vade: Option<std::time::Instant> = None;
        let since = |t: Option<std::time::Instant>| t.map_or(Duration::MAX, |t| t.elapsed());
        while app_alive.load(Ordering::Relaxed) {
            let asked = ASK_NOW.swap(false, Ordering::Relaxed) && since(last) > Duration::from_secs(60);
            LOOKING_APP.store(asked, Ordering::Relaxed);
            // Vade: the build its installer would take now. A failed look keeps what was known.
            if asked || since(last_vade) > Duration::from_secs(1800) {
                last_vade = Some(std::time::Instant::now());
                if let Some(l) = crate::engine::latest() {
                    app_out.lock().unwrap().vade = Some(l);
                }
            }
            if asked || since(last) > Duration::from_secs(300) {
                last = Some(std::time::Instant::now());
                // A failed look keeps what was known, and says why.
                // This computer's own way to GitHub first; else the head's (it may be logged in there).
                let seen_here = newest_app_why();
                let found = match &seen_here {
                    Ok(v) => Some((v.clone(), false)),
                    Err(_) => head.as_ref().filter(|h| !h.this).and_then(newest_via).map(|v| (v, true)),
                };
                match (found, seen_here) {
                    (Some((v, via)), _) => {
                        let mut seen = app_out.lock().unwrap();
                        seen.newest = Some(v.clone());
                        (seen.app, seen.app_why, seen.app_via_head) = (newer(env!("CARGO_PKG_VERSION"), &v).then_some(v), None, via);
                    }
                    (None, Err(why)) => app_out.lock().unwrap().app_why = Some(why),
                    (None, Ok(_)) => {}
                }
            }
            LOOKING_APP.store(false, Ordering::Relaxed);
            std::thread::sleep(Duration::from_secs(2));
        }
    });
    std::thread::spawn(move || {
        // Soon after the start, then every half hour, or at once when asked (after an install,
        // after a restart): every device at the same time, so a look takes as long as the slowest.
        let _w = Watcher::new();
        let mut wait = 5;
        while alive.load(Ordering::Relaxed) {
            for _ in 0..wait {
                std::thread::sleep(Duration::from_secs(1));
                if !alive.load(Ordering::Relaxed) {
                    return;
                }
                if DEVICES_NOW.swap(false, Ordering::Relaxed) {
                    break;
                }
            }
            LOOKING_DEVICES.store(true, Ordering::Relaxed);
            let looks: Vec<_> = devices
                .iter()
                .cloned()
                .map(|d| {
                    let out = out.clone();
                    std::thread::spawn(move || look_one(&out, &d))
                })
                .collect();
            for l in looks {
                let _ = l.join();
            }
            LOOKING_DEVICES.store(false, Ordering::Relaxed);
            wait = 1800;
        }
    });
    shared
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_by_their_numbers() {
        assert!(super::newer("0.1.3", "0.1.4"));
        assert!(newer("7.25.2", "7.26") && newer("7.25.2", "7.25.10") && !newer("7.25.2", "7.25.2") && !newer("7.26", "7.25.9") && !newer("", "7.1"));
        assert!(std::process::Command::new("sh").args(["-n", "-c", SPARK]).status().unwrap().success());
        assert!(std::process::Command::new("bash").args(["-n", "-c", &update_script("0.1.2")]).status().unwrap().success());
        assert!(std::process::Command::new("bash").args(["-n", "-c", &install_script(std::path::Path::new("/tmp/x.tar.gz"), "0.1.2")]).status().unwrap().success());
        assert!(update_script("0.1.2").contains("--quit") && update_script("0.1.2").contains("Opening Orbit"));
        assert!(std::process::Command::new("bash").args(["-n", "-c", &remote_update_script("0.1.2")]).status().unwrap().success());
        assert!(std::process::Command::new("bash").args(["-n", "-c", ORBIT_THERE]).status().unwrap().success());
    }

    #[test]
    fn each_waiting_package_is_one_line() {
        assert_eq!(package("Inst gnome-shell [46.0-0ubuntu6~24.04.17] (46.0-0ubuntu6~24.04.18 Ubuntu:24.04/noble-updates [arm64]) []").as_deref(), Some("gnome-shell 46.0-0ubuntu6~24.04.17 → 46.0-0ubuntu6~24.04.18"));
        assert_eq!(
            package("Inst libeot0 [0.01-5build3] (0.01-5+deb13u1build0.24.04.1 Ubuntu:24.04/noble-updates, Ubuntu:24.04/noble-security [arm64])").as_deref(),
            Some("libeot0 0.01-5build3 → 0.01-5+deb13u1build0.24.04.1 · security")
        );
        assert_eq!(package("Inst linux-image-7.0.0-1026-nvidia (7.0.0-1026.26 Ubuntu:24.04/noble-updates [arm64])").as_deref(), Some("linux-image-7.0.0-1026-nvidia 7.0.0-1026.26 (new)"));
        assert_eq!(package("updates=3"), None);
    }

    #[test]
    fn a_failed_update_says_so_and_ends_badly() {
        // No network: gh, git and curl all fail here, as a download that finds nothing would.
        let dir = std::env::temp_dir().join(format!("orbit-app-update-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for tool in ["gh", "git", "curl"] {
            let f = dir.join(tool);
            std::fs::write(&f, "#!/bin/sh\nexit 22\n").unwrap();
            std::process::Command::new("chmod").arg("755").arg(&f).status().unwrap();
        }
        let path = format!("{}:/usr/bin:/bin", dir.display());
        let run = |script: &str| std::process::Command::new("bash").args(["-c", script]).env("PATH", &path).env("TMPDIR", &dir).output().unwrap();
        // Here: in a terminal (the pause after it still comes), and as `orbit update` (its status).
        for script in [update_script("9.9.9"), install_script(&dir.join("none.tar.gz"), "9.9.9")] {
            let out = run(&format!("{script}; echo paused"));
            let text = String::from_utf8_lossy(&out.stdout);
            assert!(text.contains("did not go through") && !text.contains("is installed") && text.contains("paused"), "{text}");
            assert!(!run(&script).status.success());
        }
        // On another device: the job's last line says how it ended.
        let out = run(&format!("{}\nprintf '\\norbit-app-exit %s\\n' $?\n", remote_update_script("9.9.9")));
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("orbit-app-exit 22") && !text.contains("is installed"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // The scripts under test run on Linux (the head, the Sparks) and use GNU tools.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_package_that_does_not_match_its_checksum_is_not_installed() {
        // A release whose package came down, but whose list gives another checksum.
        let dir = std::env::temp_dir().join(format!("orbit-app-sum-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let gh = r#"#!/bin/bash
n=; while [ $# -gt 0 ]; do [ "$1" = --pattern ] && n=$2; shift; done
if [ "$n" = SHA256SUMS ]; then a=$(uname -m); if [ -n "$GOOD" ]; then sha256sum "orbit-app-$a.tar.gz" > SHA256SUMS; else printf '%064d  orbit-app-%s.tar.gz\n' 0 "$a" > SHA256SUMS; fi
else mkdir -p "x/orbit-app-$(uname -m)"; printf '#!/bin/sh\necho INSTALLED\n' > "x/orbit-app-$(uname -m)/install.sh"; chmod +x "x/orbit-app-$(uname -m)/install.sh"; tar -czf "$n" -C x .; fi"#;
        std::fs::write(dir.join("gh"), gh).unwrap();
        std::process::Command::new("chmod").arg("755").arg(dir.join("gh")).status().unwrap();
        let path = format!("{}:/usr/bin:/bin", dir.display());
        let run = |script: &str| std::process::Command::new("bash").args(["-c", script]).env("PATH", &path).env("TMPDIR", &dir).output().unwrap();
        for script in [update_script("9.9.9"), format!("{}\nprintf '\\norbit-app-exit %s\\n' $?\n", remote_update_script("9.9.9"))] {
            let out = run(&script);
            let text = String::from_utf8_lossy(&out.stdout);
            assert!(text.contains("does not match the checksum") && !text.contains("INSTALLED") && !text.contains("Orbit 9.9.9 is installed"), "{text}");
        }
        // The same package with its right checksum is installed.
        let out = std::process::Command::new("bash").args(["-c", &format!("{}\nprintf '\\norbit-app-exit %s\\n' $?\n", remote_update_script("9.9.9"))]).env("PATH", &path).env("TMPDIR", &dir).env("GOOD", "1").output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("checksum matches") && text.contains("INSTALLED") && text.contains("orbit-app-exit 0"), "{text}");
        assert_eq!(listed("ab  x.tar.gz\n", "x.tar.gz"), None);
        let sum = "a".repeat(64);
        assert_eq!(listed(&format!("{sum}  orbit-app-x86_64.tar.gz\n{}  other\n", "b".repeat(64)), "orbit-app-x86_64.tar.gz"), Some(sum.clone()));
        assert_eq!(listed(&format!("{sum} *orbit-app-x86_64.tar.gz\n"), "orbit-app-x86_64.tar.gz"), Some(sum));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
