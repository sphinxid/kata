//! What the graphics library of Windows remembers between two calls, and what it draws.

use std::collections::BTreeMap;

use kata_model::{ImageCrop, ObjectTransform};
use kata_primitives::{Color, HalfPt, RectTwip, Twip};

use super::bitmap::Mode;
use crate::PictureTint;
use crate::display::{DrawCommand, Paint, PathStroke, PositionedGlyph};
use crate::fonts::{FontDatabase, FontId};
use crate::geometry::Step;
use crate::objects::to_ops;
use crate::symbols;

const EMU: f64 = 12_700.0;

pub(super) type Matrix = [f64; 6];

pub(super) const SAME: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// First `a`, then `b`.
pub(super) fn both(a: Matrix, b: Matrix) -> Matrix {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

fn through(m: Matrix, (x, y): (f64, f64)) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) struct Pen {
    /// The style without its extras: 0 solid, 1 to 4 dashed, 5 nothing, 6 solid inside.
    pub style: u32,
    pub width: f64,
    pub color: Color,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) enum Brush {
    None,
    Solid(Color),
    /// Lines in this color; between them the background shows.
    Hatch(Color),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Face {
    /// Below zero the size of the letters, above zero of their lines.
    pub height: f64,
    /// Tenths of a degree against the clock.
    pub turned: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub charset: u8,
    pub name: String,
}

impl Default for Face {
    fn default() -> Self {
        Self {
            height: 0.0,
            turned: 0.0,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            charset: 0,
            name: "Arial".into(),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) enum Object {
    Pen(Pen),
    Brush(Brush),
    Font(Face),
    /// Palettes, regions and others that change nothing here.
    Other,
}

#[derive(Clone, Debug)]
pub(super) struct State {
    pub pen: Pen,
    pub brush: Brush,
    pub font: Face,
    pub text_color: Color,
    pub back_color: Color,
    pub opaque: bool,
    pub align: u32,
    /// Fills every area that is inside of an outline, not only every second one.
    pub winding: bool,
    pub clockwise: bool,
    pub at: (f64, f64),
    pub window: [f64; 4],
    pub view: [f64; 4],
    pub map_mode: u32,
    pub world: Matrix,
    clip: Vec<Vec<Step>>,
    clip_box: Option<[f64; 4]>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            pen: Pen {
                style: 0,
                width: 0.0,
                color: Color::BLACK,
            },
            brush: Brush::Solid(Color::WHITE),
            font: Face::default(),
            text_color: Color::BLACK,
            back_color: Color::WHITE,
            opaque: true,
            align: 0,
            winding: false,
            clockwise: false,
            at: (0.0, 0.0),
            window: [0.0, 0.0, 1.0, 1.0],
            view: [0.0, 0.0, 1.0, 1.0],
            map_mode: 1,
            world: SAME,
            clip: Vec::new(),
            clip_box: None,
        }
    }
}

pub(super) struct Player<'a> {
    fonts: &'a FontDatabase,
    media_id: &'a str,
    /// Where the picture is on the page, in points.
    pub frame: [f64; 4],
    /// From the units of the device to points on the page.
    pub device: Matrix,
    /// Millimeters a unit of the device has, for sizes in real units.
    pub millimeters: (f64, f64),
    pub state: State,
    saved: Vec<State>,
    pub objects: BTreeMap<u32, Object>,
    /// The outline that is being collected.
    path: Option<Vec<Step>>,
    collecting: bool,
    out: Vec<DrawCommand>,
    /// The clips around what is drawn last.
    clipped: (Vec<Vec<Step>>, Option<[f64; 4]>),
    /// Bitmaps so far
    bitmaps: usize,
}

/// More than any real picture has; it keeps a damaged file from filling the memory.
const MOST: usize = 400_000;

impl<'a> Player<'a> {
    pub fn new(fonts: &'a FontDatabase, media_id: &'a str, frame: [f64; 4]) -> Self {
        Self {
            fonts,
            media_id,
            frame,
            device: SAME,
            millimeters: (0.2646, 0.2646),
            state: State::default(),
            saved: Vec::new(),
            objects: BTreeMap::new(),
            path: None,
            collecting: false,
            out: Vec::new(),
            clipped: (Vec::new(), None),
            bitmaps: 0,
        }
    }

    pub fn finish(mut self) -> Vec<DrawCommand> {
        self.leave_clips();
        self.out
    }

    // ------------------------------------------------------------------------------- places

    /// From the units of the calls to points on the page.
    fn matrix(&self) -> Matrix {
        let s = &self.state;
        let (mx, my) = self.millimeters;
        let real = |mm: f64| (mm / mx, -mm / my);
        let (sx, sy) = match s.map_mode {
            2 => real(0.1),
            3 => real(0.01),
            4 => real(0.254),
            5 => real(0.0254),
            6 => real(25.4 / 1440.0),
            7 | 8 => {
                let share = |view: f64, window: f64| {
                    if window == 0.0 { 1.0 } else { view / window }
                };
                let sx = share(s.view[2], s.window[2]);
                let sy = share(s.view[3], s.window[3]);
                if s.map_mode == 7 {
                    let least = sx.abs().min(sy.abs());
                    (least * sx.signum(), least * sy.signum())
                } else {
                    (sx, sy)
                }
            }
            _ => (1.0, 1.0),
        };
        let page = [
            sx,
            0.0,
            0.0,
            sy,
            s.view[0] - s.window[0] * sx,
            s.view[1] - s.window[1] * sy,
        ];
        both(both(s.world, page), self.device)
    }

    fn on_page(&self, steps: &[Step]) -> Vec<Step> {
        let m = self.matrix();
        steps
            .iter()
            .map(|s| s.map(|x, y| through(m, (x, y))))
            .collect()
    }

    // ---------------------------------------------------------------------------- the state

    pub fn save(&mut self) {
        if self.saved.len() < 1000 {
            self.saved.push(self.state.clone());
        }
    }

    /// Below zero from the last one, above zero from the first one.
    pub fn restore(&mut self, which: i32) {
        let keep = if which < 0 {
            let back = which.unsigned_abs() as usize;
            self.saved.len().checked_sub(back)
        } else {
            (which as usize).checked_sub(1)
        };
        if let Some(keep) = keep.filter(|n| *n < self.saved.len()) {
            self.state = self.saved[keep].clone();
            self.saved.truncate(keep);
        }
    }

    pub fn select(&mut self, object: Object) {
        match object {
            Object::Pen(pen) => self.state.pen = pen,
            Object::Brush(brush) => self.state.brush = brush,
            Object::Font(font) => self.state.font = font,
            Object::Other => {}
        }
    }

    pub fn select_known(&mut self, id: u32) {
        if let Some(object) = self.objects.get(&id).cloned() {
            self.select(object);
        }
    }

    // --------------------------------------------------------------------------------- clips

    fn leave_clips(&mut self) {
        let count = self.clipped.0.len() + usize::from(self.clipped.1.is_some());
        let pops = std::iter::repeat_n(DrawCommand::PopClip, count);
        self.out.extend(pops);
        self.clipped = (Vec::new(), None);
    }

    fn enter_clips(&mut self) {
        if self.clipped.0 == self.state.clip && self.clipped.1 == self.state.clip_box {
            return;
        }
        self.leave_clips();
        self.clipped = (self.state.clip.clone(), self.state.clip_box);
        if let Some([x0, y0, x1, y1]) = self.clipped.1 {
            let rect = [x0, y0, x1 - x0, y1 - y0];
            self.out.push(DrawCommand::PushClip(twips(rect)));
        }
        for path in &self.clipped.0 {
            self.out
                .push(DrawCommand::PushClipPath(to_ops(&in_emu(path))));
        }
    }

    pub fn reset_clip(&mut self) {
        self.state.clip.clear();
        self.state.clip_box = None;
    }

    /// Shows only what is in this rectangle and in the clips before. The corners are on the page.
    fn clip_to(&mut self, [x0, y0, x1, y1]: [f64; 4]) {
        let [a, b, c, d] = self.state.clip_box.unwrap_or([-1e7, -1e7, 1e7, 1e7]);
        let (x0, y0) = (x0.max(a), y0.max(b));
        self.state.clip_box = Some([x0, y0, x1.min(c).max(x0), y1.min(d).max(y0)]);
    }

    /// A rectangle in the units of the calls or of the device.
    pub fn clip_rect(&mut self, [x0, y0, x1, y1]: [f64; 4], of_device: bool) {
        let m = if of_device {
            self.device
        } else {
            self.matrix()
        };
        let (a, b) = (through(m, (x0, y0)), through(m, (x1, y1)));
        self.clip_to([a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)]);
    }

    /// Several rectangles of the device, as one clip.
    pub fn clip_rects(&mut self, rects: &[[f64; 4]]) {
        if let [one] = rects {
            self.clip_rect(*one, true);
            return;
        }
        let m = self.device;
        let steps = rects.iter().flat_map(|r| corners(*r));
        let path = steps.map(|s| s.map(|x, y| through(m, (x, y)))).collect();
        self.state.clip.push(path);
    }

    pub fn clip_to_path(&mut self, fresh: bool) {
        if fresh {
            self.reset_clip();
        }
        if let Some(path) = self.path.take() {
            self.state.clip.push(path);
        }
    }

    // ------------------------------------------------------------------------------ outlines

    pub fn begin_path(&mut self) {
        self.path = Some(Vec::new());
        self.collecting = true;
    }

    pub fn end_path(&mut self) {
        self.collecting = false;
    }

    pub fn drop_path(&mut self) {
        self.path = None;
        self.collecting = false;
    }

    pub fn close_figure(&mut self) {
        if let Some(path) = &mut self.path {
            path.push(Step::Close);
        }
    }

    pub fn draw_path(&mut self, fill: bool, stroke: bool) {
        self.collecting = false;
        if let Some(path) = self.path.take() {
            self.paint(&path, fill, stroke);
        }
    }

    /// Draws an outline, or adds it to the one that is being collected.
    pub fn draw(&mut self, steps: &[Step], fill: bool, stroke: bool) {
        let steps = self.on_page(steps);
        if self.collecting {
            if let Some(path) = &mut self.path
                && path.len() < MOST
            {
                path.extend(steps);
            }
            return;
        }
        self.paint(&steps, fill, stroke);
    }

    /// Goes on from where the pen is.
    pub fn draw_on(&mut self, steps: &[Step]) {
        let end = steps.iter().rev().find_map(|s| match *s {
            Step::Move(x, y) | Step::Line(x, y) | Step::Cubic([.., x, y]) => Some((x, y)),
            Step::Close => None,
        });
        let start = self.state.at;
        if self.collecting {
            // The outline goes on, if it is already at this point.
            let goes_on = self
                .path
                .as_ref()
                .is_some_and(|p| !matches!(p.last(), None | Some(Step::Close)));
            if !goes_on {
                self.draw(&[Step::Move(start.0, start.1)], false, false);
            }
            self.draw(steps, false, false);
        } else {
            let mut all = vec![Step::Move(start.0, start.1)];
            all.extend_from_slice(steps);
            self.draw(&all, false, true);
        }
        self.state.at = end.unwrap_or(start);
    }

    pub fn move_to(&mut self, at: (f64, f64)) {
        self.state.at = at;
        if self.collecting {
            self.draw(&[Step::Move(at.0, at.1)], false, false);
        }
    }

    /// How much longer a line gets on the page.
    fn scale(&self) -> f64 {
        let m = self.matrix();
        (m[0] * m[3] - m[1] * m[2]).abs().sqrt()
    }

    fn pen_width(&self, pen: Pen) -> f64 {
        (pen.width * self.scale()).max(0.25)
    }

    fn add(&mut self, command: DrawCommand) {
        if self.out.len() < MOST {
            self.enter_clips();
            self.out.push(command);
        }
    }

    fn paint(&mut self, steps: &[Step], fill: bool, stroke: bool) {
        if steps.is_empty() {
            return;
        }
        let color = match self.state.brush {
            Brush::None => None,
            Brush::Solid(color) => Some(color),
            Brush::Hatch(color) => {
                // Lines that are close look like the mix of both colors.
                let back = self.state.back_color;
                let part = if self.state.opaque { 3 } else { 2 };
                let mix = |a: u8, b: u8| ((u16::from(a) + u16::from(b) * (part - 1)) / part) as u8;
                Some(Color::rgb(
                    mix(color.r, back.r),
                    mix(color.g, back.g),
                    mix(color.b, back.b),
                ))
            }
        };
        if let Some(color) = color.filter(|_| fill) {
            let path = if self.state.winding {
                steps.to_vec()
            } else {
                every_second(steps)
            };
            self.add(DrawCommand::DrawPath {
                path: to_ops(&in_emu(&path)),
                paint: Paint::Solid(color),
                stroke: None,
            });
        }
        let pen = self.state.pen;
        if stroke && pen.style != 5 {
            let width = self.pen_width(pen);
            let dash: &[f64] = match pen.style {
                1 => &[6.0, 3.0],
                2 => &[1.5, 1.5],
                3 => &[6.0, 2.0, 1.5, 2.0],
                4 => &[6.0, 2.0, 1.5, 2.0, 1.5, 2.0],
                _ => &[],
            };
            let unit = width.max(0.75) * EMU;
            let dash = dash.iter().map(|d| (d * unit).min(1e8) as i32).collect();
            self.add(DrawCommand::DrawPath {
                path: to_ops(&in_emu(steps)),
                paint: Paint::Solid(pen.color),
                stroke: Some(PathStroke {
                    width: (width * EMU).min(1e8) as i32,
                    dash,
                    round: false,
                }),
            });
        }
    }

    pub fn fill_rect(&mut self, rect: [f64; 4], color: Color) {
        let steps = self.on_page(&corners(rect));
        self.add(DrawCommand::DrawPath {
            path: to_ops(&in_emu(&steps)),
            paint: Paint::Solid(color),
            stroke: None,
        });
    }

    /// Fills a rectangle from one color to the other, to the right or down.
    pub fn gradient(&mut self, rect: [f64; 4], colors: (Color, Color), down: bool) {
        let steps = self.on_page(&corners(rect));
        let m = self.matrix();
        let end = if down {
            (rect[0], rect[3])
        } else {
            (rect[2], rect[1])
        };
        let emu = |at: (f64, f64)| {
            let (x, y) = through(m, at);
            [x, y].map(|v| (v * EMU).clamp(-2e9, 2e9) as i32)
        };
        self.add(DrawCommand::DrawPath {
            path: to_ops(&in_emu(&steps)),
            paint: Paint::Linear {
                from: emu((rect[0], rect[1])),
                to: emu(end),
                stops: vec![(0, colors.0), (1000, colors.1)],
            },
            stroke: None,
        });
    }

    // ------------------------------------------------------------------------------- bitmaps

    /// Draws the next bitmap of the file into `[x0, y0, x1, y1]`. `source` is the part of it that
    /// shows, as shares of its sides.
    pub fn bitmap(&mut self, mode: Option<Mode>, [x0, y0, x1, y1]: [f64; 4], source: [f64; 4]) {
        let n = self.bitmaps;
        self.bitmaps += 1;
        let Some(mode) = mode else {
            return;
        };
        let m = self.matrix();
        let (a, b) = (through(m, (x0, y0)), through(m, (x1, y1)));
        let rect = [
            a.0.min(b.0),
            a.1.min(b.1),
            (b.0 - a.0).abs(),
            (b.1 - a.1).abs(),
        ];
        let cut = |share: f64| (share * 1000.0).round().clamp(0.0, 999.0) as u16;
        let [left, top, right, bottom] = source;
        self.add(DrawCommand::DrawImage {
            media_id: format!("{}#{n}{}", self.media_id, mode.letter()),
            dest: twips(rect),
            crop: ImageCrop {
                left_permille: cut(left),
                top_permille: cut(top),
                right_permille: cut(1.0 - right),
                bottom_permille: cut(1.0 - bottom),
            },
            transform: ObjectTransform {
                flip_h: b.0 < a.0,
                flip_v: b.1 < a.1,
                ..ObjectTransform::default()
            },
            tint: PictureTint::default(),
        });
    }

    // ---------------------------------------------------------------------------------- text

    /// Writes `text`. `steps` are the distances from one letter to the next, if the file has them.
    pub fn text(&mut self, text: &str, at: (f64, f64), steps: &[f64]) {
        let face = self.state.font.clone();
        let m = self.matrix();
        // Letters keep upright when the axis goes up.
        let up = (m[2].powi(2) + m[3].powi(2)).sqrt();
        let across = (m[0].powi(2) + m[1].powi(2)).sqrt();
        let id = self.fonts.resolve_font(&face.name, face.bold, face.italic);
        let probe = HalfPt(2000);
        let (ascent, descent, _) = self.fonts.line_metrics_twips(id, probe);
        let (ascent, descent) = (
            f64::from(ascent.0) / 20_000.0,
            f64::from(descent.0) / 20_000.0,
        );
        let size = match face.height {
            0.0 => 12.0,
            h if h < 0.0 => -h * up,
            h => h * up / (ascent + descent).max(0.5),
        };
        let size = size.clamp(0.5, 1600.0);
        let half = HalfPt((size * 2.0).round().clamp(1.0, 3200.0) as u16);
        // Sizes are in half points; the frame of the text makes up for the rest.
        let exact = size * 2.0 / f64::from(half.0);
        let signs = self.fonts.lacks_signs(&face.name);
        let shown = |c: char| {
            let sign = signs.then(|| symbols::in_unicode(&face.name, c)).flatten();
            sign.unwrap_or(c)
        };
        let mut place = 0.0;
        let mut runs: Vec<(FontId, f64, String, Vec<PositionedGlyph>)> = Vec::new();
        for (n, c) in text.chars().enumerate() {
            let c = shown(c);
            let (font, glyph_id, advance) =
                self.fonts
                    .measure_char_with_fallback(id, face.bold, face.italic, half, c);
            let own = f64::from(advance.0) / 20.0 * exact;
            let wide = steps.get(n).map_or(own, |s| s * across);
            if runs.last().is_none_or(|r| r.0 != font) {
                runs.push((font, place, String::new(), Vec::new()));
            }
            if let Some((_, start, text, glyphs)) = runs.last_mut() {
                glyphs.push(PositionedGlyph {
                    glyph_id: if c.is_control() { 0 } else { glyph_id },
                    x_offset: twip(place - *start),
                    y_offset: Twip::ZERO,
                    advance: twip(wide),
                    byte_start: text.len(),
                    byte_end: text.len() + c.len_utf8(),
                });
                text.push(c);
            }
            place += wide;
        }
        let align = self.state.align;
        let at = if align & 1 == 0 { at } else { self.state.at };
        let (x, y) = through(m, at);
        let back = match align & 0b110 {
            6 => place / 2.0,
            2 => place,
            _ => 0.0,
        };
        let down = match align & 0b1_1000 {
            24 => 0.0,
            8 => -descent * size,
            _ => ascent * size,
        };
        // The angle of the letters and that of the axes
        let turned = -face.turned / 10.0 + m[1].atan2(m[0]).to_degrees();
        let turned = if m[0] < 0.0 && m[1].abs() < 1e-9 {
            -face.turned / 10.0
        } else {
            turned
        };
        self.enter_clips();
        let turns = turned.abs() > 0.05;
        if turns {
            let around = 1000.0;
            self.out.push(DrawCommand::PushTransform {
                frame: twips([x - around, y - around, around * 2.0, around * 2.0]),
                transform: ObjectTransform::default().with_degrees(turned),
            });
        }
        let (x, y) = (x - back, y + down);
        if self.state.opaque {
            let steps = corners([x, y - ascent * size, x + place, y + descent * size]);
            self.add(DrawCommand::DrawPath {
                path: to_ops(&in_emu(&steps)),
                paint: Paint::Solid(self.state.back_color),
                stroke: None,
            });
        }
        let color = self.state.text_color;
        for (font_id, start, text, glyphs) in runs {
            self.add(DrawCommand::DrawGlyphRun {
                scale: 100,
                font_id,
                font_size: half,
                origin_x: twip(x + start),
                baseline_y: twip(y),
                color,
                text,
                glyphs,
                shaped: Vec::new(),
            });
        }
        for (line, on) in [(0.1, face.underline), (-0.28, face.strike)] {
            if on {
                let y = y + line * size;
                let steps = corners([x, y, x + place, y + size * 0.05]);
                self.add(DrawCommand::DrawPath {
                    path: to_ops(&in_emu(&steps)),
                    paint: Paint::Solid(color),
                    stroke: None,
                });
            }
        }
        if turns {
            self.out.push(DrawCommand::PopTransform);
        }
        if align & 1 != 0 && across > 0.0 {
            self.state.at.0 += place / across;
        }
    }
}

// ----------------------------------------------------------------------------------- outlines

fn twip(points: f64) -> Twip {
    Twip((points * 20.0).round().clamp(-2e8, 2e8) as i32)
}

fn twips([x, y, w, h]: [f64; 4]) -> RectTwip {
    RectTwip::new(twip(x), twip(y), twip(w).max(Twip(1)), twip(h).max(Twip(1)))
}

fn in_emu(steps: &[Step]) -> Vec<Step> {
    let emu = |v: f64| (v * EMU).clamp(-2e9, 2e9);
    let all = steps.iter();
    all.map(|s| s.map(|x, y| (emu(x), emu(y)))).collect()
}

pub(super) fn corners([x0, y0, x1, y1]: [f64; 4]) -> Vec<Step> {
    vec![
        Step::Move(x0, y0),
        Step::Line(x1, y0),
        Step::Line(x1, y1),
        Step::Line(x0, y1),
        Step::Close,
    ]
}

pub(super) fn polygon(points: &[(f64, f64)], closed: bool) -> Vec<Step> {
    let mut out = Vec::with_capacity(points.len() + 1);
    for (n, (x, y)) in points.iter().enumerate() {
        out.push(if n == 0 {
            Step::Move(*x, *y)
        } else {
            Step::Line(*x, *y)
        });
    }
    if closed && !out.is_empty() {
        out.push(Step::Close);
    }
    out
}

/// Curves through every third point.
pub(super) fn curves(points: &[(f64, f64)]) -> Vec<Step> {
    let (threes, _) = points.as_chunks::<3>();
    let step = |[a, b, c]: &[(f64, f64); 3]| Step::Cubic([a.0, a.1, b.0, b.1, c.0, c.1]);
    threes.iter().map(step).collect()
}

/// How the ends of an arc are joined.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum Ends {
    Open,
    Line,
    Middle,
}

/// A part of the ellipse in `[x0, y0, x1, y1]`, from the ray to `from` against the clock to the ray
/// to `to`.
pub(super) fn arc(
    [x0, y0, x1, y1]: [f64; 4],
    from: (f64, f64),
    to: (f64, f64),
    clockwise: bool,
    ends: Ends,
) -> Vec<Step> {
    let (cx, cy) = (x0.midpoint(x1), y0.midpoint(y1));
    let (rx, ry) = ((x1 - x0).abs() / 2.0, (y1 - y0).abs() / 2.0);
    let angle = |(x, y): (f64, f64)| ((y - cy) * rx.max(1e-9)).atan2((x - cx) * ry.max(1e-9));
    let turn = std::f64::consts::TAU;
    let start = angle(from);
    let mut swing = (angle(to) - start).rem_euclid(turn);
    if !clockwise {
        swing -= turn;
    }
    if swing.abs() < 1e-9 || from == to {
        swing = if clockwise { turn } else { -turn };
    }
    let mut out = sweep((cx, cy), (rx, ry), start, swing);
    match ends {
        Ends::Open => {}
        Ends::Line => out.push(Step::Close),
        Ends::Middle => out.extend([Step::Line(cx, cy), Step::Close]),
    }
    out
}

/// A part of an ellipse from its start angle, in curves.
pub(super) fn sweep(
    (cx, cy): (f64, f64),
    (rx, ry): (f64, f64),
    start: f64,
    swing: f64,
) -> Vec<Step> {
    let parts = (swing.abs() / std::f64::consts::FRAC_PI_2)
        .ceil()
        .clamp(1.0, 8.0);
    let part = swing / parts;
    let reach = 4.0 / 3.0 * (part / 4.0).tan();
    let on = |a: f64| (cx + rx * a.cos(), cy + ry * a.sin());
    let first = on(start);
    let mut out = vec![Step::Move(first.0, first.1)];
    for n in 0..parts as u32 {
        let a = start + part * f64::from(n);
        let b = a + part;
        let (p, q) = (on(a), on(b));
        out.push(Step::Cubic([
            p.0 - reach * rx * a.sin(),
            p.1 + reach * ry * a.cos(),
            q.0 + reach * rx * b.sin(),
            q.1 - reach * ry * b.cos(),
            q.0,
            q.1,
        ]));
    }
    out
}

pub(super) fn ellipse(rect: [f64; 4]) -> Vec<Step> {
    let start = (rect[2] + 1.0, rect[1].midpoint(rect[3]));
    arc(rect, start, start, true, Ends::Line)
}

pub(super) fn round_rect([x0, y0, x1, y1]: [f64; 4], w: f64, h: f64) -> Vec<Step> {
    use std::f64::consts::{FRAC_PI_2, PI};
    let (x0, x1) = (x0.min(x1), x0.max(x1));
    let (y0, y1) = (y0.min(y1), y0.max(y1));
    let rx = (w.abs() / 2.0).min((x1 - x0) / 2.0);
    let ry = (h.abs() / 2.0).min((y1 - y0) / 2.0);
    let mut out: Vec<Step> = Vec::new();
    let middles = [
        ((x0 + rx, y0 + ry), PI),
        ((x1 - rx, y0 + ry), -FRAC_PI_2),
        ((x1 - rx, y1 - ry), 0.0),
        ((x0 + rx, y1 - ry), FRAC_PI_2),
    ];
    for (middle, start) in middles {
        let mut corner = sweep(middle, (rx, ry), start, FRAC_PI_2);
        if let Step::Move(x, y) = corner[0]
            && !out.is_empty()
        {
            corner[0] = Step::Line(x, y);
        }
        out.extend(corner);
    }
    out.push(Step::Close);
    out
}

/// Turns the outlines so that filling what is inside of any leaves the same holes as filling every
/// second area. Outlines that cross each other keep their direction.
fn every_second(steps: &[Step]) -> Vec<Step> {
    let mut parts: Vec<Vec<Step>> = Vec::new();
    for step in steps {
        if matches!(step, Step::Move(..)) || parts.is_empty() {
            parts.push(Vec::new());
        }
        if let Some(part) = parts.last_mut() {
            part.push(*step);
        }
    }
    parts.retain(|p| p.len() > 1);
    if !(2..=400).contains(&parts.len()) {
        return steps.to_vec();
    }
    let ends = |part: &[Step]| -> Vec<(f64, f64)> {
        let end = |s: &Step| match *s {
            Step::Move(x, y) | Step::Line(x, y) | Step::Cubic([.., x, y]) => Some((x, y)),
            Step::Close => None,
        };
        part.iter().filter_map(end).collect()
    };
    let shapes: Vec<Vec<(f64, f64)>> = parts.iter().map(|p| ends(p)).collect();
    let area = |p: &[(f64, f64)]| -> f64 {
        let next = p.iter().cycle().skip(1);
        p.iter().zip(next).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum()
    };
    let inside = |(x, y): (f64, f64), p: &[(f64, f64)]| {
        let next = p.iter().cycle().skip(1);
        let crossed = p.iter().zip(next).filter(|(a, b)| {
            (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0
        });
        crossed.count() % 2 == 1
    };
    let mut out = Vec::with_capacity(steps.len());
    for (n, part) in parts.iter().enumerate() {
        let around = shapes
            .iter()
            .enumerate()
            .filter(|(m, other)| *m != n && inside(shapes[n][0], other));
        let hole = around.count() % 2 == 1;
        if (area(&shapes[n]) < 0.0) == hole {
            out.extend(part);
        } else {
            out.extend(backwards(part));
        }
    }
    out
}

fn backwards(part: &[Step]) -> Vec<Step> {
    let mut points = Vec::new();
    for step in part {
        match *step {
            Step::Move(x, y) | Step::Line(x, y) => points.push(((x, y), None)),
            Step::Cubic([a, b, c, d, x, y]) => points.push(((x, y), Some([c, d, a, b]))),
            Step::Close => {}
        }
    }
    let Some(((x, y), _)) = points.last() else {
        return Vec::new();
    };
    let mut out = vec![Step::Move(*x, *y)];
    for n in (1..points.len()).rev() {
        let (x, y) = points[n - 1].0;
        out.push(match points[n].1 {
            Some([a, b, c, d]) => Step::Cubic([a, b, c, d, x, y]),
            None => Step::Line(x, y),
        });
    }
    out.push(Step::Close);
    out
}

// -------------------------------------------------------------------------------------- text

/// Text of one byte a letter, or two for some languages, in the characters of its font.
pub(super) fn decode(bytes: &[u8], charset: u8) -> String {
    let encoding = match charset {
        2 => {
            // Signs of the font
            let sign = |b: &u8| {
                if *b < 0x20 {
                    ' '
                } else {
                    char::from_u32(0xF000 + u32::from(*b)).unwrap_or(' ')
                }
            };
            return bytes.iter().map(sign).collect();
        }
        77 => encoding_rs::MACINTOSH,
        128 => encoding_rs::SHIFT_JIS,
        129 | 130 => encoding_rs::EUC_KR,
        134 => encoding_rs::GBK,
        136 => encoding_rs::BIG5,
        161 => encoding_rs::WINDOWS_1253,
        162 => encoding_rs::WINDOWS_1254,
        163 => encoding_rs::WINDOWS_1258,
        177 => encoding_rs::WINDOWS_1255,
        178 => encoding_rs::WINDOWS_1256,
        186 => encoding_rs::WINDOWS_1257,
        204 => encoding_rs::WINDOWS_1251,
        222 => encoding_rs::WINDOWS_874,
        238 => encoding_rs::WINDOWS_1250,
        _ => encoding_rs::WINDOWS_1252,
    };
    encoding.decode_without_bom_handling(bytes).0.into_owned()
}

pub(super) fn color(value: u32) -> Color {
    let [r, g, b, _] = value.to_le_bytes();
    Color::rgb(r, g, b)
}
