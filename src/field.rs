//! The field: a slow current drawn in monospace glyphs, with the wordmark as the same current
//! packed tight and lit. A port of the canvas on the vade.lol front page (Vade contributors,
//! Apache-2.0), drawn on the CPU into an RGBA picture from a glyph atlas made once per size.
//!
//! Nothing here knows about the window toolkit: sizes come in, pixels go out.

use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

/// The name drawn in the middle. The one place it is spelled.
pub const WORDMARK: &str = "ORBIT";

const MONO: &[u8] = include_bytes!("../fonts/JetBrainsMono-Medium.ttf");

const BG_RAMP: [char; 7] = [' ', '.', '·', ':', '-', '~', '='];
const LET_RAMP: [char; 9] = ['.', ':', '-', '=', '+', '*', '#', '%', '@'];
const NOISE: &str = "0123456789abcdef#%&*+=-:;<>/\\|{}[]?$@~^";
const LEVELS: usize = 64;
/// Each half of a change of background (out, then in), in seconds.
const FADE: f32 = 0.45;
/// What moves behind everything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// "Vade": Vade's slow current of signs.
    Origin,
    /// "Neo": signs falling in streams.
    Matrix,
}

impl Style {
    pub fn word(self) -> &'static str {
        match self {
            Style::Origin => "origin",
            Style::Matrix => "matrix",
        }
    }

    pub fn from_word(w: &str) -> Style {
        match w.trim() {
            "matrix" => Style::Matrix,
            _ => Style::Origin,
        }
    }
}

const STOP_AT: [f32; 8] = [0.00, 0.07, 0.20, 0.40, 0.58, 0.78, 0.90, 1.00];

/// Colours of the stage. "Nebula" is the one the site uses.
#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: [u8; 3],
    pub ink1: [u8; 3],
    pub ink2: [u8; 3],
    pub ink3: [u8; 3],
    pub text: [u8; 3],
    pub muted: [u8; 3],
    pub faint: [u8; 3],
    /// The word that is on, a headline: the brightest ink.
    pub sel: [u8; 3],
    stops: [[u8; 3]; 8],
}

pub const NEBULA: Palette = Palette {
    bg: [0x0b, 0x09, 0x16],
    ink1: [0x24, 0x18, 0x3f],
    ink2: [0x5a, 0x3a, 0xa0],
    ink3: [0x8c, 0xaa, 0xeb],
    text: [0xc8, 0xc8, 0xe0],
    muted: [0x7a, 0x76, 0xa8],
    faint: [0x4a, 0x44, 0x78],
    sel: [0xdd, 0xe4, 0xf8],
    stops: [[11, 9, 22], [20, 15, 38], [36, 24, 68], [60, 36, 110], [88, 58, 160], [110, 110, 210], [140, 170, 235], [196, 214, 248]],
};

/// Letterforms, cap height 100. Even-odd fill cuts the counters.
fn letter(c: char) -> Option<(f32, &'static str)> {
    Some(match c {
        'O' => (100.0, "M50 0C78 0 100 22 100 50C100 78 78 100 50 100C22 100 0 78 0 50C0 22 22 0 50 0Z M50 23C36 23 26 33 26 50C26 67 36 77 50 77C64 77 74 67 74 50C74 33 64 23 50 23Z"),
        'R' => (92.0, "M0 0H52C76 0 90 13 90 32C90 47 82 57 68 61L92 100H63L42 64H26V100H0Z M26 22H49C59 22 64 26 64 33C64 40 59 44 49 44H26Z"),
        'B' => (90.0, "M0 0H52C74 0 86 11 86 27C86 37 81 45 72 49C84 53 90 62 90 73C90 90 77 100 54 100H0Z M26 21H48C56 21 60 24 60 30C60 36 56 40 48 40H26Z M26 59H50C59 59 64 63 64 69C64 76 59 79 50 79H26Z"),
        'I' => (26.0, "M0 0H26V100H0Z"),
        'T' => (86.0, "M0 0H86V22H56V100H30V22H0Z"),
        'V' => (100.0, "M0 0H27L50 64L73 0H100L63 100H37Z"),
        'A' => (100.0, "M37 0H63L100 100H73L65.5 78H34.5L27 100H0Z M50 29L58.5 56H41.5Z"),
        'D' => (94.0, "M0 0H50C81 0 94 22 94 50C94 78 81 100 50 100H0Z M26 23H47C62 23 68 33 68 50C68 67 62 77 47 77H26Z"),
        'E' => (82.0, "M0 0H82V22H26V39H72V61H26V78H82V100H0Z"),
        _ => return None,
    })
}
const GAP: f32 = 14.0;

fn row_width(s: &str) -> f32 {
    s.chars().filter_map(letter).enumerate().map(|(i, (w, _))| w + if i > 0 { GAP } else { 0.0 }).sum()
}

/// The small path language of the letterforms: M, L, H, V, C and Z, absolute.
fn path(d: &str) -> Option<tiny_skia::Path> {
    let mut b = PathBuilder::new();
    let (mut cmd, mut nums, mut cur) = (' ', Vec::<f32>::new(), (0.0f32, 0.0f32));
    let mut token = String::new();
    let flush = |cmd: char, nums: &mut Vec<f32>, cur: &mut (f32, f32), b: &mut PathBuilder| {
        match (cmd, nums.len()) {
            ('M', 2) => { *cur = (nums[0], nums[1]); b.move_to(cur.0, cur.1) }
            ('L', 2) => { *cur = (nums[0], nums[1]); b.line_to(cur.0, cur.1) }
            ('H', 1) => { cur.0 = nums[0]; b.line_to(cur.0, cur.1) }
            ('V', 1) => { cur.1 = nums[0]; b.line_to(cur.0, cur.1) }
            ('C', 6) => { *cur = (nums[4], nums[5]); b.cubic_to(nums[0], nums[1], nums[2], nums[3], nums[4], nums[5]) }
            _ => return,
        }
        nums.clear();
    };
    for ch in d.chars().chain(std::iter::once(' ')) {
        if ch.is_ascii_digit() || ch == '.' || ch == '-' {
            token.push(ch);
            continue;
        }
        if !token.is_empty() {
            nums.push(token.parse().ok()?);
            token.clear();
            flush(cmd, &mut nums, &mut cur, &mut b);
        }
        if ch.is_ascii_alphabetic() {
            if ch == 'Z' { b.close() } else { cmd = ch }
        }
    }
    b.finish()
}

#[derive(Clone, Copy, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// A place where the current is kept quiet so words on top read cleanly.
#[derive(Clone, Copy)]
pub struct Zone {
    pub rect: Rect,
    /// How far around it the calm reaches, in points.
    pub pad: f32,
    /// What is left of the current inside (0 = none, 1 = all).
    pub floor: f32,
}

#[derive(Default, Clone)]
struct Art {
    s: f32,
    items: Vec<(char, f32, f32)>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    cx: f32,
    cy: f32,
    cap: f32,
}

pub struct Field {
    pal: Palette,
    font: fontdue::Font,
    /// Window size in points, and device pixels per point.
    w: f32,
    h: f32,
    dpr: f32,
    /// One cell, in points and in device pixels.
    cw: f32,
    ch: f32,
    cwd: usize,
    chd: usize,
    cols: usize,
    rows: usize,
    pw: usize,
    ph: usize,
    /// Every glyph at every brightness, already in colour: `(glyph * LEVELS + level)` cells.
    atlas: Vec<u8>,
    bgi: Vec<usize>,
    leti: Vec<usize>,
    noi: Vec<i16>,
    star_plus: usize,
    star_star: usize,
    cov: Vec<f32>,
    halo: Vec<f32>,
    quiet: Vec<f32>,
    veil: Vec<f32>,
    hash: Vec<f32>,
    nx: Vec<f32>,
    ny: Vec<f32>,
    nz: Vec<f32>,
    heat: Vec<f32>,
    glyph: Vec<i16>,
    ext: Vec<f32>,
    ext_idx: Vec<u32>,
    let_idx: Vec<u32>,
    art: Art,
    zones: Vec<Zone>,
    /// Room kept under the wordmark for the words, in points.
    copy_h: f32,
    /// The wordmark small at the top, to leave the stage to what is shown under it.
    compact: bool,
    /// No wordmark at all: the rack stands where it would be.
    bare: bool,
    /// When the letters last began to form.
    formed: f32,
    t: f32,
    light: (f32, f32),
    mouse: (f32, f32),
    prev: Option<(f32, f32)>,
    last_mouse: f32,
    mouse_in: bool,
    mouse_moved: bool,
    auto_prev: Option<(f32, f32)>,
    next_idle: f32,
    seed: u32,
    blank: Vec<u8>,
    pixels: Vec<u8>,
    /// What each cell of `pixels` shows: 0 nothing (the background), else 1 + its atlas tile.
    shown: Vec<u32>,
    /// The colours before the last change and when it began: the palette slides over (`palette`).
    from: Palette,
    since: f32,
    /// What moves behind everything (see `Style`).
    style: Style,
    /// A change of background under way: when it began and the style it goes to. The old one
    /// fades out, then the new one fades in.
    fade: Option<(f32, Style)>,
    /// One stream per column (head row, rows a second, length), and the quick ones the pointer sets off.
    rain: Vec<(f32, f32, f32)>,
    bursts: Vec<(usize, f32, f32, f32)>,
    /// Per column, the streams in it this frame (head, length, brightness).
    in_col: Vec<Vec<(f32, f32, f32)>>,
}

/// Seconds a change of colours takes.
const SLIDE: f32 = 0.9;

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    blend(a, b, t)
}

impl Palette {
    /// The same colours for a screen that is read, not only looked at: the two quiet text
    /// colours a step brighter, so that small type stays legible on the dark ground.
    pub fn content(self) -> Palette {
        if self.bg == NEBULA.bg && self.sel == NEBULA.sel {
            return Palette { muted: [0x98, 0x94, 0xc6], faint: [0x6a, 0x64, 0x9c], ..self };
        }
        Palette { muted: blend(self.muted, self.text, 0.3), faint: blend(self.faint, self.text, 0.25), ..self }
    }

    /// A palette from a desktop theme's three colours: its ground, its text and its accent.
    /// Everything between them is mixed, so any theme gives a whole set.
    pub fn from_theme(bg: [u8; 3], text: [u8; 3], accent: [u8; 3]) -> Palette {
        let stops = [bg, blend(bg, accent, 0.12), blend(bg, accent, 0.28), blend(bg, accent, 0.5), blend(bg, accent, 0.75), accent, blend(accent, text, 0.5), text];
        Palette { bg, ink1: blend(bg, accent, 0.28), ink2: blend(bg, accent, 0.62), ink3: blend(accent, text, 0.25), text, muted: blend(bg, text, 0.6), faint: blend(bg, text, 0.36), sel: blend(text, [255, 255, 255], if lum(bg) < 128.0 { 0.35 } else { 0.0 }), stops }
    }
}

fn blend(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    [0, 1, 2].map(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8)
}

fn lum(c: [u8; 3]) -> f32 {
    0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32
}

/// The desktop's theme, where it keeps one (Omarchy: `~/.local/state/omarchy/current/theme/colors.toml`).
pub fn desktop_theme() -> Option<Palette> {
    let state = std::env::var_os("XDG_STATE_HOME").map(std::path::PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/state")))?;
    let text = std::fs::read_to_string(state.join("omarchy/current/theme/colors.toml")).ok()?;
    let colour = |key: &str| {
        let line = text.lines().find(|l| l.trim_start().starts_with(key) && l[key.len()..].trim_start().starts_with('='))?;
        let hex = line.split('#').nth(1)?.trim().trim_end_matches('"');
        (hex.len() >= 6).then(|| [0, 2, 4].map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0)))
    };
    Some(Palette::from_theme(colour("background")?, colour("foreground")?, colour("accent").or_else(|| colour("blue"))?))
}

impl Field {
    /// Another set of colours: everything drawn is made anew with it.
    pub fn set_palette(&mut self, pal: Palette) {
        if pal.bg == self.pal.bg && pal.text == self.pal.text && pal.ink3 == self.pal.ink3 {
            return;
        }
        // The new colours slide in from those shown right now (also from the middle of a change).
        self.from = self.palette();
        // At the very start the theme is simply taken, without a slide.
        self.since = if self.t < 1.0 { -10.0 } else { self.t };
        self.pal = pal;
        let (w, h, dpr) = (self.w, self.h, self.dpr);
        self.w = 0.0;
        self.resize(w, h, dpr);
    }
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let q = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    q * q * (3.0 - 2.0 * q)
}

fn rnd(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    (*seed >> 8) as f32 / 16_777_216.0
}

fn blur_h(src: &[f32], dst: &mut [f32], w: usize, h: usize, r: usize) {
    let inv = 1.0 / (2 * r + 1) as f32;
    let (wi, ri) = (w as isize, r as isize);
    for y in 0..h {
        let o = y * w;
        let mut acc = 0.0;
        for x in -ri..=ri {
            acc += src[o + x.clamp(0, wi - 1) as usize];
        }
        for x in 0..w {
            dst[o + x] = acc * inv;
            acc += src[o + (x + r + 1).min(w - 1)] - src[o + x.saturating_sub(r)];
        }
    }
}

fn blur_v(src: &[f32], dst: &mut [f32], w: usize, h: usize, r: usize) {
    let inv = 1.0 / (2 * r + 1) as f32;
    let (hi, ri) = (h as isize, r as isize);
    for x in 0..w {
        let mut acc = 0.0;
        for y in -ri..=ri {
            acc += src[y.clamp(0, hi - 1) as usize * w + x];
        }
        for y in 0..h {
            dst[y * w + x] = acc * inv;
            acc += src[(y + r + 1).min(h - 1) * w + x] - src[y.saturating_sub(r) * w + x];
        }
    }
}

fn grad(stops: &[[u8; 3]; 8], p: f32) -> [f32; 3] {
    for i in 1..8 {
        if p <= STOP_AT[i] {
            let k = (p - STOP_AT[i - 1]) / (STOP_AT[i] - STOP_AT[i - 1]);
            let (a, b) = (stops[i - 1], stops[i]);
            return [0, 1, 2].map(|j| a[j] as f32 + (b[j] as f32 - a[j] as f32) * k);
        }
    }
    stops[7].map(|v| v as f32)
}

#[allow(clippy::too_many_arguments)]
fn blit(px: &mut [u8], pw: usize, ph: usize, atlas: &[u8], cwd: usize, chd: usize, lv: usize, ci: usize, c: usize, r: usize) {
    let (x0, y0) = (c * cwd, r * chd);
    if x0 >= pw || y0 >= ph {
        return;
    }
    let wide = cwd.min(pw - x0) * 4;
    let base = (ci * LEVELS + lv.min(LEVELS - 1)) * cwd * chd * 4;
    for y in 0..chd.min(ph - y0) {
        let (s, d) = (base + y * cwd * 4, ((y0 + y) * pw + x0) * 4);
        px[d..d + wide].copy_from_slice(&atlas[s..s + wide]);
    }
}

/// A cell back to the background, as `blit` clips it.
#[allow(clippy::too_many_arguments)]
fn unblit(px: &mut [u8], blank: &[u8], pw: usize, ph: usize, cwd: usize, chd: usize, c: usize, r: usize) {
    let (x0, y0) = (c * cwd, r * chd);
    if x0 >= pw || y0 >= ph {
        return;
    }
    let wide = cwd.min(pw - x0) * 4;
    for y in 0..chd.min(ph - y0) {
        let d = ((y0 + y) * pw + x0) * 4;
        px[d..d + wide].copy_from_slice(&blank[d..d + wide]);
    }
}

impl Field {
    pub fn new(w: f32, h: f32, dpr: f32, copy_h: f32) -> Self {
        let font = fontdue::Font::from_bytes(MONO, fontdue::FontSettings::default()).expect("the bundled font");
        let mut f = Field {
            pal: NEBULA,
            font,
            w: 0.0,
            h: 0.0,
            dpr: 1.0,
            cw: 1.0,
            ch: 1.0,
            cwd: 1,
            chd: 1,
            cols: 0,
            rows: 0,
            pw: 0,
            ph: 0,
            atlas: vec![],
            bgi: vec![],
            leti: vec![],
            noi: vec![],
            star_plus: 0,
            star_star: 0,
            cov: vec![],
            halo: vec![],
            quiet: vec![],
            veil: vec![],
            hash: vec![],
            nx: vec![],
            ny: vec![],
            nz: vec![],
            heat: vec![],
            glyph: vec![],
            ext: vec![],
            ext_idx: vec![],
            let_idx: vec![],
            art: Art::default(),
            zones: vec![],
            copy_h,
            compact: false,
            bare: false,
            formed: 0.0,
            t: 0.0,
            light: (0.0, 0.0),
            mouse: (0.0, 0.0),
            prev: None,
            last_mouse: -1e9,
            mouse_in: false,
            mouse_moved: false,
            auto_prev: None,
            next_idle: 1.5,
            seed: 0x9e37_79b9,
            blank: vec![],
            pixels: vec![],
            shown: vec![],
            from: NEBULA,
            since: -10.0,
            style: Style::Origin,
            fade: None,
            rain: vec![],
            bursts: vec![],
            in_col: vec![],
        };
        f.resize(w, h, dpr);
        f
    }

    /// The colours as they stand now: during a change, on their way from the old to the new.
    pub fn palette(&self) -> Palette {
        let k = smooth(0.0, 1.0, (self.t - self.since) / SLIDE);
        if k >= 1.0 {
            return self.pal;
        }
        let (a, b) = (self.from, self.pal);
        Palette { bg: mix(a.bg, b.bg, k), ink1: mix(a.ink1, b.ink1, k), ink2: mix(a.ink2, b.ink2, k), ink3: mix(a.ink3, b.ink3, k), text: mix(a.text, b.text, k), muted: mix(a.muted, b.muted, k), faint: mix(a.faint, b.faint, k), sel: mix(a.sel, b.sel, k), stops: std::array::from_fn(|i| mix(a.stops[i], b.stops[i], k)) }
    }

    /// How far a change of colours has come, 0..1 (1: none under way).
    pub fn sliding(&self) -> f32 {
        smooth(0.0, 1.0, (self.t - self.since) / SLIDE)
    }

    /// What moves behind everything: the one shown now fades out, then this one fades in.
    pub fn set_style(&mut self, style: Style) {
        match self.fade {
            // Still fading out: it goes to this one instead.
            Some((at, _)) if self.t - at < FADE => self.fade = Some((at, style)),
            // Fading in: from as bright as it is now, out again, unless it is this one already.
            Some((at, to)) => {
                if to != style {
                    let shown = smooth(0.0, 1.0, (self.t - at - FADE) / FADE);
                    self.fade = Some((self.t - (1.0 - shown) * FADE, style));
                }
            }
            None if self.style != style => self.fade = Some((self.t, style)),
            None => {}
        }
    }

    /// Whether a change of background is under way (it is drawn every frame until it is done).
    pub fn fading(&self) -> bool {
        self.fade.is_some()
    }

    /// How bright the background is drawn, 0..1, and the style is switched halfway through a change.
    fn fade_step(&mut self) -> f32 {
        let Some((at, to)) = self.fade else { return 1.0 };
        let k = (self.t - at) / FADE;
        if k < 1.0 {
            return 1.0 - smooth(0.0, 1.0, k);
        }
        if self.style != to {
            self.style = to;
            self.seed_rain();
        }
        if k >= 2.0 {
            self.fade = None;
            return 1.0;
        }
        smooth(0.0, 1.0, k - 1.0)
    }

    pub fn style(&self) -> Style {
        self.style
    }

    /// A stream for every column, somewhere above or on the screen, each at its own pace.
    fn seed_rain(&mut self) {
        let rows = self.rows as f32;
        // Spread over the screen and above it: a single picture (the background standing still)
        // already shows streams, and moving ones keep coming from above.
        self.rain = (0..self.cols).map(|_| (rnd(&mut self.seed) * rows * 1.6 - rows * 0.5, 4.0 + rnd(&mut self.seed) * 10.0, 6.0 + rnd(&mut self.seed) * 18.0)).collect();
        self.bursts.clear();
    }

    /// The picture: width, height and RGBA bytes, in device pixels.
    pub fn picture(&self) -> (u32, u32, &[u8]) {
        (self.pw as u32, self.ph as u32, &self.pixels)
    }

    /// A copy of the picture to hand over (the field keeps its own: only cells that change are drawn again).
    pub fn take_picture(&mut self) -> (u32, u32, Vec<u8>) {
        (self.pw as u32, self.ph as u32, self.pixels.clone())
    }

    /// The wordmark shown, or the field alone (the rack then stands in its place).
    pub fn wordmark(&mut self, on: bool) {
        if on == self.bare {
            self.bare = !on;
            self.layout();
            self.masks();
            self.formed = self.t - 0.25;
        }
    }

    /// The wordmark small at the top, or large in the middle. The letters form again.
    pub fn compact(&mut self, on: bool) {
        if on != self.compact {
            self.compact = on;
            self.layout();
            self.masks();
            self.formed = self.t - 0.25;
        }
    }

    /// Where the words under the wordmark start, in points from the top.
    pub fn copy_top(&self) -> f32 {
        if self.bare {
            // No wordmark: what stands on the stage begins a little above the middle.
            return (self.h * 0.27).round();
        }
        self.art.y + self.art.h + if self.compact { 22.0 } else { (self.h * 0.04).max(24.0) }
    }

    pub fn time(&self) -> f32 {
        self.t
    }

    /// A new window size: cells, atlas, letters and masks are made again. The clock runs on.
    pub fn resize(&mut self, w: f32, h: f32, dpr: f32) {
        let (w, h) = (w.max(200.0), h.max(200.0));
        let dpr = dpr.clamp(0.5, 2.0);
        if (w, h, dpr) == (self.w, self.h, self.dpr) {
            return;
        }
        (self.w, self.h, self.dpr) = (w, h, dpr);
        let fs = (w / 118.0).clamp(7.5, 17.0);
        let advance = self.font.metrics('M', fs * dpr).advance_width;
        self.cwd = (advance.round() as usize).max(4);
        self.chd = ((fs * 1.22 * dpr).round() as usize).max(8);
        (self.cw, self.ch) = (self.cwd as f32 / dpr, self.chd as f32 / dpr);
        self.cols = (w / self.cw).ceil() as usize + 1;
        self.rows = (h / self.ch).ceil() as usize + 1;
        (self.pw, self.ph) = ((w * dpr).round() as usize, (h * dpr).round() as usize);
        let bg = self.pal.bg;
        self.blank = [bg[0], bg[1], bg[2], 255].repeat(self.pw * self.ph);
        self.pixels = self.blank.clone();
        self.shown = vec![0; self.cols * self.rows];
        self.atlas(fs * dpr);
        self.layout();
        self.masks();
        if self.rain.len() != self.cols {
            self.seed_rain();
        }
        if self.t - self.last_mouse > 4.0 {
            self.light = (self.auto_x(self.t), self.auto_y(self.t));
        }
    }

    fn atlas(&mut self, px: f32) {
        let mut chars: Vec<char> = vec![];
        for c in BG_RAMP.iter().chain(LET_RAMP.iter()).copied().chain(NOISE.chars()) {
            if !chars.contains(&c) {
                chars.push(c);
            }
        }
        let at = |c: char| chars.iter().position(|x| *x == c).unwrap_or(0);
        self.bgi = BG_RAMP.iter().map(|c| at(*c)).collect();
        self.leti = LET_RAMP.iter().map(|c| at(*c)).collect();
        self.noi = NOISE.chars().map(|c| at(c) as i16).collect();
        (self.star_plus, self.star_star) = (at('+'), at('*'));

        let (cwd, chd) = (self.cwd, self.chd);
        let cell = cwd * chd;
        let lines = self.font.horizontal_line_metrics(px);
        let (ascent, descent) = lines.map(|l| (l.ascent, l.descent)).unwrap_or((px * 0.8, -px * 0.2));
        // The middle of the em box sits on the middle of the cell, as the site's canvas does it.
        let baseline = chd as f32 / 2.0 + (ascent + descent) / 2.0 + self.dpr * 0.5;
        let mut shapes: Vec<Vec<u8>> = Vec::with_capacity(chars.len());
        for c in &chars {
            let (m, bitmap) = self.font.rasterize(*c, px);
            let mut shape = vec![0u8; cell];
            let x0 = ((cwd as f32 - m.advance_width) / 2.0 + m.xmin as f32).round() as isize;
            let y0 = (baseline - (m.ymin as f32 + m.height as f32)).round() as isize;
            for y in 0..m.height {
                for x in 0..m.width {
                    let (tx, ty) = (x0 + x as isize, y0 + y as isize);
                    if tx >= 0 && ty >= 0 && (tx as usize) < cwd && (ty as usize) < chd {
                        shape[ty as usize * cwd + tx as usize] = bitmap[y * m.width + x];
                    }
                }
            }
            shapes.push(shape);
        }
        let bg = self.pal.bg.map(|v| v as f32);
        self.atlas = vec![255u8; chars.len() * LEVELS * cell * 4];
        for (ci, shape) in shapes.iter().enumerate() {
            for l in 0..LEVELS {
                let ink = grad(&self.pal.stops, l as f32 / (LEVELS - 1) as f32);
                let base = (ci * LEVELS + l) * cell * 4;
                for (p, a) in shape.iter().enumerate() {
                    let k = *a as f32 / 255.0;
                    for j in 0..3 {
                        self.atlas[base + p * 4 + j] = (bg[j] + (ink[j] - bg[j]) * k).round() as u8;
                    }
                }
            }
        }
    }

    fn layout(&mut self) {
        let (w, h) = (self.w, self.h);
        // Wide windows get one line; tall narrow ones stack the name in two.
        let stacked = w / h < 0.95 && w < 820.0;
        let half = WORDMARK.len() / 2;
        let lines: Vec<&str> = if stacked { vec![&WORDMARK[..half], &WORDMARK[half..]] } else { vec![WORDMARK] };
        let line_gap = 22.0;
        let w_units = lines.iter().map(|l| row_width(l)).fold(0.0, f32::max);
        let h_units = lines.len() as f32 * 100.0 + (lines.len() - 1) as f32 * line_gap;
        let (footer_h, copy_h, gap_below) = (52.0, self.copy_h, (h * 0.04).max(24.0));
        let share = if stacked { 0.42 } else if h < 560.0 { 0.3 } else { 0.37 };
        let mut s = ((w * if stacked { 0.86 } else { 0.8 }) / w_units).min(h * share / h_units);
        let mut top = (h - (h_units * s + gap_below + copy_h)) * 0.47;
        let over = top + h_units * s + gap_below + copy_h - (h - footer_h);
        if over > 0.0 {
            s = (s - over / h_units).max(0.2);
            top = ((h - footer_h - (h_units * s + gap_below + copy_h)) * 0.5).max(52.0);
        }
        if self.compact {
            s = (w * 0.44 / w_units).min(h * 0.16 / h_units);
            top = 40.0;
        }
        // Snapped to the grid so the strokes sit cleanly on it.
        top = (top.max(if self.compact { 28.0 } else { 56.0 }) / self.ch).round() * self.ch;
        let mut items = vec![];
        for (li, line) in lines.iter().enumerate() {
            let mut x = (((w - row_width(line) * s) / 2.0) / self.cw).round() * self.cw;
            let y = top + li as f32 * (100.0 + line_gap) * s;
            for c in line.chars() {
                if let Some((lw, _)) = letter(c) {
                    items.push((c, x, y));
                    x += (lw + GAP) * s;
                }
            }
        }
        if self.bare {
            items.clear();
        }
        let (aw, ah) = (w_units * s, h_units * s);
        let ax = (w - aw) / 2.0;
        self.art = Art { s, items, x: ax, y: top, w: aw, h: ah, cx: ax + aw / 2.0, cy: top + ah / 2.0, cap: 100.0 * s };
    }

    fn masks(&mut self) {
        const SS: usize = 4;
        let (cols, rows, cw, ch) = (self.cols, self.rows, self.cw, self.ch);
        let (mw, mh) = (cols * SS, rows * SS);
        let n = cols * rows;
        let mut mask = vec![0f32; mw * mh];
        if let Some(mut pm) = Pixmap::new(mw as u32, mh as u32) {
            let mut paint = Paint::default();
            paint.set_color_rgba8(255, 255, 255, 255);
            paint.anti_alias = true;
            let (kx, ky) = (SS as f32 / cw, SS as f32 / ch);
            for (c, x, y) in &self.art.items {
                if let Some(p) = letter(*c).and_then(|(_, d)| path(d)) {
                    let tr = Transform::from_row(kx * self.art.s, 0.0, 0.0, ky * self.art.s, x * kx, y * ky);
                    pm.fill_path(&p, &paint, FillRule::EvenOdd, tr, None);
                }
            }
            for (i, px) in pm.data().chunks_exact(4).enumerate() {
                mask[i] = px[3] as f32 / 255.0;
            }
        }
        self.cov = vec![0.0; n];
        self.nx = vec![0.0; n];
        self.ny = vec![0.0; n];
        self.nz = vec![0.0; n];
        self.heat = vec![0.0; n];
        self.glyph = vec![-1; n];
        self.ext = vec![0.0; n];
        self.hash = vec![0.0; n];
        self.veil = vec![1.0; n];
        for r in 0..rows {
            for c in 0..cols {
                let mut sum = 0.0;
                for y in 0..SS {
                    let o = (r * SS + y) * mw + c * SS;
                    sum += mask[o..o + SS].iter().sum::<f32>();
                }
                self.cov[r * cols + c] = sum / (SS * SS) as f32;
            }
        }

        // Height field: the mask blurred, so every letter gets a rounded bevel to catch light.
        let (sub_w, sub_h) = (cw / SS as f32, ch / SS as f32);
        let bevel = self.art.cap * 0.13;
        let rad = ((bevel / ((sub_w + sub_h) / 2.0) / 2.2).round() as usize).max(1);
        let mut ha = mask.clone();
        let mut hb = vec![0f32; mw * mh];
        for _ in 0..3 {
            blur_h(&ha, &mut hb, mw, mh, rad);
            blur_v(&hb, &mut ha, mw, mh, rad);
        }
        let h_at = |x: isize, y: isize| ha[y.clamp(0, mh as isize - 1) as usize * mw + x.clamp(0, mw as isize - 1) as usize];
        let k = bevel * 0.9;
        self.let_idx.clear();
        for r in 0..rows {
            for c in 0..cols {
                let i = r * cols + c;
                if self.cov[i] <= 0.04 {
                    continue;
                }
                let (sx, sy) = ((c * SS + 2) as isize, (r * SS + 2) as isize);
                let dx = (h_at(sx + 2, sy) - h_at(sx - 2, sy)) / (4.0 * sub_w);
                let dy = (h_at(sx, sy + 2) - h_at(sx, sy - 2)) / (4.0 * sub_h);
                let (nx, ny, nz) = (-dx * k, -dy * k, 1.0f32);
                let nl = (nx * nx + ny * ny + nz * nz).sqrt();
                (self.nx[i], self.ny[i], self.nz[i]) = (nx / nl, ny / nl, nz / nl);
                if self.cov[i] > 0.4 {
                    self.let_idx.push(i as u32);
                }
            }
        }

        // Candidate cells for the extrusion (the letters' depth), near the art only.
        self.ext_idx.clear();
        let c0 = ((self.art.x / cw).floor() as isize - 10).max(0) as usize;
        let c1 = ((((self.art.x + self.art.w) / cw).ceil() as isize + 10).max(0) as usize).min(cols - 1);
        let r0 = ((self.art.y / ch).floor() as isize - 5).max(0) as usize;
        let r1 = ((((self.art.y + self.art.h) / ch).ceil() as isize + 5).max(0) as usize).min(rows - 1);
        for r in r0..=r1 {
            for c in c0..=c1 {
                if self.cov[r * cols + c] <= 0.04 {
                    self.ext_idx.push((r * cols + c) as u32);
                }
            }
        }

        // Halo: a soft blur of the letters, so the current thickens as it nears them.
        let mut a = self.cov.clone();
        let mut b = vec![0f32; n];
        let (rx, ry) = (((26.0 / cw).round() as usize).max(2), ((26.0 / ch).round() as usize).max(1));
        for _ in 0..3 {
            blur_h(&a, &mut b, cols, rows, rx);
            blur_v(&b, &mut a, cols, rows, ry);
        }
        self.halo = a.iter().map(|v| (v * 1.6).min(1.0)).collect();

        for r in 0..rows {
            let py = (r as f32 + 0.5) * ch;
            for c in 0..cols {
                let px = (c as f32 + 0.5) * cw;
                let hsh = ((c as f64 * 127.1 + r as f64 * 311.7).sin() * 43758.5453).rem_euclid(1.0);
                self.hash[r * cols + c] = hsh as f32;
                // The site's veil: darker towards the edges and along the bottom.
                let d = (((px - self.w * 0.5) / (self.w * 1.2)).powi(2) + ((py - self.h * 0.42) / (self.h * 0.9)).powi(2)).sqrt();
                let edge = ((d - 0.55) / 0.45).clamp(0.0, 1.0) * 0.55;
                let low = ((py / self.h - 0.72) / 0.28).clamp(0.0, 1.0) * 0.6;
                self.veil[r * cols + c] = (1.0 - edge) * (1.0 - low);
            }
        }
        self.calm();
    }

    /// The quiet places are worked out again from the zones.
    fn calm(&mut self) {
        let (cols, rows) = (self.cols, self.rows);
        self.quiet = vec![1.0; cols * rows];
        for r in 0..rows {
            let py = (r as f32 + 0.5) * self.ch;
            for c in 0..cols {
                let px = (c as f32 + 0.5) * self.cw;
                let mut q = 1.0f32;
                for z in &self.zones {
                    if z.rect.w <= 0.0 || z.rect.h <= 0.0 {
                        continue;
                    }
                    let dx = (z.rect.x - px).max(px - (z.rect.x + z.rect.w)).max(0.0);
                    let dy = (z.rect.y - py).max(py - (z.rect.y + z.rect.h)).max(0.0);
                    let k = ((dx / 1.6).hypot(dy) / z.pad).min(1.0);
                    q = q.min(z.floor + (1.0 - z.floor) * k * k * (3.0 - 2.0 * k));
                }
                self.quiet[r * cols + c] = q;
            }
        }
    }

    pub fn set_zones(&mut self, zones: Vec<Zone>) {
        self.zones = zones;
        self.calm();
    }

    // Slow automatic drift of the light while the pointer rests.
    fn auto_x(&self, t: f32) -> f32 {
        self.art.cx + self.art.w * 0.44 * (t * 0.11 + 2.2).sin()
    }
    fn auto_y(&self, t: f32) -> f32 {
        self.art.y + self.art.h * 0.3 + self.art.h * 0.5 * (t * 0.19 + 0.4).sin()
    }

    pub fn pointer(&mut self, x: f32, y: f32) {
        if self.prev.is_none() || self.t - self.last_mouse > 0.4 {
            self.prev = Some((x, y));
        }
        self.mouse = (x, y);
        (self.mouse_in, self.mouse_moved, self.last_mouse) = (true, true, self.t);
    }

    pub fn press(&mut self) {
        let (x, y) = self.mouse;
        self.prev = Some((x, y));
        (self.mouse_in, self.last_mouse) = (true, self.t);
        self.stamp(x, y, 1.0, self.churn_r() * 1.15);
    }

    pub fn leave(&mut self) {
        self.mouse_in = false;
    }

    fn churn_r(&self) -> f32 {
        (self.art.cap * 0.32).clamp(34.0, 112.0)
    }

    /// Churn: cells around a point re-roll through noise glyphs, then settle back.
    fn stamp(&mut self, x: f32, y: f32, amp: f32, r: f32) {
        let (cols, rows, cw, ch) = (self.cols, self.rows, self.cw, self.ch);
        if cols == 0 {
            return;
        }
        let c0 = ((x - r) / cw).floor().max(0.0) as usize;
        let c1 = (((x + r) / cw).ceil().max(0.0) as usize).min(cols - 1);
        let r0 = ((y - r) / ch).floor().max(0.0) as usize;
        let r1 = (((y + r) / ch).ceil().max(0.0) as usize).min(rows - 1);
        for row in r0..=r1 {
            let dy = ((row as f32 + 0.5) * ch - y) * 1.15;
            for c in c0..=c1 {
                let dx = (c as f32 + 0.5) * cw - x;
                let d = (dx * dx + dy * dy).sqrt() / r;
                if d >= 1.0 || rnd(&mut self.seed) < d * d * 0.75 {
                    continue;
                }
                let i = row * cols + c;
                let mut v = amp * (0.45 + 0.55 * (1.0 - d));
                if self.cov[i] <= 0.04 {
                    v *= 0.42;
                }
                if self.quiet[i] < 0.98 {
                    if self.quiet[i] < 0.35 {
                        continue;
                    }
                    v *= self.quiet[i] * self.quiet[i];
                }
                if v > self.heat[i] {
                    self.heat[i] = v;
                    if self.glyph[i] < 0 || rnd(&mut self.seed) < 0.5 {
                        self.glyph[i] = self.noi[(rnd(&mut self.seed) * self.noi.len() as f32) as usize % self.noi.len()];
                    }
                }
            }
        }
    }

    fn stamp_path(&mut self, a: (f32, f32), b: (f32, f32), amp: f32, r: f32) {
        let dist = (b.0 - a.0).hypot(b.1 - a.1);
        let n = ((dist / (r * 0.35)).ceil() as usize).clamp(1, 24);
        for k in 1..=n {
            let f = k as f32 / n as f32;
            self.stamp(a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f, amp, r);
        }
    }

    /// The glyphs along the edge of a box churn once: used when the frame changes what it shows.
    pub fn burst(&mut self, rect: Rect, amp: f32) {
        let r = 30.0;
        let steps = ((rect.w / (r * 0.8)).ceil() as usize).max(1);
        for k in 0..=steps {
            let x = rect.x + rect.w * k as f32 / steps as f32;
            self.stamp(x, rect.y, amp, r);
            self.stamp(x, rect.y + rect.h, amp, r);
        }
        let steps = ((rect.h / (r * 0.8)).ceil() as usize).max(1);
        for k in 0..=steps {
            let y = rect.y + rect.h * k as f32 / steps as f32;
            self.stamp(rect.x, y, amp, r);
            self.stamp(rect.x + rect.w, y, amp, r);
        }
    }

    fn idle_spark(&mut self) {
        if self.let_idx.is_empty() {
            return;
        }
        let i = self.let_idx[(rnd(&mut self.seed) * self.let_idx.len() as f32) as usize % self.let_idx.len()] as usize;
        let len = 2 + (rnd(&mut self.seed) * 4.0) as usize;
        let row = i / self.cols;
        for j in 0..len {
            let q = i + j;
            if q >= self.cov.len() || q / self.cols != row || self.cov[q] <= 0.04 {
                break;
            }
            self.heat[q] = self.heat[q].max(0.5 + rnd(&mut self.seed) * 0.15);
            self.glyph[q] = self.noi[(rnd(&mut self.seed) * self.noi.len() as f32) as usize % self.noi.len()];
        }
    }

    /// One step of time, then the picture is drawn again.
    /// Time goes on, nothing is drawn anew: the background stands still.
    pub fn tick(&mut self, dt: f32) {
        self.t += dt.clamp(0.0, 0.05);
    }

    pub fn frame(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.05);
        self.t += dt;
        let t = self.t;
        let follow = self.mouse_in && t - self.last_mouse < 4.0;
        let target = if follow { self.mouse } else { (self.auto_x(t), self.auto_y(t)) };
        let kf = 1.0 - (-dt * if follow { 7.0 } else { 2.2 }).exp();
        self.light.0 += (target.0 - self.light.0) * kf;
        self.light.1 += (target.1 - self.light.1) * kf;
        if self.style == Style::Matrix {
            self.fall(dt);
        }
        if t > 2.4 {
            if self.style == Style::Matrix && self.mouse_moved {
                // Under the pointer the glyphs start to fall: quick bright streams from where it is.
                let (c, r) = ((self.mouse.0 / self.cw) as isize, self.mouse.1 / self.ch);
                for dc in -1..=1isize {
                    let col = c + dc;
                    if col >= 0 && (col as usize) < self.cols && self.bursts.len() < 240 && rnd(&mut self.seed) < 0.55 {
                        let (speed, len) = (22.0 + rnd(&mut self.seed) * 18.0, 8.0 + rnd(&mut self.seed) * 10.0);
                        self.bursts.push((col as usize, r - rnd(&mut self.seed) * 2.0, speed, len));
                    }
                }
            }
            if self.mouse_moved {
                if let Some(p) = self.prev {
                    self.stamp_path(p, self.mouse, 1.0, self.churn_r());
                }
                self.prev = Some(self.mouse);
                self.mouse_moved = false;
            }
            if !follow {
                // The same effect, drifting on its own.
                let far = self.auto_prev.is_none_or(|p| (self.light.0 - p.0).hypot(self.light.1 - p.1) > 5.0);
                if far {
                    if let Some(p) = self.auto_prev {
                        self.stamp_path(p, self.light, 0.62, self.churn_r() * 0.8);
                    }
                    self.auto_prev = Some(self.light);
                }
            } else {
                self.auto_prev = None;
            }
            if t > self.next_idle {
                self.idle_spark();
                self.next_idle = t + 0.35 + rnd(&mut self.seed) * 0.7;
            }
        }
        self.draw(dt);
    }

    /// The streams move down; one that has left the screen starts again above it.
    fn fall(&mut self, dt: f32) {
        let rows = self.rows as f32;
        for i in 0..self.rain.len() {
            let (head, speed, len) = self.rain[i];
            let head = head + speed * dt;
            self.rain[i] = if head - len > rows { (-rnd(&mut self.seed) * rows * 0.8, 4.0 + rnd(&mut self.seed) * 10.0, 6.0 + rnd(&mut self.seed) * 18.0) } else { (head, speed, len) };
        }
        for b in &mut self.bursts {
            b.1 += b.2 * dt;
        }
        self.bursts.retain(|b| b.1 - b.3 < rows);
        self.in_col = vec![vec![]; self.cols];
        for (c, (head, _, len)) in self.rain.iter().enumerate() {
            self.in_col[c].push((*head, *len, 0.7));
        }
        for (c, head, _, len) in &self.bursts {
            if let Some(v) = self.in_col.get_mut(*c) {
                v.push((*head, *len, 1.0));
            }
        }
    }

    fn draw(&mut self, dt: f32) {
        let t = self.t;
        let tt = t * 0.55;
        let prog = smooth(0.0, 1.0, (t - self.formed - 0.25) / if self.formed > 0.0 { 1.1 } else { 2.6 });
        // The picture is kept from frame to frame; `shown` says what each cell holds (0: nothing).
        if self.pixels.len() != self.blank.len() || self.shown.len() != self.cols * self.rows {
            self.pixels = self.blank.clone();
            self.shown = vec![0; self.cols * self.rows];
        }

        let l1 = (LEVELS - 1) as f32;
        // The background's own levels (not the wordmark's), lower while it changes.
        let lb = l1 * self.fade_step();
        let (cw, ch, cols, rows) = (self.cw, self.ch, self.cols, self.rows);
        let (sx, sy) = (cw / 95.0, ch / 95.0);
        let (lx, ly) = self.light;
        let big = self.w.max(self.h);
        let inv_r2 = 1.0 / (big * 0.15).clamp(130.0, 300.0).powi(2);
        let lz = self.art.cap * 0.9 + 90.0;
        let inv_fall2 = 1.0 / (big * 0.26).powi(2);
        let (kx, ky, kz) = (-0.42f32, -0.55f32, 0.72f32); // fixed key light, upper left
        let sweep = ((t * 0.07) % 1.7 - 0.35) * (self.art.w + self.art.h) + self.art.x;
        let decay = if dt > 0.0 { (-dt / 0.55).exp() } else { 1.0 };

        // Extrusion: the letters' depth falls away from the light.
        let fade_e = smooth(0.55, 1.0, prog);
        if fade_e > 0.0 {
            let (mut ex, mut ey) = (self.art.cx - lx, (self.art.cy - ly) * 0.8 + self.art.h * 0.25);
            let el = ex.hypot(ey).max(1.0);
            let depth = self.art.cap * 0.17 * ((el / (self.art.w * 0.35)).min(1.0) * 0.6 + 0.4);
            ex = ex / el * depth / cw;
            ey = ey / el * depth / ch;
            const STEPS: i32 = 7;
            for j in 0..self.ext_idx.len() {
                let i = self.ext_idx[j] as usize;
                let (c, r) = ((i % cols) as f32, (i / cols) as f32);
                let mut hit = 0;
                for k in 1..=STEPS {
                    let qc = (c - ex * k as f32 / STEPS as f32).round();
                    let qr = (r - ey * k as f32 / STEPS as f32).round();
                    if qc >= 0.0 && qr >= 0.0 && (qc as usize) < cols && (qr as usize) < rows && self.cov[qr as usize * cols + qc as usize] > 0.5 {
                        hit = k;
                        break;
                    }
                }
                self.ext[i] = if hit > 0 { (1.0 - (hit - 1) as f32 / STEPS as f32) * fade_e } else { 0.0 };
            }
        }

        let Field { pixels, blank, shown, atlas, heat, glyph, cov, quiet, veil, halo, hash, nx, ny, nz, ext, noi, bgi, leti, seed, in_col, .. } = self;
        let matrix = self.style == Style::Matrix;
        let (pw, ph, cwd, chd) = (self.pw, self.ph, self.cwd, self.chd);
        let (art_y, light_a) = (self.art.y, 1.0f32);
        let noise = |seed: &mut u32| noi[(rnd(seed) * noi.len() as f32) as usize % noi.len()];

        // The one current that depends on the column alone, worked out once per column.
        let col_qy: Vec<f32> = (0..cols).map(|c| (c as f32 * sx * 0.8 - tt * 0.17).sin()).collect();
        for r in 0..rows {
            let y = r as f32 * sy;
            let py = (r as f32 + 0.5) * ch;
            let row_qx = (y * 0.9 + tt * 0.21).sin();
            let dyl = (py - ly) * (py - ly);
            for c in 0..cols {
                let want: Option<(usize, usize)> = 'cell: {
                    // Domain-warped plasma: three slow sine currents bending each other.
                    let x = c as f32 * sx;
                    let qx = row_qx + 0.6 * (x * 0.5 + y * 0.7 - tt * 0.13).sin();
                    let qy = col_qy[c] + 0.6 * (y * 0.6 - x * 0.4 + tt * 0.11).sin();
                    let (x2, y2) = (x + qx * 0.85 + tt * 0.16, y + qy * 0.85);
                    let a = (x2 * 1.3 + tt * 0.3).sin();
                    let b = (y2 * 1.5 - tt * 0.25 + a * 0.7).sin();
                    let d = ((x2 - y2) * 0.9 + tt * 0.18 + b).sin();
                    let v = (a + b + d) / 6.0 + 0.5;
                    let i = r * cols + c;
                    let px = (c as f32 + 0.5) * cw;
                    let vx = lx - px;
                    let fl = light_a * (-(vx * vx + dyl) * inv_r2).exp();
                    let keep = veil[i];

                    // Churn state.
                    let mut h = heat[i];
                    if h > 0.0 {
                        h *= decay;
                        if h < 0.06 {
                            h = 0.0;
                            glyph[i] = -1;
                        } else if rnd(seed) < 0.1 + h * 0.55 {
                            glyph[i] = if rnd(seed) < smooth(0.08, 0.42, h) { noise(seed) } else { -1 };
                        }
                        heat[i] = h;
                    }
                    let g = if h > 0.0 { glyph[i] } else { -1 };

                    let k = cov[i];
                    if k > 0.04 {
                        let rv = ((prog * 1.6 - hash[i] * 0.45 - (1.0 - v) * 0.55) / 0.22).clamp(0.0, 1.0);
                        let kk = k * rv;
                        if kk > 0.06 {
                            // Condensing cells decode in through noise.
                            if rv < 0.97 && rnd(seed) < 0.5 {
                                heat[i] = heat[i].max(0.25 + 0.5 * (1.0 - rv));
                                if glyph[i] < 0 {
                                    glyph[i] = noise(seed);
                                }
                            }
                            // Lit bevel: key light, moving light (diffuse + specular), slow sheen.
                            let (n_x, n_y, n_z) = (nx[i], ny[i], nz[i]);
                            let id = 1.0 / (vx * vx + dyl + lz * lz).sqrt();
                            let (ldx, ldy, ldz) = (vx * id, (ly - py) * id, lz * id);
                            let att = light_a / (1.0 + (vx * vx + dyl) * inv_fall2);
                            let dp = (n_x * ldx + n_y * ldy + n_z * ldz).max(0.0) * att;
                            let dk = (n_x * kx + n_y * ky + n_z * kz).max(0.0);
                            let hz = ldz + 1.0;
                            let hl = 1.0 / (ldx * ldx + ldy * ldy + hz * hz).sqrt();
                            let sp = ((n_x * ldx + n_y * ldy + n_z * hz) * hl).max(0.0).powi(32) * att;
                            let sh = (-((px + (py - art_y) * 0.6 - sweep) / 90.0).powi(2)).exp() * 0.09;
                            let mut lum = 0.22 + 0.32 * dk + 0.5 * dp + 0.55 * sp + sh + 0.06 * fl + (v - 0.5) * 0.24;
                            if kk < 0.5 {
                                lum *= 0.55 + kk * 0.9;
                            }
                            lum = lum.clamp(0.1, 1.0);
                            let ci = if g >= 0 {
                                g as usize
                            } else {
                                let e = (0.2 + 0.55 * lum + 0.3 * v) * if kk < 0.4 { 0.55 + kk } else { 1.0 };
                                leti[((e * 9.0).floor().max(0.0) as usize).min(8)]
                            };
                            let mut lv = 0.34 + lum * 0.64 + h * 0.3;
                            if g >= 0 {
                                lv = lv.max(0.5 + h * 0.4);
                            }
                            let lv = (lv.min(1.0) * rv * keep * l1).round() as usize;
                            break 'cell Some((lv, ci));
                        }
                    }

                    let e = ext[i];
                    if e > 0.02 && k <= 0.04 {
                        // The side faces of the letters, in shadow, the current faint across them.
                        let lum = (0.1 + 0.16 * e + 0.1 * fl + (v - 0.5) * 0.06) * (1.0 + h * 1.4);
                        let ci = if g >= 0 { g as usize } else { bgi[if e > 0.66 { 5 } else if e > 0.3 { 4 } else { 3 }] };
                        let lv = (lum.min(0.6) * keep * l1).round() as usize;
                        if lv >= 2 {
                            break 'cell Some((lv, ci));
                        }
                        break 'cell None;
                    }

                    // The Matrix: a stream passing this cell lights it, brightest at its head; the glyph
                    // changes now and then. Elsewhere the usual current, quieter.
                    if matrix {
                        let mut lit = 0.0f32;
                        if let Some(col) = in_col.get(c) {
                            for (head, len, bright) in col {
                                let d = head - r as f32;
                                if d >= 0.0 && d < *len {
                                    lit = lit.max(bright * if d < 1.0 { 1.0 } else { 0.85 * (1.0 - d / len) });
                                }
                            }
                        }
                        if lit > 0.04 {
                            let flick = ((hash[i] * 7.0 + t * (1.5 + hash[i] * 3.0)).floor() as usize).wrapping_mul(2654435761) >> 7;
                            let ci = if g >= 0 { g as usize } else { noi[flick % noi.len()] as usize };
                            let lv = ((0.12 + lit * 0.82).min(1.0) * quiet[i].max(0.25) * keep * lb).round() as usize;
                            break 'cell Some((lv, ci));
                        }
                    }
                    let swell = 0.5 + 0.5 * (x * 0.21 - y * 0.33 + tt * 0.07 + qx * 0.35).sin();
                    let bv = ((0.19 + v * v * (0.66 + 0.5 * swell)) * quiet[i] + halo[i] * prog * 0.24 + fl * 0.22 * quiet[i]) * if matrix { 0.55 } else { 1.0 };
                    if g >= 0 {
                        let lv = ((0.1 + bv * 0.22 + h * 0.5).min(0.58) * keep * lb).round() as usize;
                        break 'cell Some((lv, g as usize));
                    }
                    let (ci, lv);
                    if bv < 0.32 {
                        let hs = hash[i];
                        if hs < 0.0045 && quiet[i] > 0.9 {
                            // A far star, twinkling slowly.
                            ci = if hs < 0.0015 { self.star_star } else { self.star_plus };
                            lv = ((0.17 + 0.07 * (t * (0.4 + hs * 160.0) + hs * 4000.0).sin()) * lb).round() as usize;
                        } else {
                            // Sparse dust so the dark never reads as empty.
                            if hs > (bv - 0.14) * 2.6 {
                                break 'cell None;
                            }
                            ci = bgi[1];
                            lv = (4.0 * lb / l1).round() as usize;
                        }
                    } else {
                        ci = bgi[(1 + ((bv - 0.32) * 10.0).floor() as usize).min(6)];
                        lv = ((0.05 + bv * 0.24).min(0.34) * keep * lb).round() as usize;
                    }
                    Some((lv, ci))
                };
                // Only a cell that shows something else than in the last picture is drawn again.
                let i = r * cols + c;
                let key = want.map_or(0, |(lv, ci)| (ci * LEVELS + lv.min(LEVELS - 1)) as u32 + 1);
                if shown[i] != key {
                    shown[i] = key;
                    match want {
                        Some((lv, ci)) => blit(pixels, pw, ph, atlas, cwd, chd, lv, ci, c, r),
                        None => unblit(pixels, blank, pw, ph, cwd, chd, c, r),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_background_fades_in_after_the_old_one_fades_out() {
        let mut f = Field::new(320.0, 200.0, 1.0, 0.0);
        f.set_style(Style::Matrix);
        assert!(f.fading());
        // The old one first, on its way out.
        f.frame(0.03);
        assert_eq!(f.style(), Style::Origin);
        // Changed back while it fades out: the change goes to Vade's again.
        f.set_style(Style::Origin);
        for _ in 0..(2.0 * FADE / 0.03) as usize + 2 {
            f.frame(0.03);
        }
        assert!(!f.fading());
        assert_eq!(f.style(), Style::Origin);
        f.set_style(Style::Matrix);
        for _ in 0..(2.0 * FADE / 0.03) as usize + 2 {
            f.frame(0.03);
        }
        assert!(!f.fading());
        assert_eq!(f.style(), Style::Matrix);
    }
}
