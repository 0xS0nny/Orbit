//! Vade's desktop app: one stage that never changes. The field of glyphs is always there; what
//! is shown on it changes in place.
//!
//! So far: the welcome, the search through the network, and (with `--words`) the line of words
//! with the one frame whose content changes. Nothing is set up on any device yet.
//! (The program is `orbit-app` because `vade` is Vade's own command line.)

mod bar;
mod cables;
mod care;
mod net;
mod note;
mod chat;
mod code;
mod devices;
mod engine;
mod field;
mod grid;
mod hover;
mod keep;
mod meter;
mod live;
mod look;
mod map;
mod power;
mod prompts;
mod remote;
mod prep;
mod rack;
mod run;
mod scan;
mod switch;
mod weights;
mod disk;
mod term;
mod uninstall;
mod unlock;
mod here;
mod localhost;
mod updates;
mod web;
mod switch_update;

use devices::{Cables, Icon, Ring, Shape};
use field::{Field, Rect, Zone};
use iced::widget::{button, canvas, column, container, image, mouse_area, pick_list, row, scrollable, stack, text, text_input, Space};
use iced::{keyboard, mouse, window, Alignment, Background, Border, ContentFit, Element, Event, Length, Rectangle, Size, Subscription, Task, Theme};
use look::{act, again, bar, boxed, busy_line, dots, fx, rgb, smooth, switch, word, BODY, LEAD, MONO, RADIUS, SANS, SMALL, WORD};
use prep::{Prep, State, Trust};
use scan::{Found, Kind, Scan};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Room under the wordmark that the letters' layout leaves for what stands below.
const COPY_H: f32 = 90.0;
const LINE_H: f32 = 22.0;
/// The line Chat is typed into.
const CHAT_INPUT: &str = "chat";
const FRAME_GAP: f32 = 16.0;
/// Seconds the old content takes to scramble away, and the new one to decode in.
const OUT: f32 = 0.16;
const IN: f32 = 0.55;
const CARD_W: f32 = 228.0;
const CARD_GAP: f32 = 12.0;
/// The strip of devices and the line of words above the frame.
const STRIP_H: f32 = 68.0;
/// Room between the strip of devices and the frame under it.
const STRIP_GAP: f32 = 12.0;
/// The bar of words, in the same place on every view of the rack.
const BAR_H: f32 = 52.0;
/// The second line of words inside the frame, on the setup views.
const SUB_H: f32 = 34.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Word {
    Rack,
    Models,
    Chat,
    Results,
    Tools,
    Energy,
}

const WORDS: [Word; 6] = [Word::Rack, Word::Models, Word::Chat, Word::Results, Word::Tools, Word::Energy];

impl Word {
    fn name(self) -> &'static str {
        match self {
            Word::Rack => "Rack",
            Word::Models => "Models",
            Word::Chat => "Chat",
            Word::Results => "Results",
            Word::Tools => "Tools",
            Word::Energy => "Energy",
        }
    }

    /// What the frame will hold, in words: there is no rack to show yet.
    fn lines(self) -> &'static [&'static str] {
        match self {
            Word::Rack => &["The devices as drawn, their cables, and what is running on them.", "Click a device for its readings, power, updates and logs."],
            Word::Models => &["Vade's own table of models.", "Per Spark: what is there, download with file check, copy from storage.", "Start and stop, number of Sparks, window, copies."],
            Word::Chat => &["Talk to the running model.", "Saved sessions, export, delete."],
            Word::Results => &["vade bench and vade verify.", "Prose, code, structured, 8 chats, cold 8K, 32K prompt read.", "Exact: token IDs with drafting on against drafting off."],
            Word::Tools => &["What chat may use: native tools and MCP servers.", "Trust, the allow list, and wiring for coding agents."],
            Word::Energy => &["Power now, today and this month, at your price per kWh."],
        }
    }

    fn height(self) -> f32 {
        54.0 + self.lines().len() as f32 * 24.0
    }
}

/// A maker in the model list: its name, its models' rows, and what they do (shown when folded).
type Maker<'a> = (&'static str, Vec<Element<'a, Msg>>, Vec<String>);

/// Vade updated on the whole rack in one go (Update Vade), so that it is never left half done
/// under a model: a newer Vade on the head cannot run or stop what an older one started on the
/// Sparks (Vade 0.2.10's `vade down` did not find the tunnel 0.2.9 had opened). A fresh look
/// first: every Spark answers, nothing else works on the rack, else nothing is changed. Then the
/// model that runs is stopped by the Vade that started it; Vade's installer runs on every Spark,
/// then the head is updated; `vade install` on the head gives the Sparks its engine; the model
/// is started again as it was, and `vade doctor` checks everything.
#[derive(Clone, Debug)]
struct Upgrade {
    step: Up,
    /// When this step began, whether its work was started, and when the rack was last looked at.
    since: Instant,
    launched: bool,
    looked: Instant,
    /// The model that ran, by its title, and its start, to run it again at the end.
    model: String,
    again: Option<run::Again>,
    /// The newest job of this session when the step began (its own job is a later one).
    after: u64,
    /// The start of the model that runs, being read on the head.
    reading: Option<Reading>,
}

/// What the head says about the start of the model that runs, once it has said it.
type Reading = Arc<Mutex<Option<Result<Option<run::Again>, String>>>>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Up {
    Look,
    Read,
    Stop,
    Free,
    Sparks,
    Head,
    Engine,
    Start,
    Ready,
    Doctor,
}

/// What the stage shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scene {
    Welcome,
    /// A declared rack: its devices in the centre, what runs, and the line of words.
    Home,
    Search,
    /// Saying what each chosen device is, which one runs the rack, and over which network.
    Declare,
    /// Making the declared devices ready: their SSH keys trusted, the app's key added, a look-over.
    Prepare,
    /// Vade on each Spark, and the head's reach to the others.
    Engine,
    /// Vade's models, the plan, the cables, start and stop: Vade's own commands on the head.
    Run,
    /// One device of the rack: what the app knows about it.
    Device,
    /// Talking to the model that runs.
    Chat,
    /// How the app looks: this computer's own choices.
    Theme,
    /// How this computer reaches the rack: Local, Tailscale, or either as it is.
    Network,
    /// Tokens and energy over time, and the keeper on the head that writes them down.
    History,
    /// The fast cables between the Sparks: where each goes and whether it is set up.
    Cables,
    /// The line of words and the frame (reached with `--words` until a rack is set up).
    Words,
    /// Taking Orbit out again: from the rack's devices, then from this computer.
    Uninstall,
}

#[derive(Debug, Clone)]
enum Msg {
    /// Setup › Network: how this computer reaches the rack ("auto", "local", "tailscale"), and
    /// the choice the pointer is on (its words are shown).
    Way(&'static str),
    WayHover(Option<&'static str>),
    Tick,
    /// The pointer came onto something that opens a card (where it stands), or left it.
    Hover(Option<(hover::Target, Rectangle)>),
    /// The pointer left that (only that card closes).
    Unhover(hover::Target),
    /// The head waits for its disk password: a terminal at its unlock door.
    Unlock,
    /// What moves behind everything: Vade's current, the Matrix or the orbits.
    Background(field::Style),
    /// A device other than a Spark: restart, power off, or allow both (with the password).
    DevicePower(&'static str),
    /// Remote access: open/close its panel, switch it on or off, the network, a new key, the firewall.
    Remote(&'static str),
    /// Update the Orbit installed on another device of the rack (its address).
    UpdateOrbitOn(String),
    /// Look for a new Orbit now.
    UpdatesLook,
    /// The updates mark was clicked: its list opens or closes.
    UpdatesOpen,
    /// Unfold or fold what waits on one device (its address), one line per package.
    UpdatesUnfold(String),
    /// Install what waits on one device (its address), or on every device (empty).
    UpdateDevice(String),
    /// Restart one Spark that needs it after its updates (its address), or every such Spark (empty).
    RestartSparks(String),
    /// Update Vade on one device that runs an older build (its address), or on all of them (empty).
    UpdateVade(String),
    /// Update a switch's RouterOS and boot firmware (its address): the first click arms, the second starts.
    UpdateSwitch(String),
    /// `vade install` on the head: the engine of its Vade, staged on the Sparks (second click).
    StageVade,
    /// The Spark in the frame: its saved prompts trimmed to Vade's limit (`vade cache prune`), or
    /// all cleared (`vade cache clear`).
    TrimPrompts,
    ClearPrompts,
    /// The saved prompts button beside remote access: the first click arms, the second clears
    /// them on every Spark.
    SavedClear,
    /// The weights line: where to, from where, and its button (the job, as `go` takes it).
    GetTo(Choice),
    GetFrom(Choice),
    GetGo(String),
    /// A speed test over one cable (its index among the links).
    CableTest(usize),
    Opened(window::Id, Size),
    Resized(Size),
    Scale(f32),
    Focus(bool),
    Moved(f32, f32),
    Pressed,
    Left,
    Enter,
    Again,
    Back,
    Pick(Word),
    Find,
    Toggle(String),
    Others,
    Continue,
    Role(String, Kind),
    Head(String),
    Net(bool),
    Save,
    User(String),
    Password(String),
    Login,
    LookAgain,
    GoOn,
    Install(String),
    InstallHead,
    Grant,
    Model(usize),
    /// A maker's models in the list, shown or folded away.
    Maker(&'static str),
    Count(usize),
    /// The model as one server on the Sparks, or as a copy on each of them (Vade's replicas).
    Copies(bool),
    /// The model as a copy on each pair of Sparks (Vade's replicas on pairs).
    Pairs,
    Plan,
    Cables,
    Start,
    Stop,
    Doctor,
    Verify,
    Go(Scene),
    Device(String),
    Logs,
    Results,
    Bench,
    StoreFolder(String),
    Keeper(&'static str),
    /// The device in the frame: its own web page in the browser (see `web`).
    OpenWeb,
    /// The meter at the wall: "open" (the ways to connect one), "pair", "connect", "disconnect", "prompt".
    Meter(&'static str),
    MeterCode(String),
    MeterAddress(String),
    Term(&'static str),
    CablesSet,
    Sudo(String),
    UpdateApp,
    /// Stop one running job (its id).
    Cancel(u64),
    /// Stop a job another Orbit started on the head (its process).
    CancelHead(u32),
    /// Clear a job that ended from Activity (its id).
    DismissJob(u64),
    /// Vade's full check of every copy of the chosen model it has not checked, at once.
    CheckAll,
    /// Take a folder under ~/models off the Spark whose page is open (its name; two clicks).
    DiskRemove(String),
    /// The Models page's "Remove from" choice, and its button (the job).
    RemoveFrom(Choice),
    RemoveGo(String),
    WeightsFind,
    WeightsUse(String),
    Still(bool),
    Zoom(i8),
    Theme(bool),
    OpenIn,
    PickSpark(String),
    Clip(String),
    /// The rack's API key, copied from the row under the model that runs.
    CopyKey,
    /// A question "sure?" put away without doing it.
    Disarm,
    Price(String),
    OtherWatts(String),
    Currency(&'static str),
    EnergySave,
    /// The words on what the power panel counts, shown or put away.
    EnergyInfo,
    Shell,
    CareLog(bool),
    Remove(String),
    OwnAccess,
    HelperInstall,
    Care(&'static str),
    Typed(String),
    Say,
    Hush,
    Forget,
    /// Uninstall: "rack" switches the rack's devices in or out, "go" starts it (second click),
    /// "finish" goes on with this computer after devices that could not be finished.
    Uninstall(&'static str),
}

/// The data a cable port moves right now, in and out together (bytes a second), once read.
fn live_rate(live: &cables::Live, p: &cables::Port) -> Option<f64> {
    live.rates.get(&(p.spark.clone(), p.name.clone())).map(|(rx, tx)| rx.max(*tx))
}

/// One entry of a drop-down: what the app means by it, and what it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    key: String,
    label: String,
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// The job a choice of the weights line runs: `to` is "all", a Spark's address or "store:<address>";
/// `from` is "cables", "store" or "hub".
fn get_job(to: &str, from: &str) -> String {
    match (to, from) {
        ("all", "store") => "spread store".to_string(),
        ("all", "hub") => "spread hub".to_string(),
        ("all", _) => "cable ".to_string(),
        (t, _) if t.starts_with("store:") => format!("store-pull {}", &t[6..]),
        (t, "cables") => format!("cable {t}"),
        (t, "store") => format!("copy {t}"),
        (t, _) => format!("pull {t}"),
    }
}

/// System updates being installed on one Spark from the Devices view, followed in its log.
struct Install {
    device: rack::Device,
    care: care::Shared,
    /// Packages that waited when it began (for how far it has come).
    packages: u32,
    started: Instant,
    read_at: Instant,
    /// The helper's unit was seen running: a log that ends after that is this run's.
    seen_running: bool,
    /// How it ended (well or not), and when.
    ended: Option<(bool, Instant)>,
}

struct Stage {
    field: Field,
    picture: image::Handle,
    size: Size,
    scale: f32,
    focused: bool,
    last: Instant,
    /// Smoothed cost of one frame of the field, in milliseconds.
    cost: f32,
    skip: bool,
    show_cost: bool,
    scene: Scene,
    /// What the frame shows, what it showed before, and when (field time) the change began.
    now: Option<Word>,
    before: Option<Word>,
    changed: f32,
    /// `--show WORD`: chosen by itself once the words are in (for pictures of the change).
    show: Option<Word>,
    /// `--find`: the search starts by itself.
    find: bool,
    /// The running search, when it began, and the last look at it.
    scan: Option<Arc<Mutex<Scan>>>,
    began: Instant,
    seen: Scan,
    last_found: Instant,
    /// Addresses ticked to belong to the rack, and those already offered once.
    ticked: BTreeSet<String>,
    offered: BTreeSet<String>,
    others: bool,
    note: Option<String>,
    /// `--declare`: goes on to the next step by itself when the search ends (for pictures).
    auto_declare: bool,
    /// What the owner says each device is, which one runs the rack, and whether over Tailscale.
    roles: BTreeMap<String, Kind>,
    head: String,
    tailscale: bool,
    /// This computer's Tailscale address, if Tailscale is up here.
    tailscale_here: Option<String>,
    /// The declared rack, the look at its devices, and the login typed for them.
    rack: Option<rack::Rack>,
    prep: Option<prep::Shared>,
    preps: Vec<Prep>,
    user: String,
    password: String,
    /// Vade on the Sparks, the last look at it, and the action clicked once (it runs on the second click).
    engine: Option<engine::Shared>,
    vade: engine::View,
    armed: Option<String>,
    /// Vade being updated on the whole rack, and a model an update stopped that did not start
    /// again (by its title): the next update starts it at its end.
    upgrade: Option<Upgrade>,
    paused: Option<(String, run::Again)>,
    /// Running a model: the Sparks as the head names them, the last look, the chosen model and Spark count.
    run: Option<run::Shared>,
    ran: run::View,
    reach: Vec<run::Reach>,
    model: usize,
    count: usize,
    /// A copy of the model on each chosen Spark, behind one address (`vade up --replicas N`).
    copies: bool,
    /// The copies each run on a pair of Sparks joined by a cable (`vade up --replicas N --pairs`).
    paired: bool,
    /// The last plan Vade showed: the command it was for, and the model Vade said it would start.
    planned: Option<(String, String)>,
    /// Start was clicked and Vade's plan is awaited: when it fits, Start is ready for its second click.
    want_start: bool,
    booted: bool,
    /// The device looked at, and what a fresh look at it found.
    device: String,
    looked: Arc<Mutex<Option<Result<Vec<(String, String)>, String>>>>,
    /// The chat: the way to the engine, what was said, what is being typed, and the stop switch.
    line: Arc<Mutex<Option<Result<chat::Line, String>>>>,
    talk: chat::Shared,
    /// A look at the rack taken again quietly, until it is done (see `ask_rack_again`).
    rechecking: Option<engine::Shared>,
    /// Whether the way to the engine worked at the last look, and which model it was for.
    line_was_ok: bool,
    talk_for: Option<String>,
    /// The model that ran at the last look, and whether it was ready.
    runs_for: Option<(String, bool)>,
    talked: chat::Talk,
    typed: String,
    /// A storage box's two settings as they are being typed: how the head names it, its folder.
    store: (String, String),
    /// How the Spark in the frame is looked after, the last look at it, and the sudo password being typed.
    /// What the switch in the frame said, asked through the head.
    net: Arc<Mutex<Option<Result<switch::Switch, String>>>>,
    /// Setup › Network: what was seen of Local and Tailscale, and when it was last asked.
    route: net::Shared,
    route_at: Instant,
    /// `--page NAME`: that Setup page was opened by itself once (for pictures).
    page_opened: bool,
    way_hover: Option<&'static str>,
    wires: Option<cables::Shared>,
    wired: cables::View,
    /// Vade's own cable check, asked when the Cables view opens.
    vade_cable: Option<Arc<Mutex<Option<Result<cables::VadeCable, String>>>>>,
    /// The model folders on the Spark whose page is open.
    disk: Option<disk::Shared>,
    disked: disk::Disk,
    /// The Models page's "Remove from" choice.
    remove_from: String,
    /// The cables' live counters and speed tests, while the Cables view is open.
    cable_live: Option<cables::LiveShared>,
    cable_live_alive: Arc<std::sync::atomic::AtomicBool>,
    cable_now: cables::Live,
    keep: Option<keep::Shared>,
    kept: keep::Keep,
    care: Option<care::Shared>,
    cared: care::Care,
    /// The bar and the Agents panel: when they were told last, what the panel was told, the
    /// wishes of later starts of the app, and the window to bring forward for them.
    told: Instant,
    pulsed: Instant,
    told_last: String,
    wishes: Option<Arc<Mutex<Vec<String>>>>,
    window: Option<window::Id>,
    care_read: Instant,
    /// What waits to be updated on the devices, looked at in the background.
    waiting: Option<updates::Shared>,
    waits: BTreeMap<String, Vec<String>>,
    /// The same, one line per package or system; and the devices whose list is unfolded.
    lists: BTreeMap<String, Vec<String>>,
    unfolded: std::collections::BTreeSet<String>,
    helpers: std::collections::BTreeSet<String>,
    /// Devices that can be restarted and powered off from here, any kind.
    powered: std::collections::BTreeSet<String>,
    /// A newer Orbit, when one is out.
    app_update: Option<String>,
    /// The search for weights on the storage box in the frame, and its last state.
    weights: Option<weights::Shared>,
    weighed: weights::Search,
    /// The background stands still; and how large everything is drawn (1 = as designed).
    still: bool,
    zoom: f32,
    /// When the size last changed: it is said in the middle of the window for a moment.
    zoom_said: Option<Instant>,
    /// The last step up was refused: the window is too narrow for a larger size.
    zoom_full: bool,
    drawn: Option<(Size, [u8; 3], [u8; 3])>,
    /// Whether the app takes the desktop theme's colours, and when it looked at the theme last.
    follow_theme: bool,
    theme_at: Instant,
    /// Whether the Rack view shows the ways to open a session with the running model.
    open_in: bool,
    /// The button waiting for its second click as it was seen last, and since when.
    armed_seen: Option<String>,
    armed_at: Instant,
    /// The Sparks picked to run the chosen model, in the order picked (empty: the first ones).
    picked: Vec<String>,
    /// Makers whose models are folded away in the model list.
    folded: BTreeSet<&'static str>,
    /// The Sparks the start under way loads the model onto (their addresses).
    starting: Vec<String>,
    /// What the pointer rests on, and a card that is closing (with the view it was on).
    hover: Option<hover::Hover>,
    hover_gone: Option<(hover::Hover, Instant)>,
    hover_scene: Scene,
    /// The updates mark's list is open.
    updates_open: bool,
    updates_scene: Scene,
    /// Remote access as the head says it, and whether its panel is open.
    remote: Option<remote::Shared>,
    remoted: remote::Remote,
    remote_open: bool,
    remote_key_shown: bool,
    /// When the API key was copied: its button says so for a moment.
    key_copied: Option<f32>,
    /// What the last restart / power off / allow on a device's page said, and whether it was allowed then.
    powering: Arc<Mutex<(Option<(String, String)>, Option<(String, bool)>)>>,
    powered_said: Option<String>,
    /// The background as it was before the colours changed: it fades out over the new one.
    fading: Option<image::Handle>,
    /// Whether this computer already drives the Sparks with Vade (asked once, at the first search).
    drives: Option<bool>,
    /// Why this computer cannot look for a newer Orbit, when it cannot.
    app_why: Option<String>,
    app_via_head: bool,
    /// The newest Orbit released, and the Orbit installed on each other device (by address).
    newest_orbit: Option<String>,
    orbits: BTreeMap<String, String>,
    /// An Orbit update started on another device (its address, the version): written down there
    /// only once the job ended well.
    orbit_updating: Option<(String, String)>,
    /// How the last Orbit update on another device ended (address, words, well, when).
    orbit_done: Option<(String, String, bool, Instant)>,
    /// What fetching an update through the head said (it fails, or it is under way).
    fetching: Arc<Mutex<Option<String>>>,
    /// The served model's speed, measured from the engine's counters as answers finish.
    meter: run::Meter,
    counted: Instant,
    door_checked: Instant,
    /// Vade's saved prompts on the Sparks, for the button beside remote access: what each holds,
    /// when they were last asked, and when the button's first click armed their clear.
    saved: prompts::Shared,
    saved_asked: Instant,
    saved_armed: Option<Instant>,
    /// The tunnels to devices' web pages the app holds open, and what went wrong at the last one.
    web: web::Tunnels,
    web_said: web::Said,
    /// The speed the readout shows: it eases towards the measured one, it does not jump.
    shown_tps: f32,
    /// The head's unlock door, while its disk waits for the password (see `unlock`).
    locked: Option<Arc<Mutex<Option<String>>>>,
    locked_door: Option<String>,
    /// When Unlock was pressed (a terminal waits for the password), and when the door stopped
    /// waiting: the head is starting from then until it answers and the rack has been asked again.
    unlocking: Option<Instant>,
    unlocked: Option<Instant>,
    /// Which devices are there right now (see `here`), and since when one is back after being away.
    present: Option<here::Shared>,
    there: BTreeMap<String, bool>,
    came_back: BTreeMap<String, Instant>,
    /// When Vade on the rack was last asked again by itself (a device that did not answer came back).
    rechecked: Instant,
    /// What is being done to a device right now, said on the device itself: the words and until when.
    marks: BTreeMap<String, (String, Instant)>,
    /// System updates installing (or just installed) on Sparks, by address.
    installs: BTreeMap<String, Install>,
    /// A switch being updated (or just updated): its address, the run, and whether its end was taken in.
    switch_up: Option<(String, switch_update::Shared, bool)>,
    /// When the Models view last read which models are where.
    models_looked: Instant,
    /// The job whose whole output Models shows, when one was picked (else the newest).
    shown_job: Option<u64>,
    /// Where the footer mark's body is on its orbit, in degrees (it moves while a model serves).
    mark_phase: f32,
    mark_at: Instant,
    /// A note that goes by itself at this time (see `passing`).
    note_until: Option<(Instant, String)>,
    /// The weights line's choices (see `get_choices`).
    get_to: String,
    get_from: String,
    /// Restarting Sparks whose readings have stopped: back when they come again.
    gone: std::collections::BTreeSet<String>,
    /// Restarts sent from the updates list, followed until they answered: one that was refused
    /// takes its "restarting…" back at once and waits for its restart again.
    restarts: Vec<(String, care::Shared)>,
    /// The Spark whose page is open was seen installing its system updates.
    upgrade_seen: bool,
    /// How far the running copy or download has come, as it is drawn (it glides to the real figure),
    /// and the Sparks' memory in use when a start began (a loading model fills it).
    progress: f32,
    load_base: Option<(f32, Instant)>,
    progress_done: Option<Instant>,
    /// The switch as it was read last for the rack's map, and when.
    plan: Arc<Mutex<Option<switch::Switch>>>,
    plan_at: Option<Instant>,
    /// The switch port each device was last seen on, by address.
    last_port: BTreeMap<String, String>,
    /// The price of a kWh, the watts of everything else, and the currency, as they are being typed.
    energy_typed: (String, String, String),
    /// Whether the words on what the power panel counts are open.
    energy_info: bool,
    /// The ways to connect a meter, open; what is typed there; when the meter was last asked; and
    /// whether the keeper's job running now is the meter's (its words then stand by the meter).
    meter_open: bool,
    meter_code: String,
    meter_address: String,
    meter_at: Instant,
    meter_job: Option<&'static str>,
    /// `--history` was followed (once).
    history_asked: bool,
    /// Whether the log of a Spark's last action is open.
    care_log: bool,
    sudo: String,
    /// The Sparks' readings, the last look at them, and the switch that ends the reading.
    live: Option<live::Shared>,
    lived: std::collections::BTreeMap<String, live::Reading>,
    alive: Arc<std::sync::atomic::AtomicBool>,
    live_for: Vec<String>,
    /// The background look at updates has its own switch: it starts anew when any device's
    /// way in changes (a computer or storage logged in later too), not only a Spark's.
    waiting_alive: Arc<std::sync::atomic::AtomicBool>,
    waiting_for: Vec<String>,
    /// When the way to the engine was last tried, and whether a dead one was already dropped for this error.
    line_tried: Instant,
    relined: bool,
    hush: Arc<std::sync::atomic::AtomicBool>,
    /// Uninstall: whether the rack's devices are cleaned too, and how far it has come.
    uninstall_rack: bool,
    /// Uninstall: the full list of what goes and what stays is open.
    uninstall_details: bool,
    /// Chat was opened: the cursor is put into its line as soon as it can take words.
    chat_focus: bool,
    /// The last "Look again" pressed, and when: it turns for a moment at least, even when the answer is at once.
    asked: Option<(&'static str, f32)>,
    uninstall: Option<uninstall::Shared>,
    uninstalled: uninstall::Progress,
}

impl Stage {
    fn new(scene: Scene, show: Option<Word>, find: bool) -> Self {
        let size = Size::new(1280.0, 800.0);
        let mut field = Field::new(size.width, size.height, 1.0, COPY_H);
        // This computer's own choice, kept beside the rack file (an older `matrix` mark counts too).
        let saved = std::fs::read_to_string(rack::folder().join("background")).ok();
        field.set_style(match saved {
            Some(word) => field::Style::from_word(&word),
            None if rack::folder().join("matrix").exists() => field::Style::Matrix,
            None => field::Style::Origin,
        });
        field.frame(0.0);
        let (w, h, px) = field.take_picture();
        Stage {
            picture: image::Handle::from_rgba(w, h, px),
            field,
            size,
            scale: 1.0,
            focused: true,
            last: Instant::now(),
            cost: 4.0,
            skip: false,
            show_cost: std::env::var_os("ORBIT_COST").is_some(),
            scene,
            now: None,
            before: None,
            changed: -10.0,
            show,
            find,
            scan: None,
            began: Instant::now(),
            seen: Scan::default(),
            last_found: Instant::now() - Duration::from_secs(60),
            ticked: BTreeSet::new(),
            offered: BTreeSet::new(),
            others: false,
            note: None,
            auto_declare: std::env::args().any(|a| a == "--declare"),
            roles: BTreeMap::new(),
            head: String::new(),
            tailscale: false,
            tailscale_here: None,
            rack: None,
            prep: None,
            preps: vec![],
            user: std::env::var("USER").unwrap_or_default(),
            password: String::new(),
            engine: None,
            vade: engine::View::default(),
            armed: None,
            upgrade: None,
            paused: None,
            run: None,
            ran: run::View::default(),
            reach: vec![],
            model: 1,
            count: 0,
            copies: false,
            paired: false,
            planned: None,
            want_start: false,
            booted: false,
            device: String::new(),
            looked: Arc::new(Mutex::new(None)),
            line: Arc::new(Mutex::new(None)),
            talk: chat::Shared::default(),
            rechecking: None,
            line_was_ok: false,
            talk_for: None,
            runs_for: None,
            talked: chat::Talk::default(),
            typed: String::new(),
            store: (String::new(), String::new()),
            net: Arc::new(Mutex::new(None)),
            route: net::Shared::default(),
            route_at: Instant::now(),
            page_opened: false,
            way_hover: None,
            wires: None,
            wired: cables::View::default(),
            vade_cable: None,
            disk: None,
            disked: disk::Disk::default(),
            remove_from: String::new(),
            cable_live: None,
            cable_live_alive: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            cable_now: cables::Live::default(),
            keep: None,
            kept: keep::Keep::default(),
            care: None,
            cared: care::Care::default(),
            told: Instant::now(),
            pulsed: Instant::now(),
            told_last: String::new(),
            // `orbit open VIEW` with no app open: this one opens and then shows that view.
            wishes: {
                let args: Vec<String> = std::env::args().skip(1).collect();
                let first = args.first().map(String::as_str);
                let wish = (matches!(first, Some("--open" | "open")) && args.len() > 1).then(|| format!("open {}", args[1..].join(" ")));
                match (bar::listen(), wish) {
                    (Some(w), Some(wish)) => {
                        w.lock().unwrap().push(wish);
                        Some(w)
                    }
                    (Some(w), None) => Some(w),
                    (None, Some(wish)) => Some(Arc::new(Mutex::new(vec![wish]))),
                    (None, None) => None,
                }
            },
            window: None,
            care_read: Instant::now(),
            waiting: None,
            waits: BTreeMap::new(),
            lists: BTreeMap::new(),
            unfolded: Default::default(),
            helpers: Default::default(),
            powered: Default::default(),
            app_update: None,
            weights: None,
            weighed: weights::Search::default(),
            still: rack::folder().join("still").exists(),
            drawn: None,
            zoom: std::fs::read_to_string(rack::folder().join("zoom")).ok().and_then(|z| z.trim().parse().ok()).filter(|z: &f32| (ZOOMS[0]..=ZOOMS[ZOOMS.len() - 1]).contains(z)).unwrap_or(1.0),
            zoom_said: None,
            zoom_full: false,
            follow_theme: rack::folder().join("follow-theme").exists(),
            theme_at: Instant::now() - Duration::from_secs(10),
            open_in: false,
            armed_seen: None,
            armed_at: Instant::now(),
            picked: vec![],
            folded: BTreeSet::new(),
            starting: vec![],
            hover: None,
            hover_gone: None,
            restarts: vec![],
            upgrade_seen: false,
            hover_scene: Scene::Welcome,
            updates_open: false,
            updates_scene: Scene::Welcome,
            remote: None,
            remoted: remote::Remote::default(),
            remote_open: false,
            remote_key_shown: false,
            powering: Arc::new(Mutex::new((None, None))),
            powered_said: None,
            fading: None,
            drives: None,
            app_why: None,
            app_via_head: false,
            newest_orbit: None,
            orbits: BTreeMap::new(),
            orbit_updating: None,
            orbit_done: None,
            fetching: Arc::new(Mutex::new(None)),
            meter: run::Meter::default(),
            counted: Instant::now(),
            door_checked: Instant::now().checked_sub(Duration::from_secs(50)).unwrap_or_else(Instant::now),
            saved: Arc::new(Mutex::new(prompts::Saved::default())),
            saved_asked: Instant::now().checked_sub(Duration::from_secs(50)).unwrap_or_else(Instant::now),
            saved_armed: None,
            web: web::Tunnels::default(),
            web_said: Arc::new(Mutex::new(None)),
            shown_tps: 0.0,
            locked: None,
            locked_door: None,
            unlocking: None,
            unlocked: None,
            present: None,
            there: BTreeMap::new(),
            came_back: BTreeMap::new(),
            rechecked: Instant::now(),
            marks: BTreeMap::new(),
            installs: BTreeMap::new(),
            switch_up: None,
            models_looked: Instant::now(),
            shown_job: None,
            note_until: None,
            mark_phase: 0.0,
            mark_at: Instant::now(),
            get_to: String::new(),
            get_from: String::new(),
            gone: Default::default(),
            progress: 0.0,
            load_base: None,
            progress_done: None,
            plan: Arc::new(Mutex::new(None)),
            plan_at: None,
            last_port: ports_seen(),
            energy_typed: (String::new(), String::new(), "EUR".into()),
            energy_info: false,
            meter_open: false,
            meter_code: String::new(),
            meter_address: String::new(),
            meter_at: Instant::now(),
            meter_job: None,
            history_asked: false,
            care_log: false,
            sudo: String::new(),
            live: None,
            lived: Default::default(),
            alive: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            live_for: vec![],
            waiting_alive: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            waiting_for: vec![],
            line_tried: Instant::now() - Duration::from_secs(60),
            relined: false,
            hush: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            uninstall_rack: true,
            uninstall_details: false,
            key_copied: None,
            chat_focus: false,
            asked: None,
            uninstall: None,
            uninstalled: uninstall::Progress::default(),
        }
    }

    /// How far the frame's change is: which content shows, and how much of it is readable (0..1).
    fn phase(&self) -> (Option<Word>, f32) {
        let e = self.field.time() - self.changed;
        if e < OUT && self.before.is_some() {
            (self.before, 1.0 - e / OUT)
        } else {
            let start = if self.before.is_some() { OUT } else { 0.0 };
            (self.now, ((e - start) / IN).clamp(0.0, 1.0))
        }
    }

    fn frame_height(&self) -> f32 {
        let e = self.field.time() - self.changed;
        let k = smooth(e / (OUT + 0.3));
        let (a, b) = (self.before.map_or(0.0, Word::height), self.now.map_or(0.0, Word::height));
        a + (b - a) * k
    }

    fn frame_rect(&self) -> Rect {
        let w = (self.size.width - 40.0).min(720.0);
        Rect { x: (self.size.width - w) / 2.0, y: self.top() + LINE_H + FRAME_GAP, w, h: self.frame_height() }
    }

    /// Where the search's content stands.
    fn search_rect(&self) -> Rect {
        let w = (self.size.width - 40.0).min(self.columns() as f32 * (CARD_W + CARD_GAP) + 40.0).max(520.0);
        let y = self.top() + if self.framed() { STRIP_H + STRIP_GAP + 14.0 + if self.setting_up() { SUB_H } else { 0.0 } } else { 0.0 };
        Rect { x: (self.size.width - w) / 2.0, y, w, h: (self.size.height - y - if self.framed() { 66.0 } else { 52.0 }).max(120.0) }
    }

    /// A declared rack is on the stage: its devices stand at the top and the words under them
    /// change what the one frame shows.
    fn framed(&self) -> bool {
        self.rack.is_some() && matches!(self.scene, Scene::Run | Scene::Engine | Scene::Prepare | Scene::Device | Scene::Chat | Scene::History | Scene::Cables | Scene::Theme | Scene::Network | Scene::Uninstall)
    }

    /// Where what stands on the stage begins.
    fn top(&self) -> f32 {
        match self.scene {
            Scene::Home => BAR_H + 8.0,
            _ if self.framed() => BAR_H + 6.0,
            _ => self.field.copy_top(),
        }
    }

    /// The frame as it stands on the stage, for the field's quiet place and its stir.
    fn stage_frame(&self) -> Rect {
        let r = self.search_rect();
        let w = (self.size.width - 40.0).min(1120.0);
        let sub = if self.setting_up() { SUB_H } else { 0.0 };
        Rect { x: (self.size.width - w) / 2.0, y: r.y - 14.0 - sub, w, h: r.h + 28.0 + sub }
    }

    /// The glyphs along the frame's edge stir when it changes what it shows.
    fn stir(&mut self) {
        if self.framed() {
            let edge = self.stage_frame();
            self.field.burst(edge, 0.8);
            self.changed = self.field.time();
        }
    }

    fn columns(&self) -> usize {
        (((self.size.width - 80.0 + CARD_GAP) / (CARD_W + CARD_GAP)).floor() as usize).clamp(1, 5)
    }

    fn zones(&mut self) {
        let mut zones = vec![Zone { rect: Rect { x: 20.0, y: self.size.height - 34.0, w: 300.0, h: 16.0 }, pad: 34.0, floor: 0.18 }];
        match self.scene {
            Scene::Words => {
                let r = self.frame_rect();
                if r.h > 4.0 {
                    zones.push(Zone { rect: r, pad: 26.0, floor: 0.12 });
                }
            }
            // The calm around the rack fades in over a wide margin: the field thins out gently, no hard edge.
            Scene::Home => zones.push(Zone { rect: self.home_rect(), pad: 150.0, floor: 0.75 }),
            _ if self.framed() => {
                zones.push(Zone { rect: self.stage_frame(), pad: 30.0, floor: 0.14 });
                zones.push(Zone { rect: Rect { x: self.size.width * 0.2, y: 14.0, w: self.size.width * 0.6, h: STRIP_H }, pad: 40.0, floor: 0.25 });
            }
            Scene::Search | Scene::Declare | Scene::Prepare | Scene::Engine | Scene::Run | Scene::Device | Scene::Chat | Scene::History | Scene::Cables | Scene::Theme | Scene::Network | Scene::Uninstall => zones.push(Zone { rect: self.search_rect(), pad: 40.0, floor: 0.3 }),
            Scene::Welcome => {}
        }
        self.field.set_zones(zones);
    }

    fn pick(&mut self, to: Option<Word>) {
        if to == self.now {
            return;
        }
        let old = self.frame_rect();
        (self.before, self.now, self.changed) = (self.now, to, self.field.time());
        let mut edge = old;
        edge.h = edge.h.max(self.now.map_or(0.0, Word::height));
        self.field.burst(edge, 0.9);
    }

    fn find(&mut self) {
        self.scene = Scene::Search;
        self.field.wordmark(true);
        self.field.compact(true);
        self.scan = Some(scan::start());
        self.began = Instant::now();
        self.seen = Scan::default();
        self.ticked.clear();
        self.offered.clear();
        self.note = None;
        self.zones();
    }

    /// The devices to declare: the ticked ones, and always this computer (it may run the rack).
    fn chosen(&self) -> Vec<&Found> {
        let mut list: Vec<&Found> = self.seen.found.iter().filter(|f| self.ticked.contains(&f.ip) || f.this).collect();
        list.sort_by_key(|f| (self.roles.get(&f.ip).copied().unwrap_or(f.kind), f.ip.split('.').filter_map(|p| p.parse::<u32>().ok()).fold(0, |a, p| a * 256 + p)));
        list
    }

    /// Whether a device may run the rack, or why not.
    fn may_run(&self, f: &Found) -> Result<&'static str, &'static str> {
        match self.roles.get(&f.ip).copied().unwrap_or(f.kind) {
            Kind::Spark => Ok(""),
            Kind::Computer | Kind::Other if f.this && rack::this_can_run() => Ok(""),
            Kind::Computer | Kind::Other if f.this => Err("Vade is published for Linux on arm64 only"),
            Kind::Computer | Kind::Other => Ok("must be Linux on arm64; checked when it is prepared"),
            Kind::Storage | Kind::Switch => Err(""),
        }
    }

    fn prepare(&mut self, rack: rack::Rack) {
        self.scene = Scene::Prepare;
        self.field.wordmark(false);
        self.note = None;
        self.prep = Some(prep::check(&rack.device, &self.user));
        // What was read before stays on the page until each device's new answer is in.
        self.preps.retain(|p| rack.device.iter().any(|d| d.address == p.device.address));
        self.rack = Some(rack);
        self.zones();
        self.stir();
    }

    fn engine(&mut self) {
        let Some(rack) = &self.rack else { return };
        self.scene = Scene::Engine;
        self.field.wordmark(false);
        self.note = None;
        self.armed = None;
        // An install or the giving of access that is under way is not forgotten by looking again.
        let working = self.engine.is_some() && (self.upgrade.is_some() || self.vade.granting.is_some() || self.vade.nodes.iter().any(|n| matches!(n.state, engine::State::Working(_))) || matches!(self.vade.head_state, Some(engine::State::Working(_))));
        if !working {
            self.engine = Some(engine::check(rack));
            self.rechecking = None;
            self.vade = engine::View::default();
            // What runs is asked again once Vade on the rack is known anew.
            if !self.ran.busy() {
                self.run = None;
            }
        }
        self.zones();
        self.stir();
    }

    /// Everything known about the rack is dropped: it was declared anew.
    fn forget(&mut self) {
        self.engine = None;
        self.rechecking = None;
        self.vade = engine::View::default();
        self.run = None;
        self.ran = run::View::default();
        self.reach.clear();
        self.planned = None;
        self.wires = None;
        self.wired = cables::View::default();
        self.keep = None;
        self.kept = keep::Keep::default();
        self.live_for.clear();
        *self.line.lock().unwrap() = None;
    }

    /// Vade on the rack has been looked at: nothing there is still being asked.
    fn engine_settled(&self) -> bool {
        use engine::{Access, State as Vade};
        let v = &self.vade;
        self.engine.is_some() && v.head.is_some() && !v.nodes.is_empty() && v.granting.is_none() && !matches!(v.head_state, Some(Vade::Checking)) && !v.nodes.iter().any(|n| n.state == Vade::Checking || n.access == Access::Checking)
    }

    /// Opens the way to the engine, apart from the window (a tunnel takes a moment).
    fn open_line(&mut self) {
        let Some(head) = self.head() else { return };
        // Through Orbit's door on the head when it is there: it counts the tokens live.
        let endpoint = match self.ran.status.as_ref() {
            Some(s) if s.door => format!("http://127.0.0.1:{}/v1", remote::PORT),
            Some(s) => s.endpoint.clone(),
            None => String::new(),
        };
        self.line_tried = Instant::now();
        *self.line.lock().unwrap() = None;
        let out = self.line.clone();
        std::thread::spawn(move || {
            let line = chat::line(&head, &endpoint);
            *out.lock().unwrap() = Some(line);
        });
    }

    /// The Spark counts the chosen model runs on that this rack has.
    fn counts(&self) -> Vec<usize> {
        if self.copies && self.paired && self.pairable() {
            return (4..=self.reach.len()).step_by(2).collect();
        }
        if self.copies && self.copyable() {
            return (2..=self.reach.len()).collect();
        }
        run::KNOWN[self.model].sparks.iter().copied().filter(|n| *n <= self.reach.len()).collect()
    }

    /// What the chosen way to run the model means, and when it is the one to pick (as measured
    /// on a rack of four Sparks: one server across four waits on all four for every token, so
    /// replicas on pairs are faster, for one chat as for many).
    fn way_hint(&self) -> String {
        let k = &run::KNOWN[self.model];
        let n = self.count;
        if self.copies && self.paired {
            return "Each pair of neighbouring Sparks runs its own replica over its cable, all at one address. One chat runs at two Sparks' speed and several run at once: usually the fastest way, for one chat and for many.".into();
        }
        if self.copies {
            return format!("Each Spark runs its own replica, all at one address. One chat runs at one Spark's speed and {n} run side by side: for many people or agents asking at once.");
        }
        match n {
            0 => String::new(),
            1 => "One Spark runs it alone: the simplest start. The other Sparks stay unused.".into(),
            2 => "One server on two neighbouring Sparks over their cable: faster answers and twice one Spark's memory.".into(),
            _ if self.pairable() => format!("One server across all {n} Sparks: the most memory, for the longest context. Every answer waits on all {n}, so pairs are usually faster, for one chat and for many."),
            _ if k.sparks.iter().any(|c| *c < n) => format!("One server across all {n} Sparks: more room for long context and more chats at once than on {}.", k.sparks.iter().filter(|c| **c < n).max().copied().unwrap_or(1)),
            _ => format!("One server across all {n} Sparks: the fewest this model needs for its size."),
        }
    }

    /// Whether the chosen model can run as copies: it runs on one Spark, and there are two or more.
    /// Vade starts any number of them, on any Sparks: copies need no cable between them.
    fn copyable(&self) -> bool {
        run::KNOWN[self.model].sparks.contains(&1) && self.reach.len() >= 2
    }

    /// One server, copies on single Sparks, or copies on pairs: as many Sparks as it can take.
    fn choose_copies(&mut self, on: bool, paired: bool) {
        self.picked.clear();
        self.copies = on && self.copyable();
        self.paired = paired && self.copies && self.pairable();
        self.count = self.counts().into_iter().max().unwrap_or(0);
        self.armed = None;
        self.planned = None;
    }

    /// Whether the chosen model can run as copies on pairs of Sparks: it runs as copies and on two
    /// Sparks, and there are four or more (two pairs at least).
    fn pairable(&self) -> bool {
        run::pairable(&run::KNOWN[self.model]) && self.reach.len() >= 4
    }

    /// The Sparks a start takes: the ones picked when as many are picked as the number asks
    /// for, else the first ones.
    fn runners(&self) -> Vec<run::Reach> {
        let picked: Vec<run::Reach> = self.picked.iter().filter_map(|ip| self.reach.iter().find(|r| r.device.address == *ip).cloned()).collect();
        if picked.len() == self.count && self.count > 0 {
            return picked;
        }
        // Two Sparks run a model over the cable between them: the first pair joined by one,
        // those that hold the weights first.
        if self.count == 2 && !self.copies {
            if let Some((a, b)) = self.pairs().into_iter().min_by_key(|(a, b)| 2 - (self.holds(a) as u8 + self.holds(b) as u8)) {
                return vec![a, b];
            }
        }
        self.reach.iter().take(self.count).cloned().collect()
    }

    /// The job Models shows whole: the one picked while it is kept, else the newest.
    fn shown(&self) -> Option<&run::Job> {
        self.shown_job.and_then(|id| self.ran.jobs.iter().find(|j| j.id == id)).or(self.ran.job.as_ref())
    }

    /// The devices a job asked for by `go` works on (addresses).
    fn job_touches(&self, what: &str) -> Vec<String> {
        let sparks = || self.reach.iter().map(|r| r.device.address.clone()).collect::<Vec<_>>();
        let store_of = || self.ran.sources.get(self.model).and_then(|s| s.first()).and_then(|f| self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.ssh == f.ssh)).map(|d| d.address.clone()));
        match what.split_once(' ') {
            Some(("cable", to)) => self.cable_plan(to).map(|(f, chain, _)| std::iter::once(f.device.address).chain(chain.into_iter().map(|(r, _)| r.device.address)).collect()).unwrap_or_default(),
            Some(("store-pull", ip)) | Some(("pull", ip)) => vec![ip.to_string()],
            Some(("remove", key)) => self.holders().into_iter().filter(|r| key == "all" || r.device.address == key).map(|r| r.device.address).collect(),
            None if what == "check-all" => self.reach.iter().filter(|r| self.ran.held.get(&r.device.address).and_then(|h| h.get(self.model)) == Some(&run::Held::Other) && self.usable(r)).map(|r| r.device.address.clone()).collect(),
            Some(("copy", ip)) => store_of().into_iter().chain(std::iter::once(ip.to_string())).collect(),
            Some(("spread", way)) => (way == "store").then(store_of).flatten().into_iter().chain(self.reach.iter().filter(|r| !self.usable(r)).map(|r| r.device.address.clone())).collect(),
            _ => sparks(),
        }
    }

    /// For a model Vade's start cannot point its setup at (GLM 5.3 Flash, Qwen3.8 FP4-Local): the
    /// chosen Sparks, and Vade's setup for them in its own format (each Spark's address on the
    /// cable to each chosen neighbour, the Sparks in cable order), used when Vade has none.
    fn point(&self) -> Option<run::Point> {
        let k = &run::KNOWN[self.model];
        if !run::needs_point(k) && !self.copies {
            return None;
        }
        let chosen = self.runners();
        let label = |r: &run::Reach| r.device.name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>();
        // Copies run the model of Vade's setup, on its machines: one apiece, no cables between.
        // Copies on pairs do use the cables, so their setup is written as for one server below.
        if self.copies && !self.paired {
            let machines: Vec<serde_json::Value> = chosen.iter().map(|r| serde_json::json!({ "name": label(r), "ssh": r.name, "fabric": {} })).collect();
            let spec = serde_json::json!({ "machines": machines, "hosts": chosen.iter().map(label).collect::<Vec<_>>(), "replicas": true }).to_string();
            return Some(run::Point::for_model(k, chosen.iter().map(|r| r.name.clone()).collect(), spec));
        }
        // The cable order: from the first, on to an unvisited neighbour each time.
        let mut order: Vec<&run::Reach> = chosen.first().into_iter().collect();
        while order.len() < chosen.len() {
            let last = order[order.len() - 1];
            match chosen.iter().find(|r| !order.iter().any(|o| o.device.address == r.device.address) && self.cable_ip(&last.device.address, &r.device.address).is_some()) {
                Some(next) => order.push(next),
                None => break,
            }
        }
        let machines: Vec<serde_json::Value> = chosen
            .iter()
            .map(|r| {
                let fabric: serde_json::Map<String, serde_json::Value> = chosen
                    .iter()
                    .filter(|p| p.device.address != r.device.address)
                    // Its own address on the cable to that neighbour.
                    .filter_map(|p| self.cable_ip(&p.device.address, &r.device.address).map(|ip| (label(p), serde_json::Value::String(ip))))
                    .collect();
                serde_json::json!({ "name": label(r), "ssh": r.name, "fabric": fabric })
            })
            .collect();
        let complete = order.len() == chosen.len() && machines.iter().all(|m| m["fabric"].as_object().is_some_and(|f| !f.is_empty() || chosen.len() == 1));
        let spec = if complete { serde_json::json!({ "machines": machines, "hosts": order.iter().map(|r| label(r)).collect::<Vec<_>>() }).to_string() } else { "{}".into() };
        Some(run::Point::for_model(k, chosen.iter().map(|r| r.name.clone()).collect(), spec))
    }

    /// The Sparks that hold the chosen model's folder in any form (checked, copied, incomplete).
    fn holders(&self) -> Vec<run::Reach> {
        self.reach.iter().filter(|r| matches!(self.ran.held.get(&r.device.address).and_then(|h| h.get(self.model)), Some(run::Held::Yes) | Some(run::Held::Other)) || self.ran.bytes.get(&r.device.address).and_then(|b| b.get(self.model)).is_some_and(|n| *n > 0)).cloned().collect()
    }

    /// Whether a Spark's copy of the chosen model can be started from: checked by Vade, or listed
    /// by Vade at the size of a checked copy (or of the others, when none is checked).
    fn usable(&self, r: &run::Reach) -> bool {
        self.usable_at(&r.device.address, self.model)
    }

    fn usable_at(&self, ip: &str, model: usize) -> bool {
        let at = |ip: &str| self.ran.held.get(ip).and_then(|h| h.get(model)).copied();
        let size = |ip: &str| self.ran.bytes.get(ip).and_then(|b| b.get(model)).copied().unwrap_or(0);
        match at(ip) {
            Some(run::Held::Yes) => true,
            Some(run::Held::Other) => {
                let mine = size(ip);
                let checked = self.reach.iter().filter(|o| at(&o.device.address) == Some(run::Held::Yes)).map(|o| size(&o.device.address)).max().unwrap_or(0);
                mine > 0 && (checked == 0 || mine == checked)
            }
            _ => false,
        }
    }

    /// Whether a Spark holds the chosen model, checked by Vade.
    fn holds(&self, r: &run::Reach) -> bool {
        self.ran.held.get(&r.device.address).and_then(|h| h.get(self.model)) == Some(&run::Held::Yes)
    }

    /// Whether two Sparks are joined by a fast cable. Not known (the cables not looked at), or no
    /// two Sparks share a direct cable at all (a switch between them, as other racks have): yes.
    fn joined(&self, a: &str, b: &str) -> bool {
        if self.wired.links.is_empty() || self.cable_ip(a, b).is_some() {
            return true;
        }
        let direct = self.reach.iter().enumerate().any(|(i, x)| self.reach[i + 1..].iter().any(|y| self.cable_ip(&x.device.address, &y.device.address).is_some()));
        !direct
    }

    /// The pairs of Sparks joined by a cable, in the rack's order.
    fn pairs(&self) -> Vec<(run::Reach, run::Reach)> {
        let mut out = vec![];
        for (i, a) in self.reach.iter().enumerate() {
            for b in &self.reach[i + 1..] {
                if self.joined(&a.device.address, &b.device.address) {
                    out.push((a.clone(), b.clone()));
                }
            }
        }
        out
    }

    /// The start as Vade is asked for it. A Vade that can (0.4.2 on) serves every model name a
    /// client sends with the model it runs, so that no client needs to know the name.
    fn start_words(&self) -> Option<Vec<String>> {
        let mut words = self.way_words()?;
        if engine::takes_any_model(&self.vade.head_vade) {
            words.push("--accept-any-model".into());
        }
        Some(words)
    }

    /// The start: the model, and on which Sparks and how.
    fn way_words(&self) -> Option<Vec<String>> {
        let k = &run::KNOWN[self.model];
        // Copies: Vade's setup holds exactly the chosen Sparks (see `point`), so Vade is told how many.
        if self.copies {
            if self.count < 2 || self.runners().len() != self.count || (self.paired && !self.count.is_multiple_of(2)) {
                return None;
            }
            let mut words = vec!["up".to_string()];
            words.extend(k.up.iter().map(|w| w.to_string()));
            if self.paired {
                words.extend(["--replicas".to_string(), (self.count / 2).to_string(), "--pairs".to_string()]);
            } else {
                words.extend(["--replicas".to_string(), self.count.to_string()]);
            }
            return Some(words);
        }
        // A model whose setup Orbit points itself: that setup holds exactly the chosen Sparks, so
        // Vade is told only how many (named, it would see another list and write its own setup).
        if run::needs_point(k) && self.count > 0 && self.runners().len() == self.count {
            let mut words = vec!["up".to_string()];
            words.extend(k.up.iter().map(|w| w.to_string()));
            words.extend(["--sparks".to_string(), self.count.to_string()]);
            return Some(words);
        }
        // Picked Sparks are always named to Vade; else Vade may take the first ones of its setup.
        let named = self.picked.len() == self.count && self.count > 0;
        // One picked Spark that is a machine of Vade's setup for this same model (copies leave such
        // a setup): named with --hosts, a machine of the setup as it stands. With one name and a
        // setup of several machines, --sparks starts on the setup's first machine instead.
        let setup_model = self.ran.status.as_ref().map_or("", |s| s.model.as_str());
        if let (true, 1, Some(r)) = (named, self.count, self.runners().first())
            && self.ran.setup.len() > 1
            && self.ran.setup.contains(&r.name)
            && setup_model == k.name()
        {
            let mut words = vec!["up".to_string()];
            words.extend(k.up.iter().map(|w| w.to_string()));
            words.extend(["--hosts".to_string(), r.name.clone()]);
            return engine::safe(&r.name).then_some(words);
        }
        run::up_words(&run::KNOWN[self.model], self.count, &self.runners(), if named { &[] } else { &self.ran.setup }, self.ran.status.as_ref().map_or("", |s| s.model.as_str()))
    }

    /// Start and stop run on the second click.
    fn go(&mut self, what: &str) {
        if self.armed.as_deref() != Some(what) {
            self.armed = Some(what.into());
            return;
        }
        self.armed = None;
        // While Vade is updated, the rack's model is the update's to stop and start.
        if self.upgrade.is_some() && matches!(what, "start" | "stop" | "verify" | "bench") {
            self.note = Some("Vade is being updated: wait until it is done.".into());
            return;
        }
        // Jobs run side by side unless they share a device; one that does waits.
        let touches = self.job_touches(what);
        if let Some(j) = self.ran.busy_on(&touches) {
            let rack_wide = matches!(what, "start" | "stop" | "verify" | "bench");
            self.note = Some(format!("Wait until “{}” has ended: {}", j.lines.first().cloned().unwrap_or_default(), if rack_wide { "it works on the Sparks this needs." } else { "it works on a device this needs too." }));
            return;
        }
        if self.run.is_none() || self.ctx().is_none() {
            self.note = Some("The app does not reach the head right now: look again in a moment.".into());
        }
        if let (Some(shared), Some(c)) = (&self.run, self.ctx()) {
            let k = &run::KNOWN[self.model];
            let spark = |ip: &str| self.reach.iter().find(|r| r.device.address == ip);
            match (what, self.start_words()) {
                ("start", Some(words)) => match self.start_prep() {
                    Ok(before) => run::up(shared, &c, &words, self.point().as_ref(), before.map(|(s, _)| s)),
                    Err(why) => self.note = Some(why),
                },
                ("stop", _) => run::down(shared, &c),
                ("verify", _) => run::verify(shared, &c),
                ("bench", _) => run::bench(shared, &c),
                (other, _) => {
                    if let Some(to) = other.strip_prefix("cable ") {
                        match self.cable_plan(to) {
                            Some((from, chain, check)) => {
                                let setup = self.stage_setup(std::iter::once(&from).chain(chain.iter().map(|(r, _)| r)));
                                if !run::ring_copy(shared, &c, k, &from, &chain, check, &setup) {
                                    self.note = Some("The Sparks' names are not plain enough to run this safely.".into());
                                }
                            }
                            None => self.note = Some("No way over the cables was found: the app does not know the cables between these Sparks yet. Open Setup → Cables once, then try again.".into()),
                        }
                    } else if let Some(way) = other.strip_prefix("spread ") {
                        let store = self.ran.sources.get(self.model).and_then(|s| s.iter().find(|s| !s.dir.starts_with("models/"))).cloned();
                        match (self.spread_plan(), way, &store) {
                            (None, _, _) => self.note = Some("No line over the cables through these Sparks was found: the app does not know the cables between them yet. Open Setup → Cables once, then try again.".into()),
                            (Some(_), "store", None) => self.note = Some("The storage box does not hold it (any more): look again.".into()),
                            (Some((first, chain)), _, _) => {
                                let seed = match (way, &store) {
                                    ("store", Some(s)) => run::Seed::Store(s),
                                    _ => run::Seed::Hub,
                                };
                                let setup = self.stage_setup(std::iter::once(&first).chain(chain.iter().map(|(r, _)| r)));
                                if !run::spread(shared, &c, k, seed, &first, &chain, &setup) {
                                    self.note = Some("The Sparks' names are not plain enough to run this safely.".into());
                                }
                            }
                        }
                    } else if let Some(key) = other.strip_prefix("remove ") {
                        let holders = self.holders();
                        let targets: Vec<run::Reach> = holders.into_iter().filter(|r| key == "all" || r.device.address == key).collect();
                        run::remove_model(shared, &c, k, &targets);
                    } else if other == "check-all" {
                        let unchecked: Vec<run::Reach> = self.reach.iter().filter(|r| self.ran.held.get(&r.device.address).and_then(|h| h.get(self.model)) == Some(&run::Held::Other) && self.usable(r)).cloned().collect();
                        run::check_all(shared, &c, k, &unchecked);
                    } else if let Some(store) = other.strip_prefix("store-pull ").and_then(|ip| c.stores.iter().find(|d| d.address == ip)) {
                        run::store_pull(shared, &c, k, store);
                    } else if let Some(r) = other.strip_prefix("pull ").and_then(spark) {
                        run::pull(shared, &c, k, &r.device);
                    } else if let (Some(r), Some(from)) = (other.strip_prefix("copy ").and_then(spark), self.ran.sources.get(self.model).and_then(|s| s.first())) {
                        run::copy(shared, &c, k, from, r);
                    }
                }
            }
            // The job belongs to the model it was started for (its log shows on that model's page).
            if !matches!(what, "stop") {
                run::tag_last(shared, self.model);
            }
        }
    }

    /// The weights line's choices: where to (every Spark that lacks it, each one, a storage box)
    /// and, for each, the ways there, best first.
    fn get_choices(&self, missing: &[&run::Reach], store_missing: &[rack::Device], holder: Option<String>, store: Option<String>) -> (Vec<Choice>, BTreeMap<String, Vec<Choice>>) {
        let choice = |key: &str, label: String| Choice { key: key.to_string(), label };
        let (mut targets, mut ways) = (vec![], BTreeMap::new());
        let spark_ways = || {
            let mut w = vec![];
            if let Some(h) = &holder {
                w.push(choice("cables", format!("{h} over the cables")));
            }
            if let Some(s) = &store {
                w.push(choice("store", format!("{s} (storage)")));
            }
            w.push(choice("hub", "Hugging Face (download)".into()));
            w
        };
        // Every Spark that lacks it: over the cables from one that has it; else first to one of
        // them (from the storage box, or Vade's download) and from there over the cables.
        if missing.len() > 1 {
            let mut w = vec![];
            if let Some(h) = &holder {
                w.push(choice("cables", format!("{h} over the cables")));
            }
            if let Some(s) = &store {
                w.push(choice("store", format!("{s} (storage), then over the cables")));
            }
            w.push(choice("hub", "Hugging Face (download), then over the cables".into()));
            targets.push(choice("all", format!("all {} that lack it", missing.len())));
            ways.insert("all".to_string(), w);
        }
        for r in missing {
            targets.push(choice(&r.device.address, r.device.name.clone()));
            ways.insert(r.device.address.clone(), spark_ways());
        }
        for st in store_missing {
            let key = format!("store:{}", st.address);
            targets.push(choice(&key, format!("{} (storage)", if st.name.is_empty() { &st.address } else { &st.name })));
            ways.insert(key, vec![choice("hub", "Hugging Face (download)".into())]);
        }
        (targets, ways)
    }

    /// The address of Spark `b` on a fast cable that joins it to Spark `a` (none: no cable between them).
    /// (See also `live_rate`.)
    fn cable_ip(&self, a: &str, b: &str) -> Option<String> {
        let w = &self.wired;
        w.links.iter().find_map(|(i, j)| {
            let (pi, pj) = (w.ports.get(*i)?, w.ports.get(*j)?);
            let ip = if pi.spark == a && pj.spark == b { &pj.ip } else if pj.spark == a && pi.spark == b { &pi.ip } else { return None };
            ip.split('/').next().filter(|x| !x.is_empty()).map(str::to_string)
        })
    }

    /// How the chosen model goes from a Spark that holds it to `to` (an address; empty: every Spark
    /// that lacks it): the source (a neighbour of the first where it can be), and the line of Sparks
    /// each with the address it is reached at from the one before (a cable's, else the home network's).
    /// And whether Vade still has to check the source's copy.
    fn cable_plan(&self, to: &str) -> Option<(run::Reach, Vec<(run::Reach, String)>, bool)> {
        let held = |ip: &str| self.ran.held.get(ip).and_then(|h| h.get(self.model)).copied();
        let _ = held;
        let left: Vec<String> = if to.is_empty() { self.reach.iter().filter(|r| !self.usable(r)).map(|r| r.device.address.clone()).collect() } else { vec![to.to_string()] };
        self.cable_plan_for(left)
    }

    /// What a start does first, for the chosen Sparks: Ok(None) when every one holds the model as
    /// Vade checked it; Ok(script) when the rest can be done here (a copy over the cables from a
    /// Spark that has it, Vade's check of copies it has not checked); Err(why) when not.
    fn start_prep(&self) -> Result<Option<(String, String)>, String> {
        let k = &run::KNOWN[self.model];
        let chosen = self.runners();
        let held = |r: &run::Reach| self.ran.held.get(&r.device.address).and_then(|h| h.get(self.model)).copied();
        // A copy Vade lists and that is complete is used as it is: Vade starts from it (it checks
        // that every file is there). Only Sparks without one get it first.
        let missing: Vec<String> = chosen.iter().filter(|r| !self.usable(r)).map(|r| r.device.address.clone()).collect();
        let unchecked: Vec<run::Reach> = vec![];
        let _ = held;
        if missing.is_empty() {
            return Ok(None);
        }
        let names = |ips: &[String]| ips.iter().filter_map(|ip| self.reach.iter().find(|r| r.device.address == *ip)).map(|r| r.device.name.clone()).collect::<Vec<_>>().join(", ");
        // No Spark holds it but the storage box does: from there to the first Spark without it,
        // then over the cables from that one to the rest.
        let store = self.ran.sources.get(self.model).and_then(|s| s.iter().find(|s| !s.dir.starts_with("models/"))).cloned();
        let none_here = !self.reach.iter().any(|r| self.usable(r));
        let seed: Option<(run::Source, run::Reach)> = match (none_here, &store) {
            (true, Some(s)) => chosen.iter().find(|r| missing.contains(&r.device.address)).map(|r| (s.clone(), r.clone())),
            _ => None,
        };
        let rest: Vec<String> = missing.iter().filter(|ip| seed.as_ref().is_none_or(|(_, r)| r.device.address != **ip)).cloned().collect();
        let copy = if rest.is_empty() {
            None
        } else {
            let plan = match &seed {
                Some((_, first)) => self.chain_from(first, rest.clone()).map(|chain| (first.clone(), chain, false)),
                None => self.cable_plan_for(rest.clone()),
            };
            match plan {
                // Every step over a cable (the home network would take hours for these sizes).
                Some(p) if p.1.iter().all(|(r, ip)| *ip != r.device.address && !ip.is_empty()) => Some(p),
                _ if none_here && store.is_none() => return Err(format!("Its weights are on no Spark and in no storage folder yet: get them under Weights below.")),
                _ => return Err(format!("Its weights are not on {} yet, and no Spark that has them can send them over the cables: get them under Weights below.", names(&rest))),
            }
        };
        // Checked at the copy's end: the Sparks it went to, and its source when unchecked.
        let covered: Vec<String> = copy.as_ref().map(|(f, chain, check)| chain.iter().map(|(r, _)| r.device.address.clone()).chain(check.then(|| f.device.address.clone())).collect()).unwrap_or_default();
        let check: Vec<run::Reach> = unchecked.into_iter().filter(|r| !covered.contains(&r.device.address)).collect();
        let setup = copy.as_ref().map(|(f, chain, _)| self.stage_setup(std::iter::once(f).chain(chain.iter().map(|(r, _)| r)))).unwrap_or_default();
        let script = run::ready_script(k, seed.as_ref().map(|(s, r)| (run::Seed::Store(s), r)), copy.as_ref().map(|(f, chain, c)| (f, chain.as_slice(), *c, setup.as_str())), &check, &chosen).ok_or_else(|| "The Sparks' names are not plain enough to run this safely.".to_string())?;
        let mut said = vec![];
        if let Some((s, r)) = &seed {
            said.push(format!("copies {} GB from {} to {}", k.gb, s.name, r.device.name));
        }
        if let Some((from, chain, _)) = &copy {
            said.push(format!("copies {} GB over the cables from {} to {}", k.gb, from.device.name, chain.iter().map(|(r, _)| r.device.name.as_str()).collect::<Vec<_>>().join(", ")));
        }
        let to_check: Vec<String> = seed.iter().map(|(_, r)| r.device.address.clone()).chain(covered.iter().cloned()).chain(check.iter().map(|r| r.device.address.clone())).collect();
        said.push(format!("has Vade check every file on {}", names(&to_check)));
        Ok(Some((script, format!("Start first {}, then loads it.", said.join(" and ")))))
    }

    /// For a copy to every Spark that lacks the chosen model: the one that gets it first, and the
    /// line on from it, every step over a cable (the home network would take hours for these
    /// sizes). The first is the one from which such a line reaches all the others.
    fn spread_plan(&self) -> Option<(run::Reach, Vec<(run::Reach, String)>)> {
        let left: Vec<String> = self.reach.iter().filter(|r| !self.usable(r)).map(|r| r.device.address.clone()).collect();
        left.iter().find_map(|f| {
            let first = self.reach.iter().find(|r| r.device.address == *f)?.clone();
            let chain = self.chain_from(&first, left.iter().filter(|t| *t != f).cloned().collect())?;
            chain.iter().all(|(r, ip)| *ip != r.device.address && !ip.is_empty()).then_some((first, chain))
        })
    }

    /// These Sparks in Vade's setup format, for `vade stage`: each one's login and its own address
    /// on the cable to each of the others it is joined to.
    fn stage_setup<'a>(&self, sparks: impl Iterator<Item = &'a run::Reach>) -> String {
        let sparks: Vec<&run::Reach> = sparks.collect();
        let mut s = String::from("# Written by Orbit in vade setup's format, for vade stage.\n");
        for r in &sparks {
            s.push_str(&format!("[machine {}]\nssh = {}\n", run::label(r), r.name));
            for p in sparks.iter().filter(|p| p.device.address != r.device.address) {
                if let Some(ip) = self.cable_ip(&p.device.address, &r.device.address) {
                    s.push_str(&format!("fabric.{} = {ip}\n", run::label(p)));
                }
            }
            s.push('\n');
        }
        s
    }

    /// The line of Sparks a copy goes along from `from` to every one of `left`: each next one
    /// joined by a cable to the one before where it can be, with the address it is reached at.
    fn chain_from(&self, from: &run::Reach, mut left: Vec<String>) -> Option<Vec<(run::Reach, String)>> {
        let mut at = from.device.address.clone();
        let mut chain = vec![];
        while !left.is_empty() {
            let next = left.iter().find(|t| self.cable_ip(&at, t).is_some()).cloned().unwrap_or_else(|| left[0].clone());
            let ip = self.cable_ip(&at, &next).unwrap_or_else(|| next.clone());
            chain.push((self.reach.iter().find(|r| r.device.address == next)?.clone(), ip));
            left.retain(|t| *t != next);
            at = next;
        }
        Some(chain)
    }

    fn cable_plan_for(&self, mut left: Vec<String>) -> Option<(run::Reach, Vec<(run::Reach, String)>, bool)> {
        let held = |ip: &str| self.ran.held.get(ip).and_then(|h| h.get(self.model)).copied();
        // Only a usable copy is copied from (not one that broke off).
        let holders: Vec<&run::Reach> = self.reach.iter().filter(|r| self.usable(r) && !left.contains(&r.device.address)).collect();
        if left.is_empty() || holders.is_empty() {
            return None;
        }
        // Prefer a checked copy, and one joined by a cable to a Spark that gets it.
        let from = holders.iter().max_by_key(|h| (left.iter().any(|t| self.cable_ip(&h.device.address, t).is_some()), held(&h.device.address) == Some(run::Held::Yes))).map(|h| (*h).clone())?;
        let mut at = from.device.address.clone();
        let mut chain = vec![];
        while !left.is_empty() {
            let next = left.iter().find(|t| self.cable_ip(&at, t).is_some()).cloned().unwrap_or_else(|| left[0].clone());
            let ip = self.cable_ip(&at, &next).unwrap_or_else(|| next.clone());
            let r = self.reach.iter().find(|r| r.device.address == next)?.clone();
            chain.push((r, ip));
            left.retain(|t| *t != next);
            at = next;
        }
        let check = held(&from.device.address) != Some(run::Held::Yes);
        Some((from, chain, check))
    }

    /// Who the head's commands are about: the head, the Sparks as it names them, the storage boxes.
    fn ctx(&self) -> Option<run::Ctx> {
        let head = self.vade.head.clone()?;
        let stores = self.rack.as_ref().map(|r| r.device.iter().filter(|d| d.kind == "storage").cloned().collect()).unwrap_or_default();
        Some(run::Ctx { head, sparks: self.reach.clone(), stores })
    }

    fn home_rect(&self) -> Rect {
        let w = (self.size.width - 80.0).min(1100.0);
        Rect { x: (self.size.width - w) / 2.0, y: self.top() - 10.0, w, h: self.map_height() + 120.0 }
    }

    fn map_height(&self) -> f32 {
        (self.size.height - BAR_H - 190.0).clamp(280.0, 470.0)
    }

    /// The rack as it is cabled: the devices in the order of their jacks on the switch, each
    /// cable going down into its jack, the fast cables between the Sparks above.
    fn rack_map(&self, o: f32) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        let devices = self.rack.as_ref().map(|r| r.device.as_slice()).unwrap_or_default();
        let plan = self.plan.lock().unwrap().clone();
        // A network card of the rack: a device's own, or one of a Spark's fast ports (as the cables look found them).
        let known = |mac: &str| devices.iter().any(|d| !d.mac.is_empty() && d.mac.eq_ignore_ascii_case(mac)) || self.wired.ports.iter().any(|p| !p.mac.is_empty() && p.mac.eq_ignore_ascii_case(mac));
        // Sparks the switch sees that the rack does not have yet (a Spark just plugged in).
        let new_sparks = |macs: &[String]| macs.iter().filter(|m| !known(m) && m.to_lowercase().starts_with(scan::SPARK_MAC)).count();
        let switch = devices.iter().find(|d| d.kind == "switch");
        // A switch the rack does not list, but its devices are plugged into (they hear it): drawn by its own name.
        let switch_name = match switch {
            Some(d) => Some(if d.name.is_empty() { d.address.clone() } else { d.name.clone() }),
            None => plan.as_ref().filter(|s| s.heard).map(|s| [&s.name, &s.board].into_iter().find(|n| !n.is_empty()).cloned().unwrap_or_else(|| "Switch".into())),
        };
        let news = self.news();
        // A CRS312 is drawn as its front really is: ether1-4, ether5-8, combo1-4, then the management port.
        // The port each device is on: as the switch sees it now, else where it was last seen.
        let port_of = |d: &rack::Device| self.port_of(d, plan.as_ref());
        let cabled: Vec<&rack::Device> = devices.iter().filter(|d| d.kind != "switch").collect();
        // A CRS312's front as it really is, always: whether a device is on or off changes neither
        // the front nor where the device stands. A combo port is drawn in the socket it uses.
        let front: Vec<(String, f32, f32, bool)> = if plan.as_ref().is_some_and(|sw| sw.mikrotik && sw.board.starts_with("CRS312")) {
            let in_cage = |name: &str| plan.as_ref().is_some_and(|sw| sw.ports.iter().any(|p| p.name == name && p.sfp));
            map::CRS312_RJ45
                .iter()
                .map(|(name, share)| match map::CRS312_CAGES.iter().find(|(n, ..)| n == name).filter(|_| in_cage(name)) {
                    Some((_, at, dy)) => (name.to_string(), *at, *dy, true),
                    None => (name.to_string(), *share, map::ROW, false),
                })
                .collect()
        } else {
            vec![]
        };
        let port = |name: &str| plan.as_ref().and_then(|sw| sw.ports.iter().find(|p| p.name == name));
        let off = |d: &rack::Device| self.not_answering(d) || self.out_of_reach(d);
        // Each device's jack, by address.
        let mut jack_of: BTreeMap<String, usize> = BTreeMap::new();
        let jacks: Vec<map::Jack> = if front.is_empty() {
            let mut jacks: Vec<map::Jack> = plan.iter().flat_map(|sw| sw.ports.iter()).map(|p| map::Jack { name: p.name.clone(), rate: p.rate.clone(), others: p.macs.iter().filter(|m| !known(m)).count(), new_sparks: new_sparks(&p.macs), at: None, linked: true, dy: 0.0, cage: false }).collect();
            if switch_name.is_some() {
                for d in &cabled {
                    match port_of(d) {
                        // Its port, dark while nothing answers in it.
                        Some(name) => match jacks.iter().position(|j| j.name == name) {
                            Some(k) => _ = jack_of.insert(d.address.clone(), k),
                            None => {
                                jacks.push(map::Jack { name, rate: String::new(), others: 0, new_sparks: 0, at: None, linked: false, dy: 0.0, cage: false });
                                jack_of.insert(d.address.clone(), jacks.len() - 1);
                            }
                        },
                        // A device whose port is not known (it does not say, the switch does not
                        // either): still cabled, to a jack of its own, lit while it answers.
                        None => {
                            jacks.push(map::Jack { name: String::new(), rate: String::new(), others: 0, new_sparks: 0, at: None, linked: !off(d), dy: 0.0, cage: false });
                            jack_of.insert(d.address.clone(), jacks.len() - 1);
                        }
                    }
                }
            }
            jacks
        } else {
            front.iter().map(|(name, at, dy, cage)| map::Jack { name: name.clone(), rate: port(name).map(|p| p.rate.clone()).unwrap_or_default(), others: port(name).map_or(0, |p| p.macs.iter().filter(|m| !known(m)).count()), new_sparks: port(name).map_or(0, |p| new_sparks(&p.macs)), at: Some(*at), linked: port(name).is_some(), dy: *dy, cage: *cage }).collect()
        };
        let mut units: Vec<map::Unit> = devices
            .iter()
            .filter(|d| d.kind != "switch")
            .map(|d| {
                let (state, lit) = self.device_state(d);
                // A device that is off has no readings and nothing to update: what it said last is not shown.
                let off = self.not_answering(d) || self.out_of_reach(d);
                let r = self.lived.get(&d.address).filter(|_| !off);
                map::Unit {
                    address: d.address.clone(),
                    name: if d.name.is_empty() { d.address.clone() } else { d.name.clone() },
                    kind: match d.kind.as_str() {
                        "spark" => Kind::Spark,
                        "storage" => Kind::Storage,
                        _ => Kind::Computer,
                    },
                    shape: Shape::of(match d.kind.as_str() { "spark" => Kind::Spark, "storage" => Kind::Storage, _ => Kind::Computer }, &d.name, d.this, &d.drawing),
                    state,
                    lit,
                    off: self.not_answering(d),
                    lines: [r.map(|r| format!("{:.0}/{:.0} GB · {:.0} °C · {:.0} W", r.used, r.total, r.heat, r.watts)).unwrap_or_default(), String::new()],
                    news: if off { 0 } else { news.get(&d.address).map_or(0, Vec::len) },
                    busy: self.busy_word(d).is_some(),
                    memory: r.filter(|r| r.total > 0.0).map(|r| r.used / r.total),
                    jack: jack_of.get(&d.address).copied().or_else(|| port_of(d).and_then(|name| jacks.iter().position(|j| j.name == name))),
                }
            })
            .collect();
        // In the order of the jacks, so no cable crosses another; what has no jack keeps its place after.
        units.sort_by_key(|u| u.jack.unwrap_or(usize::MAX));
        let place = |spark: &str| units.iter().position(|u| u.address == spark);
        // One line per cable (its two rails are one cable), from the socket it is in to the socket at the other end.
        let socket = |name: &str| if name.ends_with("np1") { 1u8 } else { 0u8 };
        let mut links: Vec<(usize, u8, usize, u8)> = self
            .wired
            .links
            .iter()
            .filter_map(|(i, j)| {
                let (a, b) = (self.wired.ports.get(*i)?, self.wired.ports.get(*j)?);
                (a.rail() == 0).then_some(())?;
                Some((place(&a.spark)?, socket(&a.name), place(&b.spark)?, socket(&b.name)))
            })
            .collect();
        links.sort();
        links.dedup();
        let active = self.ran.status.as_ref().is_some_and(|s| s.ready && s.active > 0) || self.talked.busy;
        let width = (self.size.width - 80.0).min(1100.0);
        canvas(map::Map {
            pal,
            units,
            switch: switch_name.map(|n| (n, jacks)),
            links,
            serving: self.ran.status.as_ref().is_some_and(|s| s.ready),
            active,
            time: self.field.time(),
            shown: o,
            click: Msg::Device,
            switch_address: switch.map(|d| d.address.clone()),
            switch_news: switch.and_then(|d| news.get(&d.address)).map_or(0, Vec::len),
            switch_off: switch.is_some_and(|d| self.not_answering(d)),
        })
        .width(width)
        .height(self.map_height())
        .into()
    }

    /// The rack as the centre piece. Looking at it starts in the background.
    fn home(&mut self) {
        if self.rack.is_none() {
            return;
        }
        self.scene = Scene::Home;
        self.field.wordmark(false);
        self.note = None;
        self.armed = None;
        // A device the app can get into but whose look is not known yet (a rack from before) is
        // looked at once, so that it is drawn as what it is.
        if self.prep.is_none() && self.rack.as_ref().is_some_and(|r| r.device.iter().any(|d| d.kind == "computer" && !d.this && d.drawing.is_empty() && (!d.user.is_empty() || !d.own.is_empty()))) {
            self.prep = self.rack.as_ref().map(|r| prep::check(&r.device, &self.user));
        }
        self.read_switch();
        // The readings follow the Sparks the app can log in to: a Spark prepared since gets its own.
        let sparks: Vec<rack::Device> = self.rack.as_ref().map(|r| r.device.iter().filter(|d| d.kind == "spark").cloned().collect()).unwrap_or_default();
        let who: Vec<String> = sparks.iter().filter(|d| !d.user.is_empty() || d.this).map(|d| d.address.clone()).collect();
        let ways: Vec<String> = self.rack.as_ref().map(|r| r.device.iter().map(|d| format!("{} {} {} {}", d.address, d.user, d.own, d.ssh)).collect()).unwrap_or_default();
        let fresh = self.live.is_none() || who != self.live_for;
        if fresh {
            self.alive.store(false, std::sync::atomic::Ordering::Relaxed);
            self.alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
            self.live = Some(live::watch(sparks, self.alive.clone()));
            // A head with an encrypted disk waits after a restart: its unlock door is watched.
            self.locked = Some(unlock::watch(self.alive.clone()));
            self.live_for = who;
            self.lived.clear();
        }
        // What waits to be updated is looked at anew with the readings, and when a device's way in changes.
        if fresh || ways != self.waiting_for {
            self.waiting_alive.store(false, std::sync::atomic::Ordering::Relaxed);
            self.waiting_alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
            self.waiting = self.rack.as_ref().map(|r| updates::watch(r.device.clone(), self.head(), self.waiting_alive.clone()));
            // Which devices are there, every few seconds: what is off shows as off, what comes back is asked again.
            note::note(&format!("Orbit {} watches the rack", env!("CARGO_PKG_VERSION")));
            self.present = self.rack.as_ref().map(|r| here::watch(r.device.clone(), self.head(), self.waiting_alive.clone()));
            self.waiting_for = ways;
        }
        // The cables drawn over the Sparks are the app's own finding.
        if self.wires.is_none() {
            self.wires = Some(cables::look(self.sparks()));
        }
        if self.engine.is_none() {
            self.engine = self.rack.as_ref().map(engine::check);
            self.vade = engine::View::default();
            self.run = None;
            self.ran = run::View::default();
        }
        self.zones();
    }

    /// Which models are where, read anew quietly (what is shown stays until the answer is in).
    fn models_again(&mut self) {
        if let (Some(shared), Some(c)) = (&self.run, self.ctx()) {
            run::again(shared, &c);
            self.models_looked = Instant::now();
        }
    }

    fn run(&mut self) {
        self.field.wordmark(false);
        self.armed = None;
        if (self.run.is_none() || self.reach.is_empty()) && self.engine_settled() {
            self.begin_run();
            self.models_looked = Instant::now();
        } else if self.scene != Scene::Run && self.models_looked.elapsed() > Duration::from_secs(20) {
            // Opened again: which models are where is read anew, the old answer shown meanwhile.
            if let (Some(shared), Some(c)) = (&self.run, self.ctx()) {
                run::again(shared, &c);
                self.models_looked = Instant::now();
            }
        }
        // The model that runs is the one shown first, with its tools.
        if let Some(i) = self.ran.status.as_ref().filter(|s| !s.model.is_empty() && s.phase != "stopped").and_then(|s| run::KNOWN.iter().position(|k| k.name() == s.model || k.up.contains(&s.model.as_str()))) {
            if self.scene != Scene::Run && self.model != i {
                self.picked.clear();
                self.model = i;
                self.copies &= self.copyable();
                self.paired &= self.copies && self.pairable();
                self.count = self.counts().into_iter().max().unwrap_or(0);
            }
        }
        self.scene = Scene::Run;
        self.zones();
        self.stir();
    }

    /// Whether there is an engine to talk to: Vade says one is ready, or a stand-in address is named.
    fn can_talk(&self) -> bool {
        self.ran.status.as_ref().is_some_and(|s| s.ready) || std::env::var_os("ORBIT_APP_ENDPOINT").is_some()
    }

    fn chat(&mut self) {
        self.field.wordmark(false);
        self.scene = Scene::Chat;
        self.chat_focus = true;
        self.armed = None;
        if self.can_talk() && self.line.lock().unwrap().is_none() {
            self.open_line();
        }
        self.zones();
        self.stir();
    }

    fn say(&mut self) {
        self.relined = false;
        let said = self.typed.trim().to_string();
        let url = match &*self.line.lock().unwrap() {
            Some(Ok(line)) => line.url.clone(),
            _ => return,
        };
        if said.is_empty() || self.talked.busy {
            return;
        }
        self.typed.clear();
        let model = self.ran.status.as_ref().filter(|s| s.ready).map(|s| s.model.clone());
        chat::send(&self.talk, url, model, said, self.hush.clone());
    }

    fn sparks(&self) -> Vec<rack::Device> {
        self.rack.as_ref().map(|r| r.device.iter().filter(|d| d.kind == "spark" && (!d.user.is_empty() || d.this)).cloned().collect()).unwrap_or_default()
    }

    fn cables(&mut self) {
        self.field.wordmark(false);
        self.scene = Scene::Cables;
        self.armed = None;
        if self.wires.is_none() || self.wired.doing.is_none() {
            self.wires = Some(cables::look(self.sparks()));
        }
        // Vade's own verdict on the cabling (only with a setup of several Sparks on the head).
        if let Some(head) = self.head().filter(|_| self.sparks().len() > 1) {
            self.vade_cable = Some(cables::vade_cable(&head));
        }
        if self.cable_live.is_none() {
            self.cable_live_alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
            let live = cables::watch(self.sparks(), self.cable_live_alive.clone());
            // Earlier speed tests stay on the page.
            live.lock().unwrap().tests = self.cable_now.tests.clone();
            self.cable_live = Some(live);
        }
        self.zones();
        self.stir();
    }

    fn history(&mut self) {
        self.field.wordmark(false);
        self.scene = Scene::History;
        self.armed = None;
        self.note = None;
        if let Some(e) = self.rack.as_ref().map(|r| r.energy.clone()) {
            let plain = |n: f32| if n > 0.0 { format!("{n}") } else { String::new() };
            // The price is typed in cents (as electricity is priced: 31 ct, 16.5 ¢), kept in euros or dollars.
            let cents = |n: f32| if n > 0.0 { format!("{:.2}", n * 100.0).trim_end_matches('0').trim_end_matches('.').to_string() } else { String::new() };
            self.energy_typed = (cents(e.price), plain(e.other_watts), if e.currency == "USD" { "USD".into() } else { "EUR".into() });
        }
        if let Some(head) = self.head().filter(|_| self.keep.is_none() || self.kept.doing.is_none()) {
            self.keep = Some(keep::look(&head));
        }
        self.zones();
        self.stir();
    }

    /// Where the gateway listens for the chosen network: the head's Tailscale address, or its local address.
    fn remote_listen(&self) -> Option<String> {
        let rack = self.rack.as_ref()?;
        if rack.network == "tailscale" {
            Some(if self.remoted.tailscale.is_empty() { rack.head_tailscale.clone() } else { self.remoted.tailscale.clone() }).filter(|t| !t.is_empty())
        } else {
            Some(rack.head.clone())
        }
    }

    /// Vade's engine on the head, as its status names it (`localhost:18080`).
    fn engine_at(&self) -> (String, u16) {
        let endpoint = self.ran.status.as_ref().map(|s| s.endpoint.clone()).unwrap_or_default();
        let hostport = endpoint.split("://").nth(1).and_then(|r| r.split('/').next()).unwrap_or("");
        let (host, port) = hostport.rsplit_once(':').map(|(h, p)| (h.to_string(), p.parse().unwrap_or(18080))).unwrap_or(("127.0.0.1".into(), 18080));
        (if host.is_empty() || host == "localhost" { "127.0.0.1".into() } else { host }, port)
    }

    fn remote_do(&mut self, what: &'static str) {
        let Some(head) = self.head() else { return };
        match what {
            "open" => {
                self.remote_open = !self.remote_open;
                self.updates_open = false;
                self.hover = None;
                self.remote_key_shown = false;
                if self.remote_open && self.remoted.doing.is_none() {
                    self.remote = Some(remote::look(&head));
                }
            }
            "look" => {
                self.asked = Some(("remote", self.field.time()));
                self.remote = Some(remote::look(&head));
            }
            "on" => {
                if let (Some(r), Some(listen)) = (&self.remote, self.remote_listen()) {
                    remote::install(r, &head, listen, self.engine_at());
                }
            }
            "off" => {
                if let Some(r) = &self.remote {
                    remote::remove(r, &head, self.engine_at());
                }
            }
            // A second press while one is being set up changes nothing.
            "door" if self.remote.as_ref().is_some_and(|r| r.lock().unwrap().doing.is_some()) => {}
            "door" => {
                let r = self.remote.get_or_insert_with(|| remote::look(&head)).clone();
                remote::door(&r, &head, self.engine_at());
            }
            "tailscale" | "local" => {
                if let Some(rack) = &mut self.rack {
                    // A rack from before kept one choice for both: this computer's way stays as it was.
                    if rack.way.is_empty() {
                        rack.way = rack.mode().to_string();
                    }
                    rack.network = what.to_string();
                    self.note = rack::save(rack).err();
                }
                // A gateway that runs moves to the chosen network's address.
                if let (true, Some(r), Some(listen)) = (self.remoted.on, &self.remote, self.remote_listen()) {
                    remote::install(r, &head, listen, self.engine_at());
                }
            }
            "show" => self.remote_key_shown = !self.remote_key_shown,
            "key" if self.armed.as_deref() != Some("remote key") => self.armed = Some("remote key".into()),
            "key" => {
                self.armed = None;
                if let Some(r) = &self.remote {
                    remote::renew(r, &head);
                }
            }
            "firewall" => {
                if let Some(r) = &self.remote {
                    remote::open_firewall(r, &head, std::mem::take(&mut self.sudo));
                }
            }
            _ => {}
        }
    }

    /// The Remote access panel, over the rack page.
    fn remote_panel(&self, anchor: Rectangle) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        let r = &self.remoted;
        let head = self.head().map(|h| if h.name.is_empty() { h.address } else { h.name }).unwrap_or_default();
        let tailscale = self.rack.as_ref().is_some_and(|x| x.network == "tailscale");
        let label = |s: &'static str| text(s).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0));
        let small = |s: String| text(s).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0));
        let free = r.doing.is_none() && !r.looking;
        let ts_known = !r.tailscale.is_empty() || self.rack.as_ref().is_some_and(|x| !x.head_tailscale.is_empty());
        let mut body = column![row![label("REMOTE ACCESS"), Space::with_width(Length::Fill), look::quiet_x(pal, Msg::Remote("open"))].align_y(Alignment::Center)].spacing(10);
        body = body.push(small(format!("The model the rack runs, for your other computers and tools, protected by a key, like an OpenAI or Anthropic endpoint. It runs on {head} as your own service, even while this app is closed or this computer is off.")));
        if r.looking && r.key.is_empty() {
            body = body.push(small(format!("asking {head}…")));
        } else {
            body = body.push(switch("Let other computers use the model", r.on, pal, (free && r.python && self.remote_listen().is_some()).then_some(Msg::Remote(if r.on { "off" } else { "on" }))));
            if !r.python {
                body = body.push(small(format!("{head} has no python3, which the gateway needs.")));
            }
            // Where the gateway can be reached from. How this app itself reaches the rack is Setup › Network.
            body = body.push(Space::with_height(2)).push(label("FROM WHERE"));
            body = body.push(row![
                word(if tailscale { "( ) Local" } else { "(•) Local" }, !tailscale, 1.0, pal, Msg::Remote("local")),
                text("  ").size(SMALL),
                word(if tailscale { "(•) Tailscale" } else { "( ) Tailscale" }, tailscale, 1.0, pal, Msg::Remote("tailscale")),
            ].align_y(Alignment::Center));
            body = body.push(small(if tailscale {
                if ts_known { format!("Tools on any device in your tailnet can use the model, wherever they are. It answers at {head}'s Tailscale address.") } else { format!("{head} is not in your tailnet (no Tailscale address there): install Tailscale on it, or choose Local.") }
            } else {
                format!("Tools in the rack's local network can use the model. It answers at {head}'s local address.")
            }));
            body = body.push(small("This is set on the rack. How this computer reaches the rack is its own choice: Setup › Network.".to_string()));
            if r.on {
                body = body.push(Space::with_height(2)).push(label("HOW TO USE IT"));
                let url = r.url();
                let key = if self.remote_key_shown { r.key.clone() } else { format!("{}…", r.key.chars().take(6).collect::<String>()) };
                let quiet = |t: &'static str, m: Msg| button(text(t).font(MONO).size(SMALL)).padding([0, 6]).on_press(m).style(move |_, status| button::Style { background: None, text_color: rgb(if matches!(status, button::Status::Hovered) { pal.sel } else { pal.ink3 }, 1.0), ..button::Style::default() });
                let line = |name: &'static str, value: String| row![text(name).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0)).width(70), text(value).font(MONO).size(WORD).color(rgb(pal.text, 1.0))].spacing(8).align_y(Alignment::Center);
                body = body.push(row![line("address", url.clone()), Space::with_width(Length::Fill), quiet("Copy", Msg::Clip(url.clone()))].align_y(Alignment::Center));
                body = body.push(row![line("key", key), Space::with_width(Length::Fill), quiet(if self.remote_key_shown { "Hide" } else { "Show" }, Msg::Remote("show")), quiet("Copy", Msg::Clip(r.key.clone())), look::sure("New key", self.armed.as_deref() == Some("remote key"), pal, free.then_some(Msg::Remote("key")))].spacing(4).align_y(Alignment::Center));
                let connect = format!("orbit connect {url} {}", r.key);
                body = body.push(small("Any tool that speaks OpenAI's or Anthropic's API takes the address and the key. On another computer with Orbit, run this once; after that, `orbit code` works there without this computer:".into()));
                body = body.push(row![text(format!("orbit connect {url} KEY")).font(MONO).size(SMALL).color(rgb(pal.text, 1.0)), Space::with_width(Length::Fill), quiet("Copy", Msg::Clip(connect))].align_y(Alignment::Center));
                match &r.answers {
                    Some(Ok(models)) => body = body.push(text(format!("✓ It answers from this computer: {models}")).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0))),
                    Some(Err(why)) => body = body.push(text(format!("From this computer: {why}.")).font(MONO).size(SMALL).color(rgb(pal.text, 1.0))),
                    None => {}
                }
                // The local network through the head's firewall: once, with the owner's password.
                if !tailscale && r.firewall && !r.firewall_open {
                    let field = move |_: &Theme, status: text_input::Status| text_input::Style {
                        background: Background::Color(rgb(pal.bg, 0.72)),
                        border: Border { color: rgb(if matches!(status, text_input::Status::Focused) { pal.ink3 } else { pal.ink1 }, 1.0), width: 1.0, radius: RADIUS.into() },
                        icon: rgb(pal.muted, 1.0),
                        placeholder: rgb(pal.faint, 1.0),
                        value: rgb(pal.text, 1.0),
                        selection: rgb(pal.ink2, 1.0),
                    };
                    body = body.push(small(format!("{head}'s firewall does not let the local network in on port {} yet.", remote::PORT)));
                    body = body.push(row![text_input(&format!("your password for sudo on {head}"), &self.sudo).secure(true).on_input(Msg::Sudo).on_submit(Msg::Remote("firewall")).font(MONO).size(WORD).padding([6, 10]).width(280).style(field), act("Let the local network in", true, 1.0, pal, (free && !self.sudo.is_empty()).then_some(Msg::Remote("firewall")))].spacing(10).align_y(Alignment::Center));
                }
                body = body.push(row![again(r.looking || self.just_asked("remote"), self.field.time(), pal, free.then_some(Msg::Remote("look")))]);
            }
        }
        if let Some(line) = r.doing.as_ref().map(|d| format!("{d}…")).or(r.said.clone()) {
            body = body.push(text(line).font(SANS).size(SMALL).color(rgb(pal.text, 1.0)));
        }
        let boxed = container(body).padding([16, 20]).width(620).style(move |_| container::Style {
            background: Some(Background::Color(rgb(pal.bg, 1.0))),
            border: Border { color: rgb(pal.sel, 0.6), width: 1.0, radius: 8.0.into() },
            shadow: iced::Shadow { color: rgb([0, 0, 0], 0.5), offset: iced::Vector::new(0.0, 6.0), blur_radius: 18.0 },
            ..container::Style::default()
        });
        // Under its button, at the right edge.
        let x = (anchor.x + anchor.width - 620.0).max(10.0);
        container(boxed).padding(iced::Padding { top: anchor.y + anchor.height + 8.0, left: x, right: 0.0, bottom: 0.0 }).width(Length::Fill).height(Length::Fill).into()
    }

    /// The Sparks a running (or loading) model uses, by address.
    fn serving_sparks(&self) -> Vec<String> {
        if !self.ran.running() {
            return vec![];
        }
        self.reach.iter().filter(|r| self.in_setup(&r.device.address)).map(|r| r.device.address.clone()).collect()
    }

    /// Whether a Spark is one of those the head's Vade setup names (all of them when it names
    /// none). The setup may name a Spark by an alias of the head's (`spark-a1b2`) or as the app
    /// reaches it (`user@address`): both are the same Spark.
    fn in_setup(&self, address: &str) -> bool {
        // A start from here: the Sparks it starts are the setup, whatever Vade's saved one still
        // says (it names the Sparks of the run before until the start has written the new one).
        if !self.starting.is_empty() && self.ran.running_jobs().any(|j| j.kind == "start") {
            return self.starting.contains(&address.to_string());
        }
        let setup = &self.ran.setup;
        setup.is_empty()
            || self.reach.iter().any(|r| r.device.address == address && setup.contains(&r.name))
            || self.vade.head_names.get(address).is_some_and(|n| setup.contains(n))
            // By the rack's own name for it (`spark-8350`), which is Vade's too: known from the start,
            // before the look at Vade on the rack has finished.
            || self.rack.as_ref().is_some_and(|r| r.device.iter().any(|d| d.address == address && !d.name.is_empty() && setup.contains(&d.name)))
            || setup.iter().any(|n| n == address || n.rsplit_once('@').is_some_and(|(_, at)| at == address))
    }

    /// A model starts or stops on the rack (Orbit's own start or stop, from here, the bar or an
    /// earlier session): what it has ended as, for "… waits until the model has stopped".
    /// No device is restarted or powered off meanwhile: a Spark turned off while Vade stops on it
    /// keeps Vade's record of the run, and Vade cannot stop it any more after that.
    fn moving(&self) -> Option<&'static str> {
        let kinds = self.ran.running_jobs().map(|j| j.kind.as_str()).chain(self.ran.head_jobs.iter().map(|h| h.kind.as_str()));
        let mut word = None;
        for k in kinds {
            match k {
                "stop" => return Some("stopped"),
                "start" => word = Some("started"),
                _ => {}
            }
        }
        word
    }

    /// The devices whose waiting system updates the app can install (a Spark with its helper).
    /// A device's actions as icons for its page's header: cool mode and the screen's memory
    /// (switches, lit when on) and restart and power off (two clicks, lit when waiting).
    fn device_icons(&self, d: &rack::Device) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        let icon = |kind: hover::GlyphKind, on: bool, tip: String, msg: Option<Msg>| -> Element<'_, Msg> {
            let b = button(canvas(hover::Glyph { kind, pal, on }).width(22).height(22)).padding(4).on_press_maybe(msg).style(move |_, status| button::Style {
                background: Some(Background::Color(rgb(if on { pal.sel } else { pal.bg }, if on { 0.95 } else { 0.0 }))),
                border: Border { color: rgb(if on { pal.sel } else if matches!(status, button::Status::Hovered) { pal.ink3 } else { pal.ink1 }, 1.0), width: 1.0, radius: RADIUS.into() },
                ..button::Style::default()
            });
            iced::widget::tooltip(b, container(text(tip).font(MONO).size(SMALL).color(rgb(pal.text, 1.0))).padding([4, 8]).style(move |_| container::Style { background: Some(Background::Color(rgb(pal.bg, 0.98))), border: Border { color: rgb(pal.ink2, 1.0), width: 1.0, radius: RADIUS.into() }, ..container::Style::default() }), iced::widget::tooltip::Position::Bottom).into()
        };
        let armed = |k: &str| self.armed.as_deref() == Some(k);
        let mut icons = row![].spacing(8).align_y(Alignment::Center);
        // A device that is off has nothing to restart or power off.
        if self.not_answering(d) || self.out_of_reach(d) {
            return icons.into();
        }
        // Its own web page, where its look found one (a Spark's DGX Dashboard, a storage box's page).
        if let Some(Ok(seen)) = &*self.looked.lock().unwrap() {
            if let Some(p) = web::page(seen) {
                let tip = match (d.kind.as_str(), p.port) {
                    ("spark", 11000) => "Open its DGX Dashboard in the browser".to_string(),
                    ("switch", _) => "Open its WebFig in the browser".to_string(),
                    _ => format!("Open its page in the browser (port {})", p.port),
                };
                icons = icons.push(icon(hover::GlyphKind::Web, false, tip, Some(Msg::OpenWeb)));
            }
        }
        if d.kind == "spark" && self.care.is_some() && self.cared.installed() {
            let c = &self.cared;
            let free = c.doing.is_none() && !c.looking;
            icons = icons.push(icon(hover::GlyphKind::Cool, c.cool(), if c.cool() { format!("Cool mode is on ({} MHz): click to turn it off", care::COOL_MHZ) } else { "Cool mode is off: click to cap the graphics card's clock".into() }, free.then_some(Msg::Care(if c.cool() { "cool off" } else { "cool on" }))));
            if let Some(mib) = c.reserve() {
                let small = mib <= 1024;
                icons = icons.push(icon(hover::GlyphKind::Screen, small, if small { format!("Less memory kept for a screen ({mib} MiB): click for the default (at the next restart)") } else { format!("{mib} MiB kept for a screen: click to keep less (at the next restart)") }, free.then_some(Msg::Care(if small { "screen memory default" } else { "screen memory small" }))));
            }
            let still = self.moving().is_none();
            icons = icons.push(icon(hover::GlyphKind::Restart, armed("restart"), self.power_tip("Restart"), (free && still).then_some(Msg::Care("restart"))));
            icons = icons.push(icon(hover::GlyphKind::Power, armed("power off"), self.power_tip("Power off"), (free && still).then_some(Msg::Care("power off"))));
        } else if d.kind != "spark" && self.powered.contains(&d.address) {
            let still = self.moving().is_none();
            icons = icons.push(icon(hover::GlyphKind::Restart, armed("power restart"), self.power_tip("Restart"), still.then_some(Msg::DevicePower("restart"))));
            icons = icons.push(icon(hover::GlyphKind::Power, armed("power off"), self.power_tip("Power off"), still.then_some(Msg::DevicePower("off"))));
        }
        icons.into()
    }

    /// The tip of a restart or power off icon: two clicks, or why it waits.
    fn power_tip(&self, what: &str) -> String {
        match self.moving() {
            Some(w) => format!("{what} waits until the model has {w}"),
            None => format!("{what} (two clicks)"),
        }
    }

    /// Restart or power off asked for while a model starts or stops: it waits, and says so.
    fn power_waits(&mut self) -> bool {
        let Some(w) = self.moving() else { return false };
        self.armed = None;
        self.passing(Some(format!("Restart and power off wait until the model has {w}: a device turned off before that leaves Vade unable to stop the model.")));
        true
    }

    /// What the second click on one of a device's icons does.
    fn device_armed_words(&self, d: &rack::Device) -> Option<String> {
        let head = self.rack.as_ref().is_some_and(|r| r.head == d.address);
        Some(match (d.kind == "spark", self.armed.as_deref()?) {
            (true, "restart") => "Click Restart again: the Spark restarts, and a model on it stops.".into(),
            (true, "power off") => "Click Power off again: the Spark turns off. It has to be turned on by hand.".into(),
            (false, "power restart") if head => "Click Restart again: it runs the rack, so the model and this app's connection to the Sparks are gone until it is back up. If its disk is encrypted, it first waits for its disk password.".into(),
            (false, "power restart") => "Click Restart again: it restarts and is back in a few minutes.".into(),
            (false, "power off") if head => "Click Power off again: it runs the rack; the model stops and it has to be turned on by hand.".into(),
            (false, "power off") => "Click Power off again: it has to be turned on by hand.".into(),
            _ => return None,
        })
    }

    /// A note that goes by itself after twenty seconds.
    fn passing(&mut self, note: Option<String>) {
        self.note_until = note.clone().map(|n| (Instant::now() + Duration::from_secs(20), n));
        self.note = note;
    }

    /// Devices whose Vade is older than the newest build: the Sparks, and a head that is not one.
    /// The Vade a device has, as Orbit's look at Vade last found it (fresh after an update).
    fn vade_on(&self, ip: &str) -> Option<String> {
        let spark = self.vade.nodes.iter().find(|n| n.device.address == ip).map(|n| n.vade.clone());
        let head = || self.vade.head.as_ref().filter(|h| h.address == ip).map(|_| self.vade.head_vade.clone());
        spark.filter(|v| !v.is_empty()).or_else(|| head().filter(|v| !v.is_empty()))
    }

    fn vade_behind(&self) -> Vec<String> {
        self.vade.behind().into_iter().map(|(a, _)| a).collect()
    }

    /// The words on an update that waits while a model runs on that Spark.
    fn in_use_words(&self, then: &str) -> String {
        let model = self.ran.status.as_ref().map(|s| bar::title(&s.model)).filter(|m| !m.is_empty()).unwrap_or_else(|| "A model".to_string());
        format!("{model} is running on it right now.\nStop the model on Models, then {then}.")
    }

    /// Why Vade cannot be updated on the rack now, if it cannot. It is updated on the head and
    /// every Spark together (see `Upgrade`), so every Spark has to answer.
    fn vade_blocked(&self) -> Option<String> {
        if self.upgrade.is_some() {
            return Some("Vade is being updated right now.".into());
        }
        self.rack_blocked()
    }

    /// What of the rack keeps Vade from being updated: a Spark that does not answer, or a head
    /// Vade publishes no build for.
    fn rack_blocked(&self) -> Option<String> {
        use engine::{Access, State as Vade};
        let v = &self.vade;
        let off: Vec<String> = v.nodes.iter().filter(|n| matches!(n.access, Access::No(_) | Access::Off) || matches!(&n.state, Vade::Failed(w) if w.starts_with("The app cannot"))).map(|n| n.device.name.clone()).collect();
        if !off.is_empty() {
            return Some(format!("{} {} not answer. Vade is updated on the head and every Spark together, so it waits until all of them answer.", off.join(", "), if off.len() == 1 { "does" } else { "do" }));
        }
        let head = v.head.as_ref().filter(|h| h.kind != "spark" && !v.head_takes_build() && v.behind().iter().any(|(a, _)| *a == h.address));
        head.map(|h| format!("{} is not Linux on arm64: Vade publishes no build for it, so Orbit cannot update Vade there, and the Sparks wait with it. Update Vade on {} first.", self.named(&h.address), self.named(&h.address)))
    }

    /// A device of the rack by its name (its address where it has none).
    fn named(&self, ip: &str) -> String {
        self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == ip)).map(|d| if d.name.is_empty() { d.address.clone() } else { d.name.clone() }).unwrap_or_else(|| ip.to_string())
    }

    /// What Update Vade does, said before its second click.
    fn upgrade_words(&self) -> String {
        let v = &self.vade;
        let n = v.nodes.len();
        let head = v.head.as_ref().filter(|h| h.kind != "spark").map(|h| format!("{} and ", self.named(&h.address))).unwrap_or_default();
        let all = format!("Vade is updated on {head}{} Spark{} together, then the Sparks get its engine (vade install) and vade doctor checks everything.", if n > 1 { format!("all {n}") } else { n.to_string() }, if n == 1 { "" } else { "s" });
        match self.ran.status.as_ref().filter(|_| self.ran.running()) {
            Some(s) => format!("Click again: {} stops first and starts again at the end; it does not answer in between. {all}", bar::title(&s.model)),
            None => format!("Click again: {all}"),
        }
    }

    /// Update Vade, from any of its buttons (second click): the whole rack in one go (`Upgrade`).
    /// Updates a switch (its address): the first click arms, the second starts. Not while a model
    /// runs: the switch restarts, and the head loses its way to the Sparks for a while.
    fn update_switch(&mut self, ip: String) {
        let key = format!("switch {ip}");
        if self.armed.as_deref() != Some(key.as_str()) {
            self.armed = Some(key);
            return;
        }
        self.armed = None;
        if self.switch_running() {
            return;
        }
        if let Some(why) = self.switch_held() {
            self.passing(Some(why.replace('\n', " ")));
            return;
        }
        let Some(d) = self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == ip && d.kind == "switch")).cloned() else { return };
        self.switch_up = Some((ip, switch_update::start(d), false));
    }

    fn switch_running(&self) -> bool {
        self.switch_up.as_ref().is_some_and(|(_, r, _)| r.lock().unwrap().ended.is_none())
    }

    /// Why a switch cannot be updated now, if it cannot: a model runs.
    fn switch_held(&self) -> Option<String> {
        self.ran.running().then(|| {
            let model = self.ran.status.as_ref().map(|s| bar::title(&s.model)).filter(|m| !m.is_empty()).unwrap_or_else(|| "A model".to_string());
            format!("{model} is running: the switch restarts to update, and the head loses its way to the Sparks for a few minutes.\nStop the model on Models, then update.")
        })
    }

    /// The switch's update, once it has ended: what waited there is looked at anew (gone when it
    /// went well), and what it said stays a minute when it went well, ten when not.
    fn follow_switch(&mut self) {
        let Some((ip, run, taken)) = &mut self.switch_up else { return };
        let r = run.lock().unwrap().clone();
        let (Some(ok), Some(at)) = (r.ended, r.at) else { return };
        if !*taken {
            *taken = true;
            if let (true, Some(w)) = (ok, &self.waiting) {
                let mut seen = w.lock().unwrap();
                seen.waits.remove(ip.as_str());
                seen.lists.remove(ip.as_str());
            }
            updates::look_devices_now();
        }
        if at.elapsed() > Duration::from_secs(if ok { 60 } else { 600 }) {
            self.switch_up = None;
        }
    }

    fn update_vade(&mut self, key: String) {
        if self.armed.as_deref() != Some(key.as_str()) {
            self.armed = Some(key);
            return;
        }
        self.armed = None;
        if let Some(why) = self.vade_blocked() {
            self.passing(Some(why));
            return;
        }
        if self.engine.is_none() || self.run.is_none() || self.ctx().is_none() {
            self.passing(Some("The app does not reach the head right now: look again in a moment.".into()));
            return;
        }
        crate::note::note("vade update: asked for");
        self.fresh_look();
        let now = Instant::now();
        self.upgrade = Some(Upgrade { step: Up::Look, since: now, launched: false, looked: now, model: String::new(), again: None, after: 0, reading: None });
        self.drive_upgrade();
    }

    /// Vade on the rack looked at anew, now (what is shown is replaced at once).
    fn fresh_look(&mut self) {
        let Some(rack) = &self.rack else { return };
        let shared = engine::check(rack);
        self.vade = shared.lock().unwrap().clone();
        self.engine = Some(shared);
        self.rechecking = None;
    }

    /// Whether the look at Vade on the rack is complete and nothing changes there now.
    fn vade_still(&self) -> bool {
        use engine::{Access, State as Vade};
        let v = &self.vade;
        let working = |s: &Vade| matches!(s, Vade::Checking | Vade::Working(_));
        v.head.is_some() && !v.stage_looking && !v.nodes.iter().any(|n| working(&n.state) || n.access == Access::Checking) && !v.head_state.as_ref().is_some_and(working) && !v.stage_state.as_ref().is_some_and(working)
    }

    /// Why the update cannot begin, from the fresh look: something else works on the rack, or a
    /// graphics card is used by something Vade does not know of (it could not be stopped safely).
    fn upgrade_refused(&self) -> Option<String> {
        if let Some(why) = self.rack_blocked() {
            return Some(why);
        }
        let other = self.ran.running_jobs().map(|j| j.lines.first().cloned().unwrap_or_default()).chain(self.ran.head_jobs.iter().map(|h| h.label.clone())).next();
        if let Some(label) = other {
            return Some(format!("“{label}” is running: wait until it has ended, then Update Vade."));
        }
        let busy: Vec<String> = self.vade.nodes.iter().filter(|n| n.busy > 0).map(|n| n.device.name.clone()).collect();
        (!busy.is_empty() && !self.ran.running()).then(|| format!("A program uses the graphics card on {} although Vade says no model runs. Orbit cannot stop it safely: stop it there, then Update Vade.", busy.join(", ")))
    }

    fn step_to(&mut self, step: Up) {
        let after = self.ran.jobs.iter().map(|j| j.id).max().unwrap_or(0);
        if let Some(u) = &mut self.upgrade {
            crate::note::note(&format!("vade update: {step:?}"));
            (u.step, u.since, u.launched, u.looked, u.after) = (step, Instant::now(), false, Instant::now(), after);
        }
    }

    /// Where the update is, said while it goes on.
    fn upgrade_says(&mut self, what: &str) {
        let said = format!("Updating Vade · {what}…");
        if self.note.as_ref() != Some(&said) {
            (self.note, self.note_until) = (Some(said), None);
        }
    }

    /// The update ends: what it came to stays said (a minute when all went well, until the next
    /// view when not).
    fn end_upgrade(&mut self, said: String, ok: bool) {
        crate::note::note(&format!("vade update: ended {}: {}", if ok { "well" } else { "short" }, said.replace('\n', " / ")));
        self.upgrade = None;
        self.note_until = ok.then(|| (Instant::now() + Duration::from_secs(60), said.clone()));
        self.note = Some(said);
    }

    /// An update that could not put Vade everywhere: nothing runs then, so nothing is half
    /// running, and Update Vade again finishes it (and starts the model it stopped).
    fn upgrade_short(&mut self, lines: Vec<String>) {
        let again = self.upgrade.as_ref().filter(|u| u.again.is_some()).map(|u| format!(" {} starts again after that.", u.model)).unwrap_or_default();
        self.end_upgrade(format!("Vade could not be updated everywhere.\n{}\nNothing runs now, so nothing is left half running: Update Vade again to finish.{again}", lines.join("\n")), false);
    }

    /// The update, one step further when its step is done (every tick).
    fn drive_upgrade(&mut self) {
        use engine::State as Vade;
        let Some(u) = self.upgrade.clone() else { return };
        let (Some(engine), Some(run), Some(c)) = (self.engine.clone(), self.run.clone(), self.ctx()) else {
            if u.since.elapsed() > Duration::from_secs(300) {
                self.end_upgrade("The app lost the head while updating Vade. Look at the Vade page, then Update Vade again.".into(), false);
            }
            return;
        };
        let model = if u.model.is_empty() { "The model".to_string() } else { u.model.clone() };
        let waited = u.since.elapsed();
        let newest = self.vade.latest.as_ref().map(|l| format!("Vade {}", l.version)).unwrap_or_else(|| "The newest Vade".into());
        match u.step {
            Up::Look => {
                if !self.vade_still() || self.ran.status.is_none() {
                    if waited > Duration::from_secs(120) {
                        let why = if self.ran.status.is_none() { "Vade on the head did not say what runs" } else { "The rack did not answer in time" };
                        return self.end_upgrade(format!("{why}. Nothing was changed."), false);
                    }
                    return self.upgrade_says("looking at the rack first");
                }
                if let Some(why) = self.upgrade_refused() {
                    return self.end_upgrade(format!("{why} Nothing was changed."), false);
                }
                if self.ran.running() {
                    // A model runs: one an earlier update stopped was started since.
                    self.paused = None;
                    if self.vade.behind().is_empty() && !self.vade.stage_behind() {
                        return self.end_upgrade(self.vade_summary(), true);
                    }
                    let m = self.ran.status.as_ref().map(|s| s.model.clone()).unwrap_or_default();
                    let slot = Arc::new(Mutex::new(None));
                    let (to, c2, m2) = (slot.clone(), c.clone(), m.clone());
                    std::thread::spawn(move || *to.lock().unwrap() = Some(run::last_start(&c2, &m2)));
                    self.step_to(Up::Read);
                    if let Some(u) = &mut self.upgrade {
                        (u.model, u.reading) = (bar::title(&m), Some(slot));
                    }
                    return self.upgrade_says(&format!("stopping {}", bar::title(&m)));
                }
                // Nothing runs: a model an earlier update stopped is started at the end of this one.
                if let (Some((m, a)), Some(u)) = (self.paused.clone(), &mut self.upgrade) {
                    (u.model, u.again) = (m, Some(a));
                }
                if self.vade.behind().is_empty() && !self.vade.stage_behind() && self.paused.is_none() {
                    return self.end_upgrade(self.vade_summary(), true);
                }
                self.step_to(Up::Sparks);
            }
            Up::Read => {
                let got = u.reading.as_ref().and_then(|r| r.lock().unwrap().take());
                match got {
                    None => self.upgrade_says(&format!("stopping {model}")),
                    Some(Ok(Some(a))) => {
                        self.paused = Some((model.clone(), a.clone()));
                        if let Some(u) = &mut self.upgrade {
                            u.again = Some(a);
                        }
                        self.step_to(Up::Stop);
                        run::pause(&run, &c);
                        self.upgrade_says(&format!("stopping {model}"));
                    }
                    Some(Ok(None)) => self.end_upgrade(format!("{model} runs, but it was not started from Orbit, so Orbit could not start it again by itself. Stop it, then Update Vade. Nothing was changed."), false),
                    Some(Err(e)) => self.end_upgrade(format!("The head did not answer: {e}. Nothing was changed."), false),
                }
            }
            Up::Stop => match self.ran.jobs.iter().find(|j| j.kind == "stop" && j.id > u.after).map(|j| (j.ok, j.lines.last().cloned().unwrap_or_default())) {
                Some((Some(true), _)) => {
                    self.fresh_look();
                    self.step_to(Up::Free);
                    self.upgrade_says("waiting until the graphics cards are free");
                }
                Some((Some(false), last)) => {
                    self.paused = None;
                    self.end_upgrade(format!("Vade could not stop {model}: {last}\nNothing was updated. Look at Models to see what runs."), false)
                }
                _ => self.upgrade_says(&format!("stopping {model}")),
            },
            Up::Free => {
                if !self.vade_still() {
                    return self.upgrade_says("waiting until the graphics cards are free");
                }
                let busy: Vec<String> = self.vade.nodes.iter().filter(|n| n.busy > 0).map(|n| n.device.name.clone()).collect();
                if busy.is_empty() {
                    return self.step_to(Up::Sparks);
                }
                if waited > Duration::from_secs(120) {
                    return self.end_upgrade(format!("{}: the graphics card is still in use two minutes after {model} was stopped. Nothing was updated; {model} stays stopped.", busy.join(", ")), false);
                }
                if u.looked.elapsed() > Duration::from_secs(10) {
                    self.fresh_look();
                    if let Some(u) = &mut self.upgrade {
                        u.looked = Instant::now();
                    }
                }
            }
            Up::Sparks | Up::Head => {
                let sparks = u.step == Up::Sparks;
                let head = self.vade.head.clone().filter(|h| h.kind != "spark");
                let v = &self.vade;
                let behind: Vec<String> = v.nodes.iter().filter(|n| v.is_behind(&n.state, &n.vade)).map(|n| n.device.address.clone()).collect();
                let head_behind = head.as_ref().is_some_and(|h| v.behind().iter().any(|(a, _)| *a == h.address));
                let what = if sparks { "updating Vade on the Sparks".to_string() } else { format!("updating Vade on {}", head.as_ref().map(|h| self.named(&h.address)).unwrap_or_default()) };
                if !u.launched {
                    if sparks {
                        for a in &behind {
                            engine::install(&engine, a);
                        }
                    } else if head_behind {
                        engine::install_head(&engine);
                    }
                    self.vade = engine.lock().unwrap().clone();
                    if let Some(u) = &mut self.upgrade {
                        u.launched = true;
                    }
                    return self.upgrade_says(&what);
                }
                if !self.vade_still() {
                    return self.upgrade_says(&what);
                }
                let v = &self.vade;
                let mut short: Vec<String> = vec![];
                if sparks {
                    for n in v.nodes.iter() {
                        match &n.state {
                            Vade::Failed(why) => short.push(format!("{}: {why}", n.device.name)),
                            s if v.is_behind(s, &n.vade) => short.push(format!("{}: still {}", n.device.name, n.vade)),
                            _ => {}
                        }
                    }
                } else if let (Some(h), Some(state)) = (&head, &v.head_state) {
                    match state {
                        Vade::Failed(why) => short.push(format!("{}: {why}", self.named(&h.address))),
                        s if v.is_behind(s, &v.head_vade) => short.push(format!("{}: still {}", self.named(&h.address), v.head_vade)),
                        _ => {}
                    }
                }
                if !short.is_empty() {
                    return self.upgrade_short(short);
                }
                self.step_to(if sparks { Up::Head } else { Up::Engine });
            }
            Up::Engine => {
                if !self.vade_still() {
                    return self.upgrade_says("putting the new engine on the Sparks (vade install)");
                }
                if !u.launched {
                    if !self.vade.stage_behind() {
                        return self.step_to(Up::Start);
                    }
                    engine::install_stage(&engine);
                    self.vade = engine.lock().unwrap().clone();
                    if let Some(u) = &mut self.upgrade {
                        u.launched = true;
                    }
                    return self.upgrade_says("putting the new engine on the Sparks (vade install)");
                }
                if let Some(Vade::Failed(why)) = &self.vade.stage_state {
                    return self.upgrade_short(vec![format!("Engine on the Sparks: {why}")]);
                }
                if self.vade.stage_behind() {
                    let still = self.vade.stage.as_ref().map(|st| self.vade_version_of(&st.engine)).unwrap_or_default();
                    return self.upgrade_short(vec![format!("Engine on the Sparks: still {still}")]);
                }
                self.step_to(Up::Start);
            }
            Up::Start => {
                let Some(a) = u.again.clone() else { return self.step_to(Up::Doctor) };
                if !u.launched {
                    run::start_again(&run, &c, &a);
                    if let Some(u) = &mut self.upgrade {
                        u.launched = true;
                    }
                    return self.upgrade_says(&format!("starting {model} again"));
                }
                match self.ran.jobs.iter().find(|j| j.kind == "start" && j.id > u.after).map(|j| (j.ok, j.lines.last().cloned().unwrap_or_default())) {
                    Some((Some(true), _)) => {
                        self.paused = None;
                        self.step_to(Up::Ready);
                        self.upgrade_says(&format!("{model} is loading"));
                    }
                    Some((Some(false), last)) => self.end_upgrade(format!("{newest} is on the head and every Spark now, but {model} did not start again: {last}\nStart it on Models."), false),
                    _ => self.upgrade_says(&format!("starting {model} again")),
                }
            }
            Up::Ready => {
                if self.ran.status.as_ref().is_some_and(|s| s.ready) {
                    return self.step_to(Up::Doctor);
                }
                if waited > Duration::from_secs(20 * 60) {
                    return self.end_upgrade(format!("{newest} is on the head and every Spark now, and {model} was started again, but it is not ready after 20 minutes. Look at Models."), false);
                }
                self.upgrade_says(&format!("{model} is loading"));
            }
            Up::Doctor => {
                if !u.launched {
                    run::doctor(&run, &c);
                    if let Some(u) = &mut self.upgrade {
                        u.launched = true;
                    }
                    return self.upgrade_says("checking everything (vade doctor)");
                }
                let Some((ok, lines)) = self.ran.jobs.iter().find(|j| j.kind == "doctor" && j.id > u.after).and_then(|j| j.ok.map(|ok| (ok, j.lines.clone()))) else {
                    return self.upgrade_says("checking everything (vade doctor)");
                };
                let mut said = vec![self.vade_summary()];
                if u.again.is_some() {
                    said.push(format!("{model} runs again."));
                }
                let verdict = lines.iter().rev().find(|l| l.starts_with("PASS") || l.starts_with("FAIL")).cloned();
                let failed: Vec<String> = lines.iter().filter(|l| l.to_lowercase().starts_with("fail") && Some(*l) != verdict.as_ref()).take(3).cloned().collect();
                said.push(format!("vade doctor: {}", verdict.clone().unwrap_or_else(|| lines.last().cloned().unwrap_or_default())));
                said.extend(failed);
                let well = ok && verdict.is_some_and(|v| v.starts_with("PASS")) && said[0].starts_with('✓');
                self.end_upgrade(said.join("\n"), well);
            }
        }
    }

    /// Whether Vade is the same everywhere: on the head, on each Spark, and in the engine the
    /// head starts on them; else what is not.
    fn vade_summary(&self) -> String {
        use engine::State as Vade;
        let v = &self.vade;
        let named = |ip: &str| self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == ip)).map(|d| if d.name.is_empty() { d.address.clone() } else { d.name.clone() }).unwrap_or_else(|| ip.to_string());
        let version = |vade: &str| vade.split_whitespace().nth(1).unwrap_or("an older Vade").to_string();
        // A model counts as running where Vade says so, or where it holds a Spark's graphics card
        // (an older Vade's run that a newer one cannot read still does).
        let running = self.ran.running() || v.nodes.iter().any(|n| n.busy > 0);
        let newest = v.latest.as_ref().map(|l| l.version.clone()).or_else(|| v.stage.as_ref().map(|st| st.version.clone())).unwrap_or_default();
        let n = v.nodes.len();
        let mut lines = vec![];
        // The devices still behind, by the Vade they have.
        let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (ip, vade) in v.behind() {
            by.entry(version(&vade)).or_default().push(named(&ip));
        }
        for (old, names) in &by {
            let who = if names.len() == n && n > 1 { format!("All {n} Sparks") } else { names.join(", ") };
            lines.push(format!("{who}: still {old} → {}", if running { "stop the model, then Update Vade" } else { "Update Vade" }));
        }
        let unasked: Vec<String> = v.nodes.iter().filter(|n| matches!(n.state, Vade::Failed(_)) && !v.behind().iter().any(|(a, _)| *a == n.device.address)).map(|n| n.device.name.clone()).collect();
        if !unasked.is_empty() {
            lines.push(format!("{}: no answer → is it on?", unasked.join(", ")));
        }
        match (&v.stage_state, &v.stage) {
            (Some(Vade::Failed(why)), _) => lines.push(format!("Engine on the Sparks: {why}")),
            (_, Some(st)) if st.behind() => lines.push(format!(
                "Engine on the Sparks: still {} → {}Install engine",
                self.vade_version_of(&st.engine),
                if running { "stop the model, then " } else if !by.is_empty() { "after that, " } else { "" }
            )),
            _ => {}
        }
        if !lines.is_empty() {
            return format!("Vade {newest} is not everywhere yet.\n{}", lines.join("\n"));
        }
        let head = v.head.as_ref().filter(|_| !v.head_is_spark()).map(|h| format!("{}, ", if h.name.is_empty() { &h.address } else { &h.name })).unwrap_or_default();
        let engine = if v.stage.is_some() { " and their engine" } else { "" };
        format!("✓ Vade {newest} everywhere: {head}{n} Spark{}{engine}.", if n == 1 { "" } else { "s" })
    }

    /// A Vade build by its commit, as a version where a device of the rack names it (`0.2.9`).
    fn vade_version_of(&self, sha: &str) -> String {
        let short: String = sha.chars().take(7).collect();
        let v = &self.vade;
        std::iter::once(v.head_vade.as_str())
            .chain(v.nodes.iter().map(|n| n.vade.as_str()))
            .chain(v.stage.iter().filter(|st| st.cli.starts_with(&short)).map(|st| st.version.as_str()))
            .find_map(|x| if x.contains(&format!("({short})")) { x.split_whitespace().nth(1).map(str::to_string) } else if !x.contains(' ') && !x.is_empty() { Some(x.to_string()) } else { None })
            .unwrap_or(short)
    }

    /// Sparks that need a restart after their updates and can be restarted from here: their helper
    /// is there and no model runs on them.
    fn restartable(&self) -> Vec<String> {
        let serving = self.serving_sparks();
        self.rack
            .as_ref()
            .map(|r| r.device.iter().filter(|d| d.kind == "spark" && !d.this && self.helpers.contains(&d.address) && !serving.contains(&d.address) && !self.marks.get(&d.address).is_some_and(|(_, until)| Instant::now() < *until) && self.waits.get(&d.address).is_some_and(|w| w.iter().any(|x| x == "needs a restart"))).map(|d| d.address.clone()).collect())
            .unwrap_or_default()
    }

    /// Restarts Sparks that need it (second click), each through its helper, all at once.
    fn restart_sparks(&mut self, ip: String) {
        if self.power_waits() {
            return;
        }
        let key = format!("restart {ip}");
        if self.armed.as_deref() != Some(key.as_str()) {
            self.armed = Some(key);
            return;
        }
        self.armed = None;
        let targets: Vec<rack::Device> = self.rack.as_ref().map(|r| r.device.iter().filter(|d| (ip.is_empty() || d.address == ip) && self.restartable().contains(&d.address)).cloned().collect()).unwrap_or_default();
        for d in &targets {
            let shared = care::look(d);
            care::act(&shared, d, "restart", &["reboot"]);
            self.restarts.push((d.address.clone(), shared));
            self.marks.insert(d.address.clone(), ("restarting…".to_string(), Instant::now() + Duration::from_secs(600)));
            // It no longer waits for one; the next look says what waits after it is back.
            if let Some(w) = &self.waiting {
                if let Some(list) = w.lock().unwrap().waits.get_mut(&d.address) {
                    list.retain(|x| x != "needs a restart");
                }
            }
        }
        self.waits = self.waiting.as_ref().map(|w| w.lock().unwrap().waits.clone()).unwrap_or_default();
        self.passing(match targets.len() {
            0 => Some("Nothing to restart from here: a model runs on these Sparks, or their helper is missing.".into()),
            n => Some(format!("Restarting {n} Spark{}. They are back in a minute or two.", if n == 1 { "" } else { "s" })),
        });
    }

    fn installable(&self) -> Vec<String> {
        self.rack.as_ref().map(|r| r.device.iter().filter(|d| d.kind == "spark" && !d.user.is_empty() && self.helpers.contains(&d.address) && self.waits.get(&d.address).is_some_and(|w| w.iter().any(|x| x.contains("system update")))).map(|d| d.address.clone()).collect()).unwrap_or_default()
    }

    /// Installs the waiting system updates on one Spark (its address), or on all of them (empty):
    /// the first click arms, the second installs. Not on Sparks a running model uses.
    fn update_devices(&mut self, ip: String) -> Task<Msg> {
        let key = format!("update {ip}");
        if self.armed.as_deref() != Some(key.as_str()) {
            self.armed = Some(key);
            return Task::none();
        }
        self.armed = None;
        if self.upgrade.is_some() {
            self.passing(Some("Vade is being updated: install the system updates when it is done.".into()));
            return Task::none();
        }
        let targets: Vec<rack::Device> = self.rack.as_ref().map(|r| r.device.iter().filter(|d| (ip.is_empty() || d.address == ip) && self.installable().contains(&d.address)).cloned().collect()).unwrap_or_default();
        // A model that runs keeps its Sparks: updating under it can change the driver it uses.
        let serving = self.serving_sparks();
        let (busy, free): (Vec<rack::Device>, Vec<rack::Device>) = targets.into_iter().partition(|d| serving.contains(&d.address));
        for d in &free {
            let shared = care::look(d);
            care::act(&shared, d, "updates", &["upgrade"]);
            let packages = self.lists.get(&d.address).map(|l| l.len() as u32).unwrap_or(0);
            let now = Instant::now();
            self.installs.insert(d.address.clone(), Install { device: d.clone(), care: shared, packages, started: now, read_at: now, seen_running: false, ended: None });
        }
        self.passing(match (free.len(), busy.len()) {
            (_, 0) => None,
            (0, _) => Some("A model runs on these Sparks: stop it first, then update them.".into()),
            (n, m) => Some(format!("Updating {n} Spark{}; stop the model first to update the other {m}.", if n == 1 { "" } else { "s" })),
        });
        Task::none()
    }

    /// Follows the system updates installing on Sparks: their log is read again every few
    /// seconds until the helper's run has ended; then what waits there is looked at anew.
    fn follow_installs(&mut self) {
        let mut ended_one = false;
        for i in self.installs.values_mut().filter(|i| i.ended.is_none()) {
            let mut c = i.care.lock().unwrap();
            if c.updating() {
                i.seen_running = true;
            }
            if c.doing.is_some() || c.looking {
                continue;
            }
            // The helper refused (sudo, not there, the Spark not reached).
            if c.out.last().is_some_and(|l| l == "it did not work") {
                i.ended = Some((false, Instant::now()));
                continue;
            }
            let exit = c.log.iter().rev().find_map(|l| l.strip_prefix("exit=")).map(|e| e.trim() == "0");
            if let (false, Some(ok)) = (c.updating(), exit) {
                if i.seen_running || i.started.elapsed() > Duration::from_secs(30) {
                    i.ended = Some((ok, Instant::now()));
                    ended_one = true;
                    continue;
                }
            }
            if i.read_at.elapsed() > Duration::from_secs(3) {
                i.read_at = Instant::now();
                c.looking = true;
                drop(c);
                care::again(&i.care, &i.device);
            }
        }
        if ended_one {
            // What waited there is gone; the look that follows says what waits now (a restart).
            if let Some(w) = &self.waiting {
                let mut seen = w.lock().unwrap();
                for (ip, _) in self.installs.iter().filter(|(_, i)| i.ended.is_some_and(|(ok, t)| ok && t.elapsed() < Duration::from_secs(2))) {
                    seen.waits.remove(ip);
                    seen.lists.remove(ip);
                }
            }
            updates::look_devices_now();
        }
        // What it said stays a moment after it ended: a minute when it went well (the device's
        // line then says what waits now), ten when not (to read its log).
        self.installs.retain(|_, i| i.ended.is_none_or(|(ok, t)| t.elapsed() < Duration::from_secs(if ok { 60 } else { 600 })));
        // A passing note (an update or restart begun) goes by itself.
        if let Some((t, said)) = &self.note_until {
            if Instant::now() > *t {
                // Only the note it was set for: another one put in its place stays.
                if self.note.as_ref() == Some(said) {
                    self.note = None;
                }
                self.note_until = None;
            }
        }
    }

    /// A device that restarts is "restarting…" until it goes away and comes back, not for a set
    /// time: a Spark by its readings (asked every four seconds) or the presence look, any other
    /// device by the presence look (every three). One that powers off is "powering off…" until it
    /// is gone, then it says it does not answer. Then what waits there is looked at at once.
    fn follow_restarts(&mut self) {
        let now = Instant::now();
        let marked: Vec<(String, String)> = self.marks.iter().filter(|(_, (word, until))| (word == "restarting…" || word == "powering off…") && now < *until).map(|(ip, (word, _))| (ip.clone(), word.clone())).collect();
        let mut back = false;
        for (ip, word) in marked {
            let spark = self.is_spark(&ip);
            let away = self.there.get(&ip) == Some(&false) || (spark && !self.lived.contains_key(&ip));
            let here = if spark { self.lived.contains_key(&ip) } else { self.there.get(&ip) == Some(&true) };
            if word == "powering off…" {
                if away {
                    self.marks.remove(&ip);
                }
            } else if away {
                self.gone.insert(ip);
            } else if here && self.gone.remove(&ip) {
                self.marks.remove(&ip);
                back = true;
                self.read_page_again(&ip);
            }
        }
        self.gone.retain(|ip| self.marks.get(ip).is_some_and(|(_, until)| now < *until));
        if back {
            updates::look_devices_now();
        }
    }

    /// Which devices are there, as the presence look found it. A device that comes back after
    /// being away (switched on, restarted, the head unlocked) gets the rack asked again: Vade on it,
    /// the head's reach, the cables and the switch, what runs and what waits to be updated. While a
    /// device that did not answer when the rack was asked is there again, it is asked once more:
    /// soon after it came back (its SSH starts a little after its network), else every 20 seconds.
    fn follow_presence(&mut self) {
        let Some(p) = &self.present else { return };
        let fresh = p.lock().unwrap().clone();
        let now = Instant::now();
        let mut returned = vec![];
        for (ip, yes) in &fresh {
            if *yes && self.there.get(ip) == Some(&false) {
                self.came_back.insert(ip.clone(), now);
                returned.push(ip.clone());
            } else if !*yes {
                self.came_back.remove(ip);
            }
        }
        self.there = fresh;
        for ip in returned {
            self.read_page_again(&ip);
        }
        // Coming back ends once it has answered again, three minutes at most.
        let answered: Vec<String> = self.came_back.keys().filter(|ip| self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == **ip)).is_some_and(|d| self.answered(d))).cloned().collect();
        for ip in answered {
            self.came_back.remove(&ip);
        }
        self.came_back.retain(|_, t| t.elapsed() < Duration::from_secs(180));
        let head_answered = self.head().is_some_and(|h| self.answered(&h));
        if self.unlocked.is_some_and(|t| t.elapsed() > Duration::from_secs(300) || head_answered) {
            self.unlocked = None;
        }
        if self.scene == Scene::Engine || !self.engine_settled() {
            return;
        }
        // Asked again: only what failed for not answering, never an install that failed (its words stay).
        let stale: Vec<String> = self.unanswered().into_iter().filter(|ip| self.there.get(ip) == Some(&true)).collect();
        if stale.is_empty() {
            return;
        }
        let soon = stale.iter().any(|ip| self.came_back.contains_key(ip)) || self.unlocked.is_some();
        // Reach that failed counts only soon after a device came back: a head that has no key there
        // yet is a step of the setup, not something to ask again and again.
        let failed = stale.iter().any(|ip| self.failed_for_silence(ip));
        // Ten seconds apart at least: a head whose firewall counts new SSH connections must not refuse the app.
        if (soon || failed) && self.rechecked.elapsed() > Duration::from_secs(if soon { 10 } else { 20 }) {
            self.rechecked = now;
            let names: Vec<String> = stale.iter().map(|ip| self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == *ip)).map_or(ip.clone(), |d| if d.name.is_empty() { ip.clone() } else { d.name.clone() })).collect();
            let why: Vec<String> = stale.iter().filter_map(|ip| self.vade.nodes.iter().find(|n| n.device.address == *ip)).map(|n| format!("{}: {:?} / {:?}", n.device.name, n.state, n.access)).collect();
            note::note(&format!("the rack is asked again ({}) for {}{}", if soon { "came back" } else { "did not answer" }, names.join(", "), if why.is_empty() { String::new() } else { format!(" · {}", why.join(" · ")) }));
            self.ask_rack_again();
        }
    }

    /// The device whose page is open came back: what its page shows is read again (the helper, its
    /// folders), not kept from when it was away.
    fn read_page_again(&mut self, ip: &str) {
        if self.scene != Scene::Device || self.device != ip {
            return;
        }
        if let (Some(care), Some(d)) = (&self.care, self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == ip))) {
            care::again(care, d);
        }
    }

    /// The devices whose look failed because they did not answer, or that the head did not reach.
    fn unanswered(&self) -> Vec<String> {
        let mut out: Vec<String> = self.vade.nodes.iter().filter(|n| silent(&n.state) || matches!(n.access, engine::Access::No(_) | engine::Access::Off)).map(|n| n.device.address.clone()).collect();
        if let (Some(h), Some(s)) = (&self.vade.head, &self.vade.head_state)
            && silent(s)
        {
            out.push(h.address.clone());
        }
        out
    }

    fn failed_for_silence(&self, ip: &str) -> bool {
        self.vade.nodes.iter().any(|n| n.device.address == ip && silent(&n.state)) || (self.vade.head.as_ref().is_some_and(|h| h.address == ip) && self.vade.head_state.as_ref().is_some_and(silent))
    }

    /// Whether the device has answered the last look at the rack (nothing is still asked, nothing failed for silence).
    fn answered(&self, d: &rack::Device) -> bool {
        use engine::{Access, State as Vade};
        if let Some(n) = self.vade.nodes.iter().find(|n| n.device.address == d.address) {
            return !matches!(n.state, Vade::Checking) && !silent(&n.state) && !matches!(n.access, Access::Checking | Access::No(_) | Access::Off);
        }
        if self.vade.head.as_ref().is_some_and(|h| h.address == d.address) {
            return self.vade.head_state.as_ref().is_some_and(|s| !matches!(s, Vade::Checking) && !silent(s));
        }
        // Nothing of Vade's to ask there (storage, the switch): being there is enough.
        self.there.get(&d.address) != Some(&false)
    }

    /// The device does not answer on the network (and is not the head waiting for its password).
    fn not_answering(&self, d: &rack::Device) -> bool {
        let head = self.rack.as_ref().is_some_and(|r| r.head == d.address);
        !d.this && self.there.get(&d.address) == Some(&false) && !(head && self.locked_door.is_some())
    }

    /// Offline as far as anything can tell: it does not answer here, or nothing answered at its
    /// address when it was looked at (from here or from the head). Switched off, or not on the network.
    fn offline(&self, d: &rack::Device) -> bool {
        self.not_answering(d) || self.vade.nodes.iter().any(|n| n.device.address == d.address && (n.access == engine::Access::Off || matches!(&n.state, engine::State::Failed(why) if prep::no_answer(why))))
    }

    /// Away from home with the head off: what is behind the head cannot be asked at all. Not "off",
    /// but not "ready" either.
    fn out_of_reach(&self, d: &rack::Device) -> bool {
        !d.this && self.present.is_some() && !self.there.contains_key(&d.address) && self.head().is_some_and(|h| h.address != d.address && self.not_answering(&h))
    }

    /// The devices that are back on the network but have not answered the rack's look again yet.
    fn coming_back(&self) -> Vec<String> {
        let head = self.rack.as_ref().map(|r| r.head.clone()).unwrap_or_default();
        self.rack
            .as_ref()
            .map(|r| r.device.iter().filter(|d| (self.came_back.contains_key(&d.address) || (d.address == head && self.unlocked.is_some())) && !self.answered(d)).map(|d| if d.name.is_empty() { d.address.clone() } else { d.name.clone() }).collect())
            .unwrap_or_default()
    }

    /// Everything the app knows about the rack's devices is asked anew, the way the first look
    /// asked it, without leaving the view: Vade, the head's reach, the cables, the switch's jacks
    /// and what waits to be updated. What runs is asked again once Vade has answered.
    fn ask_rack_again(&mut self) {
        // An update of Vade looks at the rack itself, when it needs to.
        if self.upgrade.is_some() {
            return;
        }
        let Some(rack) = &self.rack else { return };
        let shared = engine::check(rack);
        // Quietly, where the rack was known: what is shown (the model that runs, each Spark's
        // state) stays until the new answers are in, then the new look takes over (see Tick).
        // Before, everything was forgotten at once, and a running model seemed gone for seconds.
        if self.engine_settled() {
            self.rechecking = Some(shared);
        } else {
            self.vade = shared.lock().unwrap().clone();
            self.engine = Some(shared);
            if !self.ran.busy() {
                self.run = None;
            }
        }
        if self.wired.doing.is_none() {
            self.wires = Some(cables::look(self.sparks()));
        }
        self.plan_at = None;
        self.read_switch();
        updates::look_devices_now();
    }

    /// The switch's jacks for the map, asked every 20 seconds at most while the rack page shows
    /// (a cable plugged in or out, a new device on a jack). It reads only.
    /// The switch, read again: a MikroTik the app has a way into is asked itself; any other (or
    /// none declared) is heard from the devices plugged into it, a little less often.
    fn read_switch(&mut self) {
        let heard = self.plan.lock().unwrap().as_ref().is_none_or(|s| s.heard);
        if self.plan_at.is_some_and(|t| t.elapsed() < Duration::from_secs(if heard { 60 } else { 20 })) {
            return;
        }
        let Some(rack) = &self.rack else { return };
        let asked = rack.device.iter().find(|d| d.kind == "switch" && (!d.own.is_empty() || !d.user.is_empty() || !d.ssh.is_empty())).cloned();
        // Only devices that answer are asked: one that is off would only make the others wait.
        let listeners: Vec<rack::Device> = rack.device.iter().filter(|d| d.kind != "switch" && !self.not_answering(d) && !self.out_of_reach(d)).cloned().collect();
        let head = self.head();
        self.plan_at = Some(Instant::now());
        let out = self.plan.clone();
        std::thread::spawn(move || {
            let read = match (&asked, &head) {
                (Some(sw), Some(head)) => switch::read(head, sw).ok(),
                _ => None,
            };
            if let Some(sw) = read.or_else(|| switch::heard(&listeners)) {
                *out.lock().unwrap() = Some(sw);
            }
        });
    }

    /// The background drawn for the window as it is: its size in the app's units, at the screen's
    /// own pixels (the desktop's scale times the app's size).
    fn fit(&mut self) {
        self.field.resize(self.size.width, self.size.height, self.scale * self.zoom);
        self.zones();
    }

    fn is_spark(&self, ip: &str) -> bool {
        self.rack.as_ref().is_some_and(|r| r.device.iter().any(|d| d.address == ip && d.kind == "spark"))
    }

    /// The device that runs the rack.
    fn head(&self) -> Option<rack::Device> {
        self.vade.head.clone().or_else(|| self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == r.head).cloned()))
    }

    fn device(&mut self, ip: String) {
        let Some(d) = self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == ip).cloned()) else { return };
        self.field.wordmark(false);
        self.scene = Scene::Device;
        self.device = ip;
        self.store = (d.ssh.clone(), d.models.clone());
        self.note = None;
        self.sudo.clear();
        self.armed = None;
        self.cared = care::Care::default();
        self.upgrade_seen = false;
        *self.powering.lock().unwrap() = (None, None);
        self.powered_said = None;
        // How it can be restarted or powered off is looked at anew (it may have been allowed since).
        if d.kind != "spark" && !d.this && (!d.user.is_empty() || !d.own.is_empty()) {
            let (out, dev) = (self.powering.clone(), d.clone());
            std::thread::spawn(move || {
                let way = power::look(&dev, false);
                power::remember(&dev.address, way.as_ref());
                out.lock().unwrap().1 = Some((dev.address.clone(), way.is_some()));
            });
        }
        self.weights = None;
        self.weighed = weights::Search::default();
        self.care = (d.kind == "spark" && !d.user.is_empty()).then(|| care::look(&d));
        self.disk = (d.kind == "spark" && (!d.user.is_empty() || d.this)).then(|| disk::look(&d));
        self.disked = disk::Disk::default();
        // Every device's way in is looked at once (it reads only), so its frame can say how the app gets in.
        if self.prep.is_none() {
            self.prep = self.rack.as_ref().map(|r| prep::check(&r.device, &self.user));
        }
        self.net = Arc::new(Mutex::new(None));
        if d.kind == "switch" {
            // Asked itself where the app has a way in (MikroTik); otherwise, or when that fails, as
            // the devices plugged into it hear it.
            let (out, sw, head) = (self.net.clone(), d.clone(), self.head());
            let asked = !d.ssh.is_empty() || !d.own.is_empty() || !d.user.is_empty();
            let listeners: Vec<rack::Device> = self.rack.as_ref().map(|r| r.device.iter().filter(|x| x.kind != "switch" && !self.not_answering(x) && !self.out_of_reach(x)).cloned().collect()).unwrap_or_default();
            std::thread::spawn(move || {
                let read = match (asked, &head) {
                    (true, Some(head)) => switch::read(head, &sw),
                    _ => Err(String::new()),
                };
                let said = read.or_else(|e| {
                    switch::heard(&listeners).ok_or_else(|| {
                        let quiet = "It says nothing about its ports to the devices on it: an unmanaged switch, or one that does not announce itself (LLDP). It is drawn plainly, a jack for every device.";
                        if e.is_empty() { quiet.to_string() } else { format!("{e} {quiet}") }
                    })
                });
                *out.lock().unwrap() = Some(said);
            });
        }
        self.looked = Arc::new(Mutex::new(None));
        // A fresh look, where the app can log in: it reads only.
        if !d.this && d.kind != "switch" && !d.user.is_empty() {
            let out = self.looked.clone();
            std::thread::spawn(move || *out.lock().unwrap() = Some(prep::look(&d.address, &d.user)));
        } else if d.kind == "switch" && (!d.own.is_empty() || !d.user.is_empty()) {
            // A switch is asked only whether its own web page is on (its facts are shown otherwise).
            let out = self.looked.clone();
            std::thread::spawn(move || *out.lock().unwrap() = Some(Ok(prep::switch_web(&d))));
        }
        self.zones();
        self.stir();
    }

    /// Starts asking Vade what runs and which models are where.
    fn begin_run(&mut self) {
        if !self.reach_from_vade() {
            return;
        }
        self.note = None;
        self.armed = None;
        // What runs stays shown while it is asked anew (after a start, Vade is looked at again).
        let kept = self.ran.status.clone().map(|s| (s, self.ran.setup.clone()));
        self.run = self.ctx().map(|c| run::check(&c, kept.clone()));
        self.ran = run::View { checking: true, status: kept.as_ref().map(|k| k.0.clone()), setup: kept.map(|k| k.1).unwrap_or_default(), ..run::View::default() };
        self.count = self.counts().into_iter().max().unwrap_or(0);
    }

    /// The Sparks the head reaches, and how it names each (from the look at Vade). False without a head.
    fn reach_from_vade(&mut self) -> bool {
        let Some(head) = self.vade.head.clone() else { return false };
        // Each Spark as the head types it after ssh; the head itself, if a Spark, by its own address.
        self.reach = self
            .vade
            .nodes
            .iter()
            .filter_map(|n| match &n.access {
                engine::Access::Yes(name) => Some(run::Reach { device: n.device.clone(), name: name.clone() }),
                // A Spark the app itself runs on has no login of its own in the rack file: Vade knows it as localhost.
                _ if n.device.address == head.address && (n.device.this || n.device.user.is_empty()) => Some(run::Reach { device: n.device.clone(), name: "localhost".into() }),
                _ if n.device.address == head.address => Some(run::Reach { device: n.device.clone(), name: format!("{}@{}", n.device.user, n.device.address) }),
                _ => None,
            })
            .collect();
        true
    }

    fn declare(&mut self) {
        self.scene = Scene::Declare;
        self.note = None;
        self.roles = self.chosen().iter().map(|f| (f.ip.clone(), if f.kind == Kind::Other { Kind::Computer } else { f.kind })).collect();
        // A Spark runs the rack unless the owner says otherwise: it is what Vade is built for.
        // A computer that already drives the Sparks with Vade keeps doing so.
        let drives = *self.drives.get_or_insert_with(|| rack::this_can_run() && rack::vade_runs_from_here());
        let here = self.chosen().iter().find(|f| f.this && drives).map(|f| f.ip.clone());
        let first = here.or_else(|| self.chosen().iter().find(|f| f.kind == Kind::Spark).map(|f| f.ip.clone()));
        if !self.chosen().iter().any(|f| f.ip == self.head) {
            self.head = first.unwrap_or_default();
        }
        self.tailscale_here = rack::tailscale_here();
        self.zones();
    }

    /// The shown devices, in the order of the cards.
    fn listed(&self) -> Vec<&Found> {
        let mut list: Vec<&Found> = self.seen.found.iter().filter(|f| self.others || f.kind != Kind::Other).collect();
        list.sort_by_key(|f| (f.kind, f.ip.split('.').filter_map(|p| p.parse::<u32>().ok()).fold(0, |a, p| a * 256 + p)));
        list
    }

    /// Vade on the Spark in the frame: its saved prompts trimmed to Vade's limit, or all cleared.
    /// Its look is taken again when Vade has ended; until then the frame says "looking…".
    fn cache_here(&mut self, all: bool) {
        if let Some(d) = self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == self.device && d.kind == "spark" && !d.user.is_empty())).cloned() {
            self.looked = Arc::new(Mutex::new(None));
            let out = self.looked.clone();
            std::thread::spawn(move || *out.lock().unwrap() = Some(prep::cache(&d.address, &d.user, all)));
            // The saved prompts button counts them again soon.
            self.saved_asked = Instant::now().checked_sub(Duration::from_secs(45)).unwrap_or_else(Instant::now);
        }
    }

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Tick => {
                // A device page that did not open says why, for a while.
                let why = self.web_said.lock().unwrap().take();
                if let Some(why) = why {
                    self.passing(Some(why));
                }
                // Chat opened: the cursor goes into the line to type in, once it can take words.
                if self.chat_focus && self.scene == Scene::Chat && matches!(&*self.line.lock().unwrap(), Some(Ok(_))) {
                    self.chat_focus = false;
                    return text_input::focus(text_input::Id::new(CHAT_INPUT));
                }
                if self.chat_focus && self.scene != Scene::Chat {
                    self.chat_focus = false;
                }
                self.follow_installs();
                self.follow_switch();
                // The footer mark, as the bar's: a turn in 8 seconds while a model serves, in 2 while it writes.
                match self.ran.status.as_ref().filter(|s| s.ready) {
                    Some(s) => {
                        let writing = s.active > 0 || self.talked.busy || !s.streams.is_empty();
                        let dt = self.mark_at.elapsed().as_secs_f32().min(0.2);
                        self.mark_phase = (self.mark_phase + dt * if writing { 180.0 } else { 45.0 }) % 360.0;
                    }
                    None => self.mark_phase = 0.0,
                }
                self.mark_at = Instant::now();
                // The updates list belongs to the view it was opened on; remote access to the rack page.
                if self.updates_open && self.scene != self.updates_scene {
                    self.updates_open = false;
                }

                // A button that waits for its second click goes back by itself after a while.
                if self.armed != self.armed_seen {
                    self.armed_seen = self.armed.clone();
                    self.armed_at = Instant::now();
                } else if self.armed.is_some() && self.armed_at.elapsed() > Duration::from_secs(25) {
                    self.armed = None;
                }
                // The desktop's theme is followed as it changes, when that is wanted.
                if self.theme_at.elapsed() > Duration::from_secs(2) {
                    self.theme_at = Instant::now();
                    let want = if self.follow_theme { field::desktop_theme().unwrap_or(field::NEBULA) } else { field::NEBULA };
                    let was = self.field.sliding();
                    self.field.set_palette(want);
                    // The colours begin to change: the picture as it was fades out over the new one.
                    if self.field.sliding() < was {
                        self.fading = Some(self.picture.clone());
                    }
                }
                if self.fading.is_some() && self.field.sliding() >= 1.0 {
                    self.fading = None;
                }
                if bar::asked_to_quit() {
                    bar::clear();
                    return iced::exit();
                }
                // Uninstall: once every device has had its turn and none is left over, this computer.
                if let Some(u) = &self.uninstall {
                    self.uninstalled = u.lock().unwrap().clone();
                    if self.uninstalled.done && self.uninstalled.left.is_empty() {
                        return self.uninstall_here();
                    }
                }
                // What runs is asked again every few seconds: it can change from somewhere else.
                // While a model serves, its counters are read every second (the live readout).
                if self.ran.status.as_ref().is_some_and(|s| s.ready) && self.counted.elapsed() > Duration::from_secs(1) {
                    self.counted = Instant::now();
                    if let (Some(run), Some(c)) = (&self.run, self.ctx()) {
                        run::counters(run, &c);
                    }
                }
                // The head's door is kept this app's own (one from an older Orbit is put up anew).
                if self.rack.is_some() && self.door_checked.elapsed() > Duration::from_secs(60) {
                    self.door_checked = Instant::now();
                    // The rack's model at this computer's own address (a computer that is not the head).
                    localhost::keep_up(self.rack.as_ref());
                    if let Some(head) = self.head() {
                        remote::keep_current(&head);
                    }
                }
                // The Sparks' saved prompts, as the head's Vade (0.4.2 on) counts them, once a minute.
                if self.rack.is_some() && self.saved_asked.elapsed() > Duration::from_secs(60) {
                    self.saved_asked = Instant::now();
                    if let Some(head) = self.vade.head.clone().filter(|_| engine::at_least(&self.vade.head_vade, [0, 4, 2])) {
                        prompts::ask(&self.saved, &head, &self.reach);
                    }
                }
                if self.rack.is_some() && !self.ran.checking && self.pulsed.elapsed() > Duration::from_secs(4) {
                    self.pulsed = Instant::now();
                    if let (Some(run), Some(c)) = (&self.run, self.ctx()) {
                        run::pulse(run, &c);
                    }
                }
                // The bar and the Agents panel are told what the rack does, every two seconds.
                if self.rack.is_some() && self.told.elapsed() > Duration::from_secs(2) {
                    self.told = Instant::now();
                    let facts = self.facts();
                    bar::publish(&facts, &mut self.told_last);
                }
                // An update asks the open Orbit to close before it installs the new one.
                // Looked for before a wish is taken, so it also counts once a rack is loaded.
                if self.wishes.as_ref().is_some_and(|w| w.lock().unwrap().iter().any(|x| x == "quit")) {
                    bar::clear();
                    return iced::exit();
                }
                // A later start of the app (the bar's click) asked for a view: shown here, in front.
                // Taken up once the rack is loaded (a wish from the start waits for that).
                let wish = self.wishes.as_ref().filter(|_| self.rack.is_some()).and_then(|w| w.lock().unwrap().pop());
                // The bar restarted or powered off a device: it says so here too, without coming to the front.
                let wish = match wish.as_deref().and_then(|w| w.strip_prefix("mark ")).and_then(|w| w.split_once(' ')) {
                    Some((ip, what)) => {
                        let (word, secs) = if what == "off" { ("powering off…", 45) } else { ("restarting…", if self.is_spark(ip) { 600 } else { 150 }) };
                        self.marks.insert(ip.to_string(), (word.to_string(), Instant::now() + Duration::from_secs(secs)));
                        None
                    }
                    None => wish,
                };
                if let Some(wish) = wish {
                    if self.rack.is_some() {
                        let to = match wish.as_str() {
                            "open models" => Some(Scene::Run),
                            "open chat" => Some(Scene::Chat),
                            // `history`: the page's old name, which the bar and older scripts still use.
                            "open usage" | "open history" => Some(Scene::History),
                            "open rack" => Some(Scene::Home),
                            "open setup" => Some(Scene::Prepare),
                            "open uninstall" => Some(Scene::Uninstall),
                            _ => None,
                        };
                        // A device's own frame, by its address.
                        if let Some(ip) = wish.strip_prefix("open device ") {
                            if self.rack.as_ref().is_some_and(|r| r.device.iter().any(|d| d.address == ip)) {
                                self.device(ip.to_string());
                            }
                        }
                        if let Some(to) = to {
                            let _ = self.update(Msg::Go(to));
                        }
                    }
                    if let Some(id) = self.window {
                        return window::gain_focus(id);
                    }
                }
                // A rack declared before: the app opens on it.
                if !std::mem::replace(&mut self.booted, true) && self.scene == Scene::Welcome && !std::env::args().any(|a| ["--welcome", "--find", "--prepare", "--engine", "--run"].contains(&a.as_str())) {
                    if let Some(rack) = rack::load() {
                        self.rack = Some(rack);
                        self.home();
                    }
                }
                // What runs is asked as soon as Vade on the rack has been looked at, also when a Spark is missing.
                if matches!(self.scene, Scene::Home | Scene::Run | Scene::Chat | Scene::History) && self.run.is_none() && self.engine_settled() {
                    self.begin_run();
                }
                // On Chat the way to the engine is opened when there is one to talk to, tried again
                // every few seconds while it fails, and opened anew once when an answer did not come.
                if self.scene == Scene::Chat && self.can_talk() && !self.talked.busy {
                    let state = self.line.lock().unwrap().as_ref().map(|r| r.is_ok());
                    let dead = state == Some(true) && !self.relined && self.talked.error.as_deref().is_some_and(|e| e.starts_with("The engine did not answer"));
                    if (state.is_none() || state == Some(false) || dead) && self.line_tried.elapsed() > Duration::from_secs(5) {
                        self.relined |= dead;
                        self.open_line();
                    }
                    // The way was opened anew and works: what went wrong before is over, and no
                    // longer said under the chat (an answer that broke off says so in itself).
                    if state == Some(true) && !self.line_was_ok {
                        let mut t = self.talk.lock().unwrap();
                        if !t.busy && t.error.as_deref().is_some_and(|e| e.starts_with("The engine did not answer")) {
                            t.error = None;
                        }
                    }
                    if self.line_was_ok && state != Some(true) {
                        let why = match &*self.line.lock().unwrap() {
                            Some(Err(e)) => e.clone(),
                            _ => "opened anew".to_string(),
                        };
                        note::note(&format!("the way to the engine is lost: {why}"));
                    } else if !self.line_was_ok && state == Some(true) {
                        note::note("the way to the engine is open");
                    }
                    self.line_was_ok = state == Some(true);
                }
                // A model started or stopped, here or anywhere else (Vade by hand, another computer):
                // which models are where, and the head's setup, are read anew.
                let now_runs = self.ran.status.as_ref().filter(|s| !s.model.is_empty()).map(|s| (s.model.clone(), s.ready));
                if now_runs != self.runs_for && !self.ran.checking && !self.ran.busy() {
                    if self.runs_for.is_some() || now_runs.is_some() {
                        self.models_again();
                    }
                    self.runs_for = now_runs;
                }
                // A model started or stopped since: an error from the one before means nothing now.
                let serving = self.ran.status.as_ref().filter(|s| s.ready).map(|s| s.endpoint.clone());
                if serving != self.talk_for {
                    let mut t = self.talk.lock().unwrap();
                    if !t.busy {
                        t.error = None;
                    }
                    drop(t);
                    self.talk_for = serving;
                }
                if self.scene == Scene::Home && !self.history_asked && self.run.is_some() && !self.ran.checking && std::env::args().any(|a| a == "--history") {
                    self.history_asked = true;
                    self.history();
                }
                if self.scene == Scene::Home && self.run.is_some() && !self.ran.checking && !self.page_opened {
                    let args: Vec<String> = std::env::args().collect();
                    let page = args.iter().position(|a| a == "--page").and_then(|i| args.get(i + 1)).and_then(|p| match p.as_str() {
                        "models" => Some(Scene::Run),
                        "devices" => Some(Scene::Prepare),
                        "network" => Some(Scene::Network),
                        "cables" => Some(Scene::Cables),
                        "theme" => Some(Scene::Theme),
                        "vade" => Some(Scene::Engine),
                        "uninstall" => Some(Scene::Uninstall),
                        _ => None,
                    });
                    if let Some(page) = page {
                        self.page_opened = true;
                        return self.update(Msg::Go(page));
                    }
                }
                if self.scene == Scene::Home && self.wires.is_none() && self.run.is_some() && !self.ran.checking && std::env::args().any(|a| a == "--wires") {
                    self.cables();
                }
                // `--device ADDRESS`: opened by itself once the rack has been looked at (for pictures).
                if self.scene == Scene::Home && self.device.is_empty() && !self.ran.checking && self.run.is_some() {
                    if let Some(ip) = std::env::args().skip_while(|a| a != "--device").nth(1) {
                        self.device(ip);
                    }
                }
                // A frame that costs too much is drawn every second tick.
                self.skip = !self.skip && self.cost > 22.0;
                if self.skip {
                    return Task::none();
                }
                let dt = self.last.elapsed().as_secs_f32();
                self.last = Instant::now();
                if self.scene == Scene::Words && self.field.time() - self.changed < OUT + IN + 0.2 {
                    self.zones();
                }
                if let Some(scan) = &self.scan {
                    let s = scan.lock().unwrap();
                    let more = s.found.len() > self.seen.found.len();
                    self.seen = Scan { nets: s.nets.clone(), done: s.done, total: s.total, found: s.found.clone(), finished: s.finished, error: s.error.clone() };
                    drop(s);
                    if more {
                        self.last_found = Instant::now();
                        // What can only be part of a rack is ticked when it turns up.
                        for f in &self.seen.found {
                            // This computer belongs to the rack when it already drives the Sparks with Vade.
                            let head_here = f.this && *self.drives.get_or_insert_with(|| rack::this_can_run() && rack::vade_runs_from_here());
                            if self.offered.insert(f.ip.clone()) && (matches!(f.kind, Kind::Spark | Kind::Switch | Kind::Storage) || head_here) {
                                self.ticked.insert(f.ip.clone());
                            }
                        }
                    }
                    if self.seen.finished {
                        self.scan = None;
                        if std::mem::take(&mut self.auto_declare) {
                            self.declare();
                        }
                    }
                }
                if let Some(shared) = &self.prep {
                    // A device still being asked keeps what it said last time (no row empties and fills).
                    let fresh = shared.lock().unwrap().clone();
                    self.preps = fresh
                        .into_iter()
                        .map(|p| if p.state == State::Checking { self.preps.iter().find(|o| o.device.address == p.device.address && o.state != State::Checking).cloned().unwrap_or(p) } else { p })
                        .collect();
                    // A login that worked is remembered with the device (the password never is).
                    if let Some(rack) = &mut self.rack {
                        let mut changed = false;
                        let mut opened_changed = false;
                        for p in self.preps.iter().filter(|p| p.state == State::Ready && (!p.device.user.is_empty() || !p.device.own.is_empty())) {
                            let drawing = devices::drawing_of(p.fact("model").unwrap_or(""), p.fact("chassis").unwrap_or(""), p.fact("battery") == Some("1")).to_string();
                            if let Some(d) = rack.device.iter_mut().find(|d| d.address == p.device.address && (d.user != p.device.user || d.own != p.device.own || (!drawing.is_empty() && d.drawing != drawing))) {
                                if d.address == self.device && (d.user != p.device.user || d.own != p.device.own) {
                                    opened_changed = true;
                                }
                                (d.user, d.own) = (p.device.user.clone(), p.device.own.clone());
                                if !drawing.is_empty() {
                                    d.drawing = drawing;
                                }
                                changed = true;
                            }
                        }
                        // The head's Tailscale address, as it says it: the way to it from away (see rack::way).
                        let head_ts = self.preps.iter().find(|p| p.device.address == rack.head && p.state == State::Ready).and_then(|p| p.fact("tailscale")).map(str::to_string)
                            .or_else(|| rack.device.iter().any(|d| d.this && d.address == rack.head).then(rack::tailscale_here).flatten());
                        if let Some(ts) = head_ts.filter(|t| *t != rack.head_tailscale && !t.is_empty()) {
                            rack.head_tailscale = ts;
                            changed = true;
                        }
                        if changed {
                            if let Err(e) = rack::save(rack) {
                                self.note = Some(e);
                            }
                            // The device in the frame just got its way in: it is read anew.
                            if self.scene == Scene::Device && opened_changed {
                                let ip = self.device.clone();
                                self.device(ip);
                            }
                        }
                    }
                }
                if self.scene == Scene::Network && self.route_at.elapsed() > Duration::from_secs(5) {
                    if let Some(rack) = &self.rack {
                        net::look(&self.route, rack);
                    }
                    self.route_at = Instant::now();
                }
                // A quiet look at the rack is done: it takes over, and what runs is read again behind it.
                if let Some(next) = self.rechecking.as_ref().map(|s| s.lock().unwrap().clone()) {
                    use engine::{Access, State as Vade};
                    let done = next.head.is_some() && !next.nodes.is_empty() && next.granting.is_none() && !matches!(next.head_state, Some(Vade::Checking)) && !next.nodes.iter().any(|n| n.state == Vade::Checking || n.access == Access::Checking);
                    if done {
                        self.engine = self.rechecking.take();
                        self.vade = next;
                        self.reach_from_vade();
                        self.models_again();
                    }
                }
                if let Some(shared) = &self.engine {
                    self.vade = shared.lock().unwrap().clone();
                }
                if let Some(shared) = &self.run {
                    self.ran = shared.lock().unwrap().clone();
                }
                self.drive_upgrade();
                if self.run.is_some() {
                    // The bar glides to how far the running job really is.
                    let used: f32 = self.lived.values().map(|r| r.used).sum();
                    // The size of the model being loaded (Vade names it from the start on), else the chosen one.
                    let loading = self.ran.status.as_ref().and_then(|s| run::KNOWN.iter().find(|k| k.name() == s.model || k.up.contains(&s.model.as_str())));
                    let gb = loading.unwrap_or(&run::KNOWN[self.model]).gb;
                    let running = self.shown().filter(|j| j.ok.is_none()).cloned();
                    let target = match &running {
                        // A loading model: most of the way is the weights filling the Sparks' memory;
                        // the rest (the engine getting ready) is paced by the time it usually takes.
                        // A start that first copies weights: how far the copy is.
                        Some(j) if j.kind == "start" && run::copied(&j.lines).is_some_and(|p| p < 1.0) && !j.lines.iter().any(|l| l.contains("checked by Vade.")) => run::copied(&j.lines).map(|p| p * 0.6),
                        Some(j) if j.kind == "start" => {
                            let (base, since) = *self.load_base.get_or_insert((used, Instant::now()));
                            let filled = ((used - base) / gb.max(1.0)).clamp(0.0, 1.0);
                            if filled < 0.97 {
                                self.load_base = Some((base, Instant::now()));
                            }
                            let after = if filled >= 0.97 { since.elapsed().as_secs_f32() } else { 0.0 };
                            Some(0.80 * filled + 0.18 * (1.0 - (-after / 30.0).exp()))
                        }
                        Some(j) => run::progress(&j.lines, gb),
                        None => None,
                    };
                    // When it ends well the bar is full for a moment, then goes.
                    let ended_well = self.shown().is_some_and(|j| j.ok == Some(true) && matches!(j.kind.as_str(), "start" | "copy" | "pull" | "store-pull"));
                    match (target, running.is_some()) {
                        (Some(t), _) => self.progress += (t.max(self.progress) - self.progress) * 0.06,
                        (None, true) => {}
                        (None, false) if self.progress > 0.0 && ended_well && self.progress_done.is_none() => {
                            self.progress = 1.0;
                            self.progress_done = Some(Instant::now());
                        }
                        (None, false) if self.progress_done.is_some_and(|t| t.elapsed() < Duration::from_millis(1400)) => {}
                        (None, false) => {
                            self.progress = 0.0;
                            self.progress_done = None;
                            self.load_base = None;
                        }
                    }
                    if let Some(j) = self.ran.job.as_ref().filter(|j| j.kind == "plan" && j.ok == Some(true)) {
                        self.planned = j.lines.first().map(|cmd| (cmd.clone(), run::planned_model(&j.lines)));
                        if std::mem::take(&mut self.want_start) && self.planned.as_ref().is_some_and(|(_, names)| *names == run::KNOWN[self.model].name()) {
                            self.armed = Some("start".into());
                        }
                    }
                }
                if self.scene == Scene::Engine && std::env::args().any(|a| a == "--run") && self.run.is_none() && self.engine_ready() {
                    self.run();
                }
                // `--plan` / `--cables`: asked once by itself, for pictures.
                if self.scene == Scene::Run && !self.ran.checking && self.ran.job.is_none() && self.run.is_some() {
                    if std::env::args().any(|a| a == "--plan") {
                        return self.update(Msg::Plan);
                    } else if std::env::args().any(|a| a == "--cables") {
                        return self.update(Msg::Cables);
                    }
                }
                self.talked = self.talk.lock().unwrap().clone();
                if let Some(wires) = &self.wires {
                    let fresh = wires.lock().unwrap().clone();
                    // Looked at again: what was read stays until the new answer is in (no jumping).
                    if !(fresh.looking && !self.wired.links.is_empty()) {
                        self.wired = fresh;
                    }
                }
                // The cables' live counters: only while the Cables view is open.
                if self.scene != Scene::Cables && self.cable_live.is_some() {
                    self.cable_live_alive.store(false, std::sync::atomic::Ordering::Relaxed);
                    self.cable_live = None;
                }
                if let Some(l) = &self.cable_live {
                    self.cable_now = l.lock().unwrap().clone();
                }
                if let Some(dk) = &self.disk {
                    let fresh = dk.lock().unwrap().clone();
                    // A model deleted from a Spark: which models are where is read anew (the Models page).
                    let removed = fresh.said != self.disked.said && fresh.said.as_deref().is_some_and(|s| s.ends_with(" is removed."));
                    self.disked = fresh;
                    if removed {
                        self.models_again();
                    }
                }
                // The wall's watts, asked again every ten seconds while History is open.
                let every = if self.kept.meter.as_ref().is_some_and(|m| m.watts.is_none()) { 2 } else { 10 };
                if self.scene == Scene::History && self.kept.meter.is_some() && self.kept.doing.is_none() && self.meter_at.elapsed() > Duration::from_secs(every) {
                    if let (Some(keep), Some(head)) = (&self.keep, self.head()) {
                        meter::now(keep, &head);
                    }
                    self.meter_at = Instant::now();
                }
                if let Some(keep) = &self.keep {
                    let fresh = keep.lock().unwrap().clone();
                    // Asked again: what was read stays on the page until the new answer is in (no jumping).
                    if fresh.looking && fresh.lines.is_empty() && fresh.days.is_empty() && (!self.kept.lines.is_empty() || !self.kept.days.is_empty()) {
                        self.kept.looking = true;
                    } else {
                        self.kept = fresh;
                    }
                }
                if let Some(w) = &self.weights {
                    self.weighed = w.lock().unwrap().clone();
                    if let Some((dir, target)) = w.lock().unwrap().settled.take() {
                        if let Some(rack) = &mut self.rack {
                            if let Some(d) = rack.device.iter_mut().find(|d| d.address == self.device) {
                                (d.models, d.ssh) = (dir.clone(), target);
                            }
                            self.note = rack::save(rack).err();
                            self.store.1 = dir;
                            if !self.ran.busy() {
                                self.run = None;
                            }
                        }
                    }
                }
                if let Some(w) = &self.waiting {
                    let seen = w.lock().unwrap().clone();
                    (self.waits, self.helpers, self.app_update, self.powered, self.app_why, self.app_via_head) = (seen.waits, seen.helper, seen.app, seen.power, seen.app_why, seen.app_via_head);
                    (self.newest_orbit, self.orbits, self.lists) = (seen.newest, seen.orbits, seen.lists);
                    // A newer Vade build: the Sparks and the head are judged against it again.
                    if let (Some(l), Some(e)) = (seen.vade, &self.engine) {
                        engine::newer_build(e, l);
                    }
                }
                // An Orbit update on another device that ended well: its new version, also in the
                // background look's own record (it would otherwise put back what it saw before).
                // One that failed, or another job in its place, leaves the version as it was seen.
                if let Some((ip, v)) = self.orbit_updating.take() {
                    let job = self.ran.of_kind("orbit-update");
                    match job.map(|j| j.ok) {
                        Some(None) => self.orbit_updating = Some((ip, v)),
                        Some(Some(true)) => {
                            if let Some(w) = &self.waiting {
                                w.lock().unwrap().orbits.insert(ip.clone(), v.clone());
                            }
                            self.orbits.insert(ip.clone(), v.clone());
                            self.marks.remove(&ip);
                            self.orbit_done = Some((ip, format!("Updated to {v} just now"), true, Instant::now()));
                        }
                        Some(Some(false)) => {
                            let last = job.and_then(|j| j.lines.iter().rev().find(|l| !l.trim().is_empty() && !l.starts_with("orbit-app-exit")).cloned()).unwrap_or_default();
                            self.marks.remove(&ip);
                            self.orbit_done = Some((ip, format!("The Orbit update did not finish: {last}"), false, Instant::now()));
                        }
                        None => {
                            self.marks.remove(&ip);
                        }
                    }
                }
                // What it said stays a minute (ten when it failed).
                if self.orbit_done.as_ref().is_some_and(|(_, _, ok, t)| t.elapsed() > Duration::from_secs(if *ok { 60 } else { 600 })) {
                    self.orbit_done = None;
                }
                // Restarts from the updates list: a refusal says so at once, and the Spark is offered again.
                let mut refused = vec![];
                self.restarts.retain(|(ip, s)| {
                    let c = s.lock().unwrap();
                    match c.out.last().map(String::as_str) {
                        Some("it did not work") => {
                            refused.push((ip.clone(), c.said.clone().unwrap_or_default()));
                            false
                        }
                        Some("done") => false,
                        _ => true,
                    }
                });
                for (ip, why) in refused {
                    self.marks.remove(&ip);
                    updates::look_devices_now();
                    let name = self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == ip)).map(|d| if d.name.is_empty() { d.address.clone() } else { d.name.clone() }).unwrap_or(ip);
                    self.passing(Some(format!("{name} did not restart: {why}")));
                }
                if let Some(care) = &self.care {
                    self.cared = care.lock().unwrap().clone();
                    // What was asked on the page did not work: the device says so, not "restarting…" for minutes.
                    if self.cared.doing.is_none() && self.cared.out.last().is_some_and(|l| l == "it did not work") && self.marks.get(&self.device).is_some_and(|(w, _)| ["restarting…", "powering off…", "installing updates…"].contains(&w.as_str())) {
                        self.marks.remove(&self.device);
                    }
                    // System updates: "installing updates…" until the helper no longer says it upgrades.
                    if self.cared.updating() {
                        self.upgrade_seen = true;
                    } else if self.upgrade_seen && !self.cared.looking {
                        self.upgrade_seen = false;
                        if self.marks.get(&self.device).is_some_and(|(w, _)| w == "installing updates…") {
                            self.marks.remove(&self.device);
                            updates::look_devices_now();
                        }
                    }
                    if self.scene == Scene::Device && self.cared.updating() && !self.cared.looking && self.care_read.elapsed() > Duration::from_secs(5) {
                        self.care_read = Instant::now();
                        if let Some(d) = self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == self.device)) {
                            care::again(care, d);
                        }
                    }
                }
                if let Some(live) = &self.live {
                    self.lived = live.lock().unwrap().clone();
                    self.follow_restarts();
                }
                if let Some(l) = &self.locked {
                    let door = l.lock().unwrap().clone();
                    // The door stopped waiting: the password was taken, the head is starting.
                    if self.locked_door.is_some() && door.is_none() {
                        self.unlocked = Some(Instant::now());
                    }
                    if door.is_none() {
                        self.unlocking = None;
                    }
                    self.locked_door = door;
                }
                self.follow_presence();
                if self.scene == Scene::Home && self.rack.is_some() {
                    self.read_switch();
                }
                if let Some(s) = self.ran.status.as_ref().filter(|s| s.ready) {
                    let s = s.clone();
                    self.meter.feed(&s);
                    // The readout's speed follows the live one gently (about a second to settle).
                    let target = if s.door && !s.streams.is_empty() { s.live_tps as f32 } else { 0.0 };
                    self.shown_tps += (target - self.shown_tps) * (1.0 - (-dt * 2.5).exp());
                    if target == 0.0 && self.shown_tps < 0.5 {
                        self.shown_tps = 0.0;
                    }
                }
                // Remote access as found: kept in the rack file for `orbit code` and this computer's way.
                if let Some(r) = &self.remote {
                    self.remoted = r.lock().unwrap().clone();
                    if !self.remoted.looking && self.remoted.doing.is_none() {
                        if let Some(rack) = &mut self.rack {
                            let access = if self.remoted.on && !self.remoted.key.is_empty() { rack::Access { url: self.remoted.url(), key: self.remoted.key.clone() } } else { rack::Access::default() };
                            let ts = if self.remoted.tailscale.is_empty() { rack.head_tailscale.clone() } else { self.remoted.tailscale.clone() };
                            if rack.remote != access || rack.head_tailscale != ts {
                                (rack.remote, rack.head_tailscale) = (access, ts);
                                self.note = rack::save(rack).err();
                            }
                        }
                    }
                }
                // What a restart, power off or allow on a device's page said.
                {
                    let mut p = self.powering.lock().unwrap();
                    // Said by the device whose page is open: an answer that comes after leaving its page stays there.
                    self.powered_said = p.0.as_ref().filter(|(ip, _)| *ip == self.device).map(|(_, said)| said.clone());
                    if let Some((ip, yes)) = p.1.take() {
                        // Also in the background look's own record: it would otherwise put back what it saw before.
                        if let Some(w) = &self.waiting {
                            let mut seen = w.lock().unwrap();
                            if yes { seen.power.insert(ip.clone()) } else { seen.power.remove(&ip) };
                        }
                        if yes { self.powered.insert(ip) } else { self.powered.remove(&ip) };
                    }
                }
                // A switch found only as "MikroTik" gets its model in the name once it has said it
                // (as a MikroTik: another maker's model never gets that name).
                let plan = self.plan.lock().unwrap().clone();
                let board = plan.as_ref().filter(|s| s.mikrotik).map(|s| s.board.clone()).unwrap_or_default();
                // The port each device was last seen on: a device that is off keeps its cable there.
                // Kept in the app's folder, so a device that is off keeps its place after a restart too.
                if let (Some(sw), Some(rack)) = (&plan, &self.rack) {
                    let before = self.last_port.clone();
                    for d in rack.device.iter().filter(|d| !d.mac.is_empty()) {
                        if let Some(p) = sw.ports.iter().find(|p| p.macs.iter().any(|m| m.eq_ignore_ascii_case(&d.mac))) {
                            self.last_port.insert(d.address.clone(), p.name.clone());
                        }
                    }
                    if self.last_port != before {
                        keep_ports(&self.last_port);
                    }
                }
                if let (Some(named), Some(rack)) = (rack::switch_name(&board), &mut self.rack) {
                    if let Some(d) = rack.device.iter_mut().find(|d| d.kind == "switch" && d.name == "MikroTik") {
                        d.name = named;
                        self.note = rack::save(rack).err();
                    }
                }
                // A model that stopped takes its way with it: the next one gets a new one.
                if !self.can_talk() && self.run.is_some() && !self.ran.checking && self.line.lock().unwrap().is_some() {
                    *self.line.lock().unwrap() = None;
                }
                // `--chat TEXT`: said by itself once the way is open (for pictures).
                if let Some(text) = std::env::args().skip_while(|a| a != "--chat").nth(1) {
                    if self.scene == Scene::Home && self.rack.is_some() && self.can_talk() && self.talked.turns.is_empty() && self.typed.is_empty() {
                        self.chat();
                        self.typed = text;
                    } else if self.scene == Scene::Chat && !self.typed.is_empty() && self.talked.turns.is_empty() && matches!(&*self.line.lock().unwrap(), Some(Ok(_))) {
                        self.say();
                    }
                }
                let t0 = Instant::now();
                // A background that stands still — or one nobody is looking at — is drawn once
                // more only when its colours or size change.
                let drawn = (self.size, self.field.palette().bg, self.field.palette().ink3);
                if (self.still || !self.focused) && self.field.time() > 4.0 && self.drawn == Some(drawn) && !self.field.fading() {
                    self.field.tick(dt);
                } else {
                    self.field.frame(dt);
                    let (w, h, px) = self.field.take_picture();
                    self.picture = image::Handle::from_rgba(w, h, px);
                    self.drawn = Some(drawn);
                }
                self.cost = self.cost * 0.9 + t0.elapsed().as_secs_f32() * 100.0;
                if self.field.time() > 3.5 {
                    if let Some(word) = self.show.take() {
                        self.pick(Some(word));
                    }
                    if std::mem::take(&mut self.find) {
                        self.find();
                    }
                    let jump = std::env::args().find(|a| a == "--prepare" || a == "--engine" || a == "--run");
                    if let (Scene::Welcome, Some(to), None) = (self.scene, jump, &self.rack) {
                        match rack::load() {
                            Some(rack) if to != "--prepare" => {
                                self.rack = Some(rack);
                                self.engine();
                            }
                            Some(rack) => self.prepare(rack),
                            None => self.rack = Some(rack::Rack { network: String::new(), way: String::new(), head: String::new(), energy: rack::Energy::default(), head_tailscale: String::new(), remote: rack::Access::default(), device: vec![] }),
                        }
                    }
                }
            }
            Msg::Opened(id, size) => {
                self.window = Some(id);
                self.size = size;
                self.fit();
                return window::get_scale_factor(id).map(Msg::Scale);
            }
            Msg::Resized(size) => {
                self.size = size;
                self.fit();
            }
            Msg::Scale(scale) => {
                self.scale = scale;
                self.fit();
            }
            Msg::Focus(on) => {
                self.focused = on;
                // Back in front: a new Orbit is looked for now (at most once a minute).
                if on {
                    updates::ask_now();
                }
            }
            Msg::Hover(h) => {
                let same = |a: &Option<hover::Hover>| a.as_ref().map(|x| &x.target) == h.as_ref().map(|(t, _)| t);
                if !same(&self.hover) {
                    if let Some(old) = self.hover.take() {
                        self.hover_gone = Some((old, Instant::now()));
                    }
                    self.hover = h.map(|(target, anchor)| hover::Hover { target, anchor, since: Instant::now() });
                    self.hover_scene = self.scene;
                }
            }
            Msg::Unhover(t) if self.hover.as_ref().is_some_and(|h| h.target == t) => return self.update(Msg::Hover(None)),
            Msg::Unhover(_) => {}
            Msg::UpdatesLook => {
                self.asked = Some(("updates", self.field.time()));
                updates::ask_now();
                updates::look_devices_now();
            }
            Msg::UpdateOrbitOn(ip) => {
                // It waits only for a job on the same device.
                if let Some(j) = self.ran.busy_on(std::slice::from_ref(&ip)).filter(|j| !matches!(j.kind.as_str(), "start" | "stop" | "verify" | "bench")) {
                    self.note = Some(format!("Wait until “{}” has ended, then update Orbit there.", j.lines.first().cloned().unwrap_or_default()));
                    return Task::none();
                }
                let key = format!("orbit on {ip}");
                if self.armed.as_deref() != Some(key.as_str()) {
                    self.armed = Some(key);
                    return Task::none();
                }
                self.armed = None;
                // The jobs' record exists once the Models view was opened; else it is begun here.
                if self.run.is_none() {
                    self.begin_run();
                }
                let d = self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == ip).cloned());
                if let (Some(d), Some(v), Some(shared), Some(c)) = (d, self.newest_orbit.clone(), &self.run, self.ctx()) {
                    run::on_device(shared, &c, &d, "orbit-update", format!("update Orbit on {} to {v}", if d.name.is_empty() { &d.address } else { &d.name }), updates::remote_update_script(&v));
                    // Said on the device until the job has ended (see the tick), at most half an hour.
                    self.marks.insert(ip.clone(), ("updating Orbit…".into(), Instant::now() + Duration::from_secs(1800)));
                    self.orbit_done = None;
                    self.orbit_updating = Some((ip, v));
                }
            }
            Msg::UpdatesUnfold(ip) => {
                if !self.unfolded.remove(&ip) {
                    self.unfolded.insert(ip);
                }
            }
            Msg::UpdatesOpen => {
                self.updates_open = !self.updates_open;
                self.remote_open = false;
                self.updates_scene = self.scene;
                self.hover = None;
                self.hover_gone = None;
            }
            Msg::UpdateDevice(ip) => return self.update_devices(ip),
            Msg::RestartSparks(ip) => self.restart_sparks(ip),
            Msg::UpdateVade(ip) => self.update_vade(format!("vade {ip}")),
            Msg::UpdateSwitch(ip) => self.update_switch(ip),
            Msg::StageVade => self.update_vade("stage".into()),
            Msg::TrimPrompts => self.cache_here(false),
            Msg::ClearPrompts => self.cache_here(true),
            Msg::SavedClear => {
                if self.saved_armed.is_some_and(|t| t.elapsed() < Duration::from_secs(6)) {
                    self.saved_armed = None;
                    if let Some(head) = self.vade.head.clone() {
                        prompts::clear(&self.saved, &head, &self.reach);
                    }
                } else {
                    self.saved_armed = Some(Instant::now());
                }
            }
            Msg::GetTo(c) => {
                self.get_to = c.key;
                self.armed = None;
            }
            Msg::GetFrom(c) => {
                self.get_from = c.key;
                self.armed = None;
            }
            Msg::GetGo(job) => self.go(&job),
            Msg::CableTest(i) => {
                if self.ran.running() {
                    self.note = Some("A model is running: a speed test would slow it. Test the cables while nothing runs.".into());
                } else if let (Some((a, b)), Some(live)) = (self.wired.links.get(i).map(|(a, b)| (self.wired.ports[*a].clone(), self.wired.ports[*b].clone())), &self.cable_live) {
                    let dev = |ip: &str| self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == ip).cloned());
                    if let (Some(from), Some(to), Some(to_ip)) = (dev(&a.spark), dev(&b.spark), b.ip.split('/').next().filter(|x| !x.is_empty())) {
                        cables::speed_test(live, from, to, to_ip.to_string(), cables::test_key(&a, &b));
                    }
                }
            }
            Msg::Remote(what) => self.remote_do(what),
            Msg::OpenWeb => {
                let seen = self.looked.lock().unwrap().as_ref().and_then(|l| l.as_ref().ok()).and_then(|s| web::page(s));
                let d = self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == self.device).cloned());
                if let (Some(p), Some(d)) = (seen, d) {
                    let head = self.head();
                    web::open(&mut self.web, &d, head.as_ref(), &p, &self.web_said);
                }
            }
            Msg::DevicePower(what) => {
                if what != "allow" && self.power_waits() {
                    return Task::none();
                }
                let key = format!("power {what}");
                let Some(d) = self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == self.device).cloned()) else { return Task::none() };
                if what != "allow" && self.armed.as_deref() != Some(key.as_str()) {
                    self.armed = Some(key);
                    return Task::none();
                }
                self.armed = None;
                let (out, password) = (self.powering.clone(), std::mem::take(&mut self.sudo));
                *out.lock().unwrap() = (Some((d.address.clone(), match what { "restart" => "Restarting…", "off" => "Powering off…", _ => "Allowing restart and power off…" }.into())), None);
                if what != "allow" {
                    let (word, secs) = if what == "off" { ("powering off…", 45) } else { ("restarting…", if d.kind == "spark" { 600 } else { 240 }) };
                    self.marks.insert(d.address.clone(), (word.to_string(), Instant::now() + Duration::from_secs(secs)));
                }
                std::thread::spawn(move || {
                    let said = match what {
                        "allow" => power::allow(&d, &password).map(|said| {
                            let way = power::look(&d, false);
                            power::remember(&d.address, way.as_ref());
                            out.lock().unwrap().1 = Some((d.address.clone(), way.is_some()));
                            said
                        }),
                        _ => match power::known().remove(&d.address).or_else(|| power::look(&d, false)) {
                            Some(way) => power::act(&d, &way, what == "restart"),
                            None => Err("It does not allow that from here.".into()),
                        },
                    };
                    out.lock().unwrap().0 = Some((d.address.clone(), said.unwrap_or_else(|e| e)));
                });
            }
            Msg::Moved(x, y) => self.field.pointer(x, y),
            Msg::Pressed => self.field.press(),
            Msg::Left => self.field.leave(),
            Msg::Pick(word) => self.pick(if self.now == Some(word) { None } else { Some(word) }),
            // Enter takes each setup screen's step forward, when that step is open.
            Msg::Enter => match self.scene {
                Scene::Welcome => self.find(),
                Scene::Search if self.seen.finished && !self.ticked.is_empty() => self.declare(),
                Scene::Declare if self.declare_ready() => return self.update(Msg::Save),
                Scene::Prepare if self.prepared() => self.engine(),
                Scene::Engine if self.engine_ready() => self.run(),
                _ => {}
            },
            // Ctrl+R looks again, on the screens that look at devices.
            Msg::Again => match self.scene {
                Scene::Prepare | Scene::Engine => return self.update(Msg::LookAgain),
                // A job under way is not forgotten by looking again.
                Scene::Run if !self.ran.busy() => {
                    self.asked = Some(("run", self.field.time()));
                    self.run = None;
                    self.planned = None;
                    self.run();
                }
                Scene::Run => {}
                Scene::Cables => {
                    self.asked = Some(("cables", self.field.time()));
                    self.cables();
                }
                Scene::Theme | Scene::Network | Scene::Uninstall => {}
                Scene::History => self.history(),
                _ => {}
            },
            Msg::Find => self.find(),
            Msg::Back if self.updates_open => self.updates_open = false,
            Msg::Back if self.remote_open => self.remote_open = false,
            Msg::Back => match self.scene {
                Scene::Words => self.pick(None),
                Scene::Search if rack::load().is_some() && self.rack.is_some() => {
                    self.scan = None;
                    self.home();
                }
                Scene::Search => {
                    self.scene = Scene::Welcome;
                    self.scan = None;
                    self.field.compact(false);
                    self.zones();
                }
                Scene::Declare => {
                    self.scene = Scene::Search;
                    self.note = None;
                }
                Scene::Run | Scene::Engine | Scene::Device | Scene::Chat | Scene::History | Scene::Cables | Scene::Theme | Scene::Network | Scene::Uninstall if rack::load().is_some() && self.uninstall.is_none() => self.home(),
                Scene::Device | Scene::Chat | Scene::History | Scene::Cables | Scene::Theme | Scene::Network | Scene::Uninstall => {}
                Scene::Run => {
                    self.run = None;
                    self.engine();
                }
                Scene::Engine => {
                    self.engine = None;
                    self.rechecking = None;
                    if let Some(rack) = self.rack.clone() {
                        self.prepare(rack);
                    }
                }
                Scene::Home => {}
                Scene::Prepare => {
                    self.prep = None;
                    self.password.clear();
                    self.note = None;
                    if self.rack.is_some() {
                        self.home();
                    } else if self.seen.found.is_empty() {
                        self.scene = Scene::Welcome;
                        self.field.wordmark(true);
                        self.field.compact(false);
                    } else {
                        self.scene = Scene::Declare;
                    }
                    self.zones();
                }
                Scene::Welcome => {}
            },
            Msg::Toggle(ip) => {
                if !self.ticked.remove(&ip) {
                    self.ticked.insert(ip);
                }
                self.note = None;
            }
            Msg::Others => self.others = !self.others,
            Msg::Continue => self.declare(),
            Msg::Role(ip, kind) => {
                self.roles.insert(ip.clone(), kind);
                if self.head == ip && matches!(kind, Kind::Storage | Kind::Switch) {
                    self.head.clear();
                }
                self.note = None;
            }
            Msg::Head(ip) => {
                self.head = ip;
                self.note = None;
            }
            Msg::Net(tailscale) => self.tailscale = tailscale,
            Msg::Save => {
                let mut rack = rack::build(&self.chosen(), &self.roles, &self.head, self.tailscale);
                // What was settled for a device before (its login, how the head names it, its
                // folder) stays with it when the rack is declared again.
                if let Some(old) = self.rack.clone().or_else(rack::load) {
                    for d in &mut rack.device {
                        if let Some(was) = old.device.iter().find(|o| o.address == d.address && (o.mac.is_empty() || d.mac.is_empty() || o.mac == d.mac)) {
                            (d.user, d.ssh, d.models, d.own, d.drawing) = (was.user.clone(), was.ssh.clone(), was.models.clone(), was.own.clone(), was.drawing.clone());
                        }
                    }
                    rack.energy = old.energy.clone();
                }
                match rack::save(&rack) {
                    Ok(_) => {
                        self.forget();
                        self.prepare(rack)
                    }
                    Err(e) => self.note = Some(e),
                }
            }
            Msg::User(user) => self.user = user,
            Msg::Password(password) => self.password = password,
            Msg::Login => {
                if let Some(shared) = &self.prep {
                    if !self.password.is_empty() && !self.user.is_empty() {
                        prep::login(shared, self.user.clone(), std::mem::take(&mut self.password), (self.scene == Scene::Device).then_some(self.device.as_str()));
                    }
                }
            }
            Msg::LookAgain if self.scene == Scene::Engine => {
                self.asked = Some(("vade", self.field.time()));
                self.engine();
            }
            Msg::LookAgain => {
                self.asked = Some(("devices", self.field.time()));
                if let Some(rack) = self.rack.clone() {
                    self.prepare(rack);
                }
            }
            Msg::GoOn if self.scene == Scene::Prepare => self.engine(),
            Msg::GoOn => self.run(),
            Msg::Maker(m) => {
                if !self.folded.remove(m) {
                    self.folded.insert(m);
                }
            }
            Msg::Model(i) => {
                self.picked.clear();
                self.model = i.min(run::KNOWN.len() - 1);
                self.copies &= self.copyable();
                self.paired &= self.copies && self.pairable();
                self.count = self.counts().into_iter().max().unwrap_or(0);
                self.armed = None;
            }
            Msg::Count(n) => {
                self.picked.clear();
                self.count = n;
                self.armed = None;
            }
            Msg::Copies(on) => self.choose_copies(on, false),
            Msg::Pairs => self.choose_copies(true, true),
            Msg::Plan => {
                if let (Some(shared), Some(c), Some(words)) = (&self.run, self.ctx(), self.start_words()) {
                    let point = self.point();
                    run::plan(shared, &c, &words, point.as_ref());
                    run::tag_last(shared, self.model);
                }
            }
            Msg::Cables | Msg::Doctor | Msg::Logs | Msg::Results => {
                if let (Some(shared), Some(c)) = (&self.run, self.ctx()) {
                    match msg {
                        Msg::Cables => run::cables(shared, &c),
                        Msg::Doctor => run::doctor(shared, &c),
                        Msg::Logs => run::logs(shared, &c),
                        _ => run::results(shared, &c),
                    }
                    run::tag_last(shared, self.model);
                }
            }
            Msg::Sudo(text) => self.sudo = text,
            // Orbit's own update runs in a terminal: it may ask for a password to install.
            Msg::UpdateApp => {
                if let Some(v) = self.app_update.clone() {
                    match self.head().filter(|h| !h.this) {
                        // The head fetches the package (it is logged in to GitHub); if it cannot, this
                        // computer does. Either way a terminal installs it: Orbit closes and opens again.
                        Some(head) => {
                            let out = self.fetching.clone();
                            *out.lock().unwrap() = Some(format!("Getting Orbit {v} through {}…", if head.name.is_empty() { &head.address } else { &head.name }));
                            std::thread::spawn(move || {
                                let script = match updates::fetch_via(&head, &v) {
                                    Ok(file) => updates::install_script(&file, &v),
                                    Err(_) => updates::update_script(&v),
                                };
                                let said = term::local(&script).map(|_| format!("Orbit {v} is being installed: Orbit closes and opens again."));
                                *out.lock().unwrap() = Some(said.unwrap_or_else(|e| e));
                            });
                        }
                        None => self.note = term::local(&updates::update_script(&v)).err(),
                    }
                }
            }
            Msg::Cancel(id) => {
                if let Some(shared) = &self.run {
                    run::cancel(shared, id);
                }
            }
            Msg::DismissJob(id) => {
                if let Some(shared) = &self.run {
                    run::dismiss(shared, id);
                }
            }
            Msg::CheckAll => self.go("check-all"),
            Msg::DiskRemove(name) => {
                let key = format!("disk {name}");
                if self.armed.as_deref() != Some(key.as_str()) {
                    self.armed = Some(key);
                } else {
                    self.armed = None;
                    let d = self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == self.device).cloned());
                    if let (Some(d), Some(dk)) = (d, &self.disk) {
                        disk::remove(dk, &d, &name);
                    }
                }
            }
            Msg::RemoveFrom(c) => {
                self.remove_from = c.key;
                self.armed = None;
            }
            Msg::RemoveGo(key) => self.go(&format!("remove {key}")),
            Msg::CancelHead(pid) => {
                if let Some(c) = self.ctx() {
                    run::cancel_head(&c, pid);
                }
            }
            // Orbit looks for the weights itself; a folder picked is checked and the head let in.
            Msg::WeightsFind => {
                if let Some(d) = self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == self.device)) {
                    self.weights = Some(weights::find(d));
                }
            }
            Msg::WeightsUse(dir) => {
                let d = self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == self.device).cloned());
                if let (Some(d), Some(head)) = (d, self.head()) {
                    let shared = self.weights.get_or_insert_with(|| Arc::new(Mutex::new(weights::Search::default()))).clone();
                    weights::settle(&shared, &head, &d, dir.trim().trim_end_matches('/').to_string());
                }
            }
            // This computer's own choices, each kept as a small file beside the rack file.
            Msg::Still(on) => {
                self.still = on;
                let mark = rack::folder().join("still");
                let _ = if on { std::fs::write(mark, "") } else { std::fs::remove_file(mark) };
            }
            Msg::Unlock => {
                if let Some(door) = &self.locked_door {
                    self.note = unlock::open(door).err();
                    if self.note.is_none() {
                        self.unlocking = Some(Instant::now());
                    }
                }
            }
            Msg::Background(style) => {
                self.field.set_style(style);
                // A background that stands still is drawn while it changes, then once more in the new style.
                self.drawn = None;
                let _ = std::fs::create_dir_all(rack::folder()).and_then(|_| std::fs::write(rack::folder().join("background"), style.word()));
                let _ = std::fs::remove_file(rack::folder().join("matrix"));
            }
            Msg::Zoom(step) => {
                // The next size up or down the steps (from one between two, the nearer one), or 100 %.
                let was = self.zoom;
                self.zoom = match step {
                    0 => 1.0,
                    s if s > 0 => ZOOMS.iter().copied().find(|z| *z > was + 0.01).filter(|z| self.size.width * was / z >= ZOOM_ROOM).unwrap_or(was),
                    _ => ZOOMS.iter().rev().copied().find(|z| *z < was - 0.01).unwrap_or(was),
                };
                if (self.zoom - was).abs() > f32::EPSILON {
                    // The window keeps its size on the screen: in the app's own units it grows or shrinks.
                    self.size = Size::new(self.size.width * was / self.zoom, self.size.height * was / self.zoom);
                    self.fit();
                    let _ = std::fs::create_dir_all(rack::folder()).and_then(|_| std::fs::write(rack::folder().join("zoom"), format!("{:.2}", self.zoom)));
                }
                self.zoom_full = step > 0 && (self.zoom - was).abs() < f32::EPSILON && was < ZOOMS[ZOOMS.len() - 1];
                self.zoom_said = Some(Instant::now());
            }
            // Kept as a small file beside the rack file: it is this computer's own choice.
            Msg::Theme(on) => {
                self.follow_theme = on;
                let mark = rack::folder().join("follow-theme");
                let _ = if on { std::fs::create_dir_all(rack::folder()).and_then(|_| std::fs::write(mark, "")) } else { std::fs::remove_file(mark) };
                self.theme_at = Instant::now() - Duration::from_secs(10);
            }
            Msg::OpenIn => self.open_in = !self.open_in,
            Msg::Clip(text) => return iced::clipboard::write(text),
            Msg::Disarm => self.armed = None,
            Msg::CopyKey => {
                let key = self.api_key();
                if key.is_empty() {
                    // Remote access is off: there is no key to copy yet; its panel says how.
                    if !self.remote_open {
                        self.remote_do("open");
                    }
                } else {
                    self.key_copied = Some(self.field.time());
                    return iced::clipboard::write(key);
                }
            }
            // Which Sparks run the model: picked one by one, as many as the chosen number.
            Msg::PickSpark(ip) => {
                self.armed = None;
                self.planned = None;
                match self.picked.iter().position(|p| *p == ip) {
                    Some(i) => {
                        self.picked.remove(i);
                    }
                    None => {
                        if self.picked.len() >= self.count {
                            self.picked.remove(0);
                        }
                        // Two Sparks must be joined by a cable: one that is not starts the pick anew.
                        if self.count == 2 && !self.copies && self.picked.iter().any(|p| !self.joined(p, &ip)) {
                            self.picked.clear();
                        }
                        self.picked.push(ip);
                    }
                }
            }
            Msg::Price(t) => self.energy_typed.0 = t,
            Msg::OtherWatts(t) => self.energy_typed.1 = t,
            Msg::Currency(code) => {
                self.energy_typed.2 = code.to_string();
                return self.update(Msg::EnergySave);
            }
            // The price and the estimate are kept with the rack. A comma is taken as a point.
            Msg::EnergySave => {
                let number = |t: &str| t.trim().replace(',', ".").parse::<f32>().ok().filter(|n| n.is_finite() && *n >= 0.0);
                if let Some(rack) = &mut self.rack {
                    match (number(&self.energy_typed.0), number(if self.energy_typed.1.trim().is_empty() { "0" } else { &self.energy_typed.1 })) {
                        // Cents per kWh; up to 1000 (ten euros or dollars a kWh).
                        (Some(cents), Some(other)) if cents <= 1000.0 && other <= 100_000.0 => {
                            rack.energy = rack::Energy { price: cents / 100.0, currency: self.energy_typed.2.clone(), other_watts: other };
                            self.note = rack::save(rack).err();
                        }
                        _ => self.note = Some("The price is in cents per kWh and the watts are watts: plain numbers, like 31 and 80.".into()),
                    }
                }
            }
            Msg::EnergyInfo => self.energy_info = !self.energy_info,
            Msg::Shell => {
                if let Some(d) = self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == self.device)) {
                    self.note = term::shell(d).err();
                }
            }
            Msg::CareLog(open) => self.care_log = open,
            // Any device can be taken out of the rack, whatever state it is in (second click).
            // Nothing is changed on the device itself.
            Msg::Remove(ip) => {
                let key = format!("remove {ip}");
                if self.armed.as_deref() != Some(key.as_str()) {
                    self.armed = Some(key);
                } else if let Some(mut rack) = self.rack.clone() {
                    self.armed = None;
                    rack.device.retain(|d| d.address != ip);
                    if rack.head == ip {
                        // Another device has to run the rack: a Spark, if one is left.
                        rack.head = rack.device.iter().find(|d| d.kind == "spark").map(|d| d.address.clone()).unwrap_or_default();
                    }
                    match rack::save(&rack) {
                        Ok(_) => {
                            self.forget();
                            self.prep = None;
                            self.rack = Some(rack);
                            self.device.clear();
                            self.home();
                        }
                        Err(e) => self.note = Some(e),
                    }
                }
            }
            Msg::OwnAccess => {
                if let Some(shared) = &self.prep {
                    prep::own(shared, self.user.clone(), (self.scene == Scene::Device).then_some(self.device.as_str()));
                }
            }
            Msg::HelperInstall => {
                let d = self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == self.device).cloned());
                if let (Some(care), Some(d)) = (&self.care, d) {
                    if !self.sudo.is_empty() {
                        self.care_log = true;
                        care::install(care, &d, std::mem::take(&mut self.sudo));
                    }
                }
            }
            // Every care action runs on the second click.
            Msg::Care(what) => {
                if matches!(what, "restart" | "power off") && self.power_waits() {
                    return Task::none();
                }
                let switch = matches!(what, "cool on" | "cool off" | "screen memory small" | "screen memory default");
                if !switch && self.armed.as_deref() != Some(what) {
                    self.armed = Some(what.into());
                } else {
                    self.armed = None;
                    // What the action says is shown as it comes; it can be closed at any time.
                    self.care_log = true;
                    let d = self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == self.device).cloned());
                    if let (Some(care), Some(d)) = (&self.care, d) {
                        let words: &'static [&'static str] = match what {
                            "restart" => &["reboot"],
                            "power off" => &["poweroff"],
                            "cool on" => &["clock-cap", "2200"],
                            "cool off" => &["clock-cap", "off"],
                            "screen memory small" => &["display-reserve", "auto"],
                            "screen memory default" => &["display-reserve", "default"],
                            "updates" => &["upgrade"],
                            _ => &["status"],
                        };
                        care::act(care, &d, what, words);
                        // Said on the device itself, also on the rack's map, for as long as it usually takes.
                        let (word, secs) = match what {
                            "restart" => ("restarting…", 600),
                            "power off" => ("powering off…", 45),
                            "updates" => ("installing updates…", 1200),
                            _ => ("changing a setting…", 6),
                        };
                        self.marks.insert(d.address.clone(), (word.to_string(), Instant::now() + Duration::from_secs(secs)));
                    }
                }
            }
            Msg::Bench => self.go("bench"),
            Msg::StoreFolder(text) => self.store.1 = text,
            // Start first asks Vade what it would do; with the plan shown, the second click starts.
            Msg::Start => {
                let command = self.start_words().map(|w| format!("vade {} --dry-run", w.join(" ")));
                let planned = self.planned.as_ref().is_some_and(|(cmd, names)| Some(cmd) == command.as_ref() && *names == run::KNOWN[self.model].name());
                if planned {
                    self.starting = self.runners().iter().map(|r| r.device.address.clone()).collect();
                    self.go("start");
                    // What is shown takes the new Sparks at once; Vade's own setup replaces it at the next look.
                    if let Some(shared) = &self.run {
                        let mut v = shared.lock().unwrap();
                        if v.running_jobs().any(|j| j.kind == "start") {
                            v.setup = self.starting.clone();
                            self.ran.setup = self.starting.clone();
                        }
                    }
                } else {
                    self.want_start = true;
                    return self.update(Msg::Plan);
                }
            }
            Msg::Stop => self.go("stop"),
            Msg::Device(ip) => self.device(ip),
            Msg::Go(Scene::Chat) => self.chat(),
            Msg::Term(words) => {
                if let Some(head) = self.head() {
                    self.note = term::open(&head, words).err();
                }
            }
            Msg::Go(Scene::History) => self.history(),
            Msg::Go(Scene::Cables) => self.cables(),
            Msg::Go(Scene::Network) => {
                self.field.wordmark(false);
                self.scene = Scene::Network;
                self.armed = None;
                if let Some(rack) = &self.rack {
                    net::look(&self.route, rack);
                    self.route_at = Instant::now();
                }
                self.zones();
                self.stir();
            }
            Msg::Way(mode) => self.choose_way(mode),
            Msg::WayHover(h) => self.way_hover = h,
            Msg::Go(Scene::Theme) => {
                self.field.wordmark(false);
                self.scene = Scene::Theme;
                self.armed = None;
                self.zones();
                self.stir();
            }
            Msg::Go(Scene::Uninstall) => {
                if self.rack.is_none() {
                    self.rack = rack::load();
                }
                self.field.wordmark(false);
                self.scene = Scene::Uninstall;
                self.armed = None;
                self.zones();
                self.stir();
            }
            Msg::Uninstall("rack") => self.uninstall_rack = !self.uninstall_rack,
            Msg::Uninstall("all") => self.uninstall_rack = true,
            Msg::Uninstall("here") => self.uninstall_rack = false,
            Msg::Uninstall("details") => self.uninstall_details = !self.uninstall_details,
            Msg::Uninstall("go") => {
                if self.armed.as_deref() != Some("uninstall") {
                    self.armed = Some("uninstall".into());
                } else if self.uninstall.is_none() && self.uninstall_blocker().is_none() {
                    self.armed = None;
                    match self.rack.as_ref().filter(|_| self.uninstall_rack) {
                        Some(r) => self.uninstall = Some(uninstall::rack(r, std::mem::take(&mut self.sudo))),
                        None => return self.uninstall_here(),
                    }
                }
            }
            Msg::Uninstall(_) => return self.uninstall_here(),
            Msg::CablesSet => {
                if self.armed.as_deref() != Some("cables") {
                    self.armed = Some("cables".into());
                } else if let Some(wires) = &self.wires {
                    self.armed = None;
                    cables::apply(wires, self.sparks(), cables::propose(&self.wired, 77));
                }
            }
            // Installing and removing the keeper run on the second click; the rest at once.
            Msg::Meter(what) => {
                let (Some(keep), Some(head)) = (self.keep.clone(), self.head()) else { return Task::none() };
                let head_name = if head.name.is_empty() { head.address.clone() } else { head.name.clone() };
                self.note = None;
                match what {
                    "open" => self.meter_open = !self.meter_open,
                    "pair" | "connect" => {
                        let started = if what == "pair" { meter::pair(&keep, &head, &self.meter_code) } else { meter::connect(&keep, &head, &self.meter_address) };
                        match started {
                            Ok(()) => {
                                self.meter_job = Some(what);
                                self.meter_code.clear();
                            }
                            Err(why) => self.note = Some(why),
                        }
                    }
                    "disconnect" if self.armed.as_deref() != Some("meter off") => self.armed = Some("meter off".into()),
                    "disconnect" => {
                        self.armed = None;
                        self.meter_job = Some("disconnect");
                        meter::disconnect(&keep, &head);
                    }
                    "prompt" => {
                        self.note = Some("Copied: paste it into Pi, OpenCode or another agent, and name your meter where it says so.".into());
                        return iced::clipboard::write(meter::prompt(&head_name));
                    }
                    _ => {}
                }
            }
            Msg::MeterCode(t) => self.meter_code = t,
            Msg::MeterAddress(t) => self.meter_address = t,
            Msg::Keeper(what) => {
                self.meter_job = None;
                let twice = matches!(what, "install" | "remove");
                if twice && self.armed.as_deref() != Some(what) {
                    self.armed = Some(what.into());
                } else if let (Some(keep), Some(head)) = (&self.keep, self.head()) {
                    self.armed = None;
                    match what {
                        "install" => keep::install(keep, &head, self.reach.iter().map(|r| r.name.clone()).collect()),
                        "remove" => keep::remove(keep, &head),
                        "comeback on" => keep::comeback(keep, &head, true),
                        "comeback off" => keep::comeback(keep, &head, false),
                        _ => {
                            self.asked = Some(("keeper", self.field.time()));
                            self.history();
                        }
                    }
                }
            }
            Msg::Typed(text) => self.typed = text,
            Msg::Say => self.say(),
            Msg::Hush => {
                self.hush.store(true, std::sync::atomic::Ordering::Relaxed);
                chat::stop(&self.talk);
            }
            Msg::Forget => {
                if !self.talked.busy {
                    *self.talk.lock().unwrap() = chat::Talk::default();
                }
            }
            Msg::Go(Scene::Run) => self.run(),
            Msg::Go(Scene::Engine) => self.engine(),
            Msg::Go(Scene::Prepare) => {
                if let Some(rack) = self.rack.clone() {
                    self.prepare(rack);
                }
            }
            Msg::Go(Scene::Search) => self.find(),
            Msg::Go(_) => self.home(),
            Msg::Verify => self.go("verify"),
            // What changes a device runs on the second click.
            // An update of a Spark's Vade goes with the whole rack (a first install stays its own).
            Msg::Install(ip) if self.vade_behind().contains(&ip) => self.update_vade(format!("install {ip}")),
            Msg::Install(ip) => {
                let key = format!("install {ip}");
                if self.armed.as_deref() == Some(key.as_str()) {
                    self.armed = None;
                    if let Some(shared) = &self.engine {
                        engine::install(shared, &ip);
                    }
                } else {
                    self.armed = Some(key);
                }
            }
            // An update of the head's Vade goes with the Sparks (a first install stays its own).
            Msg::InstallHead if self.vade.head_state != Some(engine::State::Missing) => {
                if let Some(ip) = self.vade.head.as_ref().map(|h| h.address.clone()) {
                    self.update_vade(format!("vade {ip}"));
                }
            }
            Msg::InstallHead => {
                if self.armed.as_deref() == Some("install head") {
                    self.armed = None;
                    if let Some(shared) = &self.engine {
                        engine::install_head(shared);
                    }
                } else {
                    self.armed = Some("install head".into());
                }
            }
            Msg::Grant => {
                if self.armed.as_deref() == Some("grant") {
                    self.armed = None;
                    if let Some(shared) = &self.engine {
                        engine::grant(shared);
                    }
                } else {
                    self.armed = Some("grant".into());
                }
            }
        }
        Task::none()
    }

    fn welcome(&self, o: f32) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        column![
            text("Run your DGX Sparks with Vade.").font(SANS).size(LEAD).color(rgb(pal.text, o)),
            Space::with_height(8),
            text("Searches your network · you say what each device is · nothing changes until you agree").font(MONO).size(WORD).color(rgb(pal.muted, o)),
            Space::with_height(20),
            act("Find my rack  ⏎", true, o, pal, Some(Msg::Find)),
        ]
        .align_x(Alignment::Center)
        .into()
    }

    fn words(&self, o: f32) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        let mut line = row![].align_y(Alignment::Center);
        for (i, w) in WORDS.iter().enumerate() {
            if i > 0 {
                line = line.push(text("  ·  ").font(MONO).size(WORD).color(rgb(pal.faint, o)));
            }
            line = line.push(word(w.name(), self.now == Some(*w), o, pal, Msg::Pick(*w)));
        }
        let rect = self.frame_rect();
        let (shown_word, shown) = self.phase();
        let time = self.field.time();
        let frame: Element<'_, Msg> = match shown_word {
            Some(w) if rect.h > 6.0 => {
                let mut body = column![text(fx(&w.name().to_uppercase(), 0, shown, time)).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0))].spacing(7);
                for (i, l) in w.lines().iter().enumerate() {
                    body = body.push(text(fx(l, i + 1, shown, time)).font(if shown < 1.0 { MONO } else { SANS }).size(BODY).color(rgb(pal.text, 0.35 + 0.65 * shown)));
                }
                container(body).width(rect.w).height(rect.h).padding([16, 20]).clip(true).style(move |_| boxed(pal, false)).into()
            }
            _ => Space::new(0, 0).into(),
        };
        column![container(line).height(LINE_H), Space::with_height(FRAME_GAP), frame].align_x(Alignment::Center).into()
    }

    fn card<'a>(&self, f: &'a Found) -> Element<'a, Msg> {
        let pal = self.field.palette().content();
        let shown = ((self.began.elapsed().as_secs_f32() - f.at) / 0.7).clamp(0.0, 1.0);
        let time = self.field.time();
        let on = self.ticked.contains(&f.ip);
        let name = if f.name.is_empty() { f.ip.clone() } else { f.name.clone() };
        let kind = if f.this { format!("{} · this one", f.kind.word()) } else { f.kind.word().to_string() };
        let body = column![
            row![
                text(if on { "[x]" } else { "[ ]" }).font(MONO).size(WORD).color(rgb(if on { pal.ink3 } else { pal.faint }, 1.0)),
                Space::with_width(Length::Fill),
                text(fx(&kind.to_uppercase(), 1, shown, time)).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0)),
            ],
            container(canvas(Icon { kind: Shape::of(f.kind, &f.name, f.this, ""), pal, shown, lit: on, outline: false, left: false }).width(Icon::W).height(Icon::H)).width(Length::Fill).align_x(Alignment::Center).padding([6, 0]),
            text(fx(&name, 2, shown, time)).font(MONO).size(BODY).color(rgb(pal.text, 1.0)),
            text(fx(&if f.also.is_empty() { f.ip.clone() } else { format!("{} · also {}", f.ip, f.also.iter().map(|a| a.rsplit('.').next().map(|n| format!(".{n}")).unwrap_or_default()).collect::<Vec<_>>().join(" ")) }, 3, shown, time)).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0)),
            Space::with_height(4),
            text(if shown < 1.0 { String::new() } else { f.why.clone() }).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0)),
        ]
        .spacing(2);
        button(container(body).width(CARD_W).height(210.0).padding([12, 14]).style(move |_| boxed(pal, on)))
            .padding(0)
            .on_press(Msg::Toggle(f.ip.clone()))
            .style(|_, _| button::Style::default())
            .into()
    }

    fn search(&self) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        let s = &self.seen;
        let rect = self.search_rect();
        let share = if s.total > 0 { s.done as f32 / s.total as f32 } else { 0.0 };
        let count = |k: Kind| s.found.iter().filter(|f| f.kind == k).count();
        let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        let title = if let Some(e) = &s.error {
            e.clone()
        } else if s.finished {
            let parts: Vec<String> = [(Kind::Spark, "Spark", "Sparks"), (Kind::Switch, "switch", "switches"), (Kind::Storage, "storage box", "storage boxes"), (Kind::Computer, "computer", "computers")]
                .iter()
                .filter(|(k, _, _)| count(*k) > 0)
                .map(|(k, one, many)| plural(count(*k), one, many))
                .collect();
            if parts.is_empty() { "Nothing found that could be part of a rack.".to_string() } else { format!("Found {}", parts.join(" · ")) }
        } else if s.nets.is_empty() {
            "Looking for this computer's network".to_string()
        } else {
            format!("Searching {}", s.nets.join(" and "))
        };
        let others = count(Kind::Other);
        let under = if s.finished { format!("{} addresses checked · tick what belongs to the rack", s.total) } else { format!("{} of {} addresses · {} found", s.done, s.total, s.found.len() - others) };
        let ring = canvas(Ring { pal, time: self.field.time(), share, finished: s.finished, since_found: self.last_found.elapsed().as_secs_f32() }).width(64).height(64);
        let mut under_row = row![text(under).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0))].spacing(14).align_y(Alignment::Center);
        if others > 0 {
            under_row = under_row.push(word(if self.others { format!("hide {others} other") } else { format!("show {others} other") }, false, 1.0, pal, Msg::Others));
        }
        let head = row![ring, column![text(title).font(MONO).size(BODY).color(rgb(pal.text, 1.0)), bar(if s.finished { 1.0 } else { share }, 380.0, pal), under_row].spacing(9)].spacing(18).align_y(Alignment::Center);

        let list = self.listed();
        let cols = self.columns().min(list.len().max(1));
        let mut cards = row![].spacing(CARD_GAP);
        for f in list {
            cards = cards.push(self.card(f));
        }
        let grid = container(cards.wrap()).width(cols as f32 * CARD_W + (cols - 1) as f32 * CARD_GAP);

        let chosen = self.ticked.len();
        let mut foot = row![].spacing(10).align_y(Alignment::Center);
        if self.rack.is_some() {
            // The rack as it is stays untouched until a new one is saved: this leads back to it.
            foot = foot.push(act("Back to the rack", false, 1.0, pal, Some(Msg::Back)));
        }
        let mut foot = foot.push(act("Search again", false, 1.0, pal, s.finished.then_some(Msg::Find))).push( act(if chosen == 0 { "Continue".to_string() } else { format!("Continue with {chosen}") }, true, 1.0, pal, (s.finished && chosen > 0).then_some(Msg::Continue)));
        if let Some(note) = &self.note {
            foot = foot.push(text(note.as_str()).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0)));
        }
        let body = column![self.steps(), Space::with_height(14), head, Space::with_height(20), grid, Space::with_height(18), foot].align_x(Alignment::Center).width(Length::Fill);
        container(scrollable(body).height(Length::Fill)).width(Length::Fill).height(rect.h).into()
    }

    fn declare_view(&self) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        let rect = self.search_rect();
        let label = |s: &'static str| text(s).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0));
        let width = rect.w.min(940.0);
        let mut rows = column![].spacing(6);
        for f in self.chosen() {
            let kind = self.roles.get(&f.ip).copied().unwrap_or(f.kind);
            let mut kinds = row![].align_y(Alignment::Center);
            for (i, k) in [Kind::Spark, Kind::Storage, Kind::Switch, Kind::Computer].into_iter().enumerate() {
                if i > 0 {
                    kinds = kinds.push(text(" · ").font(MONO).size(WORD).color(rgb(pal.faint, 1.0)));
                }
                kinds = kinds.push(word(k.word(), k == kind, 1.0, pal, Msg::Role(f.ip.clone(), k)));
            }
            let on = self.head == f.ip;
            let runs: Element<'_, Msg> = match self.may_run(f) {
                Ok(_) => word(if on { "(•) runs the rack" } else { "( ) runs the rack" }, on, 1.0, pal, Msg::Head(f.ip.clone())),
                Err(_) => Space::new(0, 0).into(),
            };
            let name = if f.name.is_empty() { f.ip.clone() } else { f.name.clone() };
            let line = row![
                canvas(Icon { kind: Shape::of(kind, &f.name, f.this, ""), pal, shown: 1.0, lit: on, outline: false, left: false }).width(62).height(28),
                column![text(name).font(MONO).size(BODY).color(rgb(pal.text, 1.0)), text(if f.this { format!("{} · this computer", f.ip) } else { f.ip.clone() }).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0))].width(210),
                container(kinds).width(Length::Fill),
                container(runs).width(170).align_x(Alignment::End),
            ]
            .spacing(14)
            .align_y(Alignment::Center);
            rows = rows.push(container(line).width(width).padding([4, 14]).style(move |_| boxed(pal, on)));
        }
        let head = self.chosen().into_iter().find(|f| f.ip == self.head);
        let why = match head.map(|f| (f, self.may_run(f))) {
            Some((f, Ok(extra))) => format!("{} runs Vade's commands and keeps the rack going. {}", if f.name.is_empty() { &f.ip } else { &f.name }, if extra.is_empty() { String::new() } else { format!("It {extra}.") }),
            _ if !rack::this_can_run() => "Choose which device runs the rack. This computer cannot: Vade is published for Linux on arm64 only.".to_string(),
            _ => "Choose which device runs the rack.".to_string(),
        };
        let net = column![
            label("NETWORK"),
            word(if self.tailscale { "( ) Local" } else { "(•) Local" }, !self.tailscale, 1.0, pal, Msg::Net(false)),
            match &self.tailscale_here {
                Some(ip) => word(format!("{} Tailscale  ·  also from elsewhere (this computer is {ip} in your tailnet)", if self.tailscale { "(•)" } else { "( )" }), self.tailscale, 1.0, pal, Msg::Net(true)),
                None => text("( ) Tailscale  ·  not connected on this computer").font(MONO).size(WORD).color(rgb(pal.faint, 1.0)).into(),
            },
            text(if self.tailscale { "Local while this computer is in the rack's local network, Tailscale when it is not: then the device that runs the rack is reached over Tailscale, and the others through it. That device must be in your tailnet. Setup › Network changes this later." } else { "This computer reaches every device at its address in the local network; elsewhere it cannot reach the rack. Setup › Network changes this later." }).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0)),
        ]
        .spacing(5)
        .width(width);
        let sparks = self.roles.values().filter(|k| **k == Kind::Spark).count();
        let ready = head.is_some_and(|f| self.may_run(f).is_ok()) && sparks > 0;
        let mut foot = row![act("Back", false, 1.0, pal, Some(Msg::Back)), act("Save and go on", true, 1.0, pal, ready.then_some(Msg::Save))].spacing(10).align_y(Alignment::Center);
        if sparks == 0 {
            foot = foot.push(text("A rack needs at least one Spark.").font(SANS).size(SMALL).color(rgb(pal.muted, 1.0)));
        }
        let mut body = column![
            self.steps(),
            Space::with_height(6),
            text("Say what each device is").font(MONO).size(look::TITLE).color(rgb(pal.sel, 1.0)),
            Space::with_height(4),
            container(column![label("DEVICES"), rows].spacing(8)).width(width),
            text(why).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0)).width(width),
            net,
            Space::with_height(4),
            foot,
        ]
        .spacing(7)
        .align_x(Alignment::Center)
        .width(Length::Fill);
        if let Some(note) = &self.note {
            body = body.push(text(note.as_str()).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0)).width(width));
        }
        container(scrollable(body).height(Length::Fill)).width(Length::Fill).height(rect.h).into()
    }

    fn prepare_view(&self) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        let rect = self.search_rect();
        let width = rect.w.min(900.0);
        let label = |s: &'static str| text(s).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0));
        let news = self.news();
        let installable = self.installable();
        let serving = self.serving_sparks();
        let mut rows = column![].spacing(6);
        // Orbit itself on this computer: its version, a newer one, or why it cannot look.
        let (orbit_says, orbit_act): (String, Element<'_, Msg>) = match (&self.app_update, &self.app_why) {
            (Some(v), _) => (format!("Orbit {} · {v} is out", env!("CARGO_PKG_VERSION")), act("↑  Update Orbit", true, 1.0, pal, Some(Msg::UpdateApp))),
            (None, Some(why)) => (format!("Orbit {} · {why}", env!("CARGO_PKG_VERSION")), again(updates::looking() || self.just_asked("updates"), self.field.time(), pal, Some(Msg::UpdatesLook))),
            (None, None) => (format!("Orbit {} · up to date", env!("CARGO_PKG_VERSION")), again(updates::looking() || self.just_asked("updates"), self.field.time(), pal, Some(Msg::UpdatesLook))),
        };
        rows = rows.push(container(row![text(orbit_says).font(MONO).size(SMALL).color(rgb(if self.app_update.is_some() { pal.sel } else { pal.muted }, 1.0)).width(Length::Fill), orbit_act].spacing(12).align_y(Alignment::Center)).width(width).padding([4, 14]));
        // Everything that can be installed from here, at once.
        // And every Spark that needs a restart after its updates, at once.
        let restartable = self.restartable();
        // "All" are the Sparks free to update now; those a model uses wait (their own button says why).
        let free = installable.iter().filter(|a| !serving.contains(a)).count();
        let update_all = free > 1 || (free > 0 && self.app_update.is_some());
        let vade_free = if self.vade_blocked().is_none() { self.vade_behind().len() } else { 0 };
        if update_all || restartable.len() > 1 || vade_free > 1 {
            let all = self.armed.as_deref() == Some("update ");
            let restart_all = self.armed.as_deref() == Some("restart ");
            let mut head = row![label("UPDATES AVAILABLE"), Space::with_width(Length::Fill)].spacing(10).align_y(Alignment::Center);
            if restartable.len() > 1 {
                head = head.push(look::sure(&format!("↻  Restart all · {} Sparks", restartable.len()), restart_all, pal, Some(Msg::RestartSparks(String::new()))));
            }
            if vade_free > 1 {
                head = head.push(look::sure(&format!("↑  Vade on all · {vade_free}"), self.armed.as_deref() == Some("vade "), pal, Some(Msg::UpdateVade(String::new()))));
            }
            if update_all {
                let words = format!("↑  Update all · {free} device{}", if free == 1 { "" } else { "s" });
                head = head.push(look::sure(&words, all, pal, Some(Msg::UpdateDevice(String::new()))));
            }
            rows = rows.push(head.width(width));
            if all {
                rows = rows.push(text("Click again: each Spark installs its pending system updates in the background (its helper does it). A running model is not safe to use while its Spark updates, so stop it first.").font(SANS).size(SMALL).color(rgb(pal.text, 1.0)).width(width));
            }
            if self.armed.as_deref().is_some_and(|a| a.starts_with("vade ")) {
                rows = rows.push(text(self.upgrade_words()).font(SANS).size(SMALL).color(rgb(pal.text, 1.0)).width(width));
            }
            if restart_all {
                rows = rows.push(text("Click again: these Sparks restart at the same time and are back in a minute or two. Sparks running the model are left out.").font(SANS).size(SMALL).color(rgb(pal.text, 1.0)).width(width));
            }
        }
        for p in &self.preps {
            let kind = match p.device.kind.as_str() {
                "spark" => Kind::Spark,
                "storage" => Kind::Storage,
                "switch" => Kind::Switch,
                _ => Kind::Computer,
            };
            let key = if p.fingerprint.is_empty() { String::new() } else { format!("key {}…", p.fingerprint.chars().take(22).collect::<String>()) };
            let (state, colour) = match &p.state {
                State::Checking => ("looking…".to_string(), pal.muted),
                State::NeedsLogin => ("needs your login once".to_string(), pal.text),
                State::Offline => ("offline · switched off or not on the network".to_string(), pal.muted),
                State::Working(step) => (format!("{step}…"), pal.text),
                State::Ready => ("ready".to_string(), pal.ink3),
                State::Failed(why) => (why.clone(), pal.text),
                State::Skipped(why) => (why.clone(), pal.faint),
            };
            let facts = if p.state == State::Ready {
                // The rest (machine, driver, graphics card) is in the device's own frame: click it above.
                // Vade's version as Orbit's look at Vade knows it now (it looks again after an
                // update), else as this page found it.
                let vade = self.vade_on(&p.device.address).or_else(|| p.fact("vade").map(str::to_string));
                let mut parts = vec![vade.map(|v| v.split(" (").next().unwrap_or(&v).to_string()).unwrap_or_else(|| "no Vade yet".into())];
                if let Some(disk) = p.fact("disk") {
                    parts.push(format!("{disk} GB free"));
                }
                // Vade keeps prompts it has read on the Spark's disk, to read them back fast.
                if let Some(saved) = p.fact("prompts").filter(|n| n.parse::<u64>().is_ok_and(|n| n > 0)) {
                    parts.push(match p.fact("prompts_limit") {
                        Some(limit) if over_limit(saved, limit) => format!("{saved} GB of saved prompts, over Vade's {limit} GB"),
                        _ => format!("{saved} GB of saved prompts"),
                    });
                }
                if p.device.kind == "switch" || p.device.kind == "storage" {
                    parts = [p.fact("system"), p.fact("machine")].into_iter().flatten().filter(|f| !f.is_empty()).map(str::to_string).collect();
                    if let (true, Some(disk)) = (p.device.kind == "storage", p.fact("disk")) {
                        parts.push(format!("{disk} GB free"));
                    }
                }
                format!("{} · {}", parts.join(" · "), if p.device.own.is_empty() { format!("login {}", p.device.user) } else { format!("own access ({})", p.device.own) })
            } else if p.trusted == Trust::Same {
                format!("{key} · already trusted")
            } else {
                key
            };
            let on = p.state == State::Ready;
            let name = if p.device.name.is_empty() { p.device.address.clone() } else { p.device.name.clone() };
            // What waits to be updated there, and the button that installs it where the app can.
            let waits = news.get(&p.device.address).cloned().unwrap_or_default();
            let mut info = column![text(state).font(MONO).size(WORD).color(rgb(colour, 1.0)), text(facts).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0))].width(Length::Fill);
            if let Some(v) = self.orbits.get(&p.device.address) {
                info = info.push(text(format!("Orbit {v} installed there")).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0)));
            }
            let switch_run = self.switch_up.as_ref().filter(|(ip, ..)| *ip == p.device.address).map(|(_, r, _)| r.lock().unwrap().clone());
            let installing_here = self.installs.get(&p.device.address).is_some_and(|i| i.ended.is_none()) || switch_run.as_ref().is_some_and(|r| r.ended.is_none());
            if !waits.is_empty() && !installing_here {
                // A click unfolds what waits there, one line per package.
                let lines = self.update_lines(&p.device.address);
                let open = self.unfolded.contains(&p.device.address);
                let said = text(format!("↑ {}  {}", waits.join(" · "), if lines.is_empty() { "" } else if open { "▴" } else { "▾" })).font(MONO).size(SMALL).color(rgb(pal.sel, 1.0));
                if lines.is_empty() {
                    info = info.push(said);
                } else {
                    info = info.push(mouse_area(said).on_press(Msg::UpdatesUnfold(p.device.address.clone())).interaction(mouse::Interaction::Pointer));
                }
            }
            // System updates installing there: how far they have come, and their log to unfold.
            let mut log_box: Option<Element<'_, Msg>> = None;
            // Orbit being updated there (or just updated): the job's newest line, its output to unfold.
            let orbit_job = self.orbit_updating.as_ref().filter(|(ip, _)| *ip == p.device.address).and_then(|(_, v)| self.ran.of_kind("orbit-update").map(|j| (v.clone(), j.clone())));
            let orbit_end = self.orbit_done.as_ref().filter(|(ip, ..)| *ip == p.device.address);
            if orbit_job.is_some() || orbit_end.is_some() {
                let log_key = format!("orbit-log {}", p.device.address);
                let open = self.unfolded.contains(&log_key);
                let toggle = |words: String, colour| mouse_area(text(format!("{words}  {}", if open { "log ▴" } else { "log ▾" })).font(MONO).size(SMALL).color(rgb(colour, 1.0))).on_press(Msg::UpdatesUnfold(log_key.clone())).interaction(mouse::Interaction::Pointer);
                let lines: Vec<String> = self.ran.of_kind("orbit-update").map(|j| j.lines.iter().filter(|l| !l.starts_with("orbit-app-exit")).cloned().collect()).unwrap_or_default();
                match (&orbit_job, orbit_end) {
                    (Some((v, j)), _) => {
                        info = info.push(toggle(format!("Updating Orbit to {v}{}", dots(self.field.time())), pal.sel));
                        if let Some(last) = j.lines.iter().rev().find(|l| !l.trim().is_empty() && !l.starts_with("orbit-app-exit")) {
                            info = info.push(text(last.chars().take(90).collect::<String>()).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0)));
                        }
                    }
                    (None, Some((_, words, ok, _))) => info = info.push(toggle(words.clone(), if *ok { pal.ink3 } else { pal.text })),
                    _ => {}
                }
                if open && !lines.is_empty() {
                    let mut out = column![].spacing(1);
                    for l in lines {
                        out = out.push(text(l).font(MONO).size(SMALL).color(rgb(pal.text, 0.85)));
                    }
                    log_box = Some(container(scrollable(out).height(160).anchor_bottom()).width(Length::Fill).padding([8, 12]).style(move |_| boxed(pal, false)).into());
                }
            }
            if let Some(i) = self.installs.get(&p.device.address) {
                let c = i.care.lock().unwrap().clone();
                let last = c.log.iter().rev().find(|l| !l.starts_with("exit=") && !l.trim().is_empty()).cloned().unwrap_or_default();
                let log_key = format!("log {}", p.device.address);
                let open = self.unfolded.contains(&log_key);
                let toggle = |words: String, colour| mouse_area(text(format!("{words}  {}", if open { "log ▴" } else { "log ▾" })).font(MONO).size(SMALL).color(rgb(colour, 1.0))).on_press(Msg::UpdatesUnfold(log_key.clone())).interaction(mouse::Interaction::Pointer);
                match i.ended {
                    None => {
                        let n = i.packages.max(1) as f32;
                        let f = ((c.unpacked + c.set_up) as f32 / (2.0 * n)).clamp(0.0, 1.0);
                        let words = if c.unpacked == 0 { "getting the packages…".to_string() } else { format!("{} of {} packages set up", c.set_up.min(i.packages.max(c.set_up)), i.packages.max(c.set_up)) };
                        info = info.push(row![bar(f.max(0.02), 160.0, pal), toggle(words, pal.sel)].spacing(10).align_y(Alignment::Center));
                        if !last.is_empty() {
                            info = info.push(text(last.chars().take(90).collect::<String>()).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0)));
                        }
                    }
                    Some((true, _)) => info = info.push(toggle(if c.restart_needed { "Updates installed · restart it to use them".into() } else { "Updates installed".into() }, pal.ink3)),
                    Some((false, _)) => info = info.push(toggle(format!("The update did not finish: {}", c.said.clone().filter(|s| !s.starts_with("started")).unwrap_or(last)), pal.text)),
                }
                if open {
                    let mut lines = column![].spacing(1);
                    for l in c.log.iter().chain(c.out.iter().skip(1).filter(|_| c.log.is_empty())) {
                        lines = lines.push(text(l.clone()).font(MONO).size(SMALL).color(rgb(pal.text, 0.85)));
                    }
                    log_box = Some(container(scrollable(lines).height(180).anchor_bottom()).width(Length::Fill).padding([8, 12]).style(move |_| boxed(pal, false)).into());
                }
            }
            // A switch being updated: its newest line, and its whole log to unfold.
            if let Some(r) = &switch_run {
                let log_key = format!("log {}", p.device.address);
                let open = self.unfolded.contains(&log_key);
                let toggle = |words: String, colour| mouse_area(text(format!("{words}  {}", if open { "log ▴" } else { "log ▾" })).font(MONO).size(SMALL).color(rgb(colour, 1.0))).on_press(Msg::UpdatesUnfold(log_key.clone())).interaction(mouse::Interaction::Pointer);
                let last = r.lines.last().map(|l| l.split_once("  ").map(|(_, w)| w).unwrap_or(l).to_string()).unwrap_or_default();
                match r.ended {
                    None => {
                        info = info.push(toggle(format!("Updating the switch{}", dots(self.field.time())), pal.sel));
                        if !last.is_empty() {
                            info = info.push(text(last.chars().take(90).collect::<String>()).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0)));
                        }
                    }
                    Some(true) => info = info.push(toggle(last, pal.ink3)),
                    Some(false) => info = info.push(toggle(format!("The update did not finish: {}", last.trim_start_matches("Stopped: ")), pal.text)),
                }
                if open {
                    let mut lines = column![].spacing(1);
                    for l in &r.lines {
                        lines = lines.push(text(l.clone()).font(MONO).size(SMALL).color(rgb(pal.text, 0.85)));
                    }
                    log_box = Some(container(scrollable(lines).height(180).anchor_bottom()).width(Length::Fill).padding([8, 12]).style(move |_| boxed(pal, false)).into());
                }
            }
            let switch_waits = p.device.kind == "switch" && waits.iter().any(|w| w.starts_with("RouterOS ") || w.starts_with("RouterBOOT "));
            if switch_waits && self.armed.as_deref() == Some(format!("switch {}", p.device.address).as_str()) {
                info = info.push(text("Click again: Orbit downloads the new RouterOS from MikroTik, copies it onto the switch and restarts it, then once more for its boot firmware. The rack's network is away for about two minutes each time.").font(SANS).size(SMALL).color(rgb(pal.text, 1.0)));
            }
            // Unfolded: under the whole row, the package (or system) and its change, a line each.
            let unfolded: Option<Element<'_, Msg>> = (!waits.is_empty() && !installing_here && self.unfolded.contains(&p.device.address)).then(|| {
                let mut list = column![].spacing(3);
                for l in self.update_lines(&p.device.address) {
                    let (what, change) = l.split_once(' ').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((l.clone(), String::new()));
                    let security = change.ends_with("· security");
                    list = list.push(row![text(what).font(MONO).size(SMALL).color(rgb(pal.text, 1.0)).width(280), text(change).font(MONO).size(SMALL).color(rgb(if security { pal.sel } else { pal.muted }, 1.0)).width(Length::Fill)].spacing(12));
                }
                container(list).padding(iced::Padding { top: 6.0, left: 290.0, right: 0.0, bottom: 6.0 }).into()
            });
            let key = format!("update {}", p.device.address);
            let orbit_key = format!("orbit on {}", p.device.address);
            // An older Orbit there comes first; its system updates keep their own button below it.
            let orbit_ = waits.iter().any(|w| w.starts_with("Orbit ") && w.contains("is out")).then(|| look::sure("↑  Orbit", self.armed.as_deref() == Some(orbit_key.as_str()), pal, (!self.ran.busy()).then(|| Msg::UpdateOrbitOn(p.device.address.clone()))));
            let installing = self.busy_word(&p.device).filter(|w| w.starts_with("installing"));
            let also = installing.is_some() || installable.contains(&p.device.address);
            let button_: Element<'_, Msg> = if let Some(word_) = installing {
                text(word_).font(MONO).size(SMALL).color(rgb(pal.sel, 1.0)).into()
            } else if installable.contains(&p.device.address) && serving.contains(&p.device.address) {
                // It waits while a model runs there; the pointer on it says so.
                let model = self.ran.status.as_ref().map(|s| bar::title(&s.model)).filter(|m| !m.is_empty()).unwrap_or_else(|| "A model".to_string());
                look::tip(act("↑  Update", false, 1.0, pal, None::<Msg>), format!("{model} is running on it right now.\nStop the model on Models, then update."), pal)
            } else if installable.contains(&p.device.address) {
                look::sure("↑  Update", self.armed.as_deref() == Some(key.as_str()), pal, Some(Msg::UpdateDevice(p.device.address.clone())))
            } else if restartable.contains(&p.device.address) {
                look::sure("↻  Restart", self.armed.as_deref() == Some(format!("restart {}", p.device.address).as_str()), pal, Some(Msg::RestartSparks(p.device.address.clone())))
            } else if serving.contains(&p.device.address) && waits.iter().any(|w| w == "needs a restart") {
                look::tip(act("↻  Restart", false, 1.0, pal, None::<Msg>), self.in_use_words("restart it"), pal)
            } else if let Some(why) = self.vade_blocked().filter(|_| waits.iter().any(|w| w.starts_with("Vade "))) {
                look::tip(act("↑  Vade", false, 1.0, pal, None::<Msg>), why, pal)
            } else if waits.iter().any(|w| w.starts_with("Vade ")) {
                look::sure("↑  Vade", self.armed.as_deref() == Some(format!("vade {}", p.device.address).as_str()), pal, Some(Msg::UpdateVade(p.device.address.clone())))
            } else if switch_run.as_ref().is_some_and(|r| r.ended.is_none()) {
                text("updating…").font(MONO).size(SMALL).color(rgb(pal.sel, 1.0)).into()
            } else if let (true, Some(why)) = (switch_waits, self.switch_held()) {
                look::tip(act("↑  Update", false, 1.0, pal, None::<Msg>), why, pal)
            } else if switch_waits {
                look::sure("↑  Update", self.armed.as_deref() == Some(format!("switch {}", p.device.address).as_str()), pal, Some(Msg::UpdateSwitch(p.device.address.clone())))
            } else if waits.iter().any(|w| w.contains("system update")) && p.device.kind == "spark" {
                act("Install the helper first", false, 1.0, pal, Some(Msg::Device(p.device.address.clone())))
            } else {
                Space::new(0, 0).into()
            };
            let button_: Element<'_, Msg> = match orbit_ {
                Some(o) if also => column![o, button_].spacing(4).align_x(Alignment::End).into(),
                Some(o) => o,
                None => button_,
            };
            let line = row![
                canvas(Icon { kind: Shape::of(kind, &p.device.name, p.device.this, &p.device.drawing), pal, shown: 1.0, lit: on, outline: false, left: false }).width(62).height(28),
                column![text(name).font(MONO).size(BODY).color(rgb(pal.text, 1.0)), text(p.device.address.as_str()).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0))].width(200),
                info,
                button_,
            ]
            .spacing(14)
            .align_y(Alignment::Center);
            let mut line = column![line];
            if let Some(list) = unfolded {
                line = line.push(list);
            }
            if let Some(log) = log_box {
                line = line.push(container(log).padding(iced::Padding { top: 2.0, left: 0.0, right: 0.0, bottom: 6.0 }));
            }
            rows = rows.push(container(line).width(width).padding([4, 14]).style(move |_| boxed(pal, on)));
        }
        let waiting = self.preps.iter().filter(|p| matches!(p.state, State::NeedsLogin | State::Failed(_)) && !p.fingerprint.is_empty() && p.trusted != Trust::Different).count();
        let busy = self.preps.iter().any(|p| matches!(p.state, State::Checking | State::Working(_)));
        let sparks_ready = self.preps.iter().filter(|p| p.device.kind == "spark").all(|p| p.state == State::Ready || p.device.this) && self.preps.iter().any(|p| p.device.kind == "spark");
        let field = move |_: &Theme, status: text_input::Status| text_input::Style {
            background: Background::Color(rgb(pal.bg, 0.72)),
            border: Border { color: rgb(if matches!(status, text_input::Status::Focused) { pal.ink3 } else { pal.ink1 }, 1.0), width: 1.0, radius: RADIUS.into() },
            icon: rgb(pal.muted, 1.0),
            placeholder: rgb(pal.faint, 1.0),
            value: rgb(pal.text, 1.0),
            selection: rgb(pal.ink2, 1.0),
        };
        let mut body = column![container(rows).width(width)].spacing(7).align_x(Alignment::Center).width(Length::Fill);
        if waiting > 0 && !busy {
            let many = if waiting == 1 { "1 device".to_string() } else { format!("{waiting} devices") };
            body = body.push(
                column![
                    label("YOUR LOGIN, ONCE"),
                    text(format!("{many} still need{} a login. Type it: the app adds its own key there and looks the device over. The password is used once and is not kept.", if waiting == 1 { "s" } else { "" }))
                        .font(SANS)
                        .size(SMALL)
                        .color(rgb(pal.muted, 1.0)),
                    row![
                        text_input("login", &self.user).on_input(Msg::User).font(MONO).size(WORD).padding([7, 10]).width(180).style(field),
                        text_input("password", &self.password).secure(true).on_input(Msg::Password).on_submit(Msg::Login).font(MONO).size(WORD).padding([7, 10]).width(240).style(field),
                        act(format!("Prepare {many}"), true, 1.0, pal, (!self.password.is_empty() && !self.user.is_empty()).then_some(Msg::Login)),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                ]
                .spacing(7)
                .width(width),
            );
        }
        // A device that takes keys only has no password to type: the app uses the access this
        // computer already has to it, once, to add its own key.
        if waiting > 0 && !busy {
            body = body.push(
                column![
                    text("No password on a device, only keys? If this computer can already log in to it, the app uses that once to add its own key.").font(SANS).size(SMALL).color(rgb(pal.muted, 1.0)),
                    act("Use this computer's own access", false, 1.0, pal, Some(Msg::OwnAccess)),
                ]
                .spacing(7)
                .width(width),
            );
        }
        body = body.push(Space::with_height(4));
        body = body.push(row![act("Back", false, 1.0, pal, Some(Msg::Back)), again(self.devices_looking(), self.field.time(), pal, (!busy).then_some(Msg::LookAgain)), act("Go on", true, 1.0, pal, (sparks_ready && !busy).then_some(Msg::GoOn))].spacing(10));
        if let Some(note) = &self.note {
            body = body.push(text(note.as_str()).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0)).width(width));
        }
        // Taking Orbit away again: seldom wanted, so a quiet line at the foot, once the rack is set up.
        if self.rack.is_some() {
            let remove = button(text("Remove Orbit from the rack…").font(MONO).size(SMALL)).padding(0).on_press(Msg::Go(Scene::Uninstall)).style(move |_, status| button::Style {
                background: None,
                text_color: rgb(if matches!(status, button::Status::Hovered) { pal.sel } else { pal.faint }, 1.0),
                ..button::Style::default()
            });
            body = body.push(Space::with_height(14)).push(remove).push(Space::with_height(10));
        }
        container(scrollable(body).height(Length::Fill)).width(Length::Fill).height(rect.h).into()
    }

    /// The rack as declared can be saved: a Spark is in it and the chosen head may run it.
    fn declare_ready(&self) -> bool {
        let head = self.chosen().into_iter().find(|f| f.ip == self.head);
        head.is_some_and(|f| self.may_run(f).is_ok()) && self.roles.values().any(|k| *k == Kind::Spark)
    }

    /// Every Spark is prepared and nothing is under way.
    fn prepared(&self) -> bool {
        let sparks = || self.preps.iter().filter(|p| p.device.kind == "spark");
        sparks().next().is_some() && sparks().all(|p| p.state == State::Ready || p.device.this) && !self.preps.iter().any(|p| matches!(p.state, State::Checking | State::Working(_)))
    }

    /// Vade is on every device and the head reaches every Spark.
    fn engine_ready(&self) -> bool {
        use engine::{Access, State as Vade};
        let v = &self.vade;
        let have = |s: &Vade| matches!(s, Vade::Current | Vade::Old);
        let settled = !v.nodes.iter().any(|n| n.access == Access::Checking) && v.granting.is_none();
        settled && !v.nodes.is_empty() && v.head_state.as_ref().is_none_or(have) && v.nodes.iter().all(|n| have(&n.state) && (matches!(n.access, Access::Yes(_)) || v.head.as_ref().is_some_and(|h| h.address == n.device.address)))
    }

    fn run_view(&self) -> Element<'_, Msg> {
        use run::{Held, KNOWN};
        let pal = self.field.palette().content();
        let rect = self.search_rect();
        let width = rect.w.min(1060.0);
        let label = |s: &'static str| text(s).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0));
        let small = |s: String| text(s).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0));
        let v = &self.ran;
        let total = self.reach.len();
        let time = self.field.time();
        // Side by side in a wide window, one above the other in a narrow one.
        let narrow = self.size.width < 1040.0;

        // The models: one row each, with where its weights are, under who made them.
        let mut models = column![label("MODELS")].spacing(8).width(if narrow { Length::Fill } else { Length::Fixed(400.0) });
        // Each maker's rows, and what stands on its line when they are folded away.
        let mut makers: Vec<Maker<'_>> = vec![];
        for (i, k) in KNOWN.iter().enumerate() {
            let on = i == self.model;
            // Copies Vade starts from: checked ones, and complete ones it has not hashed.
            let there = self.reach.iter().filter(|r| self.usable_at(&r.device.address, i)).count();
            let stored = v.sources.get(i).is_some_and(|s| s.iter().any(|src| !self.reach.iter().any(|r| r.name == src.ssh)));
            let copied = 0;
            let fits = k.sparks.iter().any(|n| *n <= total && *n <= there);
            // A job about this model (this Orbit's, or one on the head another started): what it does now.
            let doing = v
                .running_jobs()
                .filter(|j| j.model == Some(i))
                .map(|j| (j.kind.clone(), j.lines.clone()))
                .chain(v.head_jobs.iter().filter(|h| !v.jobs.iter().any(|j| j.base == h.base) && (h.label.contains(k.title) || h.label.contains(k.repo))).map(|h| (h.kind.clone(), vec![h.label.clone(), h.last.clone()])))
                .next()
                .map(|(kind, lines)| {
                    let word = match kind.as_str() {
                        "copy" => "copying",
                        "pull" => "downloading",
                        "store" | "store-pull" => "downloading into storage",
                        "start" => "starting",
                        "plan" => "asking Vade",
                        _ => "working",
                    };
                    let done = if lines.iter().any(|l| l.starts_with("Vade checks")) { Some("checking".to_string()) } else { None };
                    match (done, run::progress(&lines, k.gb)) {
                        (Some(c), _) => format!("{c}{}", dots(time)),
                        (None, Some(p)) => format!("{word} · {:.0} %", p * 100.0),
                        (None, None) => format!("{word}{}", dots(time)),
                    }
                });
            let (place, colour) = if let Some(d) = doing {
                (d, pal.sel)
            } else if v.checking {
                (format!("looking{}", dots(time)), pal.muted)
            } else if fits {
                (if there == total { "on every Spark".to_string() } else { format!("on {there} of {total} Sparks") }, pal.ink3)
            } else if there > 0 || copied > 0 {
                // A copy Vade has not checked yet counts as there, said so.
                let all = there + copied;
                (format!("on {all} of {total} Sparks{}", if copied > 0 { " · not checked yet" } else { "" }), pal.muted)
            } else if stored {
                ("in storage".to_string(), pal.muted)
            } else {
                ("not here yet".to_string(), pal.faint)
            };
            let running = v.status.as_ref().is_some_and(|s| v.running() && s.model == k.name());
            let said = if running { Some(format!("{} running", k.title)) } else if colour == pal.sel { Some(format!("{} {place}", k.title)) } else if on { Some(format!("{} chosen", k.title)) } else { None };
            let body = column![
                row![text(k.title).font(MONO).size(BODY).color(rgb(if on { pal.sel } else { pal.text }, 1.0)), Space::with_width(Length::Fill), text(if running { "running".to_string() } else { format!("{} GB", k.gb) }).font(MONO).size(SMALL).color(rgb(if running { pal.ink3 } else { pal.muted }, 1.0))].align_y(Alignment::Center),
                text(place).font(MONO).size(SMALL).color(rgb(colour, 1.0)),
            ]
            .spacing(3);
            let row_: Element<'_, Msg> = button(container(body).width(Length::Fill).padding([9, 14]).style(move |_| boxed(pal, on))).padding(0).on_press(Msg::Model(i)).style(|_, _| button::Style::default()).into();
            match makers.iter_mut().find(|(m, _, _)| *m == k.maker()) {
                Some((_, rows, says)) => {
                    rows.push(row_);
                    says.extend(said);
                }
                None => makers.push((k.maker(), vec![row_], said.into_iter().collect())),
            }
        }
        for (maker, rows, says) in makers {
            let folded = self.folded.contains(maker);
            let n = rows.len();
            let after = if folded && !says.is_empty() { says.join(" · ") } else { format!("{n} model{}", if n == 1 { "" } else { "s" }) };
            let head = row![
                text(format!("{} {}", if folded { "▸" } else { "▾" }, maker.to_uppercase())).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0)),
                Space::with_width(Length::Fill),
                text(after).font(MONO).size(SMALL).color(rgb(if folded && !says.is_empty() { pal.sel } else { pal.muted }, 1.0)),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            let hover = move |_: &iced::Theme, status: button::Status| button::Style { background: matches!(status, button::Status::Hovered).then(|| Background::Color(rgb(pal.sel, 0.08))), border: Border { radius: 6.0.into(), ..Border::default() }, ..button::Style::default() };
            models = models.push(button(head).width(Length::Fill).padding([4, 6]).on_press(Msg::Maker(maker)).style(hover));
            if !folded {
                for r in rows {
                    models = models.push(r);
                }
            }
        }

        if !v.unasked.is_empty() && !v.checking {
            let names: Vec<String> = self.reach.iter().filter(|r| v.unasked.contains(&r.device.address)).map(|r| r.device.name.clone()).collect();
            models = models.push(row![
                small(format!("{} did not answer just now: what {} held before is shown.", names.join(", "), if names.len() == 1 { "it" } else { "they" })).width(Length::Fill),
                again(v.checking || self.just_asked("run"), self.field.time(), pal, Some(Msg::Again)),
            ].spacing(10).align_y(Alignment::Center));
        }
        let k = &KNOWN[self.model];
        let chosen = self.runners();
        let lacking: Vec<&run::Reach> = chosen.iter().filter(|r| !self.usable(r)).collect();
        let words = self.start_words();
        let busy = v.busy();
        let can = self.count > 0 && words.is_some() && !busy;
        let armed = |key: &str| self.armed.as_deref() == Some(key);
        let this_runs = v.status.as_ref().is_some_and(|s| v.running() && s.model == k.name());

        // What runs, as the first thing read.
        let state: Element<'_, Msg> = match &v.status {
            _ if v.checking => text(format!("Asking Vade what is running{}", dots(time))).font(MONO).size(WORD).color(rgb(pal.muted, 1.0)).into(),
            Some(s) if s.ready => column![text(format!("{} is running{}", bar::title(&s.model), if s.copies > 1 { format!(" as {} replicas{}", s.copies, if s.paired { " on pairs" } else { "" }) } else { String::new() })).font(MONO).size(BODY).color(rgb(pal.ink3, 1.0)), text(if s.endpoint.is_empty() { "on the head".to_string() } else { format!("at {} on the head", s.endpoint) }).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0))].spacing(2).into(),
            Some(s) if v.running() => text(format!("{} is {}{}", bar::title(&s.model), s.phase, dots(time))).font(MONO).size(BODY).color(rgb(pal.text, 1.0)).into(),
            Some(_) => text("Nothing is running.").font(MONO).size(WORD).color(rgb(pal.muted, 1.0)).into(),
            None => text(v.error.clone().unwrap_or_default()).font(MONO).size(WORD).color(rgb(pal.text, 1.0)).into(),
        };

        let mut right = column![label("NOW"), state, Space::with_height(10), label("THIS MODEL"), text(k.title).font(MONO).size(look::TITLE).color(rgb(pal.sel, 1.0)), text(format!("{} · {} GB of weights", k.note, k.gb)).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0)), small(k.good.to_string())].spacing(5).width(Length::Fill);

        // On how many Sparks.
        if self.counts().is_empty() {
            right = right.push(small(format!("It runs on {} Sparks; this rack has {total}.", k.sparks.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(" or "))));
        } else if !this_runs {
            let mut counts = row![text("on").font(MONO).size(WORD).color(rgb(pal.muted, 1.0)), Space::with_width(10)].align_y(Alignment::Center);
            for n in self.counts() {
                let on = n == self.count;
                counts = counts.push(button(text(format!("{n}")).font(MONO).size(WORD)).padding([4, 11]).on_press(Msg::Count(n)).style(move |_, status| button::Style {
                    background: Some(Background::Color(rgb(pal.ink1, if on { 0.9 } else { 0.0 }))),
                    text_color: rgb(if on { pal.sel } else if matches!(status, button::Status::Hovered) { pal.ink3 } else { pal.muted }, 1.0),
                    border: Border { color: rgb(pal.ink2, if on { 0.8 } else { 0.35 }), width: 1.0, radius: RADIUS.into() },
                    ..button::Style::default()
                }));
                counts = counts.push(Space::with_width(6));
            }
            counts = counts.push(text(if self.count == 1 { "Spark" } else { "Sparks" }).font(MONO).size(WORD).color(rgb(pal.muted, 1.0)));
            right = right.push(Space::with_height(4)).push(counts);
            // As one server on them, or as a copy on each (Vade's replicas).
            if self.copyable() {
                let mut ways = row![text("as").font(MONO).size(WORD).color(rgb(pal.muted, 1.0)), Space::with_width(10)].align_y(Alignment::Center);
                let choices = [("one", Msg::Copies(false), !self.copies), ("replicas", Msg::Copies(true), self.copies && !self.paired), ("pairs", Msg::Pairs, self.copies && self.paired)];
                for (word, press, on) in choices.into_iter().filter(|(w, ..)| *w != "pairs" || self.pairable()) {
                    ways = ways.push(button(text(word).font(MONO).size(WORD)).padding([4, 11]).on_press(press).style(move |_, status| button::Style {
                        background: Some(Background::Color(rgb(pal.ink1, if on { 0.9 } else { 0.0 }))),
                        text_color: rgb(if on { pal.sel } else if matches!(status, button::Status::Hovered) { pal.ink3 } else { pal.muted }, 1.0),
                        border: Border { color: rgb(pal.ink2, if on { 0.8 } else { 0.35 }), width: 1.0, radius: RADIUS.into() },
                        ..button::Style::default()
                    }));
                    ways = ways.push(Space::with_width(6));
                }
                right = right.push(ways);
            }
            right = right.push(small(self.way_hint()));
            // Which ones, when not all of them: click the Sparks that should run it.
            if self.count < total {
                let mut which = row![].spacing(6).align_y(Alignment::Center);
                // With one of two picked, only the Sparks cabled to it can join it.
                let lone = (self.count == 2 && !self.copies && self.picked.len() == 1).then(|| self.picked[0].clone());
                for r in &self.reach {
                    // While picking, the pick is shown; else the Sparks it would run on.
                    let on = if self.picked.is_empty() { chosen.iter().any(|c| c.device.address == r.device.address) } else { self.picked.contains(&r.device.address) };
                    let apart = lone.as_ref().is_some_and(|p| *p != r.device.address && !self.joined(p, &r.device.address));
                    which = which.push(button(text(r.device.name.clone()).font(MONO).size(SMALL)).padding([4, 9]).on_press(Msg::PickSpark(r.device.address.clone())).style(move |_, status| button::Style {
                        background: Some(Background::Color(rgb(pal.ink1, if on { 0.9 } else { 0.0 }))),
                        text_color: rgb(if on { pal.sel } else if apart { pal.faint } else if matches!(status, button::Status::Hovered) { pal.ink3 } else { pal.muted }, 1.0),
                        border: Border { color: rgb(pal.ink2, if on { 0.8 } else { 0.35 }), width: 1.0, radius: RADIUS.into() },
                        ..button::Style::default()
                    }));
                }
                right = right.push(which.wrap());
                let pairs: Vec<String> = if self.count == 2 && !self.copies && !self.wired.links.is_empty() { self.pairs().iter().map(|(a, b)| format!("{} + {}", a.device.name, b.device.name)).collect() } else { vec![] };
                right = right.push(small(if self.count == 2 && !pairs.is_empty() {
                    let now = chosen.iter().map(|c| c.device.name.clone()).collect::<Vec<_>>().join(" + ");
                    format!("The two must be neighbours on the ring ({}). {}", pairs.join(" · "), match self.picked.len() {
                        2 => format!("Chosen: {now}."),
                        1 => "Now click one of its neighbours.".to_string(),
                        _ => format!("{now} run it unless you click two others."),
                    })
                } else if self.picked.len() == self.count {
                    "These run it.".to_string()
                } else {
                    format!("Click {} to choose them yourself; otherwise the first {} run it.", if self.count == 1 { "a Spark".to_string() } else { format!("{} Sparks", self.count) }, self.count)
                }));
            }
        }

        // The one step forward: get the weights, start, or use what runs.
        let wanted = k.name();
        let command = words.as_ref().map(|w| format!("vade {} --dry-run", w.join(" ")));
        let plan = self.planned.as_ref().filter(|(cmd, _)| Some(cmd) == command.as_ref());
        let plan_fits = plan.is_some_and(|(_, names)| *names == wanted);
        let planning = v.job.as_ref().is_some_and(|j| j.kind == "plan" && j.ok.is_none());
        right = right.push(Space::with_height(8));
        if this_runs {
            right = right.push(row![act("Chat with it", true, 1.0, pal, Some(Msg::Go(Scene::Chat))), look::sure("Stop", armed("stop"), pal, (!busy).then_some(Msg::Stop))].spacing(10));
            if self.copyable() && v.setup.len() < total {
                right = right.push(small("To run it on more Sparks as replicas, stop it, then choose “as replicas” and start it again.".into()));
            }
        } else if v.running() {
            right = right.push(small("Another model is running. Stop it before starting this one.".into()));
            right = right.push(look::sure("Stop the running model", armed("stop"), pal, (!busy).then_some(Msg::Stop)));
        } else if !lacking.is_empty() && !v.checking && self.count > 0 && self.start_prep().is_err() {
            let other = |r: &&&run::Reach| v.held.get(&r.device.address).and_then(|h| h.get(self.model)) == Some(&Held::Other);
            let unchecked: Vec<&str> = lacking.iter().filter(|r| other(r)).map(|r| r.device.name.as_str()).collect();
            let missing: Vec<&str> = lacking.iter().filter(|r| !other(r)).map(|r| r.device.name.as_str()).collect();
            let mut said = vec![];
            if !unchecked.is_empty() {
                said.push(format!("A copy Vade has not checked yet is on {}.", unchecked.join(", ")));
            }
            if !missing.is_empty() {
                said.push(format!("Its weights are not on {} yet.", missing.join(", ")));
            }
            right = right.push(small(format!("{} See Weights below.", said.join(" "))));
        } else {
            // What the start does before it loads, said where the button is.
            if let (false, Ok(Some((_, first)))) = (v.checking, self.start_prep()) {
                right = right.push(small(first));
            }
            right = right.push(if armed("start") { look::sure("Start", true, pal, (can && !v.checking).then_some(Msg::Start)) } else { act(if planning { format!("Asking Vade{}", dots(time)) } else { "Start".to_string() }, true, 1.0, pal, (can && !v.checking && !planning).then_some(Msg::Start)) });
        }

        // The weights: on which Sparks, on the storage box, and the ways to get them there. Also
        // while another model runs (downloading and copying do not touch the running engine).
        if !this_runs && !v.checking {
            right = right.push(Space::with_height(10)).push(label("WEIGHTS"));
            let held = |ip: &str| v.held.get(ip).and_then(|h| h.get(self.model)).copied();
            let sparks_line: Vec<String> = self
                .reach
                .iter()
                .map(|r| format!("{} {}", r.device.name, match held(&r.device.address) {
                    Some(run::Held::Yes) => "✓",
                    Some(run::Held::Other) if self.usable(r) => "✓ copied",
                    // Smaller than the checked copy: a copy that broke off; Start copies it anew.
                    Some(run::Held::Other) => "incomplete",
                    _ => "–",
                }))
                .collect();
            right = right.push(small(format!("On the Sparks: {}", sparks_line.join(" · "))));
            let sources = v.sources.get(self.model).cloned().unwrap_or_default();
            let stores: Vec<rack::Device> = self.rack.as_ref().map(|r| r.device.iter().filter(|d| d.kind == "storage").cloned().collect()).unwrap_or_default();
            let mut store_missing: Vec<rack::Device> = vec![];
            for st in &stores {
                let name = if st.name.is_empty() { st.address.clone() } else { st.name.clone() };
                if st.models.is_empty() || st.ssh.is_empty() {
                    right = right.push(small(format!("{name}: no model folder set yet. Click {name} above to set it.")));
                } else if sources.iter().any(|s| s.name == name && !s.dir.starts_with("models/")) {
                    right = right.push(small(format!("On {name}: yes, in {}/{}", st.models.trim_end_matches('/'), k.repo)));
                } else {
                    right = right.push(small(format!("On {name}: not in {} yet", st.models.trim_end_matches('/'))));
                    store_missing.push(st.clone());
                }
            }
            if stores.is_empty() {
                right = right.push(small("No storage box in the rack: the Sparks download it themselves.".into()));
            }
            // The buttons: over the fast cables from a Spark that holds it (much quicker), copy from the
            // storage box, download onto a Spark, download into the storage folder.
            let lacking_all: Vec<&run::Reach> = self.reach.iter().filter(|r| held(&r.device.address) != Some(run::Held::Yes)).collect();
            let missing: Vec<&run::Reach> = self.reach.iter().filter(|r| !self.usable(r)).collect();
            let spark_holder = self.reach.iter().any(|r| self.usable(r));
            if self.reach.iter().any(|r| held(&r.device.address) == Some(run::Held::Other) && self.usable(r)) {
                right = right.push(small("“copied”: the files are there and Vade starts from them; it has not hashed them against its pinned revision. That is optional.".into()));
            }
            if self.reach.iter().any(|r| held(&r.device.address) == Some(run::Held::Other) && !self.usable(r)) {
                right = right.push(small("“incomplete”: a copy that broke off. Get it there again (or just Start): it is copied anew.".into()));
            }
            // One line: where to, from where, and the one button. The best way comes first: over the
            // fast cables from a Spark that has it, then the storage box, then a download.
            let from = sources.iter().find(|s| !s.dir.starts_with("models/"));
            // The Spark a copy over the cables starts from: one Vade has checked, else any copy.
            // The Spark a copy over the cables starts from: the one the copy itself would pick.
            let holder = self.cable_plan("").map(|(from, _, _)| from.device.name).or_else(|| self.reach.iter().find(|r| self.usable(r)).map(|r| r.device.name.clone()));
            let (targets, ways) = self.get_choices(&missing, &store_missing, holder.filter(|_| spark_holder), from.map(|f| f.name.clone()));
            let mut gets = column![].spacing(8);
            if !targets.is_empty() {
                let to = targets.iter().find(|t| t.key == self.get_to).or(targets.first()).cloned();
                let ways_here: Vec<Choice> = to.as_ref().and_then(|t| ways.get(&t.key).cloned()).unwrap_or_default();
                let way = ways_here.iter().find(|w| w.key == self.get_from).or(ways_here.first()).cloned();
                let job = match (&to, &way) {
                    (Some(t), Some(w)) => Some(get_job(&t.key, &w.key)),
                    _ => None,
                };
                let pick = |options: Vec<Choice>, chosen: Option<Choice>, msg: fn(Choice) -> Msg| {
                    pick_list(options, chosen, msg).font(MONO).text_size(SMALL).padding([7, 10]).style(move |_, status| pick_list::Style {
                        text_color: rgb(pal.text, 1.0),
                        placeholder_color: rgb(pal.muted, 1.0),
                        handle_color: rgb(pal.ink3, 1.0),
                        background: Background::Color(rgb(pal.bg, 0.72)),
                        border: Border { color: rgb(if matches!(status, pick_list::Status::Hovered | pick_list::Status::Opened) { pal.ink3 } else { pal.ink1 }, 1.0), width: 1.0, radius: RADIUS.into() },
                    }).menu_style(move |_| iced::overlay::menu::Style {
                        background: Background::Color(rgb(pal.bg, 0.98)),
                        border: Border { color: rgb(pal.ink2, 1.0), width: 1.0, radius: RADIUS.into() },
                        text_color: rgb(pal.text, 1.0),
                        selected_text_color: rgb(pal.bg, 1.0),
                        selected_background: Background::Color(rgb(pal.sel, 1.0)),
                    })
                };
                let go: Element<'_, Msg> = match &job {
                    Some(j) => look::sure("Get it", armed(j), pal, (!busy).then(|| Msg::GetGo(j.clone()))),
                    None => Space::new(0, 0).into(),
                };
                gets = gets.push(row![small("Get it to".into()), pick(targets, to, Msg::GetTo), small("from".into()), pick(ways_here, way, Msg::GetFrom), go].spacing(10).align_y(Alignment::Center).wrap());
            }
            // Copies Vade has not checked: started from as they are; checked all at once when wanted.
            let unchecked = self.reach.iter().filter(|r| held(&r.device.address) == Some(run::Held::Other) && self.usable(r)).count();
            if unchecked > 0 {
                gets = gets.push(row![look::sure(format!("Check all {unchecked}"), armed("check-all"), pal, (!busy).then_some(Msg::CheckAll)), small("optional: Vade hashes every file of the copies it has not checked".into())].spacing(10).align_y(Alignment::Center));
            }
            let _ = lacking_all;
            // Taking it off Sparks to make room: all that hold it, or one; not where it runs.
            let holders = self.holders();
            if !holders.is_empty() {
                let mut options: Vec<Choice> = vec![];
                if holders.len() > 1 {
                    options.push(Choice { key: "all".into(), label: format!("all {} that hold it", holders.len()) });
                }
                options.extend(holders.iter().map(|r| Choice { key: r.device.address.clone(), label: r.device.name.clone() }));
                let chosen_rm = options.iter().find(|o| o.key == self.remove_from).or(options.first()).cloned();
                let key = chosen_rm.as_ref().map(|c| c.key.clone()).unwrap_or_default();
                let pick = pick_list(options, chosen_rm, Msg::RemoveFrom).font(MONO).text_size(SMALL).padding([7, 10]).style(move |_, status| pick_list::Style {
                    text_color: rgb(pal.text, 1.0),
                    placeholder_color: rgb(pal.muted, 1.0),
                    handle_color: rgb(pal.ink3, 1.0),
                    background: Background::Color(rgb(pal.bg, 0.72)),
                    border: Border { color: rgb(if matches!(status, pick_list::Status::Hovered | pick_list::Status::Opened) { pal.ink3 } else { pal.ink1 }, 1.0), width: 1.0, radius: RADIUS.into() },
                }).menu_style(move |_| iced::overlay::menu::Style {
                    background: Background::Color(rgb(pal.bg, 0.98)),
                    border: Border { color: rgb(pal.ink2, 1.0), width: 1.0, radius: RADIUS.into() },
                    text_color: rgb(pal.text, 1.0),
                    selected_text_color: rgb(pal.bg, 1.0),
                    selected_background: Background::Color(rgb(pal.sel, 1.0)),
                });
                gets = gets.push(row![small("Remove from".into()), pick, look::sure("Remove", armed(&format!("remove {key}")), pal, (!busy && !v.running()).then(|| Msg::RemoveGo(key.clone())))].spacing(10).align_y(Alignment::Center).wrap());
                if v.running() {
                    gets = gets.push(small("Removing waits until the running model is stopped.".into()));
                }
            }
            right = right.push(gets);
        }

        // What a second click will do, said in words: a button never changes its place.
        let say = |lines: &[String]| {
            let pick = |key: &str| lines.iter().find_map(|l| l.trim().strip_prefix(key)).map(|v| v.trim().to_string());
            [pick("Machines"), pick("Context"), pick("Transport")].into_iter().flatten().collect::<Vec<_>>().join(" · ")
        };
        let again = match self.armed.as_deref() {
            Some("start") => {
                let facts = v.job.as_ref().filter(|j| j.kind == "plan").map(|j| say(&j.lines)).unwrap_or_default();
                Some(format!("Vade will load {} on {}. Click Start again to do it.", k.title, if facts.is_empty() { format!("{} Sparks", self.count) } else { facts }))
            }
            Some("stop") => Some("Click Stop again to stop the model.".to_string()),
            Some("bench") => Some("Click Benchmark again: it loads the engine with 1, 2 and 4 chats for about a minute.".to_string()),
            Some("verify") => Some("Click Verify again: it needs an engine with no other requests, and takes about two minutes.".to_string()),
            Some(a) if a.starts_with("remove ") => Some(format!("Click again: the {} GB of {} are deleted from {}. Getting it back means copying or downloading it again.", k.gb, k.title, if a == "remove all" { "every Spark that holds it".to_string() } else { self.reach.iter().find(|r| a.ends_with(&r.device.address)).map(|r| r.device.name.clone()).unwrap_or_default() })),
            Some("check-all") => Some("Click again: Vade hashes every file of those copies, all Sparks at once, and fetches only what differs from its pinned revision.".to_string()),
            Some(a) if a.starts_with("pull ") => Some(format!("Click again to download {} GB from the Hugging Face Hub to that Spark and check every file.", k.gb)),
            Some(a) if a.starts_with("cable ") => Some(format!("Click again: {} GB will go over the 200G cables from a Spark that holds it (each Spark in line stores it and passes it on), then Vade checks every copy.", k.gb)),
            Some(a) if a.starts_with("spread ") => Some(match self.spread_plan() {
                Some((first, chain)) => format!(
                    "Click again: {} GB go {} to {}, then over the 200G cables to {} (each Spark in line stores it and passes it on); then Vade checks every copy.",
                    k.gb,
                    if a == "spread store" { "from the storage box" } else { "with Vade's download from Hugging Face" },
                    first.device.name,
                    chain.iter().map(|(r, _)| r.device.name.as_str()).collect::<Vec<_>>().join(", ")
                ),
                None => "No line over the cables through these Sparks is known yet: open Setup → Cables once.".to_string(),
            }),
            Some(a) if a.starts_with("store-pull ") => Some(format!("Click again to download {} GB from the Hugging Face Hub into the storage folder and check every file; the Sparks then copy it from there.", k.gb)),
            Some(a) if a.starts_with("copy ") => Some(format!("Click again to copy {} GB to that Spark.", k.gb)),
            _ => None,
        };
        // The tools' own words stand under the tools, so the tool itself does not move before its second click.
        let tool_armed = matches!(self.armed.as_deref(), Some("bench" | "verify"));
        if let Some(line) = again.clone().filter(|_| !tool_armed) {
            right = right.push(text(line).font(SANS).size(WORD).color(rgb(pal.text, 1.0)));
        } else if let Some((_, names)) = plan.filter(|_| !plan_fits && !v.running()) {
            right = right.push(small(format!("Vade's plan says {names}, not {}. Its log above says why.", k.title)));
        }

        // The tools, quieter than the step forward: three short rows, each with what it is for.
        let tool = |name: &'static str, on: bool, lit: bool, msg: Msg| -> Element<'_, Msg> {
            if on { word(name, lit, 1.0, pal, msg) } else { text(name).font(MONO).size(WORD).color(rgb(pal.faint, 0.7)).into() }
        };
        fn line<'a>(what: &'static str, items: Vec<Element<'a, Msg>>, pal: field::Palette) -> Element<'a, Msg> {
            let mut r = row![text(what).font(MONO).size(SMALL).color(rgb(pal.faint, 1.0)).width(86)].spacing(18).align_y(Alignment::Center);
            for item in items {
                r = r.push(item);
            }
            r.into()
        }
        let mut check = vec![tool("Plan", can && !v.running(), false, Msg::Plan), tool("Cables", !busy && !v.setup.is_empty(), false, Msg::Cables)];
        let mut measure = vec![tool("Results", !busy, false, Msg::Results)];
        if v.running() {
            check.push(tool("Doctor", !busy, false, Msg::Doctor));
            check.push(tool(if armed("verify") { "Verify — click again" } else { "Verify" }, !busy, armed("verify"), Msg::Verify));
            measure.insert(0, tool(if armed("bench") { "Benchmark — click again" } else { "Benchmark" }, !busy, armed("bench"), Msg::Bench));
            measure.push(tool("Logs", !busy, false, Msg::Logs));
        }
        right = right.push(Space::with_height(10)).push(label("TOOLS")).push(line("check", check, pal)).push(line("measure", measure, pal));
        if v.running() {
            right = right.push(line("open in", term::PROGRAMS.iter().map(|(name, words)| word(*name, false, 1.0, pal, Msg::Term(words))).collect(), pal));
        }
        if let Some(line) = again.filter(|_| tool_armed) {
            right = right.push(text(line).font(SANS).size(WORD).color(rgb(pal.text, 1.0)));
        }


        // Activity, under the models: every job that runs (also those another Orbit started on
        // the head) and the last ones of this model that ended. One card each, all alike: its
        // name on one line, how far it is, Stop (or × for one that ended) always in one place,
        // its log to unfold.
        let quiet = |label: &'static str, msg: Option<Msg>| button(text(label).font(MONO).size(SMALL)).padding([0, 4]).on_press_maybe(msg).style(move |_, status| button::Style { background: None, text_color: rgb(if matches!(status, button::Status::Hovered) { pal.sel } else { pal.ink3 }, 1.0), ..button::Style::default() });
        let one_line = |s: &str, n: usize| if s.chars().count() > n { format!("{}…", s.chars().take(n - 1).collect::<String>()) } else { s.to_string() };
        // (title, state words, share done, its log, Stop / ×, the key that unfolds its log)
        let mut cards: Vec<(String, String, Option<f32>, Vec<String>, Option<(&'static str, Msg)>, String)> = vec![];
        let model_gb = |m: Option<usize>| m.and_then(|m| KNOWN.get(m)).map(|k| k.gb).unwrap_or(0.0);
        for jb in v.jobs.iter().filter(|j| j.ok.is_none() || j.model == Some(self.model)).rev().take(6).collect::<Vec<_>>().into_iter().rev() {
            if jb.ok.is_some() && v.jobs.iter().filter(|o| o.ok.is_some() && o.model == Some(self.model) && o.id > jb.id).count() >= 2 {
                continue;
            }
            let checking = jb.lines.iter().any(|l| l.starts_with("Vade checks"));
            let share = match jb.kind.as_str() {
                "start" if jb.ok.is_none() && v.job.as_ref().is_some_and(|s| s.id == jb.id) => run::copied(&jb.lines).filter(|p| *p < 1.0).or((self.progress > 0.0).then_some(self.progress)),
                _ if jb.ok.is_none() && !checking => run::progress(&jb.lines, model_gb(jb.model)),
                _ => None,
            };
            let word = match (jb.kind.as_str(), jb.ok) {
                (_, None) if checking => "Vade checks the files".to_string(),
                ("copy", None) => "copying".into(),
                ("pull", None) => "downloading".into(),
                ("store-pull", None) => "downloading into storage".into(),
                ("check", None) => "Vade checks the files".into(),
                ("start", None) => "starting".into(),
                ("stop", None) => "stopping".into(),
                ("verify", None) => "verifying".into(),
                ("bench", None) => "measuring".into(),
                ("plan", None) => "asking Vade for its plan".into(),
                (_, None) => "working".into(),
                ("plan", Some(true)) => "Vade's plan · nothing was run".into(),
                ("cables", Some(true)) => "the cables are fine".into(),
                ("doctor", Some(true)) => "Vade's check passed".into(),
                ("verify", Some(true)) => "verified: drafting changes no token".into(),
                ("pull", Some(true)) | ("check", Some(true)) => "there and checked by Vade".into(),
                ("store-pull", Some(true)) => "downloaded into storage, every file checked".into(),
                ("copy", Some(true)) => "copied, checked by Vade".into(),
                ("bench", Some(true)) => "measured · kept under Results".into(),
                ("start", Some(true)) => "started".into(),
                ("stop", Some(true)) => "stopped".into(),
                (_, Some(true)) => "done".into(),
                (_, Some(false)) => "it did not go through · see its log".into(),
            };
            let button_ = match jb.ok {
                None if jb.runs.is_some() && jb.kind != "stop" => Some(("Stop", Msg::Cancel(jb.id))),
                None => None,
                Some(_) => Some(("×", Msg::DismissJob(jb.id))),
            };
            cards.push((jb.lines.first().cloned().unwrap_or_default(), word, share, jb.lines.iter().skip(1).cloned().collect(), button_, format!("job {}", jb.id)));
        }
        for h in v.head_jobs.iter().filter(|h| !v.jobs.iter().any(|j| j.base == h.base)) {
            let m = KNOWN.iter().position(|k| h.label.contains(k.title) || h.label.contains(k.repo));
            let share = run::progress(&[h.last.clone()], model_gb(m));
            cards.push((format!("{} · from another Orbit", h.label), h.last.clone(), share, vec![h.last.clone()], Some(("Stop", Msg::CancelHead(h.pid))), format!("head {}", h.base)));
        }
        if !cards.is_empty() {
            models = models.push(Space::with_height(10)).push(label("ACTIVITY"));
            for (title, word, share, log, button_, key) in cards {
                let open = self.unfolded.contains(&key);
                let stop: Element<'_, Msg> = match button_ {
                    Some((l, m)) => quiet(l, Some(m)).into(),
                    None => Space::new(0, 0).into(),
                };
                let state: Element<'_, Msg> = match share {
                    Some(p) => row![bar(p, 150.0, pal), text(format!("{:>3.0} %", p * 100.0)).font(MONO).size(SMALL).color(rgb(pal.text, 1.0)), text(one_line(&word, 26)).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0))].spacing(8).align_y(Alignment::Center).into(),
                    None => text(one_line(&word, 44)).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0)).into(),
                };
                let unfold = mouse_area(text(if open { "log ▴" } else { "log ▾" }).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0))).on_press(Msg::UpdatesUnfold(key.clone())).interaction(mouse::Interaction::Pointer);
                // The whole log to the clipboard, to paste where it is needed.
                let copy = quiet("Copy", Some(Msg::Clip(std::iter::once(title.clone()).chain(log.iter().cloned()).collect::<Vec<_>>().join("\n"))));
                let mut card = column![
                    row![text(one_line(&title, 40)).font(MONO).size(SMALL).color(rgb(pal.text, 1.0)).width(Length::Fill), container(stop).width(48).align_x(Alignment::End)].align_y(Alignment::Center),
                    row![container(state).width(Length::Fill), copy, unfold].spacing(8).align_y(Alignment::Center),
                ]
                .spacing(5);
                if open {
                    let mut out = column![].spacing(1);
                    for l in log.iter().filter(|l| !l.trim().is_empty()) {
                        out = out.push(text(l.clone()).font(MONO).size(SMALL).color(rgb(pal.text, 0.85)));
                    }
                    card = card.push(container(scrollable(out).height(150).anchor_bottom()).width(Length::Fill));
                }
                models = models.push(container(card).width(Length::Fill).padding([8, 12]).style(move |_| boxed(pal, false)));
            }
        }

        let both: Element<'_, Msg> = if narrow { scrollable(container(column![models, right.height(Length::Shrink)].spacing(22)).padding(iced::Padding { right: 16.0, ..iced::Padding::ZERO })).height(Length::Fill).into() } else { row![models, right].spacing(34).height(Length::Fill).into() };
        let mut body = column![container(both).width(width).height(Length::Fill)].spacing(8).align_x(Alignment::Center).width(Length::Fill);
        if let Some(note) = &self.note {
            body = body.push(small(note.clone()));
        }
        container(body).width(Length::Fill).height(rect.h).padding([6, 0]).into()
    }

    /// What one device of the rack is doing, in a word, and whether its light is on.
    /// Everything that waits to be updated, per device: the system's updates and a switch's newer
    /// system from the background look, and a newer Vade from the Vade view.
    fn news(&self) -> BTreeMap<String, Vec<String>> {
        let mut all = self.waits.clone();
        // An older Orbit on another device of the rack (the head, another computer).
        if let Some(newest) = &self.newest_orbit {
            for (ip, have) in &self.orbits {
                if updates::newer(have, newest) {
                    all.entry(ip.clone()).or_default().insert(0, format!("Orbit {newest} is out (it runs {have})"));
                }
            }
        }
        // A switch being updated says so, not what waited before.
        if let Some((ip, run, _)) = &self.switch_up {
            match run.lock().unwrap().ended {
                None => {
                    all.insert(ip.clone(), vec!["updating…".into()]);
                }
                Some(false) => all.entry(ip.clone()).or_default().insert(0, "the update did not finish".into()),
                Some(true) => {}
            }
        }
        // A Spark installing its updates from here says so, not what waited before.
        for (ip, i) in &self.installs {
            match i.ended {
                None => {
                    all.insert(ip.clone(), vec!["installing updates…".into()]);
                }
                Some((false, _)) => all.entry(ip.clone()).or_default().insert(0, "the update did not finish".into()),
                Some((true, _)) => {}
            }
        }
        if let (Some(st), Some(rack)) = (self.vade.stage.as_ref().filter(|st| st.behind()), &self.rack) {
            let word = match &self.vade.stage_state {
                Some(engine::State::Working(_)) => "installing the engine for the Sparks…".to_string(),
                _ => format!("engine on the Sparks still {}", self.vade_version_of(&st.engine)),
            };
            all.entry(rack.head.clone()).or_default().push(word);
        }
        if let Some(l) = &self.vade.latest {
            let word = format!("Vade {} is out", l.version);
            for (ip, _) in self.vade.behind() {
                all.entry(ip).or_default().insert(0, word.clone());
            }
        }
        all
    }

    /// What waits on one device, a line each: Orbit and Vade first, then every package of its
    /// system updates or a switch's newer system.
    fn update_lines(&self, ip: &str) -> Vec<String> {
        let mut lines = vec![];
        if let (Some(newest), Some(have)) = (&self.newest_orbit, self.orbits.get(ip)) {
            if updates::newer(have, newest) {
                lines.push(format!("Orbit {have} → {newest}"));
            }
        }
        if let Some(l) = &self.vade.latest {
            let have = self.vade.behind().into_iter().find(|(a, _)| a == ip).map(|(_, v)| v);
            if let Some(have) = have {
                lines.push(format!("Vade {} → {} ({})", have.trim_start_matches("vade ").trim(), l.version, l.short));
            }
        }
        lines.extend(self.lists.get(ip).cloned().unwrap_or_default());
        lines
    }

    fn busy_word_at(&self, ip: &str) -> Option<String> {
        self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == ip)).and_then(|d| self.busy_word(d))
    }

    /// What is being done on a device right now, if anything: said on the device itself.
    fn busy_word(&self, d: &rack::Device) -> Option<String> {
        if let Some((word, until)) = self.marks.get(&d.address) {
            if Instant::now() < *until {
                return Some(word.clone());
            }
        }
        // The head took its disk password: starting until it answers on the network, then coming
        // back until the rack has been asked again. Any device back on the network likewise.
        let head = self.rack.as_ref().is_some_and(|r| r.head == d.address);
        if head && self.unlocked.is_some() && self.there.get(&d.address) != Some(&true) {
            return Some("starting…".into());
        }
        if (self.came_back.contains_key(&d.address) || (head && self.unlocked.is_some())) && !self.answered(d) {
            return Some("coming back…".into());
        }
        if self.vade.nodes.iter().any(|n| n.device.address == d.address && matches!(n.state, engine::State::Working(_))) {
            return Some("installing Vade…".into());
        }
        if self.installs.get(&d.address).is_some_and(|i| i.ended.is_none()) {
            return Some("installing updates…".into());
        }
        if self.switch_running() && self.switch_up.as_ref().is_some_and(|(ip, ..)| *ip == d.address) {
            return Some("updating…".into());
        }
        if d.kind != "spark" {
            return None;
        }
        // A start from this app: its Sparks load the model from the click on, before Vade says so.
        let running = |kind: &str| self.ran.running_jobs().any(|j| j.kind == kind);
        if running("start") && (self.starting.is_empty() || self.starting.contains(&d.address)) {
            return Some("loading the model…".into());
        }
        if running("stop") && self.ran.status.as_ref().is_some_and(|s| !s.model.is_empty()) && self.in_setup(&d.address) {
            return Some("stopping…".into());
        }
        // A model that Vade is starting: the Sparks of its setup are loading it. Not when Vade
        // says it is not healthy: then nothing loads.
        if let Some(s) = self.ran.status.as_ref().filter(|s| !s.ready && s.trouble.is_empty() && !s.model.is_empty() && !matches!(s.phase.as_str(), "" | "stopped")) {
            let _ = s;
            if self.in_setup(&d.address) {
                return Some("loading the model…".into());
            }
        }
        // A copy or download that names this Spark.
        for j in self.ran.running_jobs().filter(|j| matches!(j.kind.as_str(), "copy" | "pull")) {
            if j.touches.contains(&d.address) {
                let source = j.touches.first() == Some(&d.address) && j.kind == "copy" && j.touches.len() > 1 && j.lines.first().is_some_and(|l| l.contains("over the cables"));
                return Some(if source { "sending weights…".into() } else if j.kind == "copy" { "receiving weights…".into() } else { "downloading weights…".into() });
            }
        }
        None
    }

    fn device_state(&self, d: &rack::Device) -> (String, bool) {
        use engine::{Access, State as Vade};
        if self.locked_door.is_some() && self.rack.as_ref().is_some_and(|r| r.head == d.address) {
            // Short words: they stand under the drawing, between its neighbours.
            return (if self.unlocking.is_some() { "unlocking…" } else { "disk locked" }.into(), false);
        }
        if let Some(word) = self.busy_word(d) {
            return (word, false);
        }
        if self.not_answering(d) {
            return ("offline".into(), false);
        }
        if self.out_of_reach(d) {
            return ("out of reach".into(), false);
        }
        let v = &self.vade;
        let head = self.rack.as_ref().is_some_and(|r| r.head == d.address);
        let serving = self.ran.status.as_ref().is_some_and(|s| s.ready);
        // Some(whether it is the head's connection) while Vade says the model is not healthy.
        let trouble = self.ran.status.as_ref().filter(|s| !s.trouble.is_empty() && !s.model.is_empty()).map(|s| s.tunnel);
        match v.nodes.iter().find(|n| n.device.address == d.address) {
            Some(n) => match (&n.state, &n.access) {
                (Vade::Checking, _) | (_, Access::Checking) => ("looking…".to_string(), false),
                // Nothing answered at its address: switched off, not unprepared.
                (Vade::Failed(why), _) if prep::no_answer(why) => ("offline".to_string(), false),
                (Vade::Failed(_), _) => ("not prepared".to_string(), false),
                (Vade::Missing, _) => ("no Vade".to_string(), false),
                // The head is off or locked: it cannot reach anything, and that is not this Spark's fault.
                (_, Access::No(_) | Access::Off) if self.locked_door.is_some() || self.unlocked.is_some() || self.head().is_some_and(|h| self.not_answering(&h)) => ("waits for the head".to_string(), false),
                (_, Access::Off) => ("offline".to_string(), false),
                (_, Access::No(_)) => ("the head cannot reach it".to_string(), false),
                _ if serving && self.in_setup(&d.address) => ("serving".to_string(), true),
                // Vade says the model is not healthy: not "ready", which reads as the model ready.
                _ if trouble.is_some() && self.in_setup(&d.address) => (if trouble == Some(true) { "holds the model" } else { "needs attention" }.to_string(), false),
                _ if head => ("runs the rack".to_string(), true),
                _ => ("ready".to_string(), true),
            },
            None if head => ("runs the rack".to_string(), v.head_state.as_ref().is_some_and(|s| matches!(s, Vade::Current | Vade::Old))),
            None => (String::new(), d.kind != "computer"),
        }
    }

    /// The devices in a row, with the cables Vade names between the Sparks above them.
    /// Large on the bare stage, small as the strip above the frame. Each can be clicked.
    /// The Sparks' addresses in the order the fast cables join them, starting with the first of the rack.
    fn ring_order(&self) -> Vec<String> {
        let v = &self.wired;
        let spark = |i: usize| v.ports.get(i).map(|p| p.spark.clone()).unwrap_or_default();
        let mut order: Vec<String> = vec![];
        let mut at = self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.kind == "spark" && v.ports.iter().any(|p| p.spark == d.address)).map(|d| d.address.clone())).unwrap_or_default();
        while !at.is_empty() && !order.contains(&at) {
            order.push(at.clone());
            at = v.links.iter().filter_map(|(i, j)| if spark(*i) == at { Some(spark(*j)) } else if spark(*j) == at { Some(spark(*i)) } else { None }).find(|s| !order.contains(s)).unwrap_or_default();
        }
        order
    }

    fn rack_row(&self, large: bool, o: f32) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        // The Sparks stand in the order their fast cables join them, so neighbours in the row are neighbours on the ring.
        let ring = self.ring_order();
        let mut devices: Vec<rack::Device> = self.rack.as_ref().map(|r| r.device.clone()).unwrap_or_default();
        if large {
            devices.sort_by_key(|d| ring.iter().position(|a| *a == d.address).unwrap_or(usize::MAX));
        } else {
            // The strip above the frame: as the rack page stands, by the switch's jacks, the switch last.
            let jacks = self.jack_order();
            devices.sort_by_key(|d| (d.kind == "switch", jacks.iter().position(|a| *a == d.address).unwrap_or(usize::MAX)));
        }
        let devices = devices.as_slice();
        let many = devices.len() > 6;
        let (w, h, gap) = match (large, many) {
            (true, false) => (136.0, 62.0, 34.0),
            (true, true) => (116.0, 54.0, 30.0),
            (false, _) => (66.0, 30.0, if many { 22.0 } else { 30.0 }),
        };
        let slot = w + gap;
        let mut row_ = row![];
        for d in devices {
            let kind = match d.kind.as_str() {
                "spark" => Kind::Spark,
                "storage" => Kind::Storage,
                "switch" => Kind::Switch,
                _ => Kind::Computer,
            };
            let (state, lit) = self.device_state(d);
            let on = !large && self.scene == Scene::Device && self.device == d.address;
            let name = if d.name.is_empty() { d.address.clone() } else { d.name.clone() };
            // In the small strip a long two-word name keeps its last word (`MikroTik CRS312` → `CRS312`).
            let name = match name.rsplit_once(' ') {
                Some((_, last)) if !large && name.len() > 12 => last.to_string(),
                _ => name,
            };
            let mut col = column![canvas(Icon { kind: Shape::of(kind, &d.name, d.this, &d.drawing), pal, shown: o, lit, outline: !large, left: false }).width(w).height(h), text(name).font(MONO).size(if large { WORD } else { SMALL }).color(rgb(if on { pal.ink3 } else { pal.text }, o))].spacing(3).align_x(Alignment::Center).width(slot);
            if large {
                let off = self.not_answering(d);
                col = col.push(text(state).font(MONO).size(SMALL).color(rgb(if off { look::ALERT } else if lit { pal.ink3 } else { pal.muted }, o)));
                // What it is doing right now, where the app can read it.
                let (memory, card) = self.lived.get(&d.address).map(|r| (format!("{:.0} of {:.0} GB", r.used, r.total), format!("{:.0} % · {:.0} °C · {:.0} W", r.load, r.heat, r.watts))).unwrap_or_default();
                col = col.push(text(memory).font(MONO).size(11.5).color(rgb(pal.muted, o)));
                col = col.push(text(card).font(MONO).size(11.5).color(rgb(pal.muted, o)));
            }
            // Pointed at, the drawing gets a thin line around it (the icon itself draws it).
            row_ = row_.push(button(col).padding(0).on_press(Msg::Device(d.address.clone())).style(|_, _| button::Style::default()));
        }
        if !large {
            // The strip shows which device is which and where; the cables are the rack page's.
            return container(row_).padding(iced::Padding { top: 14.0, ..iced::Padding::ZERO }).into();
        }
        // The cables as Vade's status gives them, by the names the head uses for the Sparks.
        // One arc per pair of Sparks that a cable joins, from what the Sparks themselves see.
        let place = |spark: &str| devices.iter().position(|d| d.address == spark);
        let mut links: Vec<(usize, usize)> = self.wired.links.iter().filter_map(|(i, j)| Some((place(&self.wired.ports.get(*i)?.spark)?, place(&self.wired.ports.get(*j)?.spark)?))).map(|(a, b)| (a.min(b), a.max(b))).collect();
        links.sort();
        links.dedup();
        let centres: Vec<f32> = (0..devices.len()).map(|i| (i as f32 + 0.5) * slot).collect();
        let lit = self.ran.status.as_ref().is_some_and(|s| s.ready);
        let cables = canvas(Cables { pal, centres, links, shown: o, lit, active: lit && (self.ran.status.as_ref().is_some_and(|s| s.active > 0) || self.talked.busy), time: self.field.time() }).width(slot * devices.len() as f32).height(if large { 54.0 } else { 20.0 });
        column![cables, row_].spacing(if large { 6 } else { 2 }).align_x(Alignment::Center).into()
    }

    /// The switch port a device is plugged into: where the switch sees it now, else where it was
    /// last seen (kept while it is off, and across restarts of the app).
    fn port_of(&self, d: &rack::Device, plan: Option<&switch::Switch>) -> Option<String> {
        plan.and_then(|sw| sw.ports.iter().find(|p| !d.mac.is_empty() && p.macs.iter().any(|m| m.eq_ignore_ascii_case(&d.mac)))).map(|p| p.name.clone()).or_else(|| self.last_port.get(&d.address).cloned())
    }

    /// The devices in the order of the switch jacks they are plugged into, as the rack page draws
    /// them (a CRS312 by its real front: ether1-4, 5-8, combo1-4, the management port).
    fn jack_order(&self) -> Vec<String> {
        let Some(sw) = self.plan.lock().unwrap().clone() else { return vec![] };
        let names: Vec<String> = if sw.mikrotik && sw.board.starts_with("CRS312") {
            (1..=8).map(|n| format!("ether{n}")).chain((1..=4).map(|n| format!("combo{n}"))).chain(["ether9".to_string()]).collect()
        } else {
            sw.ports.iter().map(|p| p.name.clone()).collect()
        };
        let devices = self.rack.as_ref().map(|r| r.device.clone()).unwrap_or_default();
        // Where it is seen now, else where it was last seen: a device that is off keeps its place.
        let mut out: Vec<(usize, String)> = devices.iter().filter_map(|d| self.port_of(d, Some(&sw)).and_then(|port| names.iter().position(|n| *n == port)).map(|i| (i, d.address.clone()))).collect();
        out.sort();
        out.into_iter().map(|(_, a)| a).collect()
    }

    /// The line of words; the one whose content the frame shows is lit.
    /// What the bar and the Agents panel are told.
    fn facts(&self) -> bar::Facts {
        let Some(rack) = &self.rack else { return bar::Facts::default() };
        let status = self.ran.status.clone();
        let on = status.as_ref().is_some_and(|s| !s.model.is_empty() && s.phase != "stopped");
        let named = |d: &rack::Device| if d.name.is_empty() { d.address.clone() } else { d.name.clone() };
        let mut f = bar::Facts { locked: self.locked_door.as_ref().and_then(|_| self.head()).map(|h| if h.name.is_empty() { h.address } else { h.name }), away: self.head().filter(|h| self.not_answering(h)).map(|h| if h.name.is_empty() { h.address } else { h.name }), known: status.is_some(), writing: if self.talked.busy { self.talked.per_second } else { 0.0 }, answering: status.as_ref().map_or(0, |s| s.active), moving: self.moving().is_some(), ..bar::Facts::default() };
        if let Some(s) = status {
            (f.model, f.ready, f.phase, f.trouble) = (s.model, s.ready, s.phase, !s.trouble.is_empty());
            // The app's own stop, before Vade says so itself.
            if self.ran.running_jobs().any(|j| j.kind == "stop") {
                f.phase = "stopping".to_string();
            }
        }
        for d in &rack.device {
            if d.kind != "spark" {
                let state = if self.not_answering(d) || self.out_of_reach(d) { "away" } else if self.there.get(&d.address) == Some(&true) || d.this { "here" } else { "" };
                f.others.push((named(d), d.kind.clone(), d.address.clone(), self.powered.contains(&d.address) && !d.this && state != "away", state));
                continue;
            }
            let reading = self.lived.get(&d.address).cloned();
            // Vade's setup names the Sparks a model runs on (see `in_setup`).
            let serves = on && self.in_setup(&d.address);
            // Away when it does not answer; a reading that is late (the app waits a moment after a
            // refusal, a busy Spark) does not make a Spark that answers look switched off.
            let away = self.not_answering(d) || self.out_of_reach(d) || (reading.is_none() && !d.this && self.there.get(&d.address) != Some(&true));
            // Serving once the model is ready; before that it loads, or stops.
            let state = match () {
                _ if away => "away",
                _ if serves && f.phase.contains("stop") => "stopping",
                _ if serves && f.ready => "serving",
                // Vade says it is not healthy: not loading, it does not get there by waiting.
                _ if serves && f.trouble => "needs attention",
                _ if serves => "loading",
                _ => "idle",
            };
            f.sparks.push(bar::Spark { name: named(d), address: d.address.clone(), power: !away && (self.helpers.contains(&d.address) || self.cared.installed() && self.device == d.address), state, reading: if away { None } else { reading } });
        }
        f
    }

    /// Something is being asked or done somewhere: the line under the words moves.
    /// The key other computers use the rack's model with (remote access); empty while it is off.
    fn api_key(&self) -> String {
        if self.remote.is_some() {
            if self.remoted.on { self.remoted.key.clone() } else { String::new() }
        } else {
            self.rack.as_ref().map(|r| r.remote.key.clone()).unwrap_or_default()
        }
    }

    /// A "Look again" was pressed just now: it turns for a moment at least.
    fn just_asked(&self, key: &str) -> bool {
        self.asked.is_some_and(|(k, at)| k == key && self.field.time() - at < 0.9)
    }

    /// Vade on the rack is being looked at anew.
    fn vade_looking(&self) -> bool {
        use engine::{Access, State as Vade};
        let v = &self.vade;
        self.just_asked("vade") || self.rechecking.is_some() || (self.engine.is_some() && (matches!(v.head_state, Some(Vade::Checking)) || v.nodes.iter().any(|n| n.state == Vade::Checking || n.access == Access::Checking)))
    }

    /// The devices are being looked at anew (what they said before stays on the page meanwhile).
    fn devices_looking(&self) -> bool {
        self.just_asked("devices") || self.prep.as_ref().is_some_and(|s| s.lock().unwrap().iter().any(|p| p.state == State::Checking))
    }

    fn busy(&self) -> bool {
        use engine::{Access, State as Vade};
        let working = |s: &Vade| matches!(s, Vade::Checking | Vade::Working(_));
        self.scan.is_some()
            || (self.prep.is_some() && self.preps.iter().any(|p| matches!(p.state, State::Checking | State::Working(_))))
            || (self.engine.is_some() && (self.vade.granting.is_some() || self.vade.head_state.as_ref().is_some_and(working) || self.vade.nodes.iter().any(|n| working(&n.state) || n.access == Access::Checking)))
            || (self.run.is_some() && self.ran.busy())
            || (self.care.is_some() && self.scene == Scene::Device && (self.cared.looking || self.cared.doing.is_some()))
            || (self.keep.is_some() && self.scene == Scene::History && (self.kept.looking || self.kept.doing.is_some()))
            || (self.scene == Scene::Cables && (self.wired.looking || self.wired.doing.is_some()))
            || self.talked.busy
    }

    /// The views that are about setting the rack up and keeping it: one word in the line, a second
    /// line of their own inside the frame.
    fn setting_up(&self) -> bool {
        matches!(self.scene, Scene::Prepare | Scene::Engine | Scene::Cables | Scene::Theme | Scene::Network | Scene::Uninstall)
    }

    /// The line of words; the one whose content the frame shows is lit.
    fn words_line(&self, o: f32) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        let mut line = row![].align_y(Alignment::Center);
        for (i, (label, to)) in [("Rack", Scene::Home), ("Models", Scene::Run), ("Chat", Scene::Chat), ("Usage", Scene::History), ("Setup", Scene::Prepare)].into_iter().enumerate() {
            if i > 0 {
                line = line.push(text("   ·   ").font(MONO).size(BODY).color(rgb(pal.faint, o)));
            }
            let on = self.scene == to || (to == Scene::Prepare && self.setting_up()) || (to == Scene::Home && self.scene == Scene::Device);
            // What waits to be updated has its own mark in the corner.
            let label = label.to_string();
            line = line.push(button(text(label).font(MONO).size(BODY)).padding([4, 2]).on_press(Msg::Go(to)).style(move |_, status| button::Style {
                background: None,
                text_color: match (on, status) {
                    (true, _) => rgb(pal.sel, o),
                    (_, button::Status::Hovered | button::Status::Pressed) => rgb(pal.ink3, o),
                    _ => rgb(pal.muted, o),
                },
                ..button::Style::default()
            }));
        }
        line.into()
    }

    /// Where the first setup stands: its steps in a line, the one being done lit, those done marked.
    fn steps(&self) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        let at = match self.scene {
            Scene::Search => 0,
            Scene::Declare => 1,
            Scene::Prepare => 2,
            Scene::Engine => 3,
            _ => 4,
        };
        let mut line = row![].align_y(Alignment::Center);
        for (i, name) in ["Find", "Say what each device is", "Prepare", "Vade", "Run"].into_iter().enumerate() {
            if i > 0 {
                line = line.push(text("  —  ").font(MONO).size(SMALL).color(rgb(pal.faint, 1.0)));
            }
            let (mark, colour) = if i < at { ("✓ ".to_string(), pal.muted) } else if i == at { (format!("{} ", i + 1), pal.sel) } else { (format!("{} ", i + 1), pal.faint) };
            line = line.push(text(format!("{mark}{name}")).font(MONO).size(SMALL).color(rgb(colour, 1.0)));
        }
        container(line).width(Length::Fill).align_x(Alignment::Center).padding([0, 0]).into()
    }

    /// How the app looks on this computer: its colours, its moving background, its size.
    fn theme_view(&self) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        let rect = self.search_rect();
        let label = |t: &'static str| text(t).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0));
        let small = |t: &'static str| text(t).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0));
        let desktop = field::desktop_theme().is_some();
        let body = column![
            label("COLOURS"),
            switch("Follow the desktop's theme", self.follow_theme, pal, desktop.then_some(Msg::Theme(!self.follow_theme))),
            small(if desktop { "On: the app takes the colours of the desktop's theme and follows it when it changes. Off: Orbit's own colours." } else { "The app cannot read this desktop's theme (only Omarchy's so far), so it uses Orbit's own colours." }),
            Space::with_height(10),
            label("BACKGROUND"),
            {
                let now = self.field.style();
                let pick = |name: &'static str, style: field::Style| word(if now == style { format!("(•) {name}") } else { format!("( ) {name}") }, now == style, 1.0, pal, Msg::Background(style));
                row![pick("Vade", field::Style::Origin), text("    ").size(SMALL), pick("Neo", field::Style::Matrix)].align_y(Alignment::Center)
            },
            small("Vade: the slow current of signs. Neo: signs fall in streams, and where the pointer moves they start to fall."),
            switch("Moving background", !self.still, pal, Some(Msg::Still(!self.still))),
            small("On: the background moves. Off: it stands still, which also saves processor time."),
            Space::with_height(10),
            label("SIZE"),
            row![
                act("−", false, 1.0, pal, (self.zoom > ZOOMS[0] + 0.01).then_some(Msg::Zoom(-1))),
                text(format!("{:.0} %", self.zoom * 100.0)).font(MONO).size(WORD).color(rgb(pal.text, 1.0)).width(64).align_x(Alignment::Center),
                act("+", false, 1.0, pal, ZOOMS.iter().find(|z| **z > self.zoom + 0.01).is_some_and(|z| self.size.width * self.zoom / z >= ZOOM_ROOM).then_some(Msg::Zoom(1))),
                act("100 %", false, 1.0, pal, ((self.zoom - 1.0).abs() > 0.01).then_some(Msg::Zoom(0))),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            small("Everything larger or smaller: text, drawings, buttons. Anywhere in the app: Ctrl + and Ctrl − change it, Ctrl 0 goes back to 100 %. A narrow window allows less than a wide one. It is this computer's own choice."),
        ]
        .spacing(8)
        .width(rect.w.min(720.0));
        container(scrollable(container(body).width(Length::Fill).align_x(Alignment::Center)).height(rect.h)).width(Length::Fill).into()
    }

    /// This computer's way to the rack changes: kept here only, the rack read again over the new way.
    fn choose_way(&mut self, mode: &'static str) {
        let Some(rack) = &mut self.rack else { return };
        if rack.mode() == mode {
            return;
        }
        rack.way = mode.to_string();
        self.note = rack::save(rack).err();
        note::note(&format!("this computer's way to the rack is now: {mode}"));
        // The connections open now go the old way: they are closed, the next ones go the new one.
        rack::forget_cached();
        prep::close_all();
        self.rechecked = Instant::now();
        self.ask_rack_again();
        if let Some(rack) = &self.rack {
            self.route = net::Shared::default();
            net::look(&self.route, rack);
            self.route_at = Instant::now();
        }
    }

    /// Setup › Network, on one page: how this computer reaches the rack now; the choice in one
    /// line (what each does is said under it, for the one the pointer is on, else the chosen one);
    /// then Local and Tailscale side by side, each with this computer first.
    fn network_view(&self) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        let rect = self.search_rect();
        // The frame's width, not the narrower one of a search: two columns stand side by side.
        let width = (self.size.width - 120.0).clamp(rect.w.min(520.0), 820.0);
        let label = |t: &'static str| text(t).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0));
        let small = |t: String| text(t).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0));
        let mono = |t: String, c: [u8; 3]| text(t).font(MONO).size(WORD).color(rgb(c, 1.0));
        let Some(rack) = &self.rack else { return Space::new(0, 0).into() };
        let l = self.route.lock().unwrap().clone();
        let head = self.head().map(|h| if h.name.is_empty() { h.address } else { h.name }).unwrap_or_default();
        let mode = rack.mode();
        let asked = l.now.is_some();
        let ms = |m: Option<f32>| m.map_or("no answer".to_string(), |m| format!("{m:.1} ms"));

        // Right now, in one line.
        let by = l.card.as_ref().map(|c| if c.wifi { " by Wi-Fi" } else { " by cable" }).unwrap_or("");
        let now = match &l.now {
            None => "asking…".to_string(),
            Some(rack::Way::Direct) if rack.device.iter().any(|d| d.this && d.address == rack.head) => format!("This computer is {head}: it reaches the other devices over Local."),
            Some(rack::Way::Direct) => format!("This computer reaches the rack over Local{by}."),
            Some(_) => format!("This computer reaches {head} over Tailscale, the other devices through {head}."),
        };

        // The choice, in one line; what each does under it.
        let tail_ok = l.tail.running && l.tail.head_found && l.tail.head_online;
        let local_ok = l.in_local == Some(true) || l.devices.iter().any(|d| d.address == rack.head && d.ms.is_some());
        let tail_why = if !l.tail.installed {
            "Tailscale is not installed on this computer".to_string()
        } else if !l.tail.running {
            "Tailscale is not connected on this computer".to_string()
        } else if rack.head_tailscale.is_empty() || !l.tail.head_found {
            format!("{head} is not in this computer's tailnet")
        } else {
            format!("{head} is offline in the tailnet")
        };
        let says = |key: &str| -> String {
            let (what, ok, why) = match key {
                "auto" => ("Local while this computer is in the rack's local network, Tailscale when it is not.".to_string(), tail_ok, tail_why.clone()),
                "local" => ("Only in the rack's local network: elsewhere this app cannot reach the rack.".to_string(), local_ok, "this computer is not in the rack's local network".to_string()),
                _ => (format!("Always Tailscale, also in the local network: {head} directly, the other devices through it."), tail_ok, tail_why.clone()),
            };
            if asked && !ok && mode != key { format!("{what} Not now: {why}.") } else { what }
        };
        let pick = |key: &'static str, name: &'static str, ok: bool| -> Element<'_, Msg> {
            let on = mode == key;
            let shown = format!("{} {name}", if on { "(•)" } else { "( )" });
            let inner: Element<'_, Msg> = if on || (ok && asked) { word(shown, on, 1.0, pal, Msg::Way(key)) } else { text(shown).font(MONO).size(WORD).color(rgb(pal.faint, 1.0)).into() };
            mouse_area(inner).on_enter(Msg::WayHover(Some(key))).on_exit(Msg::WayHover(None)).into()
        };
        let choice = row![pick("auto", "Automatic", tail_ok), pick("local", "Local", local_ok), pick("tailscale", "Tailscale", tail_ok)].spacing(28).align_y(Alignment::Center);
        let explained = says(self.way_hover.unwrap_or(match mode { "auto" => "auto", "local" => "local", _ => "tailscale" }));

        // Local: this computer, then each device.
        let card = match &l.card {
            Some(c) => {
                let what = if c.wifi { if c.ssid.is_empty() { "Wi-Fi".to_string() } else { format!("Wi-Fi \u{201c}{}\u{201d}", c.ssid) } } else { "cable".to_string() };
                column![mono("This computer".to_string(), pal.text), mono(what, pal.muted), mono([c.address.clone(), c.speed.clone()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · "), pal.muted)].spacing(2)
            }
            None => column![mono(if asked { "This computer is not in the rack's local network now.".to_string() } else { "asking…".to_string() }, pal.text)],
        };
        let mut devices = column![].spacing(6);
        for d in &l.devices {
            devices = devices.push(row![
                text(d.name.clone()).font(MONO).size(SMALL).color(rgb(pal.text, 1.0)).width(Length::Fill),
                text(d.address.clone()).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0)).width(120),
                text(ms(d.ms)).font(MONO).size(SMALL).color(rgb(if d.ms.is_some() { pal.ink3 } else { pal.faint }, 1.0)).width(72),
            ].spacing(8));
        }
        let local = column![label("LOCAL"), card, Space::with_height(6), devices].spacing(10).width(Length::FillPortion(6));

        // Tailscale: this computer, then the head.
        let mut tail = column![label("TAILSCALE")].spacing(10).width(Length::FillPortion(5));
        if !l.tail.installed || !l.tail.running {
            tail = tail.push(mono(if !asked { "asking…".to_string() } else if !l.tail.installed { "Not installed on this computer.".to_string() } else { "Installed, not connected on this computer.".to_string() }, pal.text));
        } else {
            let mut me = column![mono("This computer".to_string(), pal.text)].spacing(2);
            for x in [&l.tail.name, &l.tail.address].into_iter().filter(|x| !x.is_empty()) {
                me = me.push(mono(x.clone(), pal.muted));
            }
            tail = tail.push(me);
            let (state, colour) = if rack.head_tailscale.is_empty() {
                ("its Tailscale address is not known".to_string(), pal.faint)
            } else if !l.tail.head_found {
                ("not in this computer's tailnet".to_string(), pal.faint)
            } else if !l.tail.head_online {
                ("offline".to_string(), pal.faint)
            } else {
                let path = if l.tail.head_path.starts_with("direct") { "direct" } else if l.tail.head_path.is_empty() { "" } else { "through a relay" };
                ([Some("online"), (!path.is_empty()).then_some(path)].into_iter().flatten().map(str::to_string).chain([ms(l.tail.head_ms)]).collect::<Vec<_>>().join(" · "), pal.ink3)
            };
            let mut it = column![mono(head.clone(), pal.text)].spacing(2);
            for x in [&l.tail.head_name, &rack.head_tailscale].into_iter().filter(|x| !x.is_empty()) {
                it = it.push(mono(x.clone(), pal.muted));
            }
            tail = tail.push(Space::with_height(6)).push(it.push(mono(state, colour)));
            tail = tail.push(small(format!("Only {head} is reached over Tailscale; it reaches the other devices itself. Direct is about as fast as Local; a relay is slower.")));
        }

        let mut body = column![
            column![label("RIGHT NOW"), mono(now, pal.text)].spacing(10),
            column![
                label("HOW THIS COMPUTER REACHES THE RACK"),
                choice,
                column![small(explained), small(format!("Kept on this computer only: nothing changes on {head} or the other devices."))].spacing(6),
            ]
            .spacing(12),
            row![local, tail].spacing(48),
        ]
        .spacing(30)
        .padding(iced::Padding { top: 8.0, ..iced::Padding::ZERO })
        .width(width);
        if let Some(n) = &self.note {
            body = body.push(small(n.clone()));
        }
        container(scrollable(container(body).width(Length::Fill).align_x(Alignment::Center)).height(rect.h)).width(Length::Fill).into()
    }

    /// What keeps Uninstall from starting now: a job of the app's that is under way.
    fn uninstall_blocker(&self) -> Option<String> {
        if let Some(j) = self.ran.running_jobs().next() {
            return Some(format!("{} is under way", j.lines.first().cloned().unwrap_or_else(|| j.kind.clone())));
        }
        let doing = [&self.cared.doing, &self.kept.doing, &self.remoted.doing, &self.wired.doing].into_iter().flatten().next().cloned();
        doing.map(|d| format!("{d} is under way")).or_else(|| self.vade.granting.clone().map(|g| format!("{g} is under way")))
    }

    /// The last step: the window closes, and a script started apart from it removes everything of
    /// Orbit's on this computer once it has.
    fn uninstall_here(&mut self) -> Task<Msg> {
        match uninstall::detach() {
            Ok(()) => {
                self.alive.store(false, std::sync::atomic::Ordering::Relaxed);
                self.waiting_alive.store(false, std::sync::atomic::Ordering::Relaxed);
                bar::clear();
                iced::exit()
            }
            Err(e) => {
                // Not tried again by itself: the page says why, and the button is there again.
                self.uninstall = None;
                self.note = Some(e);
                Task::none()
            }
        }
    }

    /// Setup → Devices → Remove Orbit: what goes where, what stays, and the two clicks that do it.
    fn uninstall_view(&self) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        let rect = self.search_rect();
        let width = (self.size.width - 120.0).clamp(rect.w.min(520.0), 760.0);
        let label = |t: String| text(t).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0));
        let small = |t: String| text(t).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0)).width(Length::Fill);
        let quiet = |label: &'static str, msg: Msg| button(text(label).font(MONO).size(SMALL)).padding([0, 4]).on_press(msg).style(move |_, status| button::Style { background: None, text_color: rgb(if matches!(status, button::Status::Hovered) { pal.sel } else { pal.ink3 }, 1.0), ..button::Style::default() });
        // A narrow scrollbar in the palette's colours (a faint rail, an ink scroller), not iced's grey one.
        let thin = move |_: &Theme, status: scrollable::Status| {
            let lit = matches!(status, scrollable::Status::Hovered { .. } | scrollable::Status::Dragged { .. });
            let rail = scrollable::Rail { background: Some(Background::Color(rgb(pal.ink1, 0.35))), border: Border { radius: 2.0.into(), ..Border::default() }, scroller: scrollable::Scroller { color: rgb(if lit { pal.ink3 } else { pal.ink2 }, 1.0), border: Border { radius: 2.0.into(), ..Border::default() } } };
            scrollable::Style { container: container::Style::default(), vertical_rail: rail, horizontal_rail: rail, gap: None }
        };
        let bar = || scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(4).scroller_width(4).margin(2));
        let mut body = column![
            label("REMOVE ORBIT".into()),
            text("Takes away everything Orbit added, then closes the window. Vade, your models and the cabling stay.").font(SANS).size(BODY).color(rgb(pal.text, 1.0)).width(Length::Fill),
        ]
        .spacing(8)
        .width(width);
        let running = self.uninstall.is_some();
        let rack = self.rack.as_ref().filter(|_| self.uninstall_rack);
        // While it runs: what each device said, and what could not be finished.
        if running {
            let p = &self.uninstalled;
            body = body.push(Space::with_height(6)).push(label(match &p.now {
                Some(d) if !p.done => format!("ON THE RACK · NOW {}{}", d.to_uppercase(), dots(self.field.time())),
                _ => "ON THE RACK · DONE".into(),
            }));
            let mut said = column![].spacing(3);
            for l in &p.lines {
                said = said.push(text(l.clone()).font(MONO).size(SMALL).color(rgb(pal.text, 1.0)));
            }
            body = body.push(container(scrollable(said).direction(bar()).style(thin).height(160).anchor_bottom()).width(Length::Fill).padding([8, 12]).style(move |_| boxed(pal, !p.done)));
            for l in &p.left {
                let all = l.commands.join("\n\n");
                body = body.push(row![text(format!("{} is not finished: {}.", l.device, l.why)).font(SANS).size(SMALL).color(rgb(pal.sel, 1.0)).width(Length::Fill), quiet("Copy the commands", Msg::Clip(all))].spacing(10).align_y(Alignment::Center));
                body = body.push(small(format!("Type them in a terminal on {} (Orbit cannot reach it after this).", l.device)));
            }
            if p.done && !p.left.is_empty() {
                body = body.push(Space::with_height(4)).push(act("Go on: remove Orbit from this computer and close", true, 1.0, pal, Some(Msg::Uninstall("finish"))));
            }
            if let Some(n) = &self.note {
                body = body.push(small(n.clone()));
            }
            return container(scrollable(container(body).width(Length::Fill).align_x(Alignment::Center)).direction(bar()).style(thin).height(rect.h)).width(Length::Fill).into();
        }
        // Before: from where, what goes (in short, the rest on request), the password, the button.
        let details = self.uninstall_details;
        if self.rack.is_some() {
            let pick = |on: bool, name: &'static str, msg: Msg| word(format!("{} {name}", if on { "(•)" } else { "( )" }), on, 1.0, pal, msg);
            body = body.push(column![
                label("FROM WHERE".into()),
                row![pick(self.uninstall_rack, "The rack and this computer", Msg::Uninstall("all")), pick(!self.uninstall_rack, "Only this computer", Msg::Uninstall("here"))].spacing(28),
                small(if self.uninstall_rack { "The rack's devices first, while the app's key still opens them, then this computer.".into() } else { "The rack's devices keep Orbit's parts and the app's key; only this computer is cleaned.".into() }),
            ].spacing(10));
        }
        // What goes: one line a device (devices that lose the same share one), this computer last.
        let mut rows: Vec<(String, String, String)> = vec![];
        if let Some(r) = rack {
            let mut devices: Vec<&rack::Device> = r.device.iter().filter(|d| !d.this).collect();
            devices.sort_by_key(|d| if d.address == r.head { 2 } else if d.kind == "switch" { 1 } else { 0 });
            for d in devices {
                let head = d.address == r.head;
                let who = format!("{}{}", if d.name.is_empty() { &d.address } else { &d.name }, if head { " · head" } else { "" });
                let (short, full) = (uninstall::brief(d, head), uninstall::parts(d, head));
                match rows.last_mut() {
                    Some((names, s, f)) if *s == short && *f == full && !head => names.push_str(&format!("\n{who}")),
                    _ => rows.push((who, short, full)),
                }
            }
        }
        let here_full = if bar::private() { format!("only this second profile's files ({}); the program and the desktop's parts stay", rack::folder().display()) } else { uninstall::HERE_GOES.join(" · ") };
        rows.push(("this computer".into(), if bar::private() { "this profile's files".into() } else { uninstall::HERE_BRIEF.into() }, here_full));
        let mut goes = column![row![label("WHAT GOES".into()), Space::with_width(Length::Fill), quiet(if details { "details ▴" } else { "details ▾" }, Msg::Uninstall("details"))].align_y(Alignment::Center)].spacing(8);
        let mut table = column![].spacing(if details { 12 } else { 6 });
        for (who, short, full) in rows {
            let names = text(who).font(MONO).size(SMALL).color(rgb(pal.text, 1.0)).width(Length::FillPortion(2));
            table = table.push(if details {
                Element::from(column![names, text(full).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0)).width(Length::Fill)].spacing(3))
            } else {
                Element::from(row![names, text(short).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0)).width(Length::FillPortion(3))].spacing(16))
            });
        }
        goes = goes.push(container(table).padding([12, 14]).width(Length::Fill).style(move |_| boxed(pal, false)));
        // What stays.
        let mut stays = column![label("STAYS".into())].spacing(8);
        if details {
            let mut list: Vec<String> = uninstall::STAYS.iter().map(|s| s.to_string()).collect();
            if rack.is_some() {
                list.push("Linger on the head (your services there run without a login): switched off only where Orbit wrote down that it switched it on, and no other service of yours needs it.".into());
            }
            for s in list {
                stays = stays.push(small(format!("·  {s}")));
            }
        } else {
            stays = stays.push(text(uninstall::STAYS_BRIEF).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0)));
        }
        let others: Vec<String> = self.orbits.keys().filter_map(|ip| self.rack.as_ref()?.device.iter().find(|d| &d.address == ip)).map(|d| if d.name.is_empty() { d.address.clone() } else { d.name.clone() }).collect();
        if !others.is_empty() {
            stays = stays.push(small(format!("Orbit on {} is that computer's own: uninstall it there.", others.join(", "))));
        }
        body = body.push(column![goes, stays].spacing(18));
        // The password, for what root owns on the devices.
        if rack.is_some() {
            let field = move |_: &Theme, status: text_input::Status| text_input::Style {
                background: Background::Color(rgb(pal.bg, 0.72)),
                border: Border { color: rgb(if matches!(status, text_input::Status::Focused) { pal.ink3 } else { pal.ink1 }, 1.0), width: 1.0, radius: RADIUS.into() },
                icon: rgb(pal.muted, 1.0),
                placeholder: rgb(pal.faint, 1.0),
                value: rgb(pal.text, 1.0),
                selection: rgb(pal.ink2, 1.0),
            };
            body = body.push(column![
                label("YOUR SUDO PASSWORD ON THE DEVICES".into()),
                text_input("optional", &self.sudo).secure(true).on_input(Msg::Sudo).font(MONO).size(WORD).padding([7, 10]).width(320).style(field),
                small("For the parts root owns (the helper, the rules). Used once, not kept. Without it, or where a device is off, Orbit shows the commands to finish by hand.".into()),
            ].spacing(8));
        }
        // What stands in the way, or what to know before the second click; then the button.
        let blocker = self.uninstall_blocker();
        let mut go = column![].spacing(8);
        if let Some(b) = &blocker {
            go = go.push(text(format!("Not now: {b}. Uninstall waits until it has finished.")).font(SANS).size(SMALL).color(rgb(pal.sel, 1.0)).width(Length::Fill));
        } else if self.ran.status.as_ref().is_some_and(|s| s.ready) {
            go = go.push(small("A model is running: it keeps running under Vade. Stop it under Models first if you want it gone.".into()));
        }
        let armed = self.armed.as_deref() == Some("uninstall");
        go = go.push(look::sure(if rack.is_some() { "Uninstall Orbit from the rack and this computer" } else { "Uninstall Orbit from this computer" }, armed, pal, blocker.is_none().then_some(Msg::Uninstall("go"))));
        if armed {
            go = go.push(text("Click again: this cannot be undone. The window closes at the end; a desktop notice says when everything is gone.").font(SANS).size(SMALL).color(rgb(pal.text, 1.0)).width(Length::Fill));
        }
        go = go.push(small("From a terminal: orbit uninstall (or orbit uninstall --here for this computer only).".into()));
        body = body.push(go);
        if let Some(n) = &self.note {
            body = body.push(small(n.clone()));
        }
        let body = body.spacing(16);
        container(scrollable(container(body).width(Length::Fill).align_x(Alignment::Center)).direction(bar()).style(thin).height(rect.h)).width(Length::Fill).into()
    }

    /// The setup views' own line: the devices and their logins, Vade on them, the cables, and looking for devices again.
    fn setup_line(&self) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        let mut line = row![].align_y(Alignment::Center);
        for (i, (label, to)) in [("Devices", Scene::Prepare), ("Network", Scene::Network), ("Vade", Scene::Engine), ("Cables", Scene::Cables), ("Theme", Scene::Theme), ("Scan devices", Scene::Search)].into_iter().enumerate() {
            if i > 0 {
                line = line.push(text("  ·  ").font(MONO).size(WORD).color(rgb(pal.faint, 1.0)));
            }
            // Removing Orbit is reached from the foot of Devices.
            let lit = self.scene == to || (to == Scene::Prepare && self.scene == Scene::Uninstall);
            line = line.push(word(label, lit, 1.0, pal, Msg::Go(to)));
        }
        container(row![line].align_y(Alignment::Center)).width(Length::Fill).height(SUB_H).align_x(Alignment::Center).into()
    }

    fn home_view(&self, o: f32) -> Element<'_, Msg> {
        use engine::State as Vade;
        let pal = self.field.palette().content();
        let starting = self.ran.running_jobs().any(|j| j.kind == "start");
        let head_name = self.head().map(|h| if h.name.is_empty() { h.address } else { h.name }).unwrap_or_default();
        let head_off = self.head().is_some_and(|h| self.not_answering(&h));
        // The rack's devices that do not answer, and those coming back: said by name, a few at most.
        let named = |list: Vec<String>| match list.len() {
            0 => String::new(),
            1 => list[0].clone(),
            2 => format!("{} and {}", list[0], list[1]),
            n => format!("{}, {} and {} more", list[0], list[1], n - 2),
        };
        let silent: Vec<String> = self.rack.as_ref().map(|r| r.device.iter().filter(|d| self.offline(d)).map(|d| if d.name.is_empty() { d.address.clone() } else { d.name.clone() }).collect()).unwrap_or_default();
        let all_off = self.rack.as_ref().is_some_and(|r| r.device.iter().filter(|d| !d.this).count() > 0 && r.device.iter().filter(|d| !d.this).all(|d| self.offline(d)));
        let sparks_off = self.rack.as_ref().is_some_and(|r| r.device.iter().any(|d| d.kind == "spark" && !d.this) && r.device.iter().filter(|d| d.kind == "spark" && !d.this).all(|d| self.offline(d)));
        let back = self.coming_back();
        let serving_now = self.ran.status.as_ref().is_some_and(|s| s.ready);
        let what = match &self.ran.status {
            // The head restarted and its disk waits for the password: nothing else can happen first.
            _ if self.locked_door.is_some() && self.unlocking.is_some() => format!("Type {head_name}'s disk password in the terminal{}", dots(self.field.time())),
            _ if self.locked_door.is_some() => format!("{head_name} is waiting for its disk password"),
            // After the password: the head starts, then the rack is asked again.
            _ if self.unlocked.is_some() && !back.is_empty() && self.there.get(&self.head().map(|h| h.address).unwrap_or_default()) != Some(&true) => format!("{head_name} is starting{}", dots(self.field.time())),
            _ if all_off => "The rack is off.".to_string(),
            _ if head_off => format!("{head_name} does not answer"),
            _ if sparks_off => "The Sparks are off.".to_string(),
            _ if !back.is_empty() && !serving_now => format!("{} {} coming back{}", named(back.clone()), if back.len() == 1 { "is" } else { "are" }, dots(self.field.time())),
            // A stop under way (from here, or Vade's own phase says so): it says that, not running or loading.
            Some(s) if !s.model.is_empty() && (self.ran.running_jobs().any(|j| j.kind == "stop") || (s.phase.contains("stop") && s.phase != "stopped")) => format!("{} is stopping{}", bar::title(&s.model), dots(self.field.time())),
            Some(s) if s.ready && s.active > 0 => format!("{} is answering", bar::title(&s.model)),
            Some(s) if s.ready => format!("{} is running{}", bar::title(&s.model), if s.copies > 1 { format!(" as {} replicas{}", s.copies, if s.paired { " on pairs" } else { "" }) } else { String::new() }),
            // A start from here: loading until the engine itself answers as ready.
            // With a percentage that moves, the dots are not needed (as on Models).
            _ if starting => format!("{} is loading{}", run::KNOWN[self.model].title, if self.progress > 0.01 { format!(" · {:.0} %", self.progress * 100.0) } else { dots(self.field.time()).to_string() }),
            // Vade says it is not healthy: what it is, not "getting ready" (that would never end).
            Some(s) if !s.trouble.is_empty() && !s.model.is_empty() && s.tunnel => format!("{} runs on the Sparks, but {head_name} lost its connection to it", bar::title(&s.model)),
            Some(s) if !s.trouble.is_empty() && !s.model.is_empty() => format!("{} needs attention", bar::title(&s.model)),
            // Vade's phase says it runs, but the engine does not take requests yet.
            Some(s) if self.ran.running() => format!("{} is getting ready{}", bar::title(&s.model), dots(self.field.time())),
            Some(s) if !s.model.is_empty() && !matches!(s.phase.as_str(), "" | "stopped") => format!("{} is loading{}", bar::title(&s.model), dots(self.field.time())),
            Some(_) => "Nothing is running.".to_string(),
            None if !silent.is_empty() => format!("{} {} offline", named(silent.clone()), if silent.len() == 1 { "is" } else { "are" }),
            None if self.vade.nodes.iter().any(|n| matches!(&n.state, Vade::Failed(why) if !prep::no_answer(why))) => "The rack is not prepared yet.".to_string(),
            None => format!("Asking the rack{}", dots(self.field.time())),
        };
        // The Sparks' graphics cards together, and their memory.
        // Only Sparks that answer count: an old reading of one that is off is not added in.
        let answering: Vec<&live::Reading> = self.rack.as_ref().map(|r| r.device.iter().filter(|d| !self.not_answering(d) && !self.out_of_reach(d)).filter_map(|d| self.lived.get(&d.address)).collect()).unwrap_or_default();
        let (watts, used, total) = answering.iter().fold((0.0, 0.0, 0.0), |a, r| (a.0 + r.watts, a.1 + r.used, a.2 + r.total));
        let sum = if answering.is_empty() { String::new() } else { format!("{watts:.0} W on the graphics cards · {used:.0} of {total:.0} GB memory in use") };
        // The engine's own address is the head's (localhost there): the key below is what other computers use.
        let under = sum;
        // One thing to do next, said as a button: finish the setup, start a model, or talk to the one that runs.
        // A device that is off or coming back is not a step of the setup: it is asked again by itself.
        let waited = |d: &rack::Device| self.offline(d) || self.came_back.contains_key(&d.address) || self.unlocked.is_some() || (self.failed_for_silence(&d.address) && self.there.get(&d.address) != Some(&true));
        let unprepared = self.vade.nodes.iter().any(|n| !waited(&n.device) && (matches!(n.state, Vade::Failed(_) | Vade::Missing) || matches!(n.access, engine::Access::No(_))));
        let serving = self.ran.status.as_ref().is_some_and(|s| s.ready);
        let next: Element<'_, Msg> = if self.locked_door.is_some() {
            column![
                act(format!("Unlock {head_name}"), true, o, pal, Some(Msg::Unlock)),
                text("A terminal opens at its unlock door; type the disk password there. The rack comes back by itself once it has started.").font(SANS).size(SMALL).color(rgb(pal.muted, o)),
            ]
            .spacing(8)
            .align_x(Alignment::Center)
            .into()
        } else if serving {
            // Talk to it, open it in a terminal, copy the key for other computers, stop it: alike, in words.
            let copied = self.key_copied.is_some_and(|t| self.field.time() - t < 1.6);
            let stopping = self.armed.as_deref() == Some("stop");
            let model = self.ran.status.as_ref().map(|s| bar::title(&s.model)).unwrap_or_default();
            let mut next = column![row![
                act("Chat with it", false, o, pal, Some(Msg::Go(Scene::Chat))),
                act(if self.open_in { "Open in  ▴" } else { "Open in  ▾" }, self.open_in, o, pal, Some(Msg::OpenIn)),
                act(if copied { "Key copied" } else { "API" }, copied, o, pal, Some(Msg::CopyKey)),
                act("Stop", stopping, o, pal, (!self.ran.busy()).then_some(if stopping { Msg::Disarm } else { Msg::Stop })),
            ].spacing(10)].spacing(10).align_x(Alignment::Center);
            // Stopping asks first, in plain words.
            if stopping {
                next = next.push(
                    column![
                        text(format!("Stop {model}?")).font(SANS).size(SMALL).color(rgb(pal.text, o)).width(Length::Fill).align_x(Alignment::Center),
                        row![act("Yes", true, o, pal, Some(Msg::Stop)), act("Cancel", false, o, pal, Some(Msg::Disarm))].spacing(10),
                    ]
                    .spacing(8)
                    .align_x(Alignment::Center)
                    .width(520),
                );
            }
            if self.open_in {
                // A session with the running model, in a terminal: Vade's own chat, or a coding agent Vade wires to it.
                let mut ways = row![].spacing(8);
                for (name, words) in term::PROGRAMS.iter() {
                    ways = ways.push(act(*name, false, o, pal, Some(Msg::Term(words))));
                }
                next = next.push(ways).push(text("Vade chat opens on the head; the agents open on this computer, in your home folder, already connected (same as `orbit code` in a terminal).").font(SANS).size(SMALL).color(rgb(pal.muted, o)));
            }
            next.into()
        } else if let Some(s) = self.ran.status.as_ref().filter(|s| !s.trouble.is_empty() && !s.model.is_empty() && !s.phase.contains("stop") && !self.ran.running_jobs().any(|j| j.kind == "stop")) {
            // Vade says it is not healthy: its advice is to stop it before it is started again.
            let stopping = self.armed.as_deref() == Some("stop");
            let why = if s.tunnel { format!("The Sparks still hold it, but {head_name} restarted and its connection to them did not come back. Vade asks to stop it before it is started again.") } else { format!("Vade says: {} Stop it, then start it again.", s.trouble) };
            let mut next = column![act("Stop", stopping, o, pal, (!self.ran.busy()).then_some(if stopping { Msg::Disarm } else { Msg::Stop }))].spacing(10).align_x(Alignment::Center);
            if stopping {
                next = next.push(row![act("Yes", true, o, pal, Some(Msg::Stop)), act("Cancel", false, o, pal, Some(Msg::Disarm))].spacing(10));
            }
            next.push(text(why).font(SANS).size(SMALL).color(rgb(pal.muted, o)).width(520).align_x(Alignment::Center)).into()
        } else if unprepared {
            act("Finish the setup", true, o, pal, Some(Msg::Go(Scene::Prepare)))
        } else if self.ran.status.is_some() && !self.ran.running() && !sparks_off && !all_off && !head_off {
            act("Start a model", true, o, pal, Some(Msg::Go(Scene::Run)))
        } else {
            Space::new(0, 38).into()
        };
        column![
            self.rack_map(o),
            text(what).font(SANS).size(LEAD).color(rgb(pal.text, o)),
            text(under).font(MONO).size(SMALL).color(rgb(pal.muted, o)),
            Space::with_height(16),
            next,
        ]
        .spacing(6)
        .align_x(Alignment::Center)
        .into()
    }

    /// Setup › Cables: the ring as drawn, Vade's check, what the cabling allows, then one box per
    /// cable with its two rails (ports, addresses, health, a speed test), and the addresses to set.
    fn cables_view(&self) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        let rect = self.search_rect();
        let width = (self.size.width - 120.0).clamp(rect.w.min(520.0), 860.0);
        let v = &self.wired;
        let label = |s: String| text(s).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0));
        let small = |s: String| text(s).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0));
        let mono = |s: String, c: [u8; 3]| text(s).font(MONO).size(SMALL).color(rgb(c, 1.0));
        let quiet = |t: String, m: Option<Msg>| {
            let live = m.is_some();
            button(text(t).font(MONO).size(SMALL)).padding([0, 6]).on_press_maybe(m).style(move |_, status| button::Style {
                background: None,
                text_color: rgb(if !live { pal.faint } else if matches!(status, button::Status::Hovered) { pal.sel } else { pal.ink3 }, 1.0),
                ..button::Style::default()
            })
        };
        let mut body = column![].spacing(22).width(width);
        if v.looking {
            body = body.push(small("asking every Spark what it sees on its fast ports…".into()));
            return container(container(body).width(Length::Fill).align_x(Alignment::Center)).width(Length::Fill).height(rect.h).into();
        }
        // The Sparks in the order the cables join them, so the ring is drawn as a ring.
        let mut names: Vec<String> = vec![];
        let host = |i: usize| v.ports.get(i).map(|p| p.host.clone()).unwrap_or_default();
        let mut at = v.links.first().map(|(i, _)| host(*i)).unwrap_or_default();
        while !at.is_empty() && !names.contains(&at) {
            names.push(at.clone());
            at = v.links.iter().filter_map(|(i, j)| if host(*i) == at { Some(host(*j)) } else if host(*j) == at { Some(host(*i)) } else { None }).find(|h| !names.contains(h)).unwrap_or_default();
        }
        for p in &v.ports {
            if !names.contains(&p.host) {
                names.push(p.host.clone());
            }
        }
        if !v.links.is_empty() {
            let cables: Vec<map::Cable> = v
                .links
                .iter()
                .filter_map(|(i, j)| {
                    let (a, b) = (v.ports.get(*i)?, v.ports.get(*j)?);
                    // Moving data: its rate instead of the link's speed.
                    let moving = live_rate(&self.cable_now, a).filter(|r| *r > 20e6);
                    let speed = match moving {
                        Some(r) => format!("{:.1} GB/s", r / 1e9),
                        None if a.speed >= 1000 => format!("{}G", a.speed / 1000),
                        None => format!("{}M", a.speed),
                    };
                    Some(map::Cable { a: names.iter().position(|n| *n == a.host)?, b: names.iter().position(|n| *n == b.host)?, rail: a.rail(), speed, ok: cables::verdict(a, b).is_ok() })
                })
                .collect();
            let lit = self.ran.status.as_ref().is_some_and(|s| s.ready);
            body = body.push(column![
                container(canvas(map::RingMap { pal, sparks: names.clone(), cables, serving: lit, active: lit && (self.ran.status.as_ref().is_some_and(|s| s.active > 0) || self.talked.busy), time: self.field.time() }).width(Length::Fixed(width.min(720.0))).height(280)).width(Length::Fill).align_x(Alignment::Center),
                container(small("Each line is one rail of a fast cable, with its speed; a cable has two. A line marked \u{201c}check\u{201d} needs a look: its box below says why.".into())).width(Length::Fill).align_x(Alignment::Center),
            ].spacing(6));
        }
        if let Some(e) = &v.error {
            body = body.push(small(e.clone()));
        }

        // The check: Vade's own words, and the rails that have what it asks for.
        let fine = v.links.iter().filter(|(i, j)| cables::verdict(&v.ports[*i], &v.ports[*j]).is_ok()).count();
        let mut check = column![label("CHECK".into())].spacing(8);
        if let Some(vc) = &self.vade_cable {
            let said: Element<'_, Msg> = match vc.lock().unwrap().clone() {
                None => small("Vade checks the cables (ports, which port sees which, a ping over each rail)…".into()).into(),
                Some(Ok(c)) if c.ok => column![mono(format!("Vade: all right · {} links", c.links), pal.ink3), small(format!("The ring: {}", c.order.join(" → ")))].spacing(4).into(),
                Some(Ok(c)) => mono(format!("Vade: not right: {}", if c.faults.is_empty() { "it did not say why".to_string() } else { c.faults.join(" · ") }), pal.sel).into(),
                Some(Err(e)) => small(e).into(),
            };
            check = check.push(said);
        }
        if v.links.is_empty() {
            check = check.push(small("No Spark sees another on a fast port. A cable shows up here once both ends are plugged in and the link is up.".into()));
        } else {
            let unplugged = v.ports.iter().filter(|p| !p.up).count();
            check = check.push(small(format!("{fine} of {} rails have what Vade asks for: an address at both ends in a subnet of their own, MTU 9000, the same speed.{}", v.links.len(), if unplugged > 0 { format!(" {unplugged} fast ports have no link.") } else { String::new() })));
        }
        body = body.push(check);

        // What this cabling allows: Vade runs a model on 1, 2, 4 or 8 Sparks, the Sparks of more
        // than one joined by cables.
        if !v.links.is_empty() {
            let (pairs, ring) = cables::allows(v);
            let sparks = self.sparks().len();
            let mut allows = column![label("WHAT YOUR CABLING ALLOWS".into())].spacing(6);
            let ready = |yes: bool| mono(if yes { "yes".into() } else { "not yet".into() }, if yes { pal.ink3 } else { pal.faint });
            let line = |what: String, yes: bool, how: String| row![mono(what, pal.text).width(130), ready(yes).width(70), small(how).width(Length::Fill)].spacing(10);
            allows = allows.push(line("One Spark".into(), sparks > 0, format!("any of the {sparks}")));
            allows = allows.push(line("Two Sparks".into(), !pairs.is_empty(), if pairs.is_empty() { "no pair is ready: see the cables below".into() } else { pairs.iter().map(|(a, b)| format!("{a} + {b}")).collect::<Vec<_>>().join(" · ") }));
            if sparks >= 4 {
                let (yes, how) = match ring {
                    Some(n) if n == 4 || n == 8 => (true, format!("all {n} in one closed ring")),
                    Some(n) => (false, format!("{n} form a ring, but Vade runs models on 1, 2, 4 or 8 Sparks")),
                    None => (false, "the cables do not close a ring over all of them".into()),
                };
                allows = allows.push(line(format!("{} together", if sparks >= 8 && ring == Some(8) { "Eight" } else { "Four" }), yes, how));
            }
            body = body.push(allows);
        }

        // One box per cable (two Sparks), its rails under it, in the ring's order.
        if !v.links.is_empty() {
            let live = &self.cable_now;
            let at = |h: &str| names.iter().position(|n| n == h).unwrap_or(usize::MAX);
            let mut groups: Vec<((String, String), Vec<usize>)> = vec![];
            for (k, (i, j)) in v.links.iter().enumerate() {
                let (a, b) = (&v.ports[*i], &v.ports[*j]);
                let pair = if at(&a.host) <= at(&b.host) { (a.host.clone(), b.host.clone()) } else { (b.host.clone(), a.host.clone()) };
                match groups.iter_mut().find(|(p, _)| *p == pair) {
                    Some((_, ks)) => ks.push(k),
                    None => groups.push((pair, vec![k])),
                }
            }
            // Around the ring: the cable that closes it last.
            groups.sort_by_key(|((x, y), _)| {
                let (p, q) = (at(x), at(y));
                if q == p + 1 { p } else { usize::MAX - 1 }
            });
            let mut boxes = column![label(format!("THE CABLES · {}", groups.len()))].spacing(10);
            for ((x, y), ks) in &groups {
                let rails: Vec<(&cables::Port, &cables::Port, usize)> = ks.iter().map(|k| {
                    let (i, j) = v.links[*k];
                    let (a, b) = (&v.ports[i], &v.ports[j]);
                    if a.host == *x { (a, b, *k) } else { (b, a, *k) }
                }).collect();
                let bad = rails.iter().find_map(|(a, b, _)| cables::verdict(a, b).err());
                let (a0, _, _) = rails[0];
                let summary = match &bad {
                    None => (format!("{} Gb/s · MTU {} · ok", a0.speed / 1000, a0.mtu), pal.ink3),
                    Some(_) => ("check".to_string(), pal.sel),
                };
                let mut card = column![row![
                    text(format!("{x}  ↔  {y}")).font(MONO).size(WORD).color(rgb(pal.text, 1.0)),
                    Space::with_width(Length::Fill),
                    mono(summary.0, summary.1),
                ].align_y(Alignment::Center)].spacing(6);
                if rails.len() == 1 {
                    card = card.push(small("Only one rail of this cable has a link: the cable may sit loose, or it is a cable with one rail.".into()));
                }
                for (a, b, k) in rails {
                    let ip = |p: &cables::Port| p.ip.split('/').next().unwrap_or("").to_string();
                    let end = |p: &cables::Port| if p.ip.is_empty() { p.name.clone() } else { format!("{} {}", p.name, ip(p)) };
                    // Its health, from both ends: a link slower than its ports can go, errors, drops.
                    let health = |p: &cables::Port| live.health.get(&(p.spark.clone(), p.name.clone())).copied().unwrap_or((0, 0));
                    let (ea, da) = health(a);
                    let (eb, db) = health(b);
                    let mut trouble: Vec<String> = vec![];
                    if let Err(why) = cables::verdict(a, b) {
                        trouble.push(why);
                    }
                    if a.up && a.speed > 0 && a.speed < 200_000 {
                        trouble.push(format!("runs at {} Gb/s, not 200: reseat or swap the cable", a.speed / 1000));
                    }
                    if ea + eb > 0 {
                        trouble.push(format!("{} errors", ea + eb));
                    }
                    // Each port counts its first link after the Spark starts (down, then up): only more is a drop.
                    let drops = (da.saturating_sub(2) + db.saturating_sub(2)) / 2;
                    if drops > 0 {
                        trouble.push(format!("dropped {drops} time{} since start", if drops == 1 { "" } else { "s" }));
                    }
                    let key = cables::test_key(a, b);
                    let testing = live.testing.as_deref() == Some(key.as_str());
                    let mut state: Vec<String> = vec![match live_rate(live, a) {
                        Some(r) if r > 1e6 => format!("{:.2} GB/s now", r / 1e9),
                        Some(_) => "quiet".to_string(),
                        None => "…".to_string(),
                    }];
                    if trouble.is_empty() {
                        state.push("healthy".into());
                    }
                    if let Some(t) = live.tests.get(&key) {
                        state.push(format!("test: {t}"));
                    }
                    let ok = cables::verdict(a, b).is_ok();
                    let test = if testing { mono(format!("testing{}", dots(self.field.time())), pal.ink3).into() } else { Element::from(quiet("Test speed".into(), (live.testing.is_none() && ok).then_some(Msg::CableTest(k)))) };
                    let mut rail = column![row![
                        mono(format!("{}  ↔  {}", end(a), end(b)), pal.muted).width(Length::Fill),
                        mono(state.join(" · "), pal.muted),
                        test,
                    ].spacing(12).align_y(Alignment::Center)].spacing(2);
                    if !trouble.is_empty() {
                        rail = rail.push(mono(trouble.join(" · "), pal.sel));
                    }
                    card = card.push(rail);
                }
                boxes = boxes.push(container(card).padding([10, 14]).width(Length::Fill).style(move |_| boxed(pal, false)));
            }
            boxes = boxes.push(small("Every cable has two rails (two network cards share one socket). A speed test sends 4 GiB over one rail; nothing is written to disk.".into()));
            body = body.push(boxes);
        }

        let plan = cables::propose(v, 77);
        if !plan.is_empty() {
            let mut set = column![label("ADDRESSES FOR THE CABLES THAT HAVE NONE".into())].spacing(8);
            let mut lines = column![].spacing(3);
            for (spark, ports) in &plan {
                let host = v.ports.iter().find(|p| p.spark == *spark).map(|p| p.host.clone()).unwrap_or_else(|| spark.clone());
                for (port, ip) in ports {
                    lines = lines.push(row![mono(host.clone(), pal.text).width(140), mono(port.clone(), pal.muted).width(150), mono(format!("{ip}  MTU 9000"), pal.text)].spacing(10));
                }
            }
            set = set.push(lines);
            let lacking: Vec<String> = plan.keys().filter(|s| !v.helper.contains(*s)).map(|s| v.ports.iter().find(|p| p.spark == *s).map(|p| p.host.clone()).unwrap_or_else(|| s.clone())).collect();
            set = set.push(small("Following Vade's network guide: each rail of each cable gets a /24 of its own, .1 at the port-0 end and .2 at the port-1 end, none of them a subnet any Spark already uses. Setting them writes /etc/netplan/60-orbit-app-ring.yaml on each Spark through the helper and applies it; the Sparks' ordinary network is not touched.".into()));
            if lacking.is_empty() {
                let armed = self.armed.as_deref() == Some("cables");
                set = set.push(if armed { look::sure("Set these addresses", true, pal, v.doing.is_none().then_some(Msg::CablesSet)) } else { act("Set these addresses", true, 1.0, pal, v.doing.is_none().then_some(Msg::CablesSet)) });
            } else {
                set = set.push(small(format!("Setting them needs the helper on {}: click that Spark and install it first.", lacking.join(", "))));
            }
            body = body.push(set);
        }
        let mut end = column![].spacing(8);
        if let Some(line) = v.doing.as_ref().map(|d| format!("{d}…")).or(v.said.clone()) {
            end = end.push(small(line));
        }
        body = body.push(end.push(again(v.looking || self.just_asked("cables"), self.field.time(), pal, v.doing.is_none().then_some(Msg::Again))));
        // One page that scrolls as a whole, with room under its end.
        container(scrollable(container(column![body, Space::with_height(16)]).width(Length::Fill).align_x(Alignment::Center)).height(rect.h)).width(Length::Fill).into()
    }

    fn history_view(&self) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        let rect = self.search_rect();
        let width = rect.w.min(900.0);
        let k = &self.kept;
        let label = |s: &'static str| text(s).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0));
        let small = |s: String| text(s).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0));
        let head = self.head().map(|h| if h.name.is_empty() { h.address } else { h.name }).unwrap_or_default();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        let count = |n: f64| if n >= 1e6 { format!("{:.2} M", n / 1e6) } else if n >= 1e3 { format!("{:.1} K", n / 1e3) } else { format!("{n:.0}") };
        // Nothing written down yet and none on its way: what the keeper is and how to get it.
        let empty = !k.looking && k.lines.is_empty() && k.days.is_empty() && !k.installed;
        // While the head is asked the first time, the page stands as it will, with dashes: nothing jumps in later.
        let waiting = k.looking && k.lines.is_empty() && k.days.is_empty();
        let mut body = column![].spacing(12).width(width);
        if empty {
            body = body.push(small(format!("Nothing has been written down yet. Usage needs something that stays on: the keeper, a small script that runs on {head} as your own service there (no root). Once a minute it writes one line: what is running, the tokens written and read (from Vade's own counters), and the watts of the Sparks' graphics cards. It can also bring the model back after a power cut.")));
        } else {
            let dash = |s: String| if waiting { "–".to_string() } else { s };
            let tile = |title: &'static str, value: String, under: String| column![text(title).font(MONO).size(11.5).color(rgb(pal.muted, 1.0)), text(dash(value)).font(MONO).size(20).color(rgb(pal.text, 1.0)), text(under).font(MONO).size(11.5).color(rgb(pal.muted, 1.0))].spacing(2).width(Length::Fill);
            // Power and what it costs: the days are added up on the head, in its own time zone.
            let energy = self.rack.as_ref().map(|r| r.energy.clone()).unwrap_or_default();
            let today = (now + k.zone).div_euclid(86_400);
            let since = |n: i64| k.days.iter().filter(|d| d.day > today - n).copied().collect::<Vec<_>>();
            let (one, month) = (since(1), since(30));
            let money = |kwh: f64| if energy.price > 0.0 { format!("{}{:.2}", energy.sign(), kwh * energy.price as f64) } else { "no price yet".to_string() };
            let (kwh_today, kwh_month) = (keep::kwh(&one, energy.other_watts), keep::kwh(&month, energy.other_watts));
            let cards: f32 = self.lived.values().map(|r| r.watts).sum();
            // A meter at the wall: its watts now, and the days it measured.
            let meter = k.meter.as_ref();
            let wall = meter.and_then(|m| m.watts);
            let measured = meter.is_some();
            // A meter being connected: the tile turns until its first reading is in.
            let pairing = matches!(self.meter_job, Some("pair" | "connect")) && k.doing.is_some();
            let turning = |title: &'static str, under: String| column![text(title).font(MONO).size(11.5).color(rgb(pal.muted, 1.0)), container(look::spinner(self.field.time(), 18.0, rgb(pal.ink3, 1.0))).height(26).center_y(26), text(format!("{under}{}", dots(self.field.time()))).font(MONO).size(11.5).color(rgb(pal.muted, 1.0))].spacing(2).width(Length::Fill);
            let written_month: f64 = month.iter().map(|d| d.written).sum();
            // In all: only what the meter measured at the wall, from its first day.
            let (kwh_all, all_from) = keep::measured(&k.days);
            let from_day = all_from.map(|d| {
                let ((y, mo, dd), (ty, _, _)) = (grid::civil(d), grid::civil(today));
                let m = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][(mo as usize).clamp(1, 12) - 1];
                if y == ty { format!("{dd} {m}") } else { format!("{dd} {m} {y}") }
            });
            let day = keep::sum(&k.lines, now - 86_400);
            let mut power = column![
                row![label("POWER AND WHAT IT COSTS"), act("i", self.energy_info, 1.0, pal, Some(Msg::EnergyInfo))].spacing(10).align_y(Alignment::Center),
            ]
            .spacing(8);
            // What these numbers are, and what they leave out.
            if self.energy_info {
                let said: Vec<(&str, String)> = if let Some(m) = meter {
                    vec![
                        ("now", format!("measured at the wall: the whole rack's power as {} reports it, every 10 seconds.", m.source)),
                        ("today, 30 days", format!("the keeper on {head} writes down the wall's watts once a minute; each minute counts its watts for its length. Days before the meter (and minutes it did not answer) count the graphics cards plus your estimate, as before. Days run in {head}'s time zone.")),
                        ("cost", "the kWh times your price.".into()),
                        ("per M tokens", "the cost of the last 30 days, idle time included, divided by the tokens written in those 30 days.".into()),
                        ("in all", format!("only what the meter measured at the wall{}, times your price: no estimate. Days before the meter and minutes it did not answer are left out.", from_day.as_ref().map(|d| format!(", since {d}")).unwrap_or_default())),
                        ("gaps", format!("while {head} is off or waits for its disk password, nothing is written down: such a gap counts two minutes at most.")),
                    ]
                } else { vec![
                    ("now", "the graphics cards' power as the Sparks report it this moment, plus your estimate for the rest of the rack.".into()),
                    ("today, 30 days", format!("the keeper on {head} writes down the graphics cards' watts once a minute; each minute counts its watts for its length. Your estimate is added for every minute written down. Days run in {head}'s time zone.")),
                    ("cost", "the kWh times your price.".into()),
                    ("per M tokens", "the cost of the last 30 days, idle time included, divided by the tokens written in those 30 days.".into()),
                    ("in all", "only what a meter measures at the wall, so nothing until there is one.".into()),
                    ("not measured", "the rest of each Spark (processor, memory, network cards, SSD, fan, its power supply) and every other device (switch, storage, the head): the Sparks only report their graphics cards. These are in the numbers only as your estimate, so the bill at the wall is higher than the graphics cards alone.".into()),
                    ("gaps", format!("while {head} is off or waits for its disk password, nothing is written down: such a gap counts two minutes at most.")),
                ] };
                let mut words = column![].spacing(6);
                for (k, v) in said {
                    words = words.push(row![text(k).font(MONO).size(11.5).color(rgb(pal.muted, 1.0)).width(110), text(v).font(SANS).size(SMALL).color(rgb(pal.text, 1.0)).width(Length::Fill)].spacing(10));
                }
                power = power.push(container(words).padding([10, 14]).width(Length::Fill).style(move |_| container::Style { background: Some(Background::Color(rgb(pal.ink1, 0.35))), border: Border { color: rgb(pal.faint, 0.5), width: 1.0, radius: RADIUS.into() }, ..container::Style::default() }));
            }
            let power = power.push(
                row![
                    match (measured, wall) {
                        _ if pairing => turning("now", "pairing".into()),
                        (true, Some(w)) => tile("now", format!("{w:.0} W"), "at the wall".into()),
                        (true, None) if meter.is_some_and(|m| m.waiting) => turning("now", "first reading".into()),
                        (true, None) => tile("now", "–".into(), "the meter does not answer".into()),
                        _ => tile("now", format!("{:.0} W", cards + energy.other_watts), if energy.other_watts > 0.0 { format!("+{:.0} W rest", energy.other_watts) } else { "graphics cards".into() }),
                    },
                    tile("today", format!("{kwh_today:.2} kWh"), money(kwh_today)),
                    tile("30 days", format!("{kwh_month:.1} kWh"), money(kwh_month)),
                    tile("per M tokens", if energy.price > 0.0 && written_month > 0.0 { format!("{}{:.2}", energy.sign(), kwh_month * energy.price as f64 / written_month * 1e6) } else { "–".into() }, "written, 30 days".into()),
                    match &from_day {
                        Some(d) => tile("in all", format!("{kwh_all:.1} kWh"), format!("{} · since {d}", money(kwh_all))),
                        None => tile("in all", "–".into(), "needs a meter at the wall".into()),
                    },
                ]
                .spacing(10),
            );
            let tokens = column![
                label("TOKENS · THE LAST 24 HOURS"),
                row![
                    tile("written", count(day.written), "tokens".into()),
                    tile("read", count(day.read), "tokens".into()),
                    tile("model ready", format!("{:.1} h", day.ready / 60.0), "of 24".into()),
                    tile("cards", format!("{:.2} kWh", day.kwh), "not the wall".into()),
                ]
                .spacing(10),
            ]
            .spacing(8);
            body = body.push(power);
            // The price and the rest of the rack's draw, on one line.
            let field = move |_: &Theme, status: text_input::Status| text_input::Style {
                background: Background::Color(rgb(pal.bg, 0.72)),
                border: Border { color: rgb(if matches!(status, text_input::Status::Focused) { pal.ink3 } else { pal.ink1 }, 1.0), width: 1.0, radius: RADIUS.into() },
                icon: rgb(pal.muted, 1.0),
                placeholder: rgb(pal.faint, 1.0),
                value: rgb(pal.text, 1.0),
                selection: rgb(pal.ink2, 1.0),
            };
            let (price, other, currency) = &self.energy_typed;
            let coin = |sign: &'static str, code: &'static str| act(sign, currency == code, 1.0, pal, Some(Msg::Currency(code)));
            let words = |s: &'static str| text(s).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0));
            let save = act("Save", true, 1.0, pal, Some(Msg::EnergySave));
            let price_row = row![
                words("one kWh costs"),
                text_input("31", price).on_input(Msg::Price).on_submit(Msg::EnergySave).font(MONO).size(WORD).padding([6, 10]).width(80).style(field),
                words(if currency == "USD" { "¢" } else { "ct" }),
                coin("€", "EUR"),
                coin("$", "USD"),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            // Two short lines, so that nothing is squeezed in a narrow window. With a meter the
            // estimate for the rest goes: the wall says it all (older days keep theirs).
            body = body.push(if measured {
                column![price_row.push(save)]
            } else {
                column![
                    price_row,
                    row![
                        words("the rest of the rack draws"),
                        text_input("0", other).on_input(Msg::OtherWatts).on_submit(Msg::EnergySave).font(MONO).size(WORD).padding([6, 10]).width(64).style(field),
                        words("W"),
                        save,
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                ]
                .spacing(8)
            });
            // The meter: which one measures, or the ways to connect one.
            let free = k.doing.is_none();
            let doing = self.meter_job.and_then(|_| k.doing.as_ref().map(|d| format!("{d}…")).or(k.said.clone()));
            let busy = |job: &str| self.meter_job == Some(job) && k.doing.is_some();
            // While a job runs its words stand right under its button; after it, under the card.
            let (doing_here, doing) = if k.doing.is_some() { (doing, None) } else { (None, doing) };
            if let Some(m) = meter {
                let off = self.armed.as_deref() == Some("meter off");
                body = body.push(row![
                    small(format!("Measured at the wall by {}.", m.source)),
                    if busy("disconnect") { look::working("Disconnecting", self.field.time(), pal) } else { look::sure("Disconnect", off, pal, free.then_some(Msg::Meter("disconnect"))) },
                ].spacing(10).align_y(Alignment::Center));
                if off {
                    body = body.push(small("Click Disconnect again: Orbit stops reading it; what it measured stays in the history.".into()));
                }
            } else {
                body = body.push(small("The Sparks report their graphics cards only: add an estimate for the rest, or measure the rack at the wall.".into()));
                body = body.push(act("Measure the whole rack…", self.meter_open, 1.0, pal, Some(Msg::Meter("open"))));
                if self.meter_open {
                    let way = |s: &'static str| text(s).font(MONO).size(11.5).color(rgb(pal.muted, 1.0)).width(130);
                    let ways = column![
                        small("A plug or meter the whole rack hangs on, that measures power. Orbit only reads it; it never switches it.".into()),
                        row![
                            way("Matter plug"),
                            text_input("pairing code", &self.meter_code).on_input(Msg::MeterCode).on_submit(Msg::Meter("pair")).font(MONO).size(WORD).padding([6, 10]).width(170).style(field),
                            if busy("pair") { look::working("Pairing", self.field.time(), pal) } else { act("Pair", true, 1.0, pal, (free && !self.meter_code.trim().is_empty()).then_some(Msg::Meter("pair"))) },
                        ].spacing(8).align_y(Alignment::Center),
                        row![Space::with_width(138), small(doing_here.clone().filter(|_| busy("pair")).unwrap_or_default())],
                        row![Space::with_width(138), small(format!("In the plug's app on your phone, choose to pair it with one more app, and paste the code it shows here. Orbit installs Node.js on {head} if it is missing."))],
                        row![
                            way("Shelly, Tasmota"),
                            text_input("address", &self.meter_address).on_input(Msg::MeterAddress).on_submit(Msg::Meter("connect")).font(MONO).size(WORD).padding([6, 10]).width(170).style(field),
                            if busy("connect") { look::working("Asking", self.field.time(), pal) } else { act("Connect", true, 1.0, pal, (free && !self.meter_address.trim().is_empty()).then_some(Msg::Meter("connect"))) },
                        ].spacing(8).align_y(Alignment::Center),
                        row![Space::with_width(138), small(doing_here.clone().filter(|_| busy("connect")).unwrap_or_default())],
                        row![
                            way("any other"),
                            act("Copy prompt for your agent", true, 1.0, pal, Some(Msg::Meter("prompt"))),
                        ].spacing(8).align_y(Alignment::Center),
                    ]
                    .spacing(8);
                    body = body.push(container(ways).padding([10, 14]).width(Length::Fill).style(move |_| container::Style { background: Some(Background::Color(rgb(pal.ink1, 0.35))), border: Border { color: rgb(pal.faint, 0.5), width: 1.0, radius: RADIUS.into() }, ..container::Style::default() }));
                }
            }
            if let Some(line) = doing {
                body = body.push(small(line));
            }
            body = body.push(Space::with_height(4)).push(tokens);
            if let Some(note) = &self.note {
                body = body.push(text(note.as_str()).font(SANS).size(SMALL).color(rgb(pal.text, 1.0)));
            }
            // Every day of the last half year as a square; the pointer on one opens its card.
            let weekday = (today + 3).rem_euclid(7) as usize;
            let span = grid::span(weekday) as i64;
            let per_day: Vec<f64> = (today - span + 1..=today).map(|d| k.days.iter().find(|x| x.day == d).map_or(0.0, |x| x.written)).collect();
            let (busiest, total) = (per_day.iter().cloned().fold(0.0, f64::max), k.days.iter().map(|d| d.written).sum::<f64>());
            let busiest_day = k.days.iter().filter(|d| d.written > 0.0).max_by(|a, b| a.written.total_cmp(&b.written)).map(|d| {
                let (_, m, dd) = grid::civil(d.day);
                const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
                format!("{dd} {}", MONTHS[m as usize - 1])
            });
            let (_, m, d) = grid::civil(today);
            let focus = self.hover.as_ref().filter(|_| self.hover_scene == Scene::History).and_then(|h| match h.target { hover::Target::Day(i) => Some((i, hover::opened(h.since))), _ => None });
            // The squares take the room the page has left (the rest of it is about 470 points high).
            // And no wider than the page: in a narrow window the squares get smaller, so that the
            // newest weeks (at the right) are never cut off.
            let by_width = (width - grid::LEFT) / grid::WEEKS as f32 - grid::GAP;
            let cell = ((rect.h - 470.0) / 7.0 - grid::GAP).clamp(grid::CELL, 22.0).min(by_width).max(6.0);
            let squares = canvas(grid::Grid { pal, cell, days: per_day, weekday, month: m, day: d, focus, hover: |h| match h {
                Ok((i, r)) => Msg::Hover(Some((hover::Target::Day(i), r))),
                Err(i) => Msg::Unhover(hover::Target::Day(i)),
            } }).width(grid::width(cell)).height(grid::height(cell));
            // Less to more, as the squares are shaded.
            let swatch = |c: [u8; 3], a: f32| container(Space::new(11.0, 11.0)).style(move |_| container::Style { background: Some(Background::Color(rgb(c, a))), border: Border { radius: 2.0.into(), ..Border::default() }, ..container::Style::default() });
            let legend = row![words("less"), swatch(pal.ink1, 0.45), swatch(pal.ink2, 0.55), swatch(pal.ink2, 1.0), swatch(pal.ink3, 0.85), swatch(pal.sel, 1.0), words("more")].spacing(4).align_y(Alignment::Center);
            let grid_side = column![label("TOKENS · DAY BY DAY"), squares, row![Space::with_width(grid::LEFT), legend]].spacing(8);
            // Under the squares, as tiles: they fit any width.
            let days_with = k.days.iter().filter(|d| d.written > 0.0 && d.day > today - 400).count();
            let sums = row![
                tile("in all", count(total), "tokens written".into()),
                tile("busiest day", if busiest > 0.0 { count(busiest) } else { "–".into() }, busiest_day.map(|d| d.to_string()).unwrap_or_default()),
                tile("days with tokens", format!("{days_with}"), "the last 400 days".into()),
                Space::with_width(Length::Fill),
            ]
            .spacing(10);
            body = body.push(Space::with_height(4)).push(grid_side).push(sums);
        }
        // The keeper: what it does, its switch, its buttons.
        let mut keeper = column![label("THE KEEPER")].spacing(6);
        if !k.looking || !k.lines.is_empty() {
            let free = k.doing.is_none();
            let armed = |key: &str| self.armed.as_deref() == Some(key);
            if k.installed {
                // The model that would come back, by its name only (the whole command is long).
                let model = k.wanted.split_whitespace().skip_while(|w| *w != "up").nth(1).map(bar::title);
                let back = if !k.comeback { "A model does not come back by itself after a power cut.".to_string() } else { model.map_or("The next model you start comes back after a power cut.".to_string(), |m| format!("After a power cut {m} comes back.")) };
                // The switch on its line, the buttons under it: nothing is squeezed in a narrow window.
                keeper = keeper.push(switch("Bring the model back after a power cut", k.comeback, pal, free.then_some(Msg::Keeper(if k.comeback { "comeback off" } else { "comeback on" }))));
                keeper = keeper.push(row![
                    look::sure("Remove the keeper", armed("remove"), pal, free.then_some(Msg::Keeper("remove"))),
                    again(k.looking || self.just_asked("keeper"), self.field.time(), pal, free.then_some(Msg::Keeper("look"))),
                ].spacing(10).align_y(Alignment::Center));
                keeper = keeper.push(small(if armed("remove") { "Click Remove the keeper again: its service stops; the history it wrote stays.".to_string() } else { format!("It runs on {head}. {back}") }));
            } else {
                keeper = keeper.push(row![act(if armed("install") { "Click again to install it".to_string() } else { format!("Install the keeper on {head}") }, true, 1.0, pal, (free && !self.reach.is_empty()).then_some(Msg::Keeper("install"))), again(k.looking || self.just_asked("keeper"), self.field.time(), pal, free.then_some(Msg::Keeper("look")))].spacing(10));
                keeper = keeper.push(small(format!("Not installed. Installing puts three files on {head}: ~/.orbit-app/keeper.sh, the list of Sparks beside it, and ~/.config/systemd/user/orbit-app-keeper.service, then starts it. No root, nothing on the Sparks.")));
            }
            if let Some(line) = k.doing.as_ref().map(|d| format!("{d}…")).or(k.said.clone()).filter(|_| self.meter_job.is_none()) {
                keeper = keeper.push(small(line));
            }
        } else {
            keeper = keeper.push(small(format!("asking {head}…")));
        }
        body = body.push(Space::with_height(4)).push(keeper);
        // One page: it fits the frame; a very small window can still move it, without a bar.
        let page = scrollable(container(body).width(Length::Fill).align_x(Alignment::Center)).direction(scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(0).scroller_width(0))).height(rect.h);
        container(page).width(Length::Fill).into()
    }

    fn chat_view(&self) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        let rect = self.search_rect();
        let width = rect.w.min(860.0);
        let small = |s: String| text(s).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0));
        let way = self.line.lock().unwrap().as_ref().map(|r| r.as_ref().map(|_| ()).map_err(|e| e.clone()));
        if !self.can_talk() {
            return container(column![text("Nothing is running.").font(SANS).size(LEAD).color(rgb(pal.text, 1.0)), small("Start a model under Models, then talk to it here.".into())].spacing(8).align_x(Alignment::Center)).width(Length::Fill).height(rect.h).align_x(Alignment::Center).align_y(Alignment::Center).into();
        }
        let t = &self.talked;
        let mut turns = column![].spacing(14).width(width);
        if t.turns.is_empty() {
            let who = self.ran.status.as_ref().filter(|s| s.ready).map(|s| s.model.clone()).unwrap_or_else(|| "the model".into());
            turns = turns.push(small(format!("You are talking to {who}, over Vade's own address on the head. Nothing is kept after the app closes.")));
        }
        for turn in &t.turns {
            if turn.role == "user" {
                turns = turns.push(row![text("›").font(MONO).size(BODY).color(rgb(pal.ink3, 1.0)), text(turn.text.as_str()).font(MONO).size(WORD).color(rgb(pal.muted, 1.0))].spacing(10));
            } else {
                let mut answer = column![].spacing(6);
                if !turn.thinking.is_empty() {
                    // While it thinks, the end of the thought is shown; once it answers, only that it thought.
                    let thought = if turn.text.is_empty() { format!("thinking…\n{}", turn.thinking.trim()) } else { format!("thought for {} words", turn.thinking.split_whitespace().count()) };
                    answer = answer.push(text(thought).font(MONO).size(SMALL).color(rgb(pal.faint, 1.0)));
                }
                if turn.text.is_empty() && turn.thinking.is_empty() {
                    answer = answer.push(text(fx("waiting for the first word", 0, 0.0, self.field.time())).font(MONO).size(SMALL).color(rgb(pal.faint, 1.0)));
                }
                answer = answer.push(text(turn.text.as_str()).font(SANS).size(BODY).color(rgb(pal.text, 1.0)));
                if !turn.text.is_empty() {
                    answer = answer.push(button(text("copy").font(MONO).size(SMALL)).padding(0).on_press(Msg::Clip(turn.text.clone())).style(move |_, status| button::Style { background: None, text_color: rgb(if matches!(status, button::Status::Hovered) { pal.sel } else { pal.faint }, 1.0), ..button::Style::default() }));
                }
                turns = turns.push(answer);
            }
        }
        let field = move |_: &Theme, status: text_input::Status| text_input::Style {
            background: Background::Color(rgb(pal.bg, 0.72)),
            border: Border { color: rgb(if matches!(status, text_input::Status::Focused) { pal.ink3 } else { pal.ink1 }, 1.0), width: 1.0, radius: RADIUS.into() },
            icon: rgb(pal.muted, 1.0),
            placeholder: rgb(pal.faint, 1.0),
            value: rgb(pal.text, 1.0),
            selection: rgb(pal.ink2, 1.0),
        };
        let open = matches!(way, Some(Ok(())));
        let under = match (&t.error, &way) {
            (Some(e), _) => e.clone(),
            (_, Some(Err(e))) => e.clone(),
            (_, None) => "connecting to the engine…".to_string(),
            _ if t.busy && t.tokens == 0 => "…".to_string(),
            _ if t.tokens > 0 => format!("{} tokens · {:.1} a second", t.tokens, t.per_second),
            _ => String::new(),
        };
        let mut input = text_input("Say something", &self.typed).id(text_input::Id::new(CHAT_INPUT)).font(MONO).size(WORD).padding([8, 10]).width(Length::Fill).style(field);
        if open {
            input = input.on_input(Msg::Typed).on_submit(Msg::Say);
        }
        let go = if t.busy { act("Stop", true, 1.0, pal, Some(Msg::Hush)) } else { act("Send  ⏎", true, 1.0, pal, (open && !self.typed.trim().is_empty()).then_some(Msg::Say)) };
        let composer = row![input, go, act("Clear", false, 1.0, pal, (!t.busy && !t.turns.is_empty()).then_some(Msg::Forget))].spacing(10).align_y(Alignment::Center).width(width);
        let body = column![scrollable(container(turns).width(Length::Fill).align_x(Alignment::Center)).height(Length::Fill).anchor_bottom(), container(small(under)).width(width), composer].spacing(8).align_x(Alignment::Center).height(rect.h);
        container(body).width(Length::Fill).align_x(Alignment::Center).into()
    }

    /// One device in the frame: what the rack file says, what Vade and the head say, and a fresh look.
    fn device_view(&self) -> Element<'_, Msg> {
        use engine::Access;
        let pal = self.field.palette().content();
        let rect = self.search_rect();
        let width = rect.w.min(760.0);
        let Some(d) = self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == self.device)) else { return Space::new(0, 0).into() };
        let (state, lit) = self.device_state(d);
        let kind = match d.kind.as_str() {
            "spark" => Kind::Spark,
            "storage" => Kind::Storage,
            "switch" => Kind::Switch,
            _ => Kind::Computer,
        };
        let shown = ((self.field.time() - self.changed) / IN).clamp(0.0, 1.0);
        let time = self.field.time();
        let mut facts: Vec<(String, String)> = vec![("address".into(), d.address.clone())];
        if !d.mac.is_empty() {
            facts.push(("network card".into(), d.mac.clone()));
        }
        if !d.user.is_empty() {
            facts.push(("login".into(), d.user.clone()));
        }
        if let Some(n) = self.vade.nodes.iter().find(|n| n.device.address == d.address) {
            facts.push(("Vade".into(), if n.vade.is_empty() { "not installed".into() } else { n.vade.clone() }));
            if let Access::Yes(name) = &n.access {
                facts.push(("the head reaches it as".into(), name.clone()));
            }
            if let Some(held) = self.ran.held.get(&d.address) {
                let models: Vec<&str> = run::KNOWN.iter().zip(held).filter(|(_, h)| **h == run::Held::Yes).map(|(k, _)| k.title).collect();
                facts.push(("weights".into(), if models.is_empty() { "none of Vade's models".into() } else { models.join(", ") }));
            }
        } else if self.rack.as_ref().is_some_and(|r| r.head == d.address) {
            facts.push(("Vade".into(), if self.vade.head_vade.is_empty() { "not installed".into() } else { self.vade.head_vade.clone() }));
            if !self.vade.head_system.is_empty() && self.looked.lock().unwrap().is_none() {
                facts.push(("system".into(), self.vade.head_system.clone()));
            }
        }
        // A Spark whose saved prompts are over Vade's limit: trimmed to it with a click.
        let mut trim = false;
        // One whose Vade has `vade cache` (its look found Vade's limit): its saved prompts can be cleared.
        let mut clearable = false;
        match &*self.looked.lock().unwrap() {
            Some(Ok(seen)) => {
                let limit =seen.iter().find(|(k, v)| k == "prompts_limit" && !v.is_empty()).map(|(_, v)| v.as_str());
                for (k, label) in [("system", "system"), ("machine", "machine"), ("gpu", "graphics card"), ("busy", "programs on its graphics card"), ("disk", "free disk"), ("prompts", "saved prompts")] {
                    if let Some((_, v)) = seen.iter().find(|(key, v)| key == k && !v.is_empty() && !(k == "prompts" && v == "0")) {
                        facts.push((label.into(), match k {
                            "gpu" => v.replace(", ", " · driver "),
                            "disk" => format!("{v} GB"),
                            "prompts" => match limit {
                                Some(l) if over_limit(v, l) => format!("{v} GB · Vade's prompt cache, read back instead of read again; over Vade's limit of {l} GB: Vade trims the oldest when a model starts, or now below"),
                                Some(l) => format!("{v} GB · Vade's prompt cache, read back instead of read again; Vade keeps it within {l} GB"),
                                None => format!("{v} GB · Vade's prompt cache, read back instead of read again"),
                            },
                            _ => v.clone(),
                        }));
                    }
                }
                clearable = d.kind == "spark" && limit.is_some();
                trim = d.kind == "spark" && seen.iter().find(|(k, _)| k == "prompts").zip(limit).is_some_and(|((_, v), l)| over_limit(v, l));
            }
            // Off: its header says so already.
            Some(Err(e)) if self.offline(d) || prep::no_answer(e) => {}
            Some(Err(e)) => facts.push(("a fresh look".into(), format!("failed: {e}"))),
            None if !d.this && d.kind != "switch" && !d.user.is_empty() && !self.offline(d) => facts.push(("a fresh look".into(), "looking…".into())),
            None => {}
        }
        // The Orbit installed there, and whether a newer one is out (updated from the updates mark).
        if let Some(v) = self.orbits.get(&d.address) {
            let newer = self.newest_orbit.as_ref().filter(|n| updates::newer(v, n));
            facts.push(("Orbit".into(), match newer { Some(n) => format!("{v} · {n} is out (update it from the updates mark)"), None => v.clone() }));
        }
        let mut list = column![].spacing(5);
        for (i, (k, v)) in facts.iter().enumerate() {
            let mut line = row![text(fx(k, i, shown, time)).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0)).width(230), text(fx(v, i + 40, shown, time)).font(MONO).size(WORD).color(rgb(pal.text, 1.0)).width(Length::Fill)].spacing(12);
            // A Spark's saved prompts: cleared with one click, by Vade (0.4.2) itself.
            if k == "saved prompts" && clearable {
                line = line.push(button(text("clear").font(MONO).size(SMALL)).padding(0).on_press(Msg::ClearPrompts).style(move |_, status| button::Style { background: None, text_color: rgb(if matches!(status, button::Status::Hovered) { pal.sel } else { pal.ink3 }, 1.0), ..button::Style::default() }));
            }
            list = list.push(line);
        }
        let name = if d.name.is_empty() { d.address.clone() } else { d.name.clone() };
        // The picture over the labels below, the name over their values: one edge each.
        let head = row![
            container(canvas(Icon { kind: Shape::of(kind, &d.name, d.this, &d.drawing), pal, shown: 1.0, lit, outline: false, left: true }).width(124).height(56)).width(230),
            column![text(fx(&name, 90, shown, time)).font(MONO).size(LEAD).color(rgb(pal.text, 1.0)), text(format!("{} · {}", d.kind, if !state.is_empty() { state } else if d.kind == "switch" { "connects the rack's devices".to_string() } else if d.kind == "storage" { "holds weights".to_string() } else { "part of the rack".to_string() })).font(MONO).size(SMALL).color(rgb(if lit { pal.ink3 } else { pal.muted }, 1.0))].spacing(3),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        // Its actions as small icons on the right of its name: the same on every device.
        let head = row![head, Space::with_width(Length::Fill), self.device_icons(d)].align_y(Alignment::Center);
        let all = facts.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("\n");
        let list = list.push(button(text("copy these").font(MONO).size(SMALL)).padding(0).on_press(Msg::Clip(all)).style(move |_, status| button::Style { background: None, text_color: rgb(if matches!(status, button::Status::Hovered) { pal.sel } else { pal.faint }, 1.0), ..button::Style::default() }));
        let mut body = column![head].width(width);
        // What a second click on one of the icons does, said under them.
        if let Some(words) = self.device_armed_words(d) {
            body = body.push(text(words).font(SANS).size(SMALL).color(rgb(pal.text, 1.0)));
        }
        body = body.push(Space::with_height(12)).push(list);
        if trim {
            body = body.push(Space::with_height(10)).push(act("Trim the saved prompts to Vade's limit", false, 1.0, pal, Some(Msg::TrimPrompts)));
        }
        if d.kind == "storage" {
            let field = move |_: &Theme, status: text_input::Status| text_input::Style {
                background: Background::Color(rgb(pal.bg, 0.72)),
                border: Border { color: rgb(if matches!(status, text_input::Status::Focused) { pal.ink3 } else { pal.ink1 }, 1.0), width: 1.0, radius: RADIUS.into() },
                icon: rgb(pal.muted, 1.0),
                placeholder: rgb(pal.faint, 1.0),
                value: rgb(pal.text, 1.0),
                selection: rgb(pal.ink2, 1.0),
            };
            body = body.push(Space::with_height(16));
            body = body.push(text("WEIGHTS KEPT HERE").font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0)));
            let w = &self.weighed;
            let has_way = !d.own.is_empty() || !d.user.is_empty();
            let busy = w.looking || w.doing.is_some();
            let quiet = |t: String| text(t).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0));
            if !d.models.is_empty() {
                body = body.push(text(format!("Orbit looks in {}", d.models)).font(MONO).size(WORD).color(rgb(pal.text, 1.0)));
                body = body.push(quiet("Models that are there can be copied to a Spark instead of downloaded: see Models.".into()));
            } else {
                body = body.push(quiet("If this box holds the models Vade runs, they can be copied to a Spark instead of downloaded. Orbit looks for them itself.".into()));
            }
            if has_way {
                body = body.push(Space::with_height(2)).push(act(if w.looking { format!("Looking through it{}", dots(time)) } else if d.models.is_empty() { "Find the weights".to_string() } else { "Look for weights again".to_string() }, d.models.is_empty(), 1.0, pal, (!busy).then_some(Msg::WeightsFind)));
            } else {
                body = body.push(quiet("First give Orbit a way into this box: Access, below.".into()));
            }
            for p in &w.places {
                let chosen = p.dir == d.models;
                body = body.push(
                    row![
                        column![text(p.dir.clone()).font(MONO).size(WORD).color(rgb(pal.text, 1.0)), text(p.models.join(" · ")).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0))].spacing(2).width(Length::Fill),
                        if chosen { text("in use").font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0)).into() } else { act("Use this folder", true, 1.0, pal, (!busy).then_some(Msg::WeightsUse(p.dir.clone()))) },
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                );
            }
            if w.done && w.places.is_empty() && w.said.is_none() {
                body = body.push(quiet("None of Vade's models were found in this box's usual places. If they are somewhere else, type that folder:".into()));
            }
            if has_way && (w.done || !d.models.is_empty()) {
                body = body.push(row![text_input("another folder, like /volume1/models", &self.store.1).on_input(Msg::StoreFolder).on_submit(Msg::WeightsUse(self.store.1.clone())).font(MONO).size(WORD).padding([7, 10]).width(Length::Fill).style(field), act("Use it", false, 1.0, pal, (!busy && !self.store.1.trim().is_empty()).then_some(Msg::WeightsUse(self.store.1.clone())))].spacing(10).align_y(Alignment::Center));
            }
            if let Some(line) = w.doing.as_ref().map(|d| format!("{d}…")).or(w.said.clone()) {
                body = body.push(text(line).font(SANS).size(SMALL).color(rgb(pal.text, 1.0)));
            }
            if let Some(note) = &self.note {
                body = body.push(text(note.as_str()).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0)));
            }
        }
        if d.kind == "switch" {
            let small = |s: String| text(s).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0));
            let net = self.net.lock().unwrap().clone();
            {
                body = body.push(Space::with_height(16)).push(text("PORTS").font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0)));
            }
            match &net {
                Some(Ok(sw)) => {
                    let about = if sw.heard {
                        // Heard from its neighbours: only the ports a device of the rack is on.
                        format!("{} · as the devices on it hear it", [&sw.board, &sw.name].into_iter().find(|n| !n.is_empty()).cloned().unwrap_or_else(|| "a switch".into()))
                    } else {
                        format!("{} · RouterOS {} · up {}", sw.board, sw.version, sw.uptime)
                    };
                    body = body.push(text(about).font(MONO).size(WORD).color(rgb(pal.text, 1.0)));
                    let devices = self.rack.as_ref().map(|r| r.device.as_slice()).unwrap_or_default();
                    let mut table = column![].spacing(3);
                    for port in &sw.ports {
                        let known: Vec<&str> = port.macs.iter().filter_map(|m| devices.iter().find(|d| !d.mac.is_empty() && d.mac.eq_ignore_ascii_case(m)).map(|d| d.name.as_str())).collect();
                        let others = port.macs.len() - known.len();
                        let who = match (known.is_empty(), others) {
                            (true, 0) => "nothing seen".to_string(),
                            (true, n) => format!("{n} other device{}", if n == 1 { "" } else { "s" }),
                            (false, 0) => known.join(", "),
                            (false, n) => format!("{} and {n} other", known.join(", ")),
                        };
                        table = table.push(row![text(port.name.clone()).font(MONO).size(WORD).color(rgb(pal.muted, 1.0)).width(110), text(port.rate.clone()).font(MONO).size(WORD).color(rgb(pal.ink3, 1.0)).width(110), text(who).font(MONO).size(WORD).color(rgb(pal.text, 1.0))].spacing(12));
                    }
                    body = body.push(table);
                }
                Some(Err(e)) => body = body.push(small(e.clone())),
                None => body = body.push(small("asking it…".into())),
            }
        }
        if d.kind == "spark" && self.care.is_some() {
            let c = &self.cared;
            let field = move |_: &Theme, status: text_input::Status| text_input::Style {
                background: Background::Color(rgb(pal.bg, 0.72)),
                border: Border { color: rgb(if matches!(status, text_input::Status::Focused) { pal.ink3 } else { pal.ink1 }, 1.0), width: 1.0, radius: RADIUS.into() },
                icon: rgb(pal.muted, 1.0),
                placeholder: rgb(pal.faint, 1.0),
                value: rgb(pal.text, 1.0),
                selection: rgb(pal.ink2, 1.0),
            };
            let small = |s: String| text(s).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0));
            let free = c.doing.is_none() && !c.looking;
            body = body.push(Space::with_height(16)).push(text("POWER AND CARE").font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0)));
            let updates = match (c.updates, c.updating()) {
                (_, true) => "updates are being installed".to_string(),
                (Some(0), _) => "the system is up to date".to_string(),
                (Some(n), _) => format!("{n} update{} available", if n == 1 { "" } else { "s" }),
                (None, _) => String::new(),
            };
            let mut facts: Vec<String> = vec![updates];
            if c.restart_needed {
                facts.push("it needs a restart".into());
            }
            if c.installed() {
                facts.push(if c.cool() { format!("cool mode on ({} MHz)", care::COOL_MHZ) } else { "cool mode off".into() });
                if let Some(mib) = c.reserve() {
                    facts.push(format!("{mib} MiB kept for a screen"));
                }
            }
            body = body.push(text(if c.looking { "looking…".to_string() } else { facts.into_iter().filter(|f| !f.is_empty()).collect::<Vec<_>>().join(" · ") }).font(MONO).size(WORD).color(rgb(pal.text, 1.0)));
            if c.installed() {
                // Cool mode, the screen's memory, restart and power off are the icons at the top.
                if c.updates.is_some_and(|n| n > 0) && !c.updating() {
                    body = body.push(Space::with_height(4)).push(look::sure("Install updates", self.armed.as_deref() == Some("updates"), pal, free.then_some(Msg::Care("updates"))));
                    if self.armed.as_deref() == Some("updates") {
                        body = body.push(text("Click Install updates again: the pending system updates install in the background.").font(SANS).size(SMALL).color(rgb(pal.text, 1.0)));
                    }
                }
                if !c.out.is_empty() || c.updating() {
                    let going = c.doing.is_some() || c.updating();
                    let name = c.out.first().cloned().unwrap_or_else(|| "Installing updates".into());
                    let quiet = |label: &'static str, msg: Msg| button(text(label).font(MONO).size(SMALL)).padding([2, 4]).on_press(msg).style(move |_, status| button::Style { background: None, text_color: rgb(if matches!(status, button::Status::Hovered) { pal.sel } else { pal.ink3 }, 1.0), ..button::Style::default() });
                    if self.care_log {
                        let mut out = column![].spacing(2);
                        for l in c.out.iter().skip(1) {
                            out = out.push(text(l.clone()).font(MONO).size(SMALL).color(rgb(pal.text, 0.85)));
                        }
                        // Updates run in the background on the Spark: the end of their log follows.
                        if c.updating() || name == "Installing updates" {
                            for l in &c.log {
                                out = out.push(text(l.clone()).font(MONO).size(SMALL).color(rgb(pal.text, 0.85)));
                            }
                        }
                        if going {
                            out = out.push(text(format!("working{}", dots(self.field.time()))).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0)));
                        }
                        let top = row![text(format!("LOG · {}", name.to_lowercase())).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0)), Space::with_width(Length::Fill), quiet("Copy", Msg::Clip(c.out.iter().chain(c.log.iter()).cloned().collect::<Vec<_>>().join("\n"))), quiet("Close", Msg::CareLog(false))].spacing(8).align_y(Alignment::Center);
                        body = body.push(container(column![top, scrollable(out).height(120).anchor_bottom()].spacing(6)).width(Length::Fill).padding([8, 12]).style(move |_| boxed(pal, going)));
                    } else {
                        body = body.push(quiet(if going { "Show the log (still working)" } else { "Show the log" }, Msg::CareLog(true)));
                    }
                }
            } else if !c.looking {
                body = body.push(small("Restart, power off, cool mode and installing updates need root on the Spark. The app installs a small helper for that, once: a file with a fixed list of actions that only root can change, and the right for your login to run that one file. Your password for sudo there is used once and not kept.".into()));
                body = body.push(row![text_input("your password for sudo on this Spark", &self.sudo).secure(true).on_input(Msg::Sudo).on_submit(Msg::HelperInstall).font(MONO).size(WORD).padding([7, 10]).width(320).style(field), act("Install the helper", true, 1.0, pal, (free && !self.sudo.is_empty()).then_some(Msg::HelperInstall))].spacing(10).align_y(Alignment::Center));
            }
            if let Some(line) = c.doing.as_ref().map(|d| format!("{d}…")).or(c.said.clone()) {
                body = body.push(small(line));
            }
        }
        // The model folders on this Spark: Vade's models and others, how big, what each is, and
        // Delete (two clicks) to make room. Not the model that runs.
        if d.kind == "spark" && self.disk.is_some() {
            let dk = &self.disked;
            let small = |s: String| text(s).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0));
            let gb = |n: u64| format!("{:.1} GB", n as f64 / 1e9);
            // Folded until asked for: one line says how much is there and free.
            let open = self.unfolded.contains(&format!("weights {}", d.address));
            let head = if dk.looking && dk.folders.is_empty() {
                "WEIGHTS ON THIS SPARK · looking…".to_string()
            } else {
                format!("WEIGHTS ON THIS SPARK · {} folder{} · {} free  {}", dk.folders.len(), if dk.folders.len() == 1 { "" } else { "s" }, gb(dk.free), if open { "▴" } else { "▾" })
            };
            body = body.push(Space::with_height(16)).push(mouse_area(text(head).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0))).on_press(Msg::UpdatesUnfold(format!("weights {}", d.address))).interaction(mouse::Interaction::Pointer));
            if !open {
                // Nothing more until it is unfolded.
            } else if dk.looking && dk.folders.is_empty() {
                body = body.push(small("looking…".into()));
            } else if dk.folders.is_empty() {
                body = body.push(small("No model folders under ~/models.".into()));
            }
            let running = self.ran.status.as_ref().filter(|_| self.ran.running()).and_then(|s| run::KNOWN.iter().find(|k| k.name() == s.model || k.up.contains(&s.model.as_str()))).map(|k| k.repo);
            let mut list = column![].spacing(4);
            for (name, size) in &dk.folders {
                let known = run::KNOWN.iter().position(|k| k.repo == name);
                let what = match known {
                    _ if running == Some(name.as_str()) => "running now".to_string(),
                    Some(i) => match self.ran.held.get(&d.address).and_then(|h| h.get(i)) {
                        Some(run::Held::Yes) => "Vade's model · checked".to_string(),
                        Some(run::Held::Other) if self.usable_at(&d.address, i) => "Vade's model · copied".to_string(),
                        _ => "Vade's model · incomplete copy".to_string(),
                    },
                    None if name.starts_with('.') => "work folder of an earlier tool".to_string(),
                    None => "not one of Vade's models".to_string(),
                };
                let key = format!("disk {name}");
                let delete: Element<'_, Msg> = if running == Some(name.as_str()) || !disk::removable(name) {
                    Space::new(0, 0).into()
                } else {
                    look::sure("Delete", self.armed.as_deref() == Some(key.as_str()), pal, dk.doing.is_none().then(|| Msg::DiskRemove(name.clone())))
                };
                list = list.push(row![
                    text(name.clone()).font(MONO).size(SMALL).color(rgb(pal.text, 1.0)).width(Length::FillPortion(5)),
                    text(gb(*size)).font(MONO).size(SMALL).color(rgb(pal.text, 1.0)).width(90),
                    text(what).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0)).width(Length::FillPortion(4)),
                    container(delete).width(110).align_x(Alignment::End),
                ].spacing(10).align_y(Alignment::Center));
            }
            if open {
                body = body.push(list);
            }
            if let Some(name) = self.armed.as_deref().and_then(|a| a.strip_prefix("disk ")) {
                body = body.push(text(format!("Click Delete again: {name} is deleted from this Spark for good. Getting it back means copying or downloading it again.")).font(SANS).size(SMALL).color(rgb(pal.text, 1.0)));
            }
            if let Some(line) = dk.doing.as_ref().map(|x| format!("{x}…")).or(dk.said.clone()) {
                body = body.push(small(line));
            }
        }
        // Restart and power off for a device that is not a Spark (a Spark has its helper above):
        // said here only while there is something to do for them. Once allowed, they are the icons
        // at the top (and in the bar), which need no words; a device that is off has nothing to allow.
        let allowed = self.powered.contains(&d.address);
        if allowed && let Some(said) = &self.powered_said {
            body = body.push(Space::with_height(8)).push(text(said.clone()).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0)));
        }
        if d.kind != "spark" && !d.this && (!d.user.is_empty() || !d.own.is_empty()) && !allowed && !self.offline(d) {
            let small = |s: String| text(s).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0));
            body = body.push(Space::with_height(16)).push(text("POWER").font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0)));
            if d.kind == "switch" {
                body = body.push(small("Its login is not allowed to restart it. On the switch, the login's group needs the reboot right (RouterOS: /user group, policy reboot).".into()));
            } else {
                let field = move |_: &Theme, status: text_input::Status| text_input::Style {
                    background: Background::Color(rgb(pal.bg, 0.72)),
                    border: Border { color: rgb(if matches!(status, text_input::Status::Focused) { pal.ink3 } else { pal.ink1 }, 1.0), width: 1.0, radius: RADIUS.into() },
                    icon: rgb(pal.muted, 1.0),
                    placeholder: rgb(pal.faint, 1.0),
                    value: rgb(pal.text, 1.0),
                    selection: rgb(pal.ink2, 1.0),
                };
                body = body.push(small("Restart and power off need root there, and its sudo asks for a password. The app adds one rule, once: your login may run `systemctl reboot` and `systemctl poweroff`, nothing else. It is checked with visudo before it is put in place; your password is used once and not kept.".into()));
                body = body.push(row![text_input("your password for sudo there", &self.sudo).secure(true).on_input(Msg::Sudo).on_submit(Msg::DevicePower("allow")).font(MONO).size(WORD).padding([7, 10]).width(300).style(field), act("Allow restart and power off", true, 1.0, pal, (!self.sudo.is_empty()).then_some(Msg::DevicePower("allow")))].spacing(10).align_y(Alignment::Center));
            }
            if let Some(said) = &self.powered_said {
                body = body.push(small(said.clone()));
            }
        }
        // How the app gets into this device, and the ways to give it one. For us that is SSH.
        {
            let field = move |_: &Theme, status: text_input::Status| text_input::Style {
                background: Background::Color(rgb(pal.bg, 0.72)),
                border: Border { color: rgb(if matches!(status, text_input::Status::Focused) { pal.ink3 } else { pal.ink1 }, 1.0), width: 1.0, radius: RADIUS.into() },
                icon: rgb(pal.muted, 1.0),
                placeholder: rgb(pal.faint, 1.0),
                value: rgb(pal.text, 1.0),
                selection: rgb(pal.ink2, 1.0),
            };
            let small = |s: String| text(s).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0));
            body = body.push(Space::with_height(16)).push(text("ACCESS").font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0)));
            let prep = self.preps.iter().find(|p| p.device.address == d.address);
            let way = if d.this {
                "This computer.".to_string()
            } else if !d.own.is_empty() {
                format!("SSH · this computer's own access ({})", d.own)
            } else if !d.user.is_empty() {
                format!("SSH · login {} · the app's own key", d.user)
            } else {
                "The app cannot get into it yet.".to_string()
            };
            let has = d.this || !d.own.is_empty() || !d.user.is_empty();
            body = body.push(text(way).font(MONO).size(WORD).color(rgb(if has { pal.text } else { pal.muted }, 1.0)));
            if has {
                // A device that is off has no terminal to open.
                if self.not_answering(d) || self.out_of_reach(d) {
                    body = body.push(small("It is offline now: a terminal can be opened on it once it is back.".to_string()));
                } else {
                    body = body.push(Space::with_height(4)).push(act("Open a terminal on it", false, 1.0, pal, Some(Msg::Shell)));
                }
            } else {
                let working = prep.is_some_and(|p| matches!(p.state, State::Checking | State::Working(_)));
                body = body.push(small(if d.kind == "switch" { "Type its login: the app copies its own key to the switch and imports it for that login (MikroTik RouterOS). Note: RouterOS then accepts only keys for that login over SSH, unless told otherwise. Or use the access this computer already has: then nothing is changed on the switch.".to_string() } else { "Type its login: the app adds its own key there. The password is used once and is not kept. Or use the access this computer already has.".to_string() }));
                body = body.push(Space::with_height(4)).push(
                    row![
                        text_input("login", &self.user).on_input(Msg::User).font(MONO).size(WORD).padding([7, 10]).width(170).style(field),
                        text_input("password", &self.password).secure(true).on_input(Msg::Password).on_submit(Msg::Login).font(MONO).size(WORD).padding([7, 10]).width(230).style(field),
                        act("Log in", true, 1.0, pal, (!working && !self.user.is_empty() && !self.password.is_empty()).then_some(Msg::Login)),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                );
                body = body.push(Space::with_height(4)).push(act("Use this computer's own access", false, 1.0, pal, (!working).then_some(Msg::OwnAccess)));
                if let Some(p) = prep {
                    let line = match &p.state {
                        State::Checking => "looking at it…".to_string(),
                        State::Working(step) => format!("{step}…"),
                        State::Failed(why) => why.clone(),
                        _ => String::new(),
                    };
                    if !line.is_empty() {
                        body = body.push(text(line).font(SANS).size(SMALL).color(rgb(pal.text, 1.0)));
                    }
                }
            }
        }
        // Any device can be taken out of the rack, whatever state it is in.
        let key = format!("remove {}", d.address);
        let armed = self.armed.as_deref() == Some(key.as_str());
        let mut out = row![look::sure("Remove from the rack", armed, pal, Some(Msg::Remove(d.address.clone())))].spacing(14).align_y(Alignment::Center);
        if armed {
            out = out.push(text(format!("Click again: {} is removed from the rack's list. Nothing is changed on the device itself.", if d.name.is_empty() { &d.address } else { &d.name })).font(SANS).size(SMALL).color(rgb(pal.text, 1.0)));
        }
        body = body.push(Space::with_height(24)).push(out).push(Space::with_height(8));
        // A tall page (a Spark with its care, its log, its access) scrolls inside the frame.
        container(scrollable(container(body).width(Length::Fill).align_x(Alignment::Center)).height(rect.h)).width(Length::Fill).into()
    }

    fn engine_view(&self) -> Element<'_, Msg> {
        use engine::{Access, State as Vade};
        let pal = self.field.palette().content();
        let rect = self.search_rect();
        let width = (self.size.width - 120.0).clamp(rect.w.min(520.0), 900.0);
        let label = |s: &'static str| text(s).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0));
        let small = |s: String| text(s).font(SANS).size(SMALL).color(rgb(pal.muted, 1.0)).width(width);
        let v = &self.vade;
        let head = v.head.as_ref();
        let head_name = head.map(|h| if h.name.is_empty() { h.address.clone() } else { h.name.clone() }).unwrap_or_default();
        let newest = v.latest.as_ref().map(|l| format!("vade {} ({})", l.version, l.short)).unwrap_or_default();
        let say = |state: &Vade, vade: &str| match state {
            Vade::Checking => ("looking…".to_string(), pal.muted),
            Vade::Current => (vade.to_string(), pal.ink3),
            Vade::Old => (format!("{vade} · newest is {newest}"), pal.text),
            Vade::Missing => ("Vade is not installed".to_string(), pal.text),
            Vade::Working(line) => (line.clone(), pal.text),
            Vade::Failed(why) if prep::no_answer(why) => ("offline · switched off or not on the network".to_string(), pal.muted),
            Vade::Failed(why) => (why.clone(), pal.text),
        };
        let line = |kind: Shape, name: String, address: String, state: (String, [u8; 3]), under: String, action: Element<'static, Msg>, on: bool| {
            let content = row![
                canvas(Icon { kind, pal, shown: 1.0, lit: on, outline: false, left: false }).width(62).height(28),
                column![text(name).font(MONO).size(BODY).color(rgb(pal.text, 1.0)), text(address).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0))].width(150),
                column![text(state.0).font(MONO).size(WORD).color(rgb(state.1, 1.0)), text(under).font(MONO).size(SMALL).color(rgb(pal.muted, 1.0))].width(Length::Fill),
                container(action).align_x(Alignment::End),
            ]
            .spacing(14)
            .align_y(Alignment::Center);
            container(content).width(width).padding([8, 14]).style(move |_| boxed(pal, on))
        };
        let action = |state: &Vade, free: bool, key: String, msg: Msg| -> Element<'static, Msg> {
            let armed = self.armed.as_deref() == Some(key.as_str());
            match state {
                Vade::Missing if free => word(if armed { "click again to install" } else { "install" }, armed, 1.0, pal, msg),
                Vade::Old if free => word(if armed { "click again to update" } else { "update" }, armed, 1.0, pal, msg),
                _ => Space::new(0, 0).into(),
            }
        };
        let mut rows = column![].spacing(10);
        // A head that is not a Spark stands first: Vade's commands run there.
        if let (Some(h), Some(state)) = (head, &v.head_state) {
            let under = if v.head_system.is_empty() { "runs the rack".to_string() } else { format!("runs the rack · {}", v.head_system) };
            let offered = if v.is_behind(state, &v.head_vade) { Vade::Old } else { state.clone() };
            let key = if offered == Vade::Missing { "install head".to_string() } else { format!("vade {}", h.address) };
            let act_here = action(&offered, v.head_takes_build() && (offered == Vade::Missing || self.vade_blocked().is_none()), key, Msg::InstallHead);
            rows = rows.push(line(Shape::of(Kind::Computer, &h.name, h.this, &h.drawing), head_name.clone(), h.address.clone(), say(state, &v.head_vade), under, act_here, *state == Vade::Current));
        }
        for n in &v.nodes {
            let is_head = head.is_some_and(|h| h.address == n.device.address);
            let reach = match (&n.access, is_head) {
                (_, true) => "runs the rack".to_string(),
                (Access::None, _) => String::new(),
                (Access::Checking, _) => "asking the head…".to_string(),
                // The address stands beside it already: the user is what is new.
                (Access::Yes(as_what), _) => format!("the head logs in as {}", as_what.split('@').next().unwrap_or(as_what)),
                (Access::Off, _) => "offline · nothing answers the head there".to_string(),
                (Access::No(why), _) => format!("the head cannot reach it: {why}"),
            };
            let under = if n.busy > 0 { format!("{reach} · graphics card in use") } else { reach };
            let on = n.state == Vade::Current && (is_head || matches!(n.access, Access::Yes(_)));
            let offered = if v.is_behind(&n.state, &n.vade) { Vade::Old } else { n.state.clone() };
            let free = if offered == Vade::Old { self.vade_blocked().is_none() } else { n.busy == 0 };
            let act_here = action(&offered, free, format!("install {}", n.device.address), Msg::Install(n.device.address.clone()));
            rows = rows.push(line(Shape::Spark, n.device.name.clone(), n.device.address.clone(), say(&n.state, &n.vade), under, act_here, on));
        }
        let unreached = v.nodes.iter().filter(|n| matches!(n.access, Access::No(_))).count();
        let working = |s: &Vade| matches!(s, Vade::Checking | Vade::Working(_));
        let busy = v.nodes.iter().any(|n| working(&n.state) || n.access == Access::Checking) || v.head_state.as_ref().is_some_and(working) || v.granting.is_some();
        let mut body = column![container(rows).width(width)].spacing(14).padding(iced::Padding { top: 6.0, ..iced::Padding::ZERO }).align_x(Alignment::Center).width(Length::Fill);
        let upgrading = self.armed.as_deref().is_some_and(|a| a.starts_with("vade ") || a.starts_with("install ") && self.vade_behind().iter().any(|ip| a.ends_with(ip.as_str())));
        if upgrading {
            body = body.push(text(self.upgrade_words()).font(SANS).size(SMALL).color(rgb(pal.text, 1.0)).width(width));
        } else if let Some(why) = self.vade_blocked().filter(|_| !v.behind().is_empty() || v.stage_behind()) {
            body = body.push(text(why).font(SANS).size(SMALL).color(rgb(pal.text, 1.0)).width(width));
        }
        body = body.push(small(format!("On a Spark, install and update run Vade's own installer ({}). It needs no sudo, but it does need an idle graphics card.", engine::INSTALLER)));
        if head.is_some() && !v.head_is_spark() && v.head_state.as_ref().is_some_and(|s| matches!(s, Vade::Missing | Vade::Old)) {
            body = body.push(small(if v.head_takes_build() {
                format!("{head_name} is not a Spark, and Vade's installer refuses such a computer. The app does the installer's steps there instead: Vade's published build, checked against Vade's hash, in ~/.vade, with the two small launchers. No sudo.")
            } else {
                format!("{head_name} is not a Spark and not Linux on arm64 ({}): Vade publishes no build for it. Build Vade there from source (Vade's INSTALL.md, Route B), then look again.", if v.head_system.is_empty() { "unknown system" } else { v.head_system.as_str() })
            }));
        }
        if unreached > 0 {
            let armed = self.armed.as_deref() == Some("grant");
            let mut lines = column![label("THE HEAD'S REACH")].spacing(5).width(width);
            lines = lines.push(small(format!(
                "Vade's commands run on {head_name} and reach the Sparks over SSH, with no password. For {unreached} of them that does not work yet. The app can do what Vade's guide asks for: {head_name} gets its own key (if it has none, in its ~/.ssh), that key is added on those Sparks, and their SSH keys, the ones shown before, are made known to {head_name}."
            )));
            lines = lines.push(act(if armed { "Click again to do it".to_string() } else { format!("Give {head_name} access") }, true, 1.0, pal, (!busy).then_some(Msg::Grant)));
            body = body.push(lines);
        }
        if let Some(g) = v.granting.as_ref().map(|g| format!("{g}…")).or(v.grant_error.clone()) {
            body = body.push(small(g));
        }
        if !v.log.is_empty() {
            let copy = button(text("Copy").font(MONO).size(SMALL)).padding([0, 4]).on_press(Msg::Clip(v.log.join("\n"))).style(move |_, status| button::Style { background: None, text_color: rgb(if matches!(status, button::Status::Hovered) { pal.sel } else { pal.ink3 }, 1.0), ..button::Style::default() });
            let mut out = column![row![text(if busy { format!("the install log{}", dots(self.field.time())) } else { "the install log".to_string() }).font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0)), Space::with_width(Length::Fill), copy].align_y(Alignment::Center)].spacing(2);
            for l in &v.log {
                out = out.push(text(l.clone()).font(MONO).size(SMALL).color(rgb(pal.text, 0.85)));
            }
            body = body.push(container(scrollable(out).height(150).anchor_bottom()).width(width).padding([10, 12]).style(move |_| boxed(pal, false)));
        }
        let have = |s: &Vade| matches!(s, Vade::Current | Vade::Old);
        let ready = !v.nodes.is_empty() && v.head_state.as_ref().is_none_or(have) && v.nodes.iter().all(|n| have(&n.state) && (matches!(n.access, Access::Yes(_)) || head.is_some_and(|h| h.address == n.device.address)));
        body = body.push(Space::with_height(4));
        body = body.push(row![act("Back", false, 1.0, pal, Some(Msg::Back)), again(self.vade_looking(), self.field.time(), pal, (!busy).then_some(Msg::LookAgain)), act("Go on", true, 1.0, pal, (ready && !busy).then_some(Msg::GoOn))].spacing(10));
        if let Some(note) = &self.note {
            body = body.push(small(note.clone()));
        }
        container(scrollable(body).height(Length::Fill)).width(Length::Fill).height(rect.h).into()
    }

    fn view(&self) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        // What stands under the letters comes in after they have formed, as on the site.
        let o = smooth((self.field.time() - 1.5) / 1.8);
        let back = image(self.picture.clone())
            .width(Length::Fixed(self.size.width))
            .height(Length::Fixed(self.size.height))
            .content_fit(ContentFit::Fill)
            .filter_method(image::FilterMethod::Nearest);
        let body = match self.scene {
            Scene::Welcome => self.welcome(o),
            Scene::Home => self.home_view(smooth(self.field.time() / 1.2)),
            Scene::Words => self.words(o),
            Scene::Search => self.search(),
            Scene::Declare => self.declare_view(),
            Scene::Prepare => self.prepare_view(),
            Scene::Engine => self.engine_view(),
            Scene::Run => self.run_view(),
            Scene::Device => self.device_view(),
            Scene::Chat => self.chat_view(),
            Scene::History => self.history_view(),
            Scene::Cables => self.cables_view(),
            Scene::Theme => self.theme_view(),
            Scene::Network => self.network_view(),
            Scene::Uninstall => self.uninstall_view(),
        };
        // On a declared rack the bar of words stands at the top, always in the same place; under it
        // the devices as a strip, and the one frame.
        let staged = self.scene == Scene::Home || self.framed();
        let body: Element<'_, Msg> = if self.framed() {
            let frame = self.stage_frame();
            column![
                container(self.rack_row(false, 1.0)).height(STRIP_H),
                Space::with_height(STRIP_GAP),
                container(if self.setting_up() { column![self.setup_line(), body].into() } else { body }).width(frame.w).height(frame.h).padding([14, 0]).style(move |_| boxed(pal, false)),
            ]
            .align_x(Alignment::Center)
            .into()
        } else {
            body
        };
        let copy: Element<'_, Msg> = if staged {
            let o = if self.scene == Scene::Home { smooth(self.field.time() / 1.2) } else { 1.0 };
            let bar = container(column![self.words_line(o), Space::with_height(7), busy_line(self.field.time(), self.busy(), (self.progress > 0.0).then_some(self.progress), 340.0, pal)].align_x(Alignment::Center)).width(Length::Fill).height(BAR_H).align_x(Alignment::Center).align_y(Alignment::End);
            column![bar, Space::with_height((self.top() - BAR_H).max(0.0)), body].width(Length::Fill).align_x(Alignment::Center).into()
        } else {
            column![Space::with_height(self.top()), body].width(Length::Fill).align_x(Alignment::Center).into()
        };
        let note = if self.show_cost { format!("field {:.1} ms · {}×{} @{}", self.cost, self.size.width as u32, self.size.height as u32, self.scale) } else { "Orbit · powered by Vade".to_string() };
        // Orbit's mark, as on the bar: its body travels the orbit while a model serves.
        let (mw, mh) = hover::Mark::size(18.0);
        let mark = canvas(hover::Mark { colour: pal.muted, alpha: 0.85 * o, phase: self.mark_phase }).width(mw).height(mh);
        let foot = container(row![mark, text(note).font(MONO).size(SMALL).color(rgb(pal.muted, o))].spacing(8).align_y(Alignment::Center)).width(Length::Fill).height(Length::Fill).align_x(Alignment::Center).align_y(Alignment::End).padding([18, 20]);
        // While the colours change, the picture of before fades out over the new one.
        let old: Element<'_, Msg> = match &self.fading {
            Some(h) => image(h.clone()).width(Length::Fixed(self.size.width)).height(Length::Fixed(self.size.height)).content_fit(ContentFit::Fill).filter_method(image::FilterMethod::Nearest).opacity(1.0 - self.field.sliding()).into(),
            None => Space::new(0, 0).into(),
        };
        // A low window has no room under the page for it: there it would run into the page's own buttons.
        let foot: Element<'_, Msg> = if self.size.height >= 640.0 || self.show_cost { foot.into() } else { Space::new(0, 0).into() };
        let mut layers = stack![back, old, foot, copy];
        // The model that serves, live, in the upper left corner: out of the way, always there.
        // Beside it (or there alone), the Sparks' saved prompts, cleared with two clicks.
        if staged {
            let mut corner = row![].spacing(10).align_y(Alignment::Center);
            let mut corner_w = 0.0;
            if let Some(s) = self.ran.status.as_ref().filter(|s| s.ready) {
                let busy = s.active > 0 || self.talked.busy || !s.streams.is_empty();
                // Fixed places for every figure: the pill keeps its width while the numbers change.
                let count = |n: f64| if n >= 1e6 { format!("{:.1}M", n / 1e6) } else if n >= 1e4 { format!("{:.0}K", n / 1e3) } else { format!("{n:.0}") };
                let speed = if s.door && !s.streams.is_empty() {
                    if s.streams.iter().all(|x| x.3) { "reading".to_string() } else { format!("{:>3.0} tok/s", self.shown_tps) }
                } else if let Some((_, _, tps)) = s.last.filter(|_| s.door) {
                    format!("{tps:>3.0} tok/s")
                } else if let Some((t, _)) = self.meter.last_answer {
                    format!("~{t:.0} tok/s")
                } else {
                    "–".to_string()
                };
                let tokens: f64 = s.streams.iter().map(|x| x.0).sum();
                let state = if s.active > 0 { format!("{} writing", s.active) } else if s.queued > 0 { format!("{} waiting", s.queued) } else { "idle".into() };
                let cell = |t: String, w: f32| text(t).font(MONO).size(11.0).color(rgb(if busy { pal.text } else { pal.muted }, 1.0)).width(w);
                let mut line = row![text("●").font(MONO).size(8).color(rgb(if busy { pal.sel } else { pal.ink3 }, 0.8)), cell(speed, 78.0)].spacing(6).align_y(Alignment::Center);
                // A narrow window keeps the speed only, clear of the words in the middle.
                if self.size.width >= 1100.0 {
                    line = line.push(cell(if tokens > 0.0 { format!("{} tok", count(tokens)) } else { String::new() }, 54.0)).push(cell(state, 70.0));
                }
                let pill = container(line)
                .padding([4, 10])
                .style(move |_| container::Style { background: Some(Background::Color(rgb(pal.ink1, 0.45))), border: Border { color: rgb(pal.faint, 0.5), width: 1.0, radius: 12.0.into() }, ..container::Style::default() });
                let anchor = Rectangle::new(iced::Point::new(22.0, 19.0), Size::new(230.0, 24.0));
                // Without Orbit's door on the head the tokens are only counted when answers end:
                // a click sets the door up (the owner's own service there, no root).
                let live = mouse_area(pill).on_enter(Msg::Hover(Some((hover::Target::Live, anchor)))).on_exit(Msg::Unhover(hover::Target::Live));
                let live = if s.door { live } else { live.on_press(Msg::Remote("door")) };
                corner = corner.push(live);
                // About the pill's width, for where the card of the button after it opens.
                corner_w = if self.size.width >= 1100.0 { 256.0 } else { 122.0 };
            }
            let saved = self.saved.lock().unwrap().clone();
            if saved.total() > 0 || saved.clearing {
                let spot = Rectangle::new(iced::Point::new(22.0 + corner_w, 16.0), Size::new(hover::BEACON, hover::BEACON));
                let armed = self.saved_armed.is_some_and(|t| t.elapsed() < Duration::from_secs(6));
                let hot = self.hover.as_ref().is_some_and(|h| h.target == hover::Target::Saved);
                let stack = mouse_area(canvas(hover::Stack { pal, time: self.field.time(), hot, armed, clearing: saved.clearing }).width(hover::BEACON).height(hover::BEACON))
                    .on_enter(Msg::Hover(Some((hover::Target::Saved, spot))))
                    .on_exit(Msg::Unhover(hover::Target::Saved))
                    .on_press(Msg::SavedClear);
                corner = corner.push(stack);
            }
            layers = layers.push(container(corner).padding(iced::Padding { top: 16.0, left: 22.0, right: 0.0, bottom: 0.0 }).width(Length::Fill).height(Length::Fill));
        }
        // The size just changed: said in the middle for a moment, then it fades.
        if let Some(t) = self.zoom_said.filter(|t| t.elapsed() < Duration::from_millis(1400)) {
            let a = (1.0 - (t.elapsed().as_secs_f32() - 0.9).max(0.0) / 0.5).clamp(0.0, 1.0);
            let said = if self.zoom_full { format!("{:.0} % · the largest for this window's width", self.zoom * 100.0) } else { format!("{:.0} %", self.zoom * 100.0) };
            let pill = container(text(said).font(MONO).size(if self.zoom_full { WORD } else { LEAD }).color(rgb(pal.sel, a)))
                .padding([10, 22])
                .style(move |_| container::Style { background: Some(Background::Color(rgb(pal.ink1, 0.85 * a))), border: Border { color: rgb(pal.faint, a), width: 1.0, radius: 14.0.into() }, ..container::Style::default() });
            layers = layers.push(container(pill).width(Length::Fill).height(Length::Fill).align_x(Alignment::Center).align_y(Alignment::Center));
        }
        if staged {
            // Remote access: a round button in the upper right corner, left of the updates mark.
            let count = self.news().values().map(Vec::len).sum::<usize>() + self.app_update.is_some() as usize;
            let right = self.size.width - 22.0 - if count > 0 { hover::PULSE_W + 10.0 } else { 0.0 };
            let beacon = Rectangle::new(iced::Point::new(right - hover::BEACON, 16.0), Size::new(hover::BEACON, hover::BEACON));
            let on = if self.remote.is_some() { self.remoted.on } else { self.rack.as_ref().is_some_and(|r| !r.remote.is_off()) };
            let hot = self.remote_open || self.hover.as_ref().is_some_and(|h| h.target == hover::Target::Remote);
            let button_ = mouse_area(canvas(hover::Beacon { pal, on, time: self.field.time(), hot }).width(hover::BEACON).height(hover::BEACON))
                .on_enter(Msg::Hover(Some((hover::Target::Remote, beacon))))
                .on_exit(Msg::Unhover(hover::Target::Remote))
                .on_press(Msg::Remote("open"));
            layers = layers.push(container(button_).padding(iced::Padding { top: beacon.y, left: beacon.x, right: 0.0, bottom: 0.0 }).width(Length::Fill).height(Length::Fill));
            if self.remote_open {
                layers = layers.push(self.remote_panel(beacon));
            }
            // What waits to be updated, anywhere: a mark in the upper right corner with a heartbeat.
            if count > 0 {
                let anchor = Rectangle::new(iced::Point::new(self.size.width - hover::PULSE_W - 22.0, 16.0), Size::new(hover::PULSE_W, hover::PULSE_H));
                let hot = self.updates_open || self.hover.as_ref().is_some_and(|h| h.target == hover::Target::Updates);
                let mark = mouse_area(canvas(hover::Pulse { pal, count, time: self.field.time(), hot }).width(hover::PULSE_W).height(hover::PULSE_H))
                    .on_enter(Msg::Hover(Some((hover::Target::Updates, anchor))))
                    .on_exit(Msg::Unhover(hover::Target::Updates))
                    .on_press(Msg::UpdatesOpen);
                layers = layers.push(container(mark).padding(iced::Padding { top: anchor.y, left: anchor.x, right: 0.0, bottom: 0.0 }).width(Length::Fill).height(Length::Fill));
                if self.updates_open {
                    layers = layers.push(self.updates_list(anchor));
                }
            } else if self.updates_open {
                // Nothing waits any more: the list has nothing to show.
            }
            // The card of what the pointer rests on, unfolding; one that is closing folds away.
            let card = match (&self.hover, &self.hover_gone) {
                (Some(h), _) if self.hover_scene == self.scene && !(self.updates_open && h.target == hover::Target::Updates) && !(self.remote_open && h.target == hover::Target::Remote) => Some((h, hover::opened(h.since))),
                (None, Some((h, at))) if self.hover_scene == self.scene && hover::closing(*at) > 0.0 => Some((h, hover::closing(*at) * hover::opened(h.since))),
                _ => None,
            };
            if let Some((h, t)) = card {
                if let Some(content) = self.hover_card(&h.target) {
                    layers = layers.push(hover::layer(content, h.anchor, self.size, t, pal));
                }
            }
        }
        layers.into()
    }

    /// What a card says about what the pointer rests on.
    fn hover_card(&self, target: &hover::Target) -> Option<hover::Card> {
        let named = |ip: &str| self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == ip)).map(|d| if d.name.is_empty() { d.address.clone() } else { d.name.clone() }).unwrap_or_else(|| ip.to_string());
        match target {
            hover::Target::Updates => {
                let mut rows: Vec<(String, String)> = vec![];
                if let Some(v) = &self.app_update {
                    rows.push(("Orbit".into(), format!("{v} is out (this is {})", env!("CARGO_PKG_VERSION"))));
                }
                for (ip, words) in self.news() {
                    for w in words {
                        rows.push((named(&ip), w));
                    }
                }
                let n = rows.len();
                Some(hover::Card { title: format!("{n} update{} available", if n == 1 { "" } else { "s" }), under: String::new(), rows, foot: "Click to install or open them.".into() })
            }
            hover::Target::Saved => {
                let s = self.saved.lock().unwrap().clone();
                // As Vade counts them (GiB), the way each Spark's page shows them.
                let gb = |b: u64| format!("{:.1} GB", b as f64 / 1073741824.0);
                let rows = s.sparks.iter().filter(|x| x.2 > 0).map(|(_, name, b)| (name.clone(), gb(*b))).collect();
                let armed = self.saved_armed.is_some_and(|t| t.elapsed() < Duration::from_secs(6));
                let foot = if s.clearing {
                    "Clearing them on every Spark…".to_string()
                } else if armed {
                    "Click again to clear them on every Spark.".to_string()
                } else if let Some(e) = &s.said {
                    e.clone()
                } else {
                    "Click twice to clear them on every Spark.".to_string()
                };
                Some(hover::Card { title: format!("Saved prompts · {}", gb(s.total())), under: "read back instead of read again; no answer changes".into(), rows, foot })
            }
            hover::Target::Live => {
                let s = self.ran.status.as_ref()?;
                let count = |n: f64| if n >= 1e6 { format!("{:.2} M", n / 1e6) } else if n >= 1e3 { format!("{:.1} K", n / 1e3) } else { format!("{n:.0}") };
                let gb = |b: f64| format!("{:.1} GB", b / 1e9);
                let now = if s.active > 0 { format!("{} answer{} being written", s.active, if s.active == 1 { "" } else { "s" }) } else { "idle".into() };
                // The most it writes at once, as Vade says (0.4.2, one server): more wait their turn.
                let now = if s.slots > 0 { format!("{now} · up to {} at once", s.slots) } else { now };
                let mut rows = vec![("now".to_string(), now)];
                // Each answer coming through Orbit's door, live.
                for (i, (tokens, secs, tps, reading)) in s.streams.iter().enumerate() {
                    rows.push((format!("answer {}", i + 1), if *reading { format!("reading the question · {secs:.0} s") } else { format!("{tokens:.0} tokens · {tps:.0} tok/s · {secs:.0} s") }));
                }
                if let Some((tokens, secs, tps)) = s.last {
                    rows.push(("last answer".into(), format!("{tokens:.0} tokens in {secs:.1} s · {tps:.0} tok/s")));
                }
                if s.door && s.minute_tokens > 0.0 {
                    rows.push(("last minute".into(), format!("{:.0} tokens", s.minute_tokens)));
                }
                if s.queued > 0 {
                    rows.push(("waiting".into(), format!("{} request{}", s.queued, if s.queued == 1 { "" } else { "s" })));
                }
                if self.talked.busy && self.talked.per_second > 0.5 {
                    rows.push(("this chat".into(), format!("{:.1} tok/s", self.talked.per_second)));
                }
                if !s.door {
                    if let Some((tps, per)) = self.meter.last_answer {
                        rows.push(("last answers".into(), format!("~{tps:.0} tok/s, {} tokens each", count(per))));
                    }
                    if let Some(m) = self.meter.minute() {
                        rows.push(("last minute".into(), format!("~{m:.0} tok/s in all")));
                    }
                }
                rows.push(("answered".into(), format!("{} since the start", count(s.total))));
                rows.push(("written".into(), format!("{} tokens", count(s.completion))));
                rows.push(("read".into(), if s.cached > 0.0 { format!("{} tokens ({} from cache)", count(s.prompt), count(s.cached)) } else { format!("{} tokens", count(s.prompt)) }));
                if s.kv_capacity > 0.0 {
                    rows.push(("memory".into(), if s.kv_used > 0.0 { format!("{} of {} for answers", gb(s.kv_used), gb(s.kv_capacity)) } else { format!("{} for answers", gb(s.kv_capacity)) }));
                }
                if s.hit_ratio > 0.0 {
                    rows.push(("cache hits".into(), format!("{:.0} %", s.hit_ratio * 100.0)));
                }
                // How long until the first word of an answer: the last one, and on average.
                if s.ttft_last > 0.0 || s.ttft_count > 0.0 {
                    let secs = |t: f64| if t < 10.0 { format!("{t:.2} s") } else { format!("{t:.0} s") };
                    let mut said = vec![];
                    if s.ttft_last > 0.0 {
                        said.push(format!("{} last", secs(s.ttft_last)));
                    }
                    if s.ttft_count > 0.0 {
                        said.push(format!("{} on average", secs(s.ttft_sum / s.ttft_count)));
                    }
                    rows.push(("first word".into(), said.join(" · ")));
                }
                let sparks = self.serving_sparks().len();
                Some(hover::Card { title: bar::title(&s.model), under: if sparks > 0 { format!("{} Spark{} · live", sparks, if sparks == 1 { "" } else { "s" }) } else { "live".into() }, rows, foot: if s.door { "Live: what comes through Orbit (chat, agents, remote).".into() } else { "Click for live numbers: Orbit then counts tokens as they stream.".into() } })
            }
            hover::Target::Remote => {
                let (on, url) = if self.remote.is_some() { (self.remoted.on, self.remoted.url()) } else { self.rack.as_ref().map(|r| (!r.remote.is_off(), r.remote.url.clone())).unwrap_or_default() };
                let short = url.trim_start_matches("http://").trim_end_matches("/v1").to_string();
                let rows = if on { vec![("address".to_string(), short), ("from".into(), if self.rack.as_ref().is_some_and(|r| r.network == "tailscale") { "your tailnet".into() } else { "the local network".into() })] } else { vec![] };
                Some(hover::Card { title: if on { "Remote access is on".into() } else { "Remote access is off".into() }, under: if on { "other computers use the model with the key".into() } else { String::new() }, rows, foot: "Click to open it.".into() })
            }
            hover::Target::Day(i) => {
                let k = &self.kept;
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
                let today = (now + k.zone).div_euclid(86_400);
                let weekday = (today + 3).rem_euclid(7) as usize;
                let day = today - grid::span(weekday) as i64 + 1 + *i as i64;
                let (y, m, dd) = grid::civil(day);
                const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
                const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
                let title = format!("{} {dd} {} {y}", DAYS[(day + 3).rem_euclid(7) as usize], MONTHS[m as usize - 1]);
                let count = |n: f64| if n >= 1e6 { format!("{:.2} M", n / 1e6) } else if n >= 1e3 { format!("{:.1} K", n / 1e3) } else { format!("{n:.0}") };
                let energy = self.rack.as_ref().map(|r| r.energy.clone()).unwrap_or_default();
                Some(match k.days.iter().find(|x| x.day == day) {
                    Some(x) => {
                        let kwh = keep::kwh(std::slice::from_ref(x), energy.other_watts);
                        let mut rows = vec![("written".to_string(), format!("{} tokens", count(x.written))), ("read".into(), format!("{} tokens", count(x.read))), ("model ready".into(), format!("{:.1} h", x.ready / 60.0)), ("energy".into(), format!("{kwh:.2} kWh"))];
                        if energy.price > 0.0 {
                            rows.push(("cost".into(), format!("{}{:.2}", energy.sign(), kwh * energy.price as f64)));
                        }
                        // Measured at the wall, or the graphics cards plus the estimate.
                        let foot = if x.wall_minutes >= x.minutes - 1.0 && x.measured() { "energy measured at the wall" } else if x.measured() { "energy partly measured at the wall, partly estimated" } else { "energy estimated: graphics cards + your estimate" };
                        hover::Card { title, under: if day == today { "today, so far".into() } else { String::new() }, rows, foot: foot.into() }
                    }
                    None => hover::Card { title, under: String::new(), rows: vec![("".into(), "nothing written down that day".into())], foot: String::new() },
                })
            }
        }
    }

    /// The updates mark's open list: each waiting update with its button.
    fn updates_list(&self, anchor: Rectangle) -> Element<'_, Msg> {
        let pal = self.field.palette().content();
        let named = |ip: &str| self.rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == ip)).map(|d| if d.name.is_empty() { d.address.clone() } else { d.name.clone() }).unwrap_or_else(|| ip.to_string());
        let installable = self.installable();
        let restartable = self.restartable();
        let vade_behind = self.vade_behind();
        let serving = self.serving_sparks();
        let mut list = column![row![text("UPDATES").font(MONO).size(SMALL).color(rgb(pal.ink3, 1.0)), Space::with_width(Length::Fill), look::quiet_x(pal, Msg::UpdatesOpen)].align_y(Alignment::Center)].spacing(10);
        if let Some(v) = &self.app_update {
            let via = if self.app_via_head { " (fetched through the head)" } else { "" };
            list = list.push(hover::list_row(format!("Orbit {}", env!("CARGO_PKG_VERSION")), format!("{v} is out{via}"), act("Update", true, 1.0, pal, Some(Msg::UpdateApp)), pal));
            if let Some(said) = self.fetching.lock().unwrap().clone() {
                list = list.push(text(said).font(SANS).size(SMALL).color(rgb(pal.text, 1.0)));
            }
        }
        for (ip, words) in self.news() {
            let key = format!("update {ip}");
            let orbit_behind = words.iter().any(|w| w.starts_with("Orbit ") && w.contains("is out"));
            // An older Orbit there comes first; its system updates keep their own button below it.
            let orbit_ = orbit_behind.then(|| look::sure("Update Orbit", self.armed.as_deref() == Some(format!("orbit on {ip}").as_str()), pal, (!self.ran.busy()).then(|| Msg::UpdateOrbitOn(ip.clone()))));
            // A button for each kind of update there, one under the other.
            let mut buttons = column![].spacing(4).align_x(Alignment::End);
            if let Some(o) = orbit_ {
                buttons = buttons.push(o);
            }
            // While a model runs on a Spark, what waits there stays, its button off; the pointer on it says why.
            let in_use = serving.contains(&ip);
            let held = |label: &'static str, then: &str| look::tip(act(label, false, 1.0, pal, None::<Msg>), self.in_use_words(then), pal);
            let blocked = self.vade_blocked();
            if vade_behind.contains(&ip) {
                buttons = buttons.push(if self.upgrade.is_some() || self.busy_word_at(&ip).is_some_and(|w| w.contains("Vade")) {
                    act("Updating Vade…", false, 1.0, pal, None)
                } else if let Some(why) = blocked.clone() {
                    look::tip(act("Update Vade", false, 1.0, pal, None::<Msg>), why, pal)
                } else {
                    look::sure("Update Vade", self.armed.as_deref() == Some(format!("vade {ip}").as_str()), pal, Some(Msg::UpdateVade(ip.clone())))
                });
            }
            if self.rack.as_ref().is_some_and(|r| r.head == ip) && self.vade.stage_behind() {
                let staging = matches!(self.vade.stage_state, Some(engine::State::Working(_)));
                buttons = buttons.push(if staging || self.upgrade.is_some() {
                    act("Installing…", false, 1.0, pal, None)
                } else if let Some(why) = blocked {
                    look::tip(act("Install engine", false, 1.0, pal, None::<Msg>), why, pal)
                } else {
                    look::sure("Install engine", self.armed.as_deref() == Some("stage"), pal, Some(Msg::StageVade))
                });
            }
            let needs_restart = self.waits.get(&ip).is_some_and(|w| w.iter().any(|x| x == "needs a restart"));
            let switch_waits = self.rack.as_ref().is_some_and(|r| r.device.iter().any(|d| d.address == ip && d.kind == "switch")) && words.iter().any(|w| w.starts_with("RouterOS ") || w.starts_with("RouterBOOT "));
            if self.switch_running() && self.switch_up.as_ref().is_some_and(|(a, ..)| *a == ip) {
                buttons = buttons.push(act("Updating…", false, 1.0, pal, None));
            } else if let (true, Some(why)) = (switch_waits, self.switch_held()) {
                buttons = buttons.push(look::tip(act("Install", false, 1.0, pal, None::<Msg>), why, pal));
            } else if switch_waits {
                buttons = buttons.push(look::sure("Install", self.armed.as_deref() == Some(format!("switch {ip}").as_str()), pal, Some(Msg::UpdateSwitch(ip.clone()))));
            } else if installable.contains(&ip) && in_use {
                buttons = buttons.push(held("Install", "install its updates"));
            } else if installable.contains(&ip) {
                buttons = buttons.push(look::sure("Install", self.armed.as_deref() == Some(key.as_str()), pal, Some(Msg::UpdateDevice(ip.clone()))));
            } else if restartable.contains(&ip) {
                buttons = buttons.push(look::sure("Restart", self.armed.as_deref() == Some(format!("restart {ip}").as_str()), pal, Some(Msg::RestartSparks(ip.clone()))));
            } else if needs_restart && in_use {
                buttons = buttons.push(held("Restart", "restart it"));
            } else if !orbit_behind && !vade_behind.contains(&ip) {
                buttons = buttons.push(act("Open", false, 1.0, pal, Some(Msg::Device(ip.clone()))));
            }
            let button_: Element<'_, Msg> = buttons.into();
            list = list.push(hover::list_row(named(&ip), words.join(" · "), button_, pal));
        }
        if installable.iter().filter(|a| !serving.contains(a)).count() > 1 {
            list = list.push(look::sure("Update all Sparks", self.armed.as_deref() == Some("update "), pal, Some(Msg::UpdateDevice(String::new()))));
        }
        if restartable.len() > 1 {
            list = list.push(look::sure(&format!("Restart all {} Sparks", restartable.len()), self.armed.as_deref() == Some("restart "), pal, Some(Msg::RestartSparks(String::new()))));
        }
        // "All" are those free to update now; Sparks a model uses wait.
        let vade_free = if self.vade_blocked().is_none() { self.vade_behind().len() } else { 0 };
        if vade_free > 1 {
            list = list.push(look::sure(&format!("Update Vade on all {vade_free}"), self.armed.as_deref() == Some("vade "), pal, Some(Msg::UpdateVade(String::new()))));
        }
        if self.armed.as_deref().is_some_and(|a| a.starts_with("vade ") || a == "stage") {
            list = list.push(text(self.upgrade_words()).font(SANS).size(SMALL).color(rgb(pal.text, 1.0)));
        }
        if let Some(note) = &self.note {
            list = list.push(text(note.as_str()).font(SANS).size(SMALL).color(rgb(pal.text, 1.0)));
        }
        list = list.push(again(updates::looking() || self.just_asked("updates"), self.field.time(), pal, Some(Msg::UpdatesLook)));
        let w = 380.0;
        let boxed = container(list).padding([12, 14]).width(w).style(move |_| container::Style {
            background: Some(Background::Color(rgb(pal.bg, 0.98))),
            border: Border { color: rgb(pal.sel, 0.6), width: 1.0, radius: 8.0.into() },
            shadow: iced::Shadow { color: rgb([0, 0, 0], 0.5), offset: iced::Vector::new(0.0, 6.0), blur_radius: 18.0 },
            ..container::Style::default()
        });
        let x = (anchor.x + anchor.width - w).max(10.0);
        container(boxed).padding(iced::Padding { top: anchor.y + anchor.height + 8.0, left: x, right: 0.0, bottom: 0.0 }).width(Length::Fill).height(Length::Fill).into()
    }

    fn subscription(&self) -> Subscription<Msg> {
        let events = iced::event::listen_with(|event, status, id| match event {
            Event::Window(window::Event::Opened { size, .. }) => Some(Msg::Opened(id, size)),
            Event::Window(window::Event::Resized(size)) => Some(Msg::Resized(size)),
            Event::Window(window::Event::Focused) => Some(Msg::Focus(true)),
            Event::Window(window::Event::Unfocused) => Some(Msg::Focus(false)),
            Event::Mouse(mouse::Event::CursorMoved { position }) => Some(Msg::Moved(position.x, position.y)),
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => Some(Msg::Pressed),
            Event::Mouse(mouse::Event::CursorLeft) => Some(Msg::Left),
            // Escape that a text field took (to leave the field) does not also leave the screen.
            Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(keyboard::key::Named::Escape), .. }) if status == iced::event::Status::Ignored => Some(Msg::Back),
            // Enter that a text field took (its own "send") is not also the screen's step.
            Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(keyboard::key::Named::Enter), .. }) if status == iced::event::Status::Ignored => Some(Msg::Enter),
            Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Character(c), modifiers, .. }) if modifiers.control() && c.as_str() == "r" => Some(Msg::Again),
            // The size, as in a browser: Ctrl + and Ctrl − (also Ctrl = on keyboards where + needs Shift), Ctrl 0 for 100 %.
            Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Character(c), modifiers, .. }) if modifiers.control() && matches!(c.as_str(), "+" | "=" | "-" | "0") => Some(Msg::Zoom(match c.as_str() {
                "-" => -1,
                "0" => 0,
                _ => 1,
            })),
            _ => None,
        });
        // Twenty pictures a second in front (the current is slow; the old app used fifteen);
        // behind another window the app only keeps its clocks (the background is not drawn
        // again, see Msg::Tick), so twice a second is plenty.
        let every = Duration::from_millis(if self.focused || self.scan.is_some() { 50 } else { 500 });
        Subscription::batch([events, iced::time::every(every).map(|_| Msg::Tick)])
    }
}

/// `orbit-app --bench [W H SCALE]`: what one frame of the field costs here, with no window.
fn bench(args: &[String]) {
    let n = |i: usize, d: f32| args.get(i).and_then(|v| v.parse().ok()).unwrap_or(d);
    let (w, h, scale) = (n(0, 1280.0), n(1, 800.0), n(2, 1.0));
    let mut field = Field::new(w, h, scale, COPY_H);
    for _ in 0..90 {
        field.frame(1.0 / 30.0);
    }
    let t0 = Instant::now();
    let frames = 300;
    let mut bytes = 0;
    for _ in 0..frames {
        field.frame(1.0 / 60.0);
        bytes = field.take_picture().2.len();
    }
    let ms = t0.elapsed().as_secs_f32() * 1000.0 / frames as f32;
    println!("{w}x{h} @{scale}: {ms:.2} ms a frame ({:.0} a second on one core), picture {:.1} MB", 1000.0 / ms, bytes as f32 / 1e6);
}

/// `orbit-app --still FILE [W H SCALE SECONDS]`: one picture of the field as a PNG.
fn still(args: &[String]) {
    let Some(file) = args.first() else { return };
    let n = |i: usize, d: f32| args.get(i).and_then(|v| v.parse().ok()).unwrap_or(d);
    let mut field = Field::new(n(1, 1280.0), n(2, 800.0), n(3, 1.0), COPY_H);
    for _ in 0..(n(4, 6.0) * 30.0) as usize {
        field.frame(1.0 / 30.0);
    }
    let (w, h, px) = field.picture();
    let out = std::fs::File::create(file).expect("the picture's file");
    let mut enc = png::Encoder::new(std::io::BufWriter::new(out), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.write_header().and_then(|mut wr| wr.write_image_data(px)).expect("the picture");
}

/// `orbit-app --scan`: the search without a window, one line per device.
fn scan_cmd() {
    let scan = scan::start();
    loop {
        std::thread::sleep(Duration::from_millis(200));
        let s = scan.lock().unwrap();
        if s.finished {
            if let Some(e) = &s.error {
                println!("{e}");
            }
            println!("{} · {} addresses", s.nets.join(" and "), s.total);
            for f in &s.found {
                println!("{:<9} {:<16} {:<18} {:<18} {:>5.1}s  {}", f.kind.word(), f.ip, f.mac, f.name, f.at, f.why);
            }
            break;
        }
    }
}

/// `orbit help`: every command for the terminal, short.
const HELP: &str = "Orbit: your Sparks, run with Vade. (`orbit` and `orbit-app` are the same program.)

  orbit                         open the app (or bring it to the front)
  orbit open rack|models|chat|usage|setup|uninstall
                                open the app on that view
  orbit open device ADDRESS     open the app on one device
  orbit code                    OpenCode in this folder, on the model the rack runs
  orbit code pi|codex|claude|hermes
                                the same with Pi, Codex, Claude Code or Hermes (extra words are passed to it)
  orbit connect URL KEY         on a computer without the rack set up: save the rack's remote-access
                                address and key (both under Remote access on the rack page), for orbit code
  orbit status                  the rack's status, as JSON (the bar reads this)
  orbit stop                    stop the running model (Vade's own stop)
  orbit power DEVICE restart    restart a device (name or address); `off` powers it off
  orbit shell DEVICE            a terminal on a device
  orbit unlock                  after a restart: a terminal at the head's unlock door, for its disk password
  orbit version                 which Orbit this is, and the newest release
  orbit update                  install the newest Orbit (fetched through the head if this computer cannot)
  orbit uninstall               remove Orbit: its parts on the rack's devices first, then everything here
                                (--here: this computer only); the app has the same under Setup → Devices → Remove Orbit
  orbit help                    this list
";

/// The sizes the app steps through (Ctrl + / Ctrl −, and Setup › Theme).
const ZOOMS: [f32; 9] = [0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.4, 1.6];
/// The narrowest the window may become in the app's own units by a larger size: below it the rack's
/// devices and the line of words run into each other.
const ZOOM_ROOM: f32 = 760.0;

/// A look at a device that failed because it did not answer (off, starting, or not on the network),
/// as against one that found something wrong there.
/// The switch port each device was last seen on, by address: one `address port` a line, in the app's folder.
fn ports_seen() -> BTreeMap<String, String> {
    std::fs::read_to_string(rack::folder().join("switch-ports")).unwrap_or_default().lines().filter_map(|l| l.split_once(' ')).map(|(a, p)| (a.trim().to_string(), p.trim().to_string())).filter(|(a, p)| !a.is_empty() && !p.is_empty()).collect()
}

fn keep_ports(ports: &BTreeMap<String, String>) {
    let _ = std::fs::write(rack::folder().join("switch-ports"), ports.iter().map(|(a, p)| format!("{a} {p}\n")).collect::<String>());
}

fn silent(s: &engine::State) -> bool {
    matches!(s, engine::State::Failed(why) if why.starts_with("The app cannot"))
}

/// Whether a Spark's saved prompts (GB) are over Vade's limit for them (GB), as its look found both.
fn over_limit(saved: &str, limit: &str) -> bool {
    matches!((saved.parse::<u64>(), limit.parse::<u64>()), (Ok(s), Ok(l)) if s > l)
}

fn main() -> iced::Result {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // The plain words (`orbit stop`, `orbit power …`) are the same as the bar's `--` forms.
    if let Some(first) = args.first_mut() {
        if ["status", "stop", "open", "power", "shell"].contains(&first.as_str()) {
            *first = format!("--{first}");
        }
    }
    match args.first().map(String::as_str) {
        Some("help" | "--help" | "-h") => {
            print!("{HELP}");
            return Ok(());
        }
        // `orbit update`: the newest release, fetched by this computer or through the head, installed.
        Some("update") => {
            let here = env!("CARGO_PKG_VERSION");
            let head = rack::load().and_then(|r| r.device.iter().find(|d| d.address == r.head && !d.this).cloned());
            let (newest, via) = match updates::newest_app_why() {
                Ok(v) => (Some(v), None),
                Err(why) => match head.as_ref().and_then(|h| updates::newest_via(h).map(|v| (v, h.clone()))) {
                    Some((v, h)) => (Some(v), Some(h)),
                    None => {
                        eprintln!("Orbit {here} · {why}");
                        std::process::exit(1);
                    }
                },
            };
            let Some(v) = newest.filter(|v| updates::newer(here, v)) else {
                println!("Orbit {here} is up to date.");
                return Ok(());
            };
            let fetch_only = args.iter().any(|a| a == "--fetch-only");
            match via {
                Some(h) => match updates::fetch_via(&h, &v) {
                    Ok(file) if fetch_only => println!("Orbit {v} fetched through {}: {}", h.name, file.display()),
                    Ok(file) => std::process::exit(std::process::Command::new("bash").args(["-c", &updates::install_script(&file, &v)]).status().map_or(1, |s| s.code().unwrap_or(1))),
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                },
                None if fetch_only => println!("Orbit {v} is out; this computer fetches it itself."),
                None => std::process::exit(std::process::Command::new("bash").args(["-c", &updates::update_script(&v)]).status().map_or(1, |s| s.code().unwrap_or(1))),
            }
            return Ok(());
        }
        // Only this Orbit's version, at once (other Orbits ask it of this one).
        Some("--version") => {
            println!("Orbit {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("version") => {
            // What the update check sees from this computer, too.
            let here = env!("CARGO_PKG_VERSION");
            match updates::newest_app_why() {
                Ok(v) if updates::newer(here, &v) => println!("Orbit {here} · {v} is out: update it from the app (Setup) or the updates mark."),
                Ok(v) => println!("Orbit {here} · the newest is {v}"),
                // This computer cannot look itself: the head may (it is asked, if there is one).
                Err(why) => match rack::load().and_then(|r| r.device.iter().find(|d| d.address == r.head && !d.this).cloned()).and_then(|h| updates::newest_via(&h).map(|v| (v, h))) {
                    Some((v, h)) if updates::newer(here, &v) => println!("Orbit {here} · {v} is out (seen through {}): `orbit update` installs it.", h.name),
                    Some((v, h)) => println!("Orbit {here} · the newest is {v} (seen through {})", h.name),
                    None => println!("Orbit {here} · {why}"),
                },
            }
            return Ok(());
        }
        Some("--bench") => {
            bench(&args[1..]);
            return Ok(());
        }
        Some("--still") => {
            still(&args[1..]);
            return Ok(());
        }
        // For the bar: what the rack does, as JSON; and Vade's own stop.
        Some("--status") => {
            bar::status_cmd();
            return Ok(());
        }
        Some("--stop") => std::process::exit(bar::stop_cmd()),
        // The open Orbit closes (an update asks this before it installs); exit 1 when none is open.
        Some("--quit") => std::process::exit(if bar::forward("quit") { 0 } else { 1 }),
        // The bar's click on a view: the app that runs shows it; none runs: this one opens on it.
        Some("--open") if bar::forward(&format!("open {}", if args.len() > 1 { args[1..].join(" ") } else { "rack".into() })) => return Ok(()),
        // A coding agent in the folder this was typed in, on the model the rack runs.
        Some("code") => std::process::exit(code::run(args.get(1).map_or("", String::as_str), args.get(2..).unwrap_or_default())),
        // Another computer keeps the way to a rack's remote access, for `orbit code` there.
        Some("connect") => std::process::exit(remote::connect_cmd(args.get(1).map_or("", String::as_str), args.get(2).map_or("", String::as_str))),
        Some("unlock" | "--unlock") => std::process::exit(unlock::unlock_cmd()),
        // Orbit taken out again: the rack's devices first, then this computer (Setup → Devices → Remove Orbit in the app).
        Some("uninstall" | "--uninstall") => std::process::exit(uninstall::cli(&args[1..])),
        // The service that keeps the rack's model at 127.0.0.1:18080 here (see `localhost`).
        Some("--rack-here") => std::process::exit(localhost::run()),
        Some("--power") => std::process::exit(bar::power_cmd(args.get(1).map_or("", String::as_str), args.get(2).map_or("", String::as_str))),
        Some("--shell") => std::process::exit(bar::shell_cmd(args.get(1).map_or("", String::as_str))),
        None if bar::forward("open") => return Ok(()),
        Some("--scan") => {
            scan_cmd();
            return Ok(());
        }
        // `--routes ADDRESS [LOGIN]`: how this computer itself already reaches an address over SSH.
        Some("--routes") => {
            for (target, user) in prep::own_routes(args.get(1).map_or("", String::as_str), args.get(2).map_or("", String::as_str), args.get(3).map_or("", String::as_str)) {
                println!("ssh {target}   (login {})", if user.is_empty() { "as ssh decides" } else { &user });
            }
            return Ok(());
        }
        _ => {}
    }
    let show = args.iter().position(|a| a == "--show").and_then(|i| args.get(i + 1)).and_then(|w| WORDS.into_iter().find(|x| x.name().eq_ignore_ascii_case(w)));
    let scene = if show.is_some() || args.iter().any(|a| a == "--words") { Scene::Words } else { Scene::Welcome };
    let find = args.iter().any(|a| a == "--find");
    #[cfg(target_os = "linux")]
    let platform = window::settings::PlatformSpecific { application_id: rack::APP.to_string(), ..Default::default() };
    #[cfg(not(target_os = "linux"))]
    let platform = window::settings::PlatformSpecific::default();
    pick_renderer();
    bar::watch_signals();
    let ran = iced::application("Orbit", Stage::update, Stage::view)
        .subscription(Stage::subscription)
        .theme(|_| Theme::Dark)
        .scale_factor(|stage| stage.zoom as f64)
        .style(|stage, _| iced::application::Appearance { background_color: rgb(stage.field.palette().bg, 1.0), text_color: rgb(stage.field.palette().text, 1.0) })
        .font(include_bytes!("../fonts/Inter-Regular.ttf").as_slice())
        .font(include_bytes!("../fonts/JetBrainsMono-Medium.ttf").as_slice())
        // The name the desktop knows the window by: its launcher entry and icon go by it.
        .window(window::Settings { size: Size::new(1280.0, 800.0), platform_specific: platform, ..Default::default() })
        .run_with(move || (Stage::new(scene, show, find), Task::none()));
    bar::clear();
    ran
}

/// Without a usable graphics driver, wgpu 0.19 does not report "no adapter": its GL path panics while
/// it starts (`gles/egl.rs`, an EGL display it cannot get), before iced can fall back to software
/// drawing. So, unless `ICED_BACKEND` is already chosen, start that same GL path once on its own; if
/// it panics, ask iced for the software renderer (tiny-skia). Costs one EGL start; a run that left
/// GL out (`WGPU_BACKEND=vulkan`) is not probed.
fn pick_renderer() {
    if std::env::var_os("ICED_BACKEND").is_some() {
        return;
    }
    let backends = wgpu::util::backend_bits_from_env().unwrap_or(wgpu::Backends::all());
    if !backends.contains(wgpu::Backends::GL) {
        return;
    }
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let ok = std::panic::catch_unwind(|| {
        drop(wgpu::Instance::new(wgpu::InstanceDescriptor { backends: wgpu::Backends::GL, ..Default::default() }));
    })
    .is_ok();
    std::panic::set_hook(hook);
    if !ok {
        eprintln!("orbit-app: no usable graphics driver; drawing in software (ICED_BACKEND=tiny-skia).");
        // SAFETY: called from `main` before any other thread of this program exists.
        unsafe { std::env::set_var("ICED_BACKEND", "tiny-skia") };
    }
}
