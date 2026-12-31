//! Readings above words and characters in a circle or another shape.

use kata_model::ResolvedRunProps;
use kata_model::combined::{Combined, ENCLOSURES, Reading, ReadingAlign};
use kata_primitives::{HalfPt, Twip};

use crate::display::{DrawCommand, Paint, PathOp, PathStroke, PositionedGlyph};
use crate::fonts::{FontDatabase, FontId};
use crate::math::{LaidOutMathBox, translate_commands};

struct Line {
    width: Twip,
    commands: Vec<DrawCommand>,
}

/// One line of text from the origin on, with `extra` room after every character.
fn line(
    text: &str,
    fonts: &FontDatabase,
    font: FontId,
    props: &ResolvedRunProps,
    size: HalfPt,
    extra: Twip,
) -> Line {
    let mut commands = Vec::new();
    let mut x = Twip::ZERO;
    for c in text.chars() {
        let (font_id, glyph_id, advance) =
            fonts.measure_char_with_fallback(font, props.bold, props.italic, size, c);
        commands.push(DrawCommand::DrawGlyphRun {
            scale: 100,
            font_id,
            font_size: size,
            origin_x: x,
            baseline_y: Twip::ZERO,
            color: props.color,
            text: c.to_string(),
            glyphs: vec![PositionedGlyph {
                glyph_id,
                x_offset: Twip::ZERO,
                y_offset: Twip::ZERO,
                advance,
                byte_start: 0,
                byte_end: c.len_utf8(),
            }],
            shaped: Vec::new(),
        });
        x += advance + extra;
    }
    Line { width: x, commands }
}

pub(crate) fn layout(
    combined: &Combined,
    fonts: &FontDatabase,
    font: FontId,
    props: &ResolvedRunProps,
) -> LaidOutMathBox {
    match combined {
        Combined::Reading(reading) => layout_reading(reading, fonts, font, props),
        Combined::Enclosed { shape, text } => layout_enclosed(*shape, text, fonts, font, props),
    }
}

fn layout_reading(
    reading: &Reading,
    fonts: &FontDatabase,
    font: FontId,
    props: &ResolvedRunProps,
) -> LaidOutMathBox {
    let size = HalfPt(reading.size.max(2));
    let base = line(&reading.base, fonts, font, props, props.size, Twip::ZERO);
    let above = line(&reading.text, fonts, font, props, size, Twip::ZERO);
    let width = base.width.max(above.width);
    // A short reading is spread over the word, a short word under its reading.
    let place = |own: &Line, text: &str, size: HalfPt| -> (Twip, Line) {
        let free = (width - own.width).max_zero();
        let count = text.chars().count().max(1) as i32;
        let (start, extra) = match reading.align {
            ReadingAlign::Left => (0, 0),
            ReadingAlign::Right => (free.0, 0),
            ReadingAlign::DistributeSpace => (free.0 / count / 2, free.0 / count),
            ReadingAlign::DistributeLetter if count > 1 => (0, free.0 / (count - 1)),
            ReadingAlign::DistributeLetter | ReadingAlign::Center => (free.0 / 2, 0),
        };
        (
            Twip(start),
            line(text, fonts, font, props, size, Twip(extra)),
        )
    };
    let mut commands = Vec::new();
    let (x, own) = place(&base, &reading.base, props.size);
    translate_commands(&own.commands, x, Twip::ZERO, &mut commands);
    let raise = HalfPt(reading.raise).to_twip();
    let (x, own) = place(&above, &reading.text, size);
    translate_commands(&own.commands, x, Twip::ZERO - raise, &mut commands);
    let (ascent, descent, _) = fonts.line_metrics_twips(font, props.size);
    let (top, ..) = fonts.line_metrics_twips(font, size);
    LaidOutMathBox {
        rows: Vec::new(),
        width: width.max(Twip(20)),
        ascent: ascent.max(raise + top),
        descent,
        commands,
    }
}

fn layout_enclosed(
    shape: char,
    text: &str,
    fonts: &FontDatabase,
    font: FontId,
    props: &ResolvedRunProps,
) -> LaidOutMathBox {
    let em = props.size.to_twip().0;
    let side = em * 11 / 10;
    // A triangle leaves less room for the text.
    let small = if shape == ENCLOSURES[2] { 45 } else { 62 };
    let mut size = HalfPt((i32::from(props.size.0) * small / 100).max(2) as u16);
    let mut own = line(text, fonts, font, props, size, Twip::ZERO);
    let room = side * if shape == ENCLOSURES[1] { 85 } else { 68 } / 100;
    if own.width.0 > room {
        size = HalfPt((i32::from(size.0) * room / own.width.0).max(2) as u16);
        own = line(text, fonts, font, props, size, Twip::ZERO);
    }
    let descent = em / 5;
    let top = descent - side;
    let emu = |x: i32, y: i32| [x * 635, y * 635];
    let edge = (em / 24).max(8);
    let (low, high) = (edge / 2, side - edge / 2);
    let mid = side / 2;
    let path = if shape == ENCLOSURES[0] {
        let r = f64::from(high - low) / 2.0;
        let k = (r * 0.552_284_75) as i32;
        let r = r as i32;
        let p = |x: i32, y: i32| emu(mid + x, top + mid + y);
        let arc = |a: [i32; 2], b: [i32; 2], c: [i32; 2]| {
            PathOp::Cubic([a[0], a[1], b[0], b[1], c[0], c[1]])
        };
        vec![
            PathOp::Move(p(r, 0)),
            arc(p(r, k), p(k, r), p(0, r)),
            arc(p(-k, r), p(-r, k), p(-r, 0)),
            arc(p(-r, -k), p(-k, -r), p(0, -r)),
            arc(p(k, -r), p(r, -k), p(r, 0)),
            PathOp::Close,
        ]
    } else {
        let points = if shape == ENCLOSURES[1] {
            vec![(low, low), (high, low), (high, high), (low, high)]
        } else if shape == ENCLOSURES[2] {
            vec![(mid, low), (high, high), (low, high)]
        } else {
            vec![(mid, low), (high, mid), (mid, high), (low, mid)]
        };
        let mut path: Vec<PathOp> = points
            .iter()
            .enumerate()
            .map(|(n, (x, y))| {
                let at = emu(*x, top + y);
                if n == 0 {
                    PathOp::Move(at)
                } else {
                    PathOp::Line(at)
                }
            })
            .collect();
        path.push(PathOp::Close);
        path
    };
    let mut commands = vec![DrawCommand::DrawPath {
        path,
        paint: Paint::Solid(props.color),
        stroke: Some(PathStroke {
            width: edge * 635,
            ..PathStroke::default()
        }),
    }];
    // Capitals and digits are about seven tenths of their size high.
    let height = size.to_twip().0 * 7 / 10;
    let center = if shape == ENCLOSURES[2] {
        top + side * 66 / 100
    } else {
        top + mid
    };
    let x = Twip(mid - own.width.0 / 2);
    translate_commands(&own.commands, x, Twip(center + height / 2), &mut commands);
    LaidOutMathBox {
        rows: Vec::new(),
        width: Twip(side),
        ascent: Twip(-top),
        descent: Twip(descent),
        commands,
    }
}
