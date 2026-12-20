//! Uninstall: Orbit taken out again, leaving nothing of its own behind.
//!
//! First the rack's devices, while the app's key still opens them: on each one Orbit's own parts
//! (the helper and its rules, the keeper and the gateway, `~/.orbit-app`), the app's key line last.
//! The head goes last of all, as the way to the others may lead through it. Root-owned parts need the
//! device login's password for sudo, as the helper's install did; a device that is off or refuses is
//! listed with the commands to finish there by hand, and does not stop the others.
//!
//! Then this computer: the installers' own list (`orbit_app_remove_here` in `bundle/desktop-bits.sh`,
//! the one list for `install.sh --remove`, `orbit uninstall` and the app). The open window cannot take
//! its own program away while it runs, so a small script started apart from it waits for it to close,
//! removes everything and then itself.
//!
//! Never touched: Vade and what it runs, model weights, the cables' addresses, the head's own access to
//! the Sparks (Vade needs it), system updates, the first Orbit's parts.

use crate::prep::{self, output};
use crate::rack::{self, Device, Rack};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

/// The installers' functions, with the list of what Orbit puts on this computer.
const HERE: &str = include_str!("../bundle/desktop-bits.sh");

/// Switches linger on (services that run without a login) where it is off, and writes down that Orbit
/// did, so that an uninstall switches it off again only then. Succeeds when linger is on.
pub const LINGER: &str = r#"{ [ "$(loginctl show-user "$USER" -p Linger --value 2>/dev/null)" = yes ] || { loginctl enable-linger "$USER" 2>/dev/null && mkdir -p ~/.orbit-app && touch ~/.orbit-app/linger-by-orbit; }; }"#;

/// What a device holds of Orbit's, read before anything is removed: a job of Orbit's that still runs
/// there (`busy=`), root-owned parts (`root=`), and whether sudo needs no password (`sudo_n=1`).
const CHECK: &str = r#"o="$HOME/.orbit-app"
for f in "$o"/*.pid; do [ -f "$f" ] || continue; p=$(cat "$f" 2>/dev/null); case "$p" in '' | *[!0-9]*) continue ;; esac; kill -0 "$p" 2>/dev/null && echo "busy=$(basename "$f" .pid)"; done
systemctl is-active --quiet orbit-app-upgrade.service 2>/dev/null && echo "busy=system updates"
for f in /usr/local/sbin/orbit-app-helper /etc/systemd/system/orbit-app-gpu-clock.service /etc/default/orbit-app-gpu-clock /var/log/orbit-app-upgrade.log; do [ -e "$f" ] && echo "root=$f"; done
sudo -n -l 2>/dev/null | grep -q 'NOPASSWD:.*systemctl poweroff, .*systemctl reboot' && echo "root=the rule for restart and power off"
if [ -e "$HOME/.config/systemd/user/orbit-app-gateway.service" ] && command -v ufw >/dev/null 2>&1; then
  # ufw keeps a rule's comment in hex there (`comment=6f72…`); `ufw status` shows it plain.
  if [ -r /etc/ufw/user.rules ]; then grep -qsE 'orbit-remote-access|comment=6f726269742d72656d6f74652d616363657373' /etc/ufw/user.rules /etc/ufw/user6.rules && echo "root=the firewall rule for remote access"
  else echo "root=the firewall rule for remote access, if there is one (its rules need root to read)"; fi
fi
sudo -n true 2>/dev/null && echo sudo_n=1
{ [ -x "$HOME/.local/bin/orbit-app" ] || command -v orbit-app >/dev/null 2>&1; } && echo orbit=1
true"#;

/// Orbit's root-owned parts on a device, run as root. Exact names only; safe where none of it is.
/// The cool mode's unit stops first: its stop puts the graphics card's clock back to normal.
const ROOT: &str = r#"if systemctl is-active --quiet orbit-app-upgrade.service 2>/dev/null; then echo "System updates are being installed by Orbit's helper here: nothing was removed. Try again when they are done." >&2; exit 3; fi
systemctl reset-failed orbit-app-upgrade.service >/dev/null 2>&1
if [ -e /etc/systemd/system/orbit-app-gpu-clock.service ]; then systemctl disable --now orbit-app-gpu-clock.service >/dev/null 2>&1; echo "cool mode ended (the graphics card's clock is back to normal)"; fi
for f in /etc/systemd/system/orbit-app-gpu-clock.service /etc/default/orbit-app-gpu-clock /etc/sudoers.d/orbit-app /etc/sudoers.d/orbit-app-power /usr/local/sbin/orbit-app-helper /var/log/orbit-app-upgrade.log; do
  if [ -e "$f" ]; then rm -f -- "$f" && echo "removed $f"; fi
done
systemctl daemon-reload >/dev/null 2>&1
if command -v ufw >/dev/null 2>&1; then
  for n in $(ufw status numbered 2>/dev/null | sed -n 's/^\[ *\([0-9][0-9]*\)\].*# orbit-remote-access *$/\1/p' | sort -rn); do
    ufw --force delete "$n" >/dev/null 2>&1 && echo "removed the firewall rule for remote access"
  done
fi
true"#;

/// Orbit's parts in the login's own home, the app's key line last (`$1`: the key itself, without its
/// kind and comment). Only that line goes; the file keeps every other line and its permissions.
const USER: &str = r#"blob=${1:-}
h=${HOME:-}
[ -n "$h" ] && [ "$h" != / ] && [ -d "$h" ] || { echo "no home folder here: nothing removed" >&2; exit 2; }
u="$h/.config/systemd/user"; had=0
# A plug Orbit reads: it is told to forget Orbit first (read only; it is never switched).
PATH="$h/.orbit-app/meter/node/bin:$PATH"
if [ -d "$h/.orbit-app/meter/store" ] && command -v node >/dev/null 2>&1; then systemctl --user stop orbit-app-meter.service >/dev/null 2>&1; (cd "$h/.orbit-app/meter" && timeout 60 node meter.mjs forget >/dev/null 2>&1) && echo "the plug has forgotten Orbit"; fi
for s in orbit-app-keeper orbit-app-gateway orbit-app-meter vade-app-keeper; do
  if [ -e "$u/$s.service" ]; then had=1; systemctl --user disable --now "$s.service" >/dev/null 2>&1; rm -f -- "$u/$s.service"; echo "removed the service $s"; fi
done
[ "$had" = 1 ] && { systemctl --user daemon-reload >/dev/null 2>&1; rmdir "$u/default.target.wants" "$u" "$h/.config/systemd" 2>/dev/null; }
if [ -e "$h/.orbit-app/linger-by-orbit" ]; then
  if ls -A "$u/default.target.wants" 2>/dev/null | grep -q .; then echo "linger stays on: other services of yours start with it"
  elif loginctl disable-linger 2>/dev/null; then echo "linger is off again (Orbit had switched it on)"
  else echo "linger stays on: the system did not allow switching it off"; fi
elif [ "$had" = 1 ] && [ "$(loginctl show-user "$(id -un)" -p Linger --value 2>/dev/null)" = yes ]; then
  echo "linger stays on: Orbit cannot tell whether it switched it on (loginctl disable-linger switches it off)"
fi
for s in "$h"/.ssh/orbit-app-*; do
  [ -S "$s" ] || continue; n=${s##*/orbit-app-}
  [ ${#n} -eq 40 ] && case "$n" in *[!0-9a-f]*) ;; *) ssh -O exit -o ControlPath="$s" orbit-app >/dev/null 2>&1; rm -f -- "$s" ;; esac
done
for p in /tmp/orbit-copy-*; do [ -p "$p" ] && [ -O "$p" ] && rm -f -- "$p"; done
# What let one Spark reach the others for Vade's stage: the marked lines, and the key Orbit made for it.
for f in "$h/.ssh/authorized_keys" "$h/.ssh/known_hosts"; do
  if [ -f "$f" ] && grep -q ' orbit-app-spark-trust$' "$f"; then
    t=$(mktemp "$h/.ssh/.orbit-app-trust.XXXXXX") || exit 4
    { grep -v ' orbit-app-spark-trust$' "$f" || true; } > "$t" && cat "$t" > "$f" && echo "removed the other Sparks' lines from ~/.ssh/${f##*/}"
    rm -f -- "$t"
  fi
done
if [ -e "$h/.orbit-app/spark-key-by-orbit" ]; then rm -f -- "$h/.ssh/id_ed25519" "$h/.ssh/id_ed25519.pub"; echo "removed the key Orbit made for copies between the Sparks"; fi
for d in "$h/.orbit-app" "$h/.vade-app"; do if [ -e "$d" ]; then rm -rf -- "$d" && echo "removed ~/${d##*/}"; fi; done
k="$h/.ssh/authorized_keys"
n=0; [ -n "$blob" ] && [ -f "$k" ] && n=$(awk -v b="$blob" '{ for (i = 1; i <= NF; i++) if ($i == b) { c++; next } } END { print c + 0 }' "$k")
if [ "${n:-0}" -gt 0 ]; then
  t=$(mktemp "$h/.ssh/.orbit-app-keys.XXXXXX") || exit 4
  if awk -v b="$blob" '{ for (i = 1; i <= NF; i++) if ($i == b) next; print }' "$k" > "$t" && cat "$t" > "$k"; then
    echo "removed the app's key from ~/.ssh/authorized_keys"
  else rm -f -- "$t"; echo "could not rewrite ~/.ssh/authorized_keys" >&2; exit 4; fi
  rm -f -- "$t"
fi
true"#;

/// A device that could not be finished: why, and what to type there to finish it by hand.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Left {
    pub device: String,
    pub why: String,
    pub commands: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Progress {
    /// The device being done right now.
    pub now: Option<String>,
    /// What each device said, as `name: what`.
    pub lines: Vec<String>,
    pub left: Vec<Left>,
    /// The devices that have an Orbit of their own installed: it stays, and is uninstalled there.
    pub others: Vec<String>,
    /// Every device has had its turn.
    pub done: bool,
}

pub type Shared = Arc<Mutex<Progress>>;

/// A word for the shell as it stands, quoted.
fn shq(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The app's key itself (the middle of its public line), when it looks like one.
pub fn key_blob() -> Option<String> {
    let line = std::fs::read_to_string(rack::folder().join("id_ed25519.pub")).ok()?;
    let blob = line.split_whitespace().nth(1)?.to_string();
    (blob.len() > 40 && blob.len() < 200 && blob.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))).then_some(blob)
}

fn name(d: &Device) -> String {
    if d.name.is_empty() { d.address.clone() } else { d.name.clone() }
}

/// The commands that finish a device by hand, typed in a terminal there.
fn by_hand(blob: &str, root: bool) -> Vec<String> {
    let mut c = vec![];
    if root {
        c.push(format!("sudo bash -c {}", shq(ROOT)));
    }
    c.push(format!("bash -c {} orbit-app-uninstall {blob}", shq(USER)));
    c
}

/// The switch's own commands that take the app's key away (to type in its terminal as an administrator).
fn switch_words(user: &str) -> [String; 2] {
    [r#"/file remove [find where name="orbit-app.pub"]"#.to_string(), format!(r#"/user ssh-keys remove [find where user="{user}" and key-owner="{}"]"#, rack::APP)]
}

/// How the app gets into a device: this computer itself, this computer's own access, or the app's key.
fn on(d: &Device, line: &str) -> Option<Command> {
    if d.this {
        let mut c = Command::new("bash");
        c.args(["-c", line]);
        Some(c)
    } else if !d.own.is_empty() {
        let mut c = prep::own_ssh(&d.own);
        c.arg(line);
        Some(c)
    } else if !d.user.is_empty() {
        let mut c = prep::ssh(&d.address, &d.user);
        c.arg(line);
        Some(c)
    } else {
        None
    }
}

/// What goes from a device, in a few words (the Uninstall view and `orbit uninstall` list it).
pub fn parts(d: &Device, head: bool) -> String {
    if d.kind == "switch" {
        return if !d.user.is_empty() { format!("the app's key, imported for the login {} (with the switch's own commands)", d.user) } else { "nothing: the app used this computer's own access".into() };
    }
    if !d.this && d.user.is_empty() && d.own.is_empty() {
        return "nothing: the app never got in".into();
    }
    let mut p = vec![if d.this { "nothing in ~/.ssh (this computer)".to_string() } else { "the app's key line in ~/.ssh/authorized_keys (last)".into() }, "~/.orbit-app".into()];
    if d.kind == "spark" {
        p.push("the helper, its sudo rule and cool mode's unit (root; the clock goes back to normal)".into());
        p.push("what let it reach the other Sparks for copies (marked lines in ~/.ssh, a key Orbit made)".into());
    } else {
        p.push("the rule for restart and power off, if allowed (root)".into());
    }
    if head {
        p.push("the keeper and the gateway (your services there), the history, the remote-access key and its firewall rule (root)".into());
    }
    p.join(" · ")
}

/// What goes from a device, in a few words (`parts` says it in full).
pub fn brief(d: &Device, head: bool) -> String {
    if d.kind == "switch" {
        return if !d.user.is_empty() { "the app's key".into() } else { "nothing".into() };
    }
    if !d.this && d.user.is_empty() && d.own.is_empty() {
        return "nothing".into();
    }
    let mut p: Vec<&str> = if d.this { vec!["Orbit's folder"] } else { vec!["the app's key", "Orbit's folder"] };
    p.push(if d.kind == "spark" { "the helper" } else { "the power rule" });
    if head {
        p.extend(["keeper", "gateway", "history", "remote access"]);
    }
    p.join(" · ")
}

/// What goes from this computer and what stays, in a few words.
pub const HERE_BRIEF: &str = "the app, its settings and key, the menu bar widget";
pub const STAYS_BRIEF: &str = "Vade and what it runs · your models · the cabling · the head's own access to the others";

/// What stays everywhere, whatever is chosen.
pub const STAYS: [&str; 5] = [
    "Vade: ~/.vade, ~/.config/vade and what Vade runs. A running model keeps running (Vade's own `vade down` stops it).",
    "Model weights wherever they are: ~/models on the Sparks, the storage box's model folder.",
    "Your rack's cabling: the cables' addresses and MTU (/etc/netplan/60-orbit-app-ring.yaml and their firewall openings on the Sparks), which Vade needs.",
    "The head's own access to the Sparks and the storage box (its key in their authorized_keys, their keys in its known_hosts), which Vade needs.",
    "System updates already installed, and the memory kept for a screen (a firmware setting).",
];

/// What goes from this computer.
pub const HERE_GOES: [&str; 7] = [
    "the program and the `orbit` link (~/.local/bin), its launcher entry and icon",
    "the bar widget (~/.config/omarchy/plugins/orbit-app.bar) and its place on the bar",
    "the Agents panel's record, and Orbit's mark there",
    "~/.config/orbit-app: the rack file, the app's own SSH key, the devices it trusts",
    "what it keeps while it runs (in $XDG_RUNTIME_DIR) and its open SSH connections",
    if cfg!(target_os = "macos") {
        "the launch agent that keeps the rack's model at 127.0.0.1:18080 here (~/Library/LaunchAgents/com.github.0xS0nny.orbit.rack.plist)"
    } else {
        "the service that keeps the rack's model at 127.0.0.1:18080 here (orbit-app-rack.service)"
    },
    "the orbit-app package, if one is installed (only where sudo asks no password; otherwise the command is shown)",
];

/// The devices in the order they are done: the others first, then switches, the head last (the way to
/// the others may lead through it).
fn order(rack: &Rack) -> Vec<Device> {
    let mut v = rack.device.clone();
    v.sort_by_key(|d| if d.address == rack.head { 2 } else if d.kind == "switch" { 1 } else { 0 });
    v
}

fn say(out: &Shared, who: &str, what: &str) {
    for l in what.lines().map(str::trim).filter(|l| !l.is_empty()) {
        out.lock().unwrap().lines.push(format!("{who}: {l}"));
    }
}

fn left(out: &Shared, who: &str, why: String, commands: Vec<String>) {
    out.lock().unwrap().left.push(Left { device: who.to_string(), why, commands });
}

fn switch(out: &Shared, d: &Device) {
    let who = name(d);
    if d.user.is_empty() {
        say(out, &who, "nothing of Orbit's there");
        return;
    }
    let words = switch_words(&d.user);
    if !crate::engine::safe(&d.user) {
        left(out, &who, "its login has unusual characters; remove the key by hand".into(), words.to_vec());
        return;
    }
    let refused = |t: &str| ["failure", "not enough", "syntax error", "bad command", "expected", "no such"].iter().any(|w| t.to_lowercase().contains(w));
    // The uploaded file first, the key last (it is what the app came in with).
    for w in &words {
        match output(&mut prep::ssh(&d.address, &d.user).arg(w), None) {
            Ok(t) if !refused(&t) => {}
            Ok(t) | Err(t) => {
                left(out, &who, format!("the switch did not take it: {}", t.trim()), words.to_vec());
                return;
            }
        }
    }
    say(out, &who, "removed the app's key");
}

fn device(out: &Shared, d: &Device, blob: &str, password: &str) {
    let who = name(d);
    out.lock().unwrap().now = Some(who.clone());
    if d.kind == "switch" {
        return switch(out, d);
    }
    let Some(mut check) = on(d, CHECK) else {
        say(out, &who, "nothing: the app never got in");
        return;
    };
    let facts = match output(&mut check, None) {
        Ok(t) => t,
        Err(e) => return left(out, &who, format!("not reached: {e}"), by_hand(blob, true)),
    };
    // An Orbit installed on that computer is its own: it is named afterwards, not removed from here.
    if !d.this && facts.lines().any(|l| l.trim() == "orbit=1") {
        out.lock().unwrap().others.push(who.clone());
    }
    let busy: Vec<&str> = facts.lines().filter_map(|l| l.strip_prefix("busy=")).collect();
    if !busy.is_empty() {
        return left(out, &who, format!("an Orbit job is still running there ({}); nothing was removed. Let it end, then finish with these", busy.join(", ")), by_hand(blob, true));
    }
    let root: Vec<&str> = facts.lines().filter_map(|l| l.strip_prefix("root=")).collect();
    if !root.is_empty() {
        let (line, input) = if facts.lines().any(|l| l.trim() == "sudo_n=1") {
            (format!("sudo -n bash -c {} 2>&1", shq(ROOT)), None)
        } else if !password.is_empty() {
            (format!("sudo -S -p '' bash -c {} 2>&1", shq(ROOT)), Some(format!("{password}\n")))
        } else {
            (String::new(), None)
        };
        let said = if line.is_empty() { Err("no password for sudo was given".to_string()) } else { on(d, &line).map_or(Err("no way in".into()), |mut c| output(&mut c, input.as_deref().map(str::as_bytes))) };
        match said {
            Ok(t) => say(out, &who, &t),
            Err(e) => {
                let e = if e.contains("incorrect password") || e.contains("try again") || e.contains("password is required") || e.contains("no password was provided") { "sudo did not accept that password".to_string() } else { e };
                left(out, &who, format!("its root-owned parts stay ({}): {e}", root.join(", ")), vec![format!("sudo bash -c {}", shq(ROOT))]);
            }
        }
    }
    let line = format!("bash -c {} orbit-app-uninstall {blob}", shq(USER));
    match on(d, &line).map_or(Err("no way in".into()), |mut c| output(&mut c, None)) {
        Ok(t) if t.trim().is_empty() => say(out, &who, "nothing of Orbit's there"),
        Ok(t) => say(out, &who, &t),
        Err(e) => left(out, &who, format!("Orbit's files there stay: {e}"), by_hand(blob, false)),
    }
}

/// Takes Orbit's parts away from every device of the rack, one after the other, the head last. The
/// password goes to sudo where root-owned parts are, and is not kept.
pub fn rack(rack: &Rack, password: String) -> Shared {
    let out: Shared = Arc::new(Mutex::new(Progress::default()));
    let (shared, devices) = (out.clone(), order(rack));
    std::thread::spawn(move || {
        let blob = key_blob().unwrap_or_default();
        for d in &devices {
            device(&shared, d, &blob, &password);
        }
        let mut p = shared.lock().unwrap();
        (p.now, p.done) = (None, true);
    });
    out
}

/// The last step on this computer, as a script: it waits for the window `pid` to close, removes
/// everything of Orbit's here, says so on the desktop, and removes itself.
pub fn here_script(pid: Option<u32>) -> String {
    // A window that has ended but was not yet collected by whoever started it counts as closed (state Z).
    let wait = pid.map(|p| format!("i=0; while kill -0 {p} 2>/dev/null && [ \"$(ps -p {p} -o stat= 2>/dev/null | cut -c1)\" != Z ] && [ $i -lt 300 ]; do sleep 0.2; i=$((i + 1)); done\n")).unwrap_or_default();
    format!(
        r#"{HERE}
{wait}said=$(orbit_app_remove_here 2>&1); rc=$?
printf '%s\n' "$said"
if [ -z "${{ORBIT_APP_QUIET:-}}" ] && command -v notify-send >/dev/null 2>&1; then
  if [ "$rc" = 0 ]; then notify-send -a Orbit "Orbit is uninstalled" "Nothing of it is left on this computer."
  else notify-send -a Orbit "Orbit is almost uninstalled" "$(printf '%s\n' "$said" | grep '^STAYS' | sed 's/^STAYS: //')"; fi
fi
case "$0" in */orbit-app-uninstall-*.sh) rm -f -- "$0" ;; esac
exit $rc
"#
    )
}

/// Starts the last step apart from the app, so that it goes on once the window has closed.
pub fn detach() -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(std::env::temp_dir);
    let file = dir.join(format!("orbit-app-uninstall-{}.sh", std::process::id()));
    std::fs::write(&file, here_script(Some(std::process::id()))).map_err(|e| format!("Could not write {}: {e}", file.display()))?;
    Command::new("bash").arg(&file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn().map(|_| ()).map_err(|e| format!("The last step did not start: {e}"))
}

fn ask(question: &str, hidden: bool) -> String {
    use std::io::Write;
    print!("{question}");
    let _ = std::io::stdout().flush();
    let tty = |on: &str| Command::new("stty").arg(on).stdin(Stdio::inherit()).status();
    if hidden {
        let _ = tty("-echo");
    }
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    if hidden {
        let _ = tty("echo");
        println!();
    }
    line.trim_end_matches(['\r', '\n']).to_string()
}

/// `orbit uninstall [--here] [--yes]`: the same as Setup → Devices → Remove Orbit, in the terminal.
pub fn cli(args: &[String]) -> i32 {
    use std::io::IsTerminal;
    let here_only = args.iter().any(|a| a == "--here");
    let yes = args.iter().any(|a| a == "--yes");
    let rack = if here_only { None } else { rack::load() };
    println!("Orbit is removed{}, leaving nothing of its own behind.\n", if rack.is_some() { " from the rack's devices first, then from this computer" } else { " from this computer" });
    if let Some(r) = &rack {
        println!("On the rack (the head last):");
        for d in order(r) {
            println!("  {:<16} {}", name(&d), parts(&d, d.address == r.head));
        }
        println!();
    }
    println!("On this computer:");
    if crate::bar::private() {
        println!("  only this second profile's files ({}); the program and the desktop's parts stay", rack::folder().display());
    } else {
        for p in HERE_GOES {
            println!("  {p}");
        }
    }
    println!("\nStays:");
    for s in STAYS {
        println!("  {s}");
    }
    if rack.is_some() {
        println!("  Orbit as installed on another computer of the rack: it is that computer's own, and is named at the end.");
    }
    println!();
    if !yes {
        if !std::io::stdin().is_terminal() {
            eprintln!("Nothing was removed: run `orbit uninstall --yes` to do it without asking.");
            return 2;
        }
        if ask("Type  uninstall  to go on: ", false).trim() != "uninstall" {
            println!("Nothing was removed.");
            return 1;
        }
    }
    let mut code = 0;
    if let Some(r) = &rack {
        let password = if std::io::stdin().is_terminal() { ask("Your password for sudo on the devices (for the helper and its rules; press Enter to skip and have them listed): ", true) } else { String::new() };
        let progress = self::rack(r, password);
        let mut shown = 0;
        loop {
            let p = progress.lock().unwrap().clone();
            for l in &p.lines[shown..] {
                println!("  {l}");
            }
            shown = p.lines.len();
            if p.done {
                for l in &p.left {
                    code = 1;
                    println!("\n{} is not finished: {}.\nOn {}, type:", l.device, l.why, l.device);
                    for c in &l.commands {
                        println!("{c}\n");
                    }
                }
                if !p.others.is_empty() {
                    println!("\nOrbit as installed on {} stays: it is that computer's own. Uninstall it there with: orbit uninstall --here", p.others.join(", "));
                }
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
    // The open window closes first: it would write its files again.
    if crate::bar::forward("quit") {
        println!("Closing Orbit's window…");
        std::thread::sleep(std::time::Duration::from_millis(1500));
    }
    let status = Command::new("bash").args(["-c", &here_script(None)]).env("ORBIT_APP_QUIET", "1").status();
    if !status.is_ok_and(|s| s.success()) {
        code = 1;
    }
    println!("{}", if code == 0 { "Orbit is uninstalled." } else { "Orbit is uninstalled, except what is listed above." });
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scripts_are_sound_and_name_only_orbits_own_things() {
        for s in [CHECK, ROOT, USER, LINGER] {
            assert!(Command::new("bash").args(["-n", "-c", s]).status().unwrap().success(), "{s}");
        }
        assert!(Command::new("bash").args(["-n", "-c", &here_script(Some(1))]).status().unwrap().success());
        // Nothing of Vade's, nothing of the first Orbit's, no weights.
        for s in [CHECK, ROOT, USER, HERE] {
            for not_ours in [".vade/", ".vade\"", "config/vade\"", "orbit-helper", "/models", "netplan"] {
                assert!(!s.contains(not_ours), "{not_ours} in {s}");
            }
        }
        // Every rm -rf names a fixed place, never a bare variable.
        for s in [USER, HERE] {
            for l in s.lines().filter(|l| l.contains("rm -rf")) {
                assert!(l.contains("rm -rf -- \"$d\"") || l.contains("rm -rf -- \"$OC/") || l.contains("rm -rf -- \"$s\"") || l.contains("rm -rf \"$PLUGINS/") || l.contains("rm -rf -- \"$HOME/Applications/Orbit.app\""), "{l}");
            }
        }
        // The hand commands quote the scripts so that they survive a terminal.
        let c = by_hand("AAAAC3NzaC1lZDI1NTE5AAAAIExample0000000000000000000000000000000", true);
        assert_eq!(c.len(), 2);
        assert!(Command::new("bash").args(["-n", "-c", &c[0]]).status().unwrap().success() && Command::new("bash").args(["-n", "-c", &c[1]]).status().unwrap().success());
        assert!(switch_words("admin")[1].contains(r#"user="admin" and key-owner="orbit-app""#));
    }

    /// A Spark that sent copies with Vade's stage: its key Orbit made and the marked lines go; the
    /// owner's own lines stay.
    #[test]
    fn the_sparks_trust_of_each_other_goes_and_nothing_else() {
        let h = std::env::temp_dir().join(format!("orbit-trust-{}", std::process::id()));
        let ssh = h.join(".ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        std::fs::create_dir_all(h.join(".orbit-app")).unwrap();
        std::fs::write(h.join(".orbit-app/spark-key-by-orbit"), "").unwrap();
        std::fs::write(ssh.join("id_ed25519"), "k").unwrap();
        std::fs::write(ssh.join("id_ed25519.pub"), "ssh-ed25519 AAAk orbit-app-spark-trust").unwrap();
        std::fs::write(ssh.join("authorized_keys"), "ssh-ed25519 AAAowner me@laptop\nssh-ed25519 AAAspark orbit-app-spark-trust\n").unwrap();
        std::fs::write(ssh.join("known_hosts"), "10.0.0.2 ssh-ed25519 AAAhost orbit-app-spark-trust\n").unwrap();
        let out = Command::new("bash").args(["-c", USER, "orbit-app-uninstall", ""]).env("HOME", &h).env("XDG_RUNTIME_DIR", &h).output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{said}{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(std::fs::read_to_string(ssh.join("authorized_keys")).unwrap(), "ssh-ed25519 AAAowner me@laptop\n");
        assert_eq!(std::fs::read_to_string(ssh.join("known_hosts")).unwrap(), "");
        assert!(!ssh.join("id_ed25519").exists() && !ssh.join("id_ed25519.pub").exists() && !h.join(".orbit-app").exists(), "{said}");
        std::fs::remove_dir_all(&h).unwrap();
    }

    /// The app's last step, run against a made-up home (every place it touches is under a temporary
    /// folder; sudo, pacman, omarchy and ssh are stand-ins): it waits for the window, removes Orbit's
    /// files and leaves the owner's, and removes itself.
    // The scripts under test run on Linux (the head, the Sparks) and use GNU tools.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_last_step_waits_for_the_window_then_cleans_up_and_goes() {
        let t = std::env::temp_dir().join(format!("orbit-app-uninstall-test-{}", std::process::id()));
        let (home, run, stubs) = (t.join("home"), t.join("run"), t.join("stubs"));
        for d in [home.join(".local/bin"), home.join(".config/orbit-app"), home.join(".config/omarchy/plugins/orbit-app.bar"), home.join(".local/state/omarchy/agents/usage"), run.join("orbit-app"), stubs.clone(), t.join("assets")] {
            std::fs::create_dir_all(d).unwrap();
        }
        for (f, body) in [(".local/bin/orbit-app", "x"), (".local/bin/mine", "x"), (".config/orbit-app/rack.toml", "x"), (".config/orbit-app/id_ed25519", "x"), (".config/omarchy/plugins/orbit-app.bar/Panel.qml", "x"), (".local/state/omarchy/agents/usage/orbit-app.json", "{}"), (".local/state/omarchy/agents/usage/claude.json", "{}")] {
            std::fs::write(home.join(f), body).unwrap();
        }
        std::os::unix::fs::symlink("orbit-app", home.join(".local/bin/orbit")).unwrap();
        std::fs::write(run.join("orbit-app/status.json"), "{}").unwrap();
        std::fs::write(run.join("orbit-app-wait-10.0.0.1"), "").unwrap();
        for tool in ["sudo", "pacman", "omarchy", "ssh", "notify-send", "update-desktop-database"] {
            std::fs::write(stubs.join(tool), "#!/bin/sh\nexit 1\n").unwrap();
            Command::new("chmod").arg("755").arg(stubs.join(tool)).status().unwrap();
        }
        let file = run.join("orbit-app-uninstall-1.sh");
        let mut window = Command::new("sleep").arg("1").spawn().unwrap();
        std::fs::write(&file, here_script(Some(window.id()))).unwrap();
        let started = std::time::Instant::now();
        let out = Command::new("bash")
            .arg(&file)
            .env_clear()
            .env("HOME", &home)
            .env("XDG_RUNTIME_DIR", &run)
            .env("ORBIT_APP_ASSETS", t.join("assets"))
            .env("PATH", format!("{}:/usr/bin:/bin", stubs.display()))
            .output()
            .unwrap();
        let _ = window.wait();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(started.elapsed() >= std::time::Duration::from_millis(800), "it did not wait for the window");
        assert!(started.elapsed() < std::time::Duration::from_secs(10), "it waited on after the window had ended");
        assert!(out.status.success(), "{said}");
        for gone in [".local/bin/orbit-app", ".local/bin/orbit", ".config/orbit-app", ".config/omarchy/plugins/orbit-app.bar", ".local/state/omarchy/agents/usage/orbit-app.json"] {
            assert!(!home.join(gone).exists() && std::fs::symlink_metadata(home.join(gone)).is_err(), "{gone} is still there: {said}");
        }
        assert!(home.join(".local/bin/mine").exists() && home.join(".local/state/omarchy/agents/usage/claude.json").exists());
        assert!(!run.join("orbit-app").exists() && !run.join("orbit-app-wait-10.0.0.1").exists() && !file.exists());
        std::fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn the_head_comes_last() {
        let dev = |a: &str, k: &str| Device { name: a.into(), address: a.into(), mac: String::new(), kind: k.into(), this: false, user: "u".into(), ssh: String::new(), models: String::new(), own: String::new(), drawing: String::new() };
        let r = Rack { network: "local".into(), way: String::new(), head: "h".into(), energy: Default::default(), head_tailscale: String::new(), remote: Default::default(), device: vec![dev("h", "spark"), dev("sw", "switch"), dev("a", "spark"), dev("n", "storage")] };
        let names: Vec<String> = order(&r).into_iter().map(|d| d.address).collect();
        assert_eq!(names, ["a", "n", "sw", "h"]);
        assert!(parts(&r.device[0], true).contains("keeper") && parts(&r.device[1], false).contains("imported"));
    }

    /// Not a test of its own: the sandbox in ~/rack/orbit-sweep/sandbox runs it to put Orbit on its
    /// stand-in rack the way the app does (the very functions the app calls), before an uninstall.
    /// It does nothing unless that sandbox set ORBIT_SANDBOX_PASSWORD. Steps: ORBIT_SANDBOX_STEPS.
    #[test]
    #[ignore]
    fn sandbox_setup() {
        use std::time::{Duration, Instant};
        let Ok(pw) = std::env::var("ORBIT_SANDBOX_PASSWORD") else { return };
        let steps = std::env::var("ORBIT_SANDBOX_STEPS").unwrap_or_default();
        let has = |s: &str| steps.split(',').any(|x| x == s);
        fn until<T>(s: &Arc<Mutex<T>>, done: impl Fn(&T) -> bool) {
            let t = Instant::now();
            while !done(&s.lock().unwrap()) {
                assert!(t.elapsed() < Duration::from_secs(180), "timed out");
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        let mut r = rack::load().expect("rack.toml");
        let head_of = |r: &Rack| r.device.iter().find(|d| d.address == r.head).cloned().expect("head");
        if has("prep") {
            let devs: Vec<Device> = r.device.iter().filter(|d| d.kind != "switch").cloned().collect();
            let p = prep::check(&devs, "");
            until(&p, |v| v.iter().all(|p| !matches!(p.state, prep::State::Checking)));
            prep::own(&p, String::new(), None);
            until(&p, |v| v.iter().all(|p| !matches!(p.state, prep::State::Checking | prep::State::Working(_))));
            for q in p.lock().unwrap().iter() {
                println!("prep {}: {:?} user={} own={}", q.device.address, q.state, q.device.user, q.device.own);
                if let Some(d) = r.device.iter_mut().find(|d| d.address == q.device.address && q.state == prep::State::Ready) {
                    (d.user, d.own) = (q.device.user.clone(), q.device.own.clone());
                }
            }
            rack::save(&r).unwrap();
        }
        let head = || head_of(&r);
        let sparks: Vec<Device> = r.device.iter().filter(|d| d.kind == "spark").cloned().collect();
        if has("care") {
            for d in &sparks {
                let c: crate::care::Shared = Default::default();
                crate::care::install(&c, d, pw.clone());
                until(&c, |c| c.doing.is_none());
                println!("care {}: {:?}", d.address, c.lock().unwrap().said);
                crate::care::act(&c, d, "Cool mode", &["clock-cap", "2200"]);
                until(&c, |c| c.doing.is_none());
                println!("cool {}: {:?}", d.address, c.lock().unwrap().said);
                crate::care::act(&c, d, "Updates", &["upgrade"]);
                until(&c, |c| c.doing.is_none());
                println!("upgrade {}: {:?}", d.address, c.lock().unwrap().said);
            }
        }
        if has("power") {
            for d in r.device.iter().filter(|d| d.kind == "storage" || d.kind == "computer") {
                println!("power {}: {:?}", d.address, crate::power::allow(d, &pw));
            }
        }
        if has("keep") {
            let k: crate::keep::Shared = Default::default();
            let names = sparks.iter().map(|d| d.name.clone()).collect();
            crate::keep::install(&k, &head(), names);
            until(&k, |k| k.doing.is_none() && k.said.is_some());
            println!("keeper: {:?}", k.lock().unwrap().said);
        }
        if has("remote") {
            let g: crate::remote::Shared = Default::default();
            crate::remote::install(&g, &head(), head().address, ("127.0.0.1".into(), 18080));
            until(&g, |g| g.doing.is_none() && g.said.is_some());
            println!("gateway: {:?}", g.lock().unwrap().said);
            g.lock().unwrap().said = None;
            crate::remote::open_firewall(&g, &head(), pw.clone());
            until(&g, |g| g.doing.is_none() && g.said.is_some());
            println!("firewall: {:?}", g.lock().unwrap().said);
        }
        let ctx = || crate::run::Ctx {
            head: head(),
            sparks: sparks.iter().map(|d| crate::run::Reach { device: d.clone(), name: d.name.clone() }).collect(),
            stores: r.device.iter().filter(|d| d.kind == "storage").cloned().collect(),
        };
        let job = |at: &Device, kind: &str, script: &str, wait: bool| {
            let v: crate::run::Shared = Default::default();
            crate::run::on_device(&v, &ctx(), at, kind, format!("sandbox {kind}"), script.into());
            if wait {
                until(&v, |v| v.job.as_ref().is_some_and(|j| j.ok.is_some()));
            } else {
                until(&v, |v| v.job.as_ref().is_some_and(|j| j.runs.is_some()));
            }
            println!("job {kind} on {}: {:?}", at.address, v.lock().unwrap().job.as_ref().map(|j| (j.ok, j.lines.clone())));
        };
        if has("job") {
            job(&sparks[0], "pull", "echo fetched", true);
        }
        if has("busy") {
            // A job that is still running when the uninstall comes.
            job(&sparks[1], "pull", "sleep 900", false);
        }
        if has("store") {
            if let Some(store) = ctx().stores.first() {
                let v: crate::run::Shared = Default::default();
                crate::run::store_pull(&v, &ctx(), &crate::run::KNOWN[1], store);
                until(&v, |v| v.job.as_ref().is_some_and(|j| j.ok.is_some()));
                println!("store-pull: {:?}", v.lock().unwrap().job.as_ref().map(|j| (j.ok, j.lines.clone())));
            }
        }
    }
}
