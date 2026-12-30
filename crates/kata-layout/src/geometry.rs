//! Works out the outlines of shapes: the ready-made ones and those a file describes with formulas.
//!
//! `presets.txt` holds the ready-made shapes in a small language of its own:
//!
//! ```text
//! @name adj:50000 other~5400000    adjustments as shares (/100000) or angles (/60000 degrees)
//! x = ss*pin(0,adj,0.5)            a value for later use
//! rect x x r-x b-x                 where text goes
//! handle adj x t                   where the point that changes `adj` is
//! path lighten nostroke w=10 h=10  starts another path
//! M x t L r t A rx ry start swing  steps: M L C Q as usual, Z closes
//! P x y x y ...                    a closed polygon
//! E cx cy rx ry                    an ellipse
//! S count cx cy rx ry inner        a star
//! use other flipx flipy swap       another shape, mirrored or with its axes swapped
//! ```

use std::collections::BTreeMap;
use std::sync::OnceLock;

use kata_model::shape::{CustomGeometry, Geometry, PathStep};
use kata_primitives::Color;

/// A step of an outline. Points are in the unit the size of the shape was given in.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Step {
    Move(f64, f64),
    Line(f64, f64),
    Cubic([f64; 6]),
    Close,
}

impl Step {
    #[must_use]
    pub fn map(self, f: impl Fn(f64, f64) -> (f64, f64)) -> Self {
        match self {
            Self::Move(x, y) => {
                let (x, y) = f(x, y);
                Self::Move(x, y)
            }
            Self::Line(x, y) => {
                let (x, y) = f(x, y);
                Self::Line(x, y)
            }
            Self::Cubic([a, b, c, d, x, y]) => {
                let ((a, b), (c, d), (x, y)) = (f(a, b), f(c, d), f(x, y));
                Self::Cubic([a, b, c, d, x, y])
            }
            Self::Close => Self::Close,
        }
    }
}

/// How a part of a shape is filled compared with the rest.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Shade {
    #[default]
    Same,
    None,
    Lighten,
    LightenLess,
    Darken,
    DarkenLess,
}

impl Shade {
    #[must_use]
    pub fn apply(self, color: Color) -> Color {
        let (white, share) = match self {
            Self::Same | Self::None => return color,
            Self::Lighten => (true, 0.4),
            Self::LightenLess => (true, 0.2),
            Self::Darken => (false, 0.4),
            Self::DarkenLess => (false, 0.2),
        };
        let to = if white { 255.0 } else { 0.0 };
        let mix = |c: u8| (f32::from(c) * (1.0 - share) + to * share).round() as u8;
        Color {
            r: mix(color.r),
            g: mix(color.g),
            b: mix(color.b),
            a: color.a,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OutlinePath {
    pub steps: Vec<Step>,
    pub shade: Shade,
    pub stroked: bool,
}

/// A point that changes an adjustment when it is dragged.
#[derive(Clone, Debug, PartialEq)]
pub struct Handle {
    pub adjusts: Vec<String>,
    pub x: f64,
    pub y: f64,
}

/// A shape at a certain size.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline {
    pub paths: Vec<OutlinePath>,
    /// Left, top, right and bottom of the text.
    pub text: [f64; 4],
    pub handles: Vec<Handle>,
}

impl Outline {
    pub fn rect(w: f64, h: f64) -> Self {
        let steps = vec![
            Step::Move(0.0, 0.0),
            Step::Line(w, 0.0),
            Step::Line(w, h),
            Step::Line(0.0, h),
            Step::Close,
        ];
        Self {
            paths: vec![OutlinePath {
                steps,
                shade: Shade::Same,
                stroked: true,
            }],
            text: [0.0, 0.0, w, h],
            handles: Vec::new(),
        }
    }

    pub fn ellipse(w: f64, h: f64) -> Vec<Step> {
        let mut steps = vec![Step::Move(0.0, h / 2.0)];
        arc(
            &mut steps,
            &mut (0.0, h / 2.0),
            w / 2.0,
            h / 2.0,
            180.0,
            360.0,
        );
        steps.push(Step::Close);
        steps
    }

    fn map(&mut self, f: impl Fn(f64, f64) -> (f64, f64)) {
        for path in &mut self.paths {
            for step in &mut path.steps {
                *step = step.map(&f);
            }
        }
        for handle in &mut self.handles {
            (handle.x, handle.y) = f(handle.x, handle.y);
        }
        let (x0, y0) = f(self.text[0], self.text[1]);
        let (x1, y1) = f(self.text[2], self.text[3]);
        self.text = [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)];
    }

    /// Whether a point is on the filled parts, or within `reach` of a line.
    pub fn covers(&self, x: f64, y: f64, reach: f64) -> bool {
        self.paths.iter().any(|path| {
            let mut winding = 0;
            let mut near = false;
            for line in flatten(&path.steps, reach.max(0.5)) {
                for pair in line.windows(2) {
                    let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
                    let side = (x1 - x0) * (y - y0) - (x - x0) * (y1 - y0);
                    if y0 <= y && y1 > y && side > 0.0 {
                        winding += 1;
                    } else if y1 <= y && y0 > y && side < 0.0 {
                        winding -= 1;
                    }
                    let (dx, dy) = (x1 - x0, y1 - y0);
                    let along = ((x - x0) * dx + (y - y0) * dy) / (dx * dx + dy * dy).max(1e-9);
                    let along = along.clamp(0.0, 1.0);
                    near |= (x0 + dx * along - x).hypot(y0 + dy * along - y) <= reach;
                }
            }
            (path.shade != Shade::None && winding != 0) || (path.stroked && near)
        })
    }
}

/// Turns curves into short lines. Every entry is one line without gaps.
pub fn flatten(steps: &[Step], tolerance: f64) -> Vec<Vec<(f64, f64)>> {
    let mut lines: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut pen = (0.0, 0.0);
    for step in steps {
        match *step {
            Step::Move(x, y) => {
                lines.push(vec![(x, y)]);
                pen = (x, y);
            }
            Step::Line(x, y) => {
                if let Some(line) = lines.last_mut() {
                    line.push((x, y));
                }
                pen = (x, y);
            }
            Step::Cubic([ax, ay, bx, by, x, y]) => {
                let length = (ax - pen.0).hypot(ay - pen.1)
                    + (bx - ax).hypot(by - ay)
                    + (x - bx).hypot(y - by);
                let parts = (length / tolerance.max(1e-6))
                    .sqrt()
                    .ceil()
                    .clamp(4.0, 64.0) as u32;
                if let Some(line) = lines.last_mut() {
                    for n in 1..=parts {
                        let t = f64::from(n) / f64::from(parts);
                        let u = 1.0 - t;
                        let at = |p0: f64, p1: f64, p2: f64, p3: f64| {
                            u * u * u * p0
                                + 3.0 * u * u * t * p1
                                + 3.0 * u * t * t * p2
                                + t * t * t * p3
                        };
                        line.push((at(pen.0, ax, bx, x), at(pen.1, ay, by, y)));
                    }
                }
                pen = (x, y);
            }
            Step::Close => {
                if let Some(line) = lines.last_mut()
                    && let Some(&first) = line.first()
                {
                    line.push(first);
                    pen = first;
                }
            }
        }
    }
    lines
}

/// Appends an arc as curves. Angles are in degrees, clockwise, and `parametric` angles are those of
/// a circle that was then stretched.
fn arc(steps: &mut Vec<Step>, pen: &mut (f64, f64), rx: f64, ry: f64, start: f64, swing: f64) {
    let start = start.to_radians();
    let swing = swing.clamp(-360.0, 360.0).to_radians();
    let (cx, cy) = (pen.0 - rx * start.cos(), pen.1 - ry * start.sin());
    let parts = (swing.abs() / std::f64::consts::FRAC_PI_2 - 1e-9)
        .ceil()
        .max(1.0);
    let part = swing / parts;
    let reach = 4.0 / 3.0 * (part / 4.0).tan();
    let mut from = start;
    for _ in 0..parts as u32 {
        let to = from + part;
        let end = (cx + rx * to.cos(), cy + ry * to.sin());
        steps.push(Step::Cubic([
            pen.0 - reach * rx * from.sin(),
            pen.1 + reach * ry * from.cos(),
            end.0 + reach * rx * to.sin(),
            end.1 - reach * ry * to.cos(),
            end.0,
            end.1,
        ]));
        *pen = end;
        from = to;
    }
}

/// Files give the angle at which a point is seen from the middle of an ellipse.
fn parametric(rx: f64, ry: f64, degrees: f64) -> f64 {
    let turns = (degrees / 360.0).floor() * 360.0;
    let (sin, cos) = (degrees - turns).to_radians().sin_cos();
    if rx.abs() < 1e-9 || ry.abs() < 1e-9 {
        return degrees;
    }
    let angle = (sin * rx).atan2(cos * ry).to_degrees();
    turns + angle.rem_euclid(360.0)
}

///
/// The angles belong to the grid of the path, before that is stretched to the size of the shape.
fn seen_arc(
    steps: &mut Vec<Step>,
    pen: &mut (f64, f64),
    (rx, ry): (f64, f64),
    scale: (f64, f64),
    start: f64,
    swing: f64,
) {
    let from = parametric(rx, ry, start);
    let to = if swing.abs() >= 359.999 {
        from + swing.signum() * 360.0
    } else {
        parametric(rx, ry, start + swing)
    };
    let mut swung = to - from;
    // The two conversions can end up on different sides of a full turn.
    if swing > 0.0 && swung < 0.0 {
        swung += 360.0;
    } else if swing < 0.0 && swung > 0.0 {
        swung -= 360.0;
    }
    arc(steps, pen, rx * scale.0, ry * scale.1, from, swung);
}

// ------------------------------------------------------------------------------------ expressions

type Values = BTreeMap<String, f64>;

/// Works out a formula such as `ss*pin(0,adj,0.5)`.
struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    values: &'a Values,
}

impl Reader<'_> {
    fn run(text: &str, values: &Values) -> f64 {
        let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let mut reader = Reader {
            text: compact.as_bytes(),
            at: 0,
            values,
        };
        let value = reader.sum();
        debug_assert_eq!(reader.at, reader.text.len(), "formula: {text}");
        if value.is_finite() { value } else { 0.0 }
    }

    fn eat(&mut self, c: u8) -> bool {
        let found = self.text.get(self.at) == Some(&c);
        self.at += usize::from(found);
        found
    }

    fn sum(&mut self) -> f64 {
        let mut value = self.product();
        loop {
            if self.eat(b'+') {
                value += self.product();
            } else if self.eat(b'-') {
                value -= self.product();
            } else {
                return value;
            }
        }
    }

    fn product(&mut self) -> f64 {
        let mut value = self.atom();
        loop {
            if self.eat(b'*') {
                value *= self.atom();
            } else if self.eat(b'/') {
                let by = self.atom();
                value = if by == 0.0 { 0.0 } else { value / by };
            } else {
                return value;
            }
        }
    }

    fn word(&mut self, part: impl Fn(u8) -> bool) -> String {
        let start = self.at;
        while self.text.get(self.at).is_some_and(|c| part(*c)) {
            self.at += 1;
        }
        String::from_utf8_lossy(&self.text[start..self.at]).into_owned()
    }

    fn atom(&mut self) -> f64 {
        if self.eat(b'-') {
            return -self.atom();
        }
        if self.eat(b'(') {
            let value = self.sum();
            self.eat(b')');
            return value;
        }
        if self
            .text
            .get(self.at)
            .is_some_and(|c| c.is_ascii_digit() || *c == b'.')
        {
            return self
                .word(|c| c.is_ascii_digit() || c == b'.')
                .parse()
                .unwrap_or(0.0);
        }
        let name = self.word(|c| c.is_ascii_alphanumeric() || c == b'_');
        if !self.eat(b'(') {
            debug_assert!(self.values.contains_key(&name), "unknown value: {name}");
            return self.values.get(&name).copied().unwrap_or(0.0);
        }
        let mut args = vec![self.sum()];
        while self.eat(b',') {
            args.push(self.sum());
        }
        self.eat(b')');
        let arg = |n: usize| args.get(n).copied().unwrap_or(0.0);
        let (a, b, c) = (arg(0), arg(1), arg(2));
        match name.as_str() {
            "min" => a.min(b),
            "max" => a.max(b),
            // The lower limit wins, whichever way round they are.
            "pin" => b.min(c).max(a),
            "abs" => a.abs(),
            "sqrt" => a.max(0.0).sqrt(),
            "hypot" => a.hypot(b),
            "sin" => a.to_radians().sin(),
            "cos" => a.to_radians().cos(),
            "tan" => a.to_radians().tan(),
            "atan2" => a.atan2(b).to_degrees(),
            "if" => {
                if a > 0.0 {
                    b
                } else {
                    c
                }
            }
            // A point on an ellipse, seen from its middle.
            "ex" => a * parametric(a, b, c).to_radians().cos(),
            "ey" => b * parametric(a, b, c).to_radians().sin(),
            _ => {
                debug_assert!(false, "unknown function: {name}");
                0.0
            }
        }
    }
}

// ------------------------------------------------------------------------------ ready-made shapes

struct Preset {
    /// Name, normal value and what to divide it by.
    adjust: Vec<(&'static str, i64, f64)>,
    lines: Vec<&'static str>,
}

fn presets() -> &'static BTreeMap<&'static str, Preset> {
    static PRESETS: OnceLock<BTreeMap<&'static str, Preset>> = OnceLock::new();
    PRESETS.get_or_init(|| {
        let mut all = BTreeMap::new();
        let mut current: Option<(&str, Preset)> = None;
        for line in include_str!("presets.txt").lines() {
            let line = line.trim();
            if let Some(head) = line.strip_prefix('@') {
                if let Some((name, preset)) = current.take() {
                    all.insert(name, preset);
                }
                let mut words = head.split_whitespace();
                let name = words.next().unwrap_or("");
                let adjust = words.filter_map(|word| {
                    let (name, value, by) = if let Some((name, value)) = word.split_once(':') {
                        (name, value, 100_000.0)
                    } else {
                        let (name, value) = word.split_once('~')?;
                        (name, value, 60_000.0)
                    };
                    Some((name, value.parse().ok()?, by))
                });
                let preset = Preset {
                    adjust: adjust.collect(),
                    lines: Vec::new(),
                };
                current = Some((name, preset));
            } else if !line.is_empty()
                && !line.starts_with('#')
                && let Some((_, preset)) = &mut current
            {
                preset.lines.push(line);
            }
        }
        all.extend(current);
        all
    })
}

/// Names of all ready-made shapes Kata can draw.
pub fn preset_names() -> impl Iterator<Item = &'static str> {
    presets().keys().copied()
}

pub fn is_known_preset(name: &str) -> bool {
    presets().contains_key(name)
}

/// The normal values of what can be adjusted.
pub fn preset_adjustments(name: &str) -> Vec<(String, i64)> {
    let adjust = presets().get(name).map(|p| p.adjust.as_slice());
    let adjust = adjust.unwrap_or_default().iter();
    adjust
        .map(|(name, value, _)| ((*name).to_string(), *value))
        .collect()
}

fn size_values(w: f64, h: f64) -> Values {
    let values = [
        ("w", w),
        ("h", h),
        ("l", 0.0),
        ("t", 0.0),
        ("r", w),
        ("b", h),
        ("hc", w * 0.5),
        ("vc", h * 0.5),
        ("wd2", w * 0.5),
        ("hd2", h * 0.5),
        ("ss", w.min(h)),
        ("ls", w.max(h)),
    ];
    values.map(|(name, value)| (name.to_string(), value)).into()
}

fn draw_preset(name: &str, adjust: &[(String, i64)], w: f64, h: f64, depth: u8) -> Option<Outline> {
    let preset = presets().get(name).filter(|_| depth < 4)?;
    let mut values = size_values(w, h);
    for (name, normal, by) in &preset.adjust {
        let given = adjust.iter().find(|(n, _)| n == name).map(|(_, v)| *v);
        // A file with a single adjustment may call it `adj` or `adj1`.
        let given = given.or_else(|| {
            let only = preset.adjust.len() == 1 && adjust.len() == 1;
            only.then(|| adjust[0].1)
        });
        values.insert((*name).to_string(), given.unwrap_or(*normal) as f64 / by);
    }
    let mut out = Outline {
        text: [0.0, 0.0, w, h],
        ..Outline::default()
    };
    let new_path = |shade: Shade, stroked: bool| OutlinePath {
        steps: Vec::new(),
        shade,
        stroked,
    };
    let mut path = new_path(Shade::Same, true);
    let mut scale = (1.0, 1.0);
    let mut pen = (0.0, 0.0);
    for line in &preset.lines {
        let mut words = line.split_whitespace();
        let first = words.next().unwrap_or("");
        match first {
            "rect" => {
                let v: Vec<f64> = words.map(|e| Reader::run(e, &values)).collect();
                if let Ok(text) = <[f64; 4]>::try_from(v) {
                    out.text = text;
                }
            }
            "handle" => {
                let names = words.next().unwrap_or("").split('+').map(String::from);
                let v: Vec<f64> = words.map(|e| Reader::run(e, &values)).collect();
                if let [x, y] = v[..] {
                    let adjusts = names.collect();
                    out.handles.push(Handle { adjusts, x, y });
                }
            }
            "use" => {
                let other = words.next().unwrap_or("");
                let how: Vec<&str> = words.collect();
                let swap = how.contains(&"swap");
                let (ow, oh) = if swap { (h, w) } else { (w, h) };
                let now: Vec<(String, i64)> = preset
                    .adjust
                    .iter()
                    .map(|(name, _, by)| ((*name).into(), (values[*name] * by).round() as i64))
                    .collect();
                let mut other = draw_preset(other, &now, ow, oh, depth + 1)?;
                if swap {
                    other.map(|x, y| (y, x));
                }
                if how.contains(&"flipx") {
                    other.map(|x, y| (w - x, y));
                }
                if how.contains(&"flipy") {
                    other.map(|x, y| (x, h - y));
                }
                out.paths.append(&mut other.paths);
                out.handles.append(&mut other.handles);
                out.text = other.text;
            }
            "path" => {
                let next = new_path(Shade::Same, true);
                let done = std::mem::replace(&mut path, next);
                if !done.steps.is_empty() {
                    out.paths.push(done);
                }
                scale = (1.0, 1.0);
                for word in words {
                    match word {
                        "nofill" => path.shade = Shade::None,
                        "nostroke" => path.stroked = false,
                        "lighten" => path.shade = Shade::Lighten,
                        "lightenLess" => path.shade = Shade::LightenLess,
                        "darken" => path.shade = Shade::Darken,
                        "darkenLess" => path.shade = Shade::DarkenLess,
                        _ => {
                            let (side, size) = word.split_once('=').unwrap_or(("", "1"));
                            let size: f64 = size.parse().unwrap_or(1.0);
                            match side {
                                "w" => scale.0 = w / size,
                                "h" => scale.1 = h / size,
                                _ => debug_assert!(false, "{name}: {word}"),
                            }
                        }
                    }
                }
            }
            _ if line.contains('=') => {
                let (name, formula) = line.split_once('=').unwrap_or_default();
                let value = Reader::run(formula, &values);
                values.insert(name.trim().to_string(), value);
            }
            _ => draw_steps(line, &values, scale, &mut path.steps, &mut pen),
        }
    }
    if !path.steps.is_empty() {
        out.paths.push(path);
    }
    Some(out)
}

fn draw_steps(
    line: &str,
    values: &Values,
    scale: (f64, f64),
    steps: &mut Vec<Step>,
    pen: &mut (f64, f64),
) {
    let words: Vec<&str> = line.split_whitespace().collect();
    let is_command = |word: &str| word.len() == 1 && word.as_bytes()[0].is_ascii_uppercase();
    let mut at = 0;
    while at < words.len() {
        let command = words[at];
        debug_assert!(is_command(command), "{line}: {command}");
        let args: Vec<f64> = words[at + 1..]
            .iter()
            .take_while(|w| !is_command(w))
            .map(|e| Reader::run(e, values))
            .collect();
        at += 1 + args.len();
        // Points and radii are on the grid of the path; angles are not.
        let v: Vec<f64> = args
            .iter()
            .enumerate()
            .map(|(n, v)| v * if n % 2 == 0 { scale.0 } else { scale.1 })
            .collect();
        match (command, v.as_slice()) {
            ("M", &[x, y]) => {
                steps.push(Step::Move(x, y));
                *pen = (x, y);
            }
            ("L", &[x, y]) => {
                steps.push(Step::Line(x, y));
                *pen = (x, y);
            }
            ("C", &[a, b, c, d, x, y]) => {
                steps.push(Step::Cubic([a, b, c, d, x, y]));
                *pen = (x, y);
            }
            ("Q", &[a, b, x, y]) => quad(steps, pen, a, b, x, y),
            ("A", &[_, _, ..]) => {
                seen_arc(steps, pen, (args[0], args[1]), scale, args[2], args[3]);
            }
            ("B", &[rx, ry, ..]) => arc(steps, pen, rx, ry, args[2], args[3]),
            ("P", points) => {
                for (n, point) in points.chunks(2).enumerate() {
                    let (x, y) = (point[0], point[1]);
                    steps.push(if n == 0 {
                        Step::Move(x, y)
                    } else {
                        Step::Line(x, y)
                    });
                }
                steps.push(Step::Close);
            }
            ("E", &[cx, cy, rx, ry]) => {
                *pen = (cx - rx, cy);
                steps.push(Step::Move(pen.0, pen.1));
                arc(steps, pen, rx, ry, 180.0, 360.0);
                steps.push(Step::Close);
            }
            ("S", &[_, _, _, _, _, _]) => {
                let [count, cx, cy, rx, ry, inner] = args[..] else {
                    return;
                };
                let half = 180.0 / count.max(1.0);
                for n in 0..(count as u32 * 2) {
                    let (sin, cos) = (-90.0 + half * f64::from(n)).to_radians().sin_cos();
                    let far = if n % 2 == 0 { 1.0 } else { inner };
                    let (x, y) = (cx + rx * far * cos, cy + ry * far * sin);
                    steps.push(if n == 0 {
                        Step::Move(x, y)
                    } else {
                        Step::Line(x, y)
                    });
                }
                steps.push(Step::Close);
            }
            ("Z", []) => steps.push(Step::Close),
            _ => debug_assert!(false, "wrong step: {line}"),
        }
    }
}

fn quad(steps: &mut Vec<Step>, pen: &mut (f64, f64), a: f64, b: f64, x: f64, y: f64) {
    let third = |from: f64, to: f64| from + (to - from) * 2.0 / 3.0;
    steps.push(Step::Cubic([
        third(pen.0, a),
        third(pen.1, b),
        third(x, a),
        third(y, b),
        x,
        y,
    ]));
    *pen = (x, y);
}

// -------------------------------------------------------------------------- shapes made of formulas

/// Works out a formula from a file, such as `*/ w adj 100000`.
fn file_formula(text: &str, values: &Values) -> f64 {
    const UNIT: f64 = 60_000.0;
    let mut words = text.split_whitespace();
    let operator = words.next().unwrap_or("val");
    let args: Vec<f64> = words.map(|word| file_value(word, values)).collect();
    let arg = |n: usize| args.get(n).copied().unwrap_or(0.0);
    let (x, y, z) = (arg(0), arg(1), arg(2));
    let angle = |v: f64| (v / UNIT).to_radians();
    let value = match operator {
        "*/" => x * y / z,
        "+-" => x + y - z,
        "+/" => (x + y) / z,
        "?:" => {
            if x > 0.0 {
                y
            } else {
                z
            }
        }
        "abs" => x.abs(),
        "at2" => y.atan2(x).to_degrees() * UNIT,
        "cat2" => x * z.atan2(y).cos(),
        "sat2" => x * z.atan2(y).sin(),
        "cos" => x * angle(y).cos(),
        "sin" => x * angle(y).sin(),
        "tan" => x * angle(y).tan(),
        "max" => x.max(y),
        "min" => x.min(y),
        "mod" => (x * x + y * y + z * z).sqrt(),
        "pin" => y.min(z).max(x),
        "sqrt" => x.max(0.0).sqrt(),
        _ => x,
    };
    if value.is_finite() { value } else { 0.0 }
}

fn file_value(word: &str, values: &Values) -> f64 {
    const FULL: f64 = 21_600_000.0;
    if let Ok(number) = word.parse::<f64>() {
        return number;
    }
    if let Some(value) = values.get(word) {
        return *value;
    }
    // `wd4`, `ssd8` and `3cd8` are parts of a side or of a full turn.
    let part = |name: &str| -> Option<f64> {
        let (whole, by) = name.rsplit_once('d')?;
        let by: f64 = by.parse().ok().filter(|by| *by > 0.0)?;
        if let Some(count) = whole.strip_suffix('c') {
            let count = if count.is_empty() {
                1.0
            } else {
                count.parse().ok()?
            };
            return Some(FULL * count / by);
        }
        Some(values.get(whole)? / by)
    };
    part(word).unwrap_or(0.0)
}

fn draw_custom(shape: &CustomGeometry, w: f64, h: f64) -> Outline {
    // Guides are written for EMU sizes; only their relation to `w` and `h` matters.
    let mut values = size_values(w, h);
    for (name, formula) in &shape.guides {
        let value = file_formula(formula, &values);
        values.insert(name.clone(), value);
    }
    let mut out = Outline {
        text: [0.0, 0.0, w, h],
        ..Outline::default()
    };
    if let Some(rect) = &shape.text_rect {
        out.text = rect.each_ref().map(|v| file_value(v, &values));
    }
    for path in &shape.paths {
        let side = |full: f64, grid: i64| if grid > 0 { full / grid as f64 } else { 1.0 };
        let (sx, sy) = (side(w, path.width), side(h, path.height));
        let value = |v: &String| file_value(v, &values);
        let point = |x: &String, y: &String| (value(x) * sx, value(y) * sy);
        let mut steps = Vec::with_capacity(path.steps.len());
        let mut pen = (0.0, 0.0);
        for step in &path.steps {
            match step {
                PathStep::Move([x, y]) => {
                    pen = point(x, y);
                    steps.push(Step::Move(pen.0, pen.1));
                }
                PathStep::Line([x, y]) => {
                    pen = point(x, y);
                    steps.push(Step::Line(pen.0, pen.1));
                }
                PathStep::Quad([a, b, x, y]) => {
                    let ((a, b), (x, y)) = (point(a, b), point(x, y));
                    quad(&mut steps, &mut pen, a, b, x, y);
                }
                PathStep::Cubic([a, b, c, d, x, y]) => {
                    let ((a, b), (c, d)) = (point(a, b), point(c, d));
                    pen = point(x, y);
                    steps.push(Step::Cubic([a, b, c, d, pen.0, pen.1]));
                }
                PathStep::Arc([rx, ry, start, swing]) => {
                    let radii = (value(rx), value(ry));
                    let (start, swing) = (value(start) / 60_000.0, value(swing) / 60_000.0);
                    seen_arc(&mut steps, &mut pen, radii, (sx, sy), start, swing);
                }
                PathStep::Close => steps.push(Step::Close),
            }
        }
        out.paths.push(OutlinePath {
            steps,
            shade: if path.filled {
                Shade::Same
            } else {
                Shade::None
            },
            stroked: path.stroked,
        });
    }
    out
}

/// The outline of a shape of this size. Shapes Kata does not know are drawn as rectangles.
pub fn outline(geometry: &Geometry, w: f64, h: f64) -> Outline {
    match geometry {
        Geometry::Preset { name, adjust } => {
            draw_preset(name, adjust, w, h, 0).unwrap_or_else(|| Outline::rect(w, h))
        }
        Geometry::Custom(custom) => draw_custom(custom, w, h),
    }
}

/// Adjusts a shape so that one of its handles gets as close as possible to a point.
#[must_use]
pub fn drag_handle(geometry: &Geometry, w: f64, h: f64, handle: usize, to: (f64, f64)) -> Geometry {
    let Geometry::Preset { name, adjust } = geometry else {
        return geometry.clone();
    };
    let normal = preset_adjustments(name);
    let now = |n: &str, v: i64| adjust.iter().find(|(a, _)| a == n).map_or(v, |(_, v)| *v);
    let mut best: Vec<(String, i64)> = normal
        .into_iter()
        .map(|(n, v)| (n.clone(), now(&n, v)))
        .collect();
    let distance = |adjust: &[(String, i64)]| {
        let shape = draw_preset(name, adjust, w, h, 0)?;
        let at = shape.handles.get(handle)?;
        Some((at.x - to.0).hypot(at.y - to.1))
    };
    let Some(names) = draw_preset(name, &best, w, h, 0)
        .and_then(|s| s.handles.into_iter().nth(handle))
        .map(|h| h.adjusts)
    else {
        return geometry.clone();
    };
    // Which way a value moves the handle differs, so nearer values are looked for step by step.
    for _ in 0..2 {
        for name in &names {
            let Some(at) = best.iter().position(|(n, _)| n == name) else {
                continue;
            };
            let angle = presets()
                .values()
                .flat_map(|p| &p.adjust)
                .any(|(n, _, by)| n == name && *by < 100_000.0)
                && best[at].1.abs() > 1_000_000;
            let mut step: i64 = if angle { 2_700_000 } else { 100_000 };
            let mut nearest = distance(&best).unwrap_or(f64::MAX);
            while step > 0 {
                let from = best[at].1;
                let mut found = from;
                for way in [-3, -2, -1, 1, 2, 3] {
                    best[at].1 = from + way * step;
                    let there = distance(&best).unwrap_or(f64::MAX);
                    if there + 1e-9 < nearest {
                        nearest = there;
                        found = best[at].1;
                    }
                }
                best[at].1 = found;
                if found == from {
                    step /= 3;
                }
            }
        }
    }
    Geometry::Preset {
        name: name.clone(),
        adjust: best,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(outline: &Outline) -> [f64; 4] {
        let points = outline.paths.iter().flat_map(|p| flatten(&p.steps, 1.0));
        points.flatten().fold(
            [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
            |[a, b, c, d], (x, y)| [a.min(x), b.min(y), c.max(x), d.max(y)],
        )
    }

    #[test]
    fn stretched_clouds_stay_closed_and_fill_their_frame() {
        let cloud = Geometry::preset("cloud");
        for (w, h) in [(100.0, 100.0), (400.0, 100.0), (100.0, 300.0)] {
            let body = &outline(&cloud, w, h).paths[0].steps;
            let (Some(Step::Move(x, y)), Some(Step::Cubic([.., ex, ey]))) =
                (body.first(), body.iter().rev().nth(1))
            else {
                panic!("a closed outline of arcs expected");
            };
            assert!((x - ex).abs() < w * 0.01 && (y - ey).abs() < h * 0.01);
            let [left, top, right, bottom] = bounds(&outline(&cloud, w, h));
            assert!(left < w * 0.02 && right > w * 0.97, "{left} {right} of {w}");
            assert!(top < h * 0.03 && bottom > h * 0.95, "{top} {bottom} of {h}");
        }
    }

    #[test]
    fn every_shape_can_be_drawn_in_every_size() {
        for name in preset_names() {
            for (w, h) in [(300.0, 200.0), (200.0, 300.0), (1.0, 500.0), (0.0, 0.0)] {
                let shape = outline(&Geometry::preset(name), w, h);
                assert!(!shape.paths.is_empty(), "{name}");
                let far = 4.0 * w.max(h) + 1.0;
                for v in bounds(&shape).into_iter().chain(shape.text) {
                    assert!(v.is_finite() && v.abs() <= far, "{name} {w}x{h}: {v}");
                }
                // Extreme values from a damaged file.
                for value in [-9_000_000_000, 9_000_000_000] {
                    let adjust = preset_adjustments(name).into_iter();
                    let adjust = adjust.map(|(n, _)| (n, value)).collect();
                    let wild = Geometry::Preset {
                        name: name.into(),
                        adjust,
                    };
                    let wild = bounds(&outline(&wild, w, h));
                    assert!(wild.iter().all(|v| v.is_finite()), "{name}");
                }
            }
        }
    }

    #[test]
    fn normal_shapes_fill_their_frame() {
        // Callouts point outside, and some shapes leave room at an edge.
        for name in [
            "rect",
            "ellipse",
            "roundRect",
            "star5",
            "rightArrow",
            "heart",
            "can",
        ] {
            let [x0, y0, x1, y1] = bounds(&outline(&Geometry::preset(name), 300.0, 200.0));
            for (got, wanted) in [(x0, 0.0), (y0, 0.0), (x1, 300.0), (y1, 200.0)] {
                assert!((got - wanted).abs() < 3.0, "{name}: {x0} {y0} {x1} {y1}");
            }
        }
    }

    #[test]
    fn formulas_from_files_are_understood() {
        let mut values = size_values(200.0, 100.0);
        values.insert("adj".into(), 25_000.0);
        for (formula, wanted) in [
            ("*/ w adj 100000", 50.0),
            ("+- r 0 h", 100.0),
            ("+/ w h 2", 150.0),
            ("?: -1 5 6", 6.0),
            ("pin 0 300 h", 100.0),
            ("sin 10 cd4", 10.0),
            ("val wd4", 50.0),
            ("at2 1 1", 2_700_000.0),
            ("*/ 1 1 0", 0.0),
        ] {
            let got = file_formula(formula, &values);
            assert!((got - wanted).abs() < 1e-6, "{formula}: {got}");
        }
    }

    #[test]
    fn dragging_a_handle_brings_it_to_the_pointer() {
        let round = Geometry::preset("roundRect");
        let wide = drag_handle(&round, 300.0, 200.0, 0, (60.0, 0.0));
        let handle = &outline(&wide, 300.0, 200.0).handles[0];
        assert!((handle.x - 60.0).abs() < 0.5, "{handle:?}");
        // It stops where the shape ends.
        let far = drag_handle(&round, 300.0, 200.0, 0, (900.0, 0.0));
        assert!((outline(&far, 300.0, 200.0).handles[0].x - 100.0).abs() < 0.5);
        let callout = Geometry::preset("wedgeRectCallout");
        let moved = drag_handle(&callout, 300.0, 200.0, 0, (-80.0, 330.0));
        let tip = &outline(&moved, 300.0, 200.0).handles[0];
        assert!((tip.x + 80.0).hypot(tip.y - 330.0) < 1.0, "{tip:?}");
    }

    #[test]
    fn points_are_found_on_the_shape_only() {
        let ring = outline(&Geometry::preset("donut"), 200.0, 200.0);
        assert!(ring.covers(20.0, 100.0, 1.0));
        assert!(!ring.covers(100.0, 100.0, 1.0), "the hole");
        assert!(!ring.covers(3.0, 3.0, 1.0), "the corner");
        let line = outline(&Geometry::preset("line"), 200.0, 100.0);
        assert!(line.covers(100.0, 52.0, 4.0) && !line.covers(150.0, 20.0, 4.0));
    }
}
