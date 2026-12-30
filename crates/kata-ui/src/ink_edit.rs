//! Pens, the eraser and the lasso: drawing by hand, taking it away, selecting it, turning it
//! into shapes and watching it being drawn again.

use std::collections::VecDeque;

use kata_layout::DrawCommand;
use kata_layout::graphic::ink_commands;
use kata_model::graphic::{
    INK_UNIT, Ink, InkPen, InkPoint, InkStroke, PenTip, Recognized, USUAL_FORCE, recognize,
};
use kata_model::shape::{
    CustomGeometry, CustomPath, Fill, Geometry, Line, PathStep, PictureFormat, Shape, Tone,
};
use kata_model::{
    AnchorRelH, AnchorRelV, CoalesceKey, ColorValue, DocOp, FloatContent, FloatingObject, Graphic,
    ImageCrop, ObjectTransform, Transaction, WrapMode,
};
use kata_primitives::{Color, PointTwip, RectTwip, Twip};

use crate::controller::{AppController, DragMode, RibbonTab};
use crate::object_edit::upsert;
use crate::object_geometry::ObjectRef;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Eraser {
    /// A whole stroke at once.
    #[default]
    Stroke,
    Small,
    Medium,
    Large,
}

impl Eraser {
    pub const ALL: [(Self, &str); 4] = [
        (Self::Stroke, "Stroke Eraser"),
        (Self::Small, "Small Eraser"),
        (Self::Medium, "Medium Eraser"),
        (Self::Large, "Large Eraser"),
    ];

    /// In units of ink.
    fn radius(self) -> f64 {
        match self {
            Self::Stroke => 60.0,
            Self::Small => 100.0,
            Self::Medium => 250.0,
            Self::Large => 500.0,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum InkTool {
    Pen(usize),
    Eraser,
    /// Selects what is inside of a line drawn by hand.
    Lasso,
    /// Selects what is inside of a rectangle.
    Frame,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum InkCommand {
    /// Puts pens away.
    Select,
    Use(InkTool),
    Eraser(Eraser),
    /// The first pen of a kind.
    Pick(PenTip),
    Add(PenTip),
    Remove,
    Color(Color),
    Width(i64),
    /// New strokes become shapes, or the selected ones do.
    ToShape,
    Replay,
    Hide,
}

/// The way of the pointer while the button is down.
#[derive(Clone, Debug, Default)]
pub(crate) struct Way {
    page: usize,
    points: Vec<InkPoint>,
    number: u64,
}

/// Strokes that are shown again one after the other.
#[derive(Clone, Debug)]
pub(crate) struct Replay {
    strokes: VecDeque<(usize, RectTwip, ObjectTransform, Ink)>,
    points: usize,
    /// How many of them there are to see.
    shown: f64,
    for_ms: f64,
    was_hidden: bool,
}

#[derive(Clone, Debug, Default)]
pub struct InkState {
    pub tool: Option<InkTool>,
    pub eraser: Eraser,
    pub to_shape: bool,
    /// How hard a pen presses, if it says so.
    pub force: Option<f32>,
    pub(crate) way: Way,
    pub(crate) replay: Option<Replay>,
}

/// Units of ink to an inch.
const PER_INCH: f64 = 2_540.0;

fn to_twip(v: f64) -> Twip {
    Twip((v * 1_440.0 / PER_INCH).round() as i32)
}

fn to_ink(v: Twip) -> f64 {
    f64::from(v.0) * PER_INCH / 1_440.0
}

/// Whether a point is inside of a closed line.
fn is_inside(at: (f64, f64), way: &[(f64, f64)]) -> bool {
    let mut inside = false;
    let mut before = way.len().wrapping_sub(1);
    for (n, b) in way.iter().enumerate() {
        let a = way[before];
        if (a.1 > at.1) != (b.1 > at.1) && at.0 < (a.0 - b.0) * (at.1 - b.1) / (a.1 - b.1) + b.0 {
            inside = !inside;
        }
        before = n;
    }
    inside
}

/// Goes from the page to an object that may be turned and flipped.
struct Placed<'a> {
    ink: &'a Ink,
    /// Left, top, width and height on the page in units of ink.
    frame: [f64; 4],
    transform: ObjectTransform,
}

impl<'a> Placed<'a> {
    fn new(ink: &'a Ink, rect: RectTwip, transform: ObjectTransform) -> Self {
        let frame = [rect.x, rect.y, rect.width, rect.height].map(to_ink);
        Self {
            ink,
            frame,
            transform,
        }
    }

    /// How much larger it is shown than it was drawn.
    fn scale(&self) -> (f64, f64) {
        let edge = to_ink(self.ink.margin()) * 2.0;
        let [_, _, w, h] = self.ink.bounds();
        let of = |room: f64, natural: f64| {
            if natural > 0.0 {
                (room - edge).max(1.0) / natural
            } else {
                1.0
            }
        };
        (of(self.frame[2], w), of(self.frame[3], h))
    }

    fn matrix(&self) -> [f64; 6] {
        let [x, y, w, h] = self.frame;
        self.transform.matrix(x, y, w, h)
    }

    /// From the page to the points of the ink.
    fn to_ink(&self, at: (f64, f64)) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.matrix();
        let (x, y) = (at.0 - e, at.1 - f);
        let det = a * d - b * c;
        let (x, y) = ((x * d - y * c) / det, (y * a - x * b) / det);
        let (left, top) = self.corner();
        let (sx, sy) = self.scale();
        let [bx, by, ..] = self.ink.bounds();
        ((x - left) / sx + bx, (y - top) / sy + by)
    }

    /// From the points of the ink to the page.
    fn to_page(&self, at: (f64, f64)) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.matrix();
        let (left, top) = self.corner();
        let (sx, sy) = self.scale();
        let [bx, by, ..] = self.ink.bounds();
        let (x, y) = ((at.0 - bx) * sx + left, (at.1 - by) * sy + top);
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// Where the first point is, without turning. The matrix starts at the corner of the frame.
    fn corner(&self) -> (f64, f64) {
        let edge = to_ink(self.ink.margin());
        (edge, edge)
    }

    fn places(&self) -> Vec<(f64, f64)> {
        let points = self.ink.strokes.iter().flat_map(|s| &s.points);
        points
            .map(|p| self.to_page((f64::from(p.x), f64::from(p.y))))
            .collect()
    }
}

/// A shape with straight sides or curves through these points, in twips.
pub(crate) fn outline_geometry(points: &[(f64, f64)], curved: bool, closed: bool) -> Geometry {
    let left = points.iter().map(|p| p.0).fold(f64::MAX, f64::min);
    let top = points.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    let right = points.iter().map(|p| p.0).fold(f64::MIN, f64::max);
    let bottom = points.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    let emu = |v: f64| (v * 635.0).round() as i64;
    let text = |p: (f64, f64)| [emu(p.0 - left).to_string(), emu(p.1 - top).to_string()];
    let count = points.len();
    let at = |n: isize| {
        if closed {
            points[n.rem_euclid(count as isize) as usize]
        } else {
            points[n.clamp(0, count as isize - 1) as usize]
        }
    };
    let mut steps = vec![PathStep::Move(text(points[0]))];
    let sides = if closed && curved { count } else { count - 1 };
    for n in 0..sides as isize {
        let (a, b, c, d) = (at(n - 1), at(n), at(n + 1), at(n + 2));
        if curved {
            let first = (b.0 + (c.0 - a.0) / 6.0, b.1 + (c.1 - a.1) / 6.0);
            let second = (c.0 - (d.0 - b.0) / 6.0, c.1 - (d.1 - b.1) / 6.0);
            let [x1, y1] = text(first);
            let [x2, y2] = text(second);
            let [x3, y3] = text(c);
            steps.push(PathStep::Cubic([x1, y1, x2, y2, x3, y3]));
        } else {
            steps.push(PathStep::Line(text(c)));
        }
    }
    if closed {
        steps.push(PathStep::Close);
    }
    Geometry::Custom(Box::new(CustomGeometry {
        paths: vec![CustomPath {
            width: emu(right - left).max(1),
            height: emu(bottom - top).max(1),
            filled: closed,
            stroked: true,
            steps,
        }],
        ..CustomGeometry::default()
    }))
}

/// The shape for what was recognized and its frame on the page.
fn shape_of(found: &Recognized, pen: InkPen) -> (Shape, RectTwip) {
    let rect =
        |[x, y, w, h]: [f64; 4]| RectTwip::new(to_twip(x), to_twip(y), to_twip(w), to_twip(h));
    let (mut shape, frame) = match found {
        Recognized::Shape(name, frame) => (crate::gallery::shape_by_name(name), rect(*frame)),
        Recognized::Line { from, to, arrow } => {
            let mut shape = crate::gallery::shape_by_name(if *arrow { "arrow" } else { "line" });
            shape.transform.flip_h = to.0 < from.0;
            shape.transform.flip_v = to.1 < from.1;
            let size = [(to.0 - from.0).abs(), (to.1 - from.1).abs()];
            let frame = [from.0.min(to.0), from.1.min(to.1), size[0], size[1]];
            (shape, rect(frame))
        }
        Recognized::Polygon(points) => {
            let points: Vec<(f64, f64)> = points
                .iter()
                .map(|p| (f64::from(to_twip(p.0).0), f64::from(to_twip(p.1).0)))
                .collect();
            let shape = Shape {
                geometry: outline_geometry(&points, false, true),
                ..crate::gallery::shape_by_name("rect")
            };
            (shape, frame_around(&points))
        }
    };
    shape.fill = Fill::None;
    let tone = Tone::solid(ColorValue::Rgb(pen.color));
    let ends = shape.line.take();
    let line = Line::new(tone, pen.width as f64 / 12_700.0);
    shape.line = Some(match ends {
        Some(old) => Line {
            tone: line.tone,
            width: line.width,
            ..old
        },
        None => line,
    });
    (shape, frame)
}

/// The frame around points in twips.
pub(crate) fn frame_around(points: &[(f64, f64)]) -> RectTwip {
    let twip = |v: f64| Twip(v.round() as i32);
    let start = points.first().copied().unwrap_or_default();
    let [l, t, r, b] = points
        .iter()
        .fold([start.0, start.1, start.0, start.1], |[l, t, r, b], p| {
            [l.min(p.0), t.min(p.1), r.max(p.0), b.max(p.1)]
        });
    RectTwip::new(twip(l), twip(t), twip(r - l), twip(b - t))
}

impl AppController {
    pub fn pens(&self) -> Vec<InkPen> {
        if self.settings.pens.is_empty() {
            InkPen::usual()
        } else {
            self.settings.pens.clone()
        }
    }

    pub(crate) fn chosen_pen(&self) -> Option<InkPen> {
        match self.ink.tool? {
            InkTool::Pen(n) => self.pens().get(n).copied(),
            _ => None,
        }
    }

    fn use_ink_tool(&mut self, tool: InkTool) {
        self.close_popups();
        self.stop_replay();
        self.drawing = None;
        self.by_hand = None;
        self.table_tool = None;
        // Selected ink can still be turned into shapes when a pen is taken.
        self.deselect_object();
        if self.doc.hide_ink {
            self.show_ink(true);
        }
        self.ink.tool = Some(tool);
        self.say(match tool {
            InkTool::Pen(_) => "Drag on the page to draw. Press Esc to stop",
            InkTool::Eraser => "Click or drag along ink to erase it. Press Esc to stop",
            InkTool::Lasso => "Drag around ink and objects to select them",
            InkTool::Frame => "Drag a rectangle around objects to select them",
        });
    }

    pub(crate) fn put_pen_away(&mut self) {
        self.ink.tool = None;
        self.ink.way = Way::default();
        if self.drag_mode == DragMode::Ink {
            self.drag_mode = DragMode::None;
        }
        self.status_message = None;
    }

    pub(crate) fn run_ink_command(&mut self, command: InkCommand) {
        match command {
            InkCommand::Select => {
                self.stop_replay();
                self.put_pen_away();
            }
            InkCommand::Use(tool) => {
                if self.ink.tool == Some(tool) && !matches!(tool, InkTool::Pen(_)) {
                    self.put_pen_away();
                } else {
                    self.use_ink_tool(tool);
                }
            }
            InkCommand::Eraser(kind) => {
                self.ink.eraser = kind;
                self.use_ink_tool(InkTool::Eraser);
            }
            InkCommand::Pick(tip) => match self.pens().iter().position(|p| p.tip == tip) {
                Some(n) => self.use_ink_tool(InkTool::Pen(n)),
                None => self.add_pen(tip),
            },
            InkCommand::Add(tip) => self.add_pen(tip),
            InkCommand::Remove => {
                let mut pens = self.pens();
                let Some(InkTool::Pen(n)) = self.ink.tool.filter(|_| pens.len() > 1) else {
                    self.say("One pen has to stay");
                    return;
                };
                pens.remove(n);
                self.keep_pens(pens);
                self.put_pen_away();
            }
            InkCommand::Color(color) => self.change_pen(|pen| pen.color = color),
            InkCommand::Width(width) => self.change_pen(|pen| pen.width = width),
            InkCommand::ToShape => self.ink_to_shape(),
            InkCommand::Replay => self.start_replay(),
            InkCommand::Hide => {
                self.stop_replay();
                self.put_pen_away();
                self.deselect_object();
                let show = self.doc.hide_ink;
                self.show_ink(show);
                self.say(if show {
                    "Ink is shown"
                } else {
                    "Ink is hidden"
                });
            }
        }
    }

    fn show_ink(&mut self, show: bool) {
        self.doc.hide_ink = !show;
        self.relayout();
    }

    fn keep_pens(&mut self, pens: Vec<InkPen>) {
        self.settings.pens = pens;
        self.save_settings();
    }

    fn add_pen(&mut self, tip: PenTip) {
        let mut pens = self.pens();
        if pens.len() >= 12 {
            self.say("There is no room for more pens. Delete one first");
            return;
        }
        let usual = InkPen::usual().into_iter().find(|p| p.tip == tip);
        pens.extend(usual);
        let last = pens.len() - 1;
        self.keep_pens(pens);
        self.use_ink_tool(InkTool::Pen(last));
    }

    fn change_pen(&mut self, change: impl Fn(&mut InkPen)) {
        let mut pens = self.pens();
        let Some(InkTool::Pen(n)) = self.ink.tool else {
            self.say("Choose a pen first");
            return;
        };
        if let Some(pen) = pens.get_mut(n) {
            change(pen);
        }
        self.keep_pens(pens);
    }

    // ----------------------------------------------------------------------------------- pointer

    pub(crate) fn begin_ink(&mut self, x: f32, y: f32) -> bool {
        if self.ink.replay.is_some() {
            self.stop_replay();
            return true;
        }
        if self.ink.tool.is_none() {
            return false;
        }
        self.close_popups();
        if let Some((page, at)) = self.page_point(x, y) {
            let number = self.ink.way.number + 1;
            self.ink.way = Way {
                page,
                points: Vec::new(),
                number,
            };
            self.drag_mode = DragMode::Ink;
            self.add_to_way(at);
        }
        true
    }

    /// The place on the page where the way began, for a point of the window.
    fn point_on_page(&self, page: usize, x: f32, y: f32) -> Option<PointTwip> {
        let rects = self.page_rects();
        let (_, [px, py, ..]) = rects.into_iter().find(|(i, _)| *i == page)?;
        let dpi = self.effective_dpi();
        Some(PointTwip {
            x: Twip::from_px_f32(x - px, dpi),
            y: Twip::from_px_f32(y - py, dpi),
        })
    }

    pub(crate) fn continue_ink(&mut self, x: f32, y: f32) {
        if let Some(at) = self.point_on_page(self.ink.way.page, x, y) {
            self.add_to_way(at);
        }
    }

    fn add_to_way(&mut self, at: PointTwip) {
        let Some(page) = self.layout.pages.get(self.ink.way.page) else {
            return;
        };
        let (x, y) = (
            at.x.clamp_range(Twip::ZERO, page.width),
            at.y.clamp_range(Twip::ZERO, page.height),
        );
        let force = self.ink.force.map_or(USUAL_FORCE, |f| {
            (f.clamp(0.02, 1.0) * f32::from(i16::MAX)) as u16
        });
        let point = InkPoint {
            x: to_ink(x).round() as i32,
            y: to_ink(y).round() as i32,
            force,
        };
        let same = |p: &InkPoint| (p.x, p.y) == (point.x, point.y);
        if self.ink.way.points.last().is_some_and(same) {
            return;
        }
        self.ink.way.points.push(point);
        if self.ink.tool == Some(InkTool::Eraser) {
            self.erase_ink_at(point);
        }
    }

    pub(crate) fn finish_ink(&mut self) {
        self.drag_mode = DragMode::None;
        let way = Way {
            number: self.ink.way.number,
            ..Way::default()
        };
        let way = std::mem::replace(&mut self.ink.way, way);
        if way.points.is_empty() {
            return;
        }
        match self.ink.tool {
            Some(InkTool::Pen(_)) => {
                if let Some(pen) = self.chosen_pen() {
                    let stroke = InkStroke {
                        pen,
                        points: way.points,
                    };
                    self.add_stroke(way.page, stroke);
                }
            }
            Some(InkTool::Lasso | InkTool::Frame) => {
                let outline = self.lasso_outline(&way.points);
                self.select_inside(way.page, &outline);
            }
            Some(InkTool::Eraser) | None => {}
        }
    }

    fn lasso_outline(&self, points: &[InkPoint]) -> Vec<(f64, f64)> {
        let place = |p: &InkPoint| (f64::from(p.x), f64::from(p.y));
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            return Vec::new();
        };
        if self.ink.tool == Some(InkTool::Frame) {
            let (a, b) = (place(first), place(last));
            return vec![a, (b.0, a.1), b, (a.0, b.1)];
        }
        points.iter().map(place).collect()
    }

    // ------------------------------------------------------------------------------------- ink

    /// The object for ink that is on a page. Its points are places on that page.
    fn ink_float(&self, page: usize, ink: Ink, media_id: String) -> Option<FloatingObject> {
        let [left, top, ..] = ink.bounds();
        let edge = ink.margin();
        let (width, height) = ink.natural_size();
        let (x, y) = (to_twip(left) - edge, to_twip(top) - edge);
        let (anchor, para_top) = self.anchor_near(page, y)?;
        let origin = self.layout.pages.get(page)?.body_rect.x;
        let marks = ink.strokes.iter().all(|s| s.pen.tip == PenTip::Highlighter);
        Some(FloatingObject {
            anchor_para: anchor,
            x_offset: x - origin,
            y_offset: y - para_top,
            width,
            height,
            // Marks are behind the text, so that it stays easy to read.
            wrap_mode: if marks {
                WrapMode::BehindText
            } else {
                WrapMode::InFrontOfText
            },
            rel_h: AnchorRelH::Margin,
            rel_v: AnchorRelV::Paragraph,
            z: self.top_layer(),
            content: ink_content(ink, media_id, ObjectTransform::default()),
            ..FloatingObject::default()
        })
    }

    fn add_stroke(&mut self, page: usize, stroke: InkStroke) {
        if self.ink.to_shape && stroke.pen.tip != PenTip::Highlighter {
            let places = stroke.points.iter();
            let places: Vec<_> = places.map(|p| (f64::from(p.x), f64::from(p.y))).collect();
            if let Some(found) = recognize(&places) {
                let (shape, rect) = shape_of(&found, stroke.pen);
                let id = self.next_float_id();
                if let Some(float) = self.float_for(id, page, shape, rect) {
                    let after = self.doc.selection;
                    self.commit_in_place("Ink to Shape", vec![upsert(float)], after);
                }
                return;
            }
        }
        let ink = Ink::new(vec![stroke]);
        let mut ops = Vec::new();
        let media_id = self.ink_picture(&ink, &mut ops);
        let Some(float) = self.ink_float(page, ink, media_id) else {
            return;
        };
        ops.push(upsert(FloatingObject {
            id: self.next_float_id(),
            ..float
        }));
        self.commit_in_place("Ink", ops, self.doc.selection);
    }

    fn float_for(
        &self,
        id: u32,
        page: usize,
        shape: Shape,
        rect: RectTwip,
    ) -> Option<FloatingObject> {
        let (anchor, top) = self.anchor_near(page, rect.y)?;
        let origin = self.layout.pages.get(page)?.body_rect.x;
        Some(FloatingObject {
            id,
            anchor_para: anchor,
            x_offset: rect.x - origin,
            y_offset: rect.y - top,
            width: rect.width,
            height: rect.height,
            wrap_mode: WrapMode::InFrontOfText,
            rel_h: AnchorRelH::Margin,
            rel_v: AnchorRelV::Paragraph,
            z: self.top_layer(),
            content: FloatContent::Shape(Box::new(shape)),
            ..FloatingObject::default()
        })
    }

    /// Adds a picture of ink for programs that know none, and gives its name.
    fn ink_picture(&self, ink: &Ink, ops: &mut Vec<DocOp>) -> String {
        let graphic = Graphic::Ink(ink.clone());
        let Some(bytes) = self.clear_picture_of(&graphic, ink.natural_size()) else {
            return String::new();
        };
        let taken = ops.iter().filter(|op| matches!(op, DocOp::AddMedia { .. }));
        let media_id = self.new_media_id("png", taken.count());
        ops.push(DocOp::AddMedia {
            media_id: media_id.clone(),
            bytes,
        });
        media_id
    }

    /// Ink on a page with its place, the one in front last.
    fn ink_on(&self, page: usize) -> Vec<(u32, RectTwip, ObjectTransform, &Ink)> {
        let placed = self.layout.pages.get(page).into_iter();
        let mut all: Vec<_> = placed
            .flat_map(|p| &p.floats)
            .filter_map(|placed| {
                let float = self.doc.floats.get(&placed.float_id)?;
                let ink = float.graphic()?.ink()?;
                Some((
                    float.z,
                    placed.float_id,
                    placed.rect,
                    float.transform(),
                    ink,
                ))
            })
            .collect();
        all.sort_by_key(|(z, id, ..)| (*z, *id));
        let ink = all.into_iter();
        ink.map(|(_, id, rect, transform, ink)| (id, rect, transform, ink))
            .collect()
    }

    fn erase_ink_at(&mut self, at: InkPoint) {
        let at = (f64::from(at.x), f64::from(at.y));
        let kind = self.ink.eraser;
        let whole = kind == Eraser::Stroke;
        let mut ops = Vec::new();
        for (id, rect, transform, ink) in self.ink_on(self.ink.way.page) {
            let placed = Placed::new(ink, rect, transform);
            let (sx, sy) = placed.scale();
            let radius = kind.radius() / f64::midpoint(sx, sy).max(1e-6);
            let mut left = ink.clone();
            if !left.erase(placed.to_ink(at), radius, whole) {
                continue;
            }
            if left.strokes.is_empty() {
                ops.push(DocOp::RemoveFloat { id });
                continue;
            }
            left.origin = None;
            let Some(old) = self.doc.floats.get(&id) else {
                continue;
            };
            // What is left stays where it is, so the frame gets smaller around it.
            let [bx, by, bw, bh] = left.bounds();
            let middle = placed.to_page((bx + bw / 2.0, by + bh / 2.0));
            let edge = to_ink(left.margin()) * 2.0;
            let size = (
                to_twip((bw * sx).max(1.0) + edge),
                to_twip((bh * sy).max(1.0) + edge),
            );
            let corner = (
                to_twip(middle.0) - Twip(size.0.0 / 2),
                to_twip(middle.1) - Twip(size.1.0 / 2),
            );
            let mut new = old.clone();
            new.x_offset += corner.0 - rect.x;
            new.y_offset += corner.1 - rect.y;
            (new.width, new.height) = size;
            let media_id = self.ink_picture(&left, &mut ops);
            new.content = ink_content(left, media_id, transform);
            ops.push(upsert(new));
        }
        if ops.is_empty() {
            return;
        }
        let way = self.ink.way.number;
        let selection = self.doc.selection;
        let scroll = self.scroll_y_px;
        let tx = Transaction::new("Erase Ink", ops).with_selections(selection, selection);
        self.commit_tx(tx.with_coalesce(CoalesceKey::Erase { way }, 1_000));
        self.scroll_y_px = scroll;
        self.clamp_scroll();
    }

    /// Whether the pointer is on a line of ink, not only in the frame around it.
    pub(crate) fn is_on_ink(&self, object: ObjectRef, x: f32, y: f32) -> bool {
        let ObjectRef::Float(id) = object else {
            return true;
        };
        let is_ink = |id: u32| self.doc.floats.get(&id)?.graphic()?.ink();
        if self.selected_float == Some(id) || is_ink(id).is_none() {
            return true;
        }
        let Some((page, at)) = self.page_point(x, y) else {
            return false;
        };
        let on_page = self.ink_on(page).into_iter();
        let mut own = on_page.filter(|(own, ..)| *own == id);
        own.any(|(_, rect, transform, ink)| {
            let placed = Placed::new(ink, rect, transform);
            let (sx, sy) = placed.scale();
            let radius = 120.0 / f64::midpoint(sx, sy).max(1e-6);
            ink.touches(placed.to_ink((to_ink(at.x), to_ink(at.y))), radius)
        })
    }

    fn select_inside(&mut self, page: usize, outline: &[(f64, f64)]) {
        let mut found = Vec::new();
        let floats = self.layout.pages.get(page).map(|p| p.floats.clone());
        for placed in floats.into_iter().flatten() {
            let Some(float) = self.doc.floats.get(&placed.float_id) else {
                continue;
            };
            let transform = float.transform();
            let ink = float.graphic().and_then(Graphic::ink);
            let places = match ink {
                Some(_) if self.doc.hide_ink => continue,
                Some(ink) => Placed::new(ink, placed.rect, transform).places(),
                None => {
                    let r = transform.bounding_rect(placed.rect);
                    let (l, t) = (to_ink(r.x), to_ink(r.y));
                    let (w, h) = (to_ink(r.width), to_ink(r.height));
                    vec![(l, t), (l + w, t), (l + w, t + h), (l, t + h)]
                }
            };
            let inside = places.iter().filter(|p| is_inside(**p, outline)).count();
            // A few points of ink may stick out, but nothing of other objects.
            let enough = if ink.is_some() {
                inside * 10 >= places.len() * 7
            } else {
                inside == places.len()
            };
            if enough {
                found.push(placed.float_id);
            }
        }
        let tab = self.active_tab;
        self.deselect_object();
        let Some((first, others)) = found.split_first() else {
            self.say("There is nothing inside of the line");
            return;
        };
        self.pick_object(*first);
        for id in others {
            if !self.selected_floats().contains(id) {
                self.add_to_selection(*id);
            }
        }
        // The pointer is needed to move what was selected.
        self.put_pen_away();
        let count = self.selected_floats().len();
        self.active_tab = if tab == RibbonTab::Draw {
            tab
        } else {
            self.active_tab
        };
        self.say(match count {
            1 => "1 object selected".to_string(),
            n => format!("{n} objects selected"),
        });
    }

    // ------------------------------------------------------------------------------ ink to shape

    fn ink_to_shape(&mut self) {
        let ids = self.selected_floats();
        let is_ink = |id: &u32| {
            let graphic = self.doc.floats.get(id).and_then(FloatingObject::graphic);
            graphic.is_some_and(|g| g.ink().is_some())
        };
        let ids: Vec<u32> = ids.into_iter().filter(is_ink).collect();
        if ids.is_empty() {
            self.ink.to_shape = !self.ink.to_shape;
            if self.ink.to_shape {
                if self.chosen_pen().is_none() {
                    self.run_ink_command(InkCommand::Pick(PenTip::Pen));
                }
                self.say("Draw a rectangle, a circle, a triangle, a line or an arrow");
            } else {
                self.say("Ink stays as it is drawn");
            }
            return;
        }
        let mut ops = Vec::new();
        for page in 0..self.layout.pages.len() {
            for (id, rect, transform, ink) in self.ink_on(page) {
                let [stroke] = &ink.strokes[..] else {
                    continue;
                };
                if !ids.contains(&id) {
                    continue;
                }
                let places = Placed::new(ink, rect, transform).places();
                let Some(found) = recognize(&places) else {
                    continue;
                };
                let (shape, rect) = shape_of(&found, stroke.pen);
                if let Some(float) = self.float_for(id, page, shape, rect) {
                    let z = self.doc.floats.get(&id).map_or(0, |f| f.z);
                    ops.push(upsert(FloatingObject { z, ..float }));
                }
            }
        }
        if ops.is_empty() {
            self.say("This does not look like a shape Kata knows");
            return;
        }
        self.commit_in_place("Ink to Shape", ops, self.doc.selection);
    }

    // ------------------------------------------------------------------------------------ replay

    pub fn replays_ink(&self) -> bool {
        self.ink.replay.is_some()
    }

    fn start_replay(&mut self) {
        self.stop_replay();
        let pages = 0..self.layout.pages.len();
        let strokes: VecDeque<_> = pages
            .flat_map(|page| {
                let ink = self.ink_on(page).into_iter();
                ink.map(move |(_, rect, transform, ink)| (page, rect, transform, ink.clone()))
            })
            .collect();
        let Some((page, rect, ..)) = strokes.front() else {
            self.say("There is no ink to show again");
            return;
        };
        let (page, top) = (*page, rect.y);
        self.put_pen_away();
        self.deselect_object();
        self.show_place(page, top);
        let points = strokes.iter().map(|(.., ink)| ink.point_count()).sum();
        let was_hidden = self.doc.hide_ink;
        self.show_ink(false);
        self.ink.replay = Some(Replay {
            points,
            shown: 0.0,
            for_ms: (strokes.len() as f64 * 600.0).clamp(1_500.0, 20_000.0),
            strokes,
            was_hidden,
        });
        self.say("Showing how the ink was drawn. Press Esc to stop");
    }

    pub(crate) fn stop_replay(&mut self) {
        if let Some(replay) = self.ink.replay.take() {
            self.show_ink(!replay.was_hidden);
            self.status_message = None;
        }
    }

    /// Draws the next bit of ink that is shown again.
    pub fn advance_replay(&mut self, ms: f64) {
        let Some(replay) = &mut self.ink.replay else {
            return;
        };
        replay.shown += replay.points as f64 * ms / replay.for_ms;
        if replay.shown >= replay.points as f64 {
            self.stop_replay();
        }
    }

    // ------------------------------------------------------------------------------ on the screen

    /// What is drawn over a page while a tool is used.
    pub(crate) fn ink_overlay(&self, page: usize) -> Vec<DrawCommand> {
        let mut out = Vec::new();
        if let Some(replay) = &self.ink.replay {
            let mut left = replay.shown as usize;
            for (own, rect, transform, ink) in &replay.strokes {
                if *own == page && left > 0 {
                    out.push(DrawCommand::PushTransform {
                        frame: *rect,
                        transform: *transform,
                    });
                    out.extend(ink_commands(ink, *rect, Some(left)));
                    out.push(DrawCommand::PopTransform);
                }
                left = left.saturating_sub(ink.point_count());
            }
        }
        let way = &self.ink.way;
        if self.drag_mode != DragMode::Ink || way.page != page || way.points.is_empty() {
            return out;
        }
        if let Some(pen) = self.chosen_pen() {
            let points = way.points.clone();
            let ink = Ink::new(vec![InkStroke { pen, points }]);
            let [left, top, ..] = ink.bounds();
            let (w, h) = ink.natural_size();
            let edge = ink.margin();
            let rect = RectTwip::new(to_twip(left) - edge, to_twip(top) - edge, w, h);
            out.extend(ink_commands(&ink, rect, None));
        } else if matches!(self.ink.tool, Some(InkTool::Lasso | InkTool::Frame)) {
            let outline = self.lasso_outline(&way.points);
            let ends = outline.iter().skip(1).chain(outline.first());
            for (a, b) in outline.iter().zip(ends) {
                out.push(DrawCommand::StrokeLine {
                    x0: to_twip(a.0),
                    y0: to_twip(a.1),
                    x1: to_twip(b.0),
                    y1: to_twip(b.1),
                    width: Twip(18),
                    dashed: self.ink.tool == Some(InkTool::Frame),
                    dotted: false,
                    color: Color::rgb(0x2B, 0x57, 0x9A),
                });
            }
        }
        out
    }

    /// The size of the eraser on the screen, for its circle at the pointer.
    pub(crate) fn eraser_px(&self) -> Option<f32> {
        (self.ink.tool == Some(InkTool::Eraser)).then(|| {
            let radius = self.ink.eraser.radius() / PER_INCH;
            radius as f32 * self.effective_dpi()
        })
    }
}

fn ink_content(ink: Ink, media_id: String, transform: ObjectTransform) -> FloatContent {
    FloatContent::Image {
        media_id,
        crop: ImageCrop::default(),
        alt: String::new(),
        transform,
        format: Box::new(PictureFormat {
            graphic: Some(Box::new(Graphic::Ink(ink))),
            ..PictureFormat::default()
        }),
    }
}

const _: () = assert!(INK_UNIT * 2_540 == 914_400);
