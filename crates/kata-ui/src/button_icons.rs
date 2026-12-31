//! The icons on buttons: small SVG files, see `assets/icons/README.md`.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use kata_layout::{DrawCommand, Paint, PathOp, PathStroke};
use kata_primitives::Color;
use kata_render::UiDrawCmd;

/// One unit of the 20 x 20 view box, in the units of drawings.
const UNIT: f32 = 9_525.0;

#[derive(Copy, Clone, Debug, PartialEq)]
enum Ink {
    /// The colour of the text next to it.
    Text,
    Accent,
    /// The colour a button stands for, or this one.
    Own(Color),
    Fixed(Color),
}

#[derive(Clone, Debug)]
struct Part {
    path: Vec<PathOp>,
    ink: Ink,
    /// `None` fills it.
    stroke: Option<f32>,
    round_ends: bool,
    opacity: f32,
}

#[derive(Copy, Clone, Debug)]
pub(crate) struct IconColors {
    pub text: Color,
    pub accent: Color,
    /// What a button for a colour stands for.
    pub own: Option<Color>,
}

macro_rules! icons {
    ($($name:literal)*) => {
        const FILES: &[(&str, &str)] =
            &[$(($name, include_str!(concat!("../assets/icons/", $name, ".svg"))),)*];
    };
}

include!("button_icon_names.rs");

static ICONS: LazyLock<BTreeMap<&str, Vec<Part>>> =
    LazyLock::new(|| FILES.iter().map(|(n, svg)| (*n, read_svg(svg))).collect());

#[cfg(test)]
pub(crate) fn is_icon(name: &str) -> bool {
    ICONS.contains_key(name)
}

/// Draws an icon around a point. An unknown name draws nothing.
pub(crate) fn draw_svg_icon(
    cmds: &mut Vec<UiDrawCmd>,
    name: &str,
    (cx, cy): (f32, f32),
    size: f32,
    colors: IconColors,
) {
    let Some(parts) = ICONS.get(name) else {
        return;
    };
    let commands = parts.iter().map(|part| {
        let color = match part.ink {
            Ink::Text => colors.text,
            Ink::Accent => colors.accent,
            Ink::Own(color) => colors.own.unwrap_or(color),
            Ink::Fixed(color) => color,
        };
        let a = (f32::from(color.a) * part.opacity).round() as u8;
        DrawCommand::DrawPath {
            path: part.path.clone(),
            paint: Paint::Solid(Color { a, ..color }),
            stroke: part.stroke.map(|w| PathStroke {
                width: (w * UNIT) as i32,
                dash: Vec::new(),
                round: part.round_ends,
            }),
        }
    });
    cmds.push(UiDrawCmd::Drawing {
        x: cx - size * 0.5,
        y: cy - size * 0.5,
        dpi: 96.0 * size / 20.0,
        commands: commands.collect(),
    });
}

// ----------------------------------------------------------------------------------------- reading

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(at) = tag[from..].find(name) {
        let start = from + at;
        let rest = &tag[start + name.len()..];
        let own_word = tag[..start].ends_with(char::is_whitespace);
        if own_word && let Some(value) = rest.strip_prefix("=\"") {
            return value.split('"').next();
        }
        from = start + name.len();
    }
    None
}

fn read_svg(svg: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    for tag in svg.split('<').skip(1) {
        let tag = tag.split('>').next().unwrap_or_default();
        let number = |name: &str| {
            let value = attribute(tag, name).and_then(|v| v.parse::<f32>().ok());
            value.unwrap_or(0.0)
        };
        let mut pen = Pen::default();
        match tag.split_whitespace().next() {
            Some("path") => pen.read(attribute(tag, "d").unwrap_or_default()),
            Some("circle") => {
                let r = number("r");
                pen.oval(number("cx"), number("cy"), r, r);
            }
            Some("ellipse") => pen.oval(number("cx"), number("cy"), number("rx"), number("ry")),
            Some("rect") => {
                let place = [number("x"), number("y"), number("width"), number("height")];
                pen.rect(place, number("rx"));
            }
            _ => continue,
        }
        if attribute(tag, "transform").is_some_and(|t| t.contains("scale(-1 1)")) {
            pen.mirror();
        }
        let class = attribute(tag, "class").unwrap_or_default();
        let ink = |name: &str, usual: &str| {
            let value = attribute(tag, name).unwrap_or(usual);
            let color = Color::from_hex(value.trim_start_matches('#'));
            match (value, class, color) {
                ("none", ..) => None,
                (_, "accent", _) if value != "currentColor" => Some(Ink::Accent),
                (_, "fixed", Some(color)) => Some(Ink::Own(color)),
                (_, _, Some(color)) if color != Color::BLACK => Some(Ink::Fixed(color)),
                _ => Some(Ink::Text),
            }
        };
        let opacity = |name: &str| {
            let value = attribute(tag, name).and_then(|v| v.parse().ok());
            value.unwrap_or(1.0)
        };
        if let Some(ink) = ink("fill", "currentColor") {
            parts.push(Part {
                path: pen.path.clone(),
                ink,
                stroke: None,
                round_ends: false,
                opacity: opacity("fill-opacity"),
            });
        }
        if let Some(ink) = ink("stroke", "none") {
            let width = attribute(tag, "stroke-width").and_then(|w| w.parse().ok());
            parts.push(Part {
                path: pen.path,
                ink,
                stroke: Some(width.unwrap_or(1.0)),
                round_ends: attribute(tag, "stroke-linecap") == Some("round"),
                opacity: opacity("stroke-opacity"),
            });
        }
    }
    parts
}

fn place(x: f32, y: f32) -> [i32; 2] {
    [(x * UNIT) as i32, (y * UNIT) as i32]
}

/// Follows the path of an SVG file.
#[derive(Default)]
struct Pen {
    path: Vec<PathOp>,
    at: (f32, f32),
    start: (f32, f32),
}

impl Pen {
    fn go(&mut self, x: f32, y: f32) {
        self.path.push(PathOp::Move(place(x, y)));
        (self.at, self.start) = ((x, y), (x, y));
    }

    fn line(&mut self, x: f32, y: f32) {
        self.path.push(PathOp::Line(place(x, y)));
        self.at = (x, y);
    }

    fn curve(&mut self, a: (f32, f32), b: (f32, f32), to: (f32, f32)) {
        let ([ax, ay], [bx, by], [x, y]) = (place(a.0, a.1), place(b.0, b.1), place(to.0, to.1));
        self.path.push(PathOp::Cubic([ax, ay, bx, by, x, y]));
        self.at = to;
    }

    fn close(&mut self) {
        self.path.push(PathOp::Close);
        self.at = self.start;
    }

    fn oval(&mut self, cx: f32, cy: f32, rx: f32, ry: f32) {
        self.go(cx + rx, cy);
        self.arc(rx, ry, 0.0, false, true, (cx - rx, cy));
        self.arc(rx, ry, 0.0, false, true, (cx + rx, cy));
        self.close();
    }

    fn rect(&mut self, [x, y, w, h]: [f32; 4], r: f32) {
        let r = r.min(w / 2.0).min(h / 2.0);
        self.go(x + r, y);
        for (to, corner) in [
            ((x + w - r, y), (x + w, y + r)),
            ((x + w, y + h - r), (x + w - r, y + h)),
            ((x + r, y + h), (x, y + h - r)),
            ((x, y + r), (x + r, y)),
        ] {
            self.line(to.0, to.1);
            if r > 0.0 {
                self.arc(r, r, 0.0, false, true, corner);
            }
        }
        self.close();
    }

    fn mirror(&mut self) {
        let width = (20.0 * UNIT) as i32;
        for op in &mut self.path {
            match op {
                PathOp::Move([x, _]) | PathOp::Line([x, _]) => *x = width - *x,
                PathOp::Cubic([a, _, b, _, c, _]) => {
                    for x in [a, b, c] {
                        *x = width - *x;
                    }
                }
                PathOp::Close => {}
            }
        }
    }

    /// An arc of an ellipse, as curves of at most a quarter turn.
    fn arc(&mut self, rx: f32, ry: f32, turn: f32, large: bool, sweep: bool, to: (f32, f32)) {
        let from = self.at;
        let (mut rx, mut ry) = (rx.abs(), ry.abs());
        if rx == 0.0 || ry == 0.0 || from == to {
            self.line(to.0, to.1);
            return;
        }
        let (sin, cos) = turn.to_radians().sin_cos();
        let (dx, dy) = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
        let (px, py) = (cos * dx + sin * dy, cos * dy - sin * dx);
        let reach = (px / rx).powi(2) + (py / ry).powi(2);
        if reach > 1.0 {
            rx *= reach.sqrt();
            ry *= reach.sqrt();
        }
        let below = (rx * py).powi(2) + (ry * px).powi(2);
        let k = (((rx * ry).powi(2) - below) / below).max(0.0).sqrt();
        let k = if large == sweep { -k } else { k };
        let (mx, my) = (k * rx * py / ry, -k * ry * px / rx);
        let cx = cos * mx - sin * my + f32::midpoint(from.0, to.0);
        let cy = sin * mx + cos * my + f32::midpoint(from.1, to.1);
        let first = ((py - my) / ry).atan2((px - mx) / rx);
        let last = ((-py - my) / ry).atan2((-px - mx) / rx);
        let mut span = last - first;
        if sweep && span < 0.0 {
            span += std::f32::consts::TAU;
        } else if !sweep && span > 0.0 {
            span -= std::f32::consts::TAU;
        }
        let steps = (span.abs() / std::f32::consts::FRAC_PI_2 - 0.001)
            .ceil()
            .max(1.0);
        let step = span / steps;
        let k = 4.0 / 3.0 * (step / 4.0).tan();
        let spot = |x: f32, y: f32| {
            let (x, y) = (x * rx, y * ry);
            (cos * x - sin * y + cx, sin * x + cos * y + cy)
        };
        for n in 0..steps as u32 {
            let (a, b) = (first + step * n as f32, first + step * (n + 1) as f32);
            let ((sa, ca), (sb, cb)) = (a.sin_cos(), b.sin_cos());
            self.curve(
                spot(ca - k * sa, sa + k * ca),
                spot(cb + k * sb, sb - k * cb),
                spot(cb, sb),
            );
        }
        self.at = to;
    }

    fn read(&mut self, d: &str) {
        let mut words = Words { rest: d };
        let mut verb = 'M';
        loop {
            if let Some(next) = words.verb() {
                verb = next;
                if matches!(verb, 'Z' | 'z') {
                    self.close();
                    continue;
                }
            }
            let relative = verb.is_ascii_lowercase();
            let base = if relative { self.at } else { (0.0, 0.0) };
            let mut spot = || Some((words.number()? + base.0, words.number()? + base.1));
            let done = match verb.to_ascii_uppercase() {
                'M' => spot().map(|p| {
                    self.go(p.0, p.1);
                    verb = if relative { 'l' } else { 'L' };
                }),
                'L' => spot().map(|p| self.line(p.0, p.1)),
                'H' => words.number().map(|x| self.line(x + base.0, self.at.1)),
                'V' => words.number().map(|y| self.line(self.at.0, y + base.1)),
                'C' => (|| {
                    let (a, b, to) = (spot()?, spot()?, spot()?);
                    self.curve(a, b, to);
                    Some(())
                })(),
                'Q' => (|| {
                    let (c, to, from) = (spot()?, spot()?, self.at);
                    let near = |p: (f32, f32)| {
                        (p.0 + (c.0 - p.0) * 2.0 / 3.0, p.1 + (c.1 - p.1) * 2.0 / 3.0)
                    };
                    self.curve(near(from), near(to), to);
                    Some(())
                })(),
                'A' => (|| {
                    let (rx, ry, turn) = (words.number()?, words.number()?, words.number()?);
                    let (large, sweep) = (words.flag()?, words.flag()?);
                    let to = (words.number()? + base.0, words.number()? + base.1);
                    self.arc(rx, ry, turn, large, sweep, to);
                    Some(())
                })(),
                _ => None,
            };
            if done.is_none() {
                return;
            }
        }
    }
}

struct Words<'a> {
    rest: &'a str,
}

impl Words<'_> {
    fn skip(&mut self) {
        let is_gap = |c: char| c.is_whitespace() || c == ',';
        self.rest = self.rest.trim_start_matches(is_gap);
    }

    fn verb(&mut self) -> Option<char> {
        self.skip();
        let first = self.rest.chars().next().filter(char::is_ascii_alphabetic)?;
        self.rest = &self.rest[1..];
        Some(first)
    }

    fn number(&mut self) -> Option<f32> {
        self.skip();
        let mut dot = false;
        let end = self.rest.char_indices().find(|(n, c)| match c {
            '0'..='9' => false,
            '-' | '+' => *n > 0,
            '.' => std::mem::replace(&mut dot, true),
            _ => true,
        });
        let (word, rest) = self.rest.split_at(end.map_or(self.rest.len(), |(n, _)| n));
        self.rest = rest;
        word.parse().ok()
    }

    /// `0` or `1`, which may stand right before the next number.
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let first = self
            .rest
            .chars()
            .next()
            .filter(|c| matches!(c, '0' | '1'))?;
        self.rest = &self.rest[1..];
        Some(first == '1')
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_inside_its_box() {
        for (name, parts) in ICONS.iter() {
            assert!(!parts.is_empty(), "{name} is empty");
            let far = (21.0 * UNIT) as i32;
            for part in parts {
                assert!(part.path.len() > 1, "{name}: a path was not read");
                let inside = |v: &i32| (-far / 20..=far).contains(v);
                for op in &part.path {
                    let fits = match op {
                        PathOp::Move(p) | PathOp::Line(p) => p.iter().all(inside),
                        PathOp::Cubic(p) => p.iter().all(inside),
                        PathOp::Close => true,
                    };
                    assert!(fits, "{name}: {op:?}");
                }
            }
        }
    }

    #[test]
    fn arcs_end_where_they_should() {
        let mut pen = Pen::default();
        pen.read("M10 5a5 5 0 1 1-.01 0zm2 0h3v2");
        assert!((pen.at.0 - 15.0).abs() < 0.01 && (pen.at.1 - 7.0).abs() < 0.01);
        // Three quarters of a turn or more are at least three curves.
        let curves = pen.path.iter().filter(|p| matches!(p, PathOp::Cubic(_)));
        assert_eq!(curves.count(), 4);
    }
}
