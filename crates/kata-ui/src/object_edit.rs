//! Editing pictures and text boxes: selection, dragging, keyboard control and ribbon commands.
//!
//! A drag previews directly on the document so text reflows live. On release the original geometry
//! is put back and the result committed as one transaction, giving a single Undo step.

use std::collections::BTreeMap;
use std::sync::Arc;

use kata_model::{
    AnchorRelH, AnchorRelV, DocOp, DocPos, Document, FloatContent, FloatingObject, Graphic, Holder,
    ImageCrop, InlineKind, ObjectTransform, PictureFormat, RunProps, Selection, Transaction,
    WrapMode,
};
use kata_primitives::{Emu, NodeId, RectTwip, Twip};
use kata_render::picture::import_picture;

use crate::controller::{AppController, DragMode, Modifiers, RibbonTab, UiKey};
use crate::object_geometry::{
    DragKind, DragModifiers, ObjectDrag, ObjectRef, ObjectState, ResizeHandle, ScreenFrame,
    bounds_of, follow_group, format_inches,
};
use crate::widgets::{HitTarget, WidgetAction};

/// Run index of the inline picture at logical `offset`.
fn picture_run(doc: &Document, para: NodeId, offset: usize) -> Option<usize> {
    let mut at = 0;
    for (idx, run) in doc.paragraph(para)?.runs.iter().enumerate() {
        if at == offset && matches!(run.content, InlineKind::InlineImage { .. }) {
            return Some(idx);
        }
        at += run.logical_len();
        if at > offset {
            return None;
        }
    }
    None
}

fn apply_to_inline(item: &mut InlineKind, state: &ObjectState) {
    if let InlineKind::InlineImage {
        width,
        height,
        transform,
        ..
    } = item
    {
        // Turning a picture must not round its stored size to whole twips.
        if width.to_twip() != state.width {
            *width = Emu::from_twip(state.width);
        }
        if height.to_twip() != state.height {
            *height = Emu::from_twip(state.height);
        }
        *transform = state.transform;
    }
}

fn apply_to_float(fl: &mut FloatingObject, state: &ObjectState) {
    fl.x_offset = state.x;
    fl.y_offset = state.y;
    fl.width = state.width;
    fl.height = state.height;
    fl.set_transform(state.transform);
}

/// What makes up a picture apart from its size and place.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PictureParts {
    pub media_id: String,
    pub crop: ImageCrop,
    pub alt: String,
    pub format: Box<PictureFormat>,
}

impl PictureParts {
    fn inline(self, state: &ObjectState) -> InlineKind {
        InlineKind::InlineImage {
            media_id: self.media_id,
            width: Emu::from_twip(state.width),
            height: Emu::from_twip(state.height),
            crop: self.crop,
            alt: self.alt,
            transform: state.transform,
            format: self.format,
        }
    }

    fn floating(self, state: &ObjectState) -> FloatContent {
        FloatContent::Image {
            media_id: self.media_id,
            crop: self.crop,
            alt: self.alt,
            transform: state.transform,
            format: self.format,
        }
    }
}

/// Stores an object whose text stays as it is.
pub(crate) fn upsert(float: FloatingObject) -> DocOp {
    DocOp::UpsertFloat {
        float,
        owned_paragraphs: Vec::new(),
        owned_tables: Vec::new(),
    }
}

impl AppController {
    pub(crate) fn next_float_id(&self) -> u32 {
        self.doc
            .floats
            .keys()
            .next_back()
            .map_or(1, |last| last + 1)
    }

    /// The layer in front of all objects.
    pub(crate) fn top_layer(&self) -> i64 {
        self.doc
            .floats
            .values()
            .map(|f| f.z)
            .max()
            .map_or(1, |z| z + 1)
    }

    /// The selected picture or text box. An inline picture counts as selected when the text
    /// selection covers exactly that picture, so copy, delete and undo need no special cases.
    pub fn selected_object(&self) -> Option<ObjectRef> {
        if let Some(id) = self.selected_float {
            let group = self.doc.floats.get(&id)?.group;
            return Some(match group.filter(|_| !self.inside_group) {
                Some(group) => ObjectRef::Group(group),
                None => ObjectRef::Float(id),
            });
        }
        let Selection { anchor, head } = self.doc.selection;
        let offset = anchor.byte_offset.min(head.byte_offset);
        let covers_one = anchor.paragraph == head.paragraph
            && anchor.byte_offset.abs_diff(head.byte_offset) == 1;
        (covers_one && picture_run(&self.doc, head.paragraph, offset).is_some()).then_some(
            ObjectRef::Inline {
                para: head.paragraph,
                offset,
            },
        )
    }

    /// The selected floating objects, with every member of a selected group.
    pub fn selected_floats(&self) -> Vec<u32> {
        let Some(first) = self.selected_float else {
            return Vec::new();
        };
        let mut out: Vec<u32> = Vec::new();
        for id in std::iter::once(first).chain(self.also_selected.iter().copied()) {
            let Some(fl) = self.doc.floats.get(&id) else {
                continue;
            };
            let members = match fl.group.filter(|_| !self.inside_group) {
                Some(group) => self.group_members(group),
                None => vec![id],
            };
            for id in members {
                if !out.contains(&id) {
                    out.push(id);
                }
            }
        }
        out
    }

    /// Objects of a group from the back to the front.
    pub(crate) fn group_members(&self, group: u32) -> Vec<u32> {
        let floats = self.doc.floats.values();
        let mut members: Vec<_> = floats
            .filter(|f| f.group == Some(group))
            .map(|f| (f.z, f.id))
            .collect();
        members.sort_unstable();
        members.into_iter().map(|(_, id)| id).collect()
    }

    pub fn select_object(&mut self, object: ObjectRef) {
        self.also_selected.clear();
        match object {
            ObjectRef::Float(id) => {
                self.inside_group = self.doc.floats.get(&id).is_some_and(|f| f.group.is_some());
                self.selected_float = Some(id);
            }
            ObjectRef::Group(group) => {
                self.inside_group = false;
                self.selected_float = self.group_members(group).first().copied();
            }
            ObjectRef::Inline { para, offset } => {
                self.selected_float = None;
                self.doc.selection = Selection {
                    anchor: DocPos::body(para, offset),
                    head: DocPos::body(para, offset + 1),
                };
            }
        }
        self.leave_text_of_other_objects();
        self.active_tab = self.object_tab();
    }

    /// The cursor stays in an object only as long as that is the selected one.
    fn leave_text_of_other_objects(&mut self) {
        let here = self.doc.selection.head.paragraph;
        if let Some((Holder::Float(id), _)) = self.doc.text_holder(here)
            && self.selected_float != Some(id)
            && let Some(fl) = self.doc.floats.get(&id)
        {
            self.doc.selection = Selection::caret(DocPos::body(fl.anchor_para, 0));
        }
    }

    /// The tab for what is selected.
    pub(crate) fn object_tab(&self) -> RibbonTab {
        let picture = |o| self.picture_source(o).is_some();
        if let Some(graphic) = self.selected_graphic() {
            return match graphic {
                Graphic::Chart(_) => RibbonTab::ChartDesign,
                Graphic::Diagram(_) => RibbonTab::SmartArtDesign,
                Graphic::Object(_) | Graphic::Signature(_) | Graphic::Ink(_) => {
                    RibbonTab::PictureFormat
                }
            };
        }
        if self.selected_object().is_some_and(picture) {
            RibbonTab::PictureFormat
        } else {
            RibbonTab::ShapeFormat
        }
    }

    /// Shift or Ctrl adds another object to the selection, or takes it out again.
    pub(crate) fn add_to_selection(&mut self, id: u32) {
        let known = |id: &u32| self.doc.floats.contains_key(id);
        let Some(first) = self.selected_float.filter(known) else {
            self.pick_object(id);
            return;
        };
        if self.selected_floats().contains(&id) {
            let same = |other: u32| {
                let group = |id| self.doc.floats.get(&id).and_then(|f| f.group);
                other == id || (group(id).is_some() && group(id) == group(other))
            };
            let mut left = vec![first];
            left.extend(self.also_selected.iter().copied());
            left.retain(|other| !same(*other));
            self.selected_float = left.first().copied();
            self.also_selected = left.into_iter().skip(1).collect();
            self.leave_picture_tab();
        } else {
            self.inside_group = false;
            self.also_selected.push(id);
        }
    }

    /// A click selects a whole group first and then the object in it.
    pub(crate) fn pick_object(&mut self, id: u32) {
        let group = self.doc.floats.get(&id).and_then(|f| f.group);
        let object = match group {
            Some(group) => {
                let selected = self.selected_float;
                let inside = selected.is_some_and(|other| {
                    let same = self.doc.floats.get(&other).and_then(|f| f.group) == Some(group);
                    same && self.also_selected.is_empty()
                });
                if inside {
                    ObjectRef::Float(id)
                } else {
                    ObjectRef::Group(group)
                }
            }
            None => ObjectRef::Float(id),
        };
        self.select_object(object);
    }

    /// Leaves object editing, placing the caret after an inline picture.
    pub fn deselect_object(&mut self) {
        if let Some(ObjectRef::Inline { para, offset }) = self.selected_object() {
            self.doc.selection = Selection::caret(DocPos::body(para, offset + 1));
        }
        self.selected_float = None;
        self.also_selected.clear();
        self.cropping = false;
        self.background = None;
        self.pending_run_props = None;
        self.leave_text_of_other_objects();
        self.leave_picture_tab();
    }

    pub(crate) fn leave_picture_tab(&mut self) {
        if matches!(
            self.active_tab,
            RibbonTab::PictureFormat
                | RibbonTab::BackgroundRemoval
                | RibbonTab::ShapeFormat
                | RibbonTab::ChartDesign
                | RibbonTab::SmartArtDesign
        ) {
            self.active_tab = if self.selected_object().is_none() {
                RibbonTab::Home
            } else {
                self.object_tab()
            };
        }
    }

    fn float_state(&self, id: u32) -> Option<ObjectState> {
        let fl = self.doc.floats.get(&id)?;
        Some(ObjectState {
            x: fl.x_offset,
            y: fl.y_offset,
            width: fl.width,
            height: fl.height,
            transform: fl.transform(),
        })
    }

    /// The floating objects of `object` as they were before a running drag.
    fn members_of(&self, object: ObjectRef) -> Vec<(u32, ObjectState)> {
        if !self.drag_members.is_empty() {
            return self.drag_members.clone();
        }
        let ids = match object {
            ObjectRef::Float(id) => vec![id],
            ObjectRef::Group(group) => self.group_members(group),
            ObjectRef::Inline { .. } => Vec::new(),
        };
        let state = |id| Some((id, self.float_state(id)?));
        ids.into_iter().filter_map(state).collect()
    }

    /// What the floating objects become when `object` gets this geometry.
    fn followed(&self, object: ObjectRef, state: &ObjectState) -> Vec<(u32, ObjectState)> {
        let members = self.members_of(object);
        match object {
            ObjectRef::Group(_) => {
                let from = bounds_of(members.iter().map(|(_, s)| *s));
                let from = from.unwrap_or(*state);
                let follow = |(id, s)| (id, follow_group(s, from, *state));
                members.into_iter().map(follow).collect()
            }
            ObjectRef::Float(id) => vec![(id, *state)],
            ObjectRef::Inline { .. } => Vec::new(),
        }
    }

    pub fn object_state(&self, object: ObjectRef) -> Option<ObjectState> {
        match object {
            ObjectRef::Float(id) => self.float_state(id),
            ObjectRef::Group(group) => {
                let members = self.group_members(group);
                bounds_of(members.into_iter().filter_map(|id| self.float_state(id)))
            }
            ObjectRef::Inline { para, offset } => {
                let run = picture_run(&self.doc, para, offset)?;
                match &self.doc.paragraph(para)?.runs[run].content {
                    InlineKind::InlineImage {
                        width,
                        height,
                        transform,
                        ..
                    } => Some(ObjectState {
                        x: Twip::ZERO,
                        y: Twip::ZERO,
                        width: width.to_twip(),
                        height: height.to_twip(),
                        transform: *transform,
                    }),
                    _ => None,
                }
            }
        }
    }

    /// Whether this is a shape or text box and not a picture.
    /// Pictures look wrong when they are stretched, charts do not.
    fn keeps_ratio(&self, object: ObjectRef) -> bool {
        let parts = self.picture_source(object);
        let drawn = parts.is_some_and(|p| p.format.graphic.is_some());
        !drawn && !self.is_text_box(object)
    }

    pub fn is_text_box(&self, object: ObjectRef) -> bool {
        match object {
            ObjectRef::Float(id) => {
                let fl = self.doc.floats.get(&id);
                fl.is_some_and(|fl| fl.shape().is_some())
            }
            ObjectRef::Group(_) => true,
            ObjectRef::Inline { .. } => false,
        }
    }

    pub(crate) fn picture_source(&self, object: ObjectRef) -> Option<PictureParts> {
        match object {
            ObjectRef::Float(id) => match &self.doc.floats.get(&id)?.content {
                FloatContent::Image {
                    media_id,
                    crop,
                    alt,
                    format,
                    ..
                } => Some(PictureParts {
                    media_id: media_id.clone(),
                    crop: *crop,
                    alt: alt.clone(),
                    format: format.clone(),
                }),
                FloatContent::Shape(_) => None,
            },
            ObjectRef::Group(_) => None,
            ObjectRef::Inline { para, offset } => {
                let run = picture_run(&self.doc, para, offset)?;
                match &self.doc.paragraph(para)?.runs[run].content {
                    InlineKind::InlineImage {
                        media_id,
                        crop,
                        alt,
                        format,
                        ..
                    } => Some(PictureParts {
                        media_id: media_id.clone(),
                        crop: *crop,
                        alt: alt.clone(),
                        format: format.clone(),
                    }),
                    _ => None,
                }
            }
        }
    }

    /// The same for pictures with pixels, not for charts and the like.
    pub(crate) fn pixels_of(&self, object: ObjectRef) -> Option<PictureParts> {
        self.picture_source(object)
            .filter(|p| p.format.graphic.is_none())
    }

    /// Writes geometry without touching Undo history; used only for live drag previews.
    fn preview_object_state(&mut self, object: ObjectRef, state: &ObjectState) {
        match object {
            ObjectRef::Float(_) | ObjectRef::Group(_) => {
                for (id, state) in self.followed(object, state) {
                    if let Some(fl) = self.doc.floats.get_mut(&id) {
                        apply_to_float(fl, &state);
                    }
                }
                self.doc.mark_all_dirty();
            }
            ObjectRef::Inline { para, offset } => {
                if let Some(run) = picture_run(&self.doc, para, offset)
                    && let Some(p) = self.doc.paragraphs.get_mut(&para)
                {
                    apply_to_inline(&mut p.runs[run].content, state);
                    self.doc.mark_paragraph_dirty(para);
                }
            }
        }
    }

    /// Applies new geometry as one undoable step.
    pub fn commit_object_state(&mut self, label: &str, object: ObjectRef, state: &ObjectState) {
        if self.object_state(object).as_ref() == Some(state) {
            return;
        }
        let ops = match object {
            ObjectRef::Float(_) | ObjectRef::Group(_) => {
                self.moved_ops(self.followed(object, state))
            }
            ObjectRef::Inline { para, offset } => {
                let op = picture_run(&self.doc, para, offset).and_then(|idx| {
                    let mut runs = self.doc.paragraph(para)?.runs.clone();
                    apply_to_inline(&mut runs[idx].content, state);
                    Some(DocOp::ReplaceRuns { para, runs })
                });
                op.into_iter().collect()
            }
        };
        if !ops.is_empty() {
            self.commit_in_place(label, ops, self.doc.selection);
        }
    }

    /// Gives floating objects new geometry; the ones that stay are left out.
    fn moved_ops(&self, states: Vec<(u32, ObjectState)>) -> Vec<DocOp> {
        let mut ops = Vec::new();
        for (id, state) in states {
            if self.float_state(id) != Some(state)
                && let Some(mut float) = self.doc.floats.get(&id).cloned()
            {
                apply_to_float(&mut float, &state);
                ops.push(upsert(float));
            }
        }
        ops
    }

    /// Commits without scrolling to the caret, which may be far from the object being edited.
    pub(crate) fn commit_in_place(&mut self, label: &str, ops: Vec<DocOp>, after: Selection) {
        let scroll = self.scroll_y_px;
        self.commit_tx(Transaction::new(label, ops).with_selections(self.doc.selection, after));
        self.scroll_y_px = scroll;
        self.clamp_scroll();
    }

    // ----------------------------------------------------------------------------------- frames

    /// Unrotated frames of every picture and text box on a page, bottom-most first.
    pub(crate) fn page_objects(
        &self,
        page: &kata_layout::LayoutPage,
    ) -> Vec<(ObjectRef, RectTwip, ObjectTransform)> {
        let own = page.editable_lines().map(|l| (l, None));
        let vertical = page.vertical_text().into_iter();
        let vertical = vertical.flat_map(|t| t.lines.iter().map(move |l| (l, Some(t))));
        let inline = own.chain(vertical).flat_map(|(pl, text)| {
            pl.line.images.iter().map(move |img| {
                let object = ObjectRef::Inline {
                    para: pl.line.para_id,
                    offset: img.byte_start,
                };
                let frame = pl.image_frame(img);
                let (frame, transform) =
                    text.map_or((frame, img.transform), |t| t.turned(frame, img.transform));
                (object, frame, transform)
            })
        });
        let floats = page.floats.iter().filter_map(|pf| {
            let fl = self.doc.floats.get(&pf.float_id)?;
            if self.doc.hide_ink && fl.graphic().is_some_and(|g| g.ink().is_some()) {
                return None;
            }
            Some((ObjectRef::Float(pf.float_id), pf.rect, fl.transform()))
        });
        let mut all: Vec<_> = inline.chain(floats).collect();
        // A group is around its members.
        let mut groups: BTreeMap<u32, RectTwip> = BTreeMap::new();
        for (object, rect, transform) in &all {
            if let ObjectRef::Float(id) = object
                && let Some(group) = self.doc.floats.get(id).and_then(|f| f.group)
            {
                let bounds = transform.bounding_rect(*rect);
                let frame = groups.entry(group).or_insert(bounds);
                *frame = frame.union(bounds);
            }
        }
        let group = |(id, rect)| (ObjectRef::Group(id), rect, ObjectTransform::default());
        all.extend(groups.into_iter().map(group));
        all
    }

    /// Window frame of `object`. Rows of a repeated table header show one picture on several
    /// pages, so the copy nearest to `near` wins.
    pub fn object_frame(&self, object: ObjectRef, near: (f32, f32)) -> Option<ScreenFrame> {
        let dpi = self.effective_dpi();
        let distance = |f: &ScreenFrame| (f.cx - near.0).hypot(f.cy - near.1);
        self.page_rects()
            .into_iter()
            .flat_map(|(idx, rect)| {
                self.page_objects(&self.layout.pages[idx])
                    .into_iter()
                    .filter(|(o, ..)| *o == object)
                    .map(move |(o, frame, tf)| ScreenFrame::new(o, frame, tf, rect, dpi))
            })
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
    }

    fn doc_pos_at(&self, x: f32, y: f32) -> Option<DocPos> {
        let (page, mut at) = self.page_point(x, y)?;
        (at.x, at.y) = (at.x.max_zero(), at.y.max_zero());
        self.layout.hit_test(page, at)
    }

    /// Whether a hit target really covers the point; turned objects do not fill their bounds.
    pub fn hit_covers(&self, hit: &HitTarget, x: f32, y: f32) -> bool {
        hit.rect.contains(x, y)
            && match &hit.action {
                WidgetAction::ObjectSelect(frame) => {
                    frame.contains(x, y)
                        && self.is_on_ink(frame.object, x, y)
                        && !(self.is_behind_text(frame.object) && self.is_over_text(frame, x, y))
                }
                _ => true,
            }
    }

    /// A selected object can always be grabbed, even where text covers it.
    fn is_behind_text(&self, object: ObjectRef) -> bool {
        matches!(object, ObjectRef::Float(id) if self.selected_float != Some(id)
            && self.doc.floats.get(&id).is_some_and(|f| f.wrap_mode == WrapMode::BehindText))
    }

    fn is_over_text(&self, frame: &ScreenFrame, x: f32, y: f32) -> bool {
        let dpi = self.effective_dpi();
        let [px, py, ..] = frame.page;
        let (tx, ty) = (
            Twip::from_px_f32(x - px, dpi),
            Twip::from_px_f32(y - py, dpi),
        );
        let ObjectRef::Float(id) = frame.object else {
            return false;
        };
        self.layout
            .pages
            .iter()
            .filter(|page| page.floats.iter().any(|f| f.float_id == id))
            .flat_map(|page| page.editable_lines())
            .any(|pl| {
                let left = pl.x + pl.line.x_start;
                (left.0..=left.0 + pl.line.content_width.0).contains(&tx.0)
                    && (pl.y.0..=pl.y.0 + pl.line.height.0).contains(&ty.0)
            })
    }

    // --------------------------------------------------------------------------------- dragging

    pub(crate) fn begin_object_drag(&mut self, object: ObjectRef, kind: DragKind, x: f32, y: f32) {
        if self.selected_object() != Some(object) {
            self.select_object(object);
        }
        self.drag_members.clear();
        if let (Some(origin), Some(frame)) =
            (self.object_state(object), self.object_frame(object, (x, y)))
        {
            let ids = self.selected_floats();
            let state = |id| Some((id, self.float_state(id)?));
            self.drag_members = ids.into_iter().filter_map(state).collect();
            self.drag_mode = DragMode::Object(ObjectDrag {
                kind,
                start: (x, y),
                frame,
                origin,
                active: false,
            });
        }
    }

    /// Whether other objects that are not in one group with it move along.
    fn moves_others(&self, drag: &ObjectDrag) -> bool {
        drag.kind == DragKind::Move && !self.also_selected.is_empty()
    }

    fn others_moved(&self, drag: &ObjectDrag, state: &ObjectState) -> Vec<(u32, ObjectState)> {
        let (dx, dy) = (state.x - drag.origin.x, state.y - drag.origin.y);
        let moved = |(id, s): &(u32, ObjectState)| {
            let state = ObjectState {
                x: s.x + dx,
                y: s.y + dy,
                ..*s
            };
            (*id, state)
        };
        self.drag_members.iter().map(moved).collect()
    }

    fn drag_state(&self, drag: &ObjectDrag, x: f32, y: f32) -> ObjectState {
        let mods = DragModifiers {
            shift: self.held_modifiers.shift,
            ctrl: self.held_modifiers.primary(),
        };
        let keep_ratio = self.keeps_ratio(drag.frame.object);
        drag.state_at(x, y, mods, keep_ratio, self.effective_dpi())
    }

    pub(crate) fn update_object_drag(&mut self, x: f32, y: f32) {
        let DragMode::Object(mut drag) = self.drag_mode else {
            return;
        };
        if !drag.passes_threshold(x, y) {
            return;
        }
        drag.active = true;
        self.drag_mode = DragMode::Object(drag);
        let object = drag.frame.object;
        if drag.kind == DragKind::Move && matches!(object, ObjectRef::Inline { .. }) {
            self.status_message = Some("Release to move the picture here".into());
            return;
        }
        let state = self.drag_state(&drag, x, y);
        if self.object_state(object) == Some(state) {
            return;
        }
        if let DragKind::Crop(_) = drag.kind {
            self.preview_crop(object, &drag.origin, &state);
        } else if self.moves_others(&drag) {
            for (id, state) in self.others_moved(&drag, &state) {
                if let Some(fl) = self.doc.floats.get_mut(&id) {
                    apply_to_float(fl, &state);
                }
            }
            self.doc.mark_all_dirty();
        } else {
            self.preview_object_state(object, &state);
        }
        self.relayout();
        self.status_message = Some(match drag.kind {
            DragKind::Rotate => format!("Rotation: {:.0}°", state.transform.degrees()),
            _ => format!(
                "Height {}  Width {}",
                format_inches(state.height),
                format_inches(state.width)
            ),
        });
    }

    pub(crate) fn finish_object_drag(&mut self, x: f32, y: f32) {
        let DragMode::Object(drag) = self.drag_mode else {
            return;
        };
        self.drag_mode = DragMode::None;
        let into = self.click_into.take();
        if !drag.active {
            self.drag_members.clear();
            if let Some(id) = into {
                self.pick_object(id);
            }
            return;
        }
        let object = drag.frame.object;
        if let (DragKind::Move, ObjectRef::Inline { para, offset }) = (drag.kind, object) {
            self.status_message = None;
            self.move_inline_picture(para, offset, x, y);
            return;
        }
        let state = self.drag_state(&drag, x, y);
        self.undo_preview(&drag);
        if let DragKind::Crop(_) = drag.kind {
            self.finish_crop(object, &drag.origin, &state);
            return;
        }
        if self.moves_others(&drag) {
            let ops = self.moved_ops(self.others_moved(&drag, &state));
            self.drag_members.clear();
            self.commit_in_place("Move Objects", ops, self.doc.selection);
            return;
        }
        self.drag_members.clear();
        let label = match drag.kind {
            DragKind::Move => "Move Object",
            DragKind::Resize(_) | DragKind::Crop(_) => "Resize Object",
            DragKind::Rotate => "Rotate Object",
        };
        self.status_message = None;
        self.commit_object_state(label, object, &state);
        self.relayout();
    }

    /// Abandons a drag and restores the original geometry. Returns `false` if none was running.
    pub(crate) fn cancel_object_drag(&mut self) -> bool {
        let DragMode::Object(drag) = self.drag_mode else {
            return false;
        };
        self.drag_mode = DragMode::None;
        self.undo_preview(&drag);
        self.drag_members.clear();
        self.relayout();
        self.status_message = None;
        true
    }

    /// Puts everything back to where it was when the drag began.
    fn undo_preview(&mut self, drag: &ObjectDrag) {
        for (id, state) in self.drag_members.clone() {
            if let Some(fl) = self.doc.floats.get_mut(&id) {
                apply_to_float(fl, &state);
            }
        }
        match drag.kind {
            DragKind::Crop(_) => {
                self.restore_crop(drag.frame.object, &drag.origin);
            }
            _ => self.preview_object_state(drag.frame.object, &drag.origin),
        }
        self.doc.mark_all_dirty();
    }

    /// The crop that keeps the scale of a picture when its frame changes, and the frame that is
    /// possible: no edge goes beyond the picture.
    fn cropped(
        &self,
        origin: &ObjectState,
        state: &ObjectState,
    ) -> Option<(ObjectState, ImageCrop)> {
        let old = self.crop_before?;
        let kept = |a: u16, b: u16| f64::from(1000 - (a + b).min(990)) / 1000.0;
        let full_w = f64::from(origin.width.0) / kept(old.left_permille, old.right_permille);
        let full_h = f64::from(origin.height.0) / kept(old.top_permille, old.bottom_permille);
        // How far the edges moved, in the picture's own directions
        let middle = |s: &ObjectState| {
            let half = |at: Twip, side: Twip| f64::from(at.0) + f64::from(side.0) / 2.0;
            (half(s.x, s.width), half(s.y, s.height))
        };
        let ((ox, oy), (nx, ny)) = (middle(origin), middle(state));
        let (sin, cos) = origin.transform.degrees().to_radians().sin_cos();
        let (dx, dy) = (nx - ox, ny - oy);
        let (mut mx, mut my) = (dx * cos + dy * sin, -dx * sin + dy * cos);
        let wider = f64::from(state.width.0 - origin.width.0) / 2.0;
        let higher = f64::from(state.height.0 - origin.height.0) / 2.0;
        if origin.transform.flip_h {
            mx = -mx;
        }
        if origin.transform.flip_v {
            my = -my;
        }
        let edge = |old: u16, outward: f64, full: f64| {
            (f64::from(old) - outward / full.max(1.0) * 1000.0).clamp(0.0, 950.0)
        };
        let left = edge(old.left_permille, wider - mx, full_w);
        let right = edge(old.right_permille, wider + mx, full_w).min(980.0 - left);
        let top = edge(old.top_permille, higher - my, full_h);
        let bottom = edge(old.bottom_permille, higher + my, full_h).min(980.0 - top);
        let round = |v: f64| v.round().max(0.0) as u16;
        let crop = ImageCrop {
            left_permille: round(left),
            top_permille: round(top),
            right_permille: round(right),
            bottom_permille: round(bottom),
        };
        let width = full_w * (1000.0 - left - right) / 1000.0;
        let height = full_h * (1000.0 - top - bottom) / 1000.0;
        // The middle of the new frame, from the edges that were really possible
        let shift = |lo: f64, hi: f64, before: (u16, u16), full: f64| {
            let lo = lo - f64::from(before.0);
            let hi = hi - f64::from(before.1);
            (lo - hi) / 2000.0 * full
        };
        let mut sx = shift(left, right, (old.left_permille, old.right_permille), full_w);
        let mut sy = shift(top, bottom, (old.top_permille, old.bottom_permille), full_h);
        if origin.transform.flip_h {
            sx = -sx;
        }
        if origin.transform.flip_v {
            sy = -sy;
        }
        let (cx, cy) = (ox + sx * cos - sy * sin, oy + sx * sin + sy * cos);
        let frame = ObjectState {
            x: Twip((cx - width / 2.0).round() as i32),
            y: Twip((cy - height / 2.0).round() as i32),
            width: Twip((width.round() as i32).max(1)),
            height: Twip((height.round() as i32).max(1)),
            transform: origin.transform,
        };
        Some((frame, crop))
    }

    fn show_crop(&mut self, object: ObjectRef, state: &ObjectState, new: ImageCrop) {
        self.preview_object_state(object, state);
        match object {
            ObjectRef::Float(id) => {
                if let Some(FloatContent::Image { crop, .. }) =
                    self.doc.floats.get_mut(&id).map(|f| &mut f.content)
                {
                    *crop = new;
                }
            }
            ObjectRef::Inline { para, offset } => {
                if let Some(run) = picture_run(&self.doc, para, offset)
                    && let Some(p) = self.doc.paragraphs.get_mut(&para)
                    && let InlineKind::InlineImage { crop, .. } = &mut p.runs[run].content
                {
                    *crop = new;
                }
            }
            ObjectRef::Group(_) => {}
        }
    }

    fn preview_crop(&mut self, object: ObjectRef, origin: &ObjectState, state: &ObjectState) {
        if let Some((frame, crop)) = self.cropped(origin, state) {
            self.show_crop(object, &frame, crop);
        }
    }

    fn restore_crop(&mut self, object: ObjectRef, origin: &ObjectState) {
        if let Some(crop) = self.crop_before {
            self.show_crop(object, origin, crop);
        }
    }

    fn finish_crop(&mut self, object: ObjectRef, origin: &ObjectState, state: &ObjectState) {
        let new = self.cropped(origin, state);
        self.drag_members.clear();
        self.crop_before = None;
        if let Some((frame, crop)) = new.filter(|_| self.selected_object() == Some(object)) {
            self.edit_picture("Crop Picture", Vec::new(), Some(frame), |p| p.crop = crop);
        }
        self.relayout();
    }

    /// Starts moving an edge of the visible part.
    pub(crate) fn begin_crop_drag(
        &mut self,
        object: ObjectRef,
        handle: ResizeHandle,
        x: f32,
        y: f32,
    ) {
        self.crop_before = self.pixels_of(object).map(|p| p.crop);
        self.begin_object_drag(object, DragKind::Crop(handle), x, y);
    }

    fn move_inline_picture(&mut self, para: NodeId, offset: usize, x: f32, y: f32) {
        let Some(target) = self.doc_pos_at(x, y) else {
            return;
        };
        let same_para = target.paragraph == para;
        if same_para && (offset..=offset + 1).contains(&target.byte_offset) {
            return;
        }
        let Some(run) = picture_run(&self.doc, para, offset)
            .and_then(|idx| self.doc.paragraph(para)?.runs.get(idx).cloned())
        else {
            return;
        };
        let to = if same_para && target.byte_offset > offset {
            target.byte_offset - 1
        } else {
            target.byte_offset
        };
        let ops = vec![
            DocOp::DeleteRange {
                para,
                start: offset,
                end: offset + 1,
            },
            DocOp::InsertInline {
                para: target.paragraph,
                offset: to,
                item: run.content,
                props: run.props,
            },
        ];
        let after = Selection {
            anchor: DocPos::body(target.paragraph, to),
            head: DocPos::body(target.paragraph, to + 1),
        };
        self.commit_in_place("Move Picture", ops, after);
    }

    // --------------------------------------------------------------------------------- commands

    pub(crate) fn edit_selected(&mut self, label: &str, edit: impl Fn(ObjectState) -> ObjectState) {
        let Some(object) = self.selected_object() else {
            return;
        };
        if self.also_selected.is_empty() {
            if let Some(state) = self.object_state(object) {
                let new = edit(state);
                if let Some(graphic) = self.selected_graphic()
                    && new.transform != state.transform
                    && !graphic.turns()
                {
                    let name = graphic.name();
                    self.say(format!("{name}: this cannot be turned or flipped"));
                    return;
                }
                self.commit_object_state(label, object, &new);
            }
            return;
        }
        let ids = self.selected_floats().into_iter();
        let states = ids.filter_map(|id| {
            let old = self.float_state(id)?;
            let mut new = edit(old);
            if self.doc.floats.get(&id)?.graphic().is_some() {
                new.transform = old.transform;
            }
            Some((id, new))
        });
        let ops = self.moved_ops(states.collect());
        if !ops.is_empty() {
            self.commit_in_place(label, ops, self.doc.selection);
        }
    }

    pub fn scale_selected_object(&mut self, factor: f64) {
        self.edit_selected("Resize Object", |s| s.scaled(factor));
    }

    pub fn rotate_selected_object(&mut self, degrees: f64) {
        self.edit_selected("Rotate Object", |s| s.rotated(degrees, false));
    }

    pub fn set_selected_object_rotation(&mut self, degrees: f64) {
        self.edit_selected("Rotate Object", |s| ObjectState {
            transform: s.transform.with_degrees(degrees),
            ..s
        });
    }

    /// Mirrors the object as seen on the page. The model mirrors before turning, so the turn has
    /// to be reversed to flip along the page axis rather than the object's own.
    pub fn flip_selected_object(&mut self, horizontal: bool) {
        self.edit_selected("Flip Object", |s| {
            let mut transform = s.transform.with_rotation(-i64::from(s.transform.rotation));
            if horizontal {
                transform.flip_h = !transform.flip_h;
            } else {
                transform.flip_v = !transform.flip_v;
            }
            ObjectState { transform, ..s }
        });
    }

    /// Sets one side; pictures keep their proportions, text boxes do not.
    pub fn set_selected_object_side(&mut self, side: Twip, is_width: bool) {
        let keep_ratio = self.selected_object().is_some_and(|o| self.keeps_ratio(o));
        self.edit_selected("Resize Object", |s| {
            let current = if is_width { s.width } else { s.height };
            if keep_ratio {
                s.scaled(f64::from(side.0) / f64::from(current.0.max(1)))
            } else if is_width {
                ObjectState { width: side, ..s }
            } else {
                ObjectState { height: side, ..s }
            }
        });
    }

    /// Restores a picture's original size and orientation.
    pub fn reset_selected_picture(&mut self) {
        let Some(object) = self.selected_object() else {
            return;
        };
        let original = self
            .picture_source(object)
            .and_then(|p| Some((self.doc.media.get(&p.media_id)?.clone(), p.crop)))
            .and_then(|(bytes, crop)| Some((import_picture(bytes).ok()?, crop)));
        let Some((picture, crop)) = original else {
            self.status_message = Some("Only pictures can be reset".into());
            return;
        };
        let visible = |side: Twip, a: u16, b: u16| {
            let kept = 1000 - i64::from(a) - i64::from(b);
            Twip((i64::from(side.0) * kept.max(1) / 1000).max(1) as i32)
        };
        let natural = ObjectState {
            x: Twip::ZERO,
            y: Twip::ZERO,
            width: visible(picture.width, crop.left_permille, crop.right_permille),
            height: visible(picture.height, crop.top_permille, crop.bottom_permille),
            transform: picture.transform,
        };
        let fitted = natural.scaled(self.fit_factor(&natural));
        self.edit_selected("Reset Picture", |s| ObjectState {
            x: s.x,
            y: s.y,
            ..fitted
        });
    }

    pub(crate) fn selected_alt_text(&self) -> String {
        let Some(object) = self.selected_object() else {
            return String::new();
        };
        if let ObjectRef::Float(id) = object
            && let Some(fl) = self.doc.floats.get(&id)
        {
            return fl.alt().to_string();
        }
        self.picture_source(object)
            .map_or_else(String::new, |p| p.alt)
    }

    pub(crate) fn set_selected_alt_text(&mut self, text: &str) {
        let text = text.to_string();
        if self.selected_object().is_some_and(|o| self.is_text_box(o)) {
            self.edit_shapes("Alt Text", |shape| shape.alt.clone_from(&text));
        } else {
            self.edit_picture("Alt Text", Vec::new(), None, |p| p.alt = text);
        }
    }

    /// Changes the selected picture as one step.
    pub(crate) fn edit_picture(
        &mut self,
        label: &str,
        mut ops: Vec<DocOp>,
        state: Option<ObjectState>,
        edit: impl FnOnce(&mut PictureParts),
    ) {
        let object = self.selected_object();
        let picture = object.and_then(|o| {
            let state = state.or_else(|| self.object_state(o));
            Some((o, self.picture_source(o)?, state?))
        });
        let Some((object, mut parts, state)) = picture else {
            self.say("Select a picture first");
            return;
        };
        edit(&mut parts);
        let op = match object {
            ObjectRef::Float(id) => self.doc.floats.get(&id).cloned().map(|mut float| {
                apply_to_float(&mut float, &state);
                float.content = parts.floating(&state);
                upsert(float)
            }),
            ObjectRef::Inline { para, offset } => {
                picture_run(&self.doc, para, offset).and_then(|idx| {
                    let mut runs = self.doc.paragraph(para)?.runs.clone();
                    let content = &mut runs[idx].content;
                    apply_to_inline(content, &state);
                    if let InlineKind::InlineImage {
                        media_id,
                        crop,
                        alt,
                        format,
                        ..
                    } = content
                    {
                        *media_id = parts.media_id;
                        *crop = parts.crop;
                        *alt = parts.alt;
                        *format = parts.format;
                    }
                    Some(DocOp::ReplaceRuns { para, runs })
                })
            }
            ObjectRef::Group(_) => None,
        };
        if let Some(op) = op {
            ops.push(op);
            self.commit_in_place(label, ops, self.doc.selection);
        }
    }

    /// Hides parts at the edges: percent of the whole picture at the left, top, right and bottom.
    pub(crate) fn crop_selected_picture(&mut self, text: &str) -> bool {
        let parts: Vec<f64> = text
            .split([',', ';', ' '])
            .map(|p| p.trim().trim_end_matches('%'))
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse().ok())
            .collect();
        let [left, top, right, bottom] = parts[..] else {
            return false;
        };
        let fits = parts.iter().all(|p| (0.0..100.0).contains(p))
            && left + right <= 95.0
            && top + bottom <= 95.0;
        let picture = self
            .selected_object()
            .and_then(|o| Some((self.pixels_of(o)?.crop, self.object_state(o)?)));
        let Some((old, mut state)) = picture.filter(|_| fits) else {
            return false;
        };
        let permille = |p: f64| (p * 10.0).round() as u16;
        let new = ImageCrop {
            left_permille: permille(left),
            top_permille: permille(top),
            right_permille: permille(right),
            bottom_permille: permille(bottom),
        };
        // What stays visible keeps its scale.
        let resize = |side: Twip, before: u16, after: u16| {
            let kept = |cut: u16| i64::from(1000 - cut.min(999));
            Twip((i64::from(side.0) * kept(after) / kept(before)).max(1) as i32)
        };
        state.width = resize(
            state.width,
            old.left_permille + old.right_permille,
            new.left_permille + new.right_permille,
        );
        state.height = resize(
            state.height,
            old.top_permille + old.bottom_permille,
            new.top_permille + new.bottom_permille,
        );
        self.edit_picture("Crop Picture", Vec::new(), Some(state), |p| p.crop = new);
        true
    }

    /// Shows another picture in the same place and at the same width.
    pub(crate) fn change_selected_picture(&mut self, bytes: Vec<u8>, name: &str) {
        let picture = match import_picture(bytes) {
            Ok(picture) => picture,
            Err(err) => {
                self.say(format!("Could not use {name}: {err}"));
                return;
            }
        };
        let Some(mut state) = self.selected_object().and_then(|o| self.object_state(o)) else {
            self.say("Select a picture first");
            return;
        };
        let height = i64::from(state.width.0) * i64::from(picture.height.0);
        state.height = Twip((height / i64::from(picture.width.0.max(1))).max(1) as i32);
        state.transform = picture.transform;
        let new_id = self.unused_media_id(picture.extension);
        let ops = vec![DocOp::AddMedia {
            media_id: new_id.clone(),
            bytes: picture.bytes,
        }];
        let name = name.to_string();
        self.edit_picture("Change Picture", ops, Some(state), |p| {
            p.media_id = new_id;
            p.crop = ImageCrop::default();
            p.alt = name;
        });
    }

    pub fn delete_selected_object(&mut self) {
        match self.selected_object() {
            Some(ObjectRef::Float(_) | ObjectRef::Group(_)) => {
                let ids = self.selected_floats();
                let anchor = ids.first().and_then(|id| self.doc.floats.get(id));
                let anchor = anchor.map(|f| f.anchor_para);
                let after = match (self.text_object(), anchor) {
                    (Some(_), Some(para)) => Selection::caret(DocPos::body(para, 0)),
                    _ => self.doc.selection,
                };
                self.selected_float = None;
                self.also_selected.clear();
                let ops = ids.into_iter().map(|id| DocOp::RemoveFloat { id });
                self.commit_in_place("Delete Object", ops.collect(), after);
            }
            Some(ObjectRef::Inline { para, offset }) => {
                let ops = vec![DocOp::DeleteRange {
                    para,
                    start: offset,
                    end: offset + 1,
                }];
                let after = Selection::caret(DocPos::body(para, offset));
                self.commit_in_place("Delete Picture", ops, after);
            }
            None => return,
        }
        self.leave_picture_tab();
    }

    /// Changes text wrapping. `None` puts a picture in line with the text.
    pub fn set_selected_object_wrap(&mut self, wrap: Option<WrapMode>) {
        match (self.selected_object(), wrap) {
            (Some(ObjectRef::Float(_) | ObjectRef::Group(_)), Some(wrap)) => {
                self.edit_floats("Wrap Text", |fl| fl.wrap_mode = wrap);
            }
            (Some(object @ ObjectRef::Float(_)), None) => self.float_to_inline(object),
            (Some(object @ ObjectRef::Inline { .. }), Some(wrap)) => {
                self.inline_to_float(object, wrap);
            }
            _ => {}
        }
    }

    /// Changes every selected floating object as one step.
    pub(crate) fn edit_floats(&mut self, label: &str, edit: impl Fn(&mut FloatingObject)) {
        let mut ops = Vec::new();
        for id in self.selected_floats() {
            if let Some(old) = self.doc.floats.get(&id) {
                let mut float = old.clone();
                edit(&mut float);
                if float != *old {
                    ops.push(upsert(float));
                }
            }
        }
        if !ops.is_empty() {
            self.commit_in_place(label, ops, self.doc.selection);
        }
    }

    fn float_to_inline(&mut self, object: ObjectRef) {
        let ObjectRef::Float(id) = object else { return };
        let (Some(parts), Some(state), Some(para)) = (
            self.picture_source(object),
            self.object_state(object),
            self.doc.floats.get(&id).map(|fl| fl.anchor_para),
        ) else {
            self.status_message = Some("Shapes cannot be placed in line with text".into());
            return;
        };
        let item = parts.inline(&state);
        let ops = vec![
            DocOp::RemoveFloat { id },
            DocOp::InsertInline {
                para,
                offset: 0,
                item,
                props: RunProps::default(),
            },
        ];
        self.selected_float = None;
        let after = Selection {
            anchor: DocPos::body(para, 0),
            head: DocPos::body(para, 1),
        };
        self.commit_in_place("Wrap Text", ops, after);
    }

    fn inline_to_float(&mut self, object: ObjectRef, wrap_mode: WrapMode) {
        let ObjectRef::Inline { para, offset } = object else {
            return;
        };
        if self.doc.find_paragraph_location(para).is_none() {
            self.status_message = Some("Pictures inside tables stay in line with the text".into());
            return;
        }
        let placed = self.layout.pages.iter().find_map(|page| {
            let (_, frame, _) = self
                .page_objects(page)
                .into_iter()
                .find(|(o, ..)| *o == object)?;
            let mut lines = page.all_lines();
            let (line, text) = lines.find(|(l, _)| l.line.para_id == para)?;
            let start = RectTwip::new(line.x, line.y, Twip::ZERO, Twip::ZERO);
            let top = text.map_or(start, |t| t.to_page(start)).y;
            Some((frame.x - page.body_rect.x, frame.y - top))
        });
        let (Some((x_offset, y_offset)), Some(parts), Some(state)) = (
            placed,
            self.picture_source(object),
            self.object_state(object),
        ) else {
            return;
        };
        let id = self.next_float_id();
        let float = FloatingObject {
            id,
            anchor_para: para,
            x_offset,
            y_offset,
            width: state.width,
            height: state.height,
            wrap_mode,
            rel_h: AnchorRelH::Margin,
            rel_v: AnchorRelV::Paragraph,
            content: parts.floating(&state),
            z: self.top_layer(),
            ..FloatingObject::default()
        };
        let ops = vec![
            DocOp::DeleteRange {
                para,
                start: offset,
                end: offset + 1,
            },
            upsert(float),
        ];
        self.commit_in_place(
            "Wrap Text",
            ops,
            Selection::caret(DocPos::body(para, offset)),
        );
        self.selected_float = Some(id);
    }

    /// Keyboard control of the selected object. Returns `true` when the key was used.
    pub(crate) fn handle_object_key(&mut self, key: UiKey, mods: Modifiers) -> bool {
        let Some(object) = self.selected_object() else {
            return false;
        };
        let floating = !matches!(object, ObjectRef::Inline { .. });
        if self.cropping && matches!(key, UiKey::Escape | UiKey::Enter) {
            self.cropping = false;
            return true;
        }
        if self.text_object().is_some() {
            // The keys are for the text in it. Escape selects the object as a whole.
            if key == UiKey::Escape {
                self.leave_object_text();
                return true;
            }
            return false;
        }
        match key {
            UiKey::Enter | UiKey::F(2) if self.is_text_box(object) && !mods.primary() => {
                return self.write_in_selected();
            }
            UiKey::Enter | UiKey::F(2) if self.selected_graphic().is_some() && !mods.primary() => {
                return self.open_object(object);
            }
            UiKey::Tab if !mods.primary() && self.choose_next_entry(mods.shift) => {}
            UiKey::Escape if self.chosen_entry().is_some() => self.diagram_entry = None,
            UiKey::Delete | UiKey::Backspace if self.delete_chosen_entry() => {}
            UiKey::Tab if floating && !mods.primary() => self.select_next_object(mods.shift),
            UiKey::Left if mods.alt => self.rotate_selected_object(-15.0),
            UiKey::Right if mods.alt => self.rotate_selected_object(15.0),
            UiKey::Escape => self.deselect_object(),
            UiKey::Delete | UiKey::Backspace => self.delete_selected_object(),
            UiKey::Left | UiKey::Right | UiKey::Up | UiKey::Down if floating => {
                let (dx, dy) = match key {
                    UiKey::Left => (-1, 0),
                    UiKey::Right => (1, 0),
                    UiKey::Up => (0, -1),
                    _ => (0, 1),
                };
                if mods.shift {
                    let grow = |side: Twip, dir: i32| {
                        let next = f64::from(side.0) * (1.0 + 0.1 * f64::from(dir));
                        Twip(next.round() as i32)
                    };
                    if dx != 0 {
                        self.edit_selected("Resize Object", |s| ObjectState {
                            width: grow(s.width, dx).max(Twip(crate::object_geometry::MIN_SIDE)),
                            ..s
                        });
                    } else {
                        self.edit_selected("Resize Object", |s| ObjectState {
                            height: grow(s.height, -dy).max(Twip(crate::object_geometry::MIN_SIDE)),
                            ..s
                        });
                    }
                } else {
                    let step = if mods.primary() { 15 } else { 120 };
                    self.edit_selected("Move Object", |s| ObjectState {
                        x: Twip(s.x.0 + dx * step),
                        y: Twip(s.y.0 + dy * step),
                        ..s
                    });
                }
            }
            UiKey::Char('c' | 'C' | 'x' | 'X') if floating && mods.primary() => {
                let cut = matches!(key, UiKey::Char('x' | 'X'));
                self.copy_selected_float(cut);
            }
            _ => {
                // Typing goes into a shape, and next to a picture into the text of the document.
                let types = matches!(key, UiKey::Char(_) | UiKey::Space);
                if floating && !mods.primary() && !mods.alt && types && !self.write_in_selected() {
                    self.deselect_object();
                }
                return false;
            }
        }
        true
    }

    /// Copies a floating picture; pasting inserts it in line with the text.
    pub(crate) fn copy_selected_float(&mut self, cut: bool) {
        let Some(object @ (ObjectRef::Float(_) | ObjectRef::Group(_))) = self.selected_object()
        else {
            return;
        };
        let packed = self.pack_selected_objects();
        let picture = self
            .picture_source(object)
            .filter(|_| self.also_selected.is_empty());
        let (Some(parts), Some(state)) = (picture, self.object_state(object)) else {
            let mut bundle = kata_io::ClipboardBundle::from_plain_text("");
            bundle.plain_text = self.text_of_selected_objects();
            self.store_clipboard(bundle);
            self.copied_objects = packed;
            if cut {
                self.delete_selected_object();
            }
            return;
        };
        let media: kata_model::Files = self
            .doc
            .media
            .shared(&parts.media_id)
            .map(|bytes| (parts.media_id.clone(), Arc::clone(bytes)))
            .into_iter()
            .collect();
        let item = parts.inline(&state);
        self.store_clipboard(kata_io::ClipboardBundle::from_picture(item, media));
        if cut {
            self.delete_selected_object();
        }
    }

    // -------------------------------------------------------------------------------- inserting

    /// Factor that shrinks an object to the text area around the caret; never enlarges.
    pub(crate) fn fit_factor(&self, state: &ObjectState) -> f64 {
        let para = self.doc.selection.head.paragraph;
        let page = self
            .layout
            .pages
            .iter()
            .find(|p| p.own_lines().any(|l| l.line.para_id == para))
            .or_else(|| self.layout.pages.first());
        let Some(page) = page else { return 1.0 };
        let max_w = page
            .own_lines()
            .find(|l| l.line.para_id == para)
            .map_or(page.body_rect.width, |l| l.line.width);
        let (w, h) = state.transform.bounds(state.width, state.height);
        let ratio = |room: Twip, side: Twip| f64::from(room.0.max(1)) / f64::from(side.0.max(1));
        ratio(max_w, w)
            .min(ratio(page.body_rect.height, h))
            .min(1.0)
    }

    pub(crate) fn unused_media_id(&self, extension: &str) -> String {
        self.new_media_id(extension, 0)
    }

    /// A free name when `taken` others are about to be used.
    pub(crate) fn new_media_id(&self, extension: &str, taken: usize) -> String {
        // One more name than there are pictures, so at least one of them is free.
        (1..=self.doc.media.len() + taken + 1)
            .map(|n| format!("image{n}.{extension}"))
            .filter(|id| !self.doc.media.contains_key(id))
            .nth(taken)
            .expect("more names than pictures")
    }

    /// Shows other pictures at these places of a paragraph.
    pub(crate) fn replace_inline_pictures(
        &self,
        para: NodeId,
        pictures: Vec<(usize, PictureParts)>,
    ) -> Option<DocOp> {
        let mut runs = self.doc.paragraph(para)?.runs.clone();
        for (offset, parts) in pictures {
            let idx = picture_run(&self.doc, para, offset)?;
            if let InlineKind::InlineImage {
                media_id,
                crop,
                alt,
                format,
                ..
            } = &mut runs[idx].content
            {
                *media_id = parts.media_id;
                *crop = parts.crop;
                *alt = parts.alt;
                *format = parts.format;
            }
        }
        Some(DocOp::ReplaceRuns { para, runs })
    }

    /// Inserts a picture at its natural size, shrunk to fit the text area, replacing any selection.
    pub fn insert_picture_bytes(&mut self, bytes: Vec<u8>, alt: &str) -> bool {
        let picture = match import_picture(bytes) {
            Ok(picture) => picture,
            Err(err) => {
                self.status_message = Some(format!("Could not insert {alt}: {err}"));
                return false;
            }
        };
        let natural = ObjectState {
            x: Twip::ZERO,
            y: Twip::ZERO,
            width: picture.width,
            height: picture.height,
            transform: picture.transform,
        };
        let state = natural.scaled(self.fit_factor(&natural));
        let media_id = self.unused_media_id(picture.extension);
        let (delete_ops, para, offset) = self.delete_selection_ops(self.doc.selection);
        let mut ops = vec![DocOp::AddMedia {
            media_id: media_id.clone(),
            bytes: picture.bytes,
        }];
        ops.extend(delete_ops);
        ops.push(DocOp::InsertInline {
            para,
            offset,
            item: InlineKind::InlineImage {
                media_id,
                width: Emu::from_twip(state.width),
                height: Emu::from_twip(state.height),
                crop: ImageCrop::default(),
                alt: alt.to_string(),
                transform: state.transform,
                format: Box::default(),
            },
            props: RunProps::default(),
        });
        self.selected_float = None;
        let after = Selection::caret(DocPos::body(para, offset + 1));
        self.commit_tx(
            Transaction::new("Insert Picture", ops).with_selections(self.doc.selection, after),
        );
        self.status_message = Some(format!("Inserted picture: {alt}"));
        true
    }
}
