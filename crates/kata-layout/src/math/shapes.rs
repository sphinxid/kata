//! Brackets, braces and accents that fit to what they are around.

use kata_primitives::Color;

use super::{Piece, Style};
use crate::display::{DrawCommand, Paint, PathOp, PathStroke};
use crate::geometry::Step;

/// Twips to EMU
const EMU: f64 = 635.0;

fn path(steps: Vec<Step>, stroke: Option<f64>, color: Color) -> DrawCommand {
    let i = |v: f64| (v * EMU).round() as i32;
    let ops = steps.into_iter().map(|s| match s {
        Step::Move(x, y) => PathOp::Move([i(x), i(y)]),
        Step::Line(x, y) => PathOp::Line([i(x), i(y)]),
        Step::Cubic(c) => PathOp::Cubic(c.map(i)),
        Step::Close => PathOp::Close,
    });
    DrawCommand::DrawPath {
        path: ops.collect(),
        paint: Paint::Solid(color),
        stroke: stroke.map(|w| PathStroke {
            width: i(w),
            ..PathStroke::default()
        }),
    }
}

/// A bracket around something that goes `half` up and down from the height of a minus sign.
pub(super) fn bracket(
    sign: &str,
    half: i32,
    style: Style,
    color: Color,
    glyph: impl Fn(&str) -> Piece,
) -> Piece {
    let em = f64::from(style.em());
    if half <= style.of(48) {
        return glyph(sign);
    }
    let h = f64::from(half) + em * 0.04;
    let axis = f64::from(style.axis());
    let thick = em * 0.055;
    let mirrored = matches!(sign, ")" | "]" | "}" | "⟩" | "⌉" | "⌋");
    let shape = match sign {
        "]" => "[",
        ")" => "(",
        "}" => "{",
        "⟩" => "⟨",
        "⌉" => "⌈",
        "⌋" => "⌊",
        other => other,
    };
    let (w, steps, stroke) = match shape {
        "(" => {
            let w = (em * 0.26 + h * 0.05).min(em * 0.5);
            let (out, inner) = (w * 0.12, w * 0.12 + thick * 1.7);
            let steps = vec![
                Step::Move(w, -h),
                Step::Cubic([w * 0.45, -h * 0.78, out, -h * 0.4, out, 0.0]),
                Step::Cubic([out, h * 0.4, w * 0.45, h * 0.78, w, h]),
                Step::Cubic([w * 0.6, h * 0.74, inner, h * 0.38, inner, 0.0]),
                Step::Cubic([inner, -h * 0.38, w * 0.6, -h * 0.74, w, -h]),
                Step::Close,
            ];
            (w, steps, None)
        }
        "{" => {
            let w = em * 0.42;
            let (mid, r) = (w * 0.5, (em * 0.4).min(h * 0.5));
            let steps = vec![
                Step::Move(w * 0.95, -h),
                Step::Cubic([w * 0.62, -h, mid, -h + r * 0.35, mid, -h + r]),
                Step::Line(mid, -r),
                Step::Cubic([mid, -r * 0.4, mid * 0.8, 0.0, w * 0.08, 0.0]),
                Step::Cubic([mid * 0.8, 0.0, mid, r * 0.4, mid, r]),
                Step::Line(mid, h - r),
                Step::Cubic([mid, h - r * 0.35, w * 0.62, h, w * 0.95, h]),
            ];
            (w, steps, Some(thick * 1.15))
        }
        "[" | "⌈" | "⌊" => {
            let w = em * 0.3;
            let x = w * 0.35;
            let mut steps = Vec::new();
            if shape == "⌊" {
                steps.push(Step::Move(x, -h));
            } else {
                steps.extend([Step::Move(w * 0.95, -h), Step::Line(x, -h)]);
            }
            steps.push(Step::Line(x, h));
            if shape != "⌈" {
                steps.push(Step::Line(w * 0.95, h));
            }
            (w, steps, Some(thick))
        }
        "⟨" => {
            let w = (em * 0.25 + h * 0.08).min(em * 0.5);
            let steps = vec![
                Step::Move(w * 0.9, -h),
                Step::Line(w * 0.2, 0.0),
                Step::Line(w * 0.9, h),
            ];
            (w, steps, Some(thick))
        }
        "|" | "∣" | "│" | "‖" | "∥" => {
            let double = matches!(shape, "‖" | "∥");
            let w = em * if double { 0.36 } else { 0.22 };
            let bars = if double { vec![0.3, 0.7] } else { vec![0.5] };
            let steps = bars
                .into_iter()
                .flat_map(|x| [Step::Move(w * x, -h), Step::Line(w * x, h)])
                .collect();
            (w, steps, Some(thick))
        }
        "/" | "\\" => {
            let w = em * 0.4;
            let up = if shape == "/" { -h } else { h };
            let steps = vec![Step::Move(w * 0.1, -up), Step::Line(w * 0.9, up)];
            (w, steps, Some(thick))
        }
        _ => return glyph(sign),
    };
    let place = |x: f64, y: f64| (if mirrored { w - x } else { x }, y - axis);
    let steps = steps.into_iter().map(|s| s.map(place)).collect();
    Piece {
        width: w.round() as i32,
        ascent: (h + axis) as i32,
        descent: (h - axis) as i32,
        commands: vec![path(steps, stroke, color)],
        rows: Vec::new(),
    }
}

/// An accent over something `wide`. Its lower end is the baseline.
pub(super) fn accent(
    mark: &str,
    wide: i32,
    style: Style,
    color: Color,
    glyph: impl Fn(&str) -> Piece,
) -> Piece {
    let em = f64::from(style.em());
    let thick = em * 0.05;
    let own = f64::from(wide);
    let stretched = own.clamp(em * 0.3, em * 2.5);
    let dot = |x: f64| {
        let (r, k) = (em * 0.055, em * 0.055 * 0.552);
        let y = -r;
        vec![
            Step::Move(x + r, y),
            Step::Cubic([x + r, y + k, x + k, y + r, x, y + r]),
            Step::Cubic([x - k, y + r, x - r, y + k, x - r, y]),
            Step::Cubic([x - r, y - k, x - k, y - r, x, y - r]),
            Step::Cubic([x + k, y - r, x + r, y - k, x + r, y]),
            Step::Close,
        ]
    };
    let c = mark.chars().next().unwrap_or(' ');
    let (w, h, steps, stroke) = match c {
        '\u{302}' | '\u{30c}' | '^' | 'ˆ' | 'ˇ' => {
            let (w, h) = (stretched, em * 0.15);
            let (end, tip) = if matches!(c, '\u{30c}' | 'ˇ') {
                (-h, 0.0)
            } else {
                (0.0, -h)
            };
            let steps = vec![
                Step::Move(0.0, end),
                Step::Line(w * 0.5, tip),
                Step::Line(w, end),
            ];
            (w, h, steps, Some(thick))
        }
        '\u{303}' | '~' | '˜' => {
            let (w, h) = (stretched.max(em * 0.4), em * 0.13);
            let steps = vec![
                Step::Move(0.0, 0.0),
                Step::Cubic([w * 0.2, -h * 1.9, w * 0.45, -h, w * 0.5, -h * 0.5]),
                Step::Cubic([w * 0.6, 0.0, w * 0.8, h * 0.4, w, -h]),
            ];
            (w, h, steps, Some(thick))
        }
        '\u{305}' | '\u{304}' | '¯' => {
            let w = own.max(em * 0.35);
            let steps = vec![Step::Move(0.0, 0.0), Step::Line(w, 0.0)];
            (w, em * 0.06, steps, Some(thick))
        }
        '\u{307}' | '\u{308}' | '\u{20db}' | '˙' | '¨' => {
            let count = match c {
                '\u{307}' | '˙' => 1,
                '\u{308}' | '¨' => 2,
                _ => 3,
            };
            let gap = em * 0.2;
            let w = gap * f64::from(count);
            let at = |n: i32| dot(gap * (f64::from(n) + 0.5));
            let steps = (0..count).flat_map(at).collect();
            (w, em * 0.12, steps, None)
        }
        '\u{301}' | '\u{300}' | '´' | '`' => {
            let (w, h) = (em * 0.18, em * 0.17);
            let steps = if matches!(c, '\u{301}' | '´') {
                vec![Step::Move(0.0, 0.0), Step::Line(w, -h)]
            } else {
                vec![Step::Move(0.0, -h), Step::Line(w, 0.0)]
            };
            (w, h, steps, Some(thick * 1.3))
        }
        '\u{306}' | '˘' => {
            let (w, h) = (stretched.min(em * 0.5), em * 0.14);
            let steps = vec![
                Step::Move(0.0, -h),
                Step::Cubic([w * 0.2, h * 0.3, w * 0.8, h * 0.3, w, -h]),
            ];
            (w, h, steps, Some(thick))
        }
        '\u{20d7}' | '\u{20d6}' | '\u{20e1}' | '\u{20d1}' | '\u{20d0}' | '→' | '←' | '↔' => {
            let w = own.max(em * 0.45);
            let steps = arrow(c, w, em);
            (w, em * 0.2, steps, Some(thick))
        }
        _ => {
            // As the letter itself; it stands on the line as it does over a letter.
            let mut piece = glyph(mark);
            piece.ascent = style.of(20);
            piece.descent = 0;
            return piece;
        }
    };
    Piece {
        width: w.round() as i32,
        ascent: h.round() as i32,
        descent: 0,
        commands: vec![path(steps, stroke, color)],
        rows: Vec::new(),
    }
}

/// An arrow as wide as asked for with its line a little over the baseline.
fn arrow(c: char, w: f64, em: f64) -> Vec<Step> {
    let head = em * 0.1;
    let y = -head;
    let mut steps = vec![Step::Move(0.0, y), Step::Line(w, y)];
    let right = !matches!(c, '\u{20d6}' | '\u{20d0}' | '←' | '⇐');
    let left = !matches!(c, '\u{20d7}' | '\u{20d1}' | '→' | '⇒');
    let half = matches!(c, '\u{20d0}' | '\u{20d1}');
    for (on, tip, back) in [(right, w, w - head), (left, 0.0, head)] {
        if on {
            steps.extend([Step::Move(back, y - head), Step::Line(tip, y)]);
            if !half {
                steps.push(Step::Line(back, y + head));
            }
        }
    }
    steps
}

/// A brace, bracket or arrow over or under something `wide`.
pub(super) fn over_brace(
    mark: &str,
    wide: i32,
    style: Style,
    color: Color,
    glyph: impl Fn(&str) -> Piece,
) -> Piece {
    let em = f64::from(style.em());
    let thick = em * 0.05;
    let w = f64::from(wide).max(em * 0.6);
    let c = mark.chars().next().unwrap_or(' ');
    // Drawn for above; `0` is next to what it belongs to.
    let (h, steps) = match c {
        '⏞' | '⏟' => {
            let h = em * 0.26;
            let (mid, r) = (h * 0.5, (em * 0.3).min(w * 0.24));
            let steps = vec![
                Step::Move(0.0, 0.0),
                Step::Cubic([0.0, -mid * 0.7, r * 0.3, -mid, r, -mid]),
                Step::Line(w * 0.5 - r, -mid),
                Step::Cubic([w * 0.5 - r * 0.4, -mid, w * 0.5, -mid * 1.3, w * 0.5, -h]),
                Step::Cubic([
                    w * 0.5,
                    -mid * 1.3,
                    w * 0.5 + r * 0.4,
                    -mid,
                    w * 0.5 + r,
                    -mid,
                ]),
                Step::Line(w - r, -mid),
                Step::Cubic([w - r * 0.3, -mid, w, -mid * 0.7, w, 0.0]),
            ];
            (h, steps)
        }
        '⏜' | '⏝' => {
            let h = em * 0.2;
            let steps = vec![
                Step::Move(0.0, 0.0),
                Step::Cubic([w * 0.25, -h * 1.3, w * 0.75, -h * 1.3, w, 0.0]),
            ];
            (h, steps)
        }
        '⎴' | '⎵' => {
            let h = em * 0.14;
            let steps = vec![
                Step::Move(0.0, 0.0),
                Step::Line(0.0, -h),
                Step::Line(w, -h),
                Step::Line(w, 0.0),
            ];
            (h, steps)
        }
        '→' | '←' | '↔' => (em * 0.2, arrow(c, w, em)),
        '⇒' | '⇐' | '⇔' => {
            let gap = em * 0.08;
            let mut steps = arrow(c, w, em);
            // A second line; the head is around both.
            steps[0] = Step::Move(0.0, -em * 0.1 - gap * 0.5);
            steps[1] = Step::Line(w - gap, -em * 0.1 - gap * 0.5);
            steps.push(Step::Move(0.0, -em * 0.1 + gap * 0.5));
            steps.push(Step::Line(w - gap, -em * 0.1 + gap * 0.5));
            (em * 0.2, steps)
        }
        _ => return glyph(mark),
    };
    let under = matches!(c, '⏟' | '⏝' | '⎵');
    let turned = |x: f64, y: f64| (x, if under { -y } else { y });
    let steps = steps.into_iter().map(|s| s.map(turned)).collect();
    let h = h.round() as i32;
    Piece {
        width: w.round() as i32,
        ascent: if under { 0 } else { h },
        descent: if under { h } else { 0 },
        commands: vec![path(steps, Some(thick), color)],
        rows: Vec::new(),
    }
}
