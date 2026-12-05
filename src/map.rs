//! The rack as it is cabled, drawn: the devices in a row, each with its network cable going
//! down into its own jack on the switch, and the fast cables between the Sparks arching over
//! them. And the fast cables alone, as a ring. Both are drawings to look at and to click.

use crate::devices::{draw_in, frame, key, rule, soft, write, Shape, Shelf};
use crate::field::Palette;
use crate::look::{rgb, ALERT, MONO};
use crate::scan::Kind;
use iced::alignment::Horizontal;
use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke, Text};
use iced::{Point, Rectangle, Renderer, Size, Theme};

/// One device on the map.
#[derive(Clone, Debug)]
pub struct Unit {
    pub address: String,
    pub name: String,
    pub kind: Kind,
    /// What it is drawn as.
    pub shape: Shape,
    /// Its state in a word, and whether that is a good one.
    pub state: String,
    pub lit: bool,
    /// It does not answer on the network (off, or away): its state is said in red.
    pub off: bool,
    /// What it is doing right now, in two short lines (may be empty).
    pub lines: [String; 2],
    /// How many things wait to be updated on it.
    pub news: usize,
    /// Something is being done on it right now (installing, updating, restarting, loading a model).
    pub busy: bool,
    /// Its share of memory in use, 0..1, where known.
    pub memory: Option<f32>,
    /// The jack it is plugged into, as an index into `Map::jacks`.
    pub jack: Option<usize>,
}

/// One jack of the switch that has a cable in it.
#[derive(Clone, Debug)]
pub struct Jack {
    pub name: String,
    /// `10Gbps` as the switch says it.
    pub rate: String,
    /// Network cards on it that are not devices of the rack (the rest of the network).
    pub others: usize,
    /// Of those, DGX Sparks (by their network card): a Spark plugged in that is not in the rack yet.
    pub new_sparks: usize,
    /// Where it sits on the switch's front, as a share of its width (a switch whose front the
    /// app knows), and whether a cable with a link is in it.
    pub at: Option<f32>,
    pub linked: bool,
    /// On a known front: its height from the middle of the front (an upper or lower row), and
    /// whether it is an SFP+ cage rather than an RJ45 socket.
    pub dy: f32,
    pub cage: bool,
}

/// A CRS312-4C+8XG's front as MikroTik's photo shows it, by share of its width from the left
/// (the rack ears left out): ether1-4, ether5-8, the combo ports' RJ45 sockets 1T-4T, then their
/// SFP+ cages as a block of four (2F 4F above, 1F 3F below), the console above MGMT (ether9),
/// the reset button, USB and the LEDs, and the maker's words on the right.
pub const CRS312_RJ45: [(&str, f32); 13] = [
    ("ether1", 0.051),
    ("ether2", 0.086),
    ("ether3", 0.121),
    ("ether4", 0.156),
    ("ether5", 0.202),
    ("ether6", 0.237),
    ("ether7", 0.272),
    ("ether8", 0.307),
    ("combo1", 0.357),
    ("combo2", 0.392),
    ("combo3", 0.428),
    ("combo4", 0.463),
    ("ether9", 0.597),
];
/// The RJ45 row sits low on the front, as the sockets do under the printed pattern.
pub const ROW: f32 = 5.0;
/// Each combo port's SFP+ cage: its share and its height from the middle.
pub const CRS312_CAGES: [(&str, f32, f32); 4] = [("combo1", 0.515, 6.0), ("combo2", 0.515, -7.0), ("combo3", 0.550, 6.0), ("combo4", 0.550, -7.0)];
const CONSOLE: (f32, f32) = (0.597, -9.0);
const RESET: f32 = 0.627;
const USB: f32 = 0.647;
const LEDS: f32 = 0.667;
/// Where the name stands: the free right end, where the maker's words are.
const NAME_AT: f32 = 0.72;

pub struct Map<M> {
    pub pal: Palette,
    pub units: Vec<Unit>,
    /// The switch's name and its jacks in its own order; `None`: the rack has no switch the app can ask.
    pub switch: Option<(String, Vec<Jack>)>,
    /// Fast cables between units: unit and port (0 or 1) at each end.
    pub links: Vec<(usize, u8, usize, u8)>,
    pub serving: bool,
    /// The model is answering right now: only then something travels over the cables.
    pub active: bool,
    pub time: f32,
    pub shown: f32,
    pub click: fn(String) -> M,
    /// The switch's own address, to open it by a click on its panel.
    pub switch_address: Option<String>,
    /// How many things wait to be updated on the switch.
    pub switch_news: usize,
    /// The switch does not answer on the network.
    pub switch_off: bool,
}

/// How wide a line of the monospaced font is at a size (its letters are 0.6 of the size wide).
fn wide(s: &str, size: f32) -> f32 {
    s.chars().count() as f32 * size * 0.6
}

/// Words in the room there is: whole, else their last word (`MikroTik CRS312` → `CRS312`), else smaller.
fn fit(s: &str, room: f32, size: f32) -> (String, f32) {
    if wide(s, size) <= room {
        return (s.to_string(), size);
    }
    let last = s.rsplit(' ').next().unwrap_or(s);
    let size = if wide(last, size) <= room { size } else { (room / wide(last, 1.0)).clamp(7.0, size) };
    (last.to_string(), size)
}

const UNIT_W: f32 = 132.0;
const UNIT_H: f32 = 60.0;

struct Layout {
    units: Vec<Rectangle>,
    panel: Rectangle,
    jacks: Vec<Point>,
}

fn cubic(a: Point, b: Point, c: Point, d: Point, t: f32) -> Point {
    let u = 1.0 - t;
    Point::new(u * u * u * a.x + 3.0 * u * u * t * b.x + 3.0 * u * t * t * c.x + t * t * t * d.x, u * u * u * a.y + 3.0 * u * u * t * b.y + 3.0 * u * t * t * c.y + t * t * t * d.y)
}

impl<M> Map<M> {
    fn layout(&self, size: Size) -> Layout {
        let n = self.units.len().max(1) as f32;
        let slot = (size.width / n).min(UNIT_W + 60.0);
        let w = UNIT_W.min(slot - 14.0);
        let h = UNIT_H * w / UNIT_W;
        let left = (size.width - slot * n) / 2.0;
        let top = (size.height * 0.20).max(58.0);
        let units = (0..self.units.len()).map(|i| Rectangle::new(Point::new(left + slot * i as f32 + (slot - w) / 2.0, top), Size::new(w, h))).collect();
        let jacks_n = self.switch.as_ref().map_or(0, |s| s.1.len());
        let panel_w = (size.width * 0.62).clamp(360.0, 760.0).min(size.width - 20.0);
        let panel = Rectangle::new(Point::new((size.width - panel_w) / 2.0, size.height - 64.0), Size::new(panel_w, 40.0));
        let step = (panel_w - 150.0) / jacks_n.max(1) as f32;
        let jacks = self.switch.iter().flat_map(|s| s.1.iter()).enumerate().map(|(i, j)| Point::new(j.at.map_or(panel.x + 130.0 + step * (i as f32 + 0.5), |share| panel.x + panel_w * share), panel.y + 14.0)).collect();
        Layout { units, panel, jacks }
    }

    fn hit(&self, size: Size, at: Point) -> Option<String> {
        self.hit_area(size, at).map(|(a, _)| a)
    }

    /// The device under the pointer and the area it takes on the map (its drawing and its words).
    fn hit_area(&self, size: Size, at: Point) -> Option<(String, Rectangle)> {
        let l = self.layout(size);
        for (u, r) in self.units.iter().zip(&l.units) {
            let area = Rectangle::new(Point::new(r.x - 6.0, r.y - 6.0), Size::new(r.width + 12.0, r.height + 66.0));
            if area.contains(at) {
                return Some((u.address.clone(), area));
            }
        }
        (self.switch.is_some() && l.panel.contains(at)).then(|| self.switch_address.clone().map(|a| (a, l.panel))).flatten()
    }
}

impl<M> canvas::Program<M> for Map<M> {
    type State = Shelf;

    fn update(&self, _: &mut Shelf, event: canvas::Event, bounds: Rectangle, cursor: mouse::Cursor) -> (canvas::event::Status, Option<M>) {
        if let canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event {
            if let Some(ip) = cursor.position_in(bounds).and_then(|p| self.hit(bounds.size(), p)) {
                return (canvas::event::Status::Captured, Some((self.click)(ip)));
            }
        }
        (canvas::event::Status::Ignored, None)
    }

    fn mouse_interaction(&self, _: &Shelf, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        match cursor.position_in(bounds).and_then(|p| self.hit(bounds.size(), p)) {
            Some(_) => mouse::Interaction::Pointer,
            None => mouse::Interaction::default(),
        }
    }

    fn draw(&self, shelf: &Shelf, renderer: &Renderer, _theme: &Theme, bounds: Rectangle, cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut f = frame(renderer, bounds);
        // The devices' drawings are kept between pictures (see `Kept`); what is drawn before and
        // after each stays in its own frame, so everything lies on top of each other as before.
        let mut out = Vec::with_capacity(2 * self.units.len() + 1);
        let (p, a) = (self.pal, self.shown.clamp(0.0, 1.0));
        let l = self.layout(bounds.size());
        let over = cursor.position_in(bounds).and_then(|at| self.hit(bounds.size(), at));
        let sw = soft(renderer);
        let words = |f: &mut Frame, s: &str, at: Point, size: f32, colour: iced::Color| write(f, sw, Text { content: s.to_string(), position: at, color: colour, size: size.into(), font: MONO, horizontal_alignment: Horizontal::Center, ..Text::default() });

        // The fast cables between the Sparks, arching over the row: wider apart, higher.
        // Each cable leaves the socket it is really in: port 0 on the left of a Spark, port 1 on the right.
        let socket = |r: &Rectangle, port: u8| r.center_x() + if port == 0 { -r.width * 0.2 } else { r.width * 0.2 };
        let widest = self.links.iter().map(|(i, _, j, _)| (l.units[*i].center_x() - l.units[*j].center_x()).abs()).fold(1.0, f32::max);
        for (n, (i, pi, j, pj)) in self.links.iter().enumerate() {
            let (Some(ra), Some(rb)) = (l.units.get(*i), l.units.get(*j)) else { continue };
            let (x0, x1, base) = (socket(ra, *pi), socket(rb, *pj), ra.y - 4.0);
            let rise = (base - 10.0) * (0.4 + 0.6 * (x1 - x0).abs() / widest);
            let (a0, d0) = (Point::new(x0, base), Point::new(x1, base));
            let (b0, c0) = (Point::new(x0 + (x1 - x0) * 0.2, base - rise * 1.33), Point::new(x1 - (x1 - x0) * 0.2, base - rise * 1.33));
            f.stroke(&Path::new(|b| {
                b.move_to(a0);
                b.bezier_curve_to(b0, c0, d0);
            }), Stroke::default().with_color(rgb(if self.serving { p.ink2 } else { p.ink1 }, a)).with_width(if self.serving { 1.6 } else { 1.2 }));
            for at in [a0, d0] {
                f.fill(&Path::circle(at, 2.2), rgb(p.faint, a));
            }
            if self.active {
                for k in 0..2 {
                    let t = ((self.time * 0.42 + n as f32 * 0.37 + k as f32) % 2.0 - 1.0).abs();
                    f.fill(&Path::circle(cubic(a0, b0, c0, d0, t), 2.2), rgb(p.ink3, a));
                }
            }
        }

        // The switch: its front, a jack for every cable in it, the rate under each.
        if let Some((name, jacks)) = &self.switch {
            let r = l.panel;
            let hot = over.is_some() && over == self.switch_address;
            f.fill(&Path::rounded_rectangle(r.position(), r.size(), 5.0.into()), rgb(p.ink1, 0.55 * a));
            f.stroke(&Path::rounded_rectangle(r.position(), r.size(), 5.0.into()), Stroke::default().with_color(rgb(if hot { p.ink3 } else { p.faint }, a)).with_width(1.0));
            if self.switch_news > 0 {
                badge(&mut f, Point::new(r.x + r.width - 4.0, r.y + 2.0), self.switch_news, p, a, self.time);
            }
            let known_front = jacks.iter().any(|j| j.at.is_some());
            let (said, said_color) = if self.switch_off { ("switch · offline", ALERT) } else { ("switch", p.muted) };
            if known_front {
                // Its name on the free right end of the front, where the maker's mark is: in the room
                // that is left there, which a narrow window makes small.
                let x = r.x + r.width * NAME_AT;
                let room = r.x + r.width - 8.0 - x;
                let (name, name_size) = fit(name, room, 12.0);
                let (said, said_size) = fit(if self.switch_off && wide(said, 10.5) > room { "offline" } else { said }, room, 10.5);
                write(&mut f, sw, Text { content: name, position: Point::new(x, r.y + 7.0), color: rgb(p.text, a), size: name_size.into(), font: MONO, ..Text::default() });
                write(&mut f, sw, Text { content: said, position: Point::new(x, r.y + 22.0), color: rgb(said_color, a), size: said_size.into(), font: MONO, ..Text::default() });
            } else {
                write(&mut f, sw, Text { content: name.clone(), position: Point::new(r.x + 14.0, r.y + 7.0), color: rgb(p.text, a), size: 12.5.into(), font: MONO, ..Text::default() });
                write(&mut f, sw, Text { content: said.into(), position: Point::new(r.x + 14.0, r.y + 22.0), color: rgb(said_color, a), size: 11.0.into(), font: MONO, ..Text::default() });
            }
            // Under jacks close together (a narrow window) the rates get smaller, all alike, so that
            // neighbours do not run into each other.
            let labelled: Vec<(f32, f32)> = jacks.iter().zip(&l.jacks).filter(|(j, _)| j.linked).map(|(j, at)| (at.x, wide(&j.rate.replace("bps", ""), 1.0))).collect();
            let rate_size = labelled.windows(2).map(|w| ((w[1].0 - w[0].0).abs() - 3.0) / ((w[0].1 + w[1].1) / 2.0)).fold(9.5f32, f32::min).max(6.5);
            // On a known front: the sockets as small as their neighbours leave room for.
            let socket = (r.width * 0.035 - 3.0).clamp(7.0, 13.0);
            let mid = r.y + r.height / 2.0;
            if known_front {
                // What stands on the front besides the jacks: every combo port's other socket (the
                // RJ45 one, and the four SFP+ cages), the console, the reset button, USB, the LEDs.
                let faint = rgb(p.ink1, a);
                for (_, share) in CRS312_RJ45.iter().filter(|(n, _)| n.starts_with("combo")) {
                    let at = Point::new(r.x + r.width * share, mid + ROW);
                    f.stroke(&Path::rounded_rectangle(Point::new(at.x - socket / 2.0, at.y - socket * 0.46), Size::new(socket, socket * 0.92), 2.0.into()), Stroke::default().with_color(faint).with_width(1.0));
                }
                for (_, share, dy) in CRS312_CAGES {
                    let at = Point::new(r.x + r.width * share, mid + dy);
                    f.stroke(&Path::rectangle(Point::new(at.x - socket * 0.6, at.y - 4.0), Size::new(socket * 1.2, 8.0)), Stroke::default().with_color(faint).with_width(1.0));
                }
                let at = Point::new(r.x + r.width * CONSOLE.0, mid + CONSOLE.1);
                f.stroke(&Path::rounded_rectangle(Point::new(at.x - socket / 2.0, at.y - socket * 0.4), Size::new(socket, socket * 0.8), 2.0.into()), Stroke::default().with_color(faint).with_width(1.0));
                f.fill(&Path::circle(Point::new(r.x + r.width * RESET, mid + ROW), 1.6), rgb(p.ink1, a));
                f.stroke(&Path::rectangle(Point::new(r.x + r.width * USB - 2.5, mid + ROW - 5.0), Size::new(5.0, 10.0)), Stroke::default().with_color(rgb(p.ink1, a)).with_width(1.0));
                for i in 0..4 {
                    f.fill(&Path::circle(Point::new(r.x + r.width * LEDS, mid - 9.0 + i as f32 * 5.5), 1.2), rgb(if self.switch_off { p.ink1 } else if i == 0 { p.ink3 } else { p.ink1 }, a));
                }
            }
            for (k, (jack, at)) in jacks.iter().zip(&l.jacks).enumerate() {
                let used = self.units.iter().any(|u| u.jack == Some(k));
                let (w, h) = match (known_front, jack.cage) {
                    (true, true) => (socket * 1.2, 8.0),
                    (true, false) => (socket, socket * 0.92),
                    _ => (18.0, 14.0),
                };
                let at = Point::new(at.x, if known_front { mid + jack.dy } else { at.y });
                f.fill(&Path::rounded_rectangle(Point::new(at.x - w / 2.0, at.y - h / 2.0), Size::new(w, h), 2.0.into()), rgb(p.bg, a));
                f.stroke(&Path::rounded_rectangle(Point::new(at.x - w / 2.0, at.y - h / 2.0), Size::new(w, h), 2.0.into()), Stroke::default().with_color(rgb(if used { p.ink3 } else if jack.linked { p.muted } else { p.ink1 }, a)).with_width(1.0));
                if jack.linked {
                    f.fill(&Path::circle(Point::new(at.x + w / 2.0 - 3.0, at.y - h / 2.0 + 3.0), 1.3), rgb(p.ink3, a));
                    words(&mut f, &jack.rate.replace("bps", ""), Point::new(at.x, r.y + r.height + 3.0), rate_size, rgb(p.muted, a));
                }
                if !known_front {
                    words(&mut f, &jack.name, Point::new(at.x, r.y + r.height + 14.0), 10.0, rgb(p.faint, a));
                }
                // A Spark on the switch that is not part of the rack yet: said on its jack.
                if !used && jack.linked && jack.new_sparks > 0 {
                    let out = Point::new(at.x, r.y - 26.0);
                    rule(&mut f, sw, Point::new(at.x, at.y - h / 2.0), out, rgb(p.ink3, a), 1.2);
                    words(&mut f, if jack.new_sparks == 1 { "new Spark" } else { "new Sparks" }, Point::new(at.x, out.y - 14.0), 10.5, rgb(p.sel, a));
                } else if !used && jack.linked && jack.others > 0 {
                    // A jack that leads out of the rack: the rest of the network.
                    let out = Point::new(at.x, r.y - 26.0);
                    rule(&mut f, sw, Point::new(at.x, at.y - h / 2.0), out, rgb(p.ink1, a), 1.2);
                    words(&mut f, "network", Point::new(at.x, out.y - 14.0), 10.5, rgb(p.muted, a));
                }
            }
            if known_front {
                // The groups as printed on the front.
                for (label, share) in [("1–4", 0.103), ("5–8", 0.254), ("combo 1–4", 0.453), ("mgmt", 0.597)] {
                    words(&mut f, label, Point::new(r.x + r.width * share, r.y - 13.0), 9.5, rgb(p.faint, a));
                }
            }
        }

        // The devices, and each one's cable down into its jack.
        for (i, (u, r)) in self.units.iter().zip(&l.units).enumerate() {
            let hot = over.as_deref() == Some(u.address.as_str());
            let foot = Point::new(r.center_x(), r.y + r.height + 58.0);
            if let Some((_, jacks)) = &self.switch {
                // Into the top of its socket: on a known front, the row it is in.
                let to = u.jack.and_then(|j| Some((l.jacks.get(j)?, jacks.get(j)?))).map(|(at, jack)| Point::new(at.x, if jack.at.is_some() { l.panel.y + l.panel.height / 2.0 + jack.dy - if jack.cage { 4.0 } else { 6.0 } } else { at.y - 7.0 }));
                if let Some(to) = to {
                    let mid = foot.y + (to.y - foot.y) * 0.5;
                    let (b0, c0) = (Point::new(foot.x, mid), Point::new(to.x, mid));
                    f.stroke(&Path::new(|b| {
                        b.move_to(foot);
                        b.bezier_curve_to(b0, c0, to);
                    }), Stroke::default().with_color(rgb(if u.lit { p.ink2 } else { p.ink1 }, a)).with_width(1.4));
                    // The plug.
                    f.fill(&Path::rounded_rectangle(Point::new(to.x - 4.0, to.y - 5.0), Size::new(8.0, 6.0), 1.0.into()), rgb(if u.lit { p.ink3 } else { p.muted }, a));
                    if self.active && u.lit && u.kind == Kind::Spark {
                        let t = (self.time * 0.5 + foot.x * 0.01).fract();
                        f.fill(&Path::circle(cubic(foot, b0, c0, to, t), 1.8), rgb(p.ink3, a));
                    }
                }
            }
            // Something is going on here (updating, restarting, loading): a satellite circles the
            // device on a tilted orbit, behind the drawing first, then in front of it.
            let circling = u.busy.then(|| Orbit::around(*r, self.time + i as f32 * 1.7));
            if let Some(o) = &circling {
                o.draw(&mut f, false, p, a);
            }
            // Pointed at: its own outline lights up, as the switch's panel does.
            let lit = u.lit;
            if matches!(renderer, Renderer::Secondary(_)) {
                // Software renderer: one live frame, as before (see `Kept::draw`).
                draw_in(&mut f, u.shape, *r, p, a, lit, hot);
            } else {
                out.push(std::mem::replace(&mut f, Frame::new(renderer, bounds.size())).into_geometry());
                out.push(shelf.draw(i, renderer, bounds, key(u.shape, *r, p, a, lit, hot), |g| draw_in(g, u.shape, *r, p, a, lit, hot)));
            }
            if let Some(o) = &circling {
                o.draw(&mut f, true, p, a);
            }
            // How full its memory is, as a thin bar under the drawing.
            if let Some(m) = u.memory {
                let (bx, by, bw) = (r.x + 16.0, r.y + r.height + 3.0, r.width - 32.0);
                f.fill(&Path::rectangle(Point::new(bx, by), Size::new(bw, 2.0)), rgb(p.ink1, a));
                f.fill(&Path::rectangle(Point::new(bx, by), Size::new(bw * m.clamp(0.0, 1.0), 2.0)), rgb(p.ink3, a));
            }
            if u.news > 0 {
                badge(&mut f, Point::new(r.x + r.width - 2.0, r.y + 2.0), u.news, p, a, self.time);
            }
            let x = r.center_x();
            words(&mut f, &u.name, Point::new(x, r.y + r.height + 9.0), 13.0, rgb(if hot { p.sel } else { p.text }, a));
            words(&mut f, &u.state, Point::new(x, r.y + r.height + 26.0), 11.5, rgb(if u.busy { p.sel } else if u.off { ALERT } else if u.lit { p.ink3 } else { p.muted }, a));
            // Its readings in the room it has: many devices side by side leave less, then they take
            // two short lines instead of running into the neighbour's.
            let room = l.units.iter().map(|o| (o.center_x() - x).abs()).filter(|d| *d > 1.0).fold(f32::MAX, f32::min).min(r.width + 60.0) - 8.0;
            let wide = u.lines[0].chars().count() as f32 * 10.5 * 0.6;
            match u.lines[0].split_once(" · ") {
                Some((first, rest)) if wide > room => {
                    words(&mut f, first, Point::new(x, r.y + r.height + 41.0), 10.5, rgb(p.muted, a));
                    words(&mut f, rest, Point::new(x, r.y + r.height + 54.0), 10.5, rgb(p.muted, a));
                }
                _ => words(&mut f, &u.lines[0], Point::new(x, r.y + r.height + 41.0), 10.5, rgb(p.muted, a)),
            }
        }
        out.push(f.into_geometry());
        out
    }
}

/// A satellite on a tilted orbit round a device that is busy: Orbit's own mark, in motion.
struct Orbit {
    centre: Point,
    rx: f32,
    ry: f32,
    tilt: f32,
    /// Where the satellite is on its way round, in radians.
    at: f32,
}

impl Orbit {
    fn around(r: Rectangle, time: f32) -> Self {
        Orbit { centre: Point::new(r.center_x(), r.center_y()), rx: r.width * 0.5 + 16.0, ry: r.height * 0.5 + 6.0, tilt: -0.16, at: time * 1.5 }
    }

    fn point(&self, t: f32) -> Point {
        let (x, y) = (self.rx * t.cos(), self.ry * t.sin());
        let (s, c) = self.tilt.sin_cos();
        Point::new(self.centre.x + x * c - y * s, self.centre.y + x * s + y * c)
    }

    /// The half behind the device (`front` false: drawn before it) or in front of it.
    fn draw(&self, f: &mut Frame, front: bool, p: Palette, a: f32) {
        use std::f32::consts::PI;
        let from = if front { 0.0 } else { PI };
        let ring = Path::new(|b| {
            for k in 0..=48 {
                let at = self.point(from + PI * k as f32 / 48.0);
                if k == 0 { b.move_to(at) } else { b.line_to(at) }
            }
        });
        f.stroke(&ring, Stroke::default().with_color(rgb(p.ink2, a * if front { 0.9 } else { 0.45 })).with_width(1.0));
        // The satellite and its fading trail, each dot on the side of the device it is on.
        for k in 0..9 {
            let t = self.at - k as f32 * 0.09;
            if (t.sin() >= 0.0) != front {
                continue;
            }
            let fade = 1.0 - k as f32 / 9.0;
            let size = if k == 0 { 3.0 } else { 1.6 * fade + 0.4 };
            f.fill(&Path::circle(self.point(t), size), rgb(if k == 0 { p.sel } else { p.ink3 }, a * fade * if front { 1.0 } else { 0.55 }));
        }
    }
}

/// The mark of something new waiting: a small bright disc with an arrow up, breathing, with a
/// ring that widens and fades like a beacon.
fn badge(f: &mut Frame, at: Point, count: usize, p: Palette, a: f32, time: f32) {
    let beat = (time * 0.9).fract();
    f.stroke(&Path::circle(at, 8.0 + 9.0 * beat), Stroke::default().with_color(rgb(p.sel, a * 0.55 * (1.0 - beat))).with_width(1.2));
    f.fill(&Path::circle(at, 8.0), rgb(p.sel, a));
    let up = Path::new(|b| {
        b.move_to(Point::new(at.x, at.y - 4.5));
        b.line_to(Point::new(at.x + 4.0, at.y));
        b.line_to(Point::new(at.x + 1.3, at.y));
        b.line_to(Point::new(at.x + 1.3, at.y + 4.5));
        b.line_to(Point::new(at.x - 1.3, at.y + 4.5));
        b.line_to(Point::new(at.x - 1.3, at.y));
        b.line_to(Point::new(at.x - 4.0, at.y));
        b.close();
    });
    f.fill(&up, rgb(p.bg, a));
    let _ = count;
}

/// One fast cable between two Sparks.
#[derive(Clone, Debug)]
pub struct Cable {
    pub a: usize,
    pub b: usize,
    /// 0 or 1: which of the socket's two rails.
    pub rail: u8,
    /// `200G`, and whether both ends fit each other.
    pub speed: String,
    pub ok: bool,
}

/// The fast cables alone: the Sparks on a ring, every cable a line with what runs over it.
pub struct RingMap {
    pub pal: Palette,
    pub sparks: Vec<String>,
    pub cables: Vec<Cable>,
    pub serving: bool,
    /// The model is answering right now: only then something travels over the cables.
    pub active: bool,
    pub time: f32,
}

impl<M> canvas::Program<M> for RingMap {
    type State = Shelf;

    fn draw(&self, shelf: &Shelf, renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut f = frame(renderer, bounds);
        // The Sparks' drawings are kept between pictures (see `Kept`), each between the frames drawn before and after it.
        let mut out = Vec::with_capacity(2 * self.sparks.len() + 1);
        let p = self.pal;
        let n = self.sparks.len().max(1);
        let c = Point::new(bounds.width / 2.0, bounds.height / 2.0);
        let (rx, ry) = (bounds.width / 2.0 - 110.0, bounds.height / 2.0 - 52.0);
        // The first Spark at the top left, then clockwise.
        let place = |i: usize| {
            let t = -std::f32::consts::FRAC_PI_2 - std::f32::consts::PI / n as f32 + std::f32::consts::TAU * i as f32 / n as f32;
            Point::new(c.x + rx * t.cos(), c.y + ry * t.sin())
        };
        let sw = soft(renderer);
        let words = |f: &mut Frame, s: &str, at: Point, size: f32, colour: iced::Color| write(f, sw, Text { content: s.to_string(), position: at, color: colour, size: size.into(), font: MONO, horizontal_alignment: Horizontal::Center, ..Text::default() });
        for (k, cable) in self.cables.iter().enumerate() {
            let (pa, pb) = (place(cable.a), place(cable.b));
            // The two rails of one socket run side by side.
            let (dx, dy) = (pb.x - pa.x, pb.y - pa.y);
            let len = (dx * dx + dy * dy).sqrt().max(1.0);
            let off = if cable.rail == 0 { -4.0 } else { 4.0 };
            let (ox, oy) = (-dy / len * off, dx / len * off);
            let (a0, b0) = (Point::new(pa.x + ox, pa.y + oy), Point::new(pb.x + ox, pb.y + oy));
            let colour = if !cable.ok { rgb(p.sel, 0.9) } else if self.serving { rgb(p.ink3, 0.9) } else { rgb(p.ink2, 1.0) };
            rule(&mut f, sw, a0, b0, colour, if cable.ok { 1.6 } else { 1.2 });
            if self.active && cable.ok {
                let t = ((self.time * 0.5 + k as f32 * 0.29) % 2.0 - 1.0).abs();
                f.fill(&Path::circle(Point::new(a0.x + (b0.x - a0.x) * t, a0.y + (b0.y - a0.y) * t), 2.4), rgb(p.sel, 1.0));
            }
            if cable.rail == 0 {
                let mid = Point::new((pa.x + pb.x) / 2.0, (pa.y + pb.y) / 2.0);
                // The label sits beside the line, towards the outside of the ring.
                let out = Point::new(mid.x + (mid.x - c.x).signum() * if dx.abs() < dy.abs() { 46.0 } else { 0.0 }, mid.y + (mid.y - c.y).signum() * if dx.abs() >= dy.abs() { 16.0 } else { 0.0 } - 6.0);
                words(&mut f, &format!("{}{}", cable.speed, if cable.ok { "" } else { " · check" }), out, 11.5, rgb(if cable.ok { p.text } else { p.sel }, 1.0));
            }
        }
        for (i, name) in self.sparks.iter().enumerate() {
            let at = place(i);
            let r = Rectangle::new(Point::new(at.x - 50.0, at.y - 23.0), Size::new(100.0, 46.0));
            f.fill(&Path::rounded_rectangle(Point::new(r.x - 8.0, r.y - 6.0), Size::new(r.width + 16.0, r.height + 30.0), 6.0.into()), rgb(p.bg, 0.92));
            if matches!(renderer, Renderer::Secondary(_)) {
                draw_in(&mut f, Shape::Spark, r, p, 1.0, true, false);
            } else {
                out.push(std::mem::replace(&mut f, Frame::new(renderer, bounds.size())).into_geometry());
                out.push(shelf.draw(i, renderer, bounds, key(Shape::Spark, r, p, 1.0, true, false), |g| draw_in(g, Shape::Spark, r, p, 1.0, true, false)));
            }
            words(&mut f, name, Point::new(at.x, r.y + r.height + 3.0), 12.5, rgb(p.text, 1.0));
        }
        out.push(f.into_geometry());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_name_fits_its_room() {
        assert_eq!(fit("MikroTik CRS312", 200.0, 12.0), ("MikroTik CRS312".to_string(), 12.0));
        assert_eq!(fit("MikroTik CRS312", 60.0, 12.0), ("CRS312".to_string(), 12.0));
        let (s, z) = fit("MikroTik CRS312", 30.0, 12.0);
        assert!(s == "CRS312" && wide(&s, z) <= 30.0 + 0.01);
    }
}
