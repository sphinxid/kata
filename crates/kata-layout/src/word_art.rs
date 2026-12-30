//! Text bent into a shape (`WordArt` transforms).

use kata_model::{Document, TextEffects};
use kata_primitives::{Color, HalfPt, Twip};

use crate::display::DrawCommand;
use crate::fonts::FontDatabase;
use crate::geometry::Step;
use crate::objects::{EMU_PER_TWIP, PlacedText, emit_art};
use crate::paragraph::glyph_outlines;
use crate::soft::to_steps;

/// Every transform with the name Word shows for it.
pub const WARPS: [(&str, &str); 36] = [
    ("textPlain", "Square"),
    ("textArchUp", "Arch"),
    ("textArchDown", "Arch Down"),
    ("textCircle", "Circle"),
    ("textButton", "Button"),
    ("textArchUpPour", "Arch, Bold"),
    ("textArchDownPour", "Arch Down, Bold"),
    ("textCirclePour", "Circle, Bold"),
    ("textStop", "Stop"),
    ("textTriangle", "Triangle Up"),
    ("textTriangleInverted", "Triangle Down"),
    ("textChevron", "Chevron Up"),
    ("textChevronInverted", "Chevron Down"),
    ("textRingInside", "Ring Inside"),
    ("textRingOutside", "Ring Outside"),
    ("textCurveUp", "Curve Up"),
    ("textCurveDown", "Curve Down"),
    ("textCanUp", "Can Up"),
    ("textCanDown", "Can Down"),
    ("textWave1", "Wave"),
    ("textWave2", "Wave Down"),
    ("textDoubleWave1", "Double Wave"),
    ("textWave4", "Double Wave Down"),
    ("textInflate", "Inflate"),
    ("textDeflate", "Deflate"),
    ("textInflateBottom", "Inflate Bottom"),
    ("textDeflateBottom", "Deflate Bottom"),
    ("textInflateTop", "Inflate Top"),
    ("textDeflateTop", "Deflate Top"),
    ("textDeflateInflate", "Deflate Inflate"),
    ("textFadeRight", "Fade Right"),
    ("textFadeLeft", "Fade Left"),
    ("textFadeUp", "Fade Up"),
    ("textFadeDown", "Fade Down"),
    ("textSlantUp", "Slant Up"),
    ("textSlantDown", "Slant Down"),
];

/// Where a point of the text goes: both from `0` to `1`, from the left and from the top.
fn warp(name: &str, u: f64, v: f64) -> (f64, f64) {
    use std::f64::consts::PI;
    let bow = (PI * u).sin();
    let tent = 1.0 - (2.0 * u - 1.0).abs();
    let wave = (2.0 * PI * u).sin();
    let double = (4.0 * PI * u).sin();
    // Curves for the top and the bottom of the text, with straight lines between them.
    let (top, bottom) = match name {
        "textStop" => {
            let side = ((2.0 * u - 1.0).abs() * 3.0 - 2.0).max(0.0) * 0.25;
            (side, 1.0 - side)
        }
        "textTriangle" => (0.6 * (1.0 - tent), 1.0),
        "textTriangleInverted" => (0.0, 1.0 - 0.6 * (1.0 - tent)),
        "textChevron" => (0.35 * (1.0 - tent), 1.0 - 0.35 * tent),
        "textChevronInverted" => (0.35 * tent, 1.0 - 0.35 * (1.0 - tent)),
        "textRingInside" => (0.3 * (1.0 - bow), 1.0 - 0.3 * (1.0 - bow)),
        "textRingOutside" => (0.3 * bow, 1.0 - 0.3 * bow),
        "textCurveUp" => (
            0.45 * (1.0 - u) * (1.0 - 0.4 * bow),
            1.0 - 0.3 * u - 0.15 * bow,
        ),
        "textCurveDown" => (
            0.45 * u * (1.0 - 0.4 * bow),
            1.0 - 0.3 * (1.0 - u) - 0.15 * bow,
        ),
        "textCanUp" => (0.25 * (1.0 - bow), 1.0 - 0.25 * bow),
        "textCanDown" => (0.25 * bow, 0.75 + 0.25 * bow),
        "textWave1" => (0.14 - 0.14 * wave, 0.86 - 0.14 * wave),
        "textWave2" => (0.14 + 0.14 * wave, 0.86 + 0.14 * wave),
        "textDoubleWave1" => (0.08 - 0.08 * double, 0.92 - 0.08 * double),
        "textWave4" => (0.08 + 0.08 * double, 0.92 + 0.08 * double),
        "textInflate" => (0.2 * (1.0 - bow), 1.0 - 0.2 * (1.0 - bow)),
        "textDeflate" => (0.2 * bow, 1.0 - 0.2 * bow),
        "textInflateBottom" => (0.0, 0.65 + 0.35 * bow),
        "textDeflateBottom" => (0.0, 1.0 - 0.4 * bow),
        "textInflateTop" => (0.35 * (1.0 - bow), 1.0),
        "textDeflateTop" => (0.4 * bow, 1.0),
        "textDeflateInflate" => {
            // The line in the middle bends up, the outer edges stay.
            let bent = v + 0.25 * bow * (PI * v).sin();
            return (u, bent);
        }
        "textFadeRight" => (0.33 * u, 1.0 - 0.33 * u),
        "textFadeLeft" => (0.33 * (1.0 - u), 1.0 - 0.33 * (1.0 - u)),
        "textSlantUp" => (0.45 * (1.0 - u), 1.0 - 0.45 * u),
        "textSlantDown" => (0.45 * u, 1.0 - 0.45 * (1.0 - u)),
        "textFadeUp" | "textFadeDown" => {
            let narrow = 0.33 * if name == "textFadeUp" { 1.0 - v } else { v };
            return (narrow + u * (1.0 - 2.0 * narrow), v);
        }
        _ => (0.0, 1.0),
    };
    (u, top + v * (bottom - top))
}

/// A band between two ellipses that text fills: start and swing in degrees, and whether letters
/// stand on the outside.
fn band(name: &str) -> Option<(f64, f64, bool)> {
    Some(match name {
        "textArchUpPour" => (180.0, 180.0, true),
        "textArchDownPour" => (180.0, -180.0, false),
        "textCirclePour" => (180.0, 359.0, true),
        _ => return None,
    })
}

/// The line that text of its own size stands on. Points come with their distance from the start.
struct Track(Vec<(f64, f64, f64)>);

/// Pieces a line is measured in.
const PARTS: u32 = 180;

impl Track {
    /// For a row of some rows. A button has text above, across and below.
    fn of(name: &str, row: usize, rows: usize, [x, y, w, h]: [f64; 4]) -> Option<Self> {
        let (start, swing): (f64, f64) = match name {
            "textArchUp" => (180.0, 180.0),
            "textArchDown" => (180.0, -180.0),
            "textCircle" => (180.0, 359.9),
            "textButton" if row == 0 => (180.0, 180.0),
            "textButton" if row + 1 == rows && rows > 2 => (180.0, -180.0),
            "textButton" => (0.0, 0.0),
            _ => return None,
        };
        let mut points: Vec<(f64, f64, f64)> = Vec::new();
        for n in 0..=PARTS {
            let share = f64::from(n) / f64::from(PARTS);
            let (px, py) = if swing == 0.0 {
                (x + w * share, y + h / 2.0)
            } else {
                let (sin, cos) = (start + swing * share).to_radians().sin_cos();
                (x + w / 2.0 * (1.0 + cos), y + h / 2.0 * (1.0 + sin))
            };
            let far = points
                .last()
                .map_or(0.0, |(a, b, far)| far + (px - a).hypot(py - b));
            points.push((px, py, far));
        }
        Some(Self(points))
    }

    fn length(&self) -> f64 {
        self.0.last().map_or(0.0, |p| p.2)
    }

    /// The point some way along the line and above it.
    fn at(&self, along: f64, above: f64) -> (f64, f64) {
        let last = self.0.len() - 1;
        let next = self.0.partition_point(|p| p.2 < along).clamp(1, last);
        let ((ax, ay, a), (bx, by, b)) = (self.0[next - 1], self.0[next]);
        let long = (b - a).max(1e-6);
        let (dx, dy) = ((bx - ax) / long, (by - ay) / long);
        let on = along - a;
        (ax + dx * on + dy * above, ay + dy * on - dx * above)
    }
}

struct Row {
    /// Outlines from the start of the baseline.
    letters: Vec<(Vec<Step>, Color, Option<Box<TextEffects>>)>,
    left: f64,
    width: f64,
    ascent: f64,
    height: f64,
}

/// The outlines of each letter and its middle. Parts above each other, such as the dot of an i,
/// belong together.
fn letters_of(steps: &[Step]) -> Vec<(Vec<Step>, f64)> {
    let mut found: Vec<(Vec<Step>, f64, f64)> = Vec::new();
    for part in steps.chunk_by(|_, next| !matches!(next, Step::Move(..))) {
        let ends = part.iter().filter_map(|s| match s {
            Step::Move(x, _) | Step::Line(x, _) | Step::Cubic([.., x, _]) => Some(*x),
            Step::Close => None,
        });
        let (from, to) = ends.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
        let same = found
            .last_mut()
            .filter(|(_, a, b)| to.min(*b) - from.max(*a) > 0.5 * (to - from).min(*b - *a));
        if let Some((letter, a, b)) = same {
            letter.extend_from_slice(part);
            (*a, *b) = (a.min(from), b.max(to));
        } else {
            found.push((part.to_vec(), from, to));
        }
    }
    let middle = |(letter, a, b): (Vec<Step>, f64, f64)| (letter, f64::midpoint(a, b));
    found.into_iter().map(middle).collect()
}

/// Splits long lines so that they can be bent.
fn finer(steps: &[Step], longest: f64) -> Vec<Step> {
    let mut out = Vec::new();
    let (mut pen, mut start) = ((0.0, 0.0), (0.0, 0.0));
    for step in steps {
        let to = match *step {
            Step::Move(x, y) => {
                start = (x, y);
                pen = start;
                out.push(*step);
                continue;
            }
            Step::Cubic([.., x, y]) => {
                pen = (x, y);
                out.push(*step);
                continue;
            }
            Step::Line(x, y) => (x, y),
            Step::Close => start,
        };
        let parts = ((to.0 - pen.0).hypot(to.1 - pen.1) / longest)
            .ceil()
            .clamp(1.0, 64.0);
        for n in 1..=parts as u32 {
            let t = f64::from(n) / parts;
            out.push(Step::Line(
                pen.0 + (to.0 - pen.0) * t,
                pen.1 + (to.1 - pen.1) * t,
            ));
        }
        pen = to;
        if *step == Step::Close {
            out.push(Step::Close);
        }
    }
    out
}

pub(crate) fn emit(
    doc: &Document,
    fonts: &FontDatabase,
    name: &str,
    text: &PlacedText,
    out: &mut Vec<DrawCommand>,
) {
    let mut rows = Vec::new();
    for placed in &text.lines {
        let mut row = Row {
            letters: Vec::new(),
            left: f64::MAX,
            width: 0.0,
            ascent: 0.0,
            height: 0.0,
        };
        let mut right = f64::MIN;
        let visible = |s: &&crate::LineSpan| s.is_tab_leader.is_none();
        for span in placed.line.spans.iter().filter(visible) {
            let x = f64::from(span.x.0) * EMU_PER_TWIP;
            let steps = to_steps(&glyph_outlines(fonts, span));
            let steps: Vec<Step> = steps.iter().map(|s| s.map(|a, b| (a + x, b))).collect();
            if !span.text.trim().is_empty() {
                row.left = row.left.min(x);
                right = right.max(x + f64::from(span.width.0) * EMU_PER_TWIP);
            }
            let size: HalfPt = span.props.size;
            let (ascent, descent, _) = fonts.line_metrics_twips(span.font_id, size);
            row.ascent = row.ascent.max(f64::from(ascent.0) * EMU_PER_TWIP * 0.86);
            let height = f64::from(ascent.0 + descent.0.abs()) * EMU_PER_TWIP;
            row.height = row.height.max(height * 0.92);
            let art = span.props.effects.clone();
            row.letters.push((steps, span.props.color, art));
        }
        if right > row.left {
            row.width = right - row.left;
            rows.push(row);
        }
    }
    emit_rows(&doc.theme, name, &rows, text.frame, out);
}

fn emit_rows(
    theme: &kata_model::Theme,
    name: &str,
    rows: &[Row],
    frame: kata_primitives::RectTwip,
    out: &mut Vec<DrawCommand>,
) {
    let total: f64 = rows.iter().map(|r| r.height).sum();
    if total <= 0.0 {
        return;
    }
    let [x, y, w, h] =
        [frame.x, frame.y, frame.width, frame.height].map(|v| f64::from(v.0) * EMU_PER_TWIP);
    let mut above = 0.0;
    for (n, row) in rows.iter().enumerate() {
        let along = band(name);
        let track = Track::of(name, n, rows.len(), [x, y, w, h]);
        let place = |px: f64, py: f64| {
            if let Some(track) = &track {
                let fit = (track.length() / row.width).min(1.0);
                // Rows keep the alignment they have in the box.
                let inset = 91_440.0;
                let before = (row.left - x - inset).max(0.0);
                let after = (x + w - inset - row.left - row.width).max(0.0);
                let share = match before + after {
                    _ if name == "textCircle" => 0.0,
                    free if free < 1.0 => 0.5,
                    free => before / free,
                };
                let start = (track.length() - row.width * fit) * share;
                let raised = if name == "textButton" {
                    0.0
                } else {
                    total - above - row.height
                };
                return track.at(start + (px - row.left) * fit, (raised - py) * fit);
            }
            let u = (px - row.left) / row.width;
            let v = (above + py + row.ascent) / total;
            if let Some((start, swing, outside)) = along {
                let angle = (start + swing * u).to_radians();
                let far = 1.0 - 0.5 * if outside { v } else { 1.0 - v };
                return (
                    x + w / 2.0 * (1.0 + far * angle.cos()),
                    y + h / 2.0 * (1.0 + far * angle.sin()),
                );
            }
            let (u, v) = warp(name, u, v);
            (x + u * w, y + v * h)
        };
        let baseline = place(row.left + row.width / 2.0, 0.0).1;
        for (steps, color, art) in &row.letters {
            let bent: Vec<Step> = if track.is_some() {
                // Letters on a line turn with it but are not bent.
                let mut turned = Vec::with_capacity(steps.len());
                for (letter, middle) in letters_of(steps) {
                    let (ox, oy) = place(middle, 0.0);
                    let (ux, uy) = place(middle, -1.0);
                    let (ux, uy) = (ox - ux, oy - uy);
                    turned.extend(letter.iter().map(|s| {
                        s.map(|px, py| {
                            let on = px - middle;
                            (ox + ux * py + uy * on, oy + uy * py - ux * on)
                        })
                    }));
                }
                turned
            } else {
                let fine = finer(steps, row.width / 60.0);
                fine.iter().map(|s| s.map(place)).collect()
            };
            let art = art.as_deref().cloned().unwrap_or_default();
            emit_art(theme, &bent, &art, *color, ([x, y, w, h], baseline), out);
        }
        above += row.height;
    }
}

/// Some letters with effects in the middle of a frame, for menus.
pub fn sample(
    theme: &kata_model::Theme,
    fonts: &FontDatabase,
    text: &str,
    art: &TextEffects,
    color: Color,
    frame: kata_primitives::RectTwip,
) -> Vec<DrawCommand> {
    let (steps, width) = outlines(fonts, text, 1000.0);
    let [x, y, w, h] =
        [frame.x, frame.y, frame.width, frame.height].map(|v| f64::from(v.0) * EMU_PER_TWIP);
    let scale = (w / width).min(h) / 1000.0 * 1.05;
    let (left, base) = (x + (w - width * scale * 1000.0) / 2.0, y + h * 0.82);
    let steps: Vec<Step> = steps
        .iter()
        .map(|s| s.map(|a, b| (left + a * scale * 1000.0, base + b * scale * 1000.0)))
        .collect();
    let mut out = Vec::new();
    emit_art(theme, &steps, art, color, ([x, y, w, h], base), &mut out);
    out
}

/// Letters bent by a transform, for menus.
pub fn warped_sample(
    fonts: &FontDatabase,
    name: &str,
    text: &str,
    color: Color,
    frame: kata_primitives::RectTwip,
) -> Vec<DrawCommand> {
    // Curves need a few more letters to show.
    let text = text.repeat(match name {
        "textArchUp" | "textArchDown" | "textButton" => 2,
        "textCircle" => 4,
        _ => 1,
    });
    let (steps, width) = outlines(fonts, &text, 1000.0);
    // Only text on a line keeps its size; everything else fills the frame.
    let high = f64::from(frame.height.0) * EMU_PER_TWIP;
    let (size, above, below, count) = match name {
        "textArchUp" => (0.38, 0.3, 0.0, 1),
        "textArchDown" => (0.38, 0.0, 0.1, 1),
        "textCircle" => (0.24, 0.2, 0.2, 1),
        "textButton" => (0.24, 0.18, 0.0, 3),
        _ => (0.4, 0.0, 0.0, 1),
    };
    let part = |share: f64| Twip((f64::from(frame.height.0) * share) as i32);
    let mut frame = frame;
    frame.y += part(above);
    frame.height -= part(above + below);
    let size = high * size;
    let left = f64::from(frame.x.0) * EMU_PER_TWIP
        + (f64::from(frame.width.0) * EMU_PER_TWIP - width * size) / 2.0;
    let row = || Row {
        letters: vec![(
            steps
                .iter()
                .map(|s| s.map(|x, y| (left + x * size, y * size)))
                .collect(),
            color,
            None,
        )],
        left,
        width: width * size,
        ascent: 0.75 * size,
        height: size,
    };
    let rows: Vec<Row> = (0..count).map(|_| row()).collect();
    let mut out = Vec::new();
    emit_rows(&kata_model::Theme::default(), name, &rows, frame, &mut out);
    out
}

/// Outlines of text of size one and its width.
fn outlines(fonts: &FontDatabase, text: &str, size: f64) -> (Vec<Step>, f64) {
    let font = fonts.resolve_font("Liberation Sans", true, false);
    let mut pen = 0.0;
    let mut steps = Vec::new();
    for c in text.chars() {
        let (glyph, advance) = fonts.measure_char(font, HalfPt(200), c);
        let shape = fonts.glyph_outline(font, glyph, size);
        steps.extend(
            shape
                .iter()
                .map(|s| s.map(|x, y| (pen + x / size, y / size))),
        );
        pen += f64::from(advance.0) / 2000.0;
    }
    (steps, pen.max(0.01))
}
