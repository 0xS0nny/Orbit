//! How things look: the colours as the toolkit wants them, the two typefaces, and the few
//! widgets everything is built from. All of it follows the vade.lol front page: mono words,
//! hairline boxes with small corners, one accent, nothing raised.

use crate::field::Palette;
use iced::widget::canvas::{self, path::Arc, Geometry, LineCap, Path, Stroke};
use iced::widget::{button, container, row, text, Space};
use iced::{font, mouse, Background, Border, Color, Element, Font, Length, Point, Radians, Rectangle, Renderer, Theme};

pub const MONO: Font = Font { family: font::Family::Name("JetBrains Mono"), weight: font::Weight::Medium, ..Font::DEFAULT };
pub const SANS: Font = Font { family: font::Family::Name("Inter"), ..Font::DEFAULT };

/// Sizes of type: small labels, words, sentences, a view's title, the lead line.
pub const SMALL: f32 = 12.5;
pub const WORD: f32 = 13.5;
pub const BODY: f32 = 15.0;
pub const TITLE: f32 = 18.0;
pub const LEAD: f32 = 22.0;
pub const RADIUS: f32 = 6.0;

/// A device that does not answer: a soft red that reads on every theme's dark and light grounds.
pub const ALERT: [u8; 3] = [0xe0, 0x6c, 0x7c];

pub fn rgb(c: [u8; 3], a: f32) -> Color {
    Color { r: c[0] as f32 / 255.0, g: c[1] as f32 / 255.0, b: c[2] as f32 / 255.0, a }
}

/// Dots that come and go while something is being looked at.
pub fn dots(time: f32) -> &'static str {
    ["", ".", "..", "..."][(time * 2.5) as usize % 4]
}

pub fn smooth(x: f32) -> f32 {
    let q = x.clamp(0.0, 1.0);
    q * q * (3.0 - 2.0 * q)
}

/// Text on its way in or out: letters not yet settled show as noise that keeps changing.
/// `shown` runs 0..1; `line` makes neighbouring lines differ; `time` drives the noise.
pub fn fx(s: &str, line: usize, shown: f32, time: f32) -> String {
    if shown >= 1.0 {
        return s.to_string();
    }
    const NOISE: &[u8] = b"0123456789abcdef#%&*+=-:;<>/|{}[]?$@~^";
    let beat = (time * 24.0) as u32;
    let n = s.chars().count().max(1) as f32;
    s.chars()
        .enumerate()
        .map(|(i, c)| {
            if c == ' ' {
                return c;
            }
            let h = ((i as f64 * 12.9898 + line as f64 * 78.233).sin() * 43758.5453).rem_euclid(1.0) as f32;
            // Settles from the left, each letter a little by chance.
            if shown * 1.5 > h * 0.5 + i as f32 / n {
                c
            } else {
                let k = (i as u32).wrapping_mul(2654435761).wrapping_add(beat.wrapping_mul(40503)).wrapping_add(line as u32 * 97);
                NOISE[(k >> 7) as usize % NOISE.len()] as char
            }
        })
        .collect()
}

/// A hairline box on the stage: the field shows through a little.
pub fn boxed(pal: Palette, lit: bool) -> container::Style {
    container::Style {
        background: Some(Background::Color(rgb(pal.bg, 0.72))),
        border: Border { color: if lit { rgb(pal.faint, 1.0) } else { rgb(pal.ink1, 1.0) }, width: 1.0, radius: RADIUS.into() },
        ..container::Style::default()
    }
}

/// A plain word that can be clicked: muted, the accent under the pointer, full when it is on.
pub fn word<'a, M: Clone + 'a>(label: impl Into<String>, on: bool, alpha: f32, pal: Palette, msg: M) -> Element<'a, M> {
    button(text(label.into()).font(MONO).size(WORD))
        .padding(0)
        .on_press(msg)
        .style(move |_, status| button::Style {
            background: None,
            text_color: match (on, status) {
                (true, _) => rgb(pal.text, alpha),
                (_, button::Status::Hovered | button::Status::Pressed) => rgb(pal.ink3, alpha),
                _ => rgb(pal.muted, alpha),
            },
            ..button::Style::default()
        })
        .into()
}

/// The one kind of button: words in a hairline box, like the command on the site.
/// `main` marks the step forward; `None` as message shows it switched off.
/// A button for something that happens on its second click. Clicked once it fills with
/// colour and says so in its own words; it goes back by itself after a few seconds.
pub fn sure<'a, M: Clone + 'a>(label: impl Into<String>, armed: bool, pal: Palette, msg: Option<M>) -> Element<'a, M> {
    let label = label.into();
    if !armed {
        return act(label, false, 1.0, pal, msg);
    }
    // The same button, changed in place: its size kept (the label stays, unseen, to hold the
    // width) and over it what the second click does.
    let ask = if label.chars().count() >= 11 { "Click again" } else { "Sure?" };
    let content = iced::widget::stack![
        text(label).font(MONO).size(WORD).color(iced::Color::TRANSPARENT),
        iced::widget::container(text(ask).font(MONO).size(WORD)).center_x(iced::Length::Fill),
    ];
    button(content)
        .padding([9, 16])
        .on_press_maybe(msg)
        .style(move |_, status| {
            let over = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style { background: Some(Background::Color(rgb(pal.sel, if over { 1.0 } else { 0.9 }))), text_color: rgb(pal.bg, 1.0), border: Border { color: rgb(pal.sel, 1.0), width: 1.0, radius: RADIUS.into() }, ..button::Style::default() }
        })
        .into()
}

pub fn act<'a, M: Clone + 'a>(label: impl Into<String>, main: bool, alpha: f32, pal: Palette, msg: Option<M>) -> Element<'a, M> {
    let off = msg.is_none();
    button(text(label.into()).font(MONO).size(WORD))
        .padding([9, 16])
        .on_press_maybe(msg)
        .style(move |_, status| {
            let over = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(rgb(if over { pal.ink1 } else { pal.bg }, 0.72 * alpha))),
                text_color: rgb(if off { pal.faint } else if main || over { pal.text } else { pal.muted }, alpha),
                border: Border { color: rgb(if off { pal.ink1 } else if main || over { pal.ink3 } else { pal.ink1 }, if main && !over && !off { 0.55 * alpha } else { alpha }), width: 1.0, radius: RADIUS.into() },
                ..button::Style::default()
            }
        })
        .into()
}

/// A small circle that turns, while something is being looked at.
struct Spin {
    time: f32,
    colour: Color,
}

impl<M> canvas::Program<M> for Spin {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut f = canvas::Frame::new(renderer, bounds.size());
        let center = Point::new(bounds.width / 2.0, bounds.height / 2.0);
        let radius = bounds.width.min(bounds.height) / 2.0 - 1.5;
        let faint = Color { a: self.colour.a * 0.25, ..self.colour };
        f.stroke(&Path::circle(center, radius), Stroke::default().with_color(faint).with_width(1.6));
        // A third of the circle, once round in under a second.
        let start = (self.time * 1.15).fract() * std::f32::consts::TAU;
        let arc = Path::new(|p| p.arc(Arc { center, radius, start_angle: Radians(start), end_angle: Radians(start + 2.1) }));
        f.stroke(&arc, Stroke::default().with_color(self.colour).with_width(1.8).with_line_cap(LineCap::Round));
        vec![f.into_geometry()]
    }
}

pub fn spinner<'a, M: 'a>(time: f32, size: f32, colour: Color) -> Element<'a, M> {
    canvas::Canvas::new(Spin { time, colour }).width(size).height(size).into()
}

/// "Look again". While the look is under way it turns and says so, and cannot be pressed.
pub fn again<'a, M: Clone + 'a>(looking: bool, time: f32, pal: Palette, msg: Option<M>) -> Element<'a, M> {
    if !looking {
        return act("Look again", false, 1.0, pal, msg);
    }
    button(row![spinner(time, 13.0, rgb(pal.ink3, 1.0)), text("Looking").font(MONO).size(WORD)].spacing(8).align_y(iced::Alignment::Center))
        .padding([9, 16])
        .style(move |_, _| button::Style {
            background: Some(Background::Color(rgb(pal.bg, 0.72))),
            text_color: rgb(pal.muted, 1.0),
            border: Border { color: rgb(pal.ink2, 1.0), width: 1.0, radius: RADIUS.into() },
            ..button::Style::default()
        })
        .into()
}

/// Something with a few words beside it while the pointer rests on it.
pub fn tip<'a, M: 'a>(content: Element<'a, M>, words: String, pal: Palette) -> Element<'a, M> {
    tip_at(content, words, pal, iced::widget::tooltip::Position::Left)
}

pub fn tip_at<'a, M: 'a>(content: Element<'a, M>, words: String, pal: Palette, at: iced::widget::tooltip::Position) -> Element<'a, M> {
    let card = container(text(words).font(MONO).size(SMALL).color(rgb(pal.text, 1.0))).padding([6, 10]).style(move |_| container::Style {
        background: Some(Background::Color(rgb(pal.bg, 0.98))),
        border: Border { color: rgb(pal.ink2, 1.0), width: 1.0, radius: RADIUS.into() },
        ..container::Style::default()
    });
    iced::widget::tooltip(content, card, at).gap(8).into()
}

/// The small pictures on buttons that carry no words.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Icon {
    /// Two messages, one answering the other.
    Chat,
    /// A terminal's prompt, `>_`.
    Terminal,
    Key,
    Stop,
    /// Done (a copy was made).
    Check,
}

struct Pictured {
    icon: Icon,
    main: bool,
    alpha: f32,
    pal: Palette,
}

impl<M> canvas::Program<M> for Pictured {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, _theme: &Theme, bounds: Rectangle, cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut f = canvas::Frame::new(renderer, bounds.size());
        let over = cursor.is_over(bounds);
        let colour = rgb(if self.main || over { self.pal.text } else { self.pal.muted }, self.alpha);
        let (x, y) = (bounds.width / 2.0, bounds.height / 2.0);
        let line = Stroke::default().with_color(colour).with_width(1.5).with_line_cap(LineCap::Round);
        let p = |a: f32, b: f32| Point::new(x + a, y + b);
        match self.icon {
            Icon::Chat => {
                // A speech bubble with two lines of text in it, its tail down on the left.
                f.stroke(&Path::new(|b| {
                    b.move_to(p(-6.0, -7.0));
                    b.line_to(p(6.0, -7.0));
                    b.quadratic_curve_to(p(9.0, -7.0), p(9.0, -4.0));
                    b.line_to(p(9.0, 2.0));
                    b.quadratic_curve_to(p(9.0, 5.0), p(6.0, 5.0));
                    b.line_to(p(-2.0, 5.0));
                    b.line_to(p(-6.0, 8.5));
                    b.line_to(p(-6.0, 5.0));
                    b.quadratic_curve_to(p(-9.0, 5.0), p(-9.0, 2.0));
                    b.line_to(p(-9.0, -4.0));
                    b.quadratic_curve_to(p(-9.0, -7.0), p(-6.0, -7.0));
                    b.close();
                }), line.with_line_join(iced::widget::canvas::LineJoin::Round));
                f.stroke(&Path::line(p(-5.0, -2.5), p(5.0, -2.5)), line);
                f.stroke(&Path::line(p(-5.0, 1.0), p(2.0, 1.0)), line);
            }
            Icon::Terminal => {
                f.stroke(&Path::new(|b| {
                    b.move_to(p(-7.5, -5.0));
                    b.line_to(p(-2.5, 0.0));
                    b.line_to(p(-7.5, 5.0));
                }), line);
                f.stroke(&Path::line(p(0.5, 6.0), p(7.5, 6.0)), line);
            }
            Icon::Key => {
                f.stroke(&Path::circle(p(-4.5, 0.0), 3.8), line);
                f.stroke(&Path::new(|b| {
                    b.move_to(p(-0.7, 0.0));
                    b.line_to(p(8.0, 0.0));
                    b.move_to(p(5.0, 0.0));
                    b.line_to(p(5.0, 3.5));
                    b.move_to(p(8.0, 0.0));
                    b.line_to(p(8.0, 3.0));
                }), line);
            }
            Icon::Stop => f.fill(&Path::rounded_rectangle(p(-5.0, -5.0), iced::Size::new(10.0, 10.0), 1.5.into()), colour),
            Icon::Check => {
                f.stroke(&Path::new(|b| {
                    b.move_to(p(-6.0, 0.5));
                    b.line_to(p(-2.0, 4.5));
                    b.line_to(p(6.5, -4.5));
                }), line.with_width(1.8));
            }
        }
        vec![f.into_geometry()]
    }
}

/// A button with a picture only, the size of one with a word (`act`).
pub fn icon_act<'a, M: Clone + 'a>(icon: Icon, main: bool, alpha: f32, pal: Palette, msg: Option<M>) -> Element<'a, M> {
    let off = msg.is_none();
    button(canvas::Canvas::new(Pictured { icon, main: main && !off, alpha: if off { alpha * 0.5 } else { alpha }, pal }).width(52.0).height(36.0))
        .padding(0)
        .on_press_maybe(msg)
        .style(move |_, status| {
            let over = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(Background::Color(rgb(if over { pal.ink1 } else { pal.bg }, 0.72 * alpha))),
                border: Border { color: rgb(if off { pal.ink1 } else if main || over { pal.ink3 } else { pal.ink1 }, if main && !over && !off { 0.55 * alpha } else { alpha }), width: 1.0, radius: RADIUS.into() },
                ..button::Style::default()
            }
        })
        .into()
}

/// A switch for something that is on or off, with what it is beside it. `None` as message
/// shows it resting (it cannot be turned right now).
pub fn switch<'a, M: Clone + 'a>(label: impl Into<String>, on: bool, pal: Palette, msg: Option<M>) -> Element<'a, M> {
    let live = msg.is_some();
    let knob = container(Space::new(14.0, 14.0)).style(move |_| container::Style { background: Some(Background::Color(rgb(if on { pal.sel } else { pal.muted }, if live { 1.0 } else { 0.5 }))), border: Border { radius: 7.0.into(), ..Border::default() }, ..container::Style::default() });
    let track = container(row![Space::with_width(if on { 18.0 } else { 0.0 }), knob])
        .width(40.0)
        .height(22.0)
        .padding(3)
        .style(move |_| container::Style { background: Some(Background::Color(rgb(if on { pal.ink2 } else { pal.ink1 }, 0.9))), border: Border { color: rgb(pal.ink2, if on { 1.0 } else { 0.5 }), width: 1.0, radius: 11.0.into() }, ..container::Style::default() });
    button(row![track, text(label.into()).font(MONO).size(WORD)].spacing(12).align_y(iced::Alignment::Center))
        .padding(0)
        .on_press_maybe(msg)
        .style(move |_, _| button::Style { background: None, text_color: rgb(if on { pal.text } else { pal.muted }, if live { 1.0 } else { 0.6 }), ..button::Style::default() })
        .into()
}

/// The line under the words. While the app only asks something, a short piece sweeps along
/// it. While something with a known end runs (a copy, a download, a model loading), it fills
/// from the left to how far that really is, and is full when it is done.
pub fn busy_line<'a, M: 'a>(time: f32, on: bool, share: Option<f32>, width: f32, pal: Palette) -> Element<'a, M> {
    let (piece, at, colour) = match share {
        Some(p) => ((width * p.clamp(0.0, 1.0)).max(2.0), 0.0, pal.sel),
        None if on => (70.0, ((time * 0.55).fract() * (width + 70.0) - 70.0).clamp(0.0, width - 70.0), pal.ink3),
        None => (0.0, 0.0, pal.ink3),
    };
    let shown = on || share.is_some();
    let glow = container(Space::new(piece, 2.0)).style(move |_| container::Style { background: Some(Background::Color(rgb(colour, if shown { 0.95 } else { 0.0 }))), border: Border { radius: 1.0.into(), ..Border::default() }, ..container::Style::default() });
    container(row![Space::with_width(at), glow]).width(width).height(2.0).style(move |_| container::Style { background: Some(Background::Color(rgb(pal.ink1, if shown { 0.9 } else { 0.0 }))), ..container::Style::default() }).into()
}

/// A thin bar that fills from the left.
pub fn bar<'a, M: 'a>(share: f32, width: f32, pal: Palette) -> Element<'a, M> {
    let filled = (width * share.clamp(0.0, 1.0)).round();
    let fill = container(Space::new(filled, 3.0)).style(move |_| container::Style { background: Some(Background::Color(rgb(pal.ink3, 1.0))), border: Border { radius: 1.5.into(), ..Border::default() }, ..container::Style::default() });
    container(row![fill, Space::new(Length::Fill, 3.0)])
        .width(width)
        .style(move |_| container::Style { background: Some(Background::Color(rgb(pal.ink1, 1.0))), border: Border { radius: 1.5.into(), ..Border::default() }, ..container::Style::default() })
        .into()
}

/// A small "✕" that closes what it stands in.
pub fn quiet_x<'a, M: Clone + 'a>(pal: Palette, msg: M) -> Element<'a, M> {
    button(text("✕").font(MONO).size(SMALL)).padding([2, 6]).on_press(msg).style(move |_, status| button::Style {
        background: None,
        text_color: rgb(if matches!(status, button::Status::Hovered | button::Status::Pressed) { pal.sel } else { pal.muted }, 1.0),
        ..button::Style::default()
    }).into()
}
