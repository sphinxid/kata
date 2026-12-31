use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use kata_model::{
    AnchorRelH, AnchorRelV, Block, ChangeBar, DocPos, Document, FieldCode, FloatingObject,
    InlineKind, LineNumberRestart, ListCounterEvaluator, MarkupDisplayMode, NotePlace, NoteRestart,
    NumFmt, Paragraph, SectionBreakType, TabAlignment, WrapMode, format_number,
};
use kata_primitives::{
    CaretAffinity, Color, HalfPt, NodeId, PointTwip, RectTwip, RevisionId, StoryId, Twip,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::display::{DrawCommand, PageDisplayList, PositionedGlyph};
use crate::fonts::FontDatabase;
use crate::kept::{
    Anchors, Around, Change, Flow, Kept, LaidOutBlock, Last, LineCount, Mark, Start,
};
use crate::margins::{PageFields, page_footer, page_header};
pub use crate::objects::PlacedText;
use crate::objects::{
    ObjectOnPage, emit_object, emit_picture, emit_span_effects, place_object, shown_size,
};
use crate::paragraph::{
    ExclusionZone, FieldEvalContext, LaidOutParagraph, LineBox, LineImage, ParagraphLayouter,
};
use crate::table::{LaidOutTable, PlacedTableSlice, TableLayouter, emit_border_line};
use crate::text_marks::{draw_box, draw_emphasis, draw_strike, draw_underline};
use crate::vertical::{self, Sheet};

#[derive(Debug, Error)]
pub enum LayoutError {
    #[error("INV-13 pagination fuel budget exhausted after {fuel} iterations")]
    FuelExhausted { fuel: usize },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutConfig {
    /// Strict fuel limit guarding against infinite pagination loops (`INV-13`).
    pub max_fuel_override: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedLine {
    pub x: Twip,
    pub y: Twip,
    pub line: Arc<LineBox>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedFloat {
    pub float_id: u32,
    pub page_index: usize,
    pub rect: RectTwip,
    pub wrap_mode: WrapMode,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutPage {
    pub page_index: usize,
    pub section_idx: usize,
    pub page_number: u32,
    pub width: Twip,
    pub height: Twip,
    pub body_rect: RectTwip,
    pub header_rect: Option<RectTwip>,
    pub footer_rect: Option<RectTwip>,
    pub footnote_rect: Option<RectTwip>,
    pub has_footnote_continuation: bool,
    pub lines: Vec<PlacedLine>,
    pub table_lines: Vec<PlacedLine>,
    /// Lines of footnotes.
    #[serde(default)]
    pub note_lines: Vec<PlacedLine>,
    #[serde(default)]
    pub header_lines: Vec<PlacedLine>,
    #[serde(default)]
    pub footer_lines: Vec<PlacedLine>,
    pub tables: Vec<PlacedTableSlice>,
    pub floats: Vec<PlacedFloat>,
    /// Text in the objects, from the back to the front.
    #[serde(default)]
    pub texts: Vec<PlacedText>,
    /// Text in turned cells of tables.
    #[serde(default)]
    pub turned: Vec<PlacedText>,
    /// The text of the page is vertical, and all of it is the last one of `turned`.
    #[serde(default)]
    pub vertical: bool,
    pub display_list: PageDisplayList,
}

impl LayoutPage {
    /// The text itself and its footnotes.
    pub fn editable_lines(&self) -> impl Iterator<Item = &PlacedLine> {
        self.body_lines().chain(&self.note_lines)
    }

    pub fn body_lines(&self) -> impl Iterator<Item = &PlacedLine> {
        self.lines.iter().chain(&self.table_lines)
    }

    /// Vertical text of the page, which is turned as a whole.
    pub fn vertical_text(&self) -> Option<&PlacedText> {
        self.turned.last().filter(|_| self.vertical)
    }

    /// As [`Self::editable_lines`], but vertical text is among them. Its lines are where they are
    /// before they are turned.
    pub fn own_lines(&self) -> impl Iterator<Item = &PlacedLine> {
        let vertical = self.vertical_text().into_iter().flat_map(|t| &t.lines);
        self.editable_lines().chain(vertical)
    }

    /// Equations: paragraph, place in it, the start of the baseline on the page, and the layout.
    /// Those in turned text are not among them.
    pub fn equations(
        &self,
    ) -> impl Iterator<Item = (NodeId, usize, PointTwip, &crate::math::LaidOutMathBox)> {
        let in_objects = self.texts.iter().flat_map(|text| &text.lines);
        let lines = self.editable_lines().chain(self.margin_lines());
        lines.chain(in_objects).flat_map(|pl| {
            pl.line.math_boxes.iter().map(move |mb| {
                let origin = PointTwip {
                    x: pl.x + mb.x,
                    y: pl.y + pl.line.baseline,
                };
                (pl.line.para_id, mb.byte_start, origin, &mb.math)
            })
        })
    }

    /// Header and footer.
    pub fn margin_lines(&self) -> impl Iterator<Item = &PlacedLine> {
        self.header_lines.iter().chain(&self.footer_lines)
    }

    /// Every line, with the text of the object it is in.
    pub fn all_lines(&self) -> impl Iterator<Item = (&PlacedLine, Option<&PlacedText>)> {
        let in_objects = self.texts.iter().chain(&self.turned);
        let in_objects =
            in_objects.flat_map(|text| text.lines.iter().map(move |l| (l, Some(text))));
        let others = self.editable_lines().chain(self.margin_lines());
        others.map(|l| (l, None)).chain(in_objects)
    }
}

impl PlacedLine {
    /// Top and height of the text, without the space to the borders of the paragraph.
    pub fn text_span(&self) -> (Twip, Twip) {
        let line = &self.line;
        (
            self.y + line.gap_above + line.space_above,
            line.height - line.gap_above - line.space_above - line.space_below,
        )
    }

    /// Page-space unrotated frame of an inline image on this line.
    pub fn image_frame(&self, img: &LineImage) -> RectTwip {
        let (bw, bh) = img.bounds();
        let top = (self.y + self.line.baseline - bh).max(self.y);
        RectTwip::new(
            Twip(self.x.0 + img.x.0 + (bw.0 - img.width.0) / 2),
            Twip(top.0 + (bh.0 - img.height.0) / 2),
            img.width,
            img.height,
        )
    }
}

/// One caret-addressable item on a line, in line-relative coordinates.
struct LineSlot {
    x0: Twip,
    x1: Twip,
    byte_start: usize,
    byte_end: usize,
}

/// Glyphs, pictures and equations of a line; all of them can hold a caret on either side.
fn line_slots(line: &LineBox) -> impl Iterator<Item = LineSlot> + '_ {
    let glyphs = line
        .spans
        .iter()
        .filter(|sp| sp.is_tab_leader.is_none())
        .flat_map(|sp| {
            sp.glyphs.iter().map(move |g| LineSlot {
                x0: sp.x + g.x_offset,
                x1: sp.x + g.x_offset + g.advance,
                byte_start: g.byte_start,
                byte_end: g.byte_end,
            })
        });
    let images = line.images.iter().map(|img| LineSlot {
        x0: img.x,
        x1: img.x + img.bounds().0,
        byte_start: img.byte_start,
        byte_end: img.byte_start + 1,
    });
    let math = line.math_boxes.iter().map(|mb| LineSlot {
        x0: mb.x,
        x1: mb.x + mb.math.width,
        byte_start: mb.byte_start,
        byte_end: mb.byte_start + 1,
    });
    glyphs.chain(images).chain(math)
}

fn line_x_for_offset(pl: &PlacedLine, byte_offset: usize) -> Twip {
    if byte_offset <= pl.line.byte_start {
        return pl.x + pl.line.x_start;
    }
    let mut trailing = None;
    for slot in line_slots(&pl.line) {
        if byte_offset == slot.byte_start {
            return pl.x + slot.x0;
        }
        if byte_offset == slot.byte_end {
            trailing = Some(slot.x1);
        }
    }
    pl.x + trailing.unwrap_or(pl.line.x_start + pl.line.content_width)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutSnapshot {
    pub revision: RevisionId,
    /// Pages that stay the same are shared with the layout before.
    pub pages: Vec<Arc<LayoutPage>>,
    pub fuel_used: usize,
}

impl LayoutSnapshot {
    /// Resolves exact `(page_index, caret_rect)` in page-space Twips for a `DocPos`,
    /// honoring soft-wrap affinity (`TC-LAY-017`) across both body lines and table cells.
    pub fn caret_rect(&self, pos: DocPos) -> Option<(usize, RectTwip)> {
        self.caret_rect_on(pos, None)
    }

    /// As [`Self::caret_rect`]. A header shows on many pages; `page` picks one of them.
    pub fn caret_rect_on(&self, pos: DocPos, page: Option<usize>) -> Option<(usize, RectTwip)> {
        let shown = |p: &&Arc<LayoutPage>| page.is_none_or(|index| p.page_index == index);
        let of_paragraph = || {
            let pages = self.pages.iter().filter(shown);
            let lines = pages.flat_map(|p| p.all_lines().map(move |(l, t)| (p.page_index, l, t)));
            lines.filter(|(_, l, _)| l.line.para_id == pos.paragraph)
        };
        let caret = |(page, pl, text): (usize, &PlacedLine, Option<&PlacedText>), x: Twip| {
            let (top, height) = pl.text_span();
            let rect = RectTwip::new(x, top, Twip(20), height);
            Some((page, text.map_or(rect, |t| t.to_page(rect))))
        };
        let mut candidates = of_paragraph()
            .filter(|(_, l, _)| (l.line.byte_start..=l.line.byte_end).contains(&pos.byte_offset));
        let chosen = match pos.affinity {
            CaretAffinity::Upstream => candidates.next(),
            CaretAffinity::Downstream => candidates.last(),
        };
        if let Some(chosen) = chosen {
            return caret(chosen, line_x_for_offset(chosen.1, pos.byte_offset));
        }
        let first = of_paragraph().next()?;
        caret(first, first.1.x + first.1.line.x_start)
    }

    /// Computes page-space highlight rectangles for byte range `[start, end)` within `para`
    /// (used for selection highlights, Find match highlights, and live spellcheck squiggles).
    pub fn range_rects(&self, para: NodeId, start: usize, end: usize) -> Vec<(usize, RectTwip)> {
        if start >= end {
            return Vec::new();
        }
        let mut rects = Vec::new();
        for page in &self.pages {
            for (pl, text) in page.all_lines() {
                if pl.line.para_id != para {
                    continue;
                }
                let lo = start.max(pl.line.byte_start);
                let hi = end.min(pl.line.byte_end);
                if lo >= hi {
                    continue;
                }
                let x0 = line_x_for_offset(pl, lo);
                let x1 = line_x_for_offset(pl, hi);
                let w = (x1 - x0).max(Twip(40));
                let (top, height) = pl.text_span();
                let rect = RectTwip::new(x0, top, w, height);
                let rect = text.map_or(rect, |t| t.to_page(rect));
                rects.push((page.page_index, rect));
            }
        }
        rects
    }

    /// Lines below a part of a paragraph, from its start to its end, by page.
    pub fn underlines(
        &self,
        para: NodeId,
        start: usize,
        end: usize,
    ) -> Vec<(usize, [PointTwip; 2])> {
        let mut found = Vec::new();
        for page in &self.pages {
            for (pl, text) in page.all_lines().filter(|l| l.0.line.para_id == para) {
                let (from, to) = (start.max(pl.line.byte_start), end.min(pl.line.byte_end));
                if from < to {
                    let (top, height) = pl.text_span();
                    let ends = [from, to].map(|at| {
                        let x = line_x_for_offset(pl, at);
                        let point = PointTwip { x, y: top + height };
                        text.map_or(point, |t| t.point_on_page(point))
                    });
                    found.push((page.page_index, ends));
                }
            }
        }
        found
    }

    /// Computes page-space highlight rectangles for an arbitrary (possibly multi-paragraph) `Selection`.
    pub fn selection_rects(
        &self,
        doc: &Document,
        sel: kata_model::Selection,
    ) -> Vec<(usize, RectTwip)> {
        if sel.is_collapsed() {
            return Vec::new();
        }
        if sel.anchor.paragraph == sel.head.paragraph {
            let lo = sel.anchor.byte_offset.min(sel.head.byte_offset);
            let hi = sel.anchor.byte_offset.max(sel.head.byte_offset);
            return self.range_rects(sel.anchor.paragraph, lo, hi);
        }

        // Collect all editable paragraph IDs in visual document order (body + tables)
        let mut order: Vec<NodeId> = Vec::new();
        for page in &self.pages {
            for (pl, _) in page.all_lines() {
                if order.last().copied() != Some(pl.line.para_id)
                    && !order.contains(&pl.line.para_id)
                {
                    order.push(pl.line.para_id);
                }
            }
        }

        let pos_a = order.iter().position(|&id| id == sel.anchor.paragraph);
        let pos_h = order.iter().position(|&id| id == sel.head.paragraph);
        let (Some(ia), Some(ih)) = (pos_a, pos_h) else {
            return Vec::new();
        };
        let (start_idx, start_off, end_idx, end_off) = if ia <= ih {
            (ia, sel.anchor.byte_offset, ih, sel.head.byte_offset)
        } else {
            (ih, sel.head.byte_offset, ia, sel.anchor.byte_offset)
        };

        let mut rects = Vec::new();
        for (idx, &pid) in order[start_idx..=end_idx].iter().enumerate() {
            let abs_idx = start_idx + idx;
            let plen = doc
                .paragraph(pid)
                .map_or(0, kata_model::Paragraph::logical_len);
            let lo = if abs_idx == start_idx { start_off } else { 0 };
            let hi = if abs_idx == end_idx { end_off } else { plen };
            if lo < hi {
                rects.extend(self.range_rects(pid, lo, hi));
            } else if abs_idx != end_idx {
                for page in &self.pages {
                    if let Some((pl, text)) = page.all_lines().find(|l| l.0.line.para_id == pid) {
                        let (top, height) = pl.text_span();
                        let x = pl.x + pl.line.x_start;
                        let rect = RectTwip::new(x, top, Twip(120), height);
                        let rect = text.map_or(rect, |t| t.to_page(rect));
                        rects.push((page.page_index, rect));
                        break;
                    }
                }
            }
        }
        rects
    }

    /// Maps a point on `page_index` (in page-space Twips) back to the nearest `DocPos` (`INV-15`, `TC-LAY-017`),
    /// searching both body paragraphs and table cells.
    pub fn hit_test(&self, page_index: usize, pt: PointTwip) -> Option<DocPos> {
        let page = self.pages.get(page_index)?;
        if let Some(cell) = page.turned.iter().find(|t| t.contains(pt)) {
            return nearest_position(cell.lines.iter(), cell.off_page(pt));
        }
        nearest_position(page.editable_lines(), pt)
    }

    /// The text of the topmost object at this point.
    pub fn text_at(&self, page_index: usize, pt: PointTwip) -> Option<&PlacedText> {
        let page = self.pages.get(page_index)?;
        page.texts.iter().rev().find(|t| t.contains(pt))
    }

    /// As [`Self::hit_test`], for the text of one object. The point may be outside of it.
    pub fn hit_test_object(&self, page_index: usize, float: u32, pt: PointTwip) -> Option<DocPos> {
        let page = self.pages.get(page_index)?;
        let text = page.texts.iter().find(|t| t.float_id == float)?;
        nearest_position(text.lines.iter(), text.off_page(pt))
    }

    /// One line up or down within the text of an object. `x` is where the cursor would like to be
    /// and is counted like the lines of the object.
    pub fn step_in_object(
        &self,
        pos: DocPos,
        down: bool,
        x: Option<Twip>,
    ) -> Option<(DocPos, Twip)> {
        let (_, text) = self.object_of(pos.paragraph)?;
        let holds = |l: &PlacedLine| {
            l.line.para_id == pos.paragraph
                && (l.line.byte_start..=l.line.byte_end).contains(&pos.byte_offset)
        };
        let at = text.lines.iter().position(holds)?;
        let x = x.unwrap_or_else(|| line_x_for_offset(&text.lines[at], pos.byte_offset));
        let to = if down { at + 1 } else { at.checked_sub(1)? };
        let line = text.lines.get(to)?;
        let (top, height) = line.text_span();
        let point = PointTwip {
            x,
            y: top + Twip(height.0 / 2),
        };
        Some((nearest_position(std::iter::once(line), point)?, x))
    }

    /// The place one line on in vertical text. `x` is where in the line the cursor would like to
    /// be. Returns `None` if the text at `pos` is not vertical.
    pub fn step_in_vertical_text(
        &self,
        pos: DocPos,
        down: bool,
        x: Option<Twip>,
    ) -> Option<(DocPos, Twip)> {
        let texts = self.pages.iter().filter_map(|p| p.vertical_text());
        let lines: Vec<&PlacedLine> = texts.flat_map(|t| &t.lines).collect();
        let at = lines.iter().position(|l| {
            l.line.para_id == pos.paragraph
                && (l.line.byte_start..=l.line.byte_end).contains(&pos.byte_offset)
                && (pos.affinity == CaretAffinity::Upstream
                    || pos.byte_offset < l.line.byte_end
                    || l.line.is_last_line)
        })?;
        let x = x.unwrap_or_else(|| line_x_for_offset(lines[at], pos.byte_offset));
        let to = if down { at + 1 } else { at.saturating_sub(1) };
        let line = lines[to.min(lines.len() - 1)];
        let (top, height) = line.text_span();
        let y = top + Twip(height.0 / 2);
        let point = PointTwip { x, y };
        Some((nearest_position(std::iter::once(line), point)?, x))
    }

    /// The object that holds this paragraph.
    pub fn object_of(&self, para: NodeId) -> Option<(usize, &PlacedText)> {
        self.pages.iter().find_map(|page| {
            let holds = |t: &&PlacedText| t.lines.iter().any(|l| l.line.para_id == para);
            Some((page.page_index, page.texts.iter().find(holds)?))
        })
    }

    /// As [`Self::hit_test`], for the header and footer.
    pub fn hit_test_margins(&self, page_index: usize, pt: PointTwip) -> Option<DocPos> {
        nearest_position(self.pages.get(page_index)?.margin_lines(), pt)
    }
}

fn nearest_position<'a>(
    lines: impl Iterator<Item = &'a PlacedLine>,
    pt: PointTwip,
) -> Option<DocPos> {
    let chosen = lines.min_by_key(|pl| {
        let dy = if pt.y.0 < pl.y.0 {
            pl.y.0 - pt.y.0
        } else if pt.y.0 > pl.y.0 + pl.line.height.0 {
            pt.y.0 - (pl.y.0 + pl.line.height.0)
        } else {
            0
        };
        let dx = if pt.x.0 < pl.x.0 {
            pl.x.0 - pt.x.0
        } else if pt.x.0 > pl.x.0 + pl.line.width.0 {
            pt.x.0 - (pl.x.0 + pl.line.width.0)
        } else {
            0
        };
        (dy, dx)
    })?;

    if line_slots(&chosen.line).next().is_none() {
        return Some(DocPos {
            story: StoryId::Body,
            paragraph: chosen.line.para_id,
            byte_offset: chosen.line.byte_start,
            affinity: CaretAffinity::Downstream,
        });
    }

    let local_x = pt.x - chosen.x;
    if local_x <= chosen.line.x_start {
        return Some(DocPos {
            story: StoryId::Body,
            paragraph: chosen.line.para_id,
            byte_offset: chosen.line.byte_start,
            affinity: CaretAffinity::Downstream,
        });
    }

    let mut best_offset = chosen.line.byte_end;
    let mut best_dist = i32::MAX;
    let mut affinity = CaretAffinity::Upstream;

    for slot in line_slots(&chosen.line) {
        let (x0, x1) = (slot.x0.0, slot.x1.0);
        if local_x.0 >= x0 && local_x.0 <= x1 {
            let (byte_offset, affinity) = if local_x.0 < x0 + (x1 - x0) / 2 {
                (slot.byte_start, CaretAffinity::Downstream)
            } else {
                (slot.byte_end, CaretAffinity::Upstream)
            };
            return Some(DocPos {
                story: StoryId::Body,
                paragraph: chosen.line.para_id,
                byte_offset,
                affinity,
            });
        }
        let d0 = (local_x.0 - x0).abs();
        if d0 < best_dist {
            best_dist = d0;
            best_offset = slot.byte_start;
            affinity = CaretAffinity::Downstream;
        }
        let d1 = (local_x.0 - x1).abs();
        if d1 < best_dist {
            best_dist = d1;
            best_offset = slot.byte_end;
            affinity = CaretAffinity::Upstream;
        }
    }

    Some(DocPos {
        story: StoryId::Body,
        paragraph: chosen.line.para_id,
        byte_offset: best_offset,
        affinity,
    })
}

/// Rows of a table on a page, with the table that they belong to.
pub(crate) type PlacedTable = (PlacedTableSlice, Arc<LaidOutTable>);

/// Deterministic pagination & incremental layout engine with paragraph memoization and page checkpointing.
pub struct LayoutEngine {
    fonts: Arc<FontDatabase>,
    config: LayoutConfig,
    kept: Kept,
    /// Results of the fields in headers and footers that depend on the page, by their code.
    margins: Vec<BTreeMap<String, String>>,
    page_notes: BTreeMap<u32, String>,
}

impl LayoutEngine {
    pub fn new(fonts: Arc<FontDatabase>, config: LayoutConfig) -> Self {
        Self {
            fonts,
            config,
            kept: Kept::default(),
            margins: Vec::new(),
            page_notes: BTreeMap::new(),
        }
    }

    pub fn deterministic() -> Self {
        Self::new(
            Arc::new(FontDatabase::deterministic()),
            LayoutConfig::default(),
        )
    }

    /// Interactive desktop layout engine loading bundled fonts + downloaded Kata fonts + OS fallbacks.
    pub fn system_with_fallback() -> Self {
        Self::new(
            Arc::new(FontDatabase::system_with_fallback()),
            LayoutConfig::default(),
        )
    }

    pub fn fonts(&self) -> &FontDatabase {
        &self.fonts
    }

    pub fn fonts_mut(&mut self) -> &mut FontDatabase {
        self.clear_caches();
        Arc::make_mut(&mut self.fonts)
    }

    pub fn fonts_arc(&self) -> Arc<FontDatabase> {
        Arc::clone(&self.fonts)
    }

    pub fn clear_caches(&mut self) {
        self.kept = Kept::default();
    }

    /// Computes a completely fresh layout from scratch (ground truth oracle for `INV-14`).
    pub fn layout_full(&mut self, doc: &Document) -> Result<LayoutSnapshot, LayoutError> {
        let kept = std::mem::take(&mut self.kept);
        let margins = self.margins.clone();
        let page_notes = self.page_notes.clone();
        let res = self.paginate(doc);
        self.kept = kept;
        self.margins = margins;
        self.page_notes = page_notes;
        res
    }

    /// Lays out only what is not the same as in the last call. The result is that of
    /// [`Self::layout_full`] (`INV-14`).
    pub fn layout_incremental(&mut self, doc: &Document) -> Result<LayoutSnapshot, LayoutError> {
        self.paginate(doc)
    }

    /// Endnotes come after the last text of the document or of their section. Returns the first
    /// paragraph of each group.
    fn append_endnotes(
        &mut self,
        doc: &Document,
        anchors: &Anchors<'_>,
        section_blocks: &mut [Flow],
    ) -> Vec<NodeId> {
        let mut first = Vec::new();
        if doc.endnotes.is_empty() || section_blocks.is_empty() {
            return first;
        }
        let last = section_blocks.len() - 1;
        let by_section = doc.settings.endnotes.place == NotePlace::Closer;
        let mut group = None;
        for (id, number, section) in doc.note_labels(true) {
            let at = if by_section { section.min(last) } else { last };
            let width = column_width(&vertical::flow(&doc.sections[at].props));
            let mut label = Some(number.as_str());
            for block in doc.endnotes.get(&id).map_or(&[][..], |note| &note.blocks) {
                let Block::Paragraph(para_id) = block else {
                    continue;
                };
                let label = label.take();
                let opens = group != Some(at);
                let laid = self
                    .kept
                    .endnote(doc, &self.fonts, *para_id, width, label, opens);
                let Some(laid) = laid else {
                    continue;
                };
                if opens {
                    group = Some(at);
                    first.push(*para_id);
                }
                let around = self.kept.around(doc, anchors, *block);
                section_blocks[at].push(LaidOutBlock::Paragraph(laid), around);
            }
        }
        first
    }

    fn paginate(&mut self, doc: &Document) -> Result<LayoutSnapshot, LayoutError> {
        let shown = doc.as_shown();
        let noted = !doc.footnotes.is_empty() || !doc.endnotes.is_empty();
        let shown = shown.or_else(|| noted.then(|| doc.for_layout()));
        let doc = shown.as_ref().unwrap_or(doc);
        self.kept.prepare(doc);
        let by_page = !doc.footnotes.is_empty()
            && (0..doc.sections.len())
                .any(|s| doc.note_numbering(s, false).restart == NoteRestart::Page);
        let codes = margin_codes(doc);
        let mut expected = self.kept.last.as_ref().map_or(0, |p| p.pages.len()) as u32;
        if !by_page && codes.is_empty() {
            self.margins.clear();
            return self.paginate_once(doc, expected, &codes);
        }
        // What only the finished pages tell: how many there are, which headings are on them, and
        // which notes. It is seldom different from the time before.
        let mut numbered = by_page.then(|| {
            let mut copy = doc.clone();
            copy.page_notes = std::mem::take(&mut self.page_notes);
            copy.count_notes();
            copy
        });
        let mut rounds = 0;
        loop {
            rounds += 1;
            let shown = numbered.as_ref().unwrap_or(doc);
            let snapshot = self.paginate_once(shown, expected, &codes)?;
            let total = snapshot.pages.len() as u32;
            let margins = margin_texts(doc, &snapshot, &codes);
            let notes = if by_page {
                notes_by_page(doc, &snapshot)
            } else {
                BTreeMap::new()
            };
            let same_notes = numbered.as_ref().is_none_or(|d| d.page_notes == notes);
            let done = total == expected && margins == self.margins && same_notes;
            self.margins = margins;
            self.page_notes.clone_from(&notes);
            if done || rounds == 4 {
                return Ok(snapshot);
            }
            if let Some(copy) = &mut numbered {
                copy.page_notes = notes;
                copy.count_notes();
            }
            expected = total;
        }
    }

    fn paginate_once(
        &mut self,
        doc: &Document,
        total_pages: u32,
        codes: &BTreeSet<String>,
    ) -> Result<LayoutSnapshot, LayoutError> {
        let total_blocks: usize = doc.sections.iter().map(|s| s.blocks.len()).sum();
        let fuel_limit = self
            .config
            .max_fuel_override
            .unwrap_or_else(|| (total_blocks.saturating_mul(64)).max(10_000));
        let mut fuel_used = 0_usize;

        let old = self.kept.last.take();
        let anchors = Anchors::of(doc);
        let around = Around::of(doc, &anchors);
        let total = says_total(doc, codes).then_some(total_pages);

        // Pre-compute list markers in exact document order (`TC-STY-006`)
        let mut list_eval = ListCounterEvaluator::new();
        let mut section_blocks: Vec<Flow> = Vec::with_capacity(doc.sections.len());
        let mut markers: BTreeMap<NodeId, (String, Twip, Twip)> = BTreeMap::new();

        for sec in &doc.sections {
            let col_w = column_width(&vertical::flow(&sec.props));

            let grid = sec.props.grid;
            let mut list = Flow::default();
            for blk in &sec.blocks {
                match blk {
                    Block::Paragraph(pid) => {
                        let (laid, marker) = self.kept.paragraph(
                            doc,
                            &self.fonts,
                            *pid,
                            col_w,
                            grid,
                            &mut list_eval,
                        );
                        if let Some(marker) = marker {
                            markers.insert(*pid, marker);
                        }
                        let around = self.kept.around(doc, &anchors, *blk);
                        list.push(LaidOutBlock::Paragraph(laid), around);
                    }
                    Block::Table(tid) => {
                        let table = self
                            .kept
                            .table(doc, &self.fonts, *tid, col_w, &mut list_eval);
                        if let Some(table) = table {
                            let around = self.kept.around(doc, &anchors, *blk);
                            list.push(LaidOutBlock::Table(table), around);
                        }
                    }
                }
            }
            section_blocks.push(list);
        }
        let first_endnotes = self.append_endnotes(doc, &anchors, &mut section_blocks);

        // Pages before the change are used again, and those after it once a page starts as before.
        let numbered = doc.sections.iter().any(|s| s.props.line_numbers.is_some());
        let owners = numbered.then(|| owners_of_lines(doc));
        let old =
            old.filter(|old| old.around == around && old.total == total && !old.pages.is_empty());
        let change = old
            .as_ref()
            .map(|old| Change::between(&old.flows, &section_blocks));
        let mut made: Vec<Made> = Vec::new();
        let mut marks: Vec<Mark> = Vec::new();
        let mut at = Start::default();
        let same_margins = |old: &Last, n: usize| old.margins.get(n) == self.margins.get(n);
        if let (Some(old), Some(change)) = (&old, &change) {
            let stays = |(n, mark): &(usize, &Mark)| {
                same_margins(old, *n) && change.is_none_or(|c| mark.reads_to < c.first)
            };
            let mut keep = old.marks.iter().enumerate().take_while(stays).count();
            if keep < old.pages.len() {
                while !old.marks[keep].whole {
                    keep -= 1;
                }
                at = old.marks[keep].start.clone();
            }
            let kept = old.pages[..keep].iter();
            made.extend(kept.map(|page| Made::Before(Arc::clone(page))));
            marks.extend_from_slice(&old.marks[..keep]);
        }
        // From where on all is as before, and how far the blocks have moved.
        let same_margins_from = old.as_ref().map_or(usize::MAX, |old| {
            let count = old.pages.len();
            let same = (0..count).rev().take_while(|n| same_margins(old, *n));
            count - same.count()
        });
        let as_before = |start: &Start, page: usize| {
            let (old, change) = (old.as_ref()?, *change.as_ref()?);
            let before = old.marks.get(page).filter(|mark| mark.whole)?;
            let (new_len, old_len) = (
                section_blocks.get(start.section)?.blocks.len(),
                old.flows.get(start.section)?.blocks.len(),
            );
            let same_blocks = change.is_none_or(|change| {
                start.section > change.last_section
                    || (start.section == change.last_section
                        && start.block + change.tail >= new_len)
            });
            let block = (start.block + old_len).checked_sub(new_len)?;
            let first = (start.block == 0) == (block == 0);
            let moved = Start {
                block,
                ..start.clone()
            };
            let same = same_blocks && first && page >= same_margins_from && before.start == moved;
            same.then_some(old)
        };
        let finished = made.len() == old.as_ref().map_or(usize::MAX, |old| old.pages.len());

        let mut start_sec = at.section;
        if finished {
            start_sec = doc.sections.len();
        }
        let (start_blk, start_line) = (at.block, at.line);
        let mut prev_style_id = at.style_above.take();
        // Whether the paragraph before ended with a break.
        let mut broken = at.broken;
        let mut prev_space_after = at.space_after;
        let mut resumed_offset = at.offset;
        let mut count = at.count;

        // Pending footnote continuation queue `(footnote_id, remaining_lines)` for multi-page footnotes (`TC-LAY-012`)
        let mut pending_footnotes: VecDeque<PendingNote> = VecDeque::new();

        let mut sec_idx = start_sec;
        let mut blk_idx = start_blk;
        let mut line_idx = start_line;
        let mut first_section_entered = !made.is_empty();
        // The page being filled. The next section may go on in it.
        let mut open: Option<OpenPage> = None;
        // The paragraph being placed, if objects make its lines shorter
        let mut narrowed: Option<Arc<LaidOutParagraph>> = None;

        'sections: while sec_idx < doc.sections.len() {
            let sec_props = &doc.sections[sec_idx].props;
            let flow = vertical::flow(sec_props);
            let sheet = Sheet::of(sec_props);
            let blocks = &section_blocks[sec_idx].blocks[..];

            // A continuous section goes on where the one before ended (`TC-LAY-013`).
            let mut joins = blk_idx == 0
                && line_idx == 0
                && sec_props.break_type == SectionBreakType::Continuous
                && open.as_ref().is_some_and(|page| {
                    page.width == sec_props.page_width
                        && page.height == sec_props.page_height
                        && page.sheet == sheet
                });
            if !joins {
                if let Some(page) = open.take() {
                    close_page(
                        page,
                        (sec_idx, blk_idx),
                        owners.as_ref(),
                        doc,
                        &mut count,
                        &mut made,
                        &mut marks,
                    );
                }
                // Not when going on in the middle of a section, from a checkpoint.
                if first_section_entered && blk_idx == 0 && line_idx == 0 {
                    prev_style_id = None;
                    prev_space_after = Twip::ZERO;
                }
            }

            // Handle OddPage / EvenPage blank filler pages (`TC-LAY-014`)
            if first_section_entered && blk_idx == 0 && line_idx == 0 {
                let next_page_num = next_number(&made, sec_props);
                let need_blank = match sec_props.break_type {
                    SectionBreakType::OddPage => next_page_num.is_multiple_of(2),
                    SectionBreakType::EvenPage => !next_page_num.is_multiple_of(2),
                    SectionBreakType::NextPage | SectionBreakType::Continuous => false,
                };
                if need_blank {
                    let p_idx = made.len();
                    let body_rect = RectTwip::new(
                        sec_props.margin_left + sec_props.gutter,
                        sec_props.margin_top,
                        sec_props.content_width().max(Twip(20)),
                        sec_props.content_height().max(Twip(20)),
                    );
                    let dl = build_page_display_list(
                        doc,
                        sec_props,
                        &self.fonts,
                        p_idx,
                        sec_props.page_width,
                        sec_props.page_height,
                        body_rect,
                        &[],
                        &[],
                        &[Vec::new(), Vec::new()],
                        &[],
                        &[],
                        &[],
                        &[],
                        None,
                        false,
                        &[],
                        true,
                        None,
                    );
                    let page = LayoutPage {
                        page_index: p_idx,
                        section_idx: sec_idx,
                        page_number: made.last().map_or(1, |p| p.number() + 1),
                        width: sec_props.page_width,
                        height: sec_props.page_height,
                        body_rect,
                        header_rect: None,
                        footer_rect: None,
                        footnote_rect: None,
                        has_footnote_continuation: false,
                        lines: Vec::new(),
                        table_lines: Vec::new(),
                        note_lines: Vec::new(),
                        header_lines: Vec::new(),
                        footer_lines: Vec::new(),
                        tables: Vec::new(),
                        floats: Vec::new(),
                        texts: Vec::new(),
                        turned: Vec::new(),
                        vertical: false,
                        display_list: dl,
                    };
                    made.push(Made::Blank(Box::new(page)));
                    marks.push(Mark {
                        start: Start::default(),
                        whole: false,
                        reads_to: (sec_idx, 0),
                    });
                }
            }
            first_section_entered = true;

            if blocks.is_empty() {
                sec_idx += 1;
                blk_idx = 0;
                line_idx = 0;
                continue;
            }

            let mut sec_page_offset = std::mem::take(&mut resumed_offset);
            let cols = usize::from(sec_props.columns.max(1));
            let text_x = flow.margin_left + flow.gutter;
            let section_x = sheet.as_ref().map_or(text_x, |s| {
                let size = (sec_props.page_width, sec_props.page_height);
                s.off_page(RectTwip::new(Twip::ZERO, Twip::ZERO, size.0, size.1))
                    .x
                    + text_x
            });
            let col_step = column_width(&flow) + sec_props.column_spacing;
            let next_continues = doc
                .sections
                .get(sec_idx + 1)
                .is_some_and(|s| s.props.break_type == SectionBreakType::Continuous);
            let balances = cols > 1
                && (sec_props.break_type == SectionBreakType::Continuous || next_continues);

            while blk_idx < blocks.len() || !pending_footnotes.is_empty() {
                fuel_used += 1;
                if fuel_used > fuel_limit {
                    return Err(LayoutError::FuelExhausted { fuel: fuel_used });
                }

                let joined = joins;
                joins = false;
                if !joined {
                    if let Some(page) = open.take() {
                        close_page(
                            page,
                            (sec_idx, blk_idx),
                            owners.as_ref(),
                            doc,
                            &mut count,
                            &mut made,
                            &mut marks,
                        );
                    }
                    let page_index = made.len();
                    let start = Start {
                        section: sec_idx,
                        block: blk_idx,
                        line: line_idx,
                        style_above: prev_style_id.clone(),
                        space_after: prev_space_after,
                        broken,
                        offset: sec_page_offset,
                        number_before: made.last().map(Made::number),
                        count,
                    };
                    let whole = pending_footnotes.is_empty()
                        && narrowed.as_ref().is_none_or(|p| match blocks.get(blk_idx) {
                            Some(LaidOutBlock::Paragraph(usual)) => {
                                line_idx == 0 || Arc::ptr_eq(p, usual)
                            }
                            _ => true,
                        });
                    if whole && let Some(old) = as_before(&start, page_index) {
                        let rest = old.pages[page_index..].iter();
                        made.extend(rest.map(|page| Made::Before(Arc::clone(page))));
                        for mark in &old.marks[page_index..] {
                            let mut mark = mark.clone();
                            let moved = |section: usize, block: &mut usize| {
                                if let (Some(new), Some(old)) =
                                    (section_blocks.get(section), old.flows.get(section))
                                {
                                    *block = (*block + new.blocks.len())
                                        .saturating_sub(old.blocks.len());
                                }
                            };
                            moved(mark.start.section, &mut mark.start.block);
                            moved(mark.reads_to.0, &mut mark.reads_to.1);
                            marks.push(mark);
                        }
                        break 'sections;
                    }
                    let page_number = if sec_page_offset == 0 {
                        next_number(&made, sec_props)
                    } else {
                        made.last().map_or(1, |p| p.number() + 1)
                    };
                    let field_ctx = FieldEvalContext {
                        page_number,
                        total_pages,
                        format: sec_props.page_number_format,
                    };

                    // 1. Lay out Dynamic Header & Footer for this page BEFORE body pagination (`TC-LAY-010`)
                    let fields = PageFields {
                        ctx: field_ctx,
                        texts: self.margins.get(page_index),
                    };
                    let first = sec_page_offset == 0;
                    let header = page_header(doc, &self.fonts, sec_props, first, fields);
                    let footer = page_footer(doc, &self.fonts, sec_props, first, fields);
                    let eff_body_top = header.edge;
                    let eff_body_bottom = footer.edge;

                    let body_rect = RectTwip::new(
                        sec_props.margin_left + sec_props.gutter,
                        eff_body_top,
                        sec_props.content_width().max(Twip(20)),
                        (eff_body_bottom - eff_body_top).max(Twip(240)),
                    );
                    let body_rect = sheet.as_ref().map_or(body_rect, |s| s.off_page(body_rect));

                    open = Some(OpenPage {
                        page_index,
                        section_idx: sec_idx,
                        page_number,
                        width: sec_props.page_width,
                        height: sec_props.page_height,
                        body_rect,
                        header_lines: header.lines,
                        header_rect: header.rect,
                        footer_lines: footer.lines,
                        footer_rect: footer.rect,
                        margin_tables: [header.tables, footer.tables],
                        start,
                        whole,
                        bottom: body_rect.y,
                        field_ctx,
                        sheet: sheet.clone(),
                        ..OpenPage::default()
                    });
                }
                sec_page_offset += 1;
                let Some(page) = open.as_mut() else {
                    break;
                };
                let page_index = page.page_index;
                let field_ctx = page.field_ctx;
                let body_rect = page.body_rect;

                // Drain continuation footnotes carried over from the previous page (`TC-LAY-012`)
                let max_fn_budget = Twip((body_rect.height.0 * 75) / 100).max(Twip(360));
                if !joined && !pending_footnotes.is_empty() {
                    page.is_fn_continuation = true;
                    drain_footnotes_into_page(
                        &mut pending_footnotes,
                        &mut page.footnote_lines,
                        &mut page.footnote_reserved,
                        body_rect.x,
                        max_fn_budget,
                    );
                }

                // Above it, the page is empty.
                let full_height = page.bottom == body_rect.y;
                if cols > 1 && !full_height {
                    // All columns start below the space after the text above.
                    page.bottom += std::mem::take(&mut prev_space_after);
                }
                let region_top = page.bottom;
                let mut looked_at = (0, 0);
                let balanced = balances
                    .then(|| {
                        let free = body_rect.bottom() - page.footnote_reserved - region_top;
                        let lead = match blocks.get(blk_idx) {
                            _ if full_height || line_idx > 0 => Twip::ZERO,
                            Some(LaidOutBlock::Paragraph(p)) => {
                                prev_space_after.max(p.resolved_ppr.space_before)
                            }
                            _ => prev_space_after,
                        };
                        let (height, last) =
                            balanced_height(blocks, blk_idx, line_idx, cols, free, lead);
                        looked_at = (sec_idx, last);
                        height
                    })
                    .flatten();
                page.reads_to = page.reads_to.max(looked_at);
                let mut region_bottom = region_top;
                let mut used_cols = 0;

                for col in 0..cols {
                    let nth = if flow.right_to_left {
                        cols - 1 - col
                    } else {
                        col
                    };
                    let col_x = section_x + Twip(col_step.0 * nth as i32);
                    let mut cursor_y = region_top;
                    // Whether going on elsewhere gives more room than there is here.
                    let mut page_has_content = !full_height;
                    let mut leave_page = false;
                    if col > 0 {
                        prev_space_after = Twip::ZERO;
                    }
                    used_cols = col + 1;

                    while blk_idx < blocks.len() {
                        fuel_used += 1;
                        if fuel_used > fuel_limit {
                            return Err(LayoutError::FuelExhausted { fuel: fuel_used });
                        }

                        let page_max_y = (body_rect.bottom() - page.footnote_reserved)
                            .max(body_rect.y + Twip(240));
                        let max_y = match balanced {
                            Some(height) if col + 1 < cols => page_max_y.min(region_top + height),
                            _ => page_max_y,
                        };

                        match &blocks[blk_idx] {
                            LaidOutBlock::Table(laid_tbl) => {
                                // Cross-page Table Pagination (`TC-TBL-003`, `TC-TBL-004`)
                                let header_rows: Vec<usize> = laid_tbl
                                    .rows
                                    .iter()
                                    .enumerate()
                                    .take_while(|(_, r)| r.is_header)
                                    .map(|(i, _)| i)
                                    .collect();
                                let start_row = line_idx;
                                let is_continuation = start_row > 0;
                                let mut slice_rows: Vec<usize> = Vec::new();
                                let mut slice_h = Twip::ZERO;
                                let mut repeated_headers = 0_usize;

                                if !is_continuation && page_has_content {
                                    cursor_y += prev_space_after;
                                }

                                if is_continuation && !header_rows.is_empty() {
                                    let hdr_h: Twip = header_rows
                                        .iter()
                                        .map(|&ri| laid_tbl.rows[ri].height)
                                        .fold(Twip::ZERO, |a, b| a + b);
                                    // Guard against giant repeating header leaving zero room (`TC-LAY-015`)
                                    if hdr_h < (page_max_y - body_rect.y) {
                                        slice_rows.extend_from_slice(&header_rows);
                                        slice_h += hdr_h;
                                        repeated_headers = header_rows.len();
                                    }
                                }

                                let mut r = start_row;
                                while r < laid_tbl.rows.len() {
                                    let row_h = laid_tbl.rows[r].height;
                                    if cursor_y + slice_h + row_h <= max_y {
                                        slice_rows.push(r);
                                        slice_h += row_h;
                                        r += 1;
                                    } else {
                                        break;
                                    }
                                }

                                if r == start_row {
                                    if page_has_content {
                                        break; // Move table / row cleanly to next page
                                    }
                                    // Forward progress (`INV-13`): empty page MUST commit >= 1 row
                                    slice_rows.push(r);
                                    slice_h += laid_tbl.rows[r].height;
                                    r += 1;
                                }

                                let slice_row_heights: Vec<Twip> = slice_rows
                                    .iter()
                                    .map(|&ri| laid_tbl.rows[ri].height)
                                    .collect();
                                page.tables.push((
                                    PlacedTableSlice {
                                        table_id: laid_tbl.table_id,
                                        x: col_x + laid_tbl.indent,
                                        y: cursor_y,
                                        width: laid_tbl.total_width,
                                        height: slice_h,
                                        row_indices: slice_rows,
                                        col_widths: laid_tbl.col_widths.clone(),
                                        row_heights: slice_row_heights,
                                        repeated_header_rows: repeated_headers,
                                        is_continuation,
                                        cells: Vec::new(),
                                        bare: Vec::new(),
                                    },
                                    Arc::clone(laid_tbl),
                                ));
                                cursor_y += slice_h;
                                page_has_content = true;

                                if r >= laid_tbl.rows.len() {
                                    blk_idx += 1;
                                    line_idx = 0;
                                    prev_style_id = None;
                                    prev_space_after = Twip::ZERO;
                                } else {
                                    line_idx = r;
                                    break; // Continue remaining table rows on next page
                                }
                            }
                            LaidOutBlock::Paragraph(usual) => {
                                // A paragraph that goes on keeps the lines it began with.
                                let begun = narrowed
                                    .take()
                                    .filter(|p| line_idx > 0 && p.para_id == usual.para_id);
                                let mut para = begun.unwrap_or_else(|| Arc::clone(usual));
                                let ppr = &usual.resolved_ppr;

                                if let Some(cap) = ppr.drop_cap
                                    && line_idx == 0
                                    && matches!(
                                        blocks.get(blk_idx + 1),
                                        Some(LaidOutBlock::Paragraph(_))
                                    )
                                {
                                    let high = usual
                                        .lines
                                        .iter()
                                        .fold(Twip::ZERO, |sum, l| sum + l.height);
                                    let above = if page_has_content {
                                        prev_space_after.max(ppr.space_before)
                                    } else if blk_idx == 0 || broken || ppr.page_break_before {
                                        ppr.space_before
                                    } else {
                                        Twip::ZERO
                                    };
                                    let top = cursor_y + above;
                                    if page_has_content && top + high > max_y {
                                        break;
                                    }
                                    place_drop_cap(page, usual, cap, (col_x, top), high);
                                    blk_idx += 1;
                                    continue;
                                }

                                let begins = page_has_content || col > 0;
                                if line_idx == 0 && ppr.page_break_before && begins {
                                    leave_page = true;
                                    break;
                                }

                                // At the top of a page only a paragraph after a break has it.
                                let at_top =
                                    !page_has_content || (col > 0 && cursor_y == region_top);
                                let after_break = blk_idx == 0 || broken || ppr.page_break_before;
                                let space_before = if line_idx > 0
                                    || (at_top && !after_break)
                                    || (ppr.contextual_spacing
                                        && prev_style_id.as_deref() == Some(ppr.style_id.as_str()))
                                {
                                    Twip::ZERO
                                } else {
                                    let above = if at_top { Twip::ZERO } else { prev_space_after };
                                    above.max(ppr.space_before)
                                };

                                let place = AnchorPlace {
                                    page: (page.width, page.height),
                                    margin: (section_x, body_rect.y),
                                    room: (body_rect.width, body_rect.height),
                                    left: col_x,
                                    top: cursor_y + space_before,
                                    sheet: sheet.as_ref(),
                                };
                                let anchored = if line_idx == 0 {
                                    anchored_objects(
                                        &anchors,
                                        doc,
                                        &self.fonts,
                                        para.para_id,
                                        place,
                                        field_ctx,
                                    )
                                } else {
                                    Vec::new()
                                };
                                if line_idx == 0 {
                                    let own = anchored.iter().filter_map(|(_, _, zone)| *zone);
                                    let own: Vec<ExclusionZone> = own.collect();
                                    let around = page.zones.iter().chain(&own);
                                    let near: Vec<ExclusionZone> = around
                                        .filter(|z| {
                                            z.rect.bottom() > place.top
                                                && z.rect.x < col_x + usual.available_width
                                                && z.rect.right() > col_x
                                        })
                                        .map(|z| ExclusionZone {
                                            rect: z.rect.translate(-col_x, -place.top),
                                            ..*z
                                        })
                                        .collect();
                                    if !near.is_empty()
                                        && let Some(p) = doc.paragraph(para.para_id)
                                    {
                                        para = Arc::new(ParagraphLayouter::layout_paragraph_full(
                                            doc,
                                            p,
                                            &self.fonts,
                                            usual.available_width,
                                            doc.settings.default_tab_stop,
                                            markers.get(&para.para_id).cloned(),
                                            &near,
                                            Twip::ZERO,
                                            FieldEvalContext::default(),
                                        ));
                                        para = on_grid(doc, para, sec_props.grid);
                                    }
                                }

                                let total_lines = para.lines.len();
                                let rem_lines = total_lines.saturating_sub(line_idx);
                                if rem_lines == 0 {
                                    blk_idx += 1;
                                    line_idx = 0;
                                    continue;
                                }

                                let para_rem_height: Twip = para.lines[line_idx..]
                                    .iter()
                                    .map(|l| l.height)
                                    .fold(Twip::ZERO, |a, b| a + b);

                                if line_idx == 0 && page_has_content && ppr.keep_next {
                                    let (chain_h, last) = measure_keep_next_chain(
                                        blocks,
                                        blk_idx,
                                        space_before,
                                        page_max_y - body_rect.y,
                                    );
                                    page.reads_to = page.reads_to.max((sec_idx, last));
                                    if cursor_y + chain_h > max_y
                                        && chain_h <= (page_max_y - body_rect.y)
                                    {
                                        break;
                                    }
                                }

                                if line_idx == 0
                                    && page_has_content
                                    && ppr.keep_lines
                                    && cursor_y + space_before + para_rem_height > max_y
                                    && para_rem_height <= (page_max_y - body_rect.y)
                                {
                                    break;
                                }

                                let mut fit_count = 0_usize;
                                let mut acc_h = space_before;
                                for l in &para.lines[line_idx..] {
                                    // Check Footnote Oscillation Trap (`TC-LAY-011`) BEFORE placing line!
                                    let mut needed_fn_h = Twip::ZERO;
                                    for &fn_id in &l.footnote_refs {
                                        if let Some(fn_lines) = self.kept.footnote(
                                            doc,
                                            &self.fonts,
                                            fn_id,
                                            body_rect.width,
                                        ) {
                                            let sep = if page.footnote_reserved == Twip::ZERO {
                                                Twip(180)
                                            } else {
                                                Twip::ZERO
                                            };
                                            // Require at least separator + first 1 line of footnote on same page
                                            needed_fn_h += sep
                                                + fn_lines
                                                    .first()
                                                    .map_or(Twip(220), |fl| fl.height);
                                        }
                                    }
                                    let eff_max_y = (max_y - needed_fn_h).max(body_rect.y);
                                    if cursor_y + acc_h + l.height <= eff_max_y {
                                        acc_h += l.height;
                                        fit_count += 1;
                                        if l.ended_with_page_break {
                                            break;
                                        }
                                    } else {
                                        break;
                                    }
                                }

                                let would_split = fit_count > 0
                                    && fit_count < rem_lines
                                    && !para.lines[line_idx + fit_count - 1].ended_with_page_break;

                                if would_split && ppr.widow_control && line_idx == 0 {
                                    let left_over = rem_lines - fit_count;
                                    if rem_lines <= 3 || fit_count == 1 {
                                        if page_has_content {
                                            break;
                                        }
                                    } else if left_over == 1 {
                                        fit_count -= 1;
                                    }
                                }

                                if fit_count == 0 {
                                    if page_has_content {
                                        break;
                                    }
                                    fit_count = 1;
                                }

                                // Objects are on the page their paragraph starts on (`TC-OBJ-003`)
                                for (fl, rect, zone) in anchored {
                                    let placed = PlacedFloat {
                                        float_id: fl.id,
                                        page_index,
                                        rect,
                                        wrap_mode: fl.wrap_mode,
                                    };
                                    page.zones.extend(zone);
                                    let object =
                                        place_object(doc, &self.fonts, fl, placed, field_ctx);
                                    page.objects.push(object);
                                }

                                cursor_y += space_before;
                                let mut hit_explicit_page_break = false;
                                for _ in 0..fit_count {
                                    let l = Arc::clone(&para.lines[line_idx]);
                                    for tab in &ppr.tabs {
                                        if tab.alignment == TabAlignment::Bar {
                                            page.bar_tabs.push((
                                                col_x + tab.position,
                                                cursor_y,
                                                l.height,
                                            ));
                                        }
                                    }
                                    // Enqueue any footnotes referenced on this line (`TC-LAY-011`, `TC-LAY-012`)
                                    for &fn_id in &l.footnote_refs {
                                        if let Some(fn_lines) = self.kept.footnote(
                                            doc,
                                            &self.fonts,
                                            fn_id,
                                            body_rect.width,
                                        ) {
                                            pending_footnotes.push_back((
                                                fn_id,
                                                fn_lines.to_vec(),
                                                false,
                                            ));
                                            let used = (cursor_y + l.height).max(region_bottom);
                                            let room = (body_rect.bottom() - used).max(Twip(220));
                                            let fn_cap = room.max(page.footnote_reserved);
                                            drain_footnotes_into_page(
                                                &mut pending_footnotes,
                                                &mut page.footnote_lines,
                                                &mut page.footnote_reserved,
                                                body_rect.x,
                                                fn_cap,
                                            );
                                        }
                                    }
                                    let lh = l.height;
                                    let is_pb = l.ended_with_page_break;
                                    leave_page = is_pb && !l.ended_with_column_break;
                                    page.lines.push(PlacedLine {
                                        x: col_x,
                                        y: cursor_y,
                                        line: l,
                                    });
                                    cursor_y += lh;
                                    line_idx += 1;
                                    page_has_content = true;
                                    if is_pb {
                                        hit_explicit_page_break = true;
                                        break;
                                    }
                                }

                                if line_idx < total_lines {
                                    narrowed = Some(Arc::clone(&para));
                                }
                                broken = false;
                                if line_idx >= total_lines {
                                    broken = hit_explicit_page_break;
                                    prev_style_id = Some(ppr.style_id.clone());
                                    prev_space_after = ppr.space_after;
                                    blk_idx += 1;
                                    line_idx = 0;
                                }

                                if hit_explicit_page_break {
                                    break;
                                }
                            }
                        }
                    }

                    region_bottom = region_bottom.max(cursor_y);
                    if blk_idx >= blocks.len() || leave_page {
                        break;
                    }
                }

                if sec_props.column_separator {
                    // Vertical rules between the columns in use (`TC-LAY-013`)
                    let half_gap = Twip(sec_props.column_spacing.0 / 2);
                    for col in 1..used_cols {
                        let nth = if flow.right_to_left { cols - col } else { col };
                        let x = section_x + Twip(col_step.0 * nth as i32) - half_gap;
                        page.separators.push((x, region_top, region_bottom));
                    }
                }
                page.bottom = region_bottom;
                page.ends_section = blk_idx >= blocks.len();
            }

            sec_idx += 1;
            blk_idx = 0;
            line_idx = 0;
        }
        if let Some(page) = open.take() {
            close_page(
                page,
                (sec_idx, 0),
                owners.as_ref(),
                doc,
                &mut count,
                &mut made,
                &mut marks,
            );
        }
        let endnotes: BTreeSet<NodeId> = first_endnotes.into_iter().collect();
        let mut pages = finish_pages(made, doc, &anchors, &self.fonts, &endnotes);
        if pages.is_empty() {
            let sp = &doc.sections[0].props;
            let body_rect = RectTwip::new(
                sp.margin_left + sp.gutter,
                sp.margin_top,
                sp.content_width().max(Twip(20)),
                sp.content_height().max(Twip(20)),
            );
            let dl = build_page_display_list(
                doc,
                sp,
                &self.fonts,
                0,
                sp.page_width,
                sp.page_height,
                body_rect,
                &[],
                &[],
                &[Vec::new(), Vec::new()],
                &[],
                &[],
                &[],
                &[],
                None,
                false,
                &[],
                true,
                None,
            );
            pages.push(Arc::new(LayoutPage {
                page_index: 0,
                section_idx: 0,
                page_number: 1,
                width: sp.page_width,
                height: sp.page_height,
                body_rect,
                header_rect: None,
                footer_rect: None,
                footnote_rect: None,
                has_footnote_continuation: false,
                lines: Vec::new(),
                table_lines: Vec::new(),
                note_lines: Vec::new(),
                header_lines: Vec::new(),
                footer_lines: Vec::new(),
                tables: Vec::new(),
                floats: Vec::new(),
                texts: Vec::new(),
                turned: Vec::new(),
                vertical: false,
                display_list: dl,
            }));
            marks.push(Mark {
                start: Start::default(),
                whole: false,
                reads_to: (doc.sections.len(), 0),
            });
        }

        self.kept.last = Some(Last {
            around,
            flows: section_blocks,
            pages: pages.clone(),
            marks,
            margins: self.margins.clone(),
            total,
        });
        Ok(LayoutSnapshot {
            revision: doc.revision,
            pages,
            fuel_used,
        })
    }
}

/// A page while it is being filled.
#[derive(Default)]
struct OpenPage {
    page_index: usize,
    section_idx: usize,
    page_number: u32,
    width: Twip,
    height: Twip,
    body_rect: RectTwip,
    header_lines: Vec<PlacedLine>,
    header_rect: Option<RectTwip>,
    footer_lines: Vec<PlacedLine>,
    footer_rect: Option<RectTwip>,
    /// Tables in the header and in the footer.
    margin_tables: [Vec<PlacedTable>; 2],
    start: Start,
    /// Whether `start` tells everything that the page depends on.
    whole: bool,
    /// The last block that was looked at.
    reads_to: (usize, usize),
    /// Numbers of lines of the text, by their place in `lines`.
    numbers: Vec<(usize, u32)>,
    lines: Vec<PlacedLine>,
    tables: Vec<PlacedTable>,
    objects: Vec<ObjectOnPage>,
    /// Where objects keep text away.
    zones: Vec<ExclusionZone>,
    field_ctx: FieldEvalContext,
    bar_tabs: Vec<(Twip, Twip, Twip)>,
    footnote_lines: Vec<PlacedLine>,
    footnote_reserved: Twip,
    is_fn_continuation: bool,
    /// Lines between columns: x, top and bottom.
    separators: Vec<(Twip, Twip, Twip)>,
    /// Where the contents end so far.
    bottom: Twip,
    /// The last page of its section.
    ends_section: bool,
    /// How the text lies if it is vertical. Its places are those before it is turned.
    sheet: Option<Sheet>,
}

impl OpenPage {
    fn table_lines(tables: &[PlacedTable]) -> (Vec<PlacedLine>, Vec<PlacedText>) {
        let mut lines = Vec::new();
        let mut turned = Vec::new();
        for (slice, laid) in tables {
            let rows = &slice.row_indices;
            TableLayouter::collect_rows_placed_lines(
                laid,
                rows,
                slice.x,
                slice.y,
                &mut lines,
                &mut turned,
            );
        }
        let placed = lines.into_iter();
        let placed = placed.map(|(x, y, line)| PlacedLine { x, y, line });
        (placed.collect(), turned)
    }

    /// Adds the objects anchored in the header, the footer, tables and notes, and brings all
    /// objects into the order they are drawn in.
    fn place_other_objects(&mut self, anchors: &Anchors<'_>, doc: &Document, fonts: &FontDatabase) {
        if doc.floats.is_empty() {
            return;
        }
        let margins = self.header_lines.iter().chain(&self.footer_lines);
        let cells = self.margin_tables.iter();
        let cells = cells.flat_map(|tables| Self::table_lines(tables).0);
        let margins = margins.cloned().chain(cells).map(|l| (true, l));
        let inside = Self::table_lines(&self.tables)
            .0
            .into_iter()
            .chain(self.footnote_lines.clone());
        let lines: Vec<_> = margins.chain(inside.map(|l| (false, l))).collect();
        for (in_margin, line) in lines.iter().filter(|(_, l)| l.line.line_index == 0) {
            let place = AnchorPlace {
                page: (self.width, self.height),
                margin: (self.body_rect.x, self.body_rect.y),
                room: (self.body_rect.width, self.body_rect.height),
                left: line.x,
                top: line.y,
                sheet: self.sheet.as_ref().filter(|_| !in_margin),
            };
            let para = line.line.para_id;
            for (fl, rect, _) in anchored_objects(anchors, doc, fonts, para, place, self.field_ctx)
            {
                let placed = PlacedFloat {
                    float_id: fl.id,
                    page_index: self.page_index,
                    rect,
                    wrap_mode: fl.wrap_mode,
                };
                let mut object = place_object(doc, fonts, fl, placed, self.field_ctx);
                object.in_margin = *in_margin;
                self.objects.push(object);
            }
        }
        let layer = |o: &ObjectOnPage| {
            let z = doc.floats.get(&o.placed.float_id).map_or(0, |f| f.z);
            let in_front = o.placed.wrap_mode != WrapMode::BehindText;
            (in_front, z, o.placed.float_id)
        };
        self.objects.sort_by_key(layer);
    }

    /// Moves the text down on pages that are not aligned at the top.
    fn align_vertically(&mut self, doc: &Document, fonts: &FontDatabase) {
        use kata_model::PageVerticalAlign as A;
        let align = doc.sections[self.section_idx].props.vertical_align;
        let free = self.body_rect.bottom() - self.footnote_reserved - self.bottom;
        if align == A::Top || free <= Twip::ZERO {
            return;
        }
        // Tops of paragraphs and tables. The room between them grows when they fill the page.
        let mut starts: Vec<Twip> = self
            .lines
            .iter()
            .filter(|l| l.line.line_index == 0)
            .map(|l| l.y)
            .chain(self.tables.iter().map(|(slice, _)| slice.y))
            .filter(|y| *y > self.body_rect.y)
            .collect();
        starts.sort_unstable();
        starts.dedup();
        let count = starts.len() as i32;
        let shift = |y: Twip| match align {
            A::Top => Twip::ZERO,
            A::Center => Twip(free.0 / 2),
            A::Bottom => free,
            A::Justified if self.ends_section || count == 0 => Twip::ZERO,
            A::Justified => {
                let before = starts.partition_point(|s| *s <= y) as i32;
                Twip((i64::from(free.0) * i64::from(before) / i64::from(count)) as i32)
            }
        };
        for line in &mut self.lines {
            line.y += shift(line.y);
        }
        for (slice, _) in &mut self.tables {
            slice.y += shift(slice.y);
        }
        for (_, y, _) in &mut self.bar_tabs {
            *y += shift(*y);
        }
        for (_, top, bottom) in &mut self.separators {
            (*top, *bottom) = (*top + shift(*top), *bottom + shift(*top));
        }
        for object in &mut self.objects {
            let float = doc.floats.get(&object.placed.float_id);
            let float = float.filter(|_| self.sheet.is_none());
            let follows =
                |f: &&kata_model::FloatingObject| f.rel_v == kata_model::AnchorRelV::Paragraph;
            if let Some(float) = float.filter(follows) {
                let mut placed = object.placed.clone();
                placed.rect.y += shift(placed.rect.y);
                *object = place_object(doc, fonts, float, placed, self.field_ctx);
            }
        }
    }

    fn finish(
        mut self,
        doc: &Document,
        anchors: &Anchors<'_>,
        fonts: &FontDatabase,
        endnotes: &BTreeSet<NodeId>,
    ) -> LayoutPage {
        self.align_vertically(doc, fonts);
        let first = self.start.block == 0 && self.start.line == 0;
        let body_rect = self.body_rect;
        // Position footnote lines cleanly at the bottom of `body_rect`
        let footnote_rect = if self.footnote_lines.is_empty() {
            None
        } else {
            let lowest = (body_rect.bottom() - self.footnote_reserved).max(body_rect.y);
            let numbering = doc.note_numbering(self.section_idx, false);
            let fn_top = match numbering.place {
                NotePlace::Usual => lowest,
                NotePlace::Closer => lowest.min(self.bottom + Twip(120)),
            };
            let mut fy = fn_top + Twip(140); // space for separator line
            for fl in &mut self.footnote_lines {
                fl.y = fy;
                fy += fl.line.height;
            }
            Some(RectTwip::new(
                body_rect.x,
                fn_top,
                body_rect.width,
                self.footnote_reserved,
            ))
        };
        self.place_other_objects(anchors, doc, fonts);
        let mut display_list = build_page_display_list(
            doc,
            &doc.sections[self.section_idx].props,
            fonts,
            self.page_index,
            self.width,
            self.height,
            body_rect,
            &self.header_lines,
            &self.footer_lines,
            &self.margin_tables,
            &self.lines,
            &self.tables,
            &self.objects,
            &self.footnote_lines,
            footnote_rect,
            self.is_fn_continuation,
            &self.bar_tabs,
            first,
            self.sheet.as_ref(),
        );
        let drawn = display_list.commands.len();
        for (x, y0, y1) in std::mem::take(&mut self.separators) {
            display_list.commands.push(DrawCommand::StrokeLine {
                x0: x,
                y0,
                x1: x,
                y1,
                width: Twip(10),
                dashed: false,
                dotted: false,
                color: Color::rgb(0x88, 0x88, 0x88),
            });
        }
        draw_endnote_rule(&self.lines, body_rect, endnotes, &mut display_list.commands);
        if !self.numbers.is_empty() {
            draw_line_numbers(
                doc,
                fonts,
                &self.lines,
                &self.numbers,
                &mut display_list.commands,
            );
        }
        let section = &doc.sections[self.section_idx].props;
        vertical::turn_asian(section, &mut display_list.commands, drawn);
        if let Some(sheet) = &self.sheet {
            sheet.turn_drawing(&mut display_list.commands, drawn);
        }
        let (mut table_lines, mut turned) = Self::table_lines(&self.tables);
        if let Some(sheet) = &self.sheet {
            let inner = turned.into_iter().map(|t| sheet.turn_inner(t));
            turned = inner.collect();
        }
        let margins = [&mut self.header_lines, &mut self.footer_lines];
        for (lines, tables) in margins.into_iter().zip(&self.margin_tables) {
            let (inside, turned_inside) = Self::table_lines(tables);
            lines.extend(inside);
            turned.extend(turned_inside);
        }
        for (slice, laid) in &mut self.tables {
            slice.cells = laid.placed_cells(&slice.row_indices, slice.x, slice.y);
            let edges = laid.edges(&slice.row_indices, slice.x, slice.y, &doc.theme);
            let hidden = |b: &kata_model::BorderSpec| b.style == kata_model::BorderStyle::None;
            slice.bare = edges;
            slice.bare.retain(|e| e.border.as_ref().is_none_or(hidden));
        }
        let vertical = self.sheet.is_some();
        let (mut body_rect, mut footnote_rect) = (body_rect, footnote_rect);
        let mut tables: Vec<_> = self.tables.into_iter().map(|(s, _)| s).collect();
        if let Some(sheet) = &self.sheet {
            let mut lines = std::mem::take(&mut self.lines);
            lines.append(&mut table_lines);
            lines.append(&mut self.footnote_lines);
            turned.push(sheet.text(lines));
            body_rect = sheet.to_page(body_rect);
            footnote_rect = footnote_rect.map(|r| sheet.to_page(r));
            tables = tables.into_iter().map(|t| sheet.turn_table(t)).collect();
        }
        LayoutPage {
            page_index: self.page_index,
            section_idx: self.section_idx,
            page_number: self.page_number,
            width: self.width,
            height: self.height,
            body_rect,
            header_rect: self.header_rect,
            footer_rect: self.footer_rect,
            footnote_rect,
            has_footnote_continuation: self.is_fn_continuation,
            lines: self.lines,
            table_lines,
            note_lines: self.footnote_lines,
            header_lines: self.header_lines,
            footer_lines: self.footer_lines,
            tables,
            floats: self.objects.iter().map(|o| o.placed.clone()).collect(),
            texts: self.objects.into_iter().filter_map(|o| o.text).collect(),
            turned,
            vertical,
            display_list,
        }
    }
}

/// A page of the new layout.
enum Made {
    /// One of the last layout
    Before(Arc<LayoutPage>),
    Blank(Box<LayoutPage>),
    New(Box<OpenPage>),
}

impl Made {
    fn number(&self) -> u32 {
        match self {
            Self::Before(page) => page.page_number,
            Self::Blank(page) => page.page_number,
            Self::New(page) => page.page_number,
        }
    }
}

/// Puts a page that is full to the others. `at` is what comes after it.
fn close_page(
    mut page: OpenPage,
    at: (usize, usize),
    owners: Option<&BTreeMap<NodeId, usize>>,
    doc: &Document,
    count: &mut LineCount,
    made: &mut Vec<Made>,
    marks: &mut Vec<Mark>,
) {
    if let Some(owners) = owners {
        page.numbers = count_lines(doc, owners, &page.lines, count);
    }
    marks.push(Mark {
        start: std::mem::take(&mut page.start),
        whole: page.whole,
        reads_to: page.reads_to.max(at),
    });
    let mark = &marks[marks.len() - 1].start;
    page.start = Start {
        block: mark.block,
        line: mark.line,
        ..Start::default()
    };
    made.push(Made::New(Box::new(page)));
}

/// Draws the new pages, on all processors if there are many.
fn finish_pages(
    made: Vec<Made>,
    doc: &Document,
    anchors: &Anchors<'_>,
    fonts: &FontDatabase,
    endnotes: &BTreeSet<NodeId>,
) -> Vec<Arc<LayoutPage>> {
    let finish = |made: Made| match made {
        Made::Before(page) => page,
        Made::Blank(page) => Arc::new(*page),
        Made::New(page) => Arc::new(page.finish(doc, anchors, fonts, endnotes)),
    };
    let new = made.iter().filter(|m| matches!(m, Made::New(_))).count();
    let most = std::thread::available_parallelism().map_or(1, usize::from);
    let workers = most.min(new / 8);
    if workers < 2 {
        return made.into_iter().map(finish).collect();
    }
    let share = made.len().div_ceil(workers);
    let mut rest = made.into_iter();
    let shares: Vec<Vec<Made>> = (0..workers)
        .map(|_| rest.by_ref().take(share).collect())
        .collect();
    std::thread::scope(|scope| {
        let work = |share: Vec<Made>| {
            scope.spawn(move || share.into_iter().map(finish).collect::<Vec<_>>())
        };
        let started: Vec<_> = shares.into_iter().map(work).collect();
        let pages = started.into_iter().map(|t| {
            t.join()
                .unwrap_or_else(|why| std::panic::resume_unwind(why))
        });
        pages.flatten().collect()
    })
}

/// Brings the lines of a paragraph to the lines of the document grid.
pub(crate) fn on_grid(
    doc: &Document,
    laid: Arc<LaidOutParagraph>,
    grid: Option<kata_model::DocGrid>,
) -> Arc<LaidOutParagraph> {
    let Some(pitch) = grid.map(|g| g.line_pitch.0).filter(|p| *p > 0) else {
        return laid;
    };
    let exact = matches!(
        laid.resolved_ppr.line_spacing,
        kata_model::LineSpacing::Exact(_)
    );
    let props = doc.paragraph(laid.para_id).map(|p| &p.props.extras);
    let off = props.and_then(|e| e.get("w:snapToGrid"));
    if exact || off.is_some_and(|v| v.contains("\"0\"") || v.contains("false")) {
        return laid;
    }
    let mut laid = (*laid).clone();
    for line in laid.lines.iter_mut().map(Arc::make_mut) {
        let high = line.height - line.gap_above;
        let more = Twip((high.0 + pitch - 1).div_euclid(pitch) * pitch - high.0);
        line.height += more;
        line.baseline += Twip(more.0 / 2);
    }
    Arc::new(laid)
}

/// Puts a large first letter next to the paragraph after it.
fn place_drop_cap(
    page: &mut OpenPage,
    cap: &LaidOutParagraph,
    setting: kata_model::DropCap,
    (left, top): (Twip, Twip),
    high: Twip,
) {
    let wide = cap.lines.iter().map(|l| l.content_width).max();
    let wide = wide.unwrap_or(Twip::ZERO) + setting.distance;
    let x = if setting.in_margin {
        (left - wide).max(Twip::ZERO)
    } else {
        page.zones.push(ExclusionZone {
            rect: RectTwip::new(left - Twip(20), top, wide + Twip(20), high - Twip(10)),
            top_and_bottom_only: false,
        });
        left
    };
    let mut y = top;
    for line in &cap.lines {
        page.lines.push(PlacedLine {
            x,
            y,
            line: Arc::clone(line),
        });
        y += line.height;
    }
    page.bottom = page.bottom.max(y);
}

fn column_width(section: &kata_model::SectionProps) -> Twip {
    let width = section.content_width().max(Twip(20));
    let cols = i32::from(section.columns.max(1));
    if cols == 1 {
        return width;
    }
    let gaps = section.column_spacing.0.saturating_mul(cols - 1);
    Twip(((width.0 - gaps) / cols).max(120))
}

/// The smallest height at which the rest of a section fits into its columns, if it fits into
/// `available` at all, and the last block that was looked at. `lead` is the space above the first
/// line. Word ends columns at the same height before a continuous section break.
fn balanced_height(
    blocks: &[LaidOutBlock],
    first_block: usize,
    first_line: usize,
    columns: usize,
    available: Twip,
    lead: Twip,
) -> (Option<Twip>, usize) {
    // Height of each line or table row, and the space above it.
    let mut parts: Vec<(Twip, Twip)> = Vec::new();
    let mut space_after = Twip::ZERO;
    let most = i64::from(available.0.max(0)) * columns as i64;
    let mut high = 0;
    for (i, block) in blocks.iter().enumerate().skip(first_block) {
        if high > most {
            return (None, i);
        }
        let skip = if i == first_block { first_line } else { 0 };
        match block {
            LaidOutBlock::Paragraph(p) => {
                let mut above = space_after.max(p.resolved_ppr.space_before);
                for line in p.lines.iter().skip(skip) {
                    if line.ended_with_page_break {
                        return (None, i);
                    }
                    high += i64::from(line.height.0);
                    parts.push((line.height, above));
                    above = Twip::ZERO;
                }
                space_after = p.resolved_ppr.space_after;
            }
            LaidOutBlock::Table(t) => {
                for row in t.rows.iter().skip(skip) {
                    high += i64::from(row.height.0);
                    parts.push((row.height, std::mem::take(&mut space_after)));
                }
            }
        }
    }
    let fits = |height: Twip| {
        let mut column = 1;
        let mut used = lead;
        let mut empty = true;
        for (part, above) in &parts {
            let mut next = if empty { *part } else { *above + *part };
            if !empty && used + next > height {
                column += 1;
                used = Twip::ZERO;
                next = *part;
            }
            used += next;
            empty = false;
            if column > columns || used > height {
                return false;
            }
        }
        true
    };
    let end = blocks.len();
    if !fits(available) {
        return (None, end);
    }
    let (mut low, mut high) = (0, available.0);
    while low < high {
        let middle = low + (high - low) / 2;
        if fits(Twip(middle)) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    (Some(Twip(high)), end)
}

/// The number of the first page of a section that starts after `pages`.
fn next_number(pages: &[Made], section: &kata_model::SectionProps) -> u32 {
    let counted = pages.last().map_or(1, |p| p.number() + 1);
    section.page_number_start.unwrap_or(counted)
}

/// The rule between the text and the endnotes.
fn draw_endnote_rule(
    lines: &[PlacedLine],
    body: RectTwip,
    endnotes: &BTreeSet<NodeId>,
    commands: &mut Vec<DrawCommand>,
) {
    let first = lines
        .iter()
        .filter(|l| l.line.line_index == 0 && endnotes.contains(&l.line.para_id));
    for line in first {
        let (x, y) = (line.x, line.y - Twip(100));
        commands.push(DrawCommand::StrokeLine {
            x0: x,
            y0: y,
            x1: x + Twip(2880).min(body.width),
            y1: y,
            width: Twip(12),
            dashed: false,
            dotted: false,
            color: Color::BLACK,
        });
    }
}

fn draw_watermark(
    mark: &kata_model::Watermark,
    fonts: &FontDatabase,
    (width, height): (Twip, Twip),
    commands: &mut Vec<DrawCommand>,
) {
    let centered = |w: Twip, h: Twip| {
        RectTwip::new(Twip((width.0 - w.0) / 2), Twip((height.0 - h.0) / 2), w, h)
    };
    if let Some(media_id) = &mark.media_id {
        let (w, h) = mark.frame.unwrap_or((Twip(7200), Twip(7200)));
        let mut tint = crate::PictureTint::default();
        if mark.washout {
            (tint.brightness, tint.contrast) = (700, -700);
        }
        commands.push(DrawCommand::DrawImage {
            media_id: media_id.clone(),
            dest: centered(w, h),
            crop: kata_model::ImageCrop::default(),
            transform: kata_model::ObjectTransform::default(),
            tint,
        });
        return;
    }
    if mark.text.is_empty() {
        return;
    }
    let font_id = fonts.resolve_font(&mark.font_family, true, false);
    let size = HalfPt(96);
    let mut x_offset = Twip::ZERO;
    let mut glyphs = Vec::new();
    for (i, ch) in mark.text.char_indices() {
        let (glyph_id, advance) = fonts.measure_char(font_id, size, ch);
        glyphs.push(PositionedGlyph {
            glyph_id,
            x_offset,
            y_offset: Twip::ZERO,
            advance,
            byte_start: i,
            byte_end: i + ch.len_utf8(),
        });
        x_offset += advance;
    }
    let turned = mark.diagonal;
    if turned {
        commands.push(DrawCommand::PushTransform {
            frame: RectTwip::new(Twip::ZERO, Twip::ZERO, width, height),
            transform: kata_model::ObjectTransform::default().with_degrees(-45.0),
        });
    }
    let mut color = mark.color;
    if mark.see_through {
        color.a = 128;
    }
    let mut baseline_y = Twip(height.0 / 2);
    let mut run_color = color;
    if let Some((w, h)) = mark.frame {
        // The letters fill the frame, whatever their own proportions are.
        let frame = centered(w, h);
        let (ascent, _, high) = fonts.line_metrics_twips(font_id, size);
        let emu = |t: Twip| f64::from(t.0) * 635.0;
        let across = f64::from(w.0) / f64::from(x_offset.0.max(1));
        let down = f64::from(h.0) / f64::from(high.0.max(1));
        baseline_y = frame.y + Twip((f64::from(ascent.0) * down) as i32);
        let (left, base) = (emu(frame.x), emu(baseline_y));
        let mut path = Vec::new();
        for glyph in &glyphs {
            let x = emu(glyph.x_offset);
            let steps = fonts.glyph_outline(font_id, glyph.glyph_id, emu(size.to_twip()));
            path.extend(steps.iter().map(|s| {
                crate::objects::to_op(s.map(|a, b| (left + (a + x) * across, base + b * down)))
            }));
        }
        if !path.is_empty() {
            commands.push(DrawCommand::DrawPath {
                path,
                paint: crate::Paint::Solid(color),
                stroke: None,
            });
            run_color.a = 0;
        }
    }
    commands.push(DrawCommand::DrawGlyphRun {
        scale: 100,
        font_id,
        font_size: size,
        origin_x: Twip((width.0 - x_offset.0) / 2),
        baseline_y,
        color: run_color,
        text: mark.text.clone(),
        glyphs,
        shaped: Vec::new(),
    });
    if turned {
        commands.push(DrawCommand::PopTransform);
    }
}

fn draw_page_borders(
    doc: &Document,
    section: &kata_model::SectionProps,
    (width, height): (Twip, Twip),
    commands: &mut Vec<DrawCommand>,
) {
    let sides = &section.page_borders;
    // How far the line is from the edge of the paper.
    let inset = |border: &Option<kata_model::BorderSpec>, margin: Twip| {
        let space = border.as_ref().map_or(24, |b| i32::from(b.space_pt)) * 20;
        if section.border_from_text {
            (margin - Twip(space)).max_zero()
        } else {
            Twip(space)
        }
    };
    let left = inset(&sides.left, section.margin_left + section.gutter);
    let right = width - inset(&sides.right, section.margin_right);
    let top = inset(&sides.top, section.margin_top);
    let bottom = height - inset(&sides.bottom, section.margin_bottom);
    for (side, from, to) in [
        (&sides.top, (left, top), (right, top)),
        (&sides.bottom, (left, bottom), (right, bottom)),
        (&sides.left, (left, top), (left, bottom)),
        (&sides.right, (right, top), (right, bottom)),
    ] {
        if let Some(b) = side {
            emit_border_line(from.0, from.1, to.0, to.1, b, &doc.theme, commands);
        }
    }
}

/// The section of each paragraph of the text itself.
fn owners_of_lines(doc: &Document) -> BTreeMap<NodeId, usize> {
    let sections = doc.sections.iter().enumerate();
    let blocks = sections.flat_map(|(i, s)| s.blocks.iter().map(move |b| (i, b)));
    let paragraphs = blocks.filter_map(|(i, b)| match b {
        Block::Paragraph(id) => Some((*id, i)),
        Block::Table(_) => None,
    });
    paragraphs.collect()
}

/// The numbers next to the lines of a page, in sections that ask for them.
fn count_lines(
    doc: &Document,
    owners: &BTreeMap<NodeId, usize>,
    lines: &[PlacedLine],
    count: &mut LineCount,
) -> Vec<(usize, u32)> {
    let mut out = Vec::new();
    let mut first_on_page = true;
    let mut last = None;
    for (n, placed) in lines.iter().enumerate() {
        let id = placed.line.para_id;
        let Some(&owner) = owners.get(&id) else {
            continue;
        };
        let Some(setting) = doc.sections[owner].props.line_numbers else {
            continue;
        };
        let left_out = match last {
            Some((same, left_out)) if same == id => left_out,
            _ => doc
                .resolve_paragraph_props(id)
                .is_some_and(|p| p.no_line_numbers),
        };
        last = Some((id, left_out));
        if left_out {
            continue;
        }
        let restarts = match setting.restart {
            LineNumberRestart::Page => first_on_page,
            LineNumberRestart::Section => owner != count.section,
            LineNumberRestart::Continuous => false,
        };
        if restarts {
            count.number = 0;
        }
        first_on_page = false;
        count.section = owner;
        count.number += 1;
        if count.number.is_multiple_of(u32::from(setting.every.max(1))) {
            out.push((n, count.number));
        }
    }
    out
}

/// Puts these numbers next to the lines.
fn draw_line_numbers(
    doc: &Document,
    fonts: &FontDatabase,
    lines: &[PlacedLine],
    numbers: &[(usize, u32)],
    commands: &mut Vec<DrawCommand>,
) {
    let props = doc.resolve_run_props(doc.first_paragraph_id(), &kata_model::RunProps::default());
    let Some(props) = props else {
        return;
    };
    let font_id = fonts.resolve_font(&props.font_family, false, false);
    for (n, number) in numbers {
        let placed = &lines[*n];
        let text = number.to_string();
        let mut width = Twip::ZERO;
        let glyphs = text
            .char_indices()
            .map(|(i, c)| {
                let (glyph_id, advance) = fonts.measure_char(font_id, props.size, c);
                let glyph = PositionedGlyph {
                    glyph_id,
                    x_offset: width,
                    y_offset: Twip::ZERO,
                    advance,
                    byte_start: i,
                    byte_end: i + 1,
                };
                width += advance;
                glyph
            })
            .collect();
        commands.push(DrawCommand::DrawGlyphRun {
            scale: 100,
            font_id,
            font_size: props.size,
            origin_x: (placed.x - Twip(360) - width).max(Twip(60)),
            baseline_y: placed.y + placed.line.baseline,
            color: Color::rgb(0x59, 0x59, 0x59),
            text,
            glyphs,
            shaped: Vec::new(),
        });
    }
}

/// Whether some text on the pages says how many pages there are.
fn says_total(doc: &Document, codes: &BTreeSet<String>) -> bool {
    let is_total = |code: &str| FieldCode::parse(code).name == "NUMPAGES";
    if codes.iter().any(|c| is_total(c)) {
        return true;
    }
    let mut ids = Vec::new();
    for shape in doc.floats.values().filter_map(FloatingObject::shape) {
        doc.collect_paragraphs(&shape.blocks, &mut ids);
    }
    let runs = ids
        .iter()
        .filter_map(|id| doc.paragraph(*id))
        .flat_map(|p| &p.runs);
    let mut fields = runs.filter_map(|run| match &run.content {
        InlineKind::Field { code, .. } => Some(code),
        _ => None,
    });
    fields.any(|code| is_total(code))
}

/// Codes of the fields in headers and footers whose result depends on the page.
fn margin_codes(doc: &Document) -> BTreeSet<String> {
    let stories = doc.headers.values().chain(doc.footers.values());
    let paragraphs = stories
        .flat_map(|story| &story.blocks)
        .filter_map(|block| match block {
            Block::Paragraph(id) => doc.paragraph(*id),
            Block::Table(_) => None,
        });
    let runs = paragraphs.flat_map(|p| &p.runs);
    runs.filter_map(|run| match &run.content {
        InlineKind::Field { code, .. } => {
            let name = FieldCode::parse(code).name;
            let depends = ["NUMPAGES", "STYLEREF", "SECTION", "SECTIONPAGES"];
            depends.contains(&name.as_str()).then(|| code.clone())
        }
        _ => None,
    })
    .collect()
}

/// Works out the fields in headers and footers for each page.
fn margin_texts(
    doc: &Document,
    snapshot: &LayoutSnapshot,
    codes: &BTreeSet<String>,
) -> Vec<BTreeMap<String, String>> {
    let codes: Vec<(&String, FieldCode)> = codes.iter().map(|c| (c, FieldCode::parse(c))).collect();
    let labels = if codes.iter().any(|(_, c)| c.name == "STYLEREF") {
        doc.list_labels()
    } else {
        BTreeMap::new()
    };
    let mut before: BTreeMap<&String, String> = BTreeMap::new();
    let mut out = Vec::new();
    for page in &snapshot.pages {
        let mut texts = BTreeMap::new();
        for (code, field) in &codes {
            let text = match field.name.as_str() {
                "SECTION" => field.number(page.section_idx as u32 + 1, NumFmt::Decimal),
                "SECTIONPAGES" => {
                    let same = |p: &&Arc<LayoutPage>| p.section_idx == page.section_idx;
                    let count = snapshot.pages.iter().filter(same).count();
                    field.number(count as u32, NumFmt::Decimal)
                }
                "STYLEREF" => {
                    let wanted = field.target().unwrap_or("");
                    let mut found = Vec::new();
                    for line in page.body_lines().filter(|l| l.line.line_index == 0) {
                        let p = doc.paragraph(line.line.para_id);
                        found.extend(p.filter(|p| doc.has_style(p, wanted)));
                    }
                    let show = |p: &Paragraph| {
                        let label = labels.get(&p.id);
                        if field.has("w") {
                            label.map_or_else(|| "0".into(), |l| l.full.clone())
                        } else if field.has("n") || field.has("r") {
                            label.map_or_else(|| "0".into(), |l| l.own.clone())
                        } else {
                            p.visible_text().trim().to_string()
                        }
                    };
                    let here = if field.has("l") {
                        found.last()
                    } else {
                        found.first()
                    };
                    let text = here.map(|p| show(p));
                    let text = text.or_else(|| before.get(code).cloned());
                    if let Some(last) = found.last() {
                        before.insert(code, show(last));
                    }
                    field.with_case(text.unwrap_or_default())
                }
                _ => continue,
            };
            texts.insert((*code).clone(), text);
        }
        out.push(texts);
    }
    out
}

pub(crate) fn with_page_texts<'a>(
    p: &'a Paragraph,
    texts: Option<&BTreeMap<String, String>>,
) -> std::borrow::Cow<'a, Paragraph> {
    let known = |run: &kata_model::Run| match &run.content {
        InlineKind::Field { code, .. } => texts?.get(code),
        _ => None,
    };
    if !p.runs.iter().any(|r| known(r).is_some()) {
        return std::borrow::Cow::Borrowed(p);
    }
    let mut p = p.clone();
    for run in &mut p.runs {
        let new = known(run).cloned();
        if let (Some(new), InlineKind::Field { cached_result, .. }) = (new, &mut run.content) {
            *cached_result = new;
        }
    }
    std::borrow::Cow::Owned(p)
}

/// Labels of footnotes that start again on each page.
fn notes_by_page(doc: &Document, snapshot: &LayoutSnapshot) -> BTreeMap<u32, String> {
    let mut out = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for page in &snapshot.pages {
        let numbering = doc.note_numbering(page.section_idx, false);
        if numbering.restart != NoteRestart::Page {
            continue;
        }
        let mut number = numbering.start;
        for id in page.body_lines().flat_map(|l| &l.line.footnote_refs) {
            let own = doc.footnotes.get(id).is_some_and(|n| n.mark.is_some());
            if own || !seen.insert(*id) {
                continue;
            }
            out.insert(*id, format_number(number, numbering.format));
            number += 1;
        }
    }
    out
}

/// A footnote that has no room yet: its id, the lines, and whether it began on a page before.
type PendingNote = (u32, Vec<Arc<LineBox>>, bool);

fn drain_footnotes_into_page(
    pending: &mut VecDeque<PendingNote>,
    out_lines: &mut Vec<PlacedLine>,
    reserved_h: &mut Twip,
    body_x: Twip,
    max_fn_h: Twip,
) {
    while let Some((fn_id, mut lines, continued)) = pending.pop_front() {
        let sep_h = if *reserved_h == Twip::ZERO {
            Twip(140)
        } else {
            Twip::ZERO
        };
        let mut taken = 0_usize;
        let mut acc = *reserved_h + sep_h;
        for l in &lines {
            if acc + l.height <= max_fn_h || (out_lines.is_empty() && taken == 0) {
                acc += l.height;
                taken += 1;
            } else {
                break;
            }
        }
        if taken == 0 {
            pending.push_front((fn_id, lines, continued));
            break;
        }
        let remainder = lines.split_off(taken);
        for l in lines {
            out_lines.push(PlacedLine {
                x: body_x,
                y: Twip::ZERO,
                line: l,
            });
        }
        *reserved_h = acc;
        if !remainder.is_empty() {
            pending.push_front((fn_id, remainder, true));
            break;
        }
    }
}

fn measure_keep_next_chain(
    blocks: &[LaidOutBlock],
    start_idx: usize,
    first_space_before: Twip,
    page_height: Twip,
) -> (Twip, usize) {
    let mut total = first_space_before;
    let mut i = start_idx;
    while i < blocks.len() {
        let LaidOutBlock::Paragraph(p) = &blocks[i] else {
            break;
        };
        let is_keep = p.resolved_ppr.keep_next;
        let lines_to_count = if is_keep {
            p.lines.len()
        } else {
            p.lines
                .len()
                .min(if p.resolved_ppr.widow_control { 2 } else { 1 })
        };
        for l in &p.lines[..lines_to_count] {
            total += l.height;
        }
        if total > page_height {
            return (total, i);
        }
        if !is_keep {
            break;
        }
        if let Some(LaidOutBlock::Paragraph(next_p)) = blocks.get(i + 1) {
            let next_before = p
                .resolved_ppr
                .space_after
                .max(next_p.resolved_ppr.space_before);
            total += next_before;
        }
        i += 1;
    }
    (total, i)
}

#[allow(clippy::too_many_arguments)]
fn build_page_display_list(
    doc: &Document,
    sec_props: &kata_model::SectionProps,
    fonts: &FontDatabase,
    page_index: usize,
    width: Twip,
    height: Twip,
    body_rect: RectTwip,
    header_lines: &[PlacedLine],
    footer_lines: &[PlacedLine],
    margin_tables: &[Vec<PlacedTable>; 2],
    lines: &[PlacedLine],
    tables: &[PlacedTable],
    objects: &[ObjectOnPage],
    footnote_lines: &[PlacedLine],
    footnote_rect: Option<RectTwip>,
    is_fn_continuation: bool,
    bar_tabs: &[(Twip, Twip, Twip)],
    first_of_section: bool,
    sheet: Option<&Sheet>,
) -> PageDisplayList {
    let mut commands = Vec::with_capacity(lines.len() * 2 + 8);

    // 1. White page sheet background
    commands.push(DrawCommand::FillRect {
        rect: RectTwip::new(Twip::ZERO, Twip::ZERO, width, height),
        color: doc.settings.page_color.unwrap_or(Color::WHITE),
    });

    // 2. Watermark behind body content
    if let Some(mark) = &sec_props.watermark {
        draw_watermark(mark, fonts, (width, height), &mut commands);
    }

    // 3. Page Borders
    let shown = match sec_props.border_pages {
        kata_model::BorderPages::All => true,
        kata_model::BorderPages::First => first_of_section,
        kata_model::BorderPages::NotFirst => !first_of_section,
    };
    if shown {
        draw_page_borders(doc, sec_props, (width, height), &mut commands);
    }

    // 4. Headers & Footers, with their objects behind and in front of the text
    let show = |in_margin: bool, behind: bool, commands: &mut Vec<DrawCommand>| {
        for object in objects {
            let is_behind = object.placed.wrap_mode == WrapMode::BehindText;
            if object.in_margin == in_margin && is_behind == behind {
                emit_object(doc, fonts, object, commands);
            }
        }
    };
    show(true, true, &mut commands);
    for pl in header_lines.iter().chain(footer_lines.iter()) {
        emit_placed_line_commands(doc, fonts, body_rect, pl, &mut commands);
    }
    for (slice, laid) in margin_tables.iter().flatten() {
        let (rows, x, y) = (&slice.row_indices, slice.x, slice.y);
        TableLayouter::emit_rows_display_commands(
            doc,
            fonts,
            body_rect,
            laid,
            rows,
            x,
            y,
            &mut commands,
        );
    }
    show(true, false, &mut commands);

    // 5. BehindText floating objects
    show(false, true, &mut commands);

    let text_from = commands.len();
    // 6. Bar Tabs
    for (bx, by, bh) in bar_tabs {
        commands.push(DrawCommand::StrokeLine {
            x0: *bx,
            y0: *by,
            x1: *bx,
            y1: *by + *bh,
            width: Twip(15),
            dashed: false,
            dotted: false,
            color: Color::BLACK,
        });
    }

    // 7. Body Lines (plus inline images, list markers, underlines, strikes, revision change bars)
    for pl in lines {
        emit_placed_line_commands(doc, fonts, body_rect, pl, &mut commands);
    }

    // 8. Placed Tables
    for (slice, laid_tbl) in tables {
        TableLayouter::emit_rows_display_commands(
            doc,
            fonts,
            body_rect,
            laid_tbl,
            &slice.row_indices,
            slice.x,
            slice.y,
            &mut commands,
        );
    }

    // 9. Footnotes + Separator / Continuation Separator (`TC-LAY-011`, `TC-LAY-012`)
    if let Some(fn_rect) = footnote_rect {
        let sep_len = if is_fn_continuation {
            fn_rect.width // Full-width continuation separator like Word!
        } else {
            Twip(2880).min(fn_rect.width) // Standard 2-inch footnote separator
        };
        commands.push(DrawCommand::StrokeLine {
            x0: fn_rect.x,
            y0: fn_rect.y + Twip(60),
            x1: fn_rect.x + sep_len,
            y1: fn_rect.y + Twip(60),
            width: Twip(12),
            dashed: false,
            dotted: false,
            color: Color::BLACK,
        });
        for fl in footnote_lines {
            emit_placed_line_commands(doc, fonts, body_rect, fl, &mut commands);
        }
    }

    vertical::turn_asian(sec_props, &mut commands, text_from);
    if let Some(sheet) = sheet {
        sheet.turn_drawing(&mut commands, text_from);
    }

    // 10. Non-BehindText floating objects (Square, Tight, TopAndBottom, InFrontOfText)
    show(false, false, &mut commands);

    PageDisplayList {
        page_index,
        width,
        height,
        commands,
    }
}

/// What offsets of objects start from.
#[derive(Copy, Clone)]
struct AnchorPlace<'a> {
    /// Size of the page.
    page: (Twip, Twip),
    /// Corner of the area between the margins.
    margin: (Twip, Twip),
    /// Size of this area.
    room: (Twip, Twip),
    /// Left edge of the column or cell and top of the paragraph.
    left: Twip,
    top: Twip,
    /// The text is vertical, and these are places in it.
    sheet: Option<&'a Sheet>,
}

type Anchored<'a> = (&'a FloatingObject, RectTwip, Option<ExclusionZone>);

/// The objects of a paragraph with their frames and the room text leaves around them.
fn anchored_objects<'a>(
    anchors: &Anchors<'a>,
    doc: &'a Document,
    fonts: &FontDatabase,
    para: NodeId,
    place: AnchorPlace<'_>,
    ctx: FieldEvalContext,
) -> Vec<Anchored<'a>> {
    /// Word keeps text this far away at the sides.
    const DISTANCE: Twip = Twip(180);
    let floats = anchors.at(para).iter().copied().filter(|fl| !fl.hidden);
    let mut place = place;
    if let Some(sheet) = place.sheet {
        let point = |x, y| RectTwip::new(x, y, Twip::ZERO, Twip::ZERO);
        // The middle of the page stays where it is.
        let body = sheet.to_page(RectTwip::new(
            place.margin.0,
            place.margin.1,
            place.room.0,
            place.room.1,
        ));
        place.margin = (body.x, body.y);
        place.top = sheet.to_page(point(place.left, place.top)).y;
        place.left = body.x;
    }
    let floats: Vec<(&FloatingObject, RectTwip)> = floats
        .map(|fl| {
            let x = match fl.rel_h {
                AnchorRelH::Page => Twip::ZERO,
                AnchorRelH::Margin => place.margin.0,
                AnchorRelH::Column => place.left,
            };
            let y = match fl.rel_v {
                AnchorRelV::Page => Twip::ZERO,
                AnchorRelV::Margin => place.margin.1,
                AnchorRelV::Paragraph => place.top,
            };
            let (w, h) = shown_size(doc, fonts, fl, ctx);
            (fl, RectTwip::new(x + fl.x_offset, y + fl.y_offset, w, h))
        })
        .collect();
    let bounds = |(fl, rect): &(&FloatingObject, RectTwip)| fl.transform().bounding_rect(*rect);
    floats
        .iter()
        .map(|item| {
            let (fl, rect) = *item;
            // A group moves as one.
            let mut all = bounds(item);
            let members = floats
                .iter()
                .filter(|(m, _)| fl.group.is_some() && m.group == fl.group);
            for member in members {
                all = all.union(bounds(member));
            }
            // Nothing disappears beyond the edges of the page.
            let inside = |at: Twip, size: Twip, room: Twip| {
                at.clamp_range(Twip::ZERO, (room - size).max_zero()) - at
            };
            let dx = inside(all.x, all.width, place.page.0);
            let dy = inside(all.y, all.height, place.page.1);
            let zone = all.translate(dx, dy);
            let zone = place.sheet.map_or(zone, |sheet| sheet.off_page(zone));
            let zone = match fl.wrap_mode {
                WrapMode::Square | WrapMode::Tight => Some(ExclusionZone {
                    rect: RectTwip::new(
                        zone.x - DISTANCE,
                        zone.y,
                        zone.width + DISTANCE + DISTANCE,
                        zone.height,
                    ),
                    top_and_bottom_only: false,
                }),
                WrapMode::TopAndBottom => Some(ExclusionZone {
                    rect: zone,
                    top_and_bottom_only: true,
                }),
                WrapMode::BehindText | WrapMode::InFrontOfText => None,
            };
            (fl, rect.translate(dx, dy), zone)
        })
        .collect()
}

pub(crate) fn emit_placed_line_commands(
    doc: &Document,
    fonts: &FontDatabase,
    body_rect: RectTwip,
    pl: &PlacedLine,
    commands: &mut Vec<DrawCommand>,
) {
    // Paragraph background shading & borders (Home Borders / Borders & Shading dialog)
    if let Some(rp) = doc.resolve_paragraph_props(pl.line.para_id) {
        let top = pl.y + pl.line.gap_above;
        let height = pl.line.height - pl.line.gap_above;
        let bx0 = pl.x + rp.indent_left;
        let bx1 = (pl.x + pl.line.right_edge).max(bx0 + Twip(120));
        if let Some(bg) = rp.shading
            && bg.a > 0
        {
            commands.push(DrawCommand::FillRect {
                rect: RectTwip::new(bx0, top, bx1 - bx0, height),
                color: bg,
            });
        }
        if let Some(b) = &rp.borders {
            let draw_edge =
                |cmds: &mut Vec<DrawCommand>, spec: &kata_model::BorderSpec, x0, y0, x1, y1| {
                    let col = spec.color.resolve(&doc.theme, Color::rgb(0x40, 0x40, 0x40));
                    let w_twip = Twip((i32::from(spec.width.0.max(4)) * 20) / 8);
                    cmds.push(DrawCommand::StrokeLine {
                        x0,
                        y0,
                        x1,
                        y1,
                        width: w_twip,
                        dashed: spec.style == kata_model::BorderStyle::Dashed,
                        dotted: spec.style == kata_model::BorderStyle::Dotted,
                        color: col,
                    });
                };
            if pl.line.line_index == 0
                && let Some(above) = &b.top
            {
                draw_edge(commands, above, bx0, top, bx1, top);
            }
            if pl.line.is_last_line
                && let Some(bot) = &b.bottom
            {
                draw_edge(commands, bot, bx0, top + height, bx1, top + height);
            }
            if let Some(left) = &b.left {
                draw_edge(commands, left, bx0, top, bx0, top + height);
            }
            if let Some(right) = &b.right {
                draw_edge(commands, right, bx1, top, bx1, top + height);
            }
        }
    }

    // The bar next to changed lines (`TC-REV-002`)
    let with_bar = matches!(
        doc.markup_mode,
        MarkupDisplayMode::AllMarkup | MarkupDisplayMode::SimpleMarkup
    );
    if pl.line.has_revision && with_bar && doc.change_view.bar != ChangeBar::Nowhere {
        let bar_x = if doc.change_view.bar == ChangeBar::Right {
            body_rect.x + body_rect.width + Twip(240)
        } else {
            (body_rect.x - Twip(240)).max(Twip(120))
        };
        commands.push(DrawCommand::StrokeLine {
            x0: bar_x,
            y0: pl.y,
            x1: bar_x,
            y1: pl.y + pl.line.height,
            width: Twip(25),
            dashed: false,
            dotted: false,
            color: Color::rgb(0xB5, 0x08, 0x2E),
        });
    }

    let (text_top, text_height) = pl.text_span();
    if pl.line.clip_vertically {
        // Exact spacing cuts letters off above, never at the sides.
        let reach = Twip(1440 * 22);
        commands.push(DrawCommand::PushClip(RectTwip::new(
            pl.x - reach,
            text_top,
            reach + reach,
            text_height + Twip(text_height.0 / 4),
        )));
    }

    let baseline_y = pl.y + pl.line.baseline;

    // Emit list marker prefix (`1.`, `1.1.`, `•`) at hanging indent
    if let Some(marker) = &pl.line.list_marker {
        commands.push(DrawCommand::DrawGlyphRun {
            scale: 100,
            font_id: marker.font_id,
            font_size: marker.props.size,
            origin_x: pl.x + marker.x,
            baseline_y,
            color: marker.props.color,
            text: marker.text.clone(),
            glyphs: marker.glyphs.clone(),
            shaped: Vec::new(),
        });
    }

    // Emit inline images (`TC-OBJ-001`)
    for img in &pl.line.images {
        let graphic = img.format.graphic.as_ref();
        if doc.hide_ink && graphic.is_some_and(|g| g.ink().is_some()) {
            continue;
        }
        let frame = pl.image_frame(img);
        emit_picture(
            (&doc.theme, fonts, &doc.media),
            &img.media_id,
            frame,
            img.crop,
            img.transform,
            &img.format,
            commands,
        );
        let change = doc.paragraph(pl.line.para_id);
        let change = change.and_then(|p| p.change_at(img.byte_start));
        crate::objects::mark_change(doc, change, frame, commands);
    }

    // Emit baseline-aligned OMML math boxes (`TC-OBJ-005`)
    for mb in &pl.line.math_boxes {
        crate::math::translate_commands(&mb.math.commands, pl.x + mb.x, baseline_y, commands);
    }

    for (n, sp) in pl.line.spans.iter().enumerate() {
        let origin_x = pl.x + sp.x;
        draw_box(
            &pl.line.spans,
            n,
            origin_x,
            (text_top, text_height),
            commands,
        );
        if let Some(hl) = sp.props.highlight {
            commands.push(DrawCommand::FillRect {
                rect: RectTwip::new(origin_x, text_top, sp.width, text_height),
                color: hl,
            });
        }

        let as_art = emit_span_effects(
            &doc.theme,
            sp,
            (origin_x, baseline_y),
            sp.props.size.to_twip(),
            commands,
        );
        let mut color = sp.props.color;
        if as_art {
            // Still there for reading aloud and copying from a PDF.
            color.a = 0;
        }
        if !sp.glyphs.is_empty() {
            commands.push(DrawCommand::DrawGlyphRun {
                scale: sp.props.scale,
                font_id: sp.font_id,
                font_size: crate::paragraph::script_size(&sp.props),
                origin_x,
                baseline_y,
                color,
                text: sp.text.clone(),
                glyphs: sp.glyphs.clone(),
                shaped: sp.shaped.clone(),
            });
        }

        // Raised text takes its lines along.
        let lines_y = baseline_y - sp.props.raise;
        draw_underline(sp, origin_x, lines_y, commands);
        draw_strike(sp, origin_x, lines_y, commands);
        draw_emphasis(sp, origin_x, lines_y, commands);
    }

    if pl.line.clip_vertically {
        commands.push(DrawCommand::PopClip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kata_model::{
        Alignment, DocOp, LineSpacing, ParagraphProps, RunProps, SectionProps, TabLeader, TabStop,
        Transaction,
    };
    use kata_primitives::{HalfPt, Line240};

    fn make_doc_with_paragraphs(items: &[(&str, ParagraphProps)]) -> Document {
        let mut doc = Document::new_empty();
        let p0 = doc.first_paragraph_id();
        let mut ops = Vec::new();
        for (idx, (text, props)) in items.iter().enumerate() {
            if idx == 0 {
                ops.push(DocOp::SetParagraphProps {
                    para: p0,
                    props: props.clone(),
                });
                if !text.is_empty() {
                    ops.push(DocOp::InsertText {
                        para: p0,
                        offset: 0,
                        text: (*text).to_string(),
                        props: RunProps::default(),
                    });
                }
            } else {
                let id = doc.alloc_node_id();
                ops.push(DocOp::InsertParagraph {
                    section_idx: 0,
                    block_idx: idx,
                    paragraph: kata_model::Paragraph::with_text(id, *text, props.clone()),
                });
            }
        }
        doc.apply(Transaction::new("build", ops)).unwrap();
        doc
    }

    #[test]
    fn tc_lay_001_trailing_space_overhang() {
        let ppr = ParagraphProps {
            alignment: Some(Alignment::Center),
            ..ParagraphProps::default()
        };
        let doc1 = make_doc_with_paragraphs(&[("Hello", ppr.clone())]);
        let doc2 = make_doc_with_paragraphs(&[("Hello     ", ppr)]);

        let mut engine = LayoutEngine::deterministic();
        let s1 = engine.layout_full(&doc1).unwrap();
        let s2 = engine.layout_full(&doc2).unwrap();

        let l1 = &s1.pages[0].lines[0].line;
        let l2 = &s2.pages[0].lines[0].line;
        assert_eq!(l1.content_width, l2.content_width);
        assert_eq!(l1.x_start, l2.x_start);
    }

    #[test]
    fn tc_lay_004_line_spacing_modes() {
        let mut engine = LayoutEngine::deterministic();
        let base_doc = make_doc_with_paragraphs(&[(
            "Sample text",
            ParagraphProps {
                line_spacing: Some(LineSpacing::Auto(Line240::SINGLE)),
                ..ParagraphProps::default()
            },
        )]);
        let dbl_doc = make_doc_with_paragraphs(&[(
            "Sample text",
            ParagraphProps {
                line_spacing: Some(LineSpacing::Auto(Line240::DOUBLE)),
                ..ParagraphProps::default()
            },
        )]);
        let exact_doc = make_doc_with_paragraphs(&[(
            "Sample text",
            ParagraphProps {
                line_spacing: Some(LineSpacing::Exact(Twip::from_pt(14))),
                ..ParagraphProps::default()
            },
        )]);
        let atleast_doc = make_doc_with_paragraphs(&[(
            "Sample text",
            ParagraphProps {
                line_spacing: Some(LineSpacing::AtLeast(Twip::from_pt(36))),
                ..ParagraphProps::default()
            },
        )]);

        let h_single = engine.layout_full(&base_doc).unwrap().pages[0].lines[0]
            .line
            .height;
        let h_double = engine.layout_full(&dbl_doc).unwrap().pages[0].lines[0]
            .line
            .height;
        let l_exact = &engine.layout_full(&exact_doc).unwrap().pages[0].lines[0].line;
        let h_atleast = engine.layout_full(&atleast_doc).unwrap().pages[0].lines[0]
            .line
            .height;

        assert!(h_double.0 >= h_single.0 * 2 - 2 && h_double.0 <= h_single.0 * 2 + 2);
        assert_eq!(l_exact.height, Twip(280));
        assert!(l_exact.clip_vertically);
        assert_eq!(h_atleast, Twip(720));
    }

    #[test]
    fn tc_lay_005_decimal_tabs_and_leaders() {
        let tabs = vec![TabStop {
            position: Twip::from_inches(4.0),
            alignment: TabAlignment::Decimal,
            leader: TabLeader::Dot,
        }];
        let ppr = ParagraphProps {
            tabs,
            ..ParagraphProps::default()
        };
        let mut doc = Document::new_empty();
        let p0 = doc.first_paragraph_id();
        let p1 = doc.alloc_node_id();
        let make_runs = |label: &str, num: &str| {
            vec![
                kata_model::Run::text(label, RunProps::default()),
                kata_model::Run::tab(RunProps::default()),
                kata_model::Run::text(num, RunProps::default()),
            ]
        };
        doc.apply(Transaction::new(
            "tabs",
            vec![
                DocOp::SetParagraphProps {
                    para: p0,
                    props: ppr.clone(),
                },
                DocOp::ReplaceRuns {
                    para: p0,
                    runs: make_runs("Item A", "12.50"),
                },
                DocOp::InsertParagraph {
                    section_idx: 0,
                    block_idx: 1,
                    paragraph: kata_model::Paragraph {
                        id: p1,
                        props: ppr,
                        runs: make_runs("Item B", "1,234.5"),
                        ..kata_model::Paragraph::new(p1, ParagraphProps::default())
                    },
                },
            ],
        ))
        .unwrap();

        let mut engine = LayoutEngine::deterministic();
        let snap = engine.layout_full(&doc).unwrap();
        let find_dot_x = |line: &LineBox| -> Twip {
            for sp in &line.spans {
                if sp.is_tab_leader.is_some() {
                    continue;
                }
                for (ch, g) in sp.text.chars().zip(sp.glyphs.iter()) {
                    if ch == '.' {
                        return sp.x + g.x_offset;
                    }
                }
            }
            panic!("dot not found");
        };
        let dot0 = find_dot_x(&snap.pages[0].lines[0].line);
        let dot1 = find_dot_x(&snap.pages[0].lines[1].line);
        assert_eq!(dot0, dot1);
        assert!(
            snap.pages[0].lines[0]
                .line
                .spans
                .iter()
                .any(|s| s.is_tab_leader == Some(TabLeader::Dot))
        );
    }

    #[test]
    fn tc_lay_008_and_009_widow_orphan_and_keep_next() {
        let mut doc = Document::new_empty();
        let sec_props = SectionProps {
            page_width: Twip::from_inches(6.0),
            page_height: Twip::from_inches(3.0),
            margin_top: Twip::from_inches(1.0),
            margin_bottom: Twip::from_inches(1.0),
            margin_left: Twip::from_inches(1.0),
            margin_right: Twip::from_inches(1.0),
            ..SectionProps::default()
        };

        let p0 = doc.first_paragraph_id();
        let mut ops = vec![DocOp::SetSectionProps {
            section_idx: 0,
            props: sec_props,
        }];
        let filler = ParagraphProps {
            space_after: Some(Twip::ZERO),
            line_spacing: Some(LineSpacing::Exact(Twip(280))),
            ..ParagraphProps::default()
        };
        ops.push(DocOp::SetParagraphProps {
            para: p0,
            props: filler.clone(),
        });
        ops.push(DocOp::InsertText {
            para: p0,
            offset: 0,
            text: "Line 1".into(),
            props: RunProps::default(),
        });
        for i in 1..4 {
            let pid = doc.alloc_node_id();
            ops.push(DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: i,
                paragraph: kata_model::Paragraph::with_text(
                    pid,
                    format!("Line {}", i + 1),
                    filler.clone(),
                ),
            });
        }
        let h_id = doc.alloc_node_id();
        let b_id = doc.alloc_node_id();
        let mut h_props = filler.clone();
        h_props.keep_next = Some(true);
        ops.push(DocOp::InsertParagraph {
            section_idx: 0,
            block_idx: 4,
            paragraph: kata_model::Paragraph::with_text(h_id, "Heading KeepNext", h_props),
        });
        ops.push(DocOp::InsertParagraph {
            section_idx: 0,
            block_idx: 5,
            paragraph: kata_model::Paragraph::with_text(b_id, "Following body paragraph", filler),
        });

        doc.apply(Transaction::new("keep next test", ops)).unwrap();
        let mut engine = LayoutEngine::deterministic();
        let snap = engine.layout_full(&doc).unwrap();
        assert_eq!(snap.pages.len(), 2);
        assert_eq!(snap.pages[1].lines[0].line.para_id, h_id);
        assert_eq!(snap.pages[1].lines[1].line.para_id, b_id);
    }

    #[test]
    fn tc_lay_014_odd_page_section_break() {
        let mut doc = Document::new_empty();
        let p0 = doc.first_paragraph_id();
        let p1 = doc.alloc_node_id();
        let sec2_props = SectionProps {
            break_type: SectionBreakType::OddPage,
            ..SectionProps::default()
        };

        doc.apply(Transaction::new(
            "odd section",
            vec![
                DocOp::InsertText {
                    para: p0,
                    offset: 0,
                    text: "Chapter 1".into(),
                    props: RunProps::default(),
                },
                DocOp::InsertSectionBreak {
                    section_idx: 0,
                    block_idx: 1,
                    new_section_props: sec2_props,
                    fallback_para_id: p1,
                },
                DocOp::InsertText {
                    para: p1,
                    offset: 0,
                    text: "Chapter 2 on Page 3".into(),
                    props: RunProps::default(),
                },
            ],
        ))
        .unwrap();

        let mut engine = LayoutEngine::deterministic();
        let snap = engine.layout_full(&doc).unwrap();
        assert_eq!(snap.pages.len(), 3);
        assert_eq!(snap.pages[1].lines.len(), 0);
        assert_eq!(snap.pages[2].page_number, 3);
        assert_eq!(snap.pages[2].lines[0].line.para_id, p1);
    }

    #[test]
    fn tc_lay_015_pathological_termination() {
        let mut doc = Document::new_empty();
        let p0 = doc.first_paragraph_id();
        let mut ops = vec![DocOp::SetSectionProps {
            section_idx: 0,
            props: SectionProps {
                page_width: Twip(2000),
                page_height: Twip(600),
                margin_top: Twip(100),
                margin_bottom: Twip(100),
                margin_left: Twip(100),
                margin_right: Twip(100),
                ..SectionProps::default()
            },
        }];
        let kn = ParagraphProps {
            keep_next: Some(true),
            keep_lines: Some(true),
            line_spacing: Some(LineSpacing::Exact(Twip(500))),
            ..ParagraphProps::default()
        };
        ops.push(DocOp::SetParagraphProps {
            para: p0,
            props: kn.clone(),
        });
        ops.push(DocOp::InsertText {
            para: p0,
            offset: 0,
            text: "Tall 0".into(),
            props: RunProps::default(),
        });
        for i in 1..60 {
            let pid = doc.alloc_node_id();
            ops.push(DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: i,
                paragraph: kata_model::Paragraph::with_text(pid, format!("Tall {i}"), kn.clone()),
            });
        }
        doc.apply(Transaction::new("pathological", ops)).unwrap();
        let mut engine = LayoutEngine::deterministic();
        let snap = engine.layout_full(&doc).unwrap();
        assert_eq!(snap.pages.len(), 60);
    }

    #[test]
    fn tc_lay_016_incremental_equals_full_equivalence() {
        let mut doc = Document::new_empty();
        let p0 = doc.first_paragraph_id();
        let mut ops = vec![DocOp::InsertText {
            para: p0,
            offset: 0,
            text: "Paragraph 0 initial content ".repeat(12),
            props: RunProps::default(),
        }];
        let mut ids = vec![p0];
        for i in 1..40 {
            let pid = doc.alloc_node_id();
            ids.push(pid);
            ops.push(DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: i,
                paragraph: kata_model::Paragraph::with_text(
                    pid,
                    format!("Paragraph {i} body text for multi-page checkpointing verification. ")
                        .repeat(6),
                    ParagraphProps::default(),
                ),
            });
        }
        doc.apply(Transaction::new("seed", ops)).unwrap();

        let mut engine = LayoutEngine::deterministic();
        let init_inc = engine.layout_incremental(&doc).unwrap();
        let init_full = engine.layout_full(&doc).unwrap();
        assert_eq!(init_inc.pages, init_full.pages);
        doc.clear_dirty_paragraphs();

        for &target in &[ids[20], ids[38], ids[0], ids[20]] {
            doc.apply(Transaction::new(
                "edit",
                vec![DocOp::InsertText {
                    para: target,
                    offset: 0,
                    text: "INSERTED EXTRA TEXT CAUSING REFLOW ".repeat(5),
                    props: RunProps {
                        size: Some(HalfPt(26)),
                        ..RunProps::default()
                    },
                }],
            ))
            .unwrap();
            let inc = engine.layout_incremental(&doc).unwrap();
            let full = engine.layout_full(&doc).unwrap();
            assert_eq!(inc.pages, full.pages);
            assert!(inc.fuel_used <= full.fuel_used);
            doc.clear_dirty_paragraphs();
        }
    }

    #[test]
    fn tc_lay_017_hit_test_round_trip() {
        let doc = make_doc_with_paragraphs(&[(
            "The quick brown fox jumps over the lazy dog",
            ParagraphProps::default(),
        )]);
        let p0 = doc.first_paragraph_id();
        let mut engine = LayoutEngine::deterministic();
        let snap = engine.layout_full(&doc).unwrap();

        let text = doc.paragraph(p0).unwrap().plain_text();
        for (offset, _) in text.char_indices() {
            let pos = DocPos::body(p0, offset);
            let (page_idx, rect) = snap.caret_rect(pos).expect("caret rect");
            let hit = snap
                .hit_test(
                    page_idx,
                    PointTwip {
                        x: rect.x,
                        y: rect.y + Twip(rect.height.0 / 2),
                    },
                )
                .expect("hit test");
            assert_eq!(hit.paragraph, p0);
            assert_eq!(hit.byte_offset, offset);
        }
    }
}
