//! Editing pictures and text boxes: selection, dragging, keyboard control and ribbon commands.
//!
//! A drag previews directly on the document so text reflows live. On release the original geometry
//! is put back and the result committed as one transaction, giving a single Undo step.

use std::collections::BTreeMap;

use kata_model::{
    AnchorRelH, AnchorRelV, DocOp, DocPos, Document, FloatContent, FloatingObject, ImageCrop,
    InlineKind, ObjectTransform, RunProps, Selection, Transaction, WrapMode,
};
use kata_primitives::{Emu, NodeId, PointTwip, RectTwip, Twip};
use kata_render::picture::import_picture;

use crate::controller::{AppController, DragMode, Modifiers, RibbonTab, UiKey};
use crate::object_geometry::{
    DragKind, DragModifiers, ObjectDrag, ObjectRef, ObjectState, ScreenFrame, format_inches,
};
use crate::widgets::{HitTarget, WidgetAction, build_word_ui_frame};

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
    match &mut fl.content {
        FloatContent::Image { transform, .. } => *transform = state.transform,
        FloatContent::TextBox { rotation_deg, .. } => {
            *rotation_deg = (state.transform.degrees().round() as i16).rem_euclid(360);
        }
    }
}

impl AppController {
    /// The selected picture or text box. An inline picture counts as selected when the text
    /// selection covers exactly that picture, so copy, delete and undo need no special cases.
    pub fn selected_object(&self) -> Option<ObjectRef> {
        if let Some(id) = self.selected_float {
            return self
                .doc
                .floats
                .contains_key(&id)
                .then_some(ObjectRef::Float(id));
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

    pub fn select_object(&mut self, object: ObjectRef) {
        match object {
            ObjectRef::Float(id) => self.selected_float = Some(id),
            ObjectRef::Inline { para, offset } => {
                self.selected_float = None;
                self.doc.selection = Selection {
                    anchor: DocPos::body(para, offset),
                    head: DocPos::body(para, offset + 1),
                };
            }
        }
        self.active_tab = RibbonTab::PictureFormat;
    }

    /// Leaves object editing, placing the caret after an inline picture.
    pub fn deselect_object(&mut self) {
        if let Some(ObjectRef::Inline { para, offset }) = self.selected_object() {
            self.doc.selection = Selection::caret(DocPos::body(para, offset + 1));
        }
        self.selected_float = None;
        self.leave_picture_tab();
    }

    pub(crate) fn leave_picture_tab(&mut self) {
        if self.active_tab == RibbonTab::PictureFormat && self.selected_object().is_none() {
            self.active_tab = RibbonTab::Home;
        }
    }

    pub fn object_state(&self, object: ObjectRef) -> Option<ObjectState> {
        match object {
            ObjectRef::Float(id) => {
                let fl = self.doc.floats.get(&id)?;
                Some(ObjectState {
                    x: fl.x_offset,
                    y: fl.y_offset,
                    width: fl.width,
                    height: fl.height,
                    transform: fl.transform(),
                })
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

    pub fn is_text_box(&self, object: ObjectRef) -> bool {
        matches!(object, ObjectRef::Float(id) if self.doc.floats.get(&id)
            .is_some_and(|fl| matches!(fl.content, FloatContent::TextBox { .. })))
    }

    fn picture_source(&self, object: ObjectRef) -> Option<(String, ImageCrop, String)> {
        match object {
            ObjectRef::Float(id) => match &self.doc.floats.get(&id)?.content {
                FloatContent::Image {
                    media_id,
                    crop,
                    alt,
                    ..
                } => Some((media_id.clone(), *crop, alt.clone())),
                FloatContent::TextBox { .. } => None,
            },
            ObjectRef::Inline { para, offset } => {
                let run = picture_run(&self.doc, para, offset)?;
                match &self.doc.paragraph(para)?.runs[run].content {
                    InlineKind::InlineImage {
                        media_id,
                        crop,
                        alt,
                        ..
                    } => Some((media_id.clone(), *crop, alt.clone())),
                    _ => None,
                }
            }
        }
    }

    /// Writes geometry without touching Undo history; used only for live drag previews.
    fn preview_object_state(&mut self, object: ObjectRef, state: &ObjectState) {
        match object {
            ObjectRef::Float(id) => {
                if let Some(fl) = self.doc.floats.get_mut(&id) {
                    apply_to_float(fl, state);
                    self.doc.mark_all_dirty();
                }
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
        let op = match object {
            ObjectRef::Float(id) => self.doc.floats.get(&id).cloned().map(|mut float| {
                apply_to_float(&mut float, state);
                DocOp::UpsertFloat {
                    float,
                    owned_paragraphs: Vec::new(),
                }
            }),
            ObjectRef::Inline { para, offset } => {
                picture_run(&self.doc, para, offset).and_then(|idx| {
                    let mut runs = self.doc.paragraph(para)?.runs.clone();
                    apply_to_inline(&mut runs[idx].content, state);
                    Some(DocOp::ReplaceRuns { para, runs })
                })
            }
        };
        if let Some(op) = op {
            self.commit_in_place(label, vec![op], self.doc.selection);
        }
    }

    /// Commits without scrolling to the caret, which may be far from the object being edited.
    fn commit_in_place(&mut self, label: &str, ops: Vec<DocOp>, after: Selection) {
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
        let inline = page.editable_lines().flat_map(|pl| {
            pl.line.images.iter().map(move |img| {
                let object = ObjectRef::Inline {
                    para: pl.line.para_id,
                    offset: img.byte_start,
                };
                (object, pl.image_frame(img), img.transform)
            })
        });
        let floats = page.floats.iter().filter_map(|pf| {
            let fl = self.doc.floats.get(&pf.float_id)?;
            Some((ObjectRef::Float(pf.float_id), pf.rect, fl.transform()))
        });
        inline.chain(floats).collect()
    }

    /// Pages with their window rectangle (`x`, `y`, `w`, `h`).
    fn page_rects(&self) -> Vec<(usize, [f32; 4])> {
        let canvas = build_word_ui_frame(self).canvas_rect;
        let dpi = self.effective_dpi();
        let mut top = canvas.y + Self::PAGE_GAP_PX - self.scroll_y_px;
        let mut out = Vec::with_capacity(self.layout.pages.len());
        for (idx, page) in self.layout.pages.iter().enumerate() {
            let (w, h) = (page.width.to_px_f32(dpi), page.height.to_px_f32(dpi));
            let left = canvas.x + ((canvas.w - w) * 0.5).max(20.0);
            out.push((idx, [left, top, w, h]));
            top += h + Self::PAGE_GAP_PX;
        }
        out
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
        let dpi = self.effective_dpi();
        let (idx, [px, py, ..]) = self
            .page_rects()
            .into_iter()
            .find(|(_, [_, py, _, ph])| y >= *py && y <= py + ph)?;
        self.layout.hit_test(
            self.layout.pages[idx].page_index,
            PointTwip {
                x: Twip::from_px_f32((x - px).max(0.0), dpi),
                y: Twip::from_px_f32((y - py).max(0.0), dpi),
            },
        )
    }

    /// Whether a hit target really covers the point; turned objects do not fill their bounds.
    pub fn hit_covers(&self, hit: &HitTarget, x: f32, y: f32) -> bool {
        hit.rect.contains(x, y)
            && match &hit.action {
                WidgetAction::ObjectSelect(frame) => {
                    frame.contains(x, y)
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
            .flat_map(kata_layout::LayoutPage::editable_lines)
            .any(|pl| {
                let left = pl.x + pl.line.x_start;
                (left.0..=left.0 + pl.line.content_width.0).contains(&tx.0)
                    && (pl.y.0..=pl.y.0 + pl.line.height.0).contains(&ty.0)
            })
    }

    // --------------------------------------------------------------------------------- dragging

    pub(crate) fn begin_object_drag(&mut self, object: ObjectRef, kind: DragKind, x: f32, y: f32) {
        self.select_object(object);
        if let (Some(origin), Some(frame)) =
            (self.object_state(object), self.object_frame(object, (x, y)))
        {
            self.drag_mode = DragMode::Object(ObjectDrag {
                kind,
                start: (x, y),
                frame,
                origin,
                active: false,
            });
        }
    }

    fn drag_state(&self, drag: &ObjectDrag, x: f32, y: f32) -> ObjectState {
        let mods = DragModifiers {
            shift: self.held_modifiers.shift,
            ctrl: self.held_modifiers.primary(),
        };
        let keep_ratio = !self.is_text_box(drag.frame.object);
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
        self.preview_object_state(object, &state);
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
        if !drag.active {
            return;
        }
        let object = drag.frame.object;
        if let (DragKind::Move, ObjectRef::Inline { para, offset }) = (drag.kind, object) {
            self.status_message = None;
            self.move_inline_picture(para, offset, x, y);
            return;
        }
        let state = self.drag_state(&drag, x, y);
        self.preview_object_state(object, &drag.origin);
        let label = match drag.kind {
            DragKind::Move => "Move Object",
            DragKind::Resize(_) => "Resize Object",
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
        self.preview_object_state(drag.frame.object, &drag.origin);
        self.relayout();
        self.status_message = None;
        true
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

    fn edit_selected(&mut self, label: &str, edit: impl FnOnce(ObjectState) -> ObjectState) {
        if let Some(object) = self.selected_object()
            && let Some(state) = self.object_state(object)
        {
            self.commit_object_state(label, object, &edit(state));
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

    /// Mirrors the picture as seen on the page. The model mirrors before turning, so the turn has
    /// to be reversed to flip along the page axis rather than the picture's own.
    pub fn flip_selected_object(&mut self, horizontal: bool) {
        if self.selected_object().is_some_and(|o| self.is_text_box(o)) {
            self.status_message = Some("Text boxes cannot be flipped".into());
            return;
        }
        self.edit_selected("Flip Picture", |s| {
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
        let keep_ratio = self.selected_object().is_some_and(|o| !self.is_text_box(o));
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
            .and_then(|(id, crop, _)| Some((self.doc.media.get(&id)?.clone(), crop)))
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
        let source = self.selected_object().and_then(|o| self.picture_source(o));
        source.map_or_else(String::new, |(_, _, alt)| alt)
    }

    pub(crate) fn set_selected_alt_text(&mut self, text: &str) {
        let text = text.to_string();
        self.edit_picture("Alt Text", Vec::new(), None, |_, _, alt| *alt = text);
    }

    /// Changes which picture is shown, how it is cropped, or its description.
    fn edit_picture(
        &mut self,
        label: &str,
        mut ops: Vec<DocOp>,
        state: Option<ObjectState>,
        edit: impl FnOnce(&mut String, &mut ImageCrop, &mut String),
    ) {
        let op = match self.selected_object() {
            Some(ObjectRef::Float(id)) => {
                self.doc.floats.get(&id).cloned().and_then(|mut float| {
                    if let Some(state) = &state {
                        apply_to_float(&mut float, state);
                    }
                    let FloatContent::Image {
                        media_id,
                        crop,
                        alt,
                        ..
                    } = &mut float.content
                    else {
                        return None;
                    };
                    edit(media_id, crop, alt);
                    Some(DocOp::UpsertFloat {
                        float,
                        owned_paragraphs: Vec::new(),
                    })
                })
            }
            Some(ObjectRef::Inline { para, offset }) => picture_run(&self.doc, para, offset)
                .and_then(|idx| {
                    let mut runs = self.doc.paragraph(para)?.runs.clone();
                    let content = &mut runs[idx].content;
                    if let Some(state) = &state {
                        apply_to_inline(content, state);
                    }
                    let InlineKind::InlineImage {
                        media_id,
                        crop,
                        alt,
                        ..
                    } = content
                    else {
                        return None;
                    };
                    edit(media_id, crop, alt);
                    Some(DocOp::ReplaceRuns { para, runs })
                }),
            None => None,
        };
        match op {
            Some(op) => {
                ops.push(op);
                self.commit_in_place(label, ops, self.doc.selection);
            }
            None => self.say("Select a picture first"),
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
            .and_then(|o| Some((self.picture_source(o)?.1, self.object_state(o)?)));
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
        self.edit_picture("Crop Picture", Vec::new(), Some(state), |_, crop, _| {
            *crop = new;
        });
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
        self.edit_picture("Change Picture", ops, Some(state), |media_id, crop, alt| {
            *media_id = new_id;
            *crop = ImageCrop::default();
            *alt = name;
        });
    }

    pub fn delete_selected_object(&mut self) {
        match self.selected_object() {
            Some(ObjectRef::Float(id)) => {
                self.selected_float = None;
                let ops = vec![DocOp::RemoveFloat { id }];
                self.commit_in_place("Delete Object", ops, self.doc.selection);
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
            (Some(ObjectRef::Float(id)), Some(wrap_mode)) => {
                if let Some(fl) = self.doc.floats.get(&id)
                    && fl.wrap_mode != wrap_mode
                {
                    let float = FloatingObject {
                        wrap_mode,
                        ..fl.clone()
                    };
                    let ops = vec![DocOp::UpsertFloat {
                        float,
                        owned_paragraphs: Vec::new(),
                    }];
                    self.commit_in_place("Wrap Text", ops, self.doc.selection);
                }
            }
            (Some(object @ ObjectRef::Float(_)), None) => self.float_to_inline(object),
            (Some(object @ ObjectRef::Inline { .. }), Some(wrap)) => {
                self.inline_to_float(object, wrap);
            }
            _ => {}
        }
    }

    fn float_to_inline(&mut self, object: ObjectRef) {
        let ObjectRef::Float(id) = object else { return };
        let (Some((media_id, crop, alt)), Some(state), Some(para)) = (
            self.picture_source(object),
            self.object_state(object),
            self.doc.floats.get(&id).map(|fl| fl.anchor_para),
        ) else {
            self.status_message = Some("Text boxes cannot be placed in line with text".into());
            return;
        };
        let item = InlineKind::InlineImage {
            media_id,
            width: Emu::from_twip(state.width),
            height: Emu::from_twip(state.height),
            crop,
            alt,
            transform: state.transform,
        };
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
            let top = page.lines.iter().find(|l| l.line.para_id == para)?.y;
            Some((frame.x - page.body_rect.x, frame.y - top))
        });
        let (Some((x_offset, y_offset)), Some((media_id, crop, alt)), Some(state)) = (
            placed,
            self.picture_source(object),
            self.object_state(object),
        ) else {
            return;
        };
        let id = self
            .doc
            .floats
            .keys()
            .next_back()
            .map_or(1, |last| last + 1);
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
            content: FloatContent::Image {
                media_id,
                crop,
                alt,
                transform: state.transform,
            },
        };
        let ops = vec![
            DocOp::DeleteRange {
                para,
                start: offset,
                end: offset + 1,
            },
            DocOp::UpsertFloat {
                float,
                owned_paragraphs: Vec::new(),
            },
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
        let floating = matches!(object, ObjectRef::Float(_));
        match key {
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
                // Any other editing key goes to the text, as it does in Word.
                if floating && !mods.primary() && !mods.alt {
                    self.selected_float = None;
                    self.leave_picture_tab();
                }
                return false;
            }
        }
        true
    }

    /// Copies a floating picture; pasting inserts it in line with the text.
    pub(crate) fn copy_selected_float(&mut self, cut: bool) {
        let Some(object @ ObjectRef::Float(_)) = self.selected_object() else {
            return;
        };
        let (Some((media_id, crop, alt)), Some(state)) =
            (self.picture_source(object), self.object_state(object))
        else {
            self.status_message = Some("Text boxes cannot be copied yet".into());
            return;
        };
        let media: BTreeMap<_, _> = self
            .doc
            .media
            .get_key_value(&media_id)
            .map(|(k, v)| (k.clone(), v.clone()))
            .into_iter()
            .collect();
        let item = InlineKind::InlineImage {
            media_id,
            width: Emu::from_twip(state.width),
            height: Emu::from_twip(state.height),
            crop,
            alt,
            transform: state.transform,
        };
        self.store_clipboard(kata_io::ClipboardBundle::from_picture(item, media));
        if cut {
            self.delete_selected_object();
        }
    }

    // -------------------------------------------------------------------------------- inserting

    /// Factor that shrinks an object to the text area around the caret; never enlarges.
    fn fit_factor(&self, state: &ObjectState) -> f64 {
        let para = self.doc.selection.head.paragraph;
        let page = self
            .layout
            .pages
            .iter()
            .find(|p| p.editable_lines().any(|l| l.line.para_id == para))
            .or_else(|| self.layout.pages.first());
        let Some(page) = page else { return 1.0 };
        let max_w = page
            .editable_lines()
            .find(|l| l.line.para_id == para)
            .map_or(page.body_rect.width, |l| l.line.width);
        let (w, h) = state.transform.bounds(state.width, state.height);
        let ratio = |room: Twip, side: Twip| f64::from(room.0.max(1)) / f64::from(side.0.max(1));
        ratio(max_w, w)
            .min(ratio(page.body_rect.height, h))
            .min(1.0)
    }

    fn unused_media_id(&self, extension: &str) -> String {
        // One more name than there are pictures, so at least one of them is free.
        (1..=self.doc.media.len() + 1)
            .map(|n| format!("image{n}.{extension}"))
            .find(|id| !self.doc.media.contains_key(id))
            .expect("more names than pictures")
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
