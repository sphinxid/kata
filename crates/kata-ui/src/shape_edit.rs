//! Making, arranging and changing shapes, text boxes and `WordArt`.

use std::collections::{BTreeMap, BTreeSet};

use kata_layout::geometry::drag_handle;
use kata_model::shape::{Fill, Geometry, Line, Shape, TextAnchor, TextTurn, Tone};
use kata_model::{
    Alignment, AnchorRelH, AnchorRelV, Block, ColorValue, DocOp, DocPos, FloatContent,
    FloatingObject, Holder, Paragraph, ParagraphProps, Run, RunProps, Selection, Table,
    TextEffects, ThemeColorSlot, WrapMode,
};
use kata_primitives::{Color, HalfPt, NodeId, PointTwip, RectTwip, Twip};

use crate::controller::{AppController, DragMode};
use crate::object_edit::upsert;
use crate::object_geometry::{DragKind, ObjectRef, ObjectState};

/// Something that is drawn by dragging on the page.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Drawing {
    /// A preset by its name in the file format.
    Shape(&'static str),
    TextBox {
        vertical: bool,
    },
    Canvas,
    /// Bends through the points that are clicked.
    Curve,
    /// Straight between clicked points, by hand while the button is down.
    Freeform,
    Scribble,
}

/// A copied object with its own text.
#[derive(Clone, Debug)]
pub struct PackedObject {
    float: FloatingObject,
    paragraphs: Vec<Paragraph>,
    tables: Vec<Table>,
    media: kata_model::Files,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
    DistributeHorizontally,
    DistributeVertically,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Order {
    Forward,
    Backward,
    ToFront,
    ToBack,
    InFrontOfText,
    BehindText,
}

/// Where a drag on the page began.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DrawDrag {
    pub what: Drawing,
    pub page: usize,
    pub start: PointTwip,
    pub now: PointTwip,
}

const INCH: Twip = Twip(Twip::PER_INCH);

impl DrawDrag {
    /// The frame and whether it was drawn to the left and upwards.
    pub fn frame(&self, equal_sides: bool) -> (RectTwip, bool, bool) {
        let (dx, dy) = (self.now.x - self.start.x, self.now.y - self.start.y);
        let small = dx.0.abs().max(dy.0.abs()) < 60;
        let line = matches!(self.what, Drawing::Shape(name)
            if crate::gallery::shape_by_name(name).geometry.is_line());
        let (mut w, mut h) = if small {
            // Just a click
            match self.what {
                Drawing::Canvas => (Twip(7200), Twip(3600)),
                Drawing::TextBox { .. } => (Twip(2880), INCH),
                _ => (INCH, INCH),
            }
        } else {
            (dx, dy)
        };
        if equal_sides && !small {
            if line {
                // Level, upright or halfway between
                if w.0.abs() > h.0.abs() * 2 {
                    h = Twip::ZERO;
                } else if h.0.abs() > w.0.abs() * 2 {
                    w = Twip::ZERO;
                }
            }
            if w.0 != 0 && h.0 != 0 {
                let side = w.0.abs().max(h.0.abs());
                (w, h) = (Twip(side * w.0.signum()), Twip(side * h.0.signum()));
            }
        }
        let least = if line { 0 } else { 60 };
        let rect = RectTwip::new(
            self.start.x + w.min(Twip::ZERO),
            self.start.y + h.min(Twip::ZERO),
            Twip(w.0.abs().max(least)),
            Twip(h.0.abs().max(least)),
        );
        (rect, w.0 < 0, h.0 < 0)
    }
}

/// How a new shape looks, as in Word: filled with the first accent colour of the theme.
pub(crate) fn new_shape(name: &str) -> Shape {
    let geometry = Geometry::preset(name);
    let accent = Tone::theme(ThemeColorSlot::Accent1);
    let line = Line::new(accent.clone(), if geometry.is_line() { 0.5 } else { 1.0 });
    let mut shape = Shape {
        fill: if geometry.is_line() {
            Fill::None
        } else {
            Fill::Solid(accent)
        },
        line: Some(line),
        geometry,
        ..Shape::default()
    };
    shape.text.anchor = TextAnchor::Middle;
    shape
}

fn ids_of(blocks: &[Block]) -> impl Iterator<Item = NodeId> + '_ {
    blocks.iter().filter_map(|b| match b {
        Block::Paragraph(id) => Some(*id),
        Block::Table(_) => None,
    })
}

impl AppController {
    /// Where a new object belongs: the paragraph with the cursor, or the first one if the cursor
    /// is in a header, a note or another object.
    pub(crate) fn anchor_here(&self) -> NodeId {
        let here = self.doc.selection.head.paragraph;
        if self.doc.find_paragraph_location(here).is_some() {
            here
        } else {
            self.doc.first_paragraph_id()
        }
    }

    /// The object whose text has the cursor, if that is selected.
    pub(crate) fn text_object(&self) -> Option<u32> {
        let selected = self.selected_float?;
        let here = self.doc.selection.head.paragraph;
        match self.doc.text_holder(here) {
            Some((Holder::Float(id), _)) if id == selected => Some(id),
            _ => None,
        }
    }

    /// Escape: from the text of an object to the object.
    pub(crate) fn leave_object_text(&mut self) {
        if let Some(fl) = self.text_object().and_then(|id| self.doc.floats.get(&id)) {
            self.doc.selection = Selection::caret(DocPos::body(fl.anchor_para, 0));
            self.pending_run_props = None;
        }
    }

    /// The place in the text of an object at a point of the window. Text boxes take clicks
    /// anywhere inside, other shapes only on their text.
    fn object_text_at(&self, id: u32, x: f32, y: f32) -> Option<DocPos> {
        let (page, point) = self.page_point(x, y)?;
        let shape = self.doc.floats.get(&id)?.shape()?;
        let text = self.layout.pages.get(page)?;
        let text = text.texts.iter().find(|t| t.float_id == id)?;
        if !text.contains(point) {
            return None;
        }
        let inside = text.off_page(point);
        let on_line = |l: &kata_layout::PlacedLine| {
            let (top, height) = l.text_span();
            let left = l.x + l.line.x_start - Twip(80);
            let right = left + l.line.content_width + Twip(160);
            inside.y >= top && inside.y <= top + height && inside.x >= left && inside.x <= right
        };
        if !shape.text_box && !text.lines.iter().any(on_line) {
            return None;
        }
        self.layout.hit_test_object(page, id, point)
    }

    /// Whether the pointer is over the text of an object, where a click places the cursor.
    pub(crate) fn points_at_text(&self, x: f32, y: f32) -> bool {
        if self.popup_open() || self.doc.floats.is_empty() || self.drag_mode != DragMode::None {
            return false;
        }
        let Some((page, point)) = self.page_point(x, y) else {
            return false;
        };
        let on_handle = self
            .selected_object()
            .and_then(|o| self.object_frame(o, (x, y)));
        let on_handle = on_handle.is_some_and(|f| {
            f.handles()
                .any(|(_, (hx, hy))| (hx - x).hypot(hy - y) < 9.0)
        });
        let text = self.layout.text_at(page, point).map(|t| t.float_id);
        !on_handle && text.is_some_and(|id| self.object_text_at(id, x, y).is_some())
    }

    /// A press on an object: into its text, or to select and move it.
    pub(crate) fn press_object(&mut self, object: ObjectRef, x: f32, y: f32) {
        if self.selected_object() == Some(object) && self.selected_diagram().is_some() {
            self.choose_entry_at(object, x, y);
        }
        if self.clicks == 2 && self.open_object(object) {
            return;
        }
        let ObjectRef::Float(id) = object else {
            self.begin_object_drag(object, DragKind::Move, x, y);
            return;
        };
        let mods = self.held_modifiers;
        let in_text = self.text_object() == Some(id);
        if (mods.shift || mods.primary()) && !in_text {
            self.add_to_selection(id);
            return;
        }
        if let Some(pos) = self.object_text_at(id, x, y).filter(|_| !self.cropping) {
            if self.selected_float != Some(id) || !self.also_selected.is_empty() {
                self.select_object(ObjectRef::Float(id));
            }
            match self.clicks {
                2 => self.select_word_at(pos),
                3 => self.select_paragraph(pos.paragraph),
                _ => {
                    self.update_selection_head(pos, mods.shift && in_text);
                    self.drag_mode = DragMode::SelectText;
                }
            }
            return;
        }
        if self.clicks == 2 && self.write_in(id) {
            return;
        }
        self.leave_object_text();
        self.click_into = None;
        let group = self.doc.floats.get(&id).and_then(|f| f.group);
        let selected = self.selected_floats().contains(&id);
        if selected && !self.also_selected.is_empty() {
            // Several objects move together.
            let drag_as = self.selected_object().unwrap_or(object);
            self.begin_object_drag(drag_as, DragKind::Move, x, y);
            return;
        }
        if group.is_some() && !self.inside_group && selected {
            // Without moving, a second click goes to the object in the group.
            self.click_into = Some(id);
        } else {
            self.pick_object(id);
        }
        if let Some(object) = self.selected_object() {
            self.begin_object_drag(object, DragKind::Move, x, y);
        }
    }

    /// Puts the cursor at the end of the text of the selected shape, which gets a paragraph if it
    /// has none. Pictures, lines and several objects take no text.
    pub(crate) fn write_in_selected(&mut self) -> bool {
        if !self.also_selected.is_empty() {
            return false;
        }
        let Some(ObjectRef::Float(id)) = self.selected_object() else {
            return false;
        };
        self.write_in(id)
    }

    pub(crate) fn write_in(&mut self, id: u32) -> bool {
        let Some(shape) = self.doc.floats.get(&id).and_then(FloatingObject::shape) else {
            return false;
        };
        if shape.geometry.is_line() || shape.canvas {
            return false;
        }
        if shape.blocks.is_empty() {
            // White letters in the middle, as in Word, unless the shape has no dark fill.
            let filled = shape.fill.main_tone().map(|t| t.resolve(&self.doc.theme));
            let dark = filled.is_some_and(|c| {
                let light = u32::from(c.r) * 3 + u32::from(c.g) * 6 + u32::from(c.b);
                c.a > 100 && light < 1700
            });
            let slot = if dark {
                ThemeColorSlot::Light1
            } else {
                ThemeColorSlot::Dark1
            };
            let color = ColorValue::Theme {
                slot,
                tint: None,
                shade: None,
            };
            let mut para = Paragraph::new(
                self.doc.alloc_node_id(),
                ParagraphProps {
                    alignment: Some(Alignment::Center),
                    space_after: Some(Twip::ZERO),
                    ..ParagraphProps::default()
                },
            );
            para.runs = vec![Run::text(
                String::new(),
                RunProps {
                    color: Some(color.clone()),
                    ..RunProps::default()
                },
            )];
            let pid = para.id;
            let mut float = self.doc.floats[&id].clone();
            if let Some(shape) = float.shape_mut() {
                shape.blocks = vec![Block::Paragraph(pid)];
            }
            let op = DocOp::UpsertFloat {
                float,
                owned_paragraphs: vec![para],
                owned_tables: Vec::new(),
            };
            self.commit_in_place("Add Text", vec![op], self.doc.selection);
            self.pending_run_props = Some(RunProps {
                color: Some(color),
                ..RunProps::default()
            });
        }
        let ids = ids_of(self.doc.blocks_of(Holder::Float(id)));
        let Some(last) = ids.last() else {
            return false;
        };
        let end = self.doc.paragraph(last).map_or(0, Paragraph::logical_len);
        self.doc.selection = Selection::caret(DocPos::body(last, end));
        self.selected_float = Some(id);
        self.also_selected.clear();
        true
    }

    /// Adds objects as one step and selects the first.
    fn add_floats(&mut self, label: &str, mut ops: Vec<DocOp>, first: u32, after: Selection) {
        let extra = std::mem::take(&mut ops);
        self.selected_float = None;
        self.commit_in_place(label, extra, after);
        if self.doc.floats.contains_key(&first) {
            self.pick_object(first);
        }
    }

    /// Adds a shape as one step and selects it. `place` counts from the margin and the paragraph.
    pub(crate) fn add_shape(
        &mut self,
        label: &str,
        shape: Shape,
        text: Vec<Paragraph>,
        anchor: NodeId,
        place: RectTwip,
        wrap_mode: WrapMode,
    ) -> u32 {
        self.pending_run_props = None;
        let id = self.next_float_id();
        let float = FloatingObject {
            id,
            anchor_para: anchor,
            x_offset: place.x,
            y_offset: place.y,
            width: place.width,
            height: place.height,
            wrap_mode,
            rel_h: AnchorRelH::Margin,
            rel_v: AnchorRelV::Paragraph,
            content: FloatContent::Shape(Box::new(shape)),
            z: self.top_layer(),
            ..FloatingObject::default()
        };
        let op = DocOp::UpsertFloat {
            float,
            owned_paragraphs: text,
            owned_tables: Vec::new(),
        };
        self.add_floats(label, vec![op], id, self.doc.selection);
        id
    }

    fn text_box(&mut self, vertical: bool) -> (Shape, Paragraph) {
        let props = ParagraphProps::default();
        let para = Paragraph::new(self.doc.alloc_node_id(), props);
        let mut shape = Shape {
            fill: Fill::Solid(Tone::theme(ThemeColorSlot::Light1)),
            line: Some(Line::new(Tone::solid(ColorValue::Rgb(Color::BLACK)), 0.5)),
            ..Shape::text_box(vec![Block::Paragraph(para.id)])
        };
        if vertical {
            shape.text.turn = TextTurn::Right;
        }
        (shape, para)
    }

    /// An empty text box with the cursor in it.
    pub fn insert_text_box(&mut self) {
        let (shape, para) = self.text_box(false);
        let place = RectTwip::new(Twip(3600), Twip(360), Twip(3200), Twip(1200));
        let anchor = self.anchor_here();
        let id = self.add_shape(
            "Insert Text Box",
            shape,
            vec![para],
            anchor,
            place,
            WrapMode::Square,
        );
        self.write_in(id);
        self.status_message = Some("Type the text of the box".into());
    }

    /// Text drawn with effects, ready to be typed over.
    pub(crate) fn insert_word_art(&mut self, effects: TextEffects, color: ColorValue) {
        let selected = self.selected_text();
        let text = if selected.trim().is_empty() {
            "Your text here".to_string()
        } else {
            selected
        };
        let mut para = Paragraph::new(self.doc.alloc_node_id(), ParagraphProps::default());
        let props = RunProps {
            size: Some(HalfPt(72)),
            color: Some(color),
            effects: Some(Box::new(effects)),
            ..RunProps::default()
        };
        para.runs = vec![Run::text(text.clone(), props)];
        let (pid, end) = (para.id, para.logical_len());
        let mut shape = Shape {
            fill: Fill::None,
            line: None,
            ..Shape::text_box(vec![Block::Paragraph(pid)])
        };
        shape.text.grows = true;
        let width = Twip((text.chars().count() as i32 * 420 + 300).clamp(1800, 9000));
        let place = RectTwip::new(Twip(1440), Twip(200), width, Twip(1160));
        let anchor = self.anchor_here();
        let id = self.add_shape(
            "Insert WordArt",
            shape,
            vec![para],
            anchor,
            place,
            WrapMode::InFrontOfText,
        );
        self.selected_float = Some(id);
        self.doc.selection = Selection {
            anchor: DocPos::body(pid, 0),
            head: DocPos::body(pid, end),
        };
    }

    pub(crate) fn selected_text(&self) -> String {
        let sel = self.doc.selection;
        if sel.is_collapsed() {
            return String::new();
        }
        kata_io::selected_text(&self.doc, sel)
    }

    // ------------------------------------------------------------------------- drawing by dragging

    /// The next drag on the page draws this.
    pub fn start_drawing(&mut self, what: Drawing) {
        self.close_popups();
        self.deselect_object();
        self.table_tool = None;
        self.put_pen_away();
        self.by_hand = None;
        self.drawing = Some(what);
        self.say(match what {
            Drawing::Curve => "Click for each bend. Double-click, or press Enter, to finish",
            Drawing::Freeform => {
                "Click for corners or drag to draw by hand. Double-click, or press Enter, to finish"
            }
            Drawing::Scribble => "Drag on the page to draw. Press Esc to stop",
            _ => "Drag on the page to draw. Hold Shift for equal sides, press Esc to stop",
        });
    }

    pub(crate) fn begin_drawing(&mut self, x: f32, y: f32, clicks: u8) -> bool {
        let Some(what) = self.drawing else {
            return false;
        };
        if crate::freehand::is_outline(what) {
            self.press_outline(what, x, y, clicks);
            return true;
        }
        if let Some((page, start)) = self.page_point(x, y) {
            self.drag_mode = DragMode::Draw(DrawDrag {
                what,
                page,
                start,
                now: start,
            });
        }
        true
    }

    pub(crate) fn continue_drawing(&mut self, drag: DrawDrag, x: f32, y: f32) {
        let rects = self.page_rects();
        let Some((_, [px, py, ..])) = rects.into_iter().find(|(i, _)| *i == drag.page) else {
            return;
        };
        let dpi = self.effective_dpi();
        let now = PointTwip {
            x: Twip::from_px_f32(x - px, dpi),
            y: Twip::from_px_f32(y - py, dpi),
        };
        self.drag_mode = DragMode::Draw(DrawDrag { now, ..drag });
    }

    /// The body paragraph that starts on this page closest above a point, and its top.
    pub(crate) fn anchor_near(&self, page: usize, y: Twip) -> Option<(NodeId, Twip)> {
        let page = self.layout.pages.get(page)?;
        if let Some(text) = page.vertical_text() {
            // Offsets down the page are counted from the top of the lines.
            let mut own = text.lines.iter().filter(|l| {
                l.line.line_index == 0 && self.doc.find_paragraph_location(l.line.para_id).is_some()
            });
            let first = own.next()?;
            let start = RectTwip::new(first.x, first.y, Twip::ZERO, Twip::ZERO);
            return Some((first.line.para_id, text.to_page(start).y));
        }
        let starts = page.lines.iter().filter(|l| {
            l.line.line_index == 0 && self.doc.find_paragraph_location(l.line.para_id).is_some()
        });
        let place = |l: &kata_layout::PlacedLine| (l.line.para_id, l.y);
        let above = starts.clone().filter(|l| l.y <= y).max_by_key(|l| l.y);
        above
            .or_else(|| starts.min_by_key(|l| l.y))
            .or_else(|| page.lines.first())
            .map(place)
    }

    pub(crate) fn finish_drawing(&mut self, drag: DrawDrag) {
        self.drag_mode = DragMode::None;
        self.drawing = None;
        self.status_message = None;
        let (rect, flip_h, flip_v) = drag.frame(self.held_modifiers.shift);
        let Some((anchor, top)) = self.anchor_near(drag.page, rect.y) else {
            return;
        };
        let origin = self.layout.pages[drag.page].body_rect.x;
        let place = RectTwip::new(rect.x - origin, rect.y - top, rect.width, rect.height);
        let front = WrapMode::InFrontOfText;
        match drag.what {
            Drawing::Shape(name) => {
                let mut shape = crate::gallery::shape_by_name(name);
                if shape.geometry.is_line() {
                    shape.transform.flip_h = flip_h;
                    shape.transform.flip_v = flip_v;
                }
                let canvas = self.canvas_at(drag.page, drag.start);
                let id = self.add_shape("Insert Shape", shape, Vec::new(), anchor, place, front);
                if let Some(group) = canvas {
                    self.join_group(id, group);
                }
            }
            Drawing::TextBox { vertical } => {
                let (shape, para) = self.text_box(vertical);
                let label = "Insert Text Box";
                let id = self.add_shape(label, shape, vec![para], anchor, place, front);
                self.write_in(id);
            }
            Drawing::Canvas => self.insert_canvas(anchor, place),
            // These are drawn point by point.
            Drawing::Curve | Drawing::Freeform | Drawing::Scribble => {}
        }
    }

    fn insert_canvas(&mut self, anchor: NodeId, place: RectTwip) {
        let shape = Shape {
            fill: Fill::None,
            line: None,
            canvas: true,
            ..Shape::default()
        };
        let wrap = WrapMode::TopAndBottom;
        let id = self.next_float_id();
        let group = self.next_group();
        let float = FloatingObject {
            id,
            anchor_para: anchor,
            x_offset: place.x,
            y_offset: place.y,
            width: place.width,
            height: place.height,
            wrap_mode: wrap,
            rel_h: AnchorRelH::Margin,
            rel_v: AnchorRelV::Paragraph,
            content: FloatContent::Shape(Box::new(shape)),
            z: self.top_layer(),
            group: Some(group),
            ..FloatingObject::default()
        };
        self.add_floats(
            "Insert Drawing Canvas",
            vec![upsert(float)],
            id,
            self.doc.selection,
        );
    }

    /// The group of the drawing canvas at a point.
    fn canvas_at(&self, page: usize, point: PointTwip) -> Option<u32> {
        let page = self.layout.pages.get(page)?;
        page.floats.iter().rev().find_map(|placed| {
            let fl = self.doc.floats.get(&placed.float_id)?;
            (fl.shape()?.canvas && placed.rect.contains(point)).then_some(fl.group)?
        })
    }

    // ------------------------------------------------------------------------------------ groups

    pub(crate) fn next_group(&self) -> u32 {
        let groups = self.doc.floats.values().filter_map(|f| f.group);
        groups.max().map_or(1, |g| g + 1)
    }

    /// Where the objects are on their pages.
    fn placed(&self, id: u32) -> Option<(usize, RectTwip)> {
        self.layout.pages.iter().find_map(|page| {
            let placed = page.floats.iter().find(|f| f.float_id == id)?;
            Some((page.page_index, placed.rect))
        })
    }

    /// Gives an object the anchor of another one without moving it on the page.
    fn anchored_like(&self, float: &mut FloatingObject, model: &FloatingObject) {
        if let (Some((_, own)), Some((_, other))) = (self.placed(float.id), self.placed(model.id)) {
            float.x_offset = model.x_offset + own.x - other.x;
            float.y_offset = model.y_offset + own.y - other.y;
        }
        float.anchor_para = model.anchor_para;
        float.rel_h = model.rel_h;
        float.rel_v = model.rel_v;
        float.wrap_mode = model.wrap_mode;
    }

    fn join_group(&mut self, id: u32, group: u32) {
        let first = self.group_members(group).first().copied();
        let model = first.and_then(|id| self.doc.floats.get(&id)).cloned();
        if let (Some(model), Some(mut float)) = (model, self.doc.floats.get(&id).cloned()) {
            self.anchored_like(&mut float, &model);
            float.group = Some(group);
            self.commit_in_place("Draw on Canvas", vec![upsert(float)], self.doc.selection);
            self.select_object(ObjectRef::Float(id));
        }
    }

    pub(crate) fn group_selected(&mut self) {
        self.inside_group = false;
        let mut ids = self.selected_floats();
        if ids.len() < 2 {
            self.say("Select several objects first: hold Shift and click them");
            return;
        }
        let old = |id: &u32| {
            let graphic = self.doc.floats.get(id).and_then(|f| f.graphic());
            graphic.is_some_and(kata_model::Graphic::is_old)
        };
        if ids.iter().any(old) {
            self.say("Embedded objects and signature lines cannot be part of a group");
            return;
        }
        let pages: BTreeSet<_> = ids
            .iter()
            .filter_map(|id| Some(self.placed(*id)?.0))
            .collect();
        if pages.len() > 1 {
            self.say("Objects on different pages cannot be grouped");
            return;
        }
        ids.sort_by_key(|id| self.doc.floats.get(id).map(|f| (f.z, f.id)));
        let group = self.next_group();
        let Some(model) = self.doc.floats.get(&ids[0]).cloned() else {
            return;
        };
        let mut ops = Vec::new();
        // The group is one layer, where the topmost of its objects was.
        let order = self.layers();
        let top = ids.last().and_then(|id| order.iter().position(|o| o == id));
        let top = top.unwrap_or(0);
        let mut new: Vec<u32> = order[..=top.min(order.len() - 1)].to_vec();
        new.retain(|id| !ids.contains(id));
        new.extend(&ids);
        new.extend(
            order[(top + 1).min(order.len())..]
                .iter()
                .filter(|id| !ids.contains(id)),
        );
        for (z, id) in new.iter().enumerate() {
            let Some(old) = self.doc.floats.get(id) else {
                continue;
            };
            let mut float = old.clone();
            float.z = z as i64 + 1;
            if ids.contains(id) {
                self.anchored_like(&mut float, &model);
                float.group = Some(group);
            }
            if float != *old {
                ops.push(upsert(float));
            }
        }
        self.commit_in_place("Group", ops, self.doc.selection);
        self.select_object(ObjectRef::Group(group));
    }

    pub(crate) fn ungroup_selected(&mut self) {
        self.inside_group = false;
        let ids = self.selected_floats();
        let grouped = |id: &u32| self.doc.floats.get(id).is_some_and(|f| f.group.is_some());
        if !ids.iter().any(grouped) {
            self.say("Select a group first");
            return;
        }
        self.edit_floats("Ungroup", |fl| fl.group = None);
        self.selected_float = ids.first().copied();
        self.also_selected = ids.into_iter().skip(1).collect();
    }

    // ------------------------------------------------------------------------- order and position

    /// All objects from the back to the front.
    pub(crate) fn layers(&self) -> Vec<u32> {
        let floats = self.doc.floats.values();
        let mut all: Vec<_> = floats
            .map(|f| (f.wrap_mode != WrapMode::BehindText, f.z, f.id))
            .collect();
        all.sort_unstable();
        all.into_iter().map(|(_, _, id)| id).collect()
    }

    pub(crate) fn arrange_selected(&mut self, order: Order) {
        let ids = self.selected_floats();
        if ids.is_empty() {
            self.say(NO_FLOAT);
            return;
        }
        match order {
            Order::InFrontOfText => {
                self.edit_floats("Bring in Front of Text", |f| {
                    f.wrap_mode = WrapMode::InFrontOfText;
                });
                return;
            }
            Order::BehindText => {
                self.edit_floats("Send Behind Text", |f| f.wrap_mode = WrapMode::BehindText);
                return;
            }
            _ => {}
        }
        let all = self.layers();
        let is_mine = |id: &u32| ids.contains(id);
        let mine: Vec<u32> = all.iter().copied().filter(is_mine).collect();
        let others: Vec<u32> = all.iter().copied().filter(|id| !is_mine(id)).collect();
        // How many of the others are below. A group is passed as a whole.
        let edge = |id: Option<&u32>| {
            let at = id.and_then(|id| all.iter().position(|o| o == id));
            at.map_or(0, |at| all[..at].iter().filter(|o| !is_mine(o)).count())
        };
        let group = |n: usize| self.doc.floats.get(others.get(n)?).and_then(|f| f.group);
        let below = match order {
            Order::Forward => {
                let mut at = (edge(mine.last()) + 1).min(others.len());
                while at < others.len() && group(at).is_some() && group(at) == group(at - 1) {
                    at += 1;
                }
                at
            }
            Order::Backward => {
                let mut at = edge(mine.first()).saturating_sub(1);
                while at > 0 && group(at).is_some() && group(at) == group(at - 1) {
                    at -= 1;
                }
                at
            }
            Order::ToFront => others.len(),
            _ => 0,
        };
        let new = others[..below].iter().chain(&mine).chain(&others[below..]);
        let mut ops = Vec::new();
        for (z, id) in new.enumerate() {
            if let Some(old) = self.doc.floats.get(id).filter(|f| f.z != z as i64 + 1) {
                ops.push(upsert(FloatingObject {
                    z: z as i64 + 1,
                    ..old.clone()
                }));
            }
        }
        let label = match order {
            Order::Forward => "Bring Forward",
            Order::Backward => "Send Backward",
            Order::ToFront => "Bring to Front",
            _ => "Send to Back",
        };
        if ops.is_empty() {
            self.say("It is already there");
        } else {
            self.commit_in_place(label, ops, self.doc.selection);
        }
    }

    /// Selected objects with their frames as seen on the page; a group counts as one.
    fn selected_units(&self) -> Vec<(Vec<u32>, usize, RectTwip)> {
        let mut units: Vec<(Vec<u32>, Option<u32>, usize, RectTwip)> = Vec::new();
        for id in self.selected_floats() {
            let (Some(fl), Some((page, rect))) = (self.doc.floats.get(&id), self.placed(id)) else {
                continue;
            };
            let rect = fl.transform().bounding_rect(rect);
            let group = fl.group.filter(|_| !self.inside_group);
            let same = units.iter_mut().find(|u| u.1.is_some() && u.1 == group);
            if let Some(unit) = same {
                unit.0.push(id);
                unit.3 = unit.3.union(rect);
            } else {
                units.push((vec![id], group, page, rect));
            }
        }
        units
            .into_iter()
            .map(|(ids, _, p, r)| (ids, p, r))
            .collect()
    }

    /// Moves objects on the page by these distances as one step.
    fn shift_objects(&mut self, label: &str, moves: &[(Vec<u32>, Twip, Twip)]) {
        let mut ops = Vec::new();
        for (ids, dx, dy) in moves {
            for id in ids {
                if (dx.0, dy.0) != (0, 0)
                    && let Some(mut float) = self.doc.floats.get(id).cloned()
                {
                    float.x_offset += *dx;
                    float.y_offset += *dy;
                    ops.push(upsert(float));
                }
            }
        }
        if !ops.is_empty() {
            self.commit_in_place(label, ops, self.doc.selection);
        }
    }

    /// Lines objects up: one with the margins of the page, several with each other.
    pub(crate) fn align_selected(&mut self, align: Align) {
        let mut units = self.selected_units();
        let Some((_, page, first)) = units.first().cloned() else {
            self.say(NO_FLOAT);
            return;
        };
        let body = self.layout.pages.get(page).map_or(first, |p| p.body_rect);
        let alone = units.len() == 1;
        let area = if alone {
            body
        } else {
            units.iter().fold(first, |all, u| all.union(u.2))
        };
        let half = |v: Twip| Twip(v.0 / 2);
        let mut moves: Vec<(Vec<u32>, Twip, Twip)> = Vec::new();
        match align {
            Align::DistributeHorizontally | Align::DistributeVertically => {
                let across = align == Align::DistributeHorizontally;
                let span = |r: &RectTwip| {
                    if across {
                        (r.x, r.width)
                    } else {
                        (r.y, r.height)
                    }
                };
                units.sort_by_key(|u| span(&u.2).0);
                let (start, room) = span(&area);
                let used = units.iter().fold(0, |sum, u| sum + span(&u.2).1.0);
                let gaps = if alone { 2 } else { units.len() as i32 - 1 };
                let gap = (room.0 - used) / gaps.max(1);
                let mut at = if alone { start.0 + gap } else { start.0 };
                for (ids, _, rect) in units {
                    let (from, size) = span(&rect);
                    let by = Twip(at - from.0);
                    moves.push(if across {
                        (ids, by, Twip::ZERO)
                    } else {
                        (ids, Twip::ZERO, by)
                    });
                    at += size.0 + gap;
                }
            }
            _ => {
                for (ids, _, r) in units {
                    let (dx, dy) = match align {
                        Align::Left => (area.x - r.x, Twip::ZERO),
                        Align::Center => {
                            (area.x + half(area.width) - r.x - half(r.width), Twip::ZERO)
                        }
                        Align::Right => (area.right() - r.right(), Twip::ZERO),
                        Align::Top => (Twip::ZERO, area.y - r.y),
                        Align::Middle => (
                            Twip::ZERO,
                            area.y + half(area.height) - r.y - half(r.height),
                        ),
                        _ => (Twip::ZERO, area.bottom() - r.bottom()),
                    };
                    moves.push((ids, dx, dy));
                }
            }
        }
        self.shift_objects("Align Objects", &moves);
    }

    /// One of nine places between the margins, `0..=2` from the left and from the top, with the
    /// text around it.
    pub(crate) fn position_selected(&mut self, column: u8, row: u8) {
        if matches!(self.selected_object(), Some(ObjectRef::Inline { .. })) {
            self.set_selected_object_wrap(Some(WrapMode::Square));
        }
        let units = self.selected_units();
        let Some((ids, page, rect)) = units.first().cloned() else {
            self.say(NO_FLOAT);
            return;
        };
        let Some(body) = self.layout.pages.get(page).map(|p| p.body_rect) else {
            return;
        };
        let at = |n: u8, room: Twip, size: Twip| Twip((room.0 - size.0) * i32::from(n) / 2);
        let x = at(column, body.width, rect.width);
        let y = at(row, body.height, rect.height);
        let mut ops = Vec::new();
        for id in ids {
            let placed = self.placed(id);
            if let (Some(mut float), Some((_, own))) = (self.doc.floats.get(&id).cloned(), placed) {
                float.rel_h = AnchorRelH::Margin;
                float.rel_v = AnchorRelV::Margin;
                float.x_offset = x + own.x - rect.x;
                float.y_offset = y + own.y - rect.y;
                float.wrap_mode = WrapMode::Square;
                ops.push(upsert(float));
            }
        }
        self.commit_in_place("Position Object", ops, self.doc.selection);
    }

    /// Tab goes from one object to the next.
    pub(crate) fn select_next_object(&mut self, back: bool) {
        let order = self.layers();
        let at = self
            .selected_float
            .and_then(|id| order.iter().position(|o| *o == id));
        let (Some(at), n) = (at, order.len()) else {
            return;
        };
        let to = if back { (at + n - 1) % n } else { (at + 1) % n };
        self.select_object(ObjectRef::Float(order[to]));
    }

    pub(crate) fn select_all_objects(&mut self) {
        let mut all = self.layers().into_iter();
        let Some(first) = all.next() else {
            self.say("There are no floating objects in this document");
            return;
        };
        self.deselect_object();
        self.selected_float = Some(first);
        self.inside_group = false;
        self.also_selected = all.collect();
        self.active_tab = self.object_tab();
    }

    // ------------------------------------------------------------------------------------ shapes

    /// Changes every selected shape as one step.
    pub(crate) fn edit_shapes(&mut self, label: &str, edit: impl Fn(&mut Shape)) {
        let ids = self.selected_floats();
        let shape = |id: &u32| self.doc.floats.get(id).is_some_and(|f| f.shape().is_some());
        if !ids.iter().any(shape) {
            self.say("Select a shape or text box first");
            return;
        }
        self.edit_floats(label, |fl| {
            if let Some(shape) = fl.shape_mut() {
                edit(shape);
            }
        });
    }

    pub(crate) fn selected_shape(&self) -> Option<&Shape> {
        let floats = self.selected_floats();
        let mut shapes = floats
            .iter()
            .filter_map(|id| self.doc.floats.get(id)?.shape());
        shapes.next()
    }

    /// Changes the letters of the selected shapes, or the selected text in one of them.
    pub(crate) fn edit_shape_text(&mut self, label: &str, edit: impl Fn(&mut RunProps, &RunProps)) {
        let sel = self.doc.selection;
        let inside = self.text_object().is_some() || self.selected_float.is_none();
        let mut parts: Vec<(NodeId, usize, usize)> = Vec::new();
        if inside && !sel.is_collapsed() {
            for id in self.selected_paragraphs() {
                let len = self.doc.paragraph(id).map_or(0, Paragraph::logical_len);
                let (mut from, mut to) = (0, len);
                if sel.anchor.paragraph == sel.head.paragraph {
                    from = sel.anchor.byte_offset.min(sel.head.byte_offset);
                    to = sel.anchor.byte_offset.max(sel.head.byte_offset);
                }
                parts.push((id, from, to));
            }
        } else {
            for float in self.selected_floats() {
                for id in ids_of(self.doc.blocks_of(Holder::Float(float))) {
                    let len = self.doc.paragraph(id).map_or(0, Paragraph::logical_len);
                    parts.push((id, 0, len));
                }
            }
        }
        let mut ops = Vec::new();
        for (para, start, end) in parts.into_iter().filter(|(_, a, b)| a < b) {
            let Some(p) = self.doc.paragraph(para) else {
                continue;
            };
            // Each piece keeps what it has besides the change.
            let mut at = 0;
            for run in &p.runs {
                let (from, to) = (at.max(start), (at + run.logical_len()).min(end));
                at += run.logical_len();
                if from < to {
                    let mut delta = RunProps::default();
                    edit(&mut delta, &run.props);
                    ops.push(DocOp::FormatRange {
                        para,
                        start: from,
                        end: to,
                        delta,
                    });
                }
            }
        }
        if ops.is_empty() {
            self.say("Select some text, or a shape with text, first");
        } else {
            self.commit_in_place(label, ops, sel);
        }
    }

    /// Text that does not fit goes on in the next empty text box.
    pub(crate) fn link_text_box(&mut self) {
        let Some(id) = self.selected_float else {
            self.say("Select a text box first");
            return;
        };
        let taken: BTreeSet<u32> = self
            .doc
            .floats
            .values()
            .filter_map(|f| f.shape()?.next)
            .collect();
        let empty = |f: &&FloatingObject| {
            f.id != id
                && !taken.contains(&f.id)
                && f.shape().is_some_and(|s| {
                    s.text_box
                        && s.next.is_none()
                        && ids_of(&s.blocks)
                            .all(|p| self.doc.paragraph(p).is_some_and(|p| p.logical_len() == 0))
                })
        };
        let next = self.doc.floats.values().find(empty).map(|f| f.id);
        match next {
            Some(next) => {
                self.edit_shapes("Create Link", |shape| {
                    shape.next = Some(next);
                    shape.text.grows = false;
                });
                self.say("Text that does not fit goes on in the other box");
            }
            None => self.say("Insert an empty text box first; the text goes on there"),
        }
    }

    /// Moves a yellow handle, which changes the form of a shape.
    pub(crate) fn drag_shape_handle(&mut self, drag: &HandleDrag, x: f32, y: f32) {
        let Some(frame) = self.object_frame(ObjectRef::Float(drag.id), (x, y)) else {
            return;
        };
        let Some(fl) = self.doc.floats.get_mut(&drag.id) else {
            return;
        };
        let (w, h) = (
            f64::from(fl.width.0) * 635.0,
            f64::from(fl.height.0) * 635.0,
        );
        let transform = fl.transform();
        let (sin, cos) = (frame.degrees as f32).to_radians().sin_cos();
        let (dx, dy) = (x - frame.cx, y - frame.cy);
        let mut u = f64::from((dx * cos + dy * sin) / frame.w.max(1.0));
        let mut v = f64::from((-dx * sin + dy * cos) / frame.h.max(1.0));
        if transform.flip_h {
            u = -u;
        }
        if transform.flip_v {
            v = -v;
        }
        let to = ((u + 0.5) * w, (v + 0.5) * h);
        if let Some(shape) = fl.shape_mut() {
            shape.geometry = drag_handle(&drag.before, w, h, drag.handle, to);
        }
        self.doc.mark_all_dirty();
        self.relayout();
    }

    pub(crate) fn finish_shape_handle(&mut self, drag: &HandleDrag) {
        let new = self.doc.floats.get(&drag.id).cloned();
        self.cancel_shape_handle(drag);
        if let Some(float) = new {
            let changed = self.doc.floats.get(&drag.id) != Some(&float);
            if changed {
                self.commit_in_place("Adjust Shape", vec![upsert(float)], self.doc.selection);
            }
        }
        self.relayout();
    }

    pub(crate) fn cancel_shape_handle(&mut self, drag: &HandleDrag) {
        let shape = self
            .doc
            .floats
            .get_mut(&drag.id)
            .and_then(FloatingObject::shape_mut);
        if let Some(shape) = shape {
            shape.geometry = drag.before.clone();
        }
        self.doc.mark_all_dirty();
    }

    // ----------------------------------------------------------------------------------- copying

    pub(crate) fn pack_selected_objects(&self) -> Vec<PackedObject> {
        let ids = self.selected_floats().into_iter();
        ids.filter_map(|id| {
            let float = self.doc.floats.get(&id)?.clone();
            let mut packed = PackedObject {
                media: kata_model::Files::new(),
                paragraphs: Vec::new(),
                tables: Vec::new(),
                float,
            };
            self.pack_blocks(packed.float.blocks().to_vec(), &mut packed);
            let mut media: Vec<String> = Vec::new();
            media.extend(packed.float.media_ids().map(ToString::to_string));
            for name in media {
                if let Some(bytes) = self.doc.media.get(&name) {
                    packed.media.insert(name, bytes.clone());
                }
            }
            Some(packed)
        })
        .collect()
    }

    fn pack_blocks(&self, blocks: Vec<Block>, packed: &mut PackedObject) {
        for block in blocks {
            match block {
                Block::Paragraph(id) => packed.paragraphs.extend(self.doc.paragraph(id).cloned()),
                Block::Table(id) => {
                    if let Some(table) = self.doc.tables.get(&id).cloned() {
                        let cells = table.rows.iter().flat_map(|r| &r.cells);
                        for cell in cells {
                            self.pack_blocks(cell.blocks.clone(), packed);
                        }
                        packed.tables.push(table);
                    }
                }
            }
        }
    }

    pub(crate) fn text_of_selected_objects(&self) -> String {
        let mut lines = Vec::new();
        for id in self.selected_floats() {
            for p in ids_of(self.doc.blocks_of(Holder::Float(id))) {
                lines.extend(self.doc.paragraph(p).map(Paragraph::plain_text));
            }
        }
        lines.join("\n")
    }

    /// Pastes copied objects a little beside the originals.
    pub(crate) fn paste_objects(&mut self) {
        const BESIDE: Twip = Twip(240);
        let objects = self.copied_objects.clone();
        let anchor = self.anchor_here();
        let mut ops = Vec::new();
        let mut ids: BTreeMap<u32, u32> = BTreeMap::new();
        let mut groups: BTreeMap<u32, u32> = BTreeMap::new();
        let (first_id, first_group, top) =
            (self.next_float_id(), self.next_group(), self.top_layer());
        for (n, object) in objects.iter().enumerate() {
            ids.insert(object.float.id, first_id + n as u32);
        }
        let alone = |group: u32| {
            objects
                .iter()
                .filter(|o| o.float.group == Some(group))
                .count()
                < 2
        };
        for (n, object) in objects.iter().enumerate() {
            let mut nodes: BTreeMap<NodeId, NodeId> = BTreeMap::new();
            for id in object
                .paragraphs
                .iter()
                .map(|p| p.id)
                .chain(object.tables.iter().map(|t| t.id))
            {
                nodes.insert(id, self.doc.alloc_node_id());
            }
            let renew = |blocks: &mut Vec<Block>| {
                for block in blocks {
                    match block {
                        Block::Paragraph(id) | Block::Table(id) => {
                            if let Some(new) = nodes.get(id) {
                                *id = *new;
                            }
                        }
                    }
                }
            };
            let mut float = object.float.clone();
            float.id = ids[&float.id];
            float.z = top + n as i64;
            float.x_offset += BESIDE;
            float.y_offset += BESIDE;
            if self
                .doc
                .find_paragraph_location(float.anchor_para)
                .is_none()
            {
                float.anchor_para = anchor;
            }
            float.group = float.group.filter(|g| !alone(*g)).map(|g| {
                let next = first_group + groups.len() as u32;
                *groups.entry(g).or_insert(next)
            });
            if let Some(shape) = float.shape_mut() {
                renew(&mut shape.blocks);
                shape.next = shape.next.and_then(|n| ids.get(&n).copied());
            }
            let mut paragraphs = object.paragraphs.clone();
            for p in &mut paragraphs {
                p.id = nodes[&p.id];
            }
            let mut tables = object.tables.clone();
            for t in &mut tables {
                t.id = nodes[&t.id];
                for cell in t.rows.iter_mut().flat_map(|r| &mut r.cells) {
                    renew(&mut cell.blocks);
                }
            }
            for (name, bytes) in &object.media {
                // The same name in another document may be another picture; that is rare enough to
                // keep the one that is there only if it is the same.
                if self.doc.media.get(name) != Some(bytes) {
                    ops.push(DocOp::AddMedia {
                        media_id: name.clone(),
                        bytes: bytes.clone(),
                    });
                }
            }
            ops.push(DocOp::UpsertFloat {
                float,
                owned_paragraphs: paragraphs,
                owned_tables: tables,
            });
        }
        if !ops.is_empty() {
            self.add_floats("Paste", ops, first_id, self.doc.selection);
        }
    }

    /// What the frame of a new state is called in dialogs.
    pub(crate) fn selected_state(&self) -> Option<ObjectState> {
        self.selected_object().and_then(|o| self.object_state(o))
    }
}

pub(crate) const NO_FLOAT: &str =
    "Select a floating object first. Pictures in line with the text need another text wrapping";

/// Moving a yellow handle.
#[derive(Clone, Debug, PartialEq)]
pub struct HandleDrag {
    pub id: u32,
    pub handle: usize,
    pub before: Geometry,
}

// ------------------------------------------------------------------------------------ screenshots

/// Programs that save a picture of the screen, with the arguments for all of it and for a part
/// chosen with the mouse. `slurp` asks for the part, `grim` needs its answer.
const SCREEN_TOOLS: [(&str, &[&str], &[&str]); 5] = [
    ("gnome-screenshot", &["-f"], &["-a", "-f"]),
    (
        "spectacle",
        &["-b", "-n", "-f", "-o"],
        &["-b", "-n", "-r", "-o"],
    ),
    ("grim", &[], &[]),
    ("scrot", &["-o"], &["-s", "-o"]),
    ("import", &["-window", "root"], &[]),
];

fn take_screenshot(part: bool, file: &std::path::Path) -> bool {
    use std::process::Command;
    if cfg!(target_os = "macos") {
        let kind = if part { "-i" } else { "-x" };
        let done = Command::new("screencapture").arg(kind).arg(file).status();
        return done.is_ok() && file.exists();
    }
    for (tool, all_args, part_args) in SCREEN_TOOLS {
        let mut command = Command::new(tool);
        if tool == "grim" && part {
            let Ok(area) = Command::new("slurp").output() else {
                continue;
            };
            let area = String::from_utf8_lossy(&area.stdout).trim().to_string();
            if area.is_empty() {
                continue;
            }
            command.args(["-g", &area]);
        }
        command
            .args(if part { part_args } else { all_args })
            .arg(file);
        let quiet = std::process::Stdio::null;
        let done = command.stdout(quiet()).stderr(quiet()).status();
        if done.is_ok_and(|s| s.success()) && file.exists() {
            return true;
        }
    }
    false
}

impl AppController {
    /// Inserts a picture of the screen, or of a part of it that is chosen with the mouse.
    pub(crate) fn insert_screenshot(&mut self, part: bool) {
        if !self.use_system_clipboard {
            self.say("Screenshots need a desktop");
            return;
        }
        let name = format!("kata-screen-{}.png", std::process::id());
        let file = std::env::temp_dir().join(name);
        let taken = take_screenshot(part, &file);
        let bytes = std::fs::read(&file).unwrap_or_default();
        let _ = std::fs::remove_file(&file);
        if taken && !bytes.is_empty() {
            self.insert_picture_bytes(bytes, "Screenshot");
        } else {
            self.say(
                "No screenshot was taken. Kata uses gnome-screenshot, Spectacle, grim or scrot",
            );
        }
    }

    pub(crate) fn break_text_link(&mut self) {
        self.edit_shapes("Break Link", |shape| shape.next = None);
    }

    /// Gives all text of the selected shapes these properties.
    pub(crate) fn shape_text_ops(&self, delta: &RunProps) -> Vec<DocOp> {
        let mut ops = Vec::new();
        for float in self.selected_floats() {
            for para in ids_of(self.doc.blocks_of(Holder::Float(float))) {
                let end = self.doc.paragraph(para).map_or(0, Paragraph::logical_len);
                if end > 0 {
                    ops.push(DocOp::FormatRange {
                        para,
                        start: 0,
                        end,
                        delta: delta.clone(),
                    });
                }
            }
        }
        ops
    }

    /// All pictures in the text, also in tables, headers and notes.
    pub(crate) fn inline_pictures(&self) -> Vec<ObjectRef> {
        let mut out = Vec::new();
        for (para, p) in &self.doc.paragraphs {
            let mut offset = 0;
            for run in &p.runs {
                if matches!(run.content, kata_model::InlineKind::InlineImage { .. }) {
                    out.push(ObjectRef::Inline {
                        para: *para,
                        offset,
                    });
                }
                offset += run.logical_len();
            }
        }
        out
    }
}
