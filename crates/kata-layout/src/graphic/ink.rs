//! Draws what was written with a pen.

use kata_model::graphic::{INK_UNIT, Ink, InkStroke, PenTip, USUAL_FORCE};
use kata_primitives::{Color, RectTwip};

use crate::display::{DrawCommand, Paint, PathStroke};
use crate::geometry::Step;
use crate::objects::to_ops;

/// Draws only the first points if there is a `limit`. The rectangle includes the width of the pen.
pub fn ink_commands(ink: &Ink, rect: RectTwip, limit: Option<usize>) -> Vec<DrawCommand> {
    let edge = f64::from(ink.margin().0) * 635.0;
    let side = |v: kata_primitives::Twip| f64::from(v.0) * 635.0;
    let [left, top, wide, high] = ink.bounds();
    let scale = |room: f64, natural: f64| {
        if natural > 0.0 {
            (room - edge * 2.0).max(1.0) / natural
        } else {
            INK_UNIT as f64
        }
    };
    // A single point has no size to compare with.
    let sx = scale(side(rect.width), wide);
    let sy = scale(side(rect.height), high);
    let place = |x: i32, y: i32| {
        (
            side(rect.x) + edge + (f64::from(x) - left) * sx,
            side(rect.y) + edge + (f64::from(y) - top) * sy,
        )
    };
    let mut room = limit.unwrap_or(usize::MAX);
    let mut out = Vec::new();
    for stroke in &ink.strokes {
        let shown = stroke.points.len().min(room);
        room -= shown;
        draw(stroke, shown, &place, &mut out);
    }
    out
}

fn draw(
    stroke: &InkStroke,
    shown: usize,
    place: &dyn Fn(i32, i32) -> (f64, f64),
    out: &mut Vec<DrawCommand>,
) {
    let points: Vec<(f64, f64)> = stroke.points[..shown]
        .iter()
        .map(|p| place(p.x, p.y))
        .collect();
    let color = Color {
        a: match stroke.pen.tip {
            PenTip::Pen => 255,
            PenTip::Pencil => 0xC8,
            PenTip::Highlighter => 0x80,
        },
        ..stroke.pen.color
    };
    let mut put = |steps: &[Step], width: f64| {
        out.push(DrawCommand::DrawPath {
            path: to_ops(steps),
            paint: Paint::Solid(color),
            stroke: Some(PathStroke {
                width: width.round().max(1.0) as i32,
                round: true,
                ..PathStroke::default()
            }),
        });
    };
    let width = stroke.pen.width as f64;
    let Some(first) = points.first() else {
        return;
    };
    if points.len() == 1 {
        let steps = [
            Step::Move(first.0, first.1),
            Step::Line(first.0 + 1.0, first.1),
        ];
        put(&steps, width);
        return;
    }
    // The force of a pen makes the line wider or narrower. See-through ink would show where
    // the parts meet, so that has one width.
    let share = |n: usize| {
        let force = f64::from(stroke.points[n].force) / f64::from(USUAL_FORCE);
        ((0.4 + 0.6 * force) * 8.0).round() / 8.0
    };
    let steady = stroke.pen.tip != PenTip::Pen;
    let middle = |a: (f64, f64), b: (f64, f64)| (f64::midpoint(a.0, b.0), f64::midpoint(a.1, b.1));
    let mut from = 0;
    while from + 1 < points.len() {
        let own = share(from);
        let mut to = from + 1;
        while to + 1 < points.len() && (steady || (share(to) - own).abs() < 0.01) {
            to += 1;
        }
        // Curves go through the middle between two points, with the point as their control.
        let start = if from == 0 {
            points[0]
        } else {
            middle(points[from - 1], points[from])
        };
        let mut steps = vec![Step::Move(start.0, start.1)];
        let mut now = start;
        let mut bend = |control: (f64, f64), end: (f64, f64)| {
            let towards = |a: (f64, f64)| {
                (
                    a.0 + (control.0 - a.0) * 2.0 / 3.0,
                    a.1 + (control.1 - a.1) * 2.0 / 3.0,
                )
            };
            let (a, b) = (towards(now), towards(end));
            steps.push(Step::Cubic([a.0, a.1, b.0, b.1, end.0, end.1]));
            now = end;
        };
        for n in from..to {
            bend(points[n], middle(points[n], points[n + 1]));
        }
        if to + 1 == points.len() {
            let last = points[to];
            bend(last, last);
        }
        put(&steps, width * if steady { 1.0 } else { own });
        from = to;
    }
}
