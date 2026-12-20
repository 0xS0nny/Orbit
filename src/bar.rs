//! Vade outside its own window: the desktop bar's widget and Omarchy's Agents panel.
//!
//! While the app runs it writes what it knows about the rack to a small file every two seconds
//! (`$XDG_RUNTIME_DIR/orbit-app/status.json`). `orbit-app --status` prints that file, or, when the
//! app is not open, asks the head once itself. The bar widget shows what the command prints.
//!
//! Omarchy's Agents panel shows every record in `~/.local/state/omarchy/agents/usage/`; the app
//! keeps `vade.json` there while it is open and removes it when it closes.
//!
//! A second `orbit-app` does not open a second window: it hands its wish to the one that runs.
//!
//! None of this happens for a private profile (`ORBIT_APP_HOME`): a test run must not show up on
//! the owner's bar.

use crate::engine::on_head;
use crate::prep::output;
use crate::{rack, run};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub struct Spark {
    pub name: String,
    /// Its address, and whether the helper is there to restart or power it off.
    pub address: String,
    pub power: bool,
    /// "serving", "loading" (its model is not ready yet), "stopping", "idle" or "away".
    pub state: &'static str,
    pub reading: Option<crate::live::Reading>,
}

#[derive(Default)]
pub struct Facts {
    /// The head's name while its disk waits for the password after a restart.
    pub locked: Option<String>,
    /// The head's name while it does not answer on the network (off, or starting).
    pub away: Option<String>,
    /// What runs or loads (Vade's name for it), whether it answers, and Vade's word for its phase.
    pub model: String,
    pub ready: bool,
    pub phase: String,
    /// Vade says the model is not healthy (see `run::Status::trouble`): not loading.
    pub trouble: bool,
    /// False while the first look at the rack is still out.
    pub known: bool,
    pub sparks: Vec<Spark>,
    /// The other devices: name, kind, address, whether it can be restarted and powered off, and
    /// whether it is there ("here", "away", or "" while not known).
    pub others: Vec<(String, String, String, bool, &'static str)>,
    /// Tokens a second, while the app's own chat is being answered.
    pub writing: f32,
    /// Requests the engine is answering right now.
    pub answering: u32,
    /// A model starts or stops: no device is restarted or powered off meanwhile (see `run::MOVING`).
    pub moving: bool,
}

static QUIT: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    QUIT.store(true, Ordering::Relaxed);
}

/// A signal that ends the app (logging out, `kill`) is taken up at the next tick, so the app
/// can take its record out of the Agents panel before it goes.
pub fn watch_signals() {
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: the handler only stores into an atomic, which is allowed in a signal handler.
        unsafe { libc::signal(signal, on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t) };
    }
}

pub fn asked_to_quit() -> bool {
    QUIT.load(Ordering::Relaxed)
}

pub fn private() -> bool {
    std::env::var_os("ORBIT_APP_HOME").is_some()
}

#[cfg(target_os = "macos")]
fn runtime() -> Option<PathBuf> {
    // macOS has no XDG_RUNTIME_DIR; the per-user temp folder is private to this user.
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_dir()).or_else(|| Some(std::env::temp_dir()))
}

#[cfg(not(target_os = "macos"))]
fn runtime() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_dir())
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// Vade's name for a model as people know it.
pub fn title(model: &str) -> String {
    run::KNOWN.iter().find(|k| k.name() == model || k.up.contains(&model)).map_or_else(|| model.to_string(), |k| k.title.to_string())
}

fn running(f: &Facts) -> bool {
    !f.model.is_empty() && !matches!(f.phase.as_str(), "" | "stopped")
}

/// What the bar shows, as one JSON object.
pub fn status(f: &Facts) -> Value {
    let serving = f.sparks.iter().filter(|s| s.state == "serving").count();
    let (mut used, mut total, mut watts) = (0.0, 0.0, 0.0);
    for r in f.sparks.iter().filter_map(|s| s.reading.as_ref()) {
        used += r.used;
        total += r.total;
        watts += r.watts;
    }
    let on = running(f);
    // A stop under way (Vade's phase, or the app's own stop): neither running nor loading.
    let stopping = on && f.phase.contains("stop");
    let name = title(&f.model);
    let headline = if let Some(head) = &f.locked {
        format!("{head} is waiting for its disk password")
    } else if let Some(head) = &f.away {
        format!("{head} does not answer")
    } else if !f.known {
        "Looking at the rack…".to_string()
    } else if stopping {
        format!("{name} is stopping")
    } else if on && f.ready {
        format!("{name} is running")
    } else if on && f.trouble {
        format!("{name} needs attention")
    } else if on {
        format!("{name} is loading")
    } else {
        "Nothing is running".to_string()
    };
    json!({
        "set_up": true, "reachable": f.away.is_none(), "at": now(), "headline": headline,
        "model": if on { name } else { String::new() }, "ready": on && f.ready, "loading": on && !f.ready && !stopping && !f.trouble, "trouble": on && !f.ready && !stopping && f.trouble,
        "serving": serving, "writing": f.writing, "answering": if on { f.answering } else { 0 },
        "sparks": f.sparks.iter().map(|s| {
            // Short, as on the rack page: it fits beside the buttons in the panel.
            let fact = s.reading.as_ref().map(|r| format!("{:.0}/{:.0} GB · {:.0} °C · {:.0} W", r.used, r.total, r.heat, r.watts)).unwrap_or_default();
            json!({ "name": s.name, "address": s.address, "state": s.state, "fact": fact, "can_power": s.power && !f.moving })
        }).collect::<Vec<_>>(),
        "others": f.others.iter().map(|(n, k, a, p, st)| json!({ "name": n, "kind": k, "address": a, "can_power": *p && !f.moving, "state": st })).collect::<Vec<_>>(),
        "watts": watts, "memory_used": used, "memory_total": total,
        "locked": f.locked.clone().unwrap_or_default(),
    })
}

/// The record for Omarchy's Agents panel. Its meters take shares from 0 to 1.
fn record(f: &Facts, at_ms: u64, iso: &str) -> Value {
    let share = |x: f32| (f64::from(x).clamp(0.0, 1.0) * 100.0).round() / 100.0;
    let read: Vec<&crate::live::Reading> = f.sparks.iter().filter_map(|s| s.reading.as_ref()).collect();
    let on = running(f);
    let n = f.sparks.iter().filter(|s| matches!(s.state, "serving" | "loading" | "needs attention")).count().max(1);
    // The panel writes this line beside the name without shortening it: it has to be short by itself.
    let tier = if on {
        format!("{}{} · {n} Spark{}", title(&f.model), if f.ready { "" } else if f.trouble { " needs attention" } else { " loading" }, if n == 1 { "" } else { "s" })
    } else {
        let free = f.sparks.iter().filter(|s| s.state != "away").count();
        format!("No model running · {free} Spark{} free", if free == 1 { "" } else { "s" })
    };
    let mut limits = Vec::new();
    let total: f32 = read.iter().map(|r| r.total).sum();
    if total > 0.0 {
        limits.push(json!({ "title": "Memory", "label": "Memory", "percent": share(read.iter().map(|r| r.used).sum::<f32>() / total) }));
        limits.push(json!({ "title": "Load", "label": "Load", "percent": share(read.iter().map(|r| r.load).sum::<f32>() / read.len() as f32 / 100.0) }));
    }
    json!({
        "schemaVersion": 1, "id": "orbit-app", "name": "Orbit", "ready": true,
        "tierLabel": tier, "limits": limits, "limitsFetchedAt": at_ms, "limitsStale": false,
        "usageStatusText": "", "authHelpText": "",
        "hasLocalStats": false, "hasPromptStats": false, "updatedAt": iso,
    })
}

fn record_path() -> Option<PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    let omarchy = state.join("omarchy");
    // Only on a desktop that has Omarchy's Agents panel.
    omarchy.is_dir().then(|| omarchy.join("agents/usage/orbit-app.json"))
}

fn status_path() -> Option<PathBuf> {
    runtime().map(|r| r.join("orbit-app/status.json"))
}

fn put(path: &PathBuf, text: String) -> bool {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, path).is_ok()
}

/// `YYYY-MM-DDTHH:MM:SS+00:00` from unix seconds.
fn iso(secs: u64) -> String {
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe as i64 + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}+00:00", rem / 3600, (rem % 3600) / 60, rem % 60)
}

/// Called every two seconds while the app is open on a rack. `last` is the panel record as it
/// was written last: the panel redraws on every change of its file, so it is written only then.
pub fn publish(f: &Facts, last: &mut String) {
    if private() {
        return;
    }
    if let Some(path) = status_path() {
        put(&path, status(f).to_string());
    }
    if let Some(path) = record_path() {
        let body = record(f, 0, "").to_string();
        if *last != body && put(&path, record(f, now() * 1000, &iso(now())).to_string()) {
            *last = body;
        }
    }
}

/// The app closes: the bar asks the head itself from now on, and the panel forgets Vade.
pub fn clear() {
    if private() {
        return;
    }
    for path in [status_path(), record_path(), socket()].into_iter().flatten() {
        let _ = std::fs::remove_file(path);
    }
}

/// `orbit-app --status`: one JSON object for the bar.
pub fn status_cmd() {
    let fresh = status_path()
        .filter(|_| !private())
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(|v| now().saturating_sub(v["at"].as_u64().unwrap_or(0)) < 8);
    if let Some(v) = fresh {
        println!("{v}");
        return;
    }
    let Some(rack) = rack::load() else {
        println!("{}", json!({ "set_up": false, "reachable": false, "headline": "Orbit is not set up yet", "model": "", "ready": false, "loading": false, "serving": 0, "writing": 0, "answering": 0, "sparks": [], "others": [] }));
        return;
    };
    // The app is not open: one question to the head, nothing about each Spark.
    // Vade's status, then the start or stop of Orbit's that runs there (a last line of its own).
    let said = rack.device.iter().find(|d| d.address == rack.head).map(|head| output(&mut on_head(head, &format!("{}; printf '%s\\n' \"$W\"", crate::run::status_cmd())), None));
    let (vade, moving) = said.as_ref().and_then(|s| s.as_ref().ok()).map(|t| status_and_job(t)).unwrap_or_default();
    let v: Option<Value> = serde_json::from_str(vade.trim()).ok();
    let mut f = Facts { known: true, moving: !moving.trim().is_empty(), ..Facts::default() };
    if let Some(v) = &v {
        f.model = v["model"].as_str().unwrap_or("").to_string();
        f.phase = v["phase"].as_str().unwrap_or("").to_string();
        f.ready = v["ready"].as_bool().unwrap_or(false);
        f.trouble = crate::run::trouble(v).is_some();
    }
    // What can be powered from here, as the app found it last, and what is there right now.
    let ways = crate::power::known();
    let there = crate::here::once(&rack.device, &rack.head);
    for d in &rack.device {
        let name = if d.name.is_empty() { d.address.clone() } else { d.name.clone() };
        let power = ways.contains_key(&d.address) && !d.this;
        let state = match there.get(&d.address) {
            Some(false) => "away",
            Some(true) if d.kind != "spark" => "here",
            _ => "",
        };
        if d.kind == "spark" {
            f.sparks.push(Spark { name, address: d.address.clone(), power: power && state != "away", state, reading: None });
        } else {
            f.others.push((name, d.kind.clone(), d.address.clone(), power && state != "away", state));
        }
    }
    // The head does not answer: perhaps it restarted and its disk waits for the password.
    if v.is_none() && crate::unlock::waiting().is_some() {
        f.locked = rack.device.iter().find(|d| d.address == rack.head).map(|d| if d.name.is_empty() { d.address.clone() } else { d.name.clone() });
    }
    let mut out = status(&f);
    if v.is_none() && f.locked.is_none() {
        out["reachable"] = json!(false);
        out["headline"] = json!("The rack's head does not answer");
    }
    println!("{out}");
}

/// `orbit-app --power ADDRESS restart|off`: a device restarts or powers off, the way it allows
/// (see `power`: a Spark's helper, the switch's RouterOS, sudo for that one command). The bar asks
/// twice before it sends this. The open app is told, so the device says "restarting…" there.
pub fn power_cmd(address: &str, what: &str) -> i32 {
    let Some(d) = rack::load().and_then(|r| r.device.into_iter().find(|d| d.address == address || d.name == address)) else {
        eprintln!("No device of the rack is called {address}.");
        return 1;
    };
    let restart = match what {
        "restart" => true,
        "off" => false,
        _ => {
            eprintln!("Say restart or off.");
            return 1;
        }
    };
    if d.this {
        eprintln!("Restart this computer from its own desktop.");
        return 1;
    }
    // Not while a model starts or stops: Vade would keep its record of the run on a Spark that
    // went off during it, and could not stop that run any more. (A head that does not answer
    // runs nothing.)
    if let Some(head) = rack::load().and_then(|r| r.device.iter().find(|h| h.address == r.head).cloned()) {
        if let Ok(w) = output(&mut on_head(&head, crate::run::MOVING), None) {
            if let Some(word) = moving_word(w.trim()) {
                eprintln!("The model {word} on the rack: {} waits until that has ended.", d.name);
                return 1;
            }
        }
    }
    // As found last; a Spark's helper or a device not looked at yet is asked now.
    let way = crate::power::known().remove(&d.address).or_else(|| crate::power::look(&d, d.kind == "spark"));
    let Some(way) = way else {
        eprintln!("{} cannot be restarted or powered off from here: the app is not allowed to do that.", d.name);
        return 1;
    };
    match crate::power::act(&d, &way, restart) {
        Ok(said) => {
            forward(&format!("mark {} {}", d.address, if restart { "restarting" } else { "off" }));
            println!("{said}");
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// `orbit-app --shell ADDRESS`: a terminal on that device.
pub fn shell_cmd(address: &str) -> i32 {
    match rack::load().and_then(|r| r.device.into_iter().find(|d| d.address == address || d.name == address)) {
        Some(d) => match crate::term::shell(&d) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{e}");
                1
            }
        },
        None => {
            eprintln!("No device of the rack is called {address}.");
            1
        }
    }
}

/// The head's answer to the bar's question: Vade's status, and on the last line the start or stop
/// of Orbit's that runs there (empty when none does, and the status is empty during a stop).
fn status_and_job(t: &str) -> (&str, &str) {
    t.strip_suffix('\n').unwrap_or(t).rsplit_once('\n').unwrap_or(("", ""))
}

/// What `run::MOVING` said, in words: "is being started", "is being stopped", or none.
pub fn moving_word(w: &str) -> Option<&'static str> {
    match w {
        "start" => Some("is being started"),
        "stop" => Some("is being stopped"),
        _ => None,
    }
}

/// `orbit-app --stop`: Vade's own stop, on the head. It is marked there the way the app marks
/// its own (`stop.pid`), so that nothing restarts or powers off a device while it runs.
pub fn stop_cmd() -> i32 {
    let Some(rack) = rack::load() else {
        eprintln!("Orbit is not set up yet.");
        return 1;
    };
    let Some(head) = rack.device.iter().find(|d| d.address == rack.head) else {
        eprintln!("No device runs the rack.");
        return 1;
    };
    match output(&mut on_head(head, "rm -f ~/.orbit-app/wanted; mkdir -p ~/.orbit-app && echo $$ > ~/.orbit-app/stop.pid; vade down 2>&1"), None) {
        Ok(said) => {
            println!("{said}");
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn socket() -> Option<PathBuf> {
    runtime().map(|r| r.join("orbit-app.sock"))
}

/// Hands a wish ("open models") to the app that already runs. False: none runs.
pub fn forward(wish: &str) -> bool {
    let Some(path) = socket().filter(|_| !private()) else { return false };
    match UnixStream::connect(&path) {
        Ok(mut s) => {
            let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
            s.write_all(format!("{wish}\n").as_bytes()).is_ok()
        }
        Err(_) => false,
    }
}

/// Listens for the wishes of later starts. They are taken up at the app's next tick.
pub fn listen() -> Option<Arc<Mutex<Vec<String>>>> {
    let path = socket().filter(|_| !private())?;
    // Nobody answered there (see `forward`): what is left is from an app that is gone.
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).ok()?;
    let wishes = Arc::new(Mutex::new(Vec::new()));
    let out = wishes.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut line = String::new();
            if BufReader::new(stream.take(200)).read_line(&mut line).is_ok() {
                out.lock().unwrap().push(line.trim().to_string());
            }
        }
    });
    Some(wishes)
}

#[cfg(test)]
mod tests {

    #[test]
    fn power_is_not_offered_while_a_model_starts_or_stops() {
        assert_eq!(super::status_and_job("{\"phase\":\"running\"}\n\n"), ("{\"phase\":\"running\"}", ""));
        assert_eq!(super::status_and_job("\nstop\n"), ("", "stop"));
        assert_eq!(super::status_and_job("{\"phase\":\"loading\"}\nstart\n"), ("{\"phase\":\"loading\"}", "start"));
        assert_eq!(super::moving_word("stop"), Some("is being stopped"));
        assert_eq!(super::moving_word(""), None);
        let spark = super::Spark { name: "a".into(), address: "10.0.0.2".into(), power: true, state: "", reading: None };
        let mut f = super::Facts { known: true, sparks: vec![spark], others: vec![("nas".into(), "storage".into(), "10.0.0.9".into(), true, "here")], ..super::Facts::default() };
        let can = |f: &super::Facts| { let v = super::status(f); (v["sparks"][0]["can_power"].as_bool(), v["others"][0]["can_power"].as_bool()) };
        assert_eq!(can(&f), (Some(true), Some(true)));
        f.moving = true;
        assert_eq!(can(&f), (Some(false), Some(false)));
    }

    use super::*;
    use crate::live::Reading;

    fn rack(model: &str, phase: &str, ready: bool) -> Facts {
        let spark = |name: &str, state| Spark { name: name.into(), address: String::new(), power: false, state, reading: Some(Reading { used: 30.0, total: 120.0, load: 50.0, heat: 40.0, watts: 20.0 }) };
        Facts { locked: None, away: None, model: model.into(), phase: phase.into(), ready, trouble: false, known: true, sparks: vec![spark("a", "serving"), spark("b", "serving")], others: vec![("box".into(), "storage".into(), "10.0.0.3".into(), false, "here")], writing: 0.0, answering: 0, moving: false }
    }

    #[test]
    fn the_bar_and_the_panel_say_what_runs() {
        let on = rack("inkling-2-small", "ready", true);
        let s = status(&on);
        assert_eq!(s["headline"], "Inkling 2 Small is running");
        assert_eq!(s["serving"], 2);
        assert_eq!(s["watts"], 40.0);
        assert_eq!(s["sparks"][0]["fact"], "30/120 GB · 40 °C · 20 W");
        let r = record(&on, 0, "");
        assert_eq!(r["tierLabel"], "Inkling 2 Small · 2 Sparks");
        assert_eq!(r["limits"][0]["percent"], 0.25);
        assert_eq!(r["limits"][1]["percent"], 0.5);
        // A stopped rack keeps Vade's last model in its status: that is not a running one.
        let off = rack("inkling-2-small", "stopped", false);
        assert_eq!(status(&off)["headline"], "Nothing is running");
        assert_eq!(status(&off)["model"], "");
        assert_eq!(record(&off, 0, "")["tierLabel"], "No model running · 2 Sparks free");
        assert_eq!(status(&rack("qwen", "loading", false))["headline"], "Qwen3.8 Flash-Next FP4-Local is loading");
        let s = status(&rack("qwen", "stopping", true));
        assert_eq!((s["headline"].as_str(), s["loading"].as_bool()), (Some("Qwen3.8 Flash-Next FP4-Local is stopping"), Some(false)));
        // Vade says it is not healthy: not loading.
        let s = status(&Facts { trouble: true, ..rack("qwen", "running", false) });
        assert_eq!((s["headline"].as_str(), s["loading"].as_bool()), (Some("Qwen3.8 Flash-Next FP4-Local needs attention"), Some(false)));
        assert_eq!(s["trouble"].as_bool(), Some(true));
    }

    #[test]
    fn dates_are_written_as_the_panel_reads_them() {
        assert_eq!(iso(0), "1970-01-01T00:00:00+00:00");
        assert_eq!(iso(1_796_169_600), "2026-12-02T00:00:00+00:00");
    }
}
