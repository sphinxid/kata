//! Draws embedded files and lines to sign on.

use kata_model::ThemeColorSlot;
use kata_model::graphic::{EmbeddedObject, SignatureLine};
use kata_model::shape::Tone;
use kata_primitives::Color;

use super::sketch::{Hold, Ink, Sketch, rect_steps};
use crate::geometry::Step;

const GRID: Color = Color::rgb(0xD0, 0xD0, 0xD0);
const EDGE: Color = Color::rgb(0x8A, 0x8A, 0x8A);

fn dark(s: &Sketch<'_>) -> Color {
    s.color(&Tone::theme(ThemeColorSlot::Dark1))
}

pub(super) fn draw(s: &mut Sketch<'_>, object: &EmbeddedObject, frame: [f64; 4]) {
    if object.as_icon || object.cells.is_empty() {
        icon(s, object, frame);
    } else {
        sheet(s, object, frame);
    }
}

fn icon(s: &mut Sketch<'_>, object: &EmbeddedObject, [x, y, w, h]: [f64; 4]) {
    let tint = match object.kind() {
        "Spreadsheet" => Color::rgb(0x1D, 0x6F, 0x42),
        "Document" => Color::rgb(0x2B, 0x57, 0x9A),
        "Presentation" => Color::rgb(0xC4, 0x3E, 0x1C),
        "PDF" => Color::rgb(0xB3, 0x0B, 0x00),
        _ => Color::rgb(0x60, 0x60, 0x60),
    };
    let size = (h * 0.15).clamp(5.0, 11.0);
    let high = (h - size * 1.8).max(h * 0.4);
    let wide = high * 0.78;
    let left = x + (w - wide) / 2.0;
    let fold = high * 0.24;
    let page = [
        Step::Move(left, y + 1.0),
        Step::Line(left + wide - fold, y + 1.0),
        Step::Line(left + wide, y + fold),
        Step::Line(left + wide, y + high),
        Step::Line(left, y + high),
        Step::Close,
    ];
    s.fill(&page, Color::WHITE);
    s.stroke(&page, 0.75, EDGE);
    let corner = [
        Step::Move(left + wide - fold, y + 1.0),
        Step::Line(left + wide - fold, y + fold),
        Step::Line(left + wide, y + fold),
    ];
    s.stroke(&corner, 0.75, EDGE);
    let band = [
        left - wide * 0.12,
        y + high * 0.46,
        wide * 0.94,
        high * 0.34,
    ];
    s.fill(&rect_steps(band), tint);
    let end = object.extension().to_uppercase();
    let end = if end.is_empty() || end.len() > 5 {
        "FILE".to_string()
    } else {
        end
    };
    let ink = Ink {
        size: (high * 0.22).clamp(4.0, 24.0),
        bold: true,
        color: Color::WHITE,
    };
    let middle = (band[0] + band[2] / 2.0, band[1] + band[3] / 2.0);
    s.write(&end, middle, Hold::Middle, ink);
    let name = if object.file_name.is_empty() {
        object.kind()
    } else {
        &object.file_name
    };
    let name = s.fitted(name, w, size, false);
    let ink = Ink {
        size,
        bold: false,
        color: dark(s),
    };
    s.write(&name, (x + w / 2.0, y + h - size * 0.75), Hold::Middle, ink);
}

fn sheet(s: &mut Sketch<'_>, object: &EmbeddedObject, [x, y, w, h]: [f64; 4]) {
    let (widths, _) = object.sheet_size();
    let whole: f64 = widths.iter().sum::<f64>().max(1.0);
    let factor = w / whole;
    let row = h / object.cells.len().max(1) as f64;
    let size = (row * 0.68).min(11.0 * factor).clamp(1.0, 60.0);
    s.fill(&rect_steps([x, y, w, h]), Color::WHITE);
    let ink = Ink {
        size,
        bold: false,
        color: dark(s),
    };
    let mut at = x;
    for (col, wide) in widths.iter().enumerate() {
        let wide = wide * factor;
        for (n, cells) in object.cells.iter().enumerate() {
            let Some(text) = cells.get(col).filter(|t| !t.is_empty()) else {
                continue;
            };
            let middle = y + (n as f64 + 0.5) * row;
            let pad = size * 0.25;
            let text = s.fitted(text, wide - pad * 2.0, size, false);
            if kata_model::graphic::chart::number(&cells[col]).is_some() {
                s.write(&text, (at + wide - pad, middle), Hold::End, ink);
            } else {
                s.write(&text, (at + pad, middle), Hold::Start, ink);
            }
        }
        at += wide;
        if col + 1 < widths.len() {
            s.line((at, y), (at, y + h), 0.5, GRID);
        }
    }
    for n in 1..object.cells.len() {
        let y = y + n as f64 * row;
        s.line((x, y), (x + w, y), 0.5, GRID);
    }
    s.stroke(&rect_steps([x, y, w, h]), 0.75, EDGE);
}

pub(super) fn draw_signature(s: &mut Sketch<'_>, line: &SignatureLine, [x, y, w, h]: [f64; 4]) {
    let color = dark(s);
    let ink = |size: f64| Ink {
        size,
        bold: false,
        color,
    };
    let rule = y + h * 0.55;
    let sign = (h * 0.18).clamp(6.0, 30.0);
    s.write(
        "X",
        (x + w * 0.02, rule - sign * 0.7),
        Hold::Start,
        ink(sign),
    );
    s.line((x, rule), (x + w, rule), 0.75, color);
    let size = (h * 0.11).clamp(5.0, 14.0);
    for (n, text) in [&line.signer, &line.title].into_iter().enumerate() {
        let text = s.fitted(text, w * 0.96, size, false);
        let middle = rule + size * (0.95 + n as f64 * 1.3);
        s.write(&text, (x + w * 0.02, middle), Hold::Start, ink(size));
    }
}
