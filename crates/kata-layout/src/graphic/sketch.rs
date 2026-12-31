//! Lines, areas and words in points on the page.

use kata_model::shape::{Fill, Line, Tone};
use kata_model::{ObjectTransform, Theme};
use kata_primitives::{Color, HalfPt, RectTwip, Twip};

use crate::display::{DrawCommand, Paint, PathStroke, PositionedGlyph};
use crate::fonts::{FontDatabase, FontId};
use crate::geometry::{Outline, Shade, Step};
use crate::objects::{emit_line, paint_of, to_ops};

pub(crate) const EMU: f64 = 12_700.0;

/// Which part of a text is at the given place.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Hold {
    Start,
    Middle,
    End,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Ink {
    pub size: f64,
    pub bold: bool,
    pub color: Color,
}

/// A font, and whether it is bold and italic
pub(crate) type Face = (FontId, bool, bool);

pub(crate) struct Sketch<'a> {
    pub theme: &'a Theme,
    pub fonts: &'a FontDatabase,
    pub out: Vec<DrawCommand>,
}

fn twip(v: f64) -> Twip {
    Twip((v * 20.0).round().clamp(-2e9, 2e9) as i32)
}

pub(crate) fn rect_steps([x, y, w, h]: [f64; 4]) -> Vec<Step> {
    vec![
        Step::Move(x, y),
        Step::Line(x + w, y),
        Step::Line(x + w, y + h),
        Step::Line(x, y + h),
        Step::Close,
    ]
}

impl<'a> Sketch<'a> {
    pub fn new(theme: &'a Theme, fonts: &'a FontDatabase) -> Self {
        Self {
            theme,
            fonts,
            out: Vec::new(),
        }
    }

    fn font(&self, bold: bool) -> FontId {
        self.fonts
            .resolve_font(&self.theme.fonts.minor_latin, bold, false)
    }

    pub fn color(&self, tone: &Tone) -> Color {
        tone.resolve(self.theme)
    }

    pub fn paint(&mut self, steps: &[Step], paint: Paint) {
        let steps: Vec<Step> = steps
            .iter()
            .map(|s| s.map(|x, y| (x * EMU, y * EMU)))
            .collect();
        self.out.push(DrawCommand::DrawPath {
            path: to_ops(&steps),
            paint,
            stroke: None,
        });
    }

    pub fn fill(&mut self, steps: &[Step], color: Color) {
        self.paint(steps, Paint::Solid(color));
    }

    /// Fills an area in the way of a shape. `frame` is what a gradient reaches over.
    pub fn fill_with(&mut self, steps: &[Step], fill: &Fill, frame: [f64; 4]) {
        let frame = frame.map(|v| v * EMU);
        if let Some(paint) = paint_of(fill, self.theme, frame, Shade::Same) {
            self.paint(steps, paint);
        }
    }

    pub fn stroke(&mut self, steps: &[Step], width: f64, color: Color) {
        let stroke = PathStroke {
            width: (width * EMU).round() as i32,
            ..PathStroke::default()
        };
        self.stroke_with(steps, stroke, color);
    }

    pub fn outline(&mut self, steps: &[Step], line: &Line) {
        let steps: Vec<Step> = steps
            .iter()
            .map(|s| s.map(|x, y| (x * EMU, y * EMU)))
            .collect();
        emit_line(&steps, line, self.theme, &mut self.out);
    }

    fn stroke_with(&mut self, steps: &[Step], stroke: PathStroke, color: Color) {
        let steps: Vec<Step> = steps
            .iter()
            .map(|s| s.map(|x, y| (x * EMU, y * EMU)))
            .collect();
        self.out.push(DrawCommand::DrawPath {
            path: to_ops(&steps),
            paint: Paint::Solid(color),
            stroke: Some(stroke),
        });
    }

    pub fn line(&mut self, from: (f64, f64), to: (f64, f64), width: f64, color: Color) {
        self.stroke(
            &[Step::Move(from.0, from.1), Step::Line(to.0, to.1)],
            width,
            color,
        );
    }

    /// A round mark.
    pub fn dot(&mut self, (x, y): (f64, f64), radius: f64, color: Color) {
        let steps = Outline::ellipse(radius * 2.0, radius * 2.0);
        let steps: Vec<Step> = steps
            .iter()
            .map(|s| s.map(|a, b| (a + x - radius, b + y - radius)))
            .collect();
        self.fill(&steps, color);
    }

    fn half_points(size: f64) -> HalfPt {
        HalfPt((size * 2.0).round().clamp(2.0, 3000.0) as u16)
    }

    pub fn width(&self, text: &str, size: f64, bold: bool) -> f64 {
        self.width_in((self.font(bold), bold, false), text, size)
    }

    /// The font of this name; also whether it is bold and italic.
    pub fn face(&self, name: &str, bold: bool, italic: bool) -> Face {
        (self.fonts.resolve_font(name, bold, italic), bold, italic)
    }

    pub fn width_in(&self, (font, bold, italic): Face, text: &str, size: f64) -> f64 {
        let size = Self::half_points(size);
        let wide = |c| {
            self.fonts
                .measure_char_with_fallback(font, bold, italic, size, c)
                .2
        };
        text.chars().map(|c| f64::from(wide(c).0)).sum::<f64>() / 20.0
    }

    /// How far letters reach up and down from their line.
    pub fn reach(&self, size: f64, bold: bool) -> (f64, f64) {
        let metrics = self
            .fonts
            .line_metrics_twips(self.font(bold), Self::half_points(size));
        (f64::from(metrics.0.0) / 20.0, f64::from(metrics.1.0) / 20.0)
    }

    /// Writes one line of text with its middle at this height.
    pub fn write(&mut self, text: &str, (x, y): (f64, f64), hold: Hold, ink: Ink) {
        let wide = self.width(text, ink.size, ink.bold);
        let x = match hold {
            Hold::Start => x,
            Hold::Middle => x - wide / 2.0,
            Hold::End => x - wide,
        };
        let (up, down) = self.reach(ink.size, ink.bold);
        self.put(text, x, y + (up - down) / 2.0, ink);
    }

    fn put(&mut self, text: &str, x: f64, baseline: f64, ink: Ink) {
        self.put_in(
            (self.font(ink.bold), ink.bold, false),
            text,
            (x, baseline),
            ink,
        );
    }

    /// Writes one line of text in this font, from here on.
    pub fn put_in(
        &mut self,
        (font, bold, italic): Face,
        text: &str,
        (x, baseline): (f64, f64),
        ink: Ink,
    ) {
        let size = Self::half_points(ink.size);
        let mut at = twip(x);
        let mut run: Option<(FontId, Twip, String, Vec<PositionedGlyph>)> = None;
        let mut done = Vec::new();
        for c in text.chars() {
            let (own, glyph_id, advance) = self
                .fonts
                .measure_char_with_fallback(font, bold, italic, size, c);
            if run.as_ref().is_some_and(|r| r.0 != own) {
                done.extend(run.take());
            }
            let (_, start, text, glyphs) =
                run.get_or_insert_with(|| (own, at, String::new(), Vec::new()));
            glyphs.push(PositionedGlyph {
                glyph_id,
                x_offset: at - *start,
                y_offset: Twip::ZERO,
                advance,
                byte_start: text.len(),
                byte_end: text.len() + c.len_utf8(),
            });
            text.push(c);
            at += advance;
        }
        done.extend(run);
        for (font_id, origin_x, text, glyphs) in done {
            self.out.push(DrawCommand::DrawGlyphRun {
                scale: 100,
                font_id,
                font_size: size,
                origin_x,
                baseline_y: twip(baseline),
                color: ink.color,
                text,
                glyphs,
                shaped: Vec::new(),
            });
        }
    }

    /// Writes one line of text turned about its middle, which is at this place.
    pub fn write_turned(&mut self, text: &str, (x, y): (f64, f64), degrees: f64, ink: Ink) {
        self.out.push(DrawCommand::PushTransform {
            frame: RectTwip::new(twip(x - 50.0), twip(y - 50.0), Twip(2000), Twip(2000)),
            transform: ObjectTransform::default().with_degrees(degrees),
        });
        self.write(text, (x, y), Hold::Middle, ink);
        self.out.push(DrawCommand::PopTransform);
    }

    /// Splits a text into lines that fit. A word that is too long gets a line of its own.
    pub fn wrap(&self, text: &str, room: f64, size: f64, bold: bool) -> Vec<String> {
        let mut lines = Vec::new();
        for part in text.split(['\n', '\u{b}']) {
            let mut line = String::new();
            for word in part.split_whitespace() {
                let longer = if line.is_empty() {
                    word.to_string()
                } else {
                    format!("{line} {word}")
                };
                if !line.is_empty() && self.width(&longer, size, bold) > room {
                    lines.push(std::mem::replace(&mut line, word.to_string()));
                } else {
                    line = longer;
                }
            }
            lines.push(line);
        }
        lines
    }

    /// The text, cut off with dots if there is no room for it.
    pub fn fitted(&self, text: &str, room: f64, size: f64, bold: bool) -> String {
        if self.width(text, size, bold) <= room {
            return text.to_string();
        }
        let mut short = text.to_string();
        while short.pop().is_some() {
            let cut = format!("{}\u{2026}", short.trim_end());
            if self.width(&cut, size, bold) <= room {
                return cut;
            }
        }
        String::new()
    }
}
