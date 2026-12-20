//! The devices as drawn (the drawings Orbit had: a DGX Spark, a low desktop computer, a
//! four-bay storage box, a rack switch), and the ring that turns while the network is searched.

use crate::field::Palette;
use crate::look::rgb;
use crate::scan::Kind;
use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme};
use std::f32::consts::TAU;

fn fade(c: Color, a: f32) -> Color {
    Color { a: c.a * a, ..c }
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    Color { r: a.r + (b.r - a.r) * t, g: a.g + (b.g - a.g) * t, b: a.b + (b.b - a.b) * t, a: a.a + (b.a - a.a) * t }
}

fn rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    Path::rounded_rectangle(Point::new(x, y), Size::new(w, h), r.min(w / 2.0).min(h / 2.0).max(0.0).into())
}

fn noise(i: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x % 1000) as f32 / 1000.0
}

struct Look {
    body: Color,
    edge: Color,
    detail: Color,
    state: Color,
}

/// What a device is drawn as. The rack's roles (Spark, switch, storage, computer) are fewer:
/// a computer may be a laptop, a Mac, a desktop; something else on the network a router, a
/// phone, a printer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Spark,
    Switch,
    Storage,
    Mac,
    Laptop,
    Desktop,
    Router,
    Phone,
    Printer,
    Thing,
}

/// What the device the app runs on is: its firmware's model name and whether it has a battery.
fn here() -> &'static str {
    static HERE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    HERE.get_or_init(|| {
        // A Mac says neither in /proc nor in /sys what it is: one with a battery is a laptop.
        #[cfg(target_os = "macos")]
        {
            let battery = std::process::Command::new("pmset").args(["-g", "batt"]).output().map(|o| String::from_utf8_lossy(&o.stdout).contains("InternalBattery")).unwrap_or(false);
            return if battery { "laptop" } else { "mac" }.to_string();
        }
        #[cfg(not(target_os = "macos"))]
        {
        let model = std::fs::read_to_string("/proc/device-tree/model").or_else(|_| std::fs::read_to_string("/sys/class/dmi/id/product_name")).unwrap_or_default().replace('\0', "");
        let chassis = std::fs::read_to_string("/sys/class/dmi/id/chassis_type").unwrap_or_default();
        let battery = std::fs::read_dir("/sys/class/power_supply").map(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("BAT"))).unwrap_or(false);
        drawing_of(&model, chassis.trim(), battery).to_string()
        }
    })
}

/// The drawing a device asks for from what it says about itself (see the look-over in prep.rs).
pub fn drawing_of(model: &str, chassis: &str, battery: bool) -> &'static str {
    let m = model.to_lowercase();
    if m.contains("macbook") || battery || matches!(chassis, "8" | "9" | "10" | "11" | "14" | "30" | "31" | "32") {
        "laptop"
    } else if m.contains("mac studio") || m.contains("mac mini") || m.contains("mac pro") || m.contains("imac") {
        "mac"
    } else if m.is_empty() && chassis.is_empty() {
        ""
    } else {
        "desktop"
    }
}

impl Shape {
    /// From the role, the name, whether it is this computer, and what it said about itself.
    pub fn of(kind: Kind, name: &str, this: bool, drawing: &str) -> Shape {
        match kind {
            Kind::Spark => return Shape::Spark,
            Kind::Switch => return Shape::Switch,
            Kind::Storage => return Shape::Storage,
            _ => {}
        }
        let said = if this && drawing.is_empty() { here() } else { drawing };
        match said {
            "laptop" => return Shape::Laptop,
            "mac" => return Shape::Mac,
            "desktop" => return Shape::Desktop,
            _ => {}
        }
        let n = name.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
        if has(&["laptop", "notebook", "book", "xps", "thinkpad", "latitude", "zenbook", "surface", "framework", "elitebook", "probook", "ideapad", "yoga", "inspiron", "spectre", "envy", "pavilion"]) {
            Shape::Laptop
        } else if has(&["mac", "studio", "imac"]) {
            Shape::Mac
        } else if has(&["fritz", "router", "gateway", "speedport", "unifi", "openwrt", "repeater", "mesh"]) {
            Shape::Router
        } else if has(&["iphone", "ipad", "android", "pixel", "galaxy", "phone", "tablet", "oneplus", "xiaomi"]) {
            Shape::Phone
        } else if has(&["printer", "brother", "epson", "canon", "laserjet", "officejet", "kyocera"]) {
            Shape::Printer
        } else if kind == Kind::Computer {
            Shape::Desktop
        } else {
            Shape::Thing
        }
    }
}

impl From<Kind> for Shape {
    fn from(k: Kind) -> Shape {
        Shape::of(k, "", false, "")
    }
}

/// One device's drawing. `shown` (0..1) lets it come in; `lit` is its light.
pub struct Icon {
    pub kind: Shape,
    pub pal: Palette,
    pub shown: f32,
    pub lit: bool,
    /// A thin line around the drawing while the pointer is on it (where the drawing can be clicked).
    pub outline: bool,
    /// Drawn against the left edge of its box, where the text under it starts, not in its middle.
    pub left: bool,
}

impl Icon {
    pub const W: f32 = 124.0;
    pub const H: f32 = 56.0;
}

/// A drawing kept between pictures, drawn anew only when what it shows changes (its key). The
/// devices are many small shapes (a Spark's foam alone is ~90 dots): drawn twenty times a second
/// they cost more than everything else on the page together.
/// Canvas text. On the software renderer (tiny-skia, used when there is no GPU) iced 0.13 keeps
/// canvas text with an endless box; whenever such a text is added, removed or moved in the list
/// (a page opens, a label changes) that box turns into a NaN damage rectangle and Rust's sort in
/// iced's damage grouping panics. There the same glyphs are filled as outlines instead, which
/// leaves no text in iced's damage list; the GPU renderer keeps drawing text as before.
pub fn write(f: &mut Frame, soft: bool, text: canvas::Text) {
    if soft {
        text.draw_with(|path, colour| f.fill(&path, colour));
    } else {
        f.fill_text(text);
    }
}

/// Whether the picture is drawn by the software renderer (see `write`, `frame`, `rule`).
pub fn soft(renderer: &Renderer) -> bool {
    matches!(renderer, Renderer::Secondary(_))
}

/// A frame for a canvas at `bounds`. The software renderer of iced 0.13 leaves a drawing's clip
/// at the window's top left instead of moving it with the canvas, and its "wholly inside?" test
/// compares floats, so parts of a canvas lying outside a canvas-sized box at the window's corner
/// were cut away at random. There the frame reaches from the window's corner to the canvas' far
/// corner, so that misplaced clip covers the whole canvas. The GPU renderer gets the canvas' size.
pub fn frame(renderer: &Renderer, bounds: Rectangle) -> Frame {
    if soft(renderer) {
        Frame::new(renderer, Size::new(bounds.x.max(0.0) + bounds.width, bounds.y.max(0.0) + bounds.height))
    } else {
        Frame::new(renderer, bounds.size())
    }
}

/// A straight line from `a` to `b`. The software renderer skips any stroke whose path has no
/// area (a level or upright line), so there it is filled as the same band a stroke would cover.
pub fn rule(f: &mut Frame, soft: bool, a: Point, b: Point, colour: Color, width: f32) {
    if !soft {
        f.stroke(&Path::line(a, b), Stroke::default().with_color(colour).with_width(width));
        return;
    }
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len = (dx * dx + dy * dy).sqrt();
    if len <= 0.0 {
        return;
    }
    let (nx, ny) = (-dy / len * width / 2.0, dx / len * width / 2.0);
    f.fill(
        &Path::new(|p| {
            p.move_to(Point::new(a.x + nx, a.y + ny));
            p.line_to(Point::new(b.x + nx, b.y + ny));
            p.line_to(Point::new(b.x - nx, b.y - ny));
            p.line_to(Point::new(a.x - nx, a.y - ny));
            p.close();
        }),
        colour,
    );
}

#[derive(Default)]
pub struct Kept {
    cache: canvas::Cache,
    key: std::cell::RefCell<Vec<u32>>,
}

impl Kept {
    pub fn draw(&self, renderer: &Renderer, bounds: Rectangle, key: Vec<u32>, draw: impl FnOnce(&mut Frame)) -> Geometry {
        // The software renderer (tiny-skia, used when there is no GPU) is drawn live as before:
        // iced 0.13 gives canvas text NaN damage there, and with the few damage regions a kept
        // drawing leaves, Rust's sort notices the NaN order and panics.
        if matches!(renderer, Renderer::Secondary(_)) {
            let mut f = frame(renderer, bounds);
            draw(&mut f);
            return f.into_geometry();
        }
        if *self.key.borrow() != key {
            self.cache.clear();
            *self.key.borrow_mut() = key;
        }
        self.cache.draw(renderer, bounds.size(), draw)
    }
}

/// Kept drawings, one per device of a larger drawing.
#[derive(Default)]
pub struct Shelf(std::cell::RefCell<Vec<Kept>>);

impl Shelf {
    pub fn draw(&self, i: usize, renderer: &Renderer, bounds: Rectangle, key: Vec<u32>, draw: impl FnOnce(&mut Frame)) -> Geometry {
        let mut kept = self.0.borrow_mut();
        while kept.len() <= i {
            kept.push(Kept::default());
        }
        kept[i].draw(renderer, bounds, key, draw)
    }
}

/// Everything a device's drawing depends on (see `draw_in`), as a key for `Kept`.
pub fn key(kind: Shape, at: Rectangle, p: Palette, shown: f32, lit: bool, hot: bool) -> Vec<u32> {
    let mut k = vec![kind as u32, at.x.to_bits(), at.y.to_bits(), at.width.to_bits(), at.height.to_bits(), shown.clamp(0.0, 1.0).to_bits(), lit as u32, hot as u32];
    k.extend([p.ink1, p.ink3, p.faint, p.text].map(|c| u32::from_be_bytes([0, c[0], c[1], c[2]])));
    k
}

/// Draws one device into a part of a larger drawing. `hot`: the pointer is on it; its own
/// outline lights up, exactly along the drawing (as the switch's panel does).
pub fn draw_in(f: &mut Frame, kind: Shape, at: Rectangle, p: Palette, shown: f32, lit: bool, hot: bool) {
    let a = shown.clamp(0.0, 1.0);
    let look = Look { body: rgb(p.ink1, 0.85 * a), edge: rgb(if hot { p.ink3 } else { p.faint }, a), detail: rgb(p.text, a), state: if lit { rgb(p.ink3, a) } else { rgb(p.faint, a) } };
    f.with_save(|f| {
        f.translate(iced::Vector::new(at.x, at.y));
        shape(f, kind, at.size(), &look, false);
    });
}

fn shape(f: &mut Frame, kind: Shape, size: Size, look: &Look, left: bool) {
    let k = (size.height - 6.0) / 25.0 * 0.82;
    let (spark_k, storage_k) = ((size.width - 16.0) / 65.0, (size.height - 2.0) / 40.0);
    // How far each drawing reaches left of its middle (as the drawings below are built).
    let half = match kind {
        Shape::Spark => 29.0 * spark_k + 2.0,
        Shape::Storage => 21.0 * storage_k,
        Shape::Switch => size.width / 2.0 - 8.0,
        Shape::Mac | Shape::Laptop => 26.0 * k,
        Shape::Desktop | Shape::Router => 20.0 * k,
        Shape::Printer => 18.0 * k,
        Shape::Thing => 11.0 * k,
        Shape::Phone => 7.0 * k,
    };
    let c = Point::new(if left { half + 1.0 } else { size.width / 2.0 }, size.height / 2.0);
    let x0 = c.x - (size.width / 2.0 - 8.0);
    match kind {
        Shape::Spark => spark(f, Point::new(c.x - 2.0, c.y + 3.0), spark_k, look),
        Shape::Storage => storage(f, c, storage_k, look),
        Shape::Switch => switch(f, Rectangle::new(Point::new(x0, c.y - 7.0), Size::new(size.width - 16.0, 14.0)), look),
        Shape::Mac => computer(f, c, k, look),
        Shape::Laptop => laptop(f, c, k, look),
        Shape::Desktop => desktop(f, c, k, look),
        Shape::Router => router(f, c, k, look),
        Shape::Phone => phone(f, c, k, look),
        Shape::Printer => printer(f, c, k, look),
        Shape::Thing => thing(f, c, k, look),
    }
}

/// A laptop, open, seen a little from above: the screen with its thin bezel, the base as a
/// flat wedge with the keys and the trackpad.
fn laptop(f: &mut Frame, c: Point, k: f32, look: &Look) {
    let (w, h) = (40.0 * k, 24.0 * k);
    let (x0, y0) = (c.x - w / 2.0, c.y - h / 2.0 - 3.0 * k);
    let lid = rect_path(x0, y0, w, h, 2.5 * k);
    f.fill(&lid, look.body);
    f.stroke(&lid, Stroke::default().with_color(look.edge).with_width(1.0));
    f.fill(&rect_path(x0 + 2.5 * k, y0 + 2.5 * k, w - 5.0 * k, h - 5.0 * k, 1.0 * k), mix(look.body, look.detail, 0.08));
    f.fill(&Path::circle(Point::new(c.x, y0 + 1.3 * k), 0.45 * k), fade(look.detail, 0.5));
    let base_y = y0 + h;
    let base = Path::new(|b| {
        b.move_to(Point::new(x0 - 2.0 * k, base_y));
        b.line_to(Point::new(x0 + w + 2.0 * k, base_y));
        b.line_to(Point::new(x0 + w + 6.0 * k, base_y + 5.0 * k));
        b.line_to(Point::new(x0 - 6.0 * k, base_y + 5.0 * k));
        b.close();
    });
    f.fill(&base, mix(look.body, look.edge, 0.5));
    f.stroke(&base, Stroke::default().with_color(look.edge).with_width(1.0));
    for row in 0..2 {
        let y = base_y + (1.2 + row as f32 * 1.4) * k;
        for i in 0..14 {
            let x = x0 + 1.0 * k + i as f32 * (w - 2.0 * k) / 14.0 - row as f32 * 1.0 * k;
            f.fill(&rect_path(x, y, 2.0 * k, 0.8 * k, 0.2 * k), fade(look.detail, 0.35));
        }
    }
    f.fill(&rect_path(c.x - 5.0 * k, base_y + 3.6 * k, 10.0 * k, 1.0 * k, 0.4 * k), fade(look.detail, 0.3));
    f.fill(&Path::circle(Point::new(x0 + w - 3.0 * k, base_y + 1.0 * k), 0.6 * k), look.state);
}

/// A desktop computer: a monitor on its stand.
fn desktop(f: &mut Frame, c: Point, k: f32, look: &Look) {
    let (w, h) = (40.0 * k, 24.0 * k);
    let (x0, y0) = (c.x - w / 2.0, c.y - h / 2.0 - 4.0 * k);
    let screen = rect_path(x0, y0, w, h, 2.0 * k);
    f.fill(&screen, look.body);
    f.stroke(&screen, Stroke::default().with_color(look.edge).with_width(1.0));
    f.fill(&rect_path(x0 + 2.0 * k, y0 + 2.0 * k, w - 4.0 * k, h - 5.0 * k, 1.0 * k), mix(look.body, look.detail, 0.08));
    f.fill(&rect_path(c.x - 2.0 * k, y0 + h, 4.0 * k, 5.0 * k, 0.5 * k), mix(look.body, look.edge, 0.6));
    f.fill(&rect_path(c.x - 9.0 * k, y0 + h + 5.0 * k, 18.0 * k, 1.8 * k, 0.9 * k), mix(look.body, look.edge, 0.6));
    f.fill(&Path::circle(Point::new(x0 + w - 3.0 * k, y0 + h - 1.5 * k), 0.6 * k), look.state);
}

/// A router: a flat box with its lights and two aerials.
fn router(f: &mut Frame, c: Point, k: f32, look: &Look) {
    let (w, h) = (40.0 * k, 9.0 * k);
    let (x0, y0) = (c.x - w / 2.0, c.y - h / 2.0 + 4.0 * k);
    for x in [x0 + 6.0 * k, x0 + w - 6.0 * k] {
        f.stroke(&Path::line(Point::new(x, y0), Point::new(x + if x < c.x { -3.0 } else { 3.0 } * k, y0 - 13.0 * k)), Stroke::default().with_color(look.edge).with_width(1.6 * k.max(0.8)));
    }
    let body = rect_path(x0, y0, w, h, 2.5 * k);
    f.fill(&body, look.body);
    f.stroke(&body, Stroke::default().with_color(look.edge).with_width(1.0));
    for i in 0..5 {
        f.fill(&Path::circle(Point::new(x0 + 9.0 * k + i as f32 * 4.5 * k, y0 + h / 2.0), 0.8 * k), if i == 0 { look.state } else { fade(look.detail, 0.45) });
    }
}

/// A phone or tablet, upright.
fn phone(f: &mut Frame, c: Point, k: f32, look: &Look) {
    let (w, h) = (14.0 * k, 26.0 * k);
    let (x0, y0) = (c.x - w / 2.0, c.y - h / 2.0);
    let body = rect_path(x0, y0, w, h, 3.0 * k);
    f.fill(&body, look.body);
    f.stroke(&body, Stroke::default().with_color(look.edge).with_width(1.0));
    f.fill(&rect_path(x0 + 1.5 * k, y0 + 3.0 * k, w - 3.0 * k, h - 6.0 * k, 1.0 * k), mix(look.body, look.detail, 0.08));
    f.fill(&rect_path(c.x - 2.0 * k, y0 + 1.2 * k, 4.0 * k, 0.8 * k, 0.4 * k), fade(look.detail, 0.4));
    f.fill(&Path::circle(Point::new(c.x, y0 + h - 1.6 * k), 0.6 * k), look.state);
}

/// A printer: its body, the paper tray on top and the sheet coming out.
fn printer(f: &mut Frame, c: Point, k: f32, look: &Look) {
    let (w, h) = (36.0 * k, 14.0 * k);
    let (x0, y0) = (c.x - w / 2.0, c.y - h / 2.0 + 2.0 * k);
    f.fill(&rect_path(x0 + 7.0 * k, y0 - 7.0 * k, w - 14.0 * k, 8.0 * k, 1.0 * k), mix(look.body, look.detail, 0.15));
    let body = rect_path(x0, y0, w, h, 2.5 * k);
    f.fill(&body, look.body);
    f.stroke(&body, Stroke::default().with_color(look.edge).with_width(1.0));
    f.fill(&rect_path(x0 + 6.0 * k, y0 + h - 4.0 * k, w - 12.0 * k, 1.2 * k, 0.5 * k), fade(look.detail, 0.45));
    f.fill(&Path::circle(Point::new(x0 + w - 4.0 * k, y0 + 3.0 * k), 0.7 * k), look.state);
}

/// Something on the network the app does not know: a small box with a light.
fn thing(f: &mut Frame, c: Point, k: f32, look: &Look) {
    let (w, h) = (22.0 * k, 16.0 * k);
    let body = rect_path(c.x - w / 2.0, c.y - h / 2.0, w, h, 3.0 * k);
    f.fill(&body, look.body);
    f.stroke(&body, Stroke::default().with_color(look.edge).with_width(1.0));
    f.fill(&Path::circle(Point::new(c.x + w / 2.0 - 4.0 * k, c.y + h / 2.0 - 4.0 * k), 0.8 * k), look.state);
}

impl<M> canvas::Program<M> for Icon {
    type State = Kept;

    fn draw(&self, kept: &Kept, renderer: &Renderer, _theme: &Theme, bounds: Rectangle, cursor: mouse::Cursor) -> Vec<Geometry> {
        let a = self.shown.clamp(0.0, 1.0);
        let p = self.pal;
        // Pointed at: the drawing's own outline lights up, exactly along it.
        let hot = self.outline && cursor.is_over(bounds);
        let size = bounds.size();
        vec![kept.draw(renderer, bounds, key(self.kind, Rectangle::with_size(size), p, a, self.lit, hot), |f| {
            let look = Look { body: rgb(p.ink1, 0.85 * a), edge: rgb(if hot { p.ink3 } else { p.faint }, a), detail: rgb(p.text, a), state: if self.lit { rgb(p.ink3, a) } else { rgb(p.faint, a) } };
            shape(f, self.kind, size, &look, self.left);
        })]
    }
}

/// A DGX Spark from the front, with a hint of its square top: the metal-foam face between two
/// upright slots; the left slot carries the status light.
fn spark(f: &mut Frame, c: Point, k: f32, look: &Look) {
    let (w, h, d) = (58.0 * k, 21.0 * k, 7.0 * k);
    let (x0, y0) = (c.x - w / 2.0, c.y - h / 2.0);
    let top = Path::new(|b| {
        b.move_to(Point::new(x0 + 2.0 * k, y0));
        b.line_to(Point::new(x0 + d + 2.0 * k, y0 - d));
        b.line_to(Point::new(x0 + w + d - 2.0 * k, y0 - d));
        b.line_to(Point::new(x0 + w - 2.0 * k, y0));
        b.close();
    });
    f.fill(&top, mix(look.body, look.detail, 0.06));
    f.stroke(&top, Stroke::default().with_color(look.edge).with_width(1.0));
    let side = Path::new(|b| {
        b.move_to(Point::new(x0 + w - 1.0, y0 + 1.0));
        b.line_to(Point::new(x0 + w + d - 2.0 * k, y0 - d));
        b.line_to(Point::new(x0 + w + d - 2.0 * k, y0 + h - d - 2.0 * k));
        b.line_to(Point::new(x0 + w - 1.0, y0 + h - 1.0));
        b.close();
    });
    f.fill(&side, mix(look.body, look.edge, 0.5));
    let front = rect_path(x0, y0, w, h, 2.5 * k);
    f.fill(&front, look.body);
    f.stroke(&front, Stroke::default().with_color(look.edge).with_width(1.0));
    // The foam: a dense, irregular speckle between the slots.
    let (fx0, fx1) = (x0 + 9.0 * k, x0 + w - 9.0 * k);
    let cols = ((fx1 - fx0) / (2.6 * k)) as u32;
    let rows = ((h - 5.0 * k) / (2.6 * k)) as u32;
    for r in 0..rows {
        for col in 0..cols {
            let i = r * 97 + col;
            let q = Point::new(fx0 + col as f32 * 2.6 * k + noise(i) * 1.3 * k, y0 + 3.0 * k + r as f32 * 2.6 * k + noise(i + 7777) * 1.3 * k);
            f.fill(&Path::circle(q, (0.45 + noise(i + 333) * 0.45) * k), fade(look.detail, 0.42));
        }
    }
    for (x, lit) in [(x0 + 3.5 * k, true), (x0 + w - 6.5 * k, false)] {
        f.fill(&rect_path(x, c.y - 6.5 * k, 3.0 * k, 13.0 * k, 1.5 * k), mix(look.body, look.edge, 0.7));
        if lit {
            f.fill(&rect_path(x + 0.8 * k, c.y - 4.5 * k, 1.4 * k, 9.0 * k, 0.7 * k), look.state);
        }
    }
}

/// A low desktop computer from the front (drawn after a Mac Studio): a rounded box, two ports
/// and a card slot at the lower left, the light at the right, the perforated base.
fn computer(f: &mut Frame, c: Point, k: f32, look: &Look) {
    let (w, h) = (52.0 * k, 25.0 * k);
    let (x0, y0) = (c.x - w / 2.0, c.y - h / 2.0);
    let body = rect_path(x0, y0, w, h, 6.0 * k);
    f.fill(&body, look.body);
    f.stroke(&body, Stroke::default().with_color(look.edge).with_width(1.0));
    f.fill(&rect_path(x0 + 3.0 * k, y0 + h - 2.5 * k, w - 6.0 * k, 3.5 * k, 1.5 * k), mix(look.body, look.edge, 0.8));
    for i in 0..((w - 10.0 * k) / (1.8 * k)) as u32 {
        f.fill(&Path::circle(Point::new(x0 + 5.0 * k + i as f32 * 1.8 * k, y0 + h - 0.9 * k), 0.4 * k), fade(look.detail, 0.35));
    }
    let port_y = y0 + h - 9.0 * k;
    for dx in [7.0, 10.5] {
        f.fill(&rect_path(x0 + dx * k, port_y, 1.3 * k, 4.2 * k, 0.6 * k), fade(look.detail, 0.75));
    }
    f.fill(&rect_path(x0 + 14.5 * k, port_y + 1.4 * k, 8.0 * k, 1.3 * k, 0.6 * k), fade(look.detail, 0.75));
    f.fill(&Path::circle(Point::new(x0 + w - 7.0 * k, port_y + 2.0 * k), 1.0 * k), look.state);
}

/// A storage box from the front (drawn after a four-bay UGREEN): four drive bays side by side
/// over the control strip with its power button, lights and card slot.
fn storage(f: &mut Frame, c: Point, k: f32, look: &Look) {
    let (w, h) = (42.0 * k, 40.0 * k);
    let (x0, y0) = (c.x - w / 2.0, c.y - h / 2.0);
    let body = rect_path(x0, y0, w, h, 3.5 * k);
    f.fill(&body, mix(look.body, look.edge, 0.25));
    f.stroke(&body, Stroke::default().with_color(look.edge).with_width(1.0));
    let bay_w = (w - 7.0 * k) / 4.0;
    for i in 0..4 {
        let x = x0 + 2.5 * k + i as f32 * (bay_w + 0.67 * k);
        f.fill(&rect_path(x, y0 + 2.5 * k, bay_w, 25.0 * k, 1.5 * k), mix(look.body, look.edge, 0.55));
        f.fill(&rect_path(x + 1.6 * k, y0 + 4.5 * k, bay_w - 3.2 * k, 3.0 * k, 1.0 * k), fade(look.detail, 0.30));
    }
    let strip_y = y0 + 30.5 * k;
    f.fill(&rect_path(x0 + 3.0 * k, strip_y + 1.0 * k, 5.0 * k, 3.0 * k, 1.0 * k), fade(look.detail, 0.45));
    for i in 0..5 {
        f.fill(&Path::circle(Point::new(x0 + 12.0 * k + i as f32 * 3.0 * k, strip_y + 2.5 * k), 0.8 * k), if i == 0 { look.state } else { fade(look.detail, 0.25) });
    }
    f.fill(&rect_path(x0 + 29.0 * k, strip_y + 1.8 * k, 7.0 * k, 1.2 * k, 0.6 * k), fade(look.detail, 0.6));
}

/// A rack switch's front panel (drawn after a CRS312): rack ears, a row of jacks with their
/// link lights, four cages, status lights.
fn switch(f: &mut Frame, r: Rectangle, look: &Look) {
    for x in [r.x - r.height * 0.45, r.x + r.width] {
        let ear = rect_path(x, r.y + r.height * 0.05, r.height * 0.45, r.height * 0.9, 2.0);
        f.fill(&ear, look.body);
        f.stroke(&ear, Stroke::default().with_color(look.edge).with_width(1.0));
    }
    let panel = rect_path(r.x, r.y, r.width, r.height, 3.0);
    f.fill(&panel, look.body);
    f.stroke(&panel, Stroke::default().with_color(look.edge).with_width(1.0));
    let (pw, ph) = (r.width * 0.036, r.height * 0.42);
    let py = r.y + r.height * 0.45;
    for i in 0..12 {
        let x = r.x + r.width * (0.06 + i as f32 * 0.047);
        f.fill(&rect_path(x - pw / 2.0, py, pw, ph, 1.0), mix(look.body, look.detail, 0.22));
        f.fill(&rect_path(x - pw * 0.3, py - r.height * 0.13, pw * 0.6, r.height * 0.07, 0.5), if i % 3 == 0 { look.state } else { fade(look.detail, 0.14) });
    }
    for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let (x, y) = (r.x + r.width * (0.655 + dx * 0.042), r.y + r.height * (0.16 + dy * 0.38));
        f.stroke(&rect_path(x, y, r.width * 0.036, r.height * 0.30, 1.0), Stroke::default().with_color(fade(look.detail, 0.35)).with_width(1.0));
    }
    for i in 0..4 {
        f.fill(&Path::circle(Point::new(r.x + r.width * 0.83, r.y + r.height * (0.2 + i as f32 * 0.19)), 1.1), if i < 2 { look.state } else { fade(look.detail, 0.15) });
    }
}

/// The ring that goes round while the network is searched. A bright head with a fading tail on
/// a faint circle; each device found sends one ripple outwards; when the search ends the ring
/// closes and rests.
pub struct Ring {
    pub pal: Palette,
    pub time: f32,
    /// How far the search is, 0..1.
    pub share: f32,
    pub finished: bool,
    /// Seconds since the last device was found.
    pub since_found: f32,
}

impl<M> canvas::Program<M> for Ring {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut f = frame(renderer, bounds);
        let c = Point::new(bounds.width / 2.0, bounds.height / 2.0);
        let r = bounds.width.min(bounds.height) / 2.0 - 9.0;
        let p = self.pal;
        let arc = |from: f32, to: f32| {
            Path::new(|b| {
                let n = (((to - from).abs() / 0.12).ceil() as usize).max(1);
                for i in 0..=n {
                    let a = from + (to - from) * i as f32 / n as f32;
                    let q = Point::new(c.x + r * a.cos(), c.y + r * a.sin());
                    if i == 0 { b.move_to(q) } else { b.line_to(q) }
                }
            })
        };
        // The circle itself, and how much of the network is done, drawn from the top.
        f.stroke(&Path::circle(c, r), Stroke::default().with_color(rgb(p.ink1, 1.0)).with_width(1.0));
        let top = -TAU / 4.0;
        if self.share > 0.0 {
            f.stroke(&arc(top, top + TAU * self.share.min(1.0)), Stroke::default().with_color(rgb(p.faint, 1.0)).with_width(1.0));
        }
        // A ripple for a device just found.
        if self.since_found < 0.9 {
            let k = self.since_found / 0.9;
            f.stroke(&Path::circle(c, r + 8.0 * k), Stroke::default().with_color(rgb(p.ink3, 0.6 * (1.0 - k))).with_width(1.0));
        }
        if self.finished {
            f.stroke(&Path::circle(c, r), Stroke::default().with_color(rgb(p.ink3, 0.7)).with_width(1.2));
            f.fill(&Path::circle(c, 2.0), rgb(p.ink3, 0.9));
            return vec![f.into_geometry()];
        }
        // The head going round, its tail fading behind it; a second, slower one inside.
        let head = top + self.time * 2.6;
        for i in 0..14 {
            let (a0, a1) = (head - 0.11 * (i + 1) as f32, head - 0.11 * i as f32);
            f.stroke(&arc(a0, a1), Stroke::default().with_color(rgb(p.ink3, 0.9 * (1.0 - i as f32 / 14.0).powi(2))).with_width(1.6));
        }
        f.fill(&Path::circle(Point::new(c.x + r * head.cos(), c.y + r * head.sin()), 2.3), rgb(p.text, 1.0));
        let inner = top - self.time * 1.1;
        f.fill(&Path::circle(Point::new(c.x + r * 0.55 * inner.cos(), c.y + r * 0.55 * inner.sin()), 1.4), rgb(p.muted, 0.9));
        f.stroke(&Path::circle(c, r * 0.55), Stroke::default().with_color(rgb(p.ink1, 0.7)).with_width(1.0));
        vec![f.into_geometry()]
    }
}

/// The cables between the Sparks, drawn as arcs over the row of devices: each from one
/// device's middle to another's, higher the farther apart they stand.
pub struct Cables {
    pub pal: Palette,
    /// The middle of each device in the row, from the left.
    pub centres: Vec<f32>,
    pub links: Vec<(usize, usize)>,
    pub shown: f32,
    /// A model is being served: the cables are lit.
    pub lit: bool,
    /// The model is answering right now: only then something travels over them.
    pub active: bool,
    pub time: f32,
}

impl<M> canvas::Program<M> for Cables {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut f = frame(renderer, bounds);
        let base = bounds.height - 2.0;
        let widest = self.links.iter().map(|(a, b)| (self.centres[*a] - self.centres[*b]).abs()).fold(1.0, f32::max);
        for (n, (a, b)) in self.links.iter().enumerate() {
            let (Some(x0), Some(x1)) = (self.centres.get(*a), self.centres.get(*b)) else { continue };
            let rise = (base - 4.0) * (0.35 + 0.65 * (x1 - x0).abs() / widest);
            let at = |t: f32| Point::new(x0 + (x1 - x0) * t, base - rise * 4.0 * t * (1.0 - t));
            let path = Path::new(|p| {
                p.move_to(at(0.0));
                for i in 1..=28 {
                    p.line_to(at(i as f32 / 28.0));
                }
            });
            f.stroke(&path, Stroke::default().with_color(rgb(if self.lit { self.pal.ink2 } else { self.pal.ink1 }, self.shown)).with_width(1.2));
            for x in [*x0, *x1] {
                f.fill(&Path::circle(Point::new(x, base), 1.8), rgb(self.pal.faint, self.shown));
            }
            // What travels over a lit cable, there and back.
            if self.active {
                let t = ((self.time * 0.45 + n as f32 * 0.37) % 2.0 - 1.0).abs();
                f.fill(&Path::circle(at(t), 2.0), rgb(self.pal.ink3, self.shown));
            }
        }
        vec![f.into_geometry()]
    }
}
