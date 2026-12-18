//! What opens when the pointer rests on the updates mark or a day of History: a small card that
//! unfolds smoothly beside it with the most important facts. And the mark in the upper right corner that says how many
//! updates wait, with a heartbeat.

use crate::field::Palette;
use crate::look::{rgb, MONO, SANS, SMALL};
use iced::mouse;
use iced::widget::canvas::{self, Geometry, Path, Stroke, Text};
use iced::widget::{column, container, row, text, Space};
use iced::{Alignment, Background, Border, Element, Length, Padding, Point, Rectangle, Renderer, Shadow, Size, Theme, Vector};
use std::time::Instant;

/// What the pointer rests on.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// The updates mark in the corner.
    Updates,
    /// The remote access button beside it.
    Remote,
    /// The saved prompts button, left of remote access.
    Saved,
    /// The live readout of the model that serves, in the upper left corner.
    Live,
    /// A day of the history grid, by its place among the grid's days.
    Day(usize),
}

#[derive(Clone, Debug)]
pub struct Hover {
    pub target: Target,
    /// Where it stands in the window.
    pub anchor: Rectangle,
    pub since: Instant,
}

/// How far a card has opened: quick at first, gently at the end (a quarter of a second).
pub fn opened(since: Instant) -> f32 {
    let t = (since.elapsed().as_secs_f32() / 0.24).clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// How far a card is still open while it closes (a tenth of a second and a half).
pub fn closing(since: Instant) -> f32 {
    1.0 - (since.elapsed().as_secs_f32() / 0.15).clamp(0.0, 1.0)
}

pub const CARD_W: f32 = 290.0;

/// What a card says: a title, a quieter line under it, rows of label and value, and a hint at the foot.
pub struct Card {
    pub title: String,
    pub under: String,
    pub rows: Vec<(String, String)>,
    pub foot: String,
}

impl Card {
    fn height(&self) -> f32 {
        40.0 + if self.under.is_empty() { 0.0 } else { 19.0 } + self.rows.len() as f32 * 21.0 + if self.foot.is_empty() { 0.0 } else { 30.0 }
    }
}

/// The card as a layer over the whole window, placed by its anchor: under it when there is room,
/// else above; it unfolds from its top edge while `t` runs 0..1, and slides in by a few points.
pub fn layer<'a, M: 'a>(card: Card, anchor: Rectangle, window: Size, t: f32, pal: Palette) -> Element<'a, M> {
    let full = card.height();
    let below = anchor.y + anchor.height + 8.0;
    let y = if below + full + 12.0 < window.height { below } else { (anchor.y - 8.0 - full).max(6.0) };
    let x = (anchor.center_x() - CARD_W / 2.0).clamp(10.0, (window.width - CARD_W - 10.0).max(10.0));
    let slide = (1.0 - t) * 8.0 * if y >= anchor.y { -1.0 } else { 1.0 };
    let a = t;
    let mut body = column![text(card.title).font(MONO).size(13.5).color(rgb(pal.text, a))].spacing(3);
    if !card.under.is_empty() {
        body = body.push(text(card.under).font(MONO).size(11.5).color(rgb(pal.ink3, a)));
    }
    body = body.push(Space::with_height(4));
    for (label, value) in card.rows {
        body = body.push(row![text(label).font(MONO).size(11.5).color(rgb(pal.muted, a)).width(96), text(value).font(MONO).size(11.5).color(rgb(pal.text, a))].spacing(8));
    }
    if !card.foot.is_empty() {
        body = body.push(Space::with_height(4)).push(text(card.foot).font(SANS).size(SMALL - 1.0).color(rgb(pal.faint, a)));
    }
    let boxed = container(body)
        .padding([10, 14])
        .width(CARD_W)
        .max_height(full * t + 2.0)
        .clip(true)
        .style(move |_| container::Style {
            background: Some(Background::Color(rgb(pal.bg, a))),
            border: Border { color: rgb(pal.sel, 0.55 * a), width: 1.0, radius: 8.0.into() },
            shadow: Shadow { color: rgb([0, 0, 0], 0.45 * a), offset: Vector::new(0.0, 6.0), blur_radius: 18.0 },
            ..container::Style::default()
        });
    container(boxed).padding(Padding { top: (y + slide).max(0.0), left: x, right: 0.0, bottom: 0.0 }).width(Length::Fill).height(Length::Fill).into()
}

/// The updates mark: a pill with a heartbeat line and the number of updates waiting. The line is
/// traced again with every beat (two quick beats, then a rest), and the pill glows with them.
pub struct Pulse {
    pub pal: Palette,
    pub count: usize,
    pub time: f32,
    /// The pointer is on it, or its list is open.
    pub hot: bool,
}

pub const PULSE_W: f32 = 74.0;
pub const PULSE_H: f32 = 30.0;

/// A heart's two beats in a period of 1.4 seconds, 0..1.
fn beat(time: f32) -> f32 {
    let t = time % 1.4;
    let bump = |c: f32, w: f32| (-((t - c) / w).powi(2)).exp();
    (bump(0.10, 0.05) + 0.7 * bump(0.32, 0.05)).min(1.0)
}

impl<M> canvas::Program<M> for Pulse {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut f = crate::devices::frame(renderer, bounds);
        let p = self.pal;
        let b = beat(self.time);
        let (w, h) = (bounds.width, bounds.height);
        let pill = |g: f32| Path::rounded_rectangle(Point::new(1.0 - g, 1.0 - g), Size::new(w - 2.0 + 2.0 * g, h - 2.0 + 2.0 * g), ((h - 2.0) / 2.0 + g).into());
        // The glow of a beat widens around the pill and fades.
        f.stroke(&pill(0.0), Stroke::default().with_color(rgb(p.sel, 0.25 + 0.5 * b)).with_width(1.0 + 1.5 * b));
        f.fill(&pill(0.0), rgb(p.ink1, if self.hot { 0.85 } else { 0.45 + 0.25 * b }));
        // The heartbeat line: flat, a small bump, the spike, a dip, flat again.
        let shape = [(0.0, 0.0), (0.22, 0.0), (0.3, -0.12), (0.38, 0.0), (0.46, 0.0), (0.53, -0.62), (0.6, 0.48), (0.66, 0.0), (0.76, -0.16), (0.86, 0.0), (1.0, 0.0)];
        let (x0, x1, mid, amp) = (11.0, 40.0, h / 2.0, h * 0.36);
        let at = |(u, v): (f32, f32)| Point::new(x0 + (x1 - x0) * u, mid + v * amp);
        f.stroke(&Path::new(|path| {
            path.move_to(at(shape[0]));
            for s in &shape[1..] {
                path.line_to(at(*s));
            }
        }), Stroke::default().with_color(rgb(p.ink3, 0.55)).with_width(1.4));
        // The trace runs along the line once per period, brightest at its head.
        let head = ((self.time % 1.4) / 0.9).min(1.0);
        let along = |u: f32| {
            let k = shape.windows(2).position(|s| u <= s[1].0).unwrap_or(shape.len() - 2);
            let (a, c) = (shape[k], shape[k + 1]);
            let q = ((u - a.0) / (c.0 - a.0).max(1e-3)).clamp(0.0, 1.0);
            at((a.0 + (c.0 - a.0) * q, a.1 + (c.1 - a.1) * q))
        };
        if head < 1.0 {
            for i in 0..6 {
                let u = (head - i as f32 * 0.03).max(0.0);
                f.fill(&Path::circle(along(u), 2.0 - i as f32 * 0.25), rgb(p.sel, 1.0 - i as f32 * 0.16));
            }
        }
        crate::devices::write(&mut f, crate::devices::soft(renderer), Text { content: self.count.to_string(), position: Point::new(52.0, mid - 8.5), color: rgb(p.sel, 1.0), size: 14.0.into(), font: MONO, ..Text::default() });
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, _: &(), bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if cursor.is_over(bounds) { mouse::Interaction::Pointer } else { mouse::Interaction::default() }
    }
}

/// A row of the open updates list: what waits where, and a button for it.
pub fn list_row<'a, M: Clone + 'a>(name: String, what: String, button: Element<'a, M>, pal: Palette) -> Element<'a, M> {
    row![column![text(name).font(MONO).size(12.5).color(rgb(pal.text, 1.0)), text(what).font(MONO).size(11.0).color(rgb(pal.muted, 1.0))].spacing(1).width(Length::Fill), button].spacing(10).align_y(Alignment::Center).into()
}

/// The remote access button: a point with two waves each side, `((•))`. While remote access is
/// on, the waves go out from the point one after the other; off, it rests, quieter.
pub struct Beacon {
    pub pal: Palette,
    pub on: bool,
    pub time: f32,
    /// The pointer is on it, or its panel is open.
    pub hot: bool,
}

pub const BEACON: f32 = 30.0;

impl<M> canvas::Program<M> for Beacon {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut f = crate::devices::frame(renderer, bounds);
        let p = self.pal;
        let c = Point::new(bounds.width / 2.0, bounds.height / 2.0);
        let r = bounds.width.min(bounds.height) / 2.0 - 1.0;
        let colour = if self.on { p.sel } else { p.muted };
        f.fill(&Path::circle(c, r), rgb(p.ink1, if self.hot { 0.85 } else { 0.45 }));
        f.stroke(&Path::circle(c, r), Stroke::default().with_color(rgb(colour, if self.on { 0.7 } else { 0.4 })).with_width(1.0));
        f.fill(&Path::circle(c, 2.2), rgb(colour, 1.0));
        // Two waves on each side; while on, a brightness runs outwards through them.
        for (k, rad) in [(0usize, 6.0f32), (1, 10.0)] {
            let phase = if self.on { ((self.time * 1.4 - k as f32 * 0.35).rem_euclid(1.0) * std::f32::consts::TAU).cos() * 0.5 + 0.5 } else { 0.0 };
            let a = if self.on { 0.35 + 0.65 * phase } else { 0.55 };
            for side in [0.0f32, std::f32::consts::PI] {
                let arc = Path::new(|b| {
                    let n = 10;
                    for i in 0..=n {
                        let t = side - 0.75 + 1.5 * i as f32 / n as f32;
                        let q = Point::new(c.x + rad * t.cos(), c.y + rad * t.sin());
                        if i == 0 { b.move_to(q) } else { b.line_to(q) }
                    }
                });
                f.stroke(&arc, Stroke::default().with_color(rgb(colour, a)).with_width(1.5));
            }
        }
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, _: &(), bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if cursor.is_over(bounds) { mouse::Interaction::Pointer } else { mouse::Interaction::default() }
    }
}

/// The saved prompts button: a stack of three disks, the way storage is drawn. Waiting for its
/// second click it lights up; while the prompts are cleared a light runs round its ring.
pub struct Stack {
    pub pal: Palette,
    pub time: f32,
    /// The pointer is on it.
    pub hot: bool,
    pub armed: bool,
    pub clearing: bool,
}

impl<M> canvas::Program<M> for Stack {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut f = crate::devices::frame(renderer, bounds);
        let p = self.pal;
        let c = Point::new(bounds.width / 2.0, bounds.height / 2.0);
        let r = bounds.width.min(bounds.height) / 2.0 - 1.0;
        let colour = if self.armed || self.clearing { p.sel } else { p.ink3 };
        f.fill(&Path::circle(c, r), rgb(p.ink1, if self.hot || self.armed { 0.85 } else { 0.45 }));
        f.stroke(&Path::circle(c, r), Stroke::default().with_color(rgb(colour, if self.armed { 0.9 } else { 0.5 })).with_width(1.0));
        if self.clearing {
            let from = self.time * 5.0;
            let arc = Path::new(|b| {
                for i in 0..=16 {
                    let a = from + 1.4 * i as f32 / 16.0;
                    let q = Point::new(c.x + r * a.cos(), c.y + r * a.sin());
                    if i == 0 { b.move_to(q) } else { b.line_to(q) }
                }
            });
            f.stroke(&arc, Stroke::default().with_color(rgb(p.sel, 1.0)).with_width(2.0));
        }
        // Three disks: a whole one on top, the fronts of two under it.
        let (w, h, gap) = (7.0f32, 2.4f32, 4.2f32);
        let top = c.y - gap;
        let ellipse = |y: f32, from: f32, to: f32| {
            Path::new(|b| {
                for i in 0..=24 {
                    let a = from + (to - from) * i as f32 / 24.0;
                    let q = Point::new(c.x + w * a.cos(), y + h * a.sin());
                    if i == 0 { b.move_to(q) } else { b.line_to(q) }
                }
            })
        };
        let stroke = Stroke::default().with_color(rgb(colour, 1.0)).with_width(1.4);
        f.stroke(&ellipse(top, 0.0, std::f32::consts::TAU), stroke);
        for k in 1..=2 {
            f.stroke(&ellipse(top + gap * k as f32, 0.0, std::f32::consts::PI), stroke);
        }
        for x in [c.x - w, c.x + w] {
            f.stroke(&Path::line(Point::new(x, top), Point::new(x, top + 2.0 * gap)), stroke);
        }
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, _: &(), bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if cursor.is_over(bounds) { mouse::Interaction::Pointer } else { mouse::Interaction::default() }
    }
}

/// Orbit's mark, as the bar draws it: a hub, its tilted orbit and one body cut out of the orbit.
/// While a model serves, the body travels its orbit: a turn in 8 seconds, in 2 while it writes.
pub struct Mark {
    pub colour: [u8; 3],
    pub alpha: f32,
    /// Where the body is, in degrees round the orbit.
    pub phase: f32,
}

/// The mark's outline in its 24-unit box (as the bar widget crops it).
const MARK: (f32, f32, f32, f32) = (1.331, 3.903, 21.338, 15.434);

impl Mark {
    pub fn size(width: f32) -> (f32, f32) {
        (width, width * MARK.3 / MARK.2)
    }
}

impl<M> canvas::Program<M> for Mark {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut f = crate::devices::frame(renderer, bounds);
        let s = bounds.width / MARK.2;
        let to = |x: f32, y: f32| Point::new((x - MARK.0) * s, (y - MARK.1) * s);
        let (tilt, rx, ry) = (-25f32.to_radians(), 10.0f32, 4.6f32);
        let on_orbit = |a: f32| {
            let (x, y) = (rx * a.cos(), ry * a.sin());
            (12.0 + x * tilt.cos() - y * tilt.sin(), 12.0 + x * tilt.sin() + y * tilt.cos())
        };
        let body = on_orbit((-20.0 - self.phase).to_radians());
        let colour = rgb(self.colour, self.alpha);
        // The orbit, with a gap round the body.
        let n = 96;
        let mut open = false;
        let ring = Path::new(|b| {
            for i in 0..=n {
                let (x, y) = on_orbit(std::f32::consts::TAU * i as f32 / n as f32);
                if (x - body.0).hypot(y - body.1) < 4.1 {
                    open = false;
                    continue;
                }
                if open { b.line_to(to(x, y)) } else { b.move_to(to(x, y)) }
                open = true;
            }
        });
        f.stroke(&ring, Stroke::default().with_color(colour).with_width(1.6 * s));
        f.fill(&Path::circle(to(12.0, 12.0), 3.4 * s), colour);
        f.fill(&Path::circle(to(body.0, body.1), 2.7 * s), colour);
        vec![f.into_geometry()]
    }
}

/// The small drawings of a device's actions in its page's header: cool mode, the memory kept for
/// a screen, restart and power off. `on`: a switch that is on, or an action waiting for its second click.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GlyphKind {
    Cool,
    Screen,
    Restart,
    Power,
    Web,
}

pub struct Glyph {
    pub kind: GlyphKind,
    pub pal: Palette,
    pub on: bool,
}

impl<M> canvas::Program<M> for Glyph {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut f = crate::devices::frame(renderer, bounds);
        let c = Point::new(bounds.width / 2.0, bounds.height / 2.0);
        let colour = rgb(if self.on { self.pal.bg } else { self.pal.text }, 1.0);
        let stroke = Stroke::default().with_color(colour).with_width(1.6);
        let arc = |from: f32, to: f32, r: f32| {
            Path::new(|b| {
                for i in 0..=24 {
                    let a = (from + (to - from) * i as f32 / 24.0).to_radians();
                    let p = Point::new(c.x + r * a.cos(), c.y + r * a.sin());
                    if i == 0 { b.move_to(p) } else { b.line_to(p) }
                }
            })
        };
        match self.kind {
            GlyphKind::Power => {
                // A ring open at the top, and the stroke through the opening.
                f.stroke(&arc(-60.0, 240.0, 6.5), stroke);
                f.stroke(&Path::line(Point::new(c.x, c.y - 8.5), Point::new(c.x, c.y - 1.5)), stroke);
            }
            GlyphKind::Restart => {
                // Most of a ring, an arrowhead at its end.
                f.stroke(&arc(-40.0, 250.0, 6.5), stroke);
                let a = (-40.0f32).to_radians();
                let tip = Point::new(c.x + 6.5 * a.cos(), c.y + 6.5 * a.sin());
                f.stroke(&Path::new(|b| {
                    b.move_to(Point::new(tip.x - 4.5, tip.y - 1.0));
                    b.line_to(tip);
                    b.line_to(Point::new(tip.x + 0.5, tip.y - 4.5));
                }), stroke);
            }
            GlyphKind::Cool => {
                // A snowflake: three strokes through the middle, small branches near their ends.
                for k in 0..3 {
                    let a = (k as f32 * 60.0 + 90.0).to_radians();
                    let (dx, dy) = (a.cos() * 7.5, a.sin() * 7.5);
                    f.stroke(&Path::line(Point::new(c.x - dx, c.y - dy), Point::new(c.x + dx, c.y + dy)), stroke);
                    for s in [-1.0f32, 1.0] {
                        let end = Point::new(c.x + s * dx * 0.7, c.y + s * dy * 0.7);
                        for t in [-1.0f32, 1.0] {
                            let b = a + t * 0.8;
                            f.stroke(&Path::line(end, Point::new(end.x + s * b.cos() * 2.5, end.y + s * b.sin() * 2.5)), Stroke::default().with_color(colour).with_width(1.2));
                        }
                    }
                }
            }
            GlyphKind::Web => {
                // A globe: its rim, one meridian and the equator.
                f.stroke(&arc(0.0, 360.0, 7.0), stroke);
                f.stroke(&Path::new(|b| {
                    for i in 0..=24 {
                        let a = (i as f32 * 15.0).to_radians();
                        let p = Point::new(c.x + 3.2 * a.cos(), c.y + 7.0 * a.sin());
                        if i == 0 { b.move_to(p) } else { b.line_to(p) }
                    }
                }), stroke);
                f.stroke(&Path::line(Point::new(c.x - 7.0, c.y), Point::new(c.x + 7.0, c.y)), stroke);
            }
            GlyphKind::Screen => {
                // A screen on its stand.
                f.stroke(&Path::rounded_rectangle(Point::new(c.x - 8.0, c.y - 6.5), Size::new(16.0, 10.5), 1.5.into()), stroke);
                f.stroke(&Path::line(Point::new(c.x, c.y + 4.0), Point::new(c.x, c.y + 7.0)), stroke);
                f.stroke(&Path::line(Point::new(c.x - 4.0, c.y + 7.5), Point::new(c.x + 4.0, c.y + 7.5)), stroke);
            }
        }
        vec![f.into_geometry()]
    }

    fn mouse_interaction(&self, _: &(), bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if cursor.is_over(bounds) { mouse::Interaction::Pointer } else { mouse::Interaction::default() }
    }
}
