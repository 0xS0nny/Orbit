//! The day grid: one square per day of the last half year, a column per week, darker to
//! brighter with what was done that day. The same picture a code host shows for commits.

use crate::devices::{frame, soft, write, Kept};
use crate::field::Palette;
use crate::look::rgb;
use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry, Path, Text};
use iced::{Point, Rectangle, Renderer, Size, Theme};

pub const WEEKS: usize = 26;
/// The usual size of a square; the History page makes them larger when it has the room.
pub const CELL: f32 = 13.0;
pub const GAP: f32 = 3.0;
/// Room on the left for the names of the weekdays, and above for the months.
pub const LEFT: f32 = 34.0;
pub const TOP: f32 = 18.0;

pub struct Grid<M> {
    pub pal: Palette,
    /// The side of one square.
    pub cell: f32,
    /// The square the pointer is on (its place among the days, oldest first) and how far it has
    /// opened, 0..1: it grows and lights up.
    pub focus: Option<(usize, f32)>,
    /// Told when the pointer comes onto a day (its place, and the square's place in the window) or leaves.
    pub hover: fn(Result<(usize, Rectangle), usize>) -> M,
    /// One value per day, oldest first, ending today. The last `today_weekday + 1` days fill the last column.
    pub days: Vec<f64>,
    /// Today's weekday, Monday = 0.
    pub weekday: usize,
    /// The month (1..=12) and day of month of today, to write the months above.
    pub month: u32,
    pub day: u32,
}

pub fn width(cell: f32) -> f32 {
    LEFT + WEEKS as f32 * (cell + GAP)
}

pub fn height(cell: f32) -> f32 {
    TOP + 7.0 * (cell + GAP)
}

/// Year, month and day of month for a count of days since 1970 (Howard Hinnant's civil_from_days).
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    (yoe + era * 400 + i64::from(m <= 2), m as u32, d as u32)
}

/// How many days the grid holds when today is that weekday.
pub fn span(weekday: usize) -> usize {
    (WEEKS - 1) * 7 + weekday + 1
}

/// Five steps, by the share of the busiest day; a day with anything at all is never the empty step.
pub fn step(value: f64, top: f64) -> usize {
    if value <= 0.0 || top <= 0.0 {
        0
    } else {
        (1.0 + (value / top * 3.999).floor()).min(4.0) as usize
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const LENGTHS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

fn cell(i: usize, cell: f32) -> Rectangle {
    let (col, row) = (i / 7, i % 7);
    Rectangle::new(Point::new(LEFT + col as f32 * (cell + GAP), TOP + row as f32 * (cell + GAP)), Size::new(cell, cell))
}

impl<M> canvas::Program<M> for Grid<M> {
    /// The day the pointer is on, as last told; and the squares as last drawn (see `Kept`).
    type State = (Option<usize>, Kept);

    fn update(&self, (over, _): &mut (Option<usize>, Kept), event: canvas::Event, bounds: Rectangle, cursor: mouse::Cursor) -> (canvas::event::Status, Option<M>) {
        if let canvas::Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft) = event {
            let n = span(self.weekday);
            let now = cursor.position_in(bounds).and_then(|p| (0..n).find(|i| {
                let r = cell(*i, self.cell);
                Rectangle::new(Point::new(r.x - GAP / 2.0, r.y - GAP / 2.0), Size::new(self.cell + GAP, self.cell + GAP)).contains(p)
            }));
            if now != *over {
                let left = std::mem::replace(over, now);
                let told = match (now, left) {
                    (Some(i), _) => {
                        let r = cell(i, self.cell);
                        Ok((i, Rectangle::new(Point::new(bounds.x + r.x, bounds.y + r.y), r.size())))
                    }
                    (None, Some(old)) => Err(old),
                    (None, None) => return (canvas::event::Status::Ignored, None),
                };
                return (canvas::event::Status::Ignored, Some((self.hover)(told)));
            }
        }
        (canvas::event::Status::Ignored, None)
    }

    fn mouse_interaction(&self, (over, _): &(Option<usize>, Kept), _: Rectangle, _: mouse::Cursor) -> mouse::Interaction {
        if over.is_some() { mouse::Interaction::Pointer } else { mouse::Interaction::default() }
    }

    fn draw(&self, (_, kept): &(Option<usize>, Kept), renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let p = self.pal;
        let n = span(self.weekday);
        let days: Vec<f64> = std::iter::repeat(0.0).take(n.saturating_sub(self.days.len())).chain(self.days.iter().copied().skip(self.days.len().saturating_sub(n))).collect();
        let top = days.iter().cloned().fold(0.0, f64::max);
        let shade = [rgb(p.ink1, 0.45), rgb(p.ink2, 0.55), rgb(p.ink2, 1.0), rgb(p.ink3, 0.85), rgb(p.sel, 1.0)];
        // The squares and their names change only with the days, the size and the colours: kept between pictures.
        let mut key = vec![self.cell.to_bits(), self.weekday as u32, self.month, self.day];
        key.extend([p.ink1, p.ink2, p.ink3, p.sel, p.muted].map(|c| u32::from_be_bytes([0, c[0], c[1], c[2]])));
        key.extend(days.iter().flat_map(|d| { let b = d.to_bits(); [(b >> 32) as u32, b as u32] }));
        let mut f = frame(renderer, bounds);
        // The software renderer draws it all in one live frame, as before (see `Kept::draw`).
        let sw = soft(renderer);
        let squares = if sw {
            self.squares(&mut f, &days, top, &shade, true);
            None
        } else {
            Some(kept.draw(renderer, bounds, key, |f| self.squares(f, &days, top, &shade, false)))
        };
        // The square under the pointer grows a little and gets a bright edge, smoothly, over the rest.
        if let Some((k, t)) = self.focus.filter(|(k, _)| *k < days.len()) {
            let (r, g) = (cell(k, self.cell), 2.5 * t);
            let (pos, size) = (Point::new(r.x - g, r.y - g), Size::new(self.cell + 2.0 * g, self.cell + 2.0 * g));
            f.fill(&Path::rounded_rectangle(pos, size, (2.0 * t).into()), shade[step(days[k], top).max(1)]);
            f.stroke(&Path::rounded_rectangle(pos, size, (2.0 * t).into()), canvas::Stroke::default().with_color(rgb(p.sel, t)).with_width(1.5));
        }
        squares.into_iter().chain([f.into_geometry()]).collect()
    }
}

impl<M> Grid<M> {
    fn squares(&self, f: &mut Frame, days: &[f64], top: f64, shade: &[iced::Color; 5], sw: bool) {
        let p = self.pal;
        let label = |f: &mut Frame, s: &str, at: Point| write(f, sw, Text { content: s.to_string(), position: at, color: rgb(p.muted, 1.0), size: 11.0.into(), font: crate::look::MONO, ..Text::default() });
        for (row, name) in [(0, "Mon"), (2, "Wed"), (4, "Fri"), (6, "Sun")] {
            label(f, name, Point::new(0.0, TOP + row as f32 * (self.cell + GAP) + self.cell / 2.0 - 7.0));
        }
        // Walking back from today, the month's name stands over the column that holds its first day.
        let (mut month, mut day) = (self.month.clamp(1, 12), self.day.max(1));
        for (i, value) in days.iter().enumerate().rev() {
            let (col, row) = (i / 7, i % 7);
            let at = Point::new(LEFT + col as f32 * (self.cell + GAP), TOP + row as f32 * (self.cell + GAP));
            f.fill(&Path::rounded_rectangle(at, Size::new(self.cell, self.cell), (self.cell / 7.0).into()), shade[step(*value, top)]);
            if day == 1 && col + 2 < WEEKS {
                label(f, MONTHS[month as usize - 1], Point::new(at.x, 0.0));
            }
            if day > 1 {
                day -= 1;
            } else {
                month = if month == 1 { 12 } else { month - 1 };
                day = LENGTHS[month as usize - 1];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_fall_into_five_steps() {
        assert_eq!([step(0.0, 100.0), step(1.0, 100.0), step(30.0, 100.0), step(60.0, 100.0), step(100.0, 100.0), step(5.0, 0.0)], [0, 1, 2, 3, 4, 0]);
        assert_eq!(span(0), 25 * 7 + 1);
        assert_eq!(span(6), 26 * 7);
        assert_eq!(civil(20789), (2026, 12, 2));
        assert_eq!(civil(0), (1970, 1, 1));
    }
}
