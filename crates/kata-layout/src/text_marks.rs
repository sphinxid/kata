//! What is drawn around letters: lines below and through them, boxes, shading and stress marks.

use kata_model::{BorderStyle, EmphasisMark, ResolvedBorder, ResolvedRunProps, UnderlineStyle};
use kata_primitives::{Color, RectTwip, Twip};

use crate::display::{DrawCommand, Paint, PathOp, PathStroke};
use crate::paragraph::{LineSpan, script_size};

const EMU: i32 = 635;

fn at(x: Twip, y: Twip) -> [i32; 2] {
    let emu = |v: Twip| v.0.saturating_mul(EMU);
    [emu(x), emu(y)]
}

fn stroke(out: &mut Vec<DrawCommand>, path: Vec<PathOp>, color: Color, wide: i32, dash: &[i32]) {
    out.push(DrawCommand::DrawPath {
        path,
        paint: Paint::Solid(color),
        stroke: Some(PathStroke {
            width: wide * EMU,
            dash: dash.iter().map(|d| d * EMU).collect(),
            round: false,
        }),
    });
}

/// A line from one side to the other: wide, dashed or dotted.
fn plain(
    out: &mut Vec<DrawCommand>,
    (x0, x1): (Twip, Twip),
    y: Twip,
    width: i32,
    color: Color,
    (dashed, dotted): (bool, bool),
) {
    out.push(DrawCommand::StrokeLine {
        x0,
        y0: y,
        x1,
        y1: y,
        width: Twip(width),
        dashed,
        dotted,
        color,
    });
}

fn wave(
    out: &mut Vec<DrawCommand>,
    (x0, x1): (Twip, Twip),
    y: Twip,
    wide: i32,
    size: i32,
    color: Color,
) {
    let mut path = vec![PathOp::Move(at(x0, y))];
    // Waves start at whole steps of the page, so that they go on over several pieces of text.
    let half = size * 2;
    let mut from = x0.0;
    while from < x1.0 {
        let step = from.div_euclid(half);
        let to = ((step + 1) * half).min(x1.0);
        let tip = if step % 2 == 0 {
            y.0 - size
        } else {
            y.0 + size
        };
        let middle = Twip(from.midpoint(to));
        let ([mx, my], [x, y]) = (at(middle, Twip(tip)), at(Twip(to), y));
        path.push(PathOp::Cubic([mx, my, mx, my, x, y]));
        from = to;
    }
    stroke(out, path, color, wide, &[]);
}

/// The parts of a span that have letters, for lines that leave out the room between words.
fn words(span: &LineSpan, origin: Twip) -> Vec<(Twip, Twip)> {
    let mut parts: Vec<(Twip, Twip)> = Vec::new();
    for (glyph, letter) in span.glyphs.iter().zip(span.text.chars()) {
        if letter.is_whitespace() {
            continue;
        }
        let start = origin + glyph.x_offset;
        let end = start + glyph.advance;
        match parts.last_mut() {
            Some(last) if last.1 == start => last.1 = end,
            _ => parts.push((start, end)),
        }
    }
    parts
}

pub(crate) fn draw_underline(
    span: &LineSpan,
    origin: Twip,
    baseline: Twip,
    out: &mut Vec<DrawCommand>,
) {
    use UnderlineStyle as U;
    let props = &span.props;
    let color = props.underline_color;
    let whole = (origin, origin + span.width);
    let y = baseline + Twip(25);
    let mut dashes = |wide: i32, dash: &[i32]| {
        let path = vec![PathOp::Move(at(whole.0, y)), PathOp::Line(at(whole.1, y))];
        stroke(out, path, color, wide, dash);
    };
    match props.underline {
        U::None => {}
        U::DottedHeavy => dashes(25, &[25, 25]),
        U::DashedHeavy => dashes(25, &[80, 40]),
        U::LongDash => dashes(12, &[160, 60]),
        U::LongDashHeavy => dashes(25, &[160, 60]),
        U::DotDash => dashes(12, &[80, 35, 15, 35]),
        U::DotDashHeavy => dashes(25, &[80, 35, 25, 35]),
        U::DotDotDash => dashes(12, &[80, 35, 15, 35, 15, 35]),
        U::DotDotDashHeavy => dashes(25, &[80, 35, 25, 35, 25, 35]),
        U::Words => {
            for part in words(span, origin) {
                plain(out, part, y, 12, color, (false, false));
            }
        }
        U::Thick => plain(out, whole, y, 25, color, (false, false)),
        U::Single => plain(out, whole, y, 12, color, (false, false)),
        U::Dashed => plain(out, whole, y, 12, color, (true, false)),
        U::Dotted => plain(out, whole, y, 12, color, (false, true)),
        U::Double => {
            plain(out, whole, y, 12, color, (false, false));
            plain(out, whole, y + Twip(24), 12, color, (false, false));
        }
        U::Wave => wave(out, whole, y + Twip(12), 10, 18, color),
        U::WaveHeavy => wave(out, whole, y + Twip(12), 22, 18, color),
        U::WaveDouble => {
            wave(out, whole, y + Twip(5), 9, 14, color);
            wave(out, whole, y + Twip(35), 9, 14, color);
        }
    }
}

pub(crate) fn draw_strike(
    span: &LineSpan,
    origin: Twip,
    baseline: Twip,
    out: &mut Vec<DrawCommand>,
) {
    let props = &span.props;
    if !props.strike && !props.double_strike {
        return;
    }
    let y = baseline - Twip(props.size.to_twip().0 * 28 / 100);
    let whole = (origin, origin + span.width);
    plain(out, whole, y, 12, props.color, (false, false));
    if props.double_strike {
        plain(out, whole, y + Twip(24), 12, props.color, (false, false));
    }
}

fn dot(center: (i32, i32), radius: i32) -> Vec<PathOp> {
    let (x, y) = center;
    let k = radius * 552 / 1000;
    let r = radius;
    vec![
        PathOp::Move([x + r, y]),
        PathOp::Cubic([x + r, y + k, x + k, y + r, x, y + r]),
        PathOp::Cubic([x - k, y + r, x - r, y + k, x - r, y]),
        PathOp::Cubic([x - r, y - k, x - k, y - r, x, y - r]),
        PathOp::Cubic([x + k, y - r, x + r, y - k, x + r, y]),
        PathOp::Close,
    ]
}

/// Marks above or below every letter.
pub(crate) fn draw_emphasis(
    span: &LineSpan,
    origin: Twip,
    baseline: Twip,
    out: &mut Vec<DrawCommand>,
) {
    let mark = span.props.emphasis;
    if mark == EmphasisMark::None {
        return;
    }
    let size = script_size(&span.props).to_twip().0;
    let radius = (size * EMU / 16).max(1);
    let y = match mark {
        EmphasisMark::UnderDot => baseline.0 + size / 5,
        _ => baseline.0 - size * 95 / 100,
    };
    let mut path = Vec::new();
    for (glyph, letter) in span.glyphs.iter().zip(span.text.chars()) {
        if letter.is_whitespace() || letter.is_control() {
            continue;
        }
        let x = origin.0 + glyph.x_offset.0 + glyph.advance.0 / 2;
        let center = (x * EMU, y * EMU);
        path.extend(dot(center, radius));
        if mark == EmphasisMark::Comma {
            let (x, y, r) = (center.0, center.1, radius);
            path.extend([
                PathOp::Move([x + r, y]),
                PathOp::Cubic([x + r, y + r, x + r / 2, y + 2 * r, x - r / 2, y + 2 * r]),
                PathOp::Line([x, y]),
                PathOp::Close,
            ]);
        }
    }
    if path.is_empty() {
        return;
    }
    let ring = PathStroke {
        width: (radius / 3).max(1),
        dash: Vec::new(),
        round: false,
    };
    out.push(DrawCommand::DrawPath {
        path,
        paint: Paint::Solid(span.props.color),
        stroke: (mark == EmphasisMark::Circle).then_some(ring),
    });
}

/// The shading behind a span and the box around it. Neighbours with the same box share it.
pub(crate) fn draw_box(
    spans: &[LineSpan],
    n: usize,
    origin: Twip,
    (top, height): (Twip, Twip),
    out: &mut Vec<DrawCommand>,
) {
    let span = &spans[n];
    if let Some(color) = span.props.shading {
        out.push(DrawCommand::FillRect {
            rect: RectTwip::new(origin, top, span.width, height),
            color,
        });
    }
    let Some(border) = span.props.border else {
        return;
    };
    let same = |other: Option<&LineSpan>| other.is_some_and(|s| s.props.border == Some(border));
    let first = !same(n.checked_sub(1).and_then(|n| spans.get(n)));
    let last = !same(spans.get(n + 1));
    let (x0, x1, bottom) = (origin, origin + span.width, top + height);
    let mut edge = |from, to| draw_border_line(border, from, to, out);
    edge((x0, top), (x1, top));
    edge((x0, bottom), (x1, bottom));
    if first {
        edge((x0, top), (x0, bottom));
    }
    if last {
        edge((x1, top), (x1, bottom));
    }
}

fn draw_border_line(
    border: ResolvedBorder,
    from: (Twip, Twip),
    to: (Twip, Twip),
    out: &mut Vec<DrawCommand>,
) {
    let width = (i32::from(border.width.0) * 20 / 8).max(5);
    let width = if border.style == BorderStyle::Thick {
        width.max(20)
    } else {
        width
    };
    let mut line = |by: i32| {
        let by = Twip(by);
        let (dx, dy) = if from.0 == to.0 {
            (by, Twip::ZERO)
        } else {
            (Twip::ZERO, by)
        };
        out.push(DrawCommand::StrokeLine {
            x0: from.0 + dx,
            y0: from.1 + dy,
            x1: to.0 + dx,
            y1: to.1 + dy,
            width: Twip(width),
            dashed: border.style == BorderStyle::Dashed,
            dotted: border.style == BorderStyle::Dotted,
            color: border.color,
        });
    };
    if border.style == BorderStyle::Double {
        line(-width);
        line(width);
    } else {
        line(0);
    }
}

/// Raised, sunken, hollow and shadowed letters. `outline` starts at the origin.
pub(crate) fn draw_relief(
    props: &ResolvedRunProps,
    outline: &[PathOp],
    origin: (Twip, Twip),
    out: &mut Vec<DrawCommand>,
) -> bool {
    if outline.is_empty() || !(props.emboss || props.engrave || props.outline || props.shadow) {
        return false;
    }
    let size = script_size(props).to_twip().0;
    let far = (size * EMU / 24).clamp(EMU * 6, EMU * 40);
    let [ox, oy] = at(origin.0, origin.1);
    let moved = |by: i32| -> Vec<PathOp> {
        let (x, y) = (ox + by, oy + by);
        let step = |op: &PathOp| match *op {
            PathOp::Move([a, b]) => PathOp::Move([a + x, b + y]),
            PathOp::Line([a, b]) => PathOp::Line([a + x, b + y]),
            PathOp::Cubic([a, b, c, d, e, f]) => {
                PathOp::Cubic([a + x, b + y, c + x, d + y, e + x, f + y])
            }
            PathOp::Close => PathOp::Close,
        };
        outline.iter().map(step).collect()
    };
    let mut fill = |by: i32, color: Color| {
        out.push(DrawCommand::DrawPath {
            path: moved(by),
            paint: Paint::Solid(color),
            stroke: None,
        });
    };
    let (dark, light) = (Color::rgb(0x80, 0x80, 0x80), Color::rgb(0xD9, 0xD9, 0xD9));
    // Black letters turn white, as only their edges show.
    let own = if props.color == Color::BLACK && (props.emboss || props.engrave) {
        Color::WHITE
    } else {
        props.color
    };
    if props.emboss {
        fill(-far / 2, light);
        fill(far, dark);
    } else if props.engrave {
        fill(-far / 2, dark);
        fill(far, light);
    } else if props.shadow {
        fill(far, Color::rgb(0xA6, 0xA6, 0xA6));
    }
    if props.outline {
        fill(0, Color::WHITE);
        stroke(out, moved(0), props.color, (size / 40).max(4), &[]);
    } else {
        fill(0, own);
    }
    true
}
