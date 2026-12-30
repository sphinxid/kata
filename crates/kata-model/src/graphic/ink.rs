//! What is drawn by hand with a pen, and what it might be meant to be.

use kata_primitives::{Color, Twip};
use serde::{Deserialize, Serialize};

/// Points are on a grid of a thousandth of a centimetre.
pub const INK_UNIT: i64 = 360;
/// The force of a pen that does not measure it.
pub const USUAL_FORCE: u16 = 24_575;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PenTip {
    #[default]
    Pen,
    Pencil,
    Highlighter,
}

impl PenTip {
    pub const ALL: [Self; 3] = [Self::Pen, Self::Pencil, Self::Highlighter];

    pub fn name(self) -> &'static str {
        match self {
            Self::Pen => "Pen",
            Self::Pencil => "Pencil",
            Self::Highlighter => "Highlighter",
        }
    }

    /// Usual widths, in points.
    pub fn widths(self) -> &'static [f64] {
        match self {
            Self::Pen => &[0.75, 1.0, 1.5, 2.25, 3.5, 6.0],
            Self::Pencil => &[1.5, 2.25, 3.5, 6.0, 10.0],
            Self::Highlighter => &[6.0, 11.0, 17.0, 23.0],
        }
    }
}

/// A pen, a pencil or a highlighter as it is kept for the user.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct InkPen {
    pub tip: PenTip,
    pub color: Color,
    /// In EMU.
    pub width: i64,
}

impl InkPen {
    pub fn new(tip: PenTip, color: Color, points: f64) -> Self {
        Self {
            tip,
            color,
            width: (points * 12_700.0).round() as i64,
        }
    }

    /// What there is before anything is changed.
    pub fn usual() -> Vec<Self> {
        vec![
            Self::new(PenTip::Pen, Color::BLACK, 1.5),
            Self::new(PenTip::Pen, Color::rgb(0xE7, 0x12, 0x24), 1.5),
            Self::new(PenTip::Pencil, Color::rgb(0x40, 0x40, 0x40), 2.25),
            Self::new(PenTip::Highlighter, Color::rgb(0xFF, 0xF2, 0x00), 17.0),
        ]
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct InkPoint {
    pub x: i32,
    pub y: i32,
    /// Up to 32767.
    pub force: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct InkStroke {
    pub pen: InkPen,
    pub points: Vec<InkPoint>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Ink {
    pub strokes: Vec<InkStroke>,
    /// The part it was read from, which is kept if nothing changed.
    pub origin: Option<String>,
}

/// Distance of a point from the line between two others.
fn from_line(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let long = dx * dx + dy * dy;
    let t = if long > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / long).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

/// The points that matter for the way of a line (Ramer, Douglas and Peucker).
pub fn simplified(points: &[(f64, f64)], slack: f64) -> Vec<(f64, f64)> {
    let mut keep = vec![false; points.len()];
    let mut parts = vec![(0, points.len().saturating_sub(1))];
    for end in [0, points.len().saturating_sub(1)] {
        if let Some(k) = keep.get_mut(end) {
            *k = true;
        }
    }
    while let Some((from, to)) = parts.pop() {
        let between = from + 1..to;
        let far = between
            .map(|n| (n, from_line(points[n], points[from], points[to])))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((n, distance)) = far
            && distance > slack
        {
            keep[n] = true;
            parts.extend([(from, n), (n, to)]);
        }
    }
    let kept = points.iter().zip(keep).filter(|(_, k)| *k);
    kept.map(|(p, _)| *p).collect()
}

impl InkStroke {
    fn places(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        self.points.iter().map(|p| (f64::from(p.x), f64::from(p.y)))
    }

    /// Half its width in units of the points.
    fn half(&self) -> f64 {
        self.pen.width as f64 / INK_UNIT as f64 / 2.0
    }

    /// Whether a round eraser at a point touches it.
    fn touches(&self, at: (f64, f64), radius: f64) -> bool {
        let reach = radius + self.half();
        let places: Vec<_> = self.places().collect();
        match places[..] {
            [only] => (only.0 - at.0).hypot(only.1 - at.1) <= reach,
            _ => places
                .windows(2)
                .any(|w| from_line(at, w[0], w[1]) <= reach),
        }
    }

    /// The line as it is drawn, in steps of about `step`: places with their force, and the number
    /// of the point that bends the line there. The curve goes through the middle between two
    /// points, with the point as its control.
    fn way(&self, step: f64) -> Vec<((f64, f64, f64), Option<usize>)> {
        let points: Vec<(f64, f64, f64)> = self
            .points
            .iter()
            .map(|p| (f64::from(p.x), f64::from(p.y), f64::from(p.force)))
            .collect();
        let between = |a: (f64, f64, f64), b: (f64, f64, f64), t: f64| {
            (
                a.0 + (b.0 - a.0) * t,
                a.1 + (b.1 - a.1) * t,
                a.2 + (b.2 - a.2) * t,
            )
        };
        let far = |a: (f64, f64, f64), b: (f64, f64, f64)| (b.0 - a.0).hypot(b.1 - a.1);
        let Some(first) = points.first() else {
            return Vec::new();
        };
        let mut out = vec![(*first, None)];
        let mut now = *first;
        for (n, bend) in points.iter().enumerate() {
            let end = points
                .get(n + 1)
                .map_or(*bend, |next| between(*bend, *next, 0.5));
            let half = ((far(now, *bend) + far(*bend, end)) / step / 2.0).ceil();
            let half = half.clamp(1.0, 2_500.0) as usize;
            for k in 1..=half * 2 {
                let t = k as f64 / (half * 2) as f64;
                let at = between(between(now, *bend, t), between(*bend, end, t), t);
                let inner = n > 0 && n + 1 < points.len();
                out.push((at, (k == half && inner).then_some(n)));
            }
            now = end;
        }
        out
    }

    /// What is left when a round eraser was at a point, or `None` if that did not touch it.
    fn without(&self, at: (f64, f64), radius: f64) -> Option<Vec<Self>> {
        let reach = radius + self.half();
        let near = |v: &dyn Fn(&InkPoint) -> i32, at: f64| {
            let all = self.points.iter().map(v);
            let ends = all.clone().min().zip(all.max());
            ends.is_some_and(|(a, b)| f64::from(a) - reach <= at && at <= f64::from(b) + reach)
        };
        if !near(&|p| p.x, at.0) || !near(&|p| p.y, at.1) {
            return None;
        }
        let new = |p: (f64, f64, f64)| InkPoint {
            x: p.0.round() as i32,
            y: p.1.round() as i32,
            force: p.2.round() as u16,
        };
        let way = self.way((radius / 2.0).max(1.0));
        let is_away =
            |(p, _): &((f64, f64, f64), Option<usize>)| (p.0 - at.0).hypot(p.1 - at.1) > reach;
        if way.iter().all(is_away) {
            return None;
        }
        // Between the new ends the points stay as they were, so the line keeps its bends.
        let runs = way.split(|step| !is_away(step));
        let left = runs.filter_map(|run| {
            let (first, last) = (new(run.first()?.0), new(run.last()?.0));
            let inner = run.iter().filter_map(|(_, n)| Some(self.points[(*n)?]));
            let mut points = vec![first];
            points.extend(inner.chain([last]));
            points.dedup_by_key(|p| (p.x, p.y));
            // A single point left over is only a crumb.
            (points.len() > 1).then_some(Self {
                pen: self.pen,
                points,
            })
        });
        Some(left.collect())
    }
}

impl Ink {
    pub fn new(strokes: Vec<InkStroke>) -> Self {
        Self {
            strokes,
            origin: None,
        }
    }

    pub fn point_count(&self) -> usize {
        self.strokes.iter().map(|s| s.points.len()).sum()
    }

    /// Left, top, width and height of the points.
    pub fn bounds(&self) -> [f64; 4] {
        let points = self.strokes.iter().flat_map(InkStroke::places);
        let around = points.fold(None, |all: Option<[f64; 4]>, (x, y)| {
            let [l, t, r, b] = all.unwrap_or([x, y, x, y]);
            Some([l.min(x), t.min(y), r.max(x), b.max(y)])
        });
        let [l, t, r, b] = around.unwrap_or_default();
        [l, t, r - l, b - t]
    }

    /// The room for half the width of the pen around the points.
    pub fn margin(&self) -> Twip {
        let widest = self.strokes.iter().map(|s| s.pen.width).max().unwrap_or(0);
        Twip(((widest.clamp(0, 50_000_000) + 1_269) / 1_270) as i32)
    }

    /// The size of the frame around it, in units of the points.
    pub fn natural_size(&self) -> (Twip, Twip) {
        let [_, _, w, h] = self.bounds();
        let side = |v: f64| Twip((v * INK_UNIT as f64 / 635.0).round() as i32);
        let edge = self.margin() + self.margin();
        (side(w).max(Twip(1)) + edge, side(h).max(Twip(1)) + edge)
    }

    /// Takes away what a round eraser touches at a point: the whole stroke, or only what is
    /// below it. Says whether there was something.
    pub fn erase(&mut self, at: (f64, f64), radius: f64, whole: bool) -> bool {
        let mut any = false;
        let mut left = Vec::new();
        for stroke in std::mem::take(&mut self.strokes) {
            let rest = if whole {
                stroke.touches(at, radius).then(Vec::new)
            } else {
                stroke.without(at, radius)
            };
            any |= rest.is_some();
            match rest {
                Some(rest) => left.extend(rest),
                None => left.push(stroke),
            }
        }
        self.strokes = left;
        any
    }

    pub fn touches(&self, at: (f64, f64), radius: f64) -> bool {
        self.strokes.iter().any(|s| s.touches(at, radius))
    }
}

/// A shape somebody drew by hand.
#[derive(Clone, Debug, PartialEq)]
pub enum Recognized {
    /// Name of the shape and its frame.
    Shape(&'static str, [f64; 4]),
    Line {
        from: (f64, f64),
        to: (f64, f64),
        arrow: bool,
    },
    Polygon(Vec<(f64, f64)>),
}

fn length(points: &[(f64, f64)]) -> f64 {
    let far = |w: &[(f64, f64)]| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
    points.windows(2).map(far).sum()
}

/// Makes a line level or upright if it nearly is.
fn straightened(from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = ((to.0 - from.0).abs(), (to.1 - from.1).abs());
    if dy < dx * 0.1 {
        (to.0, from.1)
    } else if dx < dy * 0.1 {
        (from.0, to.1)
    } else {
        to
    }
}

/// Finds out which shape a stroke is meant to be. `None` if it could be anything.
pub fn recognize(points: &[(f64, f64)]) -> Option<Recognized> {
    let (first, last) = (*points.first()?, *points.last()?);
    let around = points.iter().fold(
        [first.0, first.1, first.0, first.1],
        |[l, t, r, b], (x, y)| [l.min(*x), t.min(*y), r.max(*x), b.max(*y)],
    );
    let [left, top] = [around[0], around[1]];
    let (w, h) = (around[2] - left, around[3] - top);
    let across = w.hypot(h);
    // Less than three millimetres is a dot or a letter.
    if across < 300.0 {
        return None;
    }
    let gap = (last.0 - first.0).hypot(last.1 - first.1);
    if gap > across * 0.25 {
        return recognize_line(points, first, last);
    }
    if w.min(h) < across * 0.1 {
        return None;
    }
    let frame = |same: bool| {
        // Sides that are nearly the same are meant to be.
        if same && (w - h).abs() < w.max(h) * 0.12 {
            let side = f64::midpoint(w, h);
            [left + (w - side) / 2.0, top + (h - side) / 2.0, side, side]
        } else {
            [left, top, w, h]
        }
    };
    let middle = (left + w / 2.0, top + h / 2.0);
    let off = points.iter().map(|p| {
        let (dx, dy) = ((p.0 - middle.0) / (w / 2.0), (p.1 - middle.1) / (h / 2.0));
        (dx.hypot(dy) - 1.0).abs()
    });
    let off = off.sum::<f64>() / points.len() as f64;
    let mut corners = simplified(points, across * 0.07);
    corners.pop();
    // Where the pen started need not be a corner.
    let mut n = 0;
    while corners.len() > 3 && n < corners.len() {
        let count = corners.len();
        let (a, b) = (corners[(n + count - 1) % count], corners[(n + 1) % count]);
        if from_line(corners[n], a, b) < across * 0.07 {
            corners.remove(n);
        } else {
            n += 1;
        }
    }
    let near = |p: (f64, f64), x: f64, y: f64| {
        (p.0 - left - x * w).abs() < w * 0.2 && (p.1 - top - y * h).abs() < h * 0.2
    };
    let all_near = |places: &[(f64, f64)]| {
        corners.len() == places.len()
            && places
                .iter()
                .all(|(x, y)| corners.iter().any(|c| near(*c, *x, *y)))
    };
    let shape = |name, same| Some(Recognized::Shape(name, frame(same)));
    if all_near(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]) {
        return shape("rect", true);
    }
    if off < 0.075 {
        return shape("ellipse", true);
    }
    if all_near(&[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)]) {
        return shape("diamond", true);
    }
    if all_near(&[(0.5, 0.0), (1.0, 1.0), (0.0, 1.0)]) {
        return shape("triangle", false);
    }
    if all_near(&[(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)]) {
        return shape("rtTriangle", false);
    }
    if all_near(&[
        (0.5, 0.0),
        (1.0, 0.38),
        (0.81, 1.0),
        (0.19, 1.0),
        (0.0, 0.38),
    ]) {
        return shape("pentagon", false);
    }
    if off < 0.11 {
        return shape("ellipse", true);
    }
    (3..=8)
        .contains(&corners.len())
        .then_some(Recognized::Polygon(corners))
}

fn recognize_line(
    points: &[(f64, f64)],
    first: (f64, f64),
    last: (f64, f64),
) -> Option<Recognized> {
    let far = (last.0 - first.0).hypot(last.1 - first.1);
    let most = points
        .iter()
        .map(|p| from_line(*p, first, last))
        .fold(0.0, f64::max);
    if most < far * 0.08 && length(points) < far * 1.2 {
        let to = straightened(first, last);
        return Some(Recognized::Line {
            from: first,
            to,
            arrow: false,
        });
    }
    // An arrow is a long line and then a head, both without lifting the pen.
    let corners = simplified(points, far * 0.05);
    let tip = *corners.get(1)?;
    let long = (tip.0 - first.0).hypot(tip.1 - first.1);
    let head = &corners[2..];
    let small = |p: &(f64, f64)| {
        let back = (p.0 - tip.0).hypot(p.1 - tip.1);
        back < long * 0.45
    };
    let sides: Vec<f64> = head
        .iter()
        .map(|p| (tip.0 - first.0) * (p.1 - first.1) - (tip.1 - first.1) * (p.0 - first.0))
        .collect();
    let both = sides.iter().any(|s| *s > 0.0) && sides.iter().any(|s| *s < 0.0);
    let is_arrow = (2..=4).contains(&head.len()) && head.iter().all(small) && both;
    is_arrow.then(|| Recognized::Line {
        from: first,
        to: straightened(first, tip),
        arrow: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn along(corners: &[(f64, f64)]) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        for w in corners.windows(2) {
            for n in 0..20 {
                let t = f64::from(n) / 20.0;
                // A hand is not steady.
                let shake = f64::from(n % 3) * 6.0;
                out.push((
                    w[0].0 + (w[1].0 - w[0].0) * t + shake,
                    w[0].1 + (w[1].1 - w[0].1) * t - shake,
                ));
            }
        }
        out.push(corners[corners.len() - 1]);
        out
    }

    fn name(points: &[(f64, f64)]) -> String {
        match recognize(points) {
            Some(Recognized::Shape(name, _)) => name.into(),
            Some(Recognized::Line { arrow, .. }) => if arrow { "arrow" } else { "line" }.into(),
            Some(Recognized::Polygon(p)) => format!("{} corners", p.len()),
            None => "nothing".into(),
        }
    }

    #[test]
    fn shapes_are_recognized() {
        let round: Vec<(f64, f64)> = (0..=60)
            .map(|n| f64::from(n) / 60.0 * std::f64::consts::TAU)
            .map(|a| (1_000.0 + 900.0 * a.cos(), 700.0 + 600.0 * a.sin()))
            .collect();
        assert_eq!(name(&round), "ellipse");
        let square = [
            (0.0, 0.0),
            (1_000.0, 20.0),
            (1_010.0, 990.0),
            (-10.0, 1_000.0),
            (10.0, 40.0),
        ];
        assert_eq!(name(&along(&square)), "rect");
        // It may start in the middle of a side.
        let square = [
            (500.0, 0.0),
            (1_000.0, 0.0),
            (1_000.0, 800.0),
            (0.0, 800.0),
            (0.0, 0.0),
            (480.0, 0.0),
        ];
        assert_eq!(name(&along(&square)), "rect");
        let diamond = [
            (500.0, 0.0),
            (1_000.0, 500.0),
            (500.0, 1_000.0),
            (0.0, 500.0),
            (500.0, 0.0),
        ];
        assert_eq!(name(&along(&diamond)), "diamond");
        let triangle = [(500.0, 0.0), (1_000.0, 900.0), (0.0, 900.0), (490.0, 10.0)];
        assert_eq!(name(&along(&triangle)), "triangle");
        assert_eq!(name(&along(&[(0.0, 0.0), (2_000.0, 30.0)])), "line");
        let arrow = [
            (0.0, 0.0),
            (2_000.0, 0.0),
            (1_700.0, -250.0),
            (2_000.0, 0.0),
            (1_700.0, 250.0),
        ];
        assert_eq!(name(&along(&arrow)), "arrow");
        let word = [
            (0.0, 0.0),
            (300.0, 800.0),
            (600.0, 0.0),
            (900.0, 800.0),
            (1_200.0, 0.0),
            (1_500.0, 800.0),
        ];
        assert_eq!(name(&along(&word)), "nothing");
        assert_eq!(name(&[(0.0, 0.0)]), "nothing");
    }

    #[test]
    fn an_eraser_takes_a_part_or_all_of_it() {
        let point = |x| InkPoint {
            x,
            y: 0,
            force: USUAL_FORCE,
        };
        let pen = InkPen::new(PenTip::Pen, Color::BLACK, 1.0);
        let ink = Ink::new(vec![InkStroke {
            pen,
            points: vec![point(0), point(1_000)],
        }]);
        let mut part = ink.clone();
        assert!(part.erase((500.0, 10.0), 100.0, false));
        assert_eq!(part.strokes.len(), 2);
        assert_eq!(part.strokes[0].points[0].x, 0);
        assert_eq!(part.strokes[1].points.last().map(|p| p.x), Some(1_000));
        assert!(part.strokes[0].points.iter().all(|p| p.x < 400));
        let mut whole = ink.clone();
        assert!(whole.erase((500.0, 10.0), 100.0, true));
        assert_eq!(whole.strokes, []);
        let mut far = ink.clone();
        assert!(!far.erase((500.0, 900.0), 100.0, false));
        assert_eq!(far, ink);
    }
}
