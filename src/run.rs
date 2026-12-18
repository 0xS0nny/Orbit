//! Running a model, with Vade's own commands on the head: which of Vade's models are on which
//! Spark, the plan Vade prints before a start (`vade up … --dry-run`), its check of the cables
//! (`vade doctor --fabric --ring`), the start (`vade up`) and the stop (`vade down`).
//!
//! Only the start and the stop change anything, and they run only when the owner asks.

use crate::engine::{on_head, safe};
use crate::prep::output;
use crate::rack::Device;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A model Vade serves, as Vade's guide names it: the pinned revision, its size, and on how
/// many Sparks it runs.
pub struct Known {
    pub title: &'static str,
    pub repo: &'static str,
    pub revision: &'static str,
    pub gb: f32,
    pub sparks: &'static [usize],
    /// What stands between `vade up` and `--sparks`.
    pub up: &'static [&'static str],
    pub note: &'static str,
    /// What it is good for, in a sentence (from running each on a rack of four Sparks).
    pub good: &'static str,
    /// Vade's own name for its download, where its guide gives one (`vade pull ergo` also takes
    /// the draft model beside the checkpoint); else the pinned `repo@revision`.
    pub pull: &'static str,
}

impl Known {
    /// What follows `vade pull`.
    pub fn pull_words(&self) -> String {
        if self.pull.is_empty() { format!("{}@{}", self.repo, self.revision) } else { self.pull.to_string() }
    }

    /// Who made the model (not who packed this copy: NVIDIA's FP4-Local builds are of Alibaba's
    /// Qwen and Z.ai's GLM). The model list is grouped by it.
    pub fn maker(&self) -> &'static str {
        match self.title.split(' ').next().unwrap_or("") {
            t if t.starts_with("Qwen") => "Alibaba",
            "Inkling" => "Thinking Machines",
            "GLM" => "Z.ai",
            "Ergo" => "Amazon",
            _ => "Others",
        }
    }

    /// Vade's own name for it, as its setup and its plan spell it.
    pub fn name(&self) -> String {
        self.repo.rsplit('/').next().unwrap_or("").to_lowercase()
    }
}

pub const KNOWN: [Known; 7] = [
    Known { title: "Inkling 2 Small", repo: "thinkingmachines/Inkling-2-Small", revision: "885d78bfca61a7e9a498e33cfa7ad35850533b8c", gb: 393.5, sparks: &[4, 8], up: &["inkling-2-small"], note: "text and images, up to 1M context", good: "The strongest answers here, for hard questions and very long documents. Every answer takes all its Sparks, so it is slower than the smaller models.", pull: "" },
    Known { title: "Inkling 2 Mini", repo: "thinkingmachines/Inkling-2-Mini", revision: "b85c3cfa615fc413cc9af3379f491b963f3b586a", gb: 20.2, sparks: &[1, 2, 4], up: &["inkling"], note: "text and images", good: "A quick everyday model for chat and agents, and it reads images. The fastest here for a single chat.", pull: "" },
    Known { title: "Qwen3.8 Flash-Next FP4-Local", repo: "nvidia/Qwen3.8-Flash-Next-FP4-Local", revision: "b9ce18a6887e18c089fdea8509a33e63429a3300", gb: 102.3, sparks: &[1, 2, 4], up: &["qwen"], note: "text", good: "Text only. It reads long prompts quickly; no images and no strict JSON.", pull: "" },
    Known { title: "Qwen3.8 Flash-Next FP8", repo: "Qwen/Qwen3.8-Flash-Next-FP8", revision: "236dfdf285828023ca3bcd3f37366c58a3469b13", gb: 185.6, sparks: &[2, 4], up: &["--fp8"], note: "text", good: "Text only: Qwen3.8 in its original FP8 weights. Slower to start and to answer than its FP4-Local build.", pull: "" },
    Known { title: "GLM 5.3 Flash FP4-Local", repo: "nvidia/GLM-5.3-Flash-FP4-Local", revision: "76348ddb2be2e35e39ecfc00e75dc07703f4f3d5", gb: 177.5, sparks: &[2, 4], up: &[], note: "text", good: "Text only, for a few long tasks at a time: it answers slower than the others and takes fewer chats at once.", pull: "" },
    // Vade's guide (0.4.0): "vade up qwen4" on one Spark, "--sparks 2" or "--sparks 4" as one group
    // over the cables (built-in MTP 2, up to 1,048,576 tokens of context, text and images);
    // "--replicas N" for one-Spark copies, "--replicas N --pairs" for copies on pairs of Sparks.
    Known { title: "Qwen4 35B-A3B FP8", repo: "Qwen/Qwen4-35B-A3B-FP8", revision: "7e689cc8aa1658cac9c3186dacd502852f312385", gb: 60.2, sparks: &[1, 2, 4], up: &["qwen4"], note: "text and images, up to 1M context", good: "An all-rounder for coding agents and chat: images, tools, strict JSON and up to 1M context. On pairs, the fastest here for many chats.", pull: "qwen4" },
    // Vade's help: "vade pull ergo" on each of eight Sparks (the checkpoint and its Ergo-dspark
    // draft, 6.5 GB), then "vade up ergo --sparks 8" from a controller.
    Known { title: "Ergo", repo: "Amazon-FMR/Ergo", revision: "746d7568105afa62f08e88f7632cef007897e1be", gb: 626.1, sparks: &[8], up: &["ergo"], note: "text, up to 1M context, with its own draft model (6.5 GB more)", good: "The largest model Vade runs: it needs eight Sparks.", pull: "ergo" },
];

/// A Spark as the head types it after `ssh`.
#[derive(Clone, Debug)]
pub struct Reach {
    pub device: Device,
    pub name: String,
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub phase: String,
    pub ready: bool,
    pub model: String,
    pub endpoint: String,
    /// Copies of the model, each its own server behind one address (`vade up --replicas N`), as
    /// Vade's `server_sets` lists them; 0 for one server. Copies on pairs of Sparks: `paired`.
    pub copies: usize,
    pub paired: bool,
    /// Vade could not check every Spark: another of its operations held one ("Retry shortly").
    /// Its `ready` is then no answer either way.
    pub unsure: bool,
    /// Vade says the model is not healthy (its `errors`, other than a Spark busy for a moment):
    /// it is not loading, and waiting does not help; Vade's advice is to stop it before it is
    /// started again. Its first error, and whether the failed check is the head's connection to
    /// the Sparks (it does not come back when the head restarts while the Sparks keep running).
    pub trouble: String,
    pub tunnel: bool,
    /// Requests the engine is answering right now, by its own count, and the most it answers at
    /// once (Vade 0.4.2's `active_slot_limit`; 0 where Vade does not say, as for copies).
    pub active: u32,
    pub slots: u32,
    /// The engine's own counters (`/metrics`): requests waiting, answers finished, tokens read
    /// and written by finished answers (they move when an answer ends), prompt tokens taken from
    /// its cache, its session memory in use and in all (bytes), and the prefix cache's hit share.
    pub queued: u32,
    pub total: f64,
    pub prompt: f64,
    pub completion: f64,
    pub cached: f64,
    pub kv_used: f64,
    pub kv_capacity: f64,
    pub hit_ratio: f64,
    /// How long the engine took to its first token (Vade 0.4.0's `vade_ttft_seconds`): for the
    /// last answer, and in all with how many answers (for the average). 0 when not reported.
    pub ttft_last: f64,
    pub ttft_sum: f64,
    pub ttft_count: f64,
    /// Orbit's door on the head counts tokens as they stream (`spark/gateway.py`): whether it is
    /// there, the answers being written through it (tokens so far, seconds, tokens a second now,
    /// still reading the question), their tokens a second together, the last one that ended
    /// (tokens, seconds, tokens a second) and the tokens of the last minute.
    pub door: bool,
    pub streams: Vec<(f64, f64, f64, bool)>,
    pub live_tps: f64,
    pub last: Option<(f64, f64, f64)>,
    pub minute_tokens: f64,
}

/// The door's live report, into a status.
fn read_live(s: &mut Status, text: &str) {
    let Some(json) = text.lines().find(|l| l.starts_with("{\"streams\"")) else {
        s.door = false;
        return;
    };
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let n = |x: &serde_json::Value| x.as_f64().unwrap_or(0.0);
    s.door = true;
    s.streams = v["streams"].as_array().map(|a| a.iter().map(|x| (n(&x["tokens"]), n(&x["seconds"]), n(&x["tps"]), x["reading"].as_bool().unwrap_or(false))).collect()).unwrap_or_default();
    s.live_tps = n(&v["tps"]);
    s.last = v["last"].is_object().then(|| (n(&v["last"]["tokens"]), n(&v["last"]["seconds"]), n(&v["last"]["tps"])));
    s.minute_tokens = n(&v["minute_tokens"]);
}

/// The engine's counters alone, read every second while a model serves (cheap: no `vade status`).
pub fn counters(shared: &Shared, c: &Ctx) {
    static ASKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let endpoint = shared.lock().unwrap().status.as_ref().filter(|s| s.ready).map(|s| s.endpoint.clone()).unwrap_or_default();
    let Some(base) = endpoint.strip_suffix("/v1").filter(|b| b.starts_with("http://") && b.chars().all(|ch| ch.is_ascii_alphanumeric() || ":/._-".contains(ch))).map(str::to_string) else { return };
    if ASKING.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    let (out, head) = (shared.clone(), c.head.clone());
    std::thread::spawn(move || {
        let said = output(&mut on_head(&head, &format!("curl -s -m 2 {base}/metrics | grep '^vade_'; echo; curl -s -m 1 http://127.0.0.1:{}/orbit/live; echo", crate::remote::PORT)), None).unwrap_or_default();
        ASKING.store(false, std::sync::atomic::Ordering::Release);
        if !said.contains("vade_requests_total") {
            return;
        }
        let mut v = out.lock().unwrap();
        if let Some(s) = v.status.as_mut().filter(|s| s.ready) {
            s.active = active(&said);
            (s.queued, s.total, s.prompt, s.completion) = (metric(&said, "vade_requests_queued") as u32, metric(&said, "vade_requests_total"), metric(&said, "vade_tokens_prompt_total"), metric(&said, "vade_tokens_completion_total"));
            (s.cached, s.kv_used) = (metric(&said, "vade_tokens_cached_total"), metric(&said, "vade_kv_cache_used_bytes"));
            first_token(s, &said);
            read_live(s, &said);
        }
    });
}

/// The time to the first token, from the engine's (or its gateway's) `/metrics`.
fn first_token(s: &mut Status, text: &str) {
    (s.ttft_last, s.ttft_sum, s.ttft_count) = (metric(text, "vade_ttft_seconds_last"), metric(text, "vade_ttft_seconds_sum"), metric(text, "vade_ttft_seconds_count"));
}

/// One number from the engine's `/metrics` text.
fn metric(text: &str, name: &str) -> f64 {
    text.lines().filter(|l| l.split_whitespace().next() == Some(name)).filter_map(|l| l.rsplit(' ').next()?.trim().parse::<f64>().ok()).sum()
}

/// What runs, measured from the engine's counters as the app reads them: the speed of the answers
/// that finished (tokens written while the engine was answering), and over the last minute.
/// The engine counts an answer's tokens when it ends, so these follow the answers, not each token.
#[derive(Clone, Debug, Default)]
pub struct Meter {
    last: Option<(std::time::Instant, f64, f64, u32)>,
    busy: f64,
    /// Tokens a second of the answers that finished last, and their tokens per answer.
    pub last_answer: Option<(f64, f64)>,
    samples: std::collections::VecDeque<(std::time::Instant, f64)>,
    started: Option<std::time::Instant>,
}

impl Meter {
    pub fn feed(&mut self, s: &Status) {
        let now = std::time::Instant::now();
        match self.last {
            // The engine started again: its counters with it.
            Some((_, c0, n0, _)) if s.completion < c0 || s.total < n0 => {
                *self = Meter::default();
                return self.feed(s);
            }
            Some((t0, c0, n0, a0)) => {
                if a0 > 0 || s.active > 0 {
                    // An answer that just began started somewhere in the last second: half of it is counted.
                    let start = if a0 == 0 && self.busy == 0.0 { 0.5 } else { 0.0 };
                    self.busy += now.duration_since(t0).as_secs_f64() + start;
                }
                if s.total > n0 {
                    let (written, answers) = (s.completion - c0, s.total - n0);
                    if self.busy > 0.3 && written > 0.0 {
                        self.last_answer = Some((written / self.busy, written / answers));
                    }
                    self.busy = 0.0;
                }
            }
            None => {}
        }
        self.last = Some((now, s.completion, s.total, s.active));
        self.started.get_or_insert(now);
        if self.samples.back().is_none_or(|(_, c)| *c != s.completion) {
            self.samples.push_back((now, s.completion));
        }
        // The oldest sample before the minute stays: it is where the minute's count starts.
        while self.samples.len() > 1 && self.samples.get(1).is_some_and(|(t, _)| now.duration_since(*t).as_secs() >= 60) {
            self.samples.pop_front();
        }
    }

    /// Tokens written a second over the last minute (from the answers that finished in it).
    pub fn minute(&self) -> Option<f64> {
        let (a, b) = (self.samples.front()?, self.samples.back()?);
        // Over the minute, or over as long as it has been watched when that is shorter.
        let secs = self.started?.elapsed().as_secs_f64().min(60.0);
        (b.1 > a.1 && secs > 5.0).then(|| (b.1 - a.1) / secs)
    }
}


/// How one of Vade's models stands on one Spark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Held {
    Yes,
    /// The folder is there with another revision than the one Vade pins.
    Other,
    No,
}

/// A place a model's folder can be copied from: its name, how the head types it after `ssh`,
/// and the folder there.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub name: String,
    pub ssh: String,
    pub dir: String,
}

#[derive(Clone, Debug, Default)]
pub struct Job {
    /// Told apart from the others that run at the same time.
    pub id: u64,
    /// The devices it works on (addresses): a job that shares none with it can run beside it.
    pub touches: Vec<String>,
    /// Its files' name on the device it runs on (`copy-1a2b3c4d`), and the model it is about.
    pub base: String,
    pub model: Option<usize>,
    /// plan, cables, start or stop.
    pub kind: String,
    pub lines: Vec<String>,
    /// How it ended, once it has.
    pub ok: Option<bool>,
    /// Where a long one runs and its process, so it can be stopped.
    pub runs: Option<(Device, u32)>,
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub checking: bool,
    pub status: Option<Status>,
    /// How many looks at what runs in a row the head did not answer.
    pub missed: u32,
    /// The machines the head's own Vade setup names, if it has one.
    pub setup: Vec<String>,
    /// Per Spark address, per model (index in `KNOWN`): is it there.
    pub held: BTreeMap<String, Vec<Held>>,
    /// Sparks that did not answer the last look (by address): what is shown for them is what
    /// was known before, never "not there".
    pub unasked: Vec<String>,
    /// Per Spark address, per model: the size Vade reports for its copy (0: none).
    pub bytes: BTreeMap<String, Vec<u64>>,
    /// Per model (index in `KNOWN`): where it could be copied from, storage first.
    pub sources: Vec<Vec<Source>>,
    pub error: Option<String>,
    /// The job shown first: the one started last.
    pub job: Option<Job>,
    /// The jobs that run on the head now, whichever Orbit started them (from the last look).
    pub head_jobs: Vec<HeadJob>,
    /// Every job of this session that runs, and the last few that ended.
    pub jobs: Vec<Job>,
}

impl View {
    /// Something that concerns the whole rack is under way (a first look, a start, a stop, a
    /// check of the running engine): nothing else of that sort starts meanwhile.
    pub fn busy(&self) -> bool {
        self.checking || self.jobs.iter().any(|j| j.ok.is_none() && RACK_WIDE.contains(&j.kind.as_str()))
    }

    /// The job that runs on any of these devices, if one does: a new one there waits for it.
    pub fn busy_on(&self, devices: &[String]) -> Option<&Job> {
        self.jobs.iter().find(|j| j.ok.is_none() && (RACK_WIDE.contains(&j.kind.as_str()) || j.touches.iter().any(|t| devices.contains(t))))
    }

    /// The jobs that run now.
    pub fn running_jobs(&self) -> impl Iterator<Item = &Job> {
        self.jobs.iter().filter(|j| j.ok.is_none())
    }

    /// The newest job of one kind.
    pub fn of_kind(&self, kind: &str) -> Option<&Job> {
        self.jobs.iter().rev().find(|j| j.kind == kind)
    }

    pub fn running(&self) -> bool {
        self.status.as_ref().is_some_and(|s| s.ready || matches!(s.phase.as_str(), "starting" | "running" | "ready" | "loading"))
    }
}

pub type Shared = Arc<Mutex<View>>;

fn parse_status(text: &str) -> Option<Status> {
    let v: serde_json::Value = serde_json::from_str(text.trim()).ok()?;
    let word = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let servers = v["server_sets"].as_array().map_or(0, |a| a.len());
    let paired = servers > 1 && v["server_sets"].as_array().is_some_and(|a| a.iter().all(|s| s["machines"].as_array().is_some_and(|m| m.len() == 2)));
    let unsure = busy(&v);
    let trouble = trouble(&v).unwrap_or_default();
    let tunnel = !trouble.is_empty() && v["checks"].as_array().is_some_and(|c| c.iter().any(|c| c["name"].as_str() == Some("tunnel") && c["ok"].as_bool() == Some(false)));
    Some(Status { phase: word("phase"), ready: v["ready"].as_bool().unwrap_or(false), model: word("model"), endpoint: word("endpoint"), copies: if servers > 1 { servers } else { 0 }, paired, unsure, trouble, tunnel, slots: v["active_slot_limit"].as_u64().map_or(0, |n| n.min(u32::MAX as u64) as u32), ..Status::default() })
}

/// Vade's first error when it says the model is not healthy; none while a Spark was only busy
/// with another of its operations (that passes by itself).
pub fn trouble(v: &serde_json::Value) -> Option<String> {
    if busy(v) {
        return None;
    }
    v["errors"].as_array()?.iter().filter_map(|e| e.as_str()).map(str::trim).find(|e| !e.is_empty()).map(str::to_string)
}

/// Whether Vade's status says one of its Sparks was busy with another of its operations.
pub fn busy(v: &serde_json::Value) -> bool {
    v["errors"].as_array().is_some_and(|e| e.iter().any(|x| x.as_str().is_some_and(|t| t.contains("Retry shortly"))))
}

/// The size of each known model's copy, as Vade reports it (0 where there is none).
fn parse_bytes(text: &str) -> Vec<u64> {
    let v: serde_json::Value = serde_json::from_str(text.trim()).unwrap_or_default();
    let models = v["models"].as_array().cloned().unwrap_or_default();
    KNOWN.iter().map(|k| models.iter().find(|m| m["repo"].as_str() == Some(k.repo) || m["name"].as_str() == Some(k.repo)).and_then(|m| m["bytes"].as_u64()).unwrap_or(0)).collect()
}

fn parse_held(text: &str) -> Vec<Held> {
    let v: serde_json::Value = serde_json::from_str(text.trim()).unwrap_or_default();
    let models = v["models"].as_array().cloned().unwrap_or_default();
    KNOWN
        .iter()
        .map(|k| match models.iter().find(|m| m["repo"].as_str() == Some(k.repo) || m["name"].as_str() == Some(k.repo)) {
            Some(m) if m["commit"].as_str() == Some(k.revision) && m["support"]["state"].as_str() == Some("supported") => Held::Yes,
            Some(_) => Held::Other,
            None => Held::No,
        })
        .collect()
}

/// Who a command is about: the head, the Sparks as the head names them, and the storage boxes.
#[derive(Clone, Debug)]
pub struct Ctx {
    pub head: Device,
    pub sparks: Vec<Reach>,
    pub stores: Vec<Device>,
}

fn refresh(shared: &Shared, c: &Ctx) {
    let mut status = output(&mut on_head(&c.head, &status_cmd()), None).ok().and_then(|t| parse_status(&t));
    // Vade still busy after its retry: what was known about the same model stays.
    if let Some(s) = status.as_mut().filter(|s| s.unsure)
        && let Some(old) = shared.lock().unwrap().status.as_ref().filter(|o| o.model == s.model)
    {
        s.ready = old.ready;
    }
    let setup = output(&mut on_head(&c.head, "vade config --json 2>/dev/null"), None)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(t.trim()).ok())
        .and_then(|v| v["settings"]["machines"].as_array().map(|a| a.iter().filter_map(|m| m.as_str().map(str::to_string)).collect::<Vec<_>>()))
        .unwrap_or_default();
    // Every Spark at the same time, asked the same way (also one the app itself runs on). A
    // failed answer is asked twice more; one that still fails keeps what was known.
    let asks: Vec<_> = c
        .sparks
        .iter()
        .map(|s| {
            let d = s.device.clone();
            std::thread::spawn(move || {
                for attempt in 0..3 {
                    if attempt > 0 {
                        std::thread::sleep(std::time::Duration::from_millis(1500));
                    }
                    if let Ok(said) = output(&mut on_head(&d, "vade models --json 2>/dev/null"), None) {
                        if serde_json::from_str::<serde_json::Value>(said.trim()).is_ok_and(|v| v["models"].is_array()) {
                            return (d.address, Some((parse_held(&said), parse_bytes(&said))));
                        }
                    }
                }
                (d.address, None)
            })
        })
        .collect();
    let (before, bytes_before) = {
        let v = shared.lock().unwrap();
        (v.held.clone(), v.bytes.clone())
    };
    let (mut held, mut unasked, mut bytes) = (BTreeMap::new(), vec![], BTreeMap::new());
    for a in asks {
        let Ok((ip, got)) = a.join() else { continue };
        match got {
            Some((h, b)) => {
                held.insert(ip.clone(), h);
                bytes.insert(ip, b);
            }
            None => {
                if let Some(h) = before.get(&ip) {
                    held.insert(ip.clone(), h.clone());
                }
                if let Some(b) = bytes_before.get(&ip) {
                    bytes.insert(ip.clone(), b.clone());
                }
                unasked.push(ip);
            }
        }
    }
    // Where each model could be copied from: a Spark that holds it, or a storage box whose
    // folder has it (asked from the head, which is where a copy would run).
    let mut sources: Vec<Vec<Source>> = KNOWN
        .iter()
        .enumerate()
        .map(|(i, k)| c.sparks.iter().filter(|s| held.get(&s.device.address).and_then(|h| h.get(i)) == Some(&Held::Yes)).map(|s| Source { name: s.device.name.clone(), ssh: s.name.clone(), dir: format!("models/{}", k.repo) }).collect())
        .collect();
    for store in c.stores.iter().filter(|d| safe(&d.ssh) && plain(&d.models)) {
        let repos: Vec<&str> = KNOWN.iter().map(|k| k.repo).collect();
        let ask = format!("ssh -o BatchMode=yes -o ConnectTimeout=5 {} \"for r in {}; do test -f {}/\\$r/config.json && echo \\$r; done; true\"", store.ssh, repos.join(" "), store.models.trim_end_matches('/'));
        let said = output(&mut on_head(&c.head, &ask), None).unwrap_or_default();
        for (i, k) in KNOWN.iter().enumerate() {
            if said.lines().any(|l| l.trim() == k.repo) {
                sources[i].insert(0, Source { name: if store.name.is_empty() { store.address.clone() } else { store.name.clone() }, ssh: store.ssh.clone(), dir: format!("{}/{}", store.models.trim_end_matches('/'), k.repo) });
            }
        }
    }
    let mut v = shared.lock().unwrap();
    v.error = status.is_none().then(|| "Vade on the head does not answer `vade status`.".to_string());
    (v.status, v.setup, v.held, v.unasked, v.bytes, v.sources, v.checking) = (status, setup, held, unasked, bytes, sources, false);
}

/// Orbit's own start or stop that runs on the head (`start`, `stop`, or nothing), in `$W`.
macro_rules! which_job {
    () => {
        r#"W=; L=; for f in ~/.orbit-app/start.pid ~/.orbit-app/stop.pid; do p=$(cat "$f" 2>/dev/null) && kill -0 "$p" 2>/dev/null && { W=$(basename "$f" .pid); L=${f%.pid}.log; }; done"#
    };
}

/// Vade's status into `$S` on the head. With copies, `vade status` reaches each Spark under that
/// Spark's lock; when another of Vade's operations holds one at that moment (another status
/// question, say), Vade answers not ready with "Retry shortly", and it is asked once more after
/// two seconds, as it advises.
///
/// While Orbit's own start or stop runs on the head, Vade is not asked: with copies its status
/// takes each Spark's lock, and a start that finds a Spark locked stops (Vade runs its operations
/// one after the other). During a start the model is the one its launch plan names, loading;
/// during a stop nothing is said (what was known stays).
pub const ASK_STATUS: &str = concat!(which_job!(), "\n", r#"if [ "$W" = start ]; then M=$(sed -n 's/^Launch plan: \([A-Za-z0-9._-]*\).*/\1/p' "$L" 2>/dev/null | tail -1); S=; [ -n "$M" ] && S="{\"phase\":\"loading\",\"model\":\"$M\",\"ready\":false,\"endpoint\":\"\"}"
elif [ "$W" = stop ]; then S=
else S=$(timeout 8 vade status --json 2>/dev/null); case "$S" in *"Retry shortly"*) sleep 2; S=$(timeout 8 vade status --json 2>/dev/null);; esac; fi"#);

/// Says on the head whether a start or a stop runs there: `start`, `stop`, or an empty line.
/// A device is not restarted or powered off meanwhile: a Spark turned off while Vade stops or
/// starts on it keeps Vade's record of the run, and Vade then cannot stop that run any more.
pub const MOVING: &str = concat!(which_job!(), "\nprintf '%s\\n' \"$W\"");

/// Vade's status, printed on the head (see `ASK_STATUS`).
pub fn status_cmd() -> String {
    format!("{ASK_STATUS}; printf '%s\\n' \"$S\"")
}

/// A light look at what runs, every few seconds: a model started or stopped somewhere else
/// (the bar, a terminal, the keeper after a power cut) shows up here too. Reads only.
pub fn pulse(shared: &Shared, c: &Ctx) {
    // Vade's status, and after it the engine's own count of the requests it is answering.
    // (Its token counters only move when an answer ends, so they say nothing about speed.)
    const ASK: &str = r#"printf '%s\n==count\n' "$S"
E=$(printf %s "$S" | sed -n 's/.*"endpoint":"\([^"]*\)\/v1".*/\1/p')
[ -n "$E" ] && curl -s -m 3 "$E/metrics" 2>/dev/null | grep '^vade_'
# The engine itself says it takes requests: only then is the model really there to use.
[ -n "$E" ] && { curl -s -m 3 "$E/v1/models" 2>/dev/null | grep -q '"status":"ready"' && echo engine=ready || echo engine=not; }
true"#;
    let ask = format!("{ASK_STATUS}\n{ASK}\n{JOBS}");
    static ASKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ASKING.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    let (out, head) = (shared.clone(), c.head.clone());
    std::thread::spawn(move || {
        let said = output(&mut on_head(&head, &ask), None);
        ASKING.store(false, std::sync::atomic::Ordering::Release);
        // The head does not answer: three times in a row, and what it said last is not kept as
        // if it were still so (a model "running" on a head that is off).
        let said = match said {
            Ok(said) => said,
            Err(e) => {
                let mut v = out.lock().unwrap();
                v.missed += 1;
                crate::note::note(&format!("the head did not answer what runs ({} in a row): {}", v.missed, e.lines().last().unwrap_or("").trim()));
                if v.missed >= 3 && !v.checking && v.status.is_some() {
                    v.status = None;
                    crate::note::note("what runs is no longer shown: the head did not answer three times");
                }
                return;
            }
        };
        {
            let mut v = out.lock().unwrap();
            if v.missed > 0 {
                crate::note::note(&format!("the head answers what runs again (after {})", v.missed));
            }
            v.missed = 0;
        }
        out.lock().unwrap().head_jobs = parse_jobs(&said);
        let (status, count) = said.split_once("==count").unwrap_or((said.as_str(), ""));
        let Some(mut s) = parse_status(status) else { return };
        s.active = active(count);
        (s.queued, s.total, s.prompt, s.completion) = (metric(count, "vade_requests_queued") as u32, metric(count, "vade_requests_total"), metric(count, "vade_tokens_prompt_total"), metric(count, "vade_tokens_completion_total"));
        (s.cached, s.kv_used, s.kv_capacity, s.hit_ratio) = (metric(count, "vade_tokens_cached_total"), metric(count, "vade_kv_cache_used_bytes"), metric(count, "vade_kv_cache_capacity_bytes"), metric(count, "vade_prefix_cache_hit_ratio"));
        first_token(&mut s, count);
        // "Running" only when Vade says ready and the engine itself answers as ready. Vade still
        // busy after its retry: the engine's own answer counts.
        s.ready = (s.ready || (s.unsure && count.contains("engine=ready"))) && !count.contains("engine=not");
        // Also while a start is followed: that is when the phase changes (starting, then running).
        let mut v = out.lock().unwrap();
        if !v.checking {
            v.status = Some(s);
        }
    });
}

/// The engine's `vade_requests_active`.
fn active(text: &str) -> u32 {
    text.lines().filter(|l| l.starts_with("vade_requests_active")).filter_map(|l| l.rsplit(' ').next()?.trim().parse::<f64>().ok()).sum::<f64>() as u32
}

/// Reads again which models are where, quietly: what is shown stays until the new answers are in.
/// One look at a time.
pub fn again(shared: &Shared, c: &Ctx) {
    static LOOKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if shared.lock().unwrap().busy() || LOOKING.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    let (out, c) = (shared.clone(), c.clone());
    std::thread::spawn(move || {
        refresh(&out, &c);
        LOOKING.store(false, std::sync::atomic::Ordering::Release);
    });
}

/// Starts reading what runs, what the head's setup names and which models are where. Reads only.
/// What was known (`kept`: what runs, the setup's Sparks) stays shown until the new answers are in.
pub fn check(c: &Ctx, kept: Option<(Status, Vec<String>)>) -> Shared {
    let (status, setup) = kept.map_or((None, vec![]), |(s, setup)| (Some(s), setup));
    let shared: Shared = Arc::new(Mutex::new(View { checking: true, status, setup, ..View::default() }));
    let (out, c) = (shared.clone(), c.clone());
    std::thread::spawn(move || refresh(&out, &c));
    shared
}

/// The words after `vade` that start a model on `count` Sparks. When the head's setup is
/// already for this model and names enough machines, Vade takes the first `count` of it and
/// changes nothing. Otherwise the Sparks are named: Vade then reads their cables and writes
/// its setup for this model itself (an earlier setup is moved aside by Vade, not deleted).
/// How far a copy or a download has come, 0..1, read from the job's last lines: a share Vade
/// printed (`42%`), or the gigabytes that have arrived out of the model's size.
pub fn progress(lines: &[String], gb: f32) -> Option<f32> {
    lines.iter().rev().take(6).find_map(|l| {
        let words: Vec<&str> = l.split_whitespace().collect();
        let percent = words.iter().find_map(|w| w.strip_suffix('%').and_then(|n| n.parse::<f32>().ok())).map(|p| p / 100.0);
        percent.or_else(|| of_total(&words)).or_else(|| vade_total(&words)).or_else(|| {
            // An older line with no total of its own: measured against the model's size.
            words.windows(2).find(|w| w[1] == "GB" || w[1] == "GiB").and_then(|w| w[0].parse::<f32>().ok()).filter(|_| gb > 0.0).map(|g| g / gb)
        })
        .map(|p| p.clamp(0.0, 1.0))
    })
}

/// "93.1 GB of 188.6 GB": the share that has arrived, by the job's own total.
fn of_total(words: &[&str]) -> Option<f32> {
    words.windows(5).find(|w| (w[1] == "GB" || w[1] == "GiB") && w[2] == "of" && w[4] == w[1]).and_then(|w| Some(w[0].parse::<f32>().ok()? / w[3].parse::<f32>().ok().filter(|t| *t > 0.0)?))
}

/// The share of a copy in a job's newest lines, when they name their total.
pub fn copied(lines: &[String]) -> Option<f32> {
    lines.iter().rev().take(6).find_map(|l| of_total(&l.split_whitespace().collect::<Vec<_>>())).map(|p| p.clamp(0.0, 1.0))
}

pub fn up_words(k: &Known, count: usize, sparks: &[Reach], setup: &[String], setup_model: &str) -> Option<Vec<String>> {
    let mut words = vec!["up".to_string()];
    words.extend(k.up.iter().map(|w| w.to_string()));
    words.push("--sparks".into());
    if setup.len() >= count && !setup.is_empty() && setup_model == k.name() {
        words.push(count.to_string());
    } else {
        let names: Vec<&str> = sparks.iter().take(count).map(|s| s.name.as_str()).collect();
        if names.len() < count || !names.iter().all(|n| safe(n)) {
            return None;
        }
        words.push(names.join(","));
    }
    Some(words)
}

/// The model Vade says a dry run is for: the launch plan's name, or the `model =` line of the
/// setup it would write.
pub fn planned_model(lines: &[String]) -> String {
    lines.iter().find_map(|l| l.strip_prefix("Launch plan: ").or_else(|| l.strip_prefix("model = "))).unwrap_or("").trim().to_string()
}

/// A word of a command that the shell takes as it stands: a name, an option, a list of
/// names, a model with its revision, a folder.
fn plain(word: &str) -> bool {
    !word.is_empty() && word.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-@/,:=".contains(&b))
}

/// A job that runs on the head, as its own files there say: also one another Orbit started.
#[derive(Clone, Debug, Default)]
pub struct HeadJob {
    pub base: String,
    pub kind: String,
    pub touches: Vec<String>,
    pub label: String,
    pub last: String,
    pub pid: u32,
}

/// The jobs that run on a device, from its files: `job|base|pid|kind|touches|label|last line`.
const JOBS: &str = r#"for f in ~/.orbit-app/*.pid; do [ -f "$f" ] || continue; b=${f%.pid}; n=$(basename "$b"); p=$(cat "$f" 2>/dev/null); kill -0 "$p" 2>/dev/null || continue
if [ -f "$b.job" ]; then k=$(sed -n 1p "$b.job"); t=$(sed -n 2p "$b.job"); l=$(sed -n 3p "$b.job")
else k=${n%%-*}; [ "$k" = store ] && k=store-pull; t=?
  # An older Orbit's job: its model, from its own script.
  r=$(grep -o -m1 -E '[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+[ @][0-9a-f]{40}' "$b.sh" 2>/dev/null | head -1 | cut -d' ' -f1 | cut -d@ -f1)
  case $k in copy) w="copy";; store-pull) w="download into storage";; pull) w="download";; start) w="start";; stop) w="stop";; orbit) w="Orbit update";; *) w=$k;; esac
  l="$w ${r:-($n)}"; fi
echo "job|$n|$p|$k|$t|$l|$(tail -c 400 "$b.log" 2>/dev/null | tr '\r' '\n' | grep -v '^ *$' | tail -n 1)"; done; true"#;

fn parse_jobs(text: &str) -> Vec<HeadJob> {
    text.lines()
        .filter_map(|l| l.strip_prefix("job|"))
        .filter_map(|l| {
            let w: Vec<&str> = l.splitn(6, '|').collect();
            let (base, pid, kind, touches, label) = (w.first()?, w.get(1)?, w.get(2)?, w.get(3)?, w.get(4)?);
            let last = w.get(5).copied().unwrap_or("");
            Some(HeadJob { base: base.to_string(), pid: pid.parse().ok()?, kind: kind.to_string(), touches: if *touches == "?" { vec![] } else { touches.split(',').filter(|t| !t.is_empty()).map(str::to_string).collect() }, label: label.to_string(), last: last.to_string() })
        })
        .collect()
}

/// Whether a job on the head stands in the way of a new one: either concerns the whole rack,
/// they share a device, or it is one whose devices are not written down (an older Orbit's).
fn in_the_way(h: &HeadJob, kind: &str, touches: &[String]) -> bool {
    if h.kind == "orbit" || h.kind == "orbit-update" {
        return touches.iter().any(|t| h.touches.contains(t));
    }
    h.touches.is_empty() || RACK_WIDE.contains(&h.kind.as_str()) || RACK_WIDE.contains(&kind) || h.touches.iter().any(|t| touches.contains(t))
}

/// Clears a job that ended from the list.
pub fn dismiss(shared: &Shared, id: u64) {
    let mut v = shared.lock().unwrap();
    v.jobs.retain(|j| j.id != id || j.ok.is_none());
    if v.job.as_ref().is_some_and(|j| j.id == id && j.ok.is_some()) {
        v.job = None;
    }
}

/// Marks the newest job as about a model (the one chosen when it was started).
pub fn tag_last(shared: &Shared, model: usize) {
    let mut v = shared.lock().unwrap();
    if let Some(j) = v.jobs.last_mut() {
        j.model = Some(model);
        let j = j.clone();
        v.job = Some(j);
    }
}

/// Stops a job on the head that this Orbit did not start (its process group, politely).
pub fn cancel_head(c: &Ctx, pid: u32) {
    let head = c.head.clone();
    std::thread::spawn(move || {
        let _ = output(&mut on_head(&head, &format!("kill -TERM -- -{pid} 2>/dev/null || kill -TERM {pid}")), None);
    });
}

/// The kinds of job that concern the whole rack and run one at a time.
const RACK_WIDE: [&str; 4] = ["start", "stop", "verify", "bench"];

static NEXT_JOB: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// A new job, shown first; the oldest ended ones are let go (at most eight are kept).
fn new_job(shared: &Shared, kind: &str, label: String, touches: Vec<String>) -> u64 {
    let id = NEXT_JOB.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let j = Job { id, touches, base: String::new(), model: None, kind: kind.into(), lines: vec![label], ok: None, runs: None };
    let mut v = shared.lock().unwrap();
    v.jobs.push(j.clone());
    while v.jobs.len() > 8 {
        match v.jobs.iter().position(|j| j.ok.is_some()) {
            Some(i) => {
                v.jobs.remove(i);
            }
            None => break,
        }
    }
    v.job = Some(j);
    id
}

fn job(shared: &Shared, id: u64, f: impl FnOnce(&mut Job)) {
    let mut v = shared.lock().unwrap();
    if let Some(j) = v.jobs.iter_mut().find(|j| j.id == id) {
        f(j);
        let j = j.clone();
        if v.job.as_ref().is_some_and(|s| s.id == id) {
            v.job = Some(j);
        }
    }
}

/// What Vade prints for a dry run without the commands and private lines: the cable order
/// and the launch plan.
fn plan_lines(text: &str) -> Vec<String> {
    text.lines().filter(|l| !l.starts_with('$') && !l.starts_with('#') && !l.trim().is_empty()).map(|l| l.trim_end().to_string()).collect()
}

fn all_lines(text: &str) -> Vec<String> {
    text.lines().filter(|l| !l.trim().is_empty()).map(|l| l.trim_end().to_string()).collect()
}

/// A quick command on the head whose whole output is the result. `label` is what is shown
/// as the command; `script` is what runs.
fn ask(shared: &Shared, c: &Ctx, kind: &str, label: String, script: String, keep: fn(&str) -> Vec<String>) {
    let id = new_job(shared, kind, label, vec![]);
    let (shared, head) = (shared.clone(), c.head.clone());
    std::thread::spawn(move || {
        // The command's own words are wanted most when it fails, so its exit is carried in a
        // last line and the output is kept either way.
        let said = output(&mut on_head(&head, &asked(&script)), None);
        job(&shared, id, |j| match &said {
            Ok(text) => {
                j.ok = Some(text.lines().any(|l| l.trim() == "orbit-app-exit 0"));
                let body: String = text.lines().filter(|l| !l.starts_with("orbit-app-exit ")).collect::<Vec<_>>().join("\n");
                j.lines.extend(keep(&body));
            }
            Err(last) => {
                j.ok = Some(false);
                j.lines.push(last.clone());
            }
        });
    });
}

fn vade(words: &str) -> Option<String> {
    words.split_whitespace().all(plain).then(|| format!("vade {words}"))
}

/// Vade's plan for a start: nothing is run, written or connected.
/// The plan as the head runs it (see `plan`).
fn plan_script(cmd: &str, point: Option<&Point>) -> Option<String> {
    let then = format!("&& VADE_CONFIG=\"$HOME/.orbit-app/vade-plan.conf\" {cmd} && grep '^model = ' \"$HOME/.orbit-app/vade-plan.conf\"");
    match point {
        Some(p) => p.script("plan", &then),
        None => Some(cmd.to_string()),
    }
}

/// A quick command wrapped the way `ask` runs it on the head.
fn asked(script: &str) -> String {
    format!("{{ {script}\n}} 2>&1; rc=$?; echo; echo orbit-app-exit $rc")
}

pub fn plan(shared: &Shared, c: &Ctx, words: &[String], point: Option<&Point>) {
    if let Some(cmd) = vade(&format!("{} --dry-run", words.join(" "))) {
        // A model Vade's start cannot point its setup at: asked against a pointed copy of it,
        // the real setup untouched until the start.
        // For Sparks Vade has no setup for, its dry run lists the setup steps and no launch plan:
        // the pointed copy's own `model =` line says what the start will load.
        let Some(script) = plan_script(&cmd, point) else { return };
        ask(shared, c, "plan", cmd, script, plan_lines);
    }
}

/// Vade's own step for the models its start cannot point its setup at (GLM 5.3 Flash and
/// Qwen3.8 FP4-Local: "set model_revision and each machine's model_path", INSTALL.md): the
/// setup for exactly these Sparks (the one there, one Vade kept, or one written in its format
/// from the cables), pointed at the model. "plan" writes a copy; "start" puts it in place,
/// the old one kept beside it.
#[derive(Clone, Debug)]
pub struct Point {
    pub name: String,
    pub repo: String,
    pub revision: String,
    /// The Sparks as the setup names them for ssh, and the setup written when none fits:
    /// `{"machines": [{"name", "ssh", "fabric": {peer: own address}}], "hosts": [...]}`.
    pub ssh: Vec<String>,
    pub spec: String,
}

/// Whether a model runs as copies on pairs of Sparks (`vade up … --replicas N --pairs`): it runs
/// on one Spark (so as copies) and on two over a cable. Vade 0.4.0 plans it for Qwen4, Inkling 2
/// Mini and Qwen3.8 FP4-Local; Qwen3.8 FP8 does not run as copies at all.
pub fn pairable(k: &Known) -> bool {
    k.sparks.contains(&1) && k.sparks.contains(&2)
}

/// Whether a model needs `Point` before its start.
pub fn needs_point(k: &Known) -> bool {
    k.up.is_empty() || k.up == ["qwen"]
}

const POINT: &str = include_str!("spark/point.py");

impl Point {
    pub fn for_model(k: &Known, ssh: Vec<String>, spec: String) -> Self {
        Point { name: k.name(), repo: k.repo.into(), revision: k.revision.into(), ssh, spec }
    }

    /// The step as a shell command, `then` following it (`&& …`, `|| exit 1`). The script is
    /// given in a here-document: what follows the command stands on its first line, because the
    /// document's last line must be its end word alone.
    fn script(&self, mode: &str, then: &str) -> Option<String> {
        let words = [self.name.as_str(), self.repo.as_str(), self.revision.as_str()];
        if !words.iter().all(|w| plain(w)) || !self.ssh.iter().all(|s| plain(s)) || self.spec.contains('\'') || then.contains('\n') {
            return None;
        }
        Some(format!(
            "ORBIT_POINT_SPEC='{}' python3 - {mode} {} {} {} {} <<'ORBIT_POINT' {then}\n{POINT}\nORBIT_POINT\n",
            self.spec,
            self.name,
            self.repo,
            self.revision,
            self.ssh.join(",")
        ))
    }
}

/// Vade's own check of the cables between the Sparks of the head's setup.
pub fn cables(shared: &Shared, c: &Ctx) {
    ask(shared, c, "cables", "vade doctor --fabric --ring".into(), "vade doctor --fabric --ring".into(), all_lines);
}

/// Vade's full check of the setup and, when one runs, of the engine.
pub fn doctor(shared: &Shared, c: &Ctx) {
    ask(shared, c, "doctor", "vade doctor".into(), "vade doctor".into(), all_lines);
}

/// The engine's recent log, as Vade shows it.
pub fn logs(shared: &Shared, c: &Ctx) {
    ask(shared, c, "logs", "vade logs".into(), "vade logs 2>&1 | tail -n 80".into(), all_lines);
}

/// The tables of the last benchmarks run from here, newest first.
pub fn results(shared: &Shared, c: &Ctx) {
    let script = "n=0; for f in $(ls -t ~/.orbit-app/bench-*.txt ~/.vade-app/bench-*.txt 2>/dev/null | head -5); do n=1; echo \"== $(date -r \"$f\" \"+%Y-%m-%d %H:%M\")\"; cat \"$f\"; done; [ $n = 1 ] || echo \"No benchmark has been run from the app yet.\"";
    ask(shared, c, "results", "the last benchmarks".into(), script.into(), all_lines);
}

/// A long command, started apart from the app so that closing the app does not stop it. Its
/// script is put in a file on that device and its output is followed in another there.
/// `at` is the head, or the Spark it is for.
/// A job's log as it is shown: a progress bar's last state for each line it redraws with
/// carriage returns, and of the lines that only say how far something is (`93.1 GB of 188.6 GB
/// on spark-a`, Vade's `[12/143] file … total 40.1 / 172.8 GiB`) only the newest of each, where
/// it was said last. So what the job is about, its first lines, stays in view.
fn tidy(text: &str) -> Vec<String> {
    let mut out: Vec<(Option<String>, String)> = vec![];
    for raw in text.lines() {
        let l: String = raw.rsplit('\r').find(|p| !p.trim().is_empty()).unwrap_or("").trim_end().chars().take(140).collect();
        if l.trim().is_empty() {
            continue;
        }
        let key = progress_key(&l);
        if key.is_some() {
            out.retain(|(k, _)| *k != key);
        }
        out.push((key, l));
    }
    // The newest 60: more than the log shows at once, and it scrolls.
    let skip = out.len().saturating_sub(60);
    out.into_iter().skip(skip).map(|(_, l)| l).collect()
}

/// What a line that only says how far something is says it about (the same for each of its
/// updates): the words after `X GB of Y GB`, or the Spark before Vade's own `[i/n]` line.
fn progress_key(l: &str) -> Option<String> {
    let words: Vec<&str> = l.split_whitespace().collect();
    if let Some(i) = words.windows(5).position(|w| (w[1] == "GB" || w[1] == "GiB") && w[2] == "of" && w[4] == w[1] && w[0].parse::<f32>().is_ok()) {
        return Some(format!("of {}", words[i + 5..].join(" ")));
    }
    let (before, rest) = l.split_once('[')?;
    let counted = rest.split_once(']').is_some_and(|(n, _)| n.split_once('/').is_some_and(|(a, b)| a.parse::<u32>().is_ok() && b.parse::<u32>().is_ok()));
    (counted && vade_total(&words).is_some()).then(|| format!("vade {}", before.trim()))
}

/// Vade's own download line: `… total 40.123 / 172.820 GiB`, the share of the whole download.
fn vade_total(words: &[&str]) -> Option<f32> {
    words.windows(5).find(|w| w[0] == "total" && w[2] == "/" && (w[4] == "GiB" || w[4] == "GB")).and_then(|w| Some(w[1].parse::<f32>().ok()? / w[3].parse::<f32>().ok().filter(|t| *t > 0.0)?))
}

fn long(shared: &Shared, c: &Ctx, at: &Device, kind: &str, label: String, script: String, touches: Vec<String>) {
    let id = new_job(shared, kind, label.clone(), touches);
    // Its own files on the device: a job that concerns the whole rack by its kind (one at a
    // time), another by what it does, so that two of them can run side by side.
    let base = if RACK_WIDE.contains(&kind) { kind.to_string() } else { format!("{kind}-{:08x}", label.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619))) };
    job(shared, id, |j| j.base = base.clone());
    let (shared, c, at, job_kind) = (shared.clone(), c.clone(), at.clone(), kind.to_string());
    std::thread::spawn(move || {
        // Another Orbit (on another computer) may have started a job here: one that works on a
        // device this one needs is waited for, as one of this Orbit's own would be.
        let touches = shared.lock().unwrap().jobs.iter().find(|j| j.id == id).map(|j| j.touches.clone()).unwrap_or_default();
        if let Ok(text) = output(&mut on_head(&at, JOBS), None) {
            if let Some(h) = parse_jobs(&text).into_iter().find(|h| h.base != base && in_the_way(h, &job_kind, &touches)) {
                job(&shared, id, |j| {
                    j.ok = Some(false);
                    j.lines.push(format!("Not started: “{}” runs there now (perhaps from another Orbit) and works on a device this needs too. Try again when it has ended.", h.label));
                });
                return;
            }
        }
        let record = format!("{job_kind}\n{}\n{}\n", touches.join(","), label.replace('\n', " "));
        let kind = base;
        let (file, log) = (format!("~/.orbit-app/{kind}.sh"), format!("~/.orbit-app/{kind}.log"));
        // The exit line starts on a line of its own, also after a progress bar that ended without one.
        let body = format!("{script}\nprintf '\\norbit-app-exit %s\\n' $?\n");
        // One of this kind that still runs (started before the app was closed and opened again)
        // is followed, not started a second time.
        let pidf = format!("~/.orbit-app/{kind}.pid");
        let before = output(&mut on_head(&at, &format!("p=$(cat {pidf} 2>/dev/null) && kill -0 \"$p\" 2>/dev/null && echo \"$p\"; true")), None).ok().and_then(|t| t.trim().parse::<u32>().ok());
        let start = match before {
            Some(p) => {
                job(&shared, id, |j| j.lines.push("It was already running; following it from here.".into()));
                Ok(p.to_string())
            }
            None => output(&mut on_head(&at, &format!("mkdir -p ~/.orbit-app && cat > {file}")), Some(body.as_bytes()))
                .and_then(|_| output(&mut on_head(&at, &format!("cat > ~/.orbit-app/{kind}.job")), Some(record.as_bytes())))
                .and_then(|_| output(&mut on_head(&at, &format!("nohup setsid bash -l {file} > {log} 2>&1 < /dev/null & p=$!; echo $p > {pidf}; echo $p")), None)),
        };
        let pid = match start.map(|t| t.trim().parse::<u32>()) {
            Ok(Ok(pid)) => pid,
            Ok(Err(_)) => {
                job(&shared, id, |j| (j.ok, j.lines) = (Some(false), vec![label.clone(), "It did not start.".into()]));
                return;
            }
            Err(e) => {
                job(&shared, id, |j| (j.ok, j.lines) = (Some(false), vec![label.clone(), e]));
                return;
            }
        };
        job(&shared, id, |j| j.runs = Some((at.clone(), pid)));
        let mut silent = 0;
        loop {
            std::thread::sleep(Duration::from_secs(2));
            // The log's end, and whether the job still lives: one that died without its last line is over too.
            let Ok(text) = output(&mut on_head(&at, &format!("kill -0 {pid} 2>/dev/null || g=1; n=$(wc -l < {log}); [ \"$n\" -gt 200 ] && head -n 3 {log}; tail -n 200 {log}; [ -z \"$g\" ] || echo orbit-app-gone")), None) else {
                silent += 1;
                if silent > 150 {
                    job(&shared, id, |j| {
                        j.ok = Some(false);
                        j.lines.push("The device has not answered for five minutes; its outcome is unknown.".into());
                    });
                    break;
                }
                continue;
            };
            silent = 0;
            let lines = tidy(&text);
            let gone = lines.iter().any(|l| l == "orbit-app-gone");
            let end = lines.iter().find_map(|l| l.strip_prefix("orbit-app-exit ").map(|code| code.trim() == "0")).or(gone.then_some(false));
            job(&shared, id, |j| {
                j.lines = std::iter::once(label.clone()).chain(lines.into_iter().filter(|l| !l.starts_with("orbit-app-"))).collect();
                if gone && end == Some(false) && !j.lines.iter().any(|l| l.contains("ended without")) {
                    j.lines.push("It ended without saying how (stopped from outside, or the device restarted).".into());
                }
                j.ok = end;
            });
            if end.is_some() {
                break;
            }
        }
        refresh(&shared, &c);
    });
}

/// A long job on any device of the rack (its own log, followed like the others).
pub fn on_device(shared: &Shared, c: &Ctx, at: &Device, kind: &str, label: String, script: String) {
    long(shared, c, at, kind, label, script, vec![at.address.clone()]);
}

fn long_vade(shared: &Shared, c: &Ctx, at: &Device, kind: &str, words: &str, touches: Vec<String>) {
    if let Some(cmd) = vade(words) {
        long(shared, c, at, kind, cmd.clone(), cmd, touches);
    }
}

/// Every Spark of the rack, by address.
fn all_sparks(c: &Ctx) -> Vec<String> {
    c.sparks.iter().map(|r| r.device.address.clone()).collect()
}

/// Starts a model. When the owner asked for starts to come back after a power cut (the
/// keeper's `comeback` mark on the head), a start that worked is written down for the keeper.
pub fn up(shared: &Shared, c: &Ctx, words: &[String], point: Option<&Point>, before: Option<String>) {
    let words = words.join(" ");
    if let Some(cmd) = vade(&words) {
        let Some(script) = start_script(&cmd, &words, point, before) else { return };
        long(shared, c, &c.head, "start", cmd.clone(), script, all_sparks(c));
    }
}

/// The whole start as the head runs it: the setup pointed (where Orbit does that), what the
/// Sparks need first, then the start.
fn start_script(cmd: &str, words: &str, point: Option<&Point>, before: Option<String>) -> Option<String> {
    let script = up_script(cmd, words);
    let script = match before {
        Some(b) => format!("{b}\n{script}"),
        None => script,
    };
    match point {
        Some(p) => Some(format!("{}{script}", p.script("start", "|| exit 1")?)),
        None => Some(script),
    }
}

/// A start, as the head runs it. When Vade says another of its operations was using a Spark at
/// that moment ("Retry shortly"), it is started once more after ten seconds, as Vade advises.
fn up_script(cmd: &str, words: &str) -> String {
    format!(
        r#"t=$(mktemp); {cmd} 2>&1 | tee "$t"; rc=${{PIPESTATUS[0]}}
if [ "$rc" != 0 ] && grep -q "Another vade operation is using this machine" "$t"; then
  echo; echo "Vade said a Spark was busy with another of its operations; starting once more in ten seconds, as it advises."; sleep 10
  {cmd}; rc=$?
fi
rm -f "$t"
[ "$rc" = 0 ] && {{ test -f ~/.orbit-app/comeback && echo "{words}" > ~/.orbit-app/wanted; true; }}"#
    )
}

/// Ends a long job before its time: its whole process group gets the signal to stop, the
/// polite one (Vade cleans up after it).
pub fn cancel(shared: &Shared, id: u64) {
    let Some((at, pid)) = shared.lock().unwrap().jobs.iter().find(|j| j.id == id && j.ok.is_none()).and_then(|j| j.runs.clone()) else { return };
    std::thread::spawn(move || {
        let _ = output(&mut on_head(&at, &format!("kill -TERM -- -{pid} 2>/dev/null || kill -TERM {pid}")), None);
    });
}

/// Stops what runs; a stop by the owner is not undone by the keeper.
pub fn down(shared: &Shared, c: &Ctx) {
    long(shared, c, &c.head, "stop", "vade down".into(), "rm -f ~/.orbit-app/wanted; vade down".into(), all_sparks(c));
}

/// The start of a model that runs, as an Orbit (this one or another) ran it on the head: the
/// command it showed and its whole script, so that it can be run once more as it was.
#[derive(Clone, Debug, PartialEq)]
pub struct Again {
    pub label: String,
    pub script: String,
}

/// What the head keeps of the last start Orbit ran there: its record, the model its launch plan
/// named, and its script without the exit line `long` adds to every job.
const LAST_START: &str = r#"d=~/.orbit-app; [ "$(sed -n 1p $d/start.job 2>/dev/null)" = start ] || exit 0
echo "label=$(sed -n 3p $d/start.job)"
echo "model=$(sed -n 's/^Launch plan: \([A-Za-z0-9._-]*\).*/\1/p' $d/start.log 2>/dev/null | tail -1)"
echo "==script"; cat $d/start.sh"#;

/// Reads what `LAST_START` printed: the start, when it was one of Vade's and its launch plan
/// named `model` (the one that runs); none when the model was started some other way.
fn read_last_start(text: &str, model: &str) -> Option<Again> {
    let (head, script) = text.split_once("==script\n")?;
    let get = |k: &str| head.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).unwrap_or("").trim().to_string();
    let label = get("label");
    let script: Vec<&str> = script.lines().filter(|l| !l.starts_with("printf '\\norbit-app-exit")).collect();
    let script = script.join("\n").trim_end().to_string();
    (!model.is_empty() && get("model") == model && label.starts_with("vade up ") && script.contains(label.as_str())).then_some(Again { label, script })
}

/// How the model that runs (`model`, as Vade's status names it) was started from Orbit, if it was.
pub fn last_start(c: &Ctx, model: &str) -> Result<Option<Again>, String> {
    output(&mut on_head(&c.head, LAST_START), None).map(|t| read_last_start(&t, model))
}

/// Stops what runs to start it again later (an update of Vade): unlike the owner's stop, the
/// keeper's note of it (`wanted`) stays.
pub fn pause(shared: &Shared, c: &Ctx) {
    long(shared, c, &c.head, "stop", "vade down".into(), "vade down".into(), all_sparks(c));
}

/// Runs a start once more, as it ran before.
pub fn start_again(shared: &Shared, c: &Ctx, a: &Again) {
    long(shared, c, &c.head, "start", a.label.clone(), a.script.clone(), all_sparks(c));
}

/// Vade's proof that drafting changes no token: it needs an engine with no other requests.
pub fn verify(shared: &Shared, c: &Ctx) {
    long_vade(shared, c, &c.head, "verify", "verify", all_sparks(c));
}

/// Vade's own measurement of the running engine, from the head: one, two and four chats at
/// once, 128 tokens each. The table is kept on the head for "Results".
pub fn bench(shared: &Shared, c: &Ctx) {
    let label = "vade bench --concurrency 1,2,4 --max-tokens 128".to_string();
    long(shared, c, &c.head, "bench", label.clone(), format!("mkdir -p ~/.orbit-app && cd ~/.orbit-app && {label} --output bench-$(date +%s).json"), all_sparks(c));
}

/// Gets a model's weights onto one Spark with Vade's own download: the pinned revision from
/// the Hugging Face Hub, every file checked, an interrupted download continued.
pub fn pull(shared: &Shared, c: &Ctx, k: &Known, spark: &Device) {
    let Some(cmd) = vade(&format!("pull {}", k.pull_words())) else { return };
    // How far the download is, by the folder against the pinned size (what `vade pull` takes),
    // without a Hugging Face cache an earlier download may have left in it. Files that are all
    // there already are only checked: then no size is said. No size after the download ended.
    let dir = format!("~/models/{}", k.repo);
    let script = format!(
        "{cmd} & p=$!\nwant=$(awk 'BEGIN{{printf \"%d\", {gb} * 1e9}}')\nhave() {{ du -sb --exclude=.cache {dir} 2>/dev/null | cut -f1; }}\nfirst=$(have); first=${{first:-0}}\nwhile sleep 10; kill -0 $p 2>/dev/null; do [ \"$first\" -lt $((want * 99 / 100)) ] && echo \"$(have | awk -v t=\"$want\" '{{printf \"%.1f GB of %.1f GB\", $1 / 1e9, t / 1e9}}') on {name}\"; done\nwait $p",
        gb = k.gb,
        name = spark.name
    );
    long(shared, c, spark, "pull", cmd, script, vec![spark.address.clone()]);
}

const HF_PULL: &str = include_str!("spark/hf-pull.py");

/// How a job on the head reaches another device: one connection to each, kept for the progress
/// questions too (a firewall may limit new ones). Errors only: ssh's notices (such as that a
/// device offers no post-quantum key exchange) would otherwise stand in the job's log.
const HOP: &str = "ssh -o BatchMode=yes -o ConnectTimeout=10 -o LogLevel=ERROR -o ControlMaster=auto -o ControlPersist=60 -o ControlPath=~/.ssh/orbit-app-%C";

/// After a copy: Vade's own download of the pinned revision on each Spark that got it. With every
/// file already there it only checks them (and fetches what does not check out); then Vade knows
/// the folder as that revision. All Sparks at once.
fn vade_check(ssh: &str, to: &[Reach], k: &Known) -> String {
    let mut s = String::from("echo \"Vade checks the files on each Spark (if they are all there, it only reads them)…\"\n");
    for r in to {
        s.push_str(&format!("{ssh} {} \"bash -lc 'vade pull {} 2>&1 | tail -n 3'\" | sed 's/^/{}: /' &\n", r.name, k.pull_words(), r.device.name));
    }
    s.push_str("wait");
    s
}

/// Takes a model's weights off these Sparks (its folder and Vade's `.sha256` note), as one job.
pub fn remove_model(shared: &Shared, c: &Ctx, k: &Known, sparks: &[Reach]) {
    if sparks.is_empty() || sparks.iter().any(|r| !safe(&r.name)) || !plain(k.repo) {
        return;
    }
    let ssh = HOP;
    let mut s = String::from("ok=0\n");
    for r in sparks {
        s.push_str(&format!("{ssh} {} \"rm -rf -- models/{repo} models/{repo}.sha256 && echo removed\" >/dev/null && echo \"{}: removed\" || {{ echo \"{}: could not be removed\"; ok=1; }}\n", r.name, r.device.name, r.device.name, repo = k.repo));
    }
    s.push_str("[ $ok = 0 ]");
    let names: Vec<&str> = sparks.iter().map(|r| r.device.name.as_str()).collect();
    long(shared, c, &c.head, "remove", format!("remove {} from {}", k.title, names.join(", ")), s, sparks.iter().map(|r| r.device.address.clone()).collect());
}

/// Vade's full check of the copies it has not checked, on all those Sparks at once, as one job.
pub fn check_all(shared: &Shared, c: &Ctx, k: &Known, sparks: &[Reach]) {
    if sparks.is_empty() || sparks.iter().any(|r| !safe(&r.name)) {
        return;
    }
    let ssh = HOP;
    let names: Vec<&str> = sparks.iter().map(|r| r.device.name.as_str()).collect();
    long(shared, c, &c.head, "check", format!("check {} on {}", k.title, names.join(", ")), vade_check(ssh, sparks, k), sparks.iter().map(|r| r.device.address.clone()).collect());
}

/// Where the first Spark's copy comes from when no Spark holds the model yet.
pub enum Seed<'a> {
    /// A storage box's model folder.
    Store(&'a Source),
    /// Vade's own download from the Hugging Face Hub, on that Spark.
    Hub,
}

/// Vade's download of the pinned revision onto one Spark, run from the head; how far it is, by
/// the folder against the pinned size. Its failure is the script's.
fn hub_seed_script(k: &Known, to: &Reach) -> Option<String> {
    let ssh = HOP;
    if !safe(&to.name) || !k.pull_words().split_whitespace().all(plain) {
        return None;
    }
    let dst = format!("models/{}", k.repo);
    Some(format!(
        "set -o pipefail
want=$(awk 'BEGIN{{printf \"%d\", {gb} * 1e9}}')
{ssh} {to} \"bash -lc 'vade pull {words} 2>&1 | tail -n 3'\" | sed 's/^/{name}: /' &
p=$!
while sleep 10; kill -0 $p 2>/dev/null; do echo \"$({ssh} {to} \"du -sb --exclude=.cache {dst} 2>/dev/null | cut -f1\" | awk -v t=\"$want\" '{{printf \"%.1f GB of %.1f GB\", $1 / 1e9, t / 1e9}}') on {name}\"; done
wait $p",
        gb = k.gb,
        to = to.name,
        words = k.pull_words(),
        name = to.device.name,
    ))
}

/// Gets a model onto every Spark in `chain` and `first`: first onto `first` (from the storage
/// box, or Vade's download), then over the fast cables from it along the line, each Spark storing
/// it and passing it on, and Vade checks every copy. One job.
pub fn spread(shared: &Shared, c: &Ctx, k: &Known, seed: Seed, first: &Reach, chain: &[(Reach, String)], setup: &str) -> bool {
    let all: Vec<Reach> = std::iter::once(first.clone()).chain(chain.iter().map(|(r, _)| r.clone())).collect();
    let from = match &seed {
        Seed::Store(s) => s.name.clone(),
        Seed::Hub => "Hugging Face".to_string(),
    };
    let store = match &seed {
        Seed::Store(s) => c.stores.iter().find(|d| d.ssh == s.ssh).map(|d| d.address.clone()),
        Seed::Hub => None,
    };
    let Some(script) = ready_script(k, Some((seed, first)), (!chain.is_empty()).then_some((first, chain, false, setup)), &[], &all) else { return false };
    let names: Vec<&str> = all.iter().map(|r| r.device.name.as_str()).collect();
    long(shared, c, &c.head, "copy", format!("copy {} from {from} to {}", k.title, names.join(", ")), script, store.into_iter().chain(all.iter().map(|r| r.device.address.clone())).collect());
    true
}

/// What a start does first so that every chosen Spark holds the model as Vade checked it: a copy
/// over the cables to those without it (Vade checks every copy at its end, the source too when
/// it was not checked), Vade's check on chosen Sparks whose copy it has not checked, and then a
/// look that Vade now knows the pinned revision on every chosen Spark. Any failure ends the job.
pub fn ready_script(k: &Known, seed: Option<(Seed, &Reach)>, copy: Option<(&Reach, &[(Reach, String)], bool, &str)>, check: &[Reach], all: &[Reach]) -> Option<String> {
    let ssh = HOP;
    if all.iter().chain(check).any(|r| !safe(&r.name)) {
        return None;
    }
    let mut s = String::new();
    // No Spark holds it: first from the storage box, or Vade's download, to one of them.
    match seed {
        Some((Seed::Store(from), to)) => {
            s.push_str(&format!("echo \"First {} comes from {} to {}.\"\n", k.title, from.name, to.device.name));
            s.push_str(&format!("( {}\n) || exit 1\n", store_copy_script(k, from, to)?));
        }
        Some((Seed::Hub, to)) => {
            s.push_str(&format!("echo \"First Vade downloads {} from Hugging Face to {}.\"\n", k.title, to.device.name));
            s.push_str(&format!("( {}\n) || exit 1\n", hub_seed_script(k, to)?));
        }
        None => {}
    }
    if let Some((from, chain, check_source, setup)) = copy {
        if chain.is_empty() || !safe(&from.name) || chain.iter().any(|(r, ip)| !safe(&r.name) || !plain(ip)) {
            return None;
        }
        let names: Vec<&str> = chain.iter().map(|(r, _)| r.device.name.as_str()).collect();
        s.push_str(&format!("echo \"First {} goes over the cables from {} to {}.\"\n", k.title, from.device.name, names.join(", ")));
        s.push_str(&format!("( {}\n) || exit 1\n", stage_script(k, from, chain, check_source, setup)?));
    }
    if !check.is_empty() {
        s.push_str(&vade_check(ssh, check, k));
        s.push('\n');
    }
    // Vade now knows the pinned revision on each chosen Spark, or the start does not go on.
    for r in all {
        s.push_str(&format!(
            "{ssh} {} \"bash -lc 'vade models --json'\" | python3 -c 'import json,sys; d=json.load(sys.stdin); sys.exit(0 if any(m.get(\"commit\")==\"{rev}\" for m in d.get(\"models\",[])) else 1)' || {{ echo \"{}: Vade does not hold {} as checked; the start stops here.\"; exit 1; }}\n",
            r.name,
            r.device.name,
            k.title,
            rev = k.revision
        ));
    }
    s.push_str(&format!("echo \"{} is on every chosen Spark, checked by Vade.\"\n", k.title));
    Some(s)
}

/// Copies a model from a Spark that holds it to others over the fast cables between them, with
/// Vade's own `vade stage` (see `stage_script`). `chain`: the Sparks in order, each with the address
/// it is reached at from the one before; `setup`: the cables in Vade's setup format.
pub fn ring_copy(shared: &Shared, c: &Ctx, k: &Known, from: &Reach, chain: &[(Reach, String)], check_source: bool, setup: &str) -> bool {
    let Some(s) = stage_script(k, from, chain, check_source, setup) else { return false };
    let names: Vec<&str> = chain.iter().map(|(r, _)| r.device.name.as_str()).collect();
    long(shared, c, &c.head, "copy", format!("copy {} from {} over the cables to {}", k.title, from.device.name, names.join(", ")), s, std::iter::once(from.device.address.clone()).chain(chain.iter().map(|(r, _)| r.device.address.clone())).collect());
    true
}

/// A Spark's name as a machine of Vade's setup (what `vade stage --hosts` takes).
pub fn label(r: &Reach) -> String {
    r.device.name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect()
}

/// The comment on what Orbit adds so that one Spark may reach the others for `vade stage`
/// (a key line on each, their host keys on it); the uninstall takes these lines away.
pub const TRUST: &str = "orbit-app-spark-trust";

/// Copies a model from a Spark that holds it to others with Vade's own `vade stage`, run on that
/// Spark: it sends over the fast cables of `setup` (Vade's setup format: each Spark's address on
/// the cable to each neighbour), every Spark writing, checking and passing on each chunk as it
/// comes, both ways round the ring at once. First that Spark is let in on the others (its key on
/// them, their host keys on it), as `vade stage` reaches them over SSH. Then Vade's own list on
/// each says it holds the pinned revision.
fn stage_script(k: &Known, from: &Reach, chain: &[(Reach, String)], check_source: bool, setup: &str) -> Option<String> {
    let ssh = HOP;
    if chain.is_empty() || !safe(&from.name) || chain.iter().any(|(r, ip)| !safe(&r.name) || !plain(ip) || !plain(&label(r))) || !plain(k.repo) || setup.contains("ORBIT_STAGE") {
        return None;
    }
    let dir = format!("~/models/{}", k.repo);
    let mut s = String::from("set -o pipefail\n");
    if check_source {
        s.push_str(&vade_check(ssh, std::slice::from_ref(from), k));
        s.push('\n');
    }
    // The key it reaches the others with: its own, or one made for this (and marked, so that the
    // uninstall takes it away again).
    s.push_str(&format!(
        "pub=$({ssh} {} \"mkdir -p ~/.ssh ~/.orbit-app && chmod 700 ~/.ssh && {{ [ -f ~/.ssh/id_ed25519 ] || {{ ssh-keygen -q -t ed25519 -N '' -C {TRUST} -f ~/.ssh/id_ed25519 && touch ~/.orbit-app/spark-key-by-orbit; }}; }} && cut -d' ' -f1,2 ~/.ssh/id_ed25519.pub\") && [ -n \"$pub\" ] || {{ echo \"{} has no key to reach the others with.\"; exit 1; }}\n",
        from.name, from.device.name
    ));
    for (r, _) in chain {
        let host = r.name.rsplit('@').next().unwrap_or(&r.name);
        s.push_str(&format!(
            "{ssh} {to} \"mkdir -p ~/.ssh && chmod 700 ~/.ssh && touch ~/.ssh/authorized_keys && {{ grep -qF '$pub' ~/.ssh/authorized_keys || echo '$pub {TRUST}' >> ~/.ssh/authorized_keys; }}\" || {{ echo \"{name} did not take {src}'s key.\"; exit 1; }}\nhk=$({ssh} {to} \"cut -d' ' -f1,2 /etc/ssh/ssh_host_ed25519_key.pub\") && [ -n \"$hk\" ] || {{ echo \"{name}'s host key could not be read.\"; exit 1; }}\n{ssh} {from} \"touch ~/.ssh/known_hosts && {{ grep -qF '{host} $hk' ~/.ssh/known_hosts || echo '{host} $hk {TRUST}' >> ~/.ssh/known_hosts; }}\" || exit 1\n",
            to = r.name,
            name = r.device.name,
            src = from.device.name,
            from = from.name,
        ));
    }
    // Vade's setup for the stage, on that Spark (its cables), and the stage itself.
    s.push_str(&format!("{ssh} {} \"cat > ~/.orbit-app/stage.conf\" <<'ORBIT_STAGE'\n{setup}ORBIT_STAGE\n", from.name));
    let hosts: Vec<String> = chain.iter().map(|(r, _)| label(r)).collect();
    // The first one by its address on the cable from here, where there is one.
    let seed = Some(&chain[0]).filter(|(r, ip)| *ip != r.device.address).map(|(_, ip)| format!(" --seed-address {ip}")).unwrap_or_default();
    s.push_str(&format!(
        "{ssh} {} \"bash -lc 'VADE_CONFIG=~/.orbit-app/stage.conf vade stage {dir} --hosts {} --dest \\\"{dir}\\\"{seed} 2>&1'\" || {{ echo \"vade stage did not finish: run the same copy again to go on (what is checked stays).\"; exit 1; }}\n",
        from.name,
        hosts.join(",")
    ));
    for (r, _) in chain {
        s.push_str(&format!(
            "{ssh} {} \"bash -lc 'vade models --json'\" | python3 -c 'import json,sys; d=json.load(sys.stdin); sys.exit(0 if any(m.get(\"commit\")==\"{rev}\" for m in d.get(\"models\",[])) else 1)' && echo \"{}: {} is there, checked by Vade\" || {{ echo \"{}: Vade does not list {} as checked.\"; exit 1; }}\n",
            r.name,
            r.device.name,
            k.title,
            r.device.name,
            k.title,
            rev = k.revision
        ));
    }
    Some(s)
}

/// Downloads a model into a storage box's model folder (`<folder>/<org>/<name>`), from the head
/// (which reaches the box): the downloader goes there and fetches the pinned revision, every file
/// checked. A cut download goes on where it stopped when started again.
pub fn store_pull(shared: &Shared, c: &Ctx, k: &Known, store: &Device) {
    if !safe(&store.ssh) || !plain(&store.models) {
        return;
    }
    let ssh = HOP;
    let dir = format!("{}/{}", store.models.trim_end_matches('/'), k.repo);
    let script = format!(
        "set -o pipefail\n{ssh} {to} 'mkdir -p ~/.orbit-app && cat > ~/.orbit-app/hf-pull.py' <<'ORBIT_HF_PULL'\n{HF_PULL}\nORBIT_HF_PULL\n{ssh} {to} \"python3 -u ~/.orbit-app/hf-pull.py {repo} {rev} {dir}\"",
        to = store.ssh,
        repo = k.repo,
        rev = k.revision,
    );
    let name = if store.name.is_empty() { store.address.clone() } else { store.name.clone() };
    long(shared, c, &c.head, "store-pull", format!("download {} into {name} ({dir})", k.title), script, vec![store.address.clone()]);
}

/// Copies a model's folder from a device that has it to a Spark, through the head (which
/// reaches both): `tar` on one side, `tar` on the other, the size on the Spark said every few
/// seconds. Vade's download afterwards checks every file and fetches only what is missing.
pub fn copy(shared: &Shared, c: &Ctx, k: &Known, from: &Source, to: &Reach) {
    let Some(script) = store_copy_script(k, from, to) else { return };
    let store = c.stores.iter().find(|d| d.ssh == from.ssh).map(|d| d.address.clone());
    long(shared, c, &c.head, "copy", format!("copy {} from {} to {}", k.title, from.name, to.device.name), script, store.into_iter().chain(std::iter::once(to.device.address.clone())).collect());
}

/// A copy from a storage box's model folder to one Spark, then Vade's check there.
fn store_copy_script(k: &Known, from: &Source, to: &Reach) -> Option<String> {
    if !safe(&from.ssh) || !safe(&to.name) || !plain(&from.dir) {
        return None;
    }
    let dst = format!("models/{}", k.repo);
    let ssh = HOP;
    let script = format!(
        "set -o pipefail\ntotal=$({ssh} {src} \"du -sb {dir} | cut -f1\")\n{ssh} {src} \"tar -C {dir} -cf - .\" | {ssh} {to} \"mkdir -p {dst} && tar -C {dst} -xf -\" &\np=$!\nwhile sleep 10; kill -0 $p 2>/dev/null; do echo \"$({ssh} {to} \"du -sb {dst} | cut -f1\" | awk -v t=\"$total\" '{{printf \"%.1f GB of %.1f GB\", $1 / 1e9, t / 1e9}}') on {name}\"; done\nwait $p || {{ echo \"The copy to {name} broke off.\"; exit 1; }}\n{check}",
        src = from.ssh,
        dir = from.dir,
        to = to.name,
        name = to.device.name,
        check = vade_check(ssh, &[to.clone()], k),
    );
    Some(script)
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_start_or_stop_on_the_head_is_told_by_its_running_job() {
        let home = std::env::temp_dir().join(format!("orbit-moving-{}", std::process::id()));
        let jobs = home.join(".orbit-app");
        std::fs::create_dir_all(&jobs).unwrap();
        let ask = || String::from_utf8(std::process::Command::new("bash").arg("-c").arg(super::MOVING).env("HOME", &home).output().unwrap().stdout).unwrap();
        assert_eq!(ask(), "\n");
        // One that ended long ago (no such process) does not count.
        std::fs::write(jobs.join("stop.pid"), "999999999").unwrap();
        assert_eq!(ask(), "\n");
        let mut alive = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        std::fs::write(jobs.join("stop.pid"), alive.id().to_string()).unwrap();
        assert_eq!(ask(), "stop\n");
        alive.kill().unwrap();
        let _ = alive.wait();
        let _ = std::fs::remove_dir_all(&home);
    }

    use super::*;

    #[test]
    fn a_start_is_run_again_as_it_ran_and_only_for_the_model_that_runs() {
        let words = "up inkling-2-small --sparks s@10.0.0.1,s@10.0.0.2";
        let label = format!("vade {words}");
        let body = format!("{}\nprintf '\\norbit-app-exit %s\\n' $?\n", up_script(&label, words));
        let said = format!("label={label}\nmodel=inkling-2-small\n==script\n{body}");
        let again = read_last_start(&said, "inkling-2-small").unwrap();
        assert_eq!(again.label, label);
        assert_eq!(again.script, up_script(&label, words).trim_end());
        assert_eq!(read_last_start(&said, "qwen4"), None);
        assert_eq!(read_last_start("", "inkling-2-small"), None);
        assert!(std::process::Command::new("bash").args(["-n", "-c", &again.script]).status().unwrap().success());
    }

    #[test]
    fn copies_are_read_from_vades_status() {
        let two = r#"{"phase":"running","ready":true,"model":"inkling-2-mini","endpoint":"http://localhost:18080/v1","server_sets":[{"server":1,"machines":["a"],"local_port":18081},{"server":2,"machines":["b"],"local_port":18082}]}"#;
        assert_eq!(parse_status(two).unwrap().copies, 2);
        let one = r#"{"phase":"running","ready":true,"model":"inkling-2-mini","server_sets":[{"server":1,"machines":["a","b"],"local_port":18080}]}"#;
        assert_eq!(parse_status(one).unwrap().copies, 0);
        let pairs = r#"{"phase":"running","ready":true,"model":"qwen4-35b-a3b-fp8","server_sets":[{"server":1,"machines":["a","b"],"local_port":18081},{"server":2,"machines":["c","d"],"local_port":18082}]}"#;
        let p = parse_status(pairs).unwrap();
        assert!(p.copies == 2 && p.paired && !parse_status(two).unwrap().paired);
        assert!(pairable(&KNOWN[5]) && pairable(&KNOWN[1]) && !pairable(&KNOWN[3]) && !pairable(&KNOWN[0]) && !pairable(&KNOWN[4]));
        assert_eq!(parse_status(r#"{"phase":"stopped"}"#).unwrap().copies, 0);
        // Vade 0.4.2 says how many answers one server writes at once; copies say nothing of it.
        assert_eq!(parse_status(r#"{"phase":"running","ready":true,"model":"qwen4-35b-a3b-fp8","active_slot_limit":138,"memory":{"max_active_slots":138}}"#).unwrap().slots, 138);
        assert_eq!(parse_status(two).unwrap().slots, 0);
        let busy = r#"{"phase":"running","ready":false,"model":"inkling-2-mini","errors":["spark-e221: Another vade operation is using this machine. Retry shortly."]}"#;
        assert!(parse_status(busy).unwrap().unsure && !parse_status(two).unwrap().unsure);
        assert!(parse_status(busy).unwrap().trouble.is_empty() && parse_status(two).unwrap().trouble.is_empty());
        assert!(std::process::Command::new("bash").args(["-n", "-c", &status_cmd()]).status().unwrap().success());
    }

    #[test]
    fn a_model_vade_says_needs_attention_is_not_loading() {
        // Vade 0.2.8 after the head restarted while the Sparks kept the model: the engine runs on
        // every Spark, the head's tunnel to it is gone, and Vade asks for a stop before a start.
        let lost = r#"{"schema":"vade.status.v1","phase":"running","ready":false,"model":"inkling-2-small","endpoint":"http://localhost:18080/v1","ranks":[{"name":"a","attempted":true,"alive":true}],"checks":[{"name":"process_identity","target":"a","ok":true,"error":null},{"name":"tunnel","target":"localhost","ok":false,"error":null},{"name":"health","target":"localhost","ok":false,"error":null}],"errors":["Vade needs attention. Run vade logs or vade doctor; use vade down before another start."]}"#;
        let s = parse_status(lost).unwrap();
        assert!(s.tunnel && !s.ready && !s.unsure && s.trouble.starts_with("Vade needs attention"));
        // Unhealthy for another reason: trouble, but not the tunnel.
        let other = r#"{"phase":"running","ready":false,"model":"m","checks":[{"name":"health","target":"localhost","ok":false}],"errors":["spark-a: engine exited"]}"#;
        let s = parse_status(other).unwrap();
        assert!(!s.tunnel && s.trouble == "spark-a: engine exited");
    }

    #[test]
    fn the_cable_copy_is_vades_stage_after_the_sparks_let_the_source_in() {
        let setup = "[machine a]\nssh = a\nfabric.b = 10.20.0.11\n\n[machine b]\nssh = u@10.0.0.2\nfabric.a = 10.20.0.12\n";
        let chain = [(reach("b"), "10.20.0.12".to_string()), (reach("c"), "10.20.2.13".to_string())];
        let s = stage_script(&KNOWN[1], &reach("a"), &chain, true, setup).unwrap();
        assert!(std::process::Command::new("bash").args(["-n", "-c", &s]).status().unwrap().success(), "{s}");
        // The source's key on b and c, their host keys on it, all marked; then the stage from it, the
        // first one by its cable address, to the same folder on each.
        let stage = s.find("vade stage ~/models/thinkingmachines/Inkling-2-Mini --hosts b,c --dest \\\"~/models/thinkingmachines/Inkling-2-Mini\\\" --seed-address 10.20.0.12").expect(&s);
        assert!(s.matches(&format!("{TRUST}' >> ~/.ssh/authorized_keys")).count() == 2 && s.matches(&format!("{TRUST}' >> ~/.ssh/known_hosts")).count() == 2);
        assert!(s.find("authorized_keys").unwrap() < stage && s.find(setup).unwrap() < stage && s.matches("vade models --json").count() == 2);
        // An unchecked source is checked by Vade first.
        assert!(s.find("vade pull").unwrap() < s.find("pub=$(").unwrap());
        assert!(stage_script(&KNOWN[1], &reach("a"), &[(reach("b; x"), "10.20.0.12".into())], false, setup).is_none());
        assert!(stage_script(&KNOWN[1], &reach("a"), &chain, false, "ORBIT_STAGE\nrm -rf ~").is_none());
    }

    #[test]
    #[ignore]
    fn glm_plan_for_a_run_by_hand() {
        let p = Point::for_model(&KNOWN[4], vec!["user@10.0.0.47".into(), "user@10.0.0.48".into()], "{}".into());
        std::fs::write(std::env::var("ORBIT_PLAN_SCRIPT").unwrap(), asked(&plan_script("vade up --sparks 2 --dry-run", Some(&p)).unwrap())).unwrap();
    }

    #[test]
    fn the_scripts_with_a_pointed_setup_are_whole() {
        // The plan and the start exactly as the head gets them: valid shell, and the pointing
        // step's document ends where it should (what follows it runs).
        let p = Point::for_model(&KNOWN[4], vec!["u@10.0.0.1".into(), "u@10.0.0.2".into()], "{}".into());
        let plan = asked(&plan_script("vade up --sparks 2 --dry-run", Some(&p)).unwrap());
        let start = start_script("vade up --sparks 2", "up --sparks 2", Some(&p), Some("echo ready".into())).unwrap();
        for s in [&plan, &start] {
            let out = std::process::Command::new("bash").args(["-n", "-c", s]).output().unwrap();
            assert!(out.status.success(), "{}\n{s}", String::from_utf8_lossy(&out.stderr));
        }
        assert!(plan.contains("<<'ORBIT_POINT' && VADE_CONFIG=") && plan.contains("\nORBIT_POINT\n"));
        assert!(start.contains("<<'ORBIT_POINT' || exit 1\n") && start.contains("\nORBIT_POINT\necho ready"));
        // Run for real with stand-ins: the pointing step's work, then what follows it.
        let dir = std::env::temp_dir().join(format!("orbit-whole-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::create_dir_all(dir.join("vade")).unwrap();
        std::fs::write(dir.join("vade/config"), "[global]\nmodel = x\n[machine a]\nssh = u@10.0.0.1\nmodel_path = ~/x\n[machine b]\nssh = u@10.0.0.2\nmodel_path = ~/x\n").unwrap();
        std::fs::write(dir.join("bin/vade"), "#!/bin/sh\n[ \"$1\" = config ] && exit 1\necho \"Launch plan: $(sed -n 's/^model = //p' \"$VADE_CONFIG\")\"\n").unwrap();
        std::process::Command::new("chmod").arg("755").arg(dir.join("bin/vade")).status().unwrap();
        let path = format!("{}:/usr/bin:/bin", dir.join("bin").display());
        let out = std::process::Command::new("bash").args(["-c", &plan.replace("vade up", &format!("{}/bin/vade up", dir.display()))]).env("HOME", &dir).env("XDG_CONFIG_HOME", &dir).env("PATH", &path).output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(said.contains("Launch plan: glm-5.3-flash-fp4-local") && said.contains("orbit-app-exit 0"), "{said}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_setup_is_pointed_at_a_model_vade_cannot_start_by_name() {
        let dir = std::env::temp_dir().join(format!("orbit-point-test-{}", std::process::id()));
        let cfg = dir.join("vade/config");
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        std::fs::write(&cfg, "[global]\nsource = installed-bundle\nmodel = inkling-2-mini\nmodel_repo = thinkingmachines/Inkling-2-Mini\nmodel_revision = b85c\n\n[machine a]\nssh = u@10.0.0.1\nmodel_path = ~/models/thinkingmachines/Inkling-2-Mini\nfabric.b = 10.20.0.11\n\n[machine b]\nssh = u@10.0.0.2\nmodel_path = ~/models/thinkingmachines/Inkling-2-Mini\n").unwrap();
        let p = Point::for_model(&KNOWN[4], vec!["u@10.0.0.1".into(), "u@10.0.0.2".into()], "{}".into());
        let script = p.script("start", "|| exit 1").unwrap();
        assert!(std::process::Command::new("bash").args(["-n", "-c", &script]).status().unwrap().success());
        // No vade on the path: the setup is found by XDG_CONFIG_HOME, as Vade does it.
        let out = std::process::Command::new("bash").args(["-c", &script]).env("XDG_CONFIG_HOME", &dir).env("HOME", &dir).env("PATH", "/usr/bin:/bin").output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
        let now = std::fs::read_to_string(&cfg).unwrap();
        assert!(now.contains("model = glm-5.3-flash-fp4-local\n") && now.contains("model_repo = nvidia/GLM-5.3-Flash-FP4-Local") && now.contains("model_revision = 76348ddb2be2e35e39ecfc00e75dc07703f4f3d5"));
        assert_eq!(now.matches("model_path = ~/models/nvidia/GLM-5.3-Flash-FP4-Local").count(), 2);
        assert!(now.contains("fabric.b = 10.20.0.11") && now.contains("ssh = u@10.0.0.2"));
        // The old setup is kept beside it.
        assert!(std::fs::read_dir(cfg.parent().unwrap()).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with("config.before-orbit-")));
        // Other Sparks, no setup for them and no cables known: it stops and says so.
        let other = Point::for_model(&KNOWN[4], vec!["u@10.0.0.3".into(), "u@10.0.0.4".into()], "{}".into());
        let out = std::process::Command::new("bash").args(["-c", &other.script("start", "|| exit 1").unwrap()]).env("XDG_CONFIG_HOME", &dir).env("HOME", &dir).env("PATH", "/usr/bin:/bin").output().unwrap();
        assert!(!out.status.success() && String::from_utf8_lossy(&out.stdout).contains("Cables"));
        assert!(needs_point(&KNOWN[4]) && needs_point(&KNOWN[2]) && !needs_point(&KNOWN[0]) && !needs_point(&KNOWN[1]) && !needs_point(&KNOWN[3]));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_start_first_copies_and_checks_what_its_sparks_lack() {
        let (a, b, c) = (reach("spark-a"), reach("spark-b"), reach("spark-c"));
        let both = ready_script(&KNOWN[4], None, Some((&a, &[(b.clone(), "10.20.0.12".to_string())], true, "[machine a]\n")), &[c.clone()], &[a.clone(), b.clone(), c.clone()]).unwrap();
        assert!(std::process::Command::new("bash").args(["-n", "-c", &both]).status().unwrap().success(), "{both}");
        // Vade's own list says it holds the revision: after the stage on spark-b, and on every chosen Spark before the start.
        assert!(both.contains("vade stage ~/models/nvidia/GLM-5.3-Flash-FP4-Local --hosts spark-b") && both.contains("vade pull nvidia/GLM-5.3-Flash-FP4-Local@76348ddb2be2e35e39ecfc00e75dc07703f4f3d5") && both.matches("vade models --json").count() == 4);
        let only = ready_script(&KNOWN[4], None, None, &[a.clone()], &[a.clone(), b]).unwrap();
        assert!(std::process::Command::new("bash").args(["-n", "-c", &only]).status().unwrap().success() && !only.contains("vade stage"));
        assert!(ready_script(&KNOWN[4], None, None, &[reach("a; rm -rf x")], &[a]).is_none());
    }

    #[test]
    fn a_copy_to_every_spark_starts_from_storage_or_a_download_then_goes_over_the_cables() {
        let (a, b, c) = (reach("spark-a"), reach("spark-b"), reach("spark-c"));
        let chain = [(b.clone(), "10.20.0.12".to_string()), (c.clone(), "10.20.2.13".to_string())];
        let all = [a.clone(), b.clone(), c.clone()];
        let nas = Source { name: "nas".into(), ssh: "u@10.0.0.9".into(), dir: "/volume1/models/Qwen/Qwen4-35B-A3B-FP8".into() };
        let k = &KNOWN[5];
        for (seed, first_step) in [(Seed::Store(&nas), "tar -C /volume1/models/Qwen/Qwen4-35B-A3B-FP8 -cf - ."), (Seed::Hub, "spark-a \"bash -lc 'vade pull qwen4")] {
            let s = ready_script(k, Some((seed, &a)), Some((&a, &chain, false, "[machine spark-a]\n")), &[], &all).unwrap();
            assert!(std::process::Command::new("bash").args(["-n", "-c", &s]).status().unwrap().success(), "{s}");
            // First onto spark-a, then Vade's stage from a over the cables to b and c; every copy as Vade checked it.
            let (seeded, cabled) = (s.find(first_step).unwrap(), s.find("vade stage ~/models/Qwen/Qwen4-35B-A3B-FP8 --hosts spark-b,spark-c").unwrap());
            assert!(seeded < cabled && s.matches("vade models --json").count() >= 3, "{s}");
        }
        // A copy from storage that breaks off ends the job, before anything goes on.
        let s = ready_script(k, Some((Seed::Store(&nas), &a)), None, &[], &[a.clone()]).unwrap();
        assert!(s.contains("wait $p || { echo \"The copy to spark-a broke off.\"; exit 1; }"));
        assert!(ready_script(k, Some((Seed::Hub, &reach("a; rm -rf x"))), None, &[], &[a]).is_none());
    }

    #[test]
    fn jobs_another_orbit_started_are_read_and_respected() {
        assert!(std::process::Command::new("bash").args(["-n", "-c", JOBS]).status().unwrap().success());
        let jobs = parse_jobs("job|copy-1a2b|4242|copy|10.0.0.38,10.0.0.47|copy Qwen3.8 Flash-Next FP8 from NAS to spark-a1|93.1 GB of 188.6 GB on spark-a1\njob|copy|17|copy|?|copy|x\nnoise\n");
        assert_eq!(jobs.len(), 2);
        assert_eq!((jobs[0].pid, jobs[0].touches.len(), jobs[0].last.as_str()), (4242, 2, "93.1 GB of 188.6 GB on spark-a1"));
        let ips = |l: &[&str]| l.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        // A cable copy from the Spark being written to waits; one between other Sparks does not.
        assert!(in_the_way(&jobs[0], "copy", &ips(&["10.0.0.47", "10.0.0.48"])));
        assert!(!in_the_way(&jobs[0], "copy", &ips(&["10.0.0.49", "10.0.0.48"])));
        // An older Orbit's job, its devices unknown: everything waits for it, to be safe.
        assert!(jobs[1].touches.is_empty() && in_the_way(&jobs[1], "pull", &ips(&["10.0.0.49"])));
    }

    #[test]
    fn jobs_on_other_devices_run_side_by_side() {
        let job = |id, kind: &str, touches: &[&str], ok| Job { id, touches: touches.iter().map(|t| t.to_string()).collect(), base: String::new(), model: None, kind: kind.into(), lines: vec![format!("job {id}")], ok, runs: None };
        let ips = |l: &[&str]| l.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        // A copy from the NAS to one Spark runs.
        let mut v = View { jobs: vec![job(1, "copy", &["nas", "s1"], None)], ..View::default() };
        assert!(!v.busy());
        // A download into the NAS waits for it; a cable copy between two other Sparks does not.
        assert_eq!(v.busy_on(&ips(&["nas"])).map(|j| j.id), Some(1));
        assert!(v.busy_on(&ips(&["s2", "s3"])).is_none());
        // A start concerns the whole rack: while it runs, nothing that touches a device starts.
        v.jobs.push(job(2, "start", &["s1", "s2", "s3", "s4"], None));
        assert!(v.busy() && v.busy_on(&ips(&["nas"])).is_some());
        // Ended jobs hold nothing.
        v.jobs = vec![job(1, "copy", &["nas", "s1"], Some(true)), job(2, "start", &["s1"], Some(false))];
        assert!(!v.busy() && v.busy_on(&ips(&["nas", "s1"])).is_none());
    }

    #[test]
    fn a_start_tries_once_more_when_vade_says_so() {
        let dir = std::env::temp_dir().join(format!("orbit-up-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("vade");
        // First run: busy; second run: fine.
        std::fs::write(&fake, format!("#!/bin/sh\nif [ -f {0}/once ]; then echo started; exit 0; fi\ntouch {0}/once; echo 'error: spark-a: Another vade operation is using this machine.'; exit 1\n", dir.display())).unwrap();
        std::process::Command::new("chmod").arg("755").arg(&fake).status().unwrap();
        let s = up_script(&format!("{} up inkling", fake.display()), "up inkling");
        let out = std::process::Command::new("bash").args(["-c", &s.replace("sleep 10", "sleep 0")]).env("HOME", &dir).output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && said.contains("starting once more") && said.ends_with("started\n"), "{said}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The cable copy for a real ring, written to $ORBIT_STAGE_SCRIPT to be read and run by hand:
    /// ORBIT_STAGE_FROM=user@ip and ORBIT_STAGE_TO="name=user@ip=cable-ip ..." name the Sparks.
    #[test]
    #[ignore]
    fn stage_script_for_a_real_ring() {
        let r = |name: &str, ssh: &str| Reach { name: ssh.into(), ..reach(name) };
        let from = r("source", &std::env::var("ORBIT_STAGE_FROM").unwrap());
        let chain: Vec<(Reach, String)> = std::env::var("ORBIT_STAGE_TO").unwrap().split_whitespace().map(|t| { let w: Vec<&str> = t.split('=').collect(); (r(w[0], w[1]), w[2].to_string()) }).collect();
        let setup = std::fs::read_to_string(std::env::var("ORBIT_STAGE_SETUP").unwrap()).unwrap();
        std::fs::write(std::env::var("ORBIT_STAGE_SCRIPT").unwrap(), stage_script(&KNOWN[1], &from, &chain, false, &setup).unwrap()).unwrap();
    }

    #[test]
    fn every_model_has_its_maker() {
        let makers: Vec<&str> = KNOWN.iter().map(Known::maker).collect();
        assert!(!makers.contains(&"Others"), "{makers:?}");
        assert_eq!(KNOWN.iter().filter(|k| k.maker() == "Alibaba").count(), 3);
    }

    fn reach(name: &str) -> Reach {
        Reach { device: Device { name: name.into(), address: "10.0.0.1".into(), mac: String::new(), kind: "spark".into(), this: false, user: "u".into(), ssh: String::new(), models: String::new(), own: String::new(), drawing: String::new() }, name: name.into() }
    }

    #[test]
    fn a_start_names_the_sparks_unless_the_head_has_a_setup() {
        let sparks = [reach("u@10.0.0.1"), reach("u@10.0.0.2")];
        let setup = ["a".to_string(), "b".to_string(), "c".to_string()];
        assert_eq!(up_words(&KNOWN[1], 2, &sparks, &[], "").unwrap().join(" "), "up inkling --sparks u@10.0.0.1,u@10.0.0.2");
        assert_eq!(up_words(&KNOWN[1], 2, &sparks, &setup, "inkling-2-mini").unwrap().join(" "), "up inkling --sparks 2");
        // A setup for another model: the Sparks are named, so that Vade writes its setup anew.
        assert_eq!(up_words(&KNOWN[1], 2, &sparks, &setup, "inkling-2-small").unwrap().join(" "), "up inkling --sparks u@10.0.0.1,u@10.0.0.2");
        assert_eq!(up_words(&KNOWN[4], 2, &sparks, &[], "").unwrap().join(" "), "up --sparks u@10.0.0.1,u@10.0.0.2");
        assert!(up_words(&KNOWN[0], 4, &sparks, &[], "").is_none());
        assert!(up_words(&KNOWN[1], 1, &[reach("a; rm -rf x")], &[], "").is_none());
        assert_eq!(KNOWN[3].name(), "qwen3.8-flash-next-fp8");
        // Qwen4 and Ergo as Vade's help gives them: the names its setup writes (from its own dry
        // run: model = qwen4-35b-a3b-fp8), its download names, one Spark or eight.
        let (q, e) = (&KNOWN[5], &KNOWN[6]);
        assert_eq!((q.name().as_str(), q.pull_words().as_str(), e.name().as_str(), e.pull_words().as_str()), ("qwen4-35b-a3b-fp8", "qwen4", "ergo", "ergo"));
        assert_eq!(KNOWN[1].pull_words(), "thinkingmachines/Inkling-2-Mini@b85c3cfa615fc413cc9af3379f491b963f3b586a");
        assert_eq!(up_words(q, 1, &sparks, &[], "").unwrap().join(" "), "up qwen4 --sparks u@10.0.0.1");
        assert!(!needs_point(q) && !needs_point(e) && up_words(e, 8, &sparks, &[], "").is_none());
        let eight: Vec<Reach> = (1..=8).map(|i| reach(&format!("u@10.0.0.{i}"))).collect();
        assert!(up_words(e, 8, &eight, &[], "").unwrap().join(" ").starts_with("up ergo --sparks u@10.0.0.1,u@10.0.0.2,"));
        assert!(vade_check("ssh", &eight[..1], e).contains("vade pull ergo 2>&1"));
        assert!("up inkling --sparks u@10.0.0.1,spark-b --dry-run".split_whitespace().all(plain) && "pull org/name@abc123".split_whitespace().all(plain));
        assert!(!plain("a;b") && !plain("$(x)") && !plain("a'b") && !plain("a\"b") && !plain("`x`"));
        assert_eq!(planned_model(&["Launch plan: inkling-2-small".to_string()]), "inkling-2-small");
        assert_eq!(planned_model(&["[global]".to_string(), "model = inkling-2-mini".to_string()]), "inkling-2-mini");
    }

    #[test]
    fn a_jobs_log_keeps_its_first_lines_and_only_the_newest_progress() {
        let raw = "Amazon-FMR/Ergo at 746d: 74 files, 626.1 GB, into /volume1/m\n1.1 GB of 626.1 GB\n2.4 GB of 626.1 GB\n\
                   Pulling Qwen/Qwen4 at 7e68: 49 files\n[1/49] a.json 0.000 / 0.000 GiB present total 0.000 / 56.000 GiB\n\
                   [2/49] b.safetensors 1.0 / 4.0 GiB 120 MB/s total 1.000 / 56.000 GiB\n3.7 GB of 626.1 GB\n\
                   [2/49] b.safetensors 4.0 / 4.0 GiB 118 MB/s done total 28.000 / 56.000 GiB\n\
                   spark-b: [3/49] c 0.1 / 1.0 GiB total 2.0 / 56.0 GiB\n50.0 GB of 60.2 GB on spark-a\n\
                   51.0 GB of 60.2 GB on spark-a\n52.0 GB of 60.2 GB on spark-b\nfetching 10%\rfetching 20%\r\n";
        assert_eq!(
            tidy(raw),
            vec![
                "Amazon-FMR/Ergo at 746d: 74 files, 626.1 GB, into /volume1/m",
                "Pulling Qwen/Qwen4 at 7e68: 49 files",
                "3.7 GB of 626.1 GB",
                "[2/49] b.safetensors 4.0 / 4.0 GiB 118 MB/s done total 28.000 / 56.000 GiB",
                "spark-b: [3/49] c 0.1 / 1.0 GiB total 2.0 / 56.0 GiB",
                "51.0 GB of 60.2 GB on spark-a",
                "52.0 GB of 60.2 GB on spark-b",
                "fetching 20%",
            ]
        );
        // Vade's download line is measured by its whole total, not the one file's size.
        assert_eq!(progress(&["[2/49] b.safetensors 4.0 / 4.0 GiB done total 28.000 / 56.000 GiB".into()], 60.0), Some(0.5));
        // Lines that only look alike are kept as they are.
        assert_eq!(progress_key("[global]"), None);
        assert_eq!(progress_key("Every file is there and checks out."), None);
    }

    #[test]
    fn scripts_reach_other_devices_without_ssh_notices_and_say_no_size_after_the_end() {
        assert!(HOP.contains("LogLevel=ERROR"));
        let s = hub_seed_script(&KNOWN[0], &reach("spark-a")).unwrap();
        assert!(s.contains("while sleep 10; kill -0 $p") && s.contains("--exclude=.cache"));
    }

    #[test]
    fn vades_answers_are_read() {
        let s = parse_status(r#"{"schema":"vade.status.v1","phase":"stopped","ready":false,"model":"inkling-2-small","endpoint":null}"#).unwrap();
        assert!(!s.ready && s.phase == "stopped" && s.endpoint.is_empty());
        assert_eq!(progress(&["3.0 GB on spark-a".into(), "10.1 GB on spark-a".into()], 20.2), Some(0.5));
        assert_eq!(progress(&["Downloading 42% of 36 files".into()], 20.0), Some(0.42));
        // A line with its own total is measured by it, whatever model is chosen.
        assert_eq!(progress(&["93.1 GB of 186.2 GB on spark-a1".into()], 20.2), Some(0.5));
        assert_eq!(copied(&["First it goes over the cables.".into(), "50.0 GB of 200.0 GB on spark-b (the last in line)".into()]), Some(0.25));
        assert_eq!(copied(&["Loading weights".into()]), None);
        assert_eq!(progress(&["Loading weights".into()], 20.0), None);
        assert_eq!(active("# HELP x\nvade_requests_active 2\nvade_requests_queued 9\n"), 2);
        let mut s = Status::default();
        first_token(&mut s, "vade_ttft_seconds_bucket{le=\"1\"} 3\nvade_ttft_seconds_sum 2.5\nvade_ttft_seconds_count 5\nvade_ttft_seconds_last 0.42\nvade_engine_ttft_seconds_last{replica=\"0\"} 9\n");
        assert_eq!((s.ttft_last, s.ttft_sum, s.ttft_count), (0.42, 2.5, 5.0));
        assert_eq!(active(""), 0);
        let held = parse_held(r#"{"models":[{"name":"thinkingmachines/Inkling-2-Mini","repo":"thinkingmachines/Inkling-2-Mini","commit":"b85c3cfa615fc413cc9af3379f491b963f3b586a","support":{"state":"supported"}},{"name":"Qwen/Qwen3.8-Flash-Next-FP8","repo":"Qwen/Qwen3.8-Flash-Next-FP8","commit":"7fb48d70","support":{"state":"supported"}}]}"#);
        assert_eq!(held, vec![Held::No, Held::Yes, Held::No, Held::Other, Held::No, Held::No, Held::No]);
        assert_eq!(plan_lines("Cable order: a - b.\n$ ssh x\n# private\nLaunch plan: m\n  Context 1\n"), vec!["Cable order: a - b.", "Launch plan: m", "  Context 1"]);
    }
}
