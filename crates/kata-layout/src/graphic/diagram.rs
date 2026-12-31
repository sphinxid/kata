//! Draws the shapes of a diagram.

use kata_model::ObjectTransform;
use kata_model::graphic::{Diagram, DiagramShape};
use kata_primitives::{RectTwip, Twip};

use super::sketch::{EMU, Hold, Ink, Sketch};
use crate::display::DrawCommand;
use crate::geometry::{Step, outline};
use crate::objects::paint_of;

pub(super) fn draw(s: &mut Sketch<'_>, diagram: &Diagram, frame: [f64; 4]) {
    let size = [frame[2], frame[3]].map(|v| (v * EMU).round() as i64);
    for shape in diagram.shapes(s.theme, size) {
        draw_shape(s, &shape, (frame[0], frame[1]));
    }
}

fn draw_shape(s: &mut Sketch<'_>, shape: &DiagramShape, (left, top): (f64, f64)) {
    let [x, y, w, h] = shape.frame.map(|v| v as f64 / EMU);
    let (x, y) = (left + x, top + y);
    let made = outline(&shape.geometry, w * EMU, h * EMU);
    let turn = (f64::from(shape.turn) / 60_000.0).to_radians();
    let (sin, cos) = turn.sin_cos();
    let place = |a: f64, b: f64| {
        let (mut a, mut b) = (a / EMU - w / 2.0, b / EMU - h / 2.0);
        if shape.flip[0] {
            a = -a;
        }
        if shape.flip[1] {
            b = -b;
        }
        (
            x + w / 2.0 + a * cos - b * sin,
            y + h / 2.0 + a * sin + b * cos,
        )
    };
    for path in &made.paths {
        let steps: Vec<Step> = path.steps.iter().map(|step| step.map(place)).collect();
        let whole = [x, y, w, h].map(|v| v * EMU);
        if let Some(paint) = paint_of(&shape.fill, s.theme, whole, path.shade) {
            s.paint(&steps, paint);
        }
        if let Some(line) = shape.line.as_ref().filter(|_| path.stroked) {
            s.outline(&steps, line);
        }
    }
    if shape.text.is_empty() {
        return;
    }
    let room = shape.room.map_or_else(
        || {
            let [l, t, r, b] = made.text.map(|v| v / EMU);
            [x + l, y + t, r - l, b - t]
        },
        |room| {
            let [a, b, w, h] = room.map(|v| v as f64 / EMU);
            [left + a, top + b, w, h]
        },
    );
    if shape.text_turn == 0 {
        write(s, shape, room);
        return;
    }
    let [x, y, w, h] = room.map(|v| Twip((v * 20.0).round() as i32));
    s.out.push(DrawCommand::PushTransform {
        frame: RectTwip::new(x, y, w, h),
        transform: ObjectTransform::default().with_degrees(f64::from(shape.text_turn) / 60_000.0),
    });
    write(s, shape, room);
    s.out.push(DrawCommand::PopTransform);
}

struct Row {
    text: String,
    bullet: bool,
    /// How far in, from the left.
    lead: f64,
    ink: Ink,
}

fn write(s: &mut Sketch<'_>, shape: &DiagramShape, [x, y, w, h]: [f64; 4]) {
    let first = shape
        .text
        .first()
        .map_or(10.0, |t| f64::from(t.size) / 100.0);
    let pad = first * 0.15;
    let mut rows: Vec<Row> = Vec::new();
    for line in &shape.text {
        let size = f64::from(line.size) / 100.0;
        let lead = size * 0.9 * f64::from(line.bullet);
        let ink = Ink {
            size,
            bold: line.bold,
            color: s.color(&line.tone),
        };
        let room = (w - pad * 2.0 - lead).max(size);
        let parts = s.wrap(&line.text, room, size, line.bold);
        for (n, text) in parts.into_iter().enumerate() {
            rows.push(Row {
                text,
                bullet: line.bullet > 0 && n == 0,
                lead,
                ink,
            });
        }
    }
    let high = |row: &Row| row.ink.size * 1.1;
    let sum: f64 = rows.iter().map(high).sum();
    let mut at = if shape.from_top {
        y + pad
    } else {
        y + (h - sum) / 2.0
    };
    for row in rows {
        let middle = at + high(&row) / 2.0;
        at += high(&row);
        // Headings above a list start where the list does.
        if row.lead > 0.0 || shape.from_top {
            let start = x + pad + row.lead;
            if row.bullet {
                let radius = row.ink.size * 0.11;
                s.dot((start - row.ink.size * 0.5, middle), radius, row.ink.color);
            }
            s.write(&row.text, (start, middle), Hold::Start, row.ink);
        } else {
            s.write(&row.text, (x + w / 2.0, middle), Hold::Middle, row.ink);
        }
    }
}

/// Which entry is at this place of a diagram in this frame.
pub fn diagram_entry_at(
    diagram: &Diagram,
    theme: &kata_model::Theme,
    frame: RectTwip,
    (x, y): (Twip, Twip),
) -> Option<usize> {
    let emu = |v: Twip| i64::from(v.0) * 635;
    let (x, y) = (emu(x - frame.x), emu(y - frame.y));
    let shapes = diagram.shapes(theme, [emu(frame.width), emu(frame.height)]);
    let hit = |s: &&DiagramShape| {
        let [a, b, w, h] = s.frame;
        s.node.is_some() && x >= a && x <= a + w && y >= b && y <= b + h
    };
    shapes.iter().rev().find(hit)?.node
}

/// The frame of an entry, to show that it is chosen.
pub fn diagram_entry_frame(
    diagram: &Diagram,
    theme: &kata_model::Theme,
    frame: RectTwip,
    node: usize,
) -> Option<RectTwip> {
    let emu = |v: Twip| i64::from(v.0) * 635;
    let twip = |v: i64| Twip((v / 635) as i32);
    let shapes = diagram.shapes(theme, [emu(frame.width), emu(frame.height)]);
    let [x, y, w, h] = shapes.iter().find(|s| s.node == Some(node))?.frame;
    Some(RectTwip::new(
        frame.x + twip(x),
        frame.y + twip(y),
        twip(w),
        twip(h),
    ))
}
