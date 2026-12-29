use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use kata_model::{
    AnchorRelH, AnchorRelV, Block, DocPos, Document, FloatContent, InlineKind, LineNumberRestart,
    ListCounterEvaluator, MarkupDisplayMode, SectionBreakType, TabAlignment, UnderlineStyle,
    WrapMode,
};
use kata_primitives::{
    CaretAffinity, Color, HalfPt, NodeId, PointTwip, RectTwip, RevisionId, StoryId, Twip,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::display::{DrawCommand, PageDisplayList, PositionedGlyph};
use crate::fonts::FontDatabase;
use crate::paragraph::{
    ExclusionZone, FieldEvalContext, LaidOutParagraph, LineBox, LineImage, ParagraphLayouter,
};
use crate::table::{LaidOutTable, PlacedTableSlice, TableLayouter, emit_border_line};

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PageStartCheckpoint {
    pub section_idx: usize,
    pub block_idx: usize,
    pub line_idx: usize,
    pub prev_style_id: Option<String>,
    pub prev_space_after: Twip,
    pub is_blank_filler: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedLine {
    pub x: Twip,
    pub y: Twip,
    pub line: LineBox,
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
    pub display_list: PageDisplayList,
    pub checkpoint: PageStartCheckpoint,
}

impl LayoutPage {
    /// The text itself and its footnotes.
    pub fn editable_lines(&self) -> impl Iterator<Item = &PlacedLine> {
        self.body_lines().chain(&self.note_lines)
    }

    pub fn body_lines(&self) -> impl Iterator<Item = &PlacedLine> {
        self.lines.iter().chain(&self.table_lines)
    }

    /// Header and footer.
    pub fn margin_lines(&self) -> impl Iterator<Item = &PlacedLine> {
        self.header_lines.iter().chain(&self.footer_lines)
    }

    fn all_lines(&self) -> impl Iterator<Item = &PlacedLine> {
        self.editable_lines().chain(self.margin_lines())
    }
}

impl PlacedLine {
    /// Top and height of the text, without the space to the borders of the paragraph.
    pub fn text_span(&self) -> (Twip, Twip) {
        let line = &self.line;
        (
            self.y + line.space_above,
            line.height - line.space_above - line.space_below,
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
    pub pages: Vec<LayoutPage>,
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
        let mut candidates: Vec<(usize, &PlacedLine)> = Vec::new();
        let shown = |p: &&LayoutPage| page.is_none_or(|index| p.page_index == index);
        for page in self.pages.iter().filter(shown) {
            for pl in page.all_lines() {
                if pl.line.para_id == pos.paragraph
                    && pos.byte_offset >= pl.line.byte_start
                    && pos.byte_offset <= pl.line.byte_end
                {
                    candidates.push((page.page_index, pl));
                }
            }
        }
        if candidates.is_empty() {
            for page in self.pages.iter().filter(shown) {
                for pl in page.all_lines() {
                    if pl.line.para_id == pos.paragraph {
                        let (top, height) = pl.text_span();
                        return Some((
                            page.page_index,
                            RectTwip::new(pl.x + pl.line.x_start, top, Twip(20), height),
                        ));
                    }
                }
            }
            return None;
        }

        let (page_idx, chosen) = match pos.affinity {
            CaretAffinity::Upstream => candidates[0],
            CaretAffinity::Downstream => *candidates.last().unwrap(),
        };

        let x = line_x_for_offset(chosen, pos.byte_offset);
        let (top, height) = chosen.text_span();
        Some((page_idx, RectTwip::new(x, top, Twip(20), height)))
    }

    /// Computes page-space highlight rectangles for byte range `[start, end)` within `para`
    /// (used for selection highlights, Find match highlights, and live spellcheck squiggles).
    pub fn range_rects(&self, para: NodeId, start: usize, end: usize) -> Vec<(usize, RectTwip)> {
        if start >= end {
            return Vec::new();
        }
        let mut rects = Vec::new();
        for page in &self.pages {
            for pl in page.all_lines() {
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
                rects.push((page.page_index, RectTwip::new(x0, top, w, height)));
            }
        }
        rects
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
            for pl in page.editable_lines() {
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
                    if let Some(pl) = page.editable_lines().find(|l| l.line.para_id == pid) {
                        let (top, height) = pl.text_span();
                        rects.push((
                            page.page_index,
                            RectTwip::new(pl.x + pl.line.x_start, top, Twip(120), height),
                        ));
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
        nearest_position(self.pages.get(page_index)?.editable_lines(), pt)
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

enum LaidOutBlock {
    Paragraph(Arc<LaidOutParagraph>),
    Table(Arc<LaidOutTable>),
}

/// Deterministic pagination & incremental layout engine with paragraph memoization and page checkpointing.
pub struct LayoutEngine {
    fonts: Arc<FontDatabase>,
    config: LayoutConfig,
    para_cache: BTreeMap<(NodeId, u64, Twip), Arc<LaidOutParagraph>>,
    last_snapshot: Option<LayoutSnapshot>,
}

impl LayoutEngine {
    pub fn new(fonts: Arc<FontDatabase>, config: LayoutConfig) -> Self {
        Self {
            fonts,
            config,
            para_cache: BTreeMap::new(),
            last_snapshot: None,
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
        self.para_cache.clear();
        self.last_snapshot = None;
    }

    /// Computes a completely fresh layout from scratch (ground truth oracle for `INV-14`).
    pub fn layout_full(&mut self, doc: &Document) -> Result<LayoutSnapshot, LayoutError> {
        let saved_cache = std::mem::take(&mut self.para_cache);
        let saved_snap = self.last_snapshot.take();
        let res = self.paginate(doc, None);
        self.para_cache = saved_cache;
        self.last_snapshot = saved_snap;
        res
    }

    /// Computes an incremental layout using paragraph memoization and page checkpointing (`INV-14`).
    pub fn layout_incremental(&mut self, doc: &Document) -> Result<LayoutSnapshot, LayoutError> {
        let prev = self.last_snapshot.clone();
        let snap = self.paginate(doc, prev.as_ref())?;
        self.last_snapshot = Some(snap.clone());
        Ok(snap)
    }

    fn get_or_layout_paragraph(
        &mut self,
        doc: &Document,
        para_id: NodeId,
        available_width: Twip,
        list_marker: Option<(String, Twip, Twip)>,
        exclusions: &[ExclusionZone],
        start_y_rel: Twip,
    ) -> Arc<LaidOutParagraph> {
        let para = doc.paragraph(para_id).expect("INV-01: valid paragraph");
        let default_tab = doc.settings.default_tab_stop;
        if list_marker.is_none() && exclusions.is_empty() {
            let hash = ParagraphLayouter::compute_hash(doc, para, available_width, default_tab);
            let key = (para_id, hash, available_width);
            if let Some(cached) = self.para_cache.get(&key) {
                return Arc::clone(cached);
            }
            let laid = Arc::new(ParagraphLayouter::layout_paragraph(
                doc,
                para,
                &self.fonts,
                available_width,
                default_tab,
            ));
            self.para_cache.insert(key, Arc::clone(&laid));
            return laid;
        }
        Arc::new(ParagraphLayouter::layout_paragraph_full(
            doc,
            para,
            &self.fonts,
            available_width,
            default_tab,
            list_marker,
            exclusions,
            start_y_rel,
            FieldEvalContext::default(),
        ))
    }

    /// Endnotes come after the last text of the document. Returns the first paragraph of them.
    fn append_endnotes(
        &self,
        doc: &Document,
        section_blocks: &mut [Vec<LaidOutBlock>],
    ) -> Option<NodeId> {
        if doc.endnotes.is_empty() {
            return None;
        }
        let width = column_width(&doc.sections.last()?.props);
        let list = section_blocks.last_mut()?;
        let mut first = None;
        let mut shown = Vec::new();
        for (_, _, id) in doc.note_refs(true) {
            if shown.contains(&id) {
                continue;
            }
            shown.push(id);
            let number = doc.note_label(id, true);
            let mut label = Some(number.as_str());
            for block in doc.endnotes.get(&id).map_or(&[][..], |note| &note.blocks) {
                let Block::Paragraph(para_id) = block else {
                    continue;
                };
                let Some(para) = doc.paragraph(*para_id) else {
                    continue;
                };
                let mut laid = ParagraphLayouter::layout_note_paragraph(
                    doc,
                    para,
                    &self.fonts,
                    width,
                    label.take(),
                );
                if first.is_none() {
                    first = Some(*para_id);
                    laid.resolved_ppr.space_before = Twip(280);
                    laid.resolved_ppr.contextual_spacing = false;
                }
                list.push(LaidOutBlock::Paragraph(Arc::new(laid)));
            }
        }
        first
    }

    fn paginate(
        &mut self,
        doc: &Document,
        prev_snapshot: Option<&LayoutSnapshot>,
    ) -> Result<LayoutSnapshot, LayoutError> {
        let expected = prev_snapshot.map_or(0, |s| s.pages.len()) as u32;
        let snapshot = self.paginate_once(doc, prev_snapshot, expected)?;
        let total = snapshot.pages.len() as u32;
        // Headers that say "of 12" need the number of pages, which is known only at the end.
        if total != expected && shows_page_count(doc) {
            return self.paginate_once(doc, None, total);
        }
        Ok(snapshot)
    }

    fn paginate_once(
        &mut self,
        doc: &Document,
        prev_snapshot: Option<&LayoutSnapshot>,
        total_pages: u32,
    ) -> Result<LayoutSnapshot, LayoutError> {
        let total_blocks: usize = doc.sections.iter().map(|s| s.blocks.len()).sum();
        let fuel_limit = self
            .config
            .max_fuel_override
            .unwrap_or_else(|| (total_blocks.saturating_mul(64)).max(10_000));
        let mut fuel_used = 0_usize;

        let has_complex_features = !doc.tables.is_empty()
            || !doc.floats.is_empty()
            || !doc.headers.is_empty()
            || !doc.footers.is_empty()
            || !doc.footnotes.is_empty()
            || !doc.endnotes.is_empty()
            || doc.sections.iter().any(|s| {
                s.props.page_number_start.is_some()
                    || s.props.line_numbers.is_some()
                    || s.props.columns > 1
                    || s.props.break_type == SectionBreakType::Continuous
            });

        // Pre-compute list markers in exact document order (`TC-STY-006`)
        let mut list_eval = ListCounterEvaluator::new();
        let mut section_blocks: Vec<Vec<LaidOutBlock>> = Vec::with_capacity(doc.sections.len());

        for sec in &doc.sections {
            let cols = sec.props.columns.max(1);
            let content_w = sec.props.content_width().max(Twip(20));
            let col_w = if cols > 1 {
                let total_gap = Twip(
                    sec.props
                        .column_spacing
                        .0
                        .saturating_mul(i32::from(cols - 1)),
                );
                Twip(((content_w - total_gap).0 / i32::from(cols)).max(120))
            } else {
                content_w
            };

            let mut list = Vec::with_capacity(sec.blocks.len());
            for blk in &sec.blocks {
                match blk {
                    Block::Paragraph(pid) => {
                        let marker = doc
                            .resolve_paragraph_props(*pid)
                            .and_then(|rp| rp.list_ref)
                            .and_then(|lr| list_eval.next_marker(&doc.numbering, lr));
                        // Collect any floating exclusions anchored to this paragraph (`TC-OBJ-002`)
                        let mut ex_zones = Vec::new();
                        for fl in doc.floats.values() {
                            if fl.anchor_para == *pid
                                && matches!(
                                    fl.wrap_mode,
                                    WrapMode::Square | WrapMode::Tight | WrapMode::TopAndBottom
                                )
                            {
                                ex_zones.push(ExclusionZone {
                                    rect: fl.transform().bounding_rect(RectTwip::new(
                                        fl.x_offset,
                                        fl.y_offset,
                                        fl.width,
                                        fl.height,
                                    )),
                                    top_and_bottom_only: fl.wrap_mode == WrapMode::TopAndBottom,
                                });
                            }
                        }
                        list.push(LaidOutBlock::Paragraph(self.get_or_layout_paragraph(
                            doc,
                            *pid,
                            col_w,
                            marker,
                            &ex_zones,
                            Twip::ZERO,
                        )));
                    }
                    Block::Table(tid) => {
                        if let Some(tbl) = doc.tables.get(tid) {
                            let laid_tbl = TableLayouter::layout_table_with_lists(
                                doc,
                                tbl,
                                &self.fonts,
                                col_w,
                                0,
                                &mut list_eval,
                            );
                            list.push(LaidOutBlock::Table(Arc::new(laid_tbl)));
                        }
                    }
                }
            }
            section_blocks.push(list);
        }
        let first_endnote = self.append_endnotes(doc, &mut section_blocks);

        // Incremental prefix page reuse (when no cross-page footnotes/continuous columns invalidate checkpoints)
        let mut pages: Vec<LayoutPage> = Vec::new();
        let mut start_sec = 0_usize;
        let mut start_blk = 0_usize;
        let mut start_line = 0_usize;
        let mut prev_style_id: Option<String> = None;
        let mut prev_space_after = Twip::ZERO;

        if !has_complex_features
            && let Some(prev) = prev_snapshot
            && !doc.dirty_paragraphs().is_empty()
        {
            let mut first_dirty_page = prev.pages.len();
            for (p_idx, page) in prev.pages.iter().enumerate() {
                if page.section_idx >= doc.sections.len() {
                    first_dirty_page = p_idx;
                    break;
                }
                let sec_props = &doc.sections[page.section_idx].props;
                if page.width != sec_props.page_width
                    || page.height != sec_props.page_height
                    || page.body_rect.x != sec_props.margin_left + sec_props.gutter
                    || page.body_rect.y != sec_props.margin_top
                {
                    first_dirty_page = p_idx;
                    break;
                }
                if page
                    .lines
                    .iter()
                    .any(|pl| doc.dirty_paragraphs().contains(&pl.line.para_id))
                {
                    first_dirty_page = p_idx;
                    break;
                }
            }
            let reuse_count = first_dirty_page.saturating_sub(2);
            if reuse_count > 0 && reuse_count < prev.pages.len() {
                let mut valid_prefix = true;
                for page in &prev.pages[..reuse_count] {
                    for pl in &page.lines {
                        if !doc.paragraphs.contains_key(&pl.line.para_id) {
                            valid_prefix = false;
                            break;
                        }
                    }
                    if !valid_prefix {
                        break;
                    }
                }
                if valid_prefix {
                    let resume_cp = &prev.pages[reuse_count].checkpoint;
                    if !resume_cp.is_blank_filler
                        && resume_cp.section_idx < section_blocks.len()
                        && resume_cp.block_idx < section_blocks[resume_cp.section_idx].len()
                        && let LaidOutBlock::Paragraph(ref p) =
                            section_blocks[resume_cp.section_idx][resume_cp.block_idx]
                        && resume_cp.line_idx < p.lines.len()
                    {
                        pages.extend_from_slice(&prev.pages[..reuse_count]);
                        start_sec = resume_cp.section_idx;
                        start_blk = resume_cp.block_idx;
                        start_line = resume_cp.line_idx;
                        prev_style_id.clone_from(&resume_cp.prev_style_id);
                        prev_space_after = resume_cp.prev_space_after;
                    }
                }
            }
        }

        // Pending footnote continuation queue `(footnote_id, remaining_lines)` for multi-page footnotes (`TC-LAY-012`)
        let mut pending_footnotes: VecDeque<(u32, Vec<LineBox>, bool)> = VecDeque::new();

        let mut sec_idx = start_sec;
        let mut blk_idx = start_blk;
        let mut line_idx = start_line;
        let mut first_section_entered = !pages.is_empty();
        // The page being filled. The next section may go on in it.
        let mut open: Option<OpenPage> = None;

        while sec_idx < doc.sections.len() {
            let sec_props = &doc.sections[sec_idx].props;
            let blocks = &section_blocks[sec_idx];

            // A continuous section goes on where the one before ended (`TC-LAY-013`).
            let mut joins = blk_idx == 0
                && line_idx == 0
                && sec_props.break_type == SectionBreakType::Continuous
                && open.as_ref().is_some_and(|page| {
                    page.width == sec_props.page_width && page.height == sec_props.page_height
                });
            if !joins {
                if let Some(page) = open.take() {
                    pages.push(page.finish(doc, &self.fonts));
                }
                // Not when going on in the middle of a section, from a checkpoint.
                if first_section_entered && blk_idx == 0 && line_idx == 0 {
                    prev_style_id = None;
                    prev_space_after = Twip::ZERO;
                }
            }

            // Handle OddPage / EvenPage blank filler pages (`TC-LAY-014`)
            if first_section_entered && blk_idx == 0 && line_idx == 0 {
                let next_page_num = next_number(&pages, sec_props);
                let need_blank = match sec_props.break_type {
                    SectionBreakType::OddPage => next_page_num.is_multiple_of(2),
                    SectionBreakType::EvenPage => !next_page_num.is_multiple_of(2),
                    SectionBreakType::NextPage | SectionBreakType::Continuous => false,
                };
                if need_blank {
                    let p_idx = pages.len();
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
                        &[],
                        &[],
                        &[],
                        &[],
                        None,
                        false,
                        &[],
                    );
                    pages.push(LayoutPage {
                        page_index: p_idx,
                        section_idx: sec_idx,
                        page_number: pages.last().map_or(1, |p: &LayoutPage| p.page_number + 1),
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
                        display_list: dl,
                        checkpoint: PageStartCheckpoint {
                            section_idx: sec_idx,
                            block_idx: 0,
                            line_idx: 0,
                            prev_style_id: None,
                            prev_space_after: Twip::ZERO,
                            is_blank_filler: true,
                        },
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

            let mut sec_page_offset = 0_usize;
            let cols = usize::from(sec_props.columns.max(1));
            let section_x = sec_props.margin_left + sec_props.gutter;
            let col_step = column_width(sec_props) + sec_props.column_spacing;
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
                        pages.push(page.finish(doc, &self.fonts));
                    }
                    let page_index = pages.len();
                    let page_number = if sec_page_offset == 0 {
                        next_number(&pages, sec_props)
                    } else {
                        pages.last().map_or(1, |p| p.page_number + 1)
                    };
                    let field_ctx = FieldEvalContext {
                        page_number,
                        total_pages,
                        format: sec_props.page_number_format,
                    };

                    // 1. Lay out Dynamic Header & Footer for this page BEFORE body pagination (`TC-LAY-010`)
                    let (header_lines, header_rect, eff_body_top) = layout_page_header(
                        doc,
                        sec_props,
                        &self.fonts,
                        sec_page_offset,
                        page_number,
                        field_ctx,
                    );
                    let (footer_lines, footer_rect, eff_body_bottom) = layout_page_footer(
                        doc,
                        sec_props,
                        &self.fonts,
                        sec_page_offset,
                        page_number,
                        field_ctx,
                    );

                    let body_rect = RectTwip::new(
                        sec_props.margin_left + sec_props.gutter,
                        eff_body_top,
                        sec_props.content_width().max(Twip(20)),
                        (eff_body_bottom - eff_body_top).max(Twip(240)),
                    );

                    open = Some(OpenPage {
                        page_index,
                        section_idx: sec_idx,
                        page_number,
                        width: sec_props.page_width,
                        height: sec_props.page_height,
                        body_rect,
                        header_lines,
                        header_rect,
                        footer_lines,
                        footer_rect,
                        checkpoint: PageStartCheckpoint {
                            section_idx: sec_idx,
                            block_idx: blk_idx,
                            line_idx,
                            prev_style_id: prev_style_id.clone(),
                            prev_space_after,
                            is_blank_filler: false,
                        },
                        bottom: body_rect.y,
                        ..OpenPage::default()
                    });
                }
                sec_page_offset += 1;
                let Some(page) = open.as_mut() else {
                    break;
                };
                let page_index = page.page_index;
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
                        balanced_height(blocks, blk_idx, line_idx, cols, free, lead)
                    })
                    .flatten();
                let mut region_bottom = region_top;
                let mut used_cols = 0;

                for col in 0..cols {
                    let col_x = section_x + Twip(col_step.0 * col as i32);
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
                            LaidOutBlock::Paragraph(para) => {
                                let ppr = &para.resolved_ppr;

                                let begins = page_has_content || col > 0;
                                if line_idx == 0 && ppr.page_break_before && begins {
                                    leave_page = true;
                                    break;
                                }

                                let space_before = if line_idx > 0
                                    || !page_has_content
                                    || (col > 0 && cursor_y == region_top)
                                    || (ppr.contextual_spacing
                                        && prev_style_id.as_deref() == Some(ppr.style_id.as_str()))
                                {
                                    Twip::ZERO
                                } else {
                                    prev_space_after.max(ppr.space_before)
                                };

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
                                    let chain_h = measure_keep_next_chain(
                                        blocks,
                                        blk_idx,
                                        space_before,
                                        page_max_y - body_rect.y,
                                    );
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

                                // Check TopAndBottom float vertical skip on this paragraph (`TC-OBJ-002`)
                                let mut top_bottom_skip = Twip::ZERO;
                                if line_idx == 0 {
                                    for fl in doc.floats.values() {
                                        if fl.anchor_para == para.para_id
                                            && fl.wrap_mode == WrapMode::TopAndBottom
                                            && fl.y_offset == Twip::ZERO
                                        {
                                            let (_, bounds_h) =
                                                fl.transform().bounds(fl.width, fl.height);
                                            top_bottom_skip = top_bottom_skip.max(bounds_h);
                                        }
                                    }
                                }

                                let mut fit_count = 0_usize;
                                let mut acc_h = space_before + top_bottom_skip;
                                for l in &para.lines[line_idx..] {
                                    // Check Footnote Oscillation Trap (`TC-LAY-011`) BEFORE placing line!
                                    let mut needed_fn_h = Twip::ZERO;
                                    for &fn_id in &l.footnote_refs {
                                        if let Some(fn_lines) = layout_footnote_story(
                                            doc,
                                            fn_id,
                                            &self.fonts,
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

                                // Place floating objects anchored to this paragraph onto THIS page (`TC-OBJ-003`)
                                if line_idx == 0 {
                                    let anchor_y = cursor_y + space_before;
                                    for fl in doc.floats.values() {
                                        if fl.anchor_para == para.para_id {
                                            let fx = match fl.rel_h {
                                                AnchorRelH::Page => fl.x_offset,
                                                AnchorRelH::Margin => section_x + fl.x_offset,
                                                AnchorRelH::Column => col_x + fl.x_offset,
                                            };
                                            let fy = match fl.rel_v {
                                                AnchorRelV::Page => fl.y_offset,
                                                AnchorRelV::Margin => body_rect.y + fl.y_offset,
                                                AnchorRelV::Paragraph => anchor_y + fl.y_offset,
                                            };
                                            // Clamp cleanly within page bounds
                                            let bounds = fl.transform().bounding_rect(
                                                RectTwip::new(fx, fy, fl.width, fl.height),
                                            );
                                            let clamped_x = fx - bounds.x
                                                + bounds.x.clamp_range(
                                                    Twip::ZERO,
                                                    (sec_props.page_width - bounds.width)
                                                        .max_zero(),
                                                );
                                            let clamped_y = fy - bounds.y
                                                + bounds.y.clamp_range(
                                                    Twip::ZERO,
                                                    (sec_props.page_height - bounds.height)
                                                        .max_zero(),
                                                );
                                            let rect = RectTwip::new(
                                                clamped_x, clamped_y, fl.width, fl.height,
                                            );
                                            let mut tb_lines = Vec::new();
                                            if let FloatContent::TextBox {
                                                blocks: tb_blks, ..
                                            } = &fl.content
                                            {
                                                let pad = Twip(72);
                                                let inner_w = (fl.width - pad - pad).max(Twip(60));
                                                let mut ty = clamped_y + pad;
                                                for tblk in tb_blks {
                                                    if let Block::Paragraph(tpid) = tblk
                                                        && let Some(tp) = doc.paragraph(*tpid)
                                                    {
                                                        let laid =
                                                            ParagraphLayouter::layout_paragraph(
                                                                doc,
                                                                tp,
                                                                &self.fonts,
                                                                inner_w,
                                                                doc.settings.default_tab_stop,
                                                            );
                                                        for tl in laid.lines {
                                                            let h = tl.height;
                                                            tb_lines.push(PlacedLine {
                                                                x: clamped_x + pad,
                                                                y: ty,
                                                                line: tl,
                                                            });
                                                            ty += h;
                                                        }
                                                    }
                                                }
                                            }
                                            page.floats.push((
                                                PlacedFloat {
                                                    float_id: fl.id,
                                                    page_index,
                                                    rect,
                                                    wrap_mode: fl.wrap_mode,
                                                },
                                                tb_lines,
                                            ));
                                        }
                                    }
                                }

                                cursor_y += space_before + top_bottom_skip;
                                let mut hit_explicit_page_break = false;
                                for _ in 0..fit_count {
                                    let l = para.lines[line_idx].clone();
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
                                        if let Some(fn_lines) = layout_footnote_story(
                                            doc,
                                            fn_id,
                                            &self.fonts,
                                            body_rect.width,
                                        ) {
                                            pending_footnotes.push_back((fn_id, fn_lines, false));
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

                                if line_idx >= total_lines {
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
                        let x = section_x + Twip(col_step.0 * col as i32) - half_gap;
                        page.separators.push((x, region_top, region_bottom));
                    }
                }
                page.bottom = region_bottom;
            }

            sec_idx += 1;
            blk_idx = 0;
            line_idx = 0;
        }
        if let Some(page) = open.take() {
            pages.push(page.finish(doc, &self.fonts));
        }
        if let Some(first) = first_endnote {
            draw_endnote_rule(&mut pages, first);
        }
        if doc.sections.iter().any(|s| s.props.line_numbers.is_some()) {
            draw_line_numbers(doc, &self.fonts, &mut pages);
        }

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
                &[],
                &[],
                &[],
                &[],
                None,
                false,
                &[],
            );
            pages.push(LayoutPage {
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
                display_list: dl,
                checkpoint: PageStartCheckpoint {
                    section_idx: 0,
                    block_idx: 0,
                    line_idx: 0,
                    prev_style_id: None,
                    prev_space_after: Twip::ZERO,
                    is_blank_filler: false,
                },
            });
        }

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
    checkpoint: PageStartCheckpoint,
    lines: Vec<PlacedLine>,
    tables: Vec<(PlacedTableSlice, Arc<LaidOutTable>)>,
    floats: Vec<(PlacedFloat, Vec<PlacedLine>)>,
    bar_tabs: Vec<(Twip, Twip, Twip)>,
    footnote_lines: Vec<PlacedLine>,
    footnote_reserved: Twip,
    is_fn_continuation: bool,
    /// Lines between columns: x, top and bottom.
    separators: Vec<(Twip, Twip, Twip)>,
    /// Where the contents end so far.
    bottom: Twip,
}

impl OpenPage {
    fn finish(mut self, doc: &Document, fonts: &FontDatabase) -> LayoutPage {
        let body_rect = self.body_rect;
        // Position footnote lines cleanly at the bottom of `body_rect`
        let footnote_rect = if self.footnote_lines.is_empty() {
            None
        } else {
            let fn_top = (body_rect.bottom() - self.footnote_reserved).max(body_rect.y);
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
            &self.lines,
            &self.tables,
            &self.floats,
            &self.footnote_lines,
            footnote_rect,
            self.is_fn_continuation,
            &self.bar_tabs,
        );
        for (x, y0, y1) in self.separators {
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
        let mut table_lines = Vec::new();
        for (slice, laid) in &self.tables {
            let mut raw = Vec::new();
            TableLayouter::collect_rows_placed_lines(
                laid,
                &slice.row_indices,
                slice.x,
                slice.y,
                &mut raw,
            );
            let placed = raw
                .into_iter()
                .map(|(x, y, line)| PlacedLine { x, y, line });
            table_lines.extend(placed);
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
            tables: self.tables.into_iter().map(|(s, _)| s).collect(),
            floats: self.floats.into_iter().map(|(f, _)| f).collect(),
            display_list,
            checkpoint: self.checkpoint,
        }
    }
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
/// `available` at all. `lead` is the space above the first line. Word ends columns at the same height before a continuous section break.
fn balanced_height(
    blocks: &[LaidOutBlock],
    first_block: usize,
    first_line: usize,
    columns: usize,
    available: Twip,
    lead: Twip,
) -> Option<Twip> {
    // Height of each line or table row, and the space above it.
    let mut parts: Vec<(Twip, Twip)> = Vec::new();
    let mut space_after = Twip::ZERO;
    for (i, block) in blocks.iter().enumerate().skip(first_block) {
        let skip = if i == first_block { first_line } else { 0 };
        match block {
            LaidOutBlock::Paragraph(p) => {
                let mut above = space_after.max(p.resolved_ppr.space_before);
                for line in p.lines.iter().skip(skip) {
                    if line.ended_with_page_break {
                        return None;
                    }
                    parts.push((line.height, above));
                    above = Twip::ZERO;
                }
                space_after = p.resolved_ppr.space_after;
            }
            LaidOutBlock::Table(t) => {
                for row in t.rows.iter().skip(skip) {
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
    if !fits(available) {
        return None;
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
    Some(Twip(high))
}

/// The number of the first page of a section that starts after `pages`.
fn next_number(pages: &[LayoutPage], section: &kata_model::SectionProps) -> u32 {
    let counted = pages.last().map_or(1, |p| p.page_number + 1);
    section.page_number_start.unwrap_or(counted)
}

/// The rule between the text and the endnotes.
fn draw_endnote_rule(pages: &mut [LayoutPage], first: NodeId) {
    for page in pages {
        let start = page
            .lines
            .iter()
            .find(|l| l.line.para_id == first && l.line.line_index == 0);
        if let Some(line) = start {
            let (x, y) = (line.x, line.y - Twip(100));
            page.display_list.commands.push(DrawCommand::StrokeLine {
                x0: x,
                y0: y,
                x1: x + Twip(2880).min(page.body_rect.width),
                y1: y,
                width: Twip(12),
                dashed: false,
                dotted: false,
                color: Color::BLACK,
            });
            return;
        }
    }
}

/// Puts numbers next to the lines of the sections that ask for them.
fn draw_line_numbers(doc: &Document, fonts: &FontDatabase, pages: &mut [LayoutPage]) {
    let mut number = 0_u32;
    let mut section = usize::MAX;
    let props = doc.resolve_run_props(doc.first_paragraph_id(), &kata_model::RunProps::default());
    let Some(props) = props else {
        return;
    };
    let font_id = fonts.resolve_font(&props.font_family, false, false);
    let owners: BTreeMap<NodeId, usize> = doc
        .sections
        .iter()
        .enumerate()
        .flat_map(|(i, s)| s.blocks.iter().map(move |b| (i, b)))
        .filter_map(|(i, b)| match b {
            Block::Paragraph(id) => Some((*id, i)),
            Block::Table(_) => None,
        })
        .collect();
    for page in pages {
        let mut first_on_page = true;
        for placed in &page.lines {
            let Some(&owner) = owners.get(&placed.line.para_id) else {
                continue;
            };
            let Some(setting) = doc.sections[owner].props.line_numbers else {
                continue;
            };
            let restarts = match setting.restart {
                LineNumberRestart::Page => first_on_page,
                LineNumberRestart::Section => owner != section,
                LineNumberRestart::Continuous => false,
            };
            if restarts {
                number = 0;
            }
            first_on_page = false;
            section = owner;
            number += 1;
            if !number.is_multiple_of(u32::from(setting.every.max(1))) {
                continue;
            }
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
            page.display_list.commands.push(DrawCommand::DrawGlyphRun {
                font_id,
                font_size: props.size,
                origin_x: (placed.x - Twip(360) - width).max(Twip(60)),
                baseline_y: placed.y + placed.line.baseline,
                color: Color::rgb(0x59, 0x59, 0x59),
                text,
                glyphs,
            });
        }
    }
}

fn shows_page_count(doc: &Document) -> bool {
    doc.headers
        .values()
        .chain(doc.footers.values())
        .flat_map(|story| &story.blocks)
        .filter_map(|block| match block {
            Block::Paragraph(id) => doc.paragraph(*id),
            Block::Table(_) => None,
        })
        .flat_map(|p| &p.runs)
        .any(|run| matches!(&run.content, InlineKind::Field { code, .. } if code.trim_start().to_ascii_uppercase().starts_with("NUMPAGES")))
}

fn layout_page_header(
    doc: &Document,
    sec: &kata_model::SectionProps,
    fonts: &FontDatabase,
    sec_page_offset: usize,
    page_number: u32,
    field_ctx: FieldEvalContext,
) -> (Vec<PlacedLine>, Option<RectTwip>, Twip) {
    let story_id = if sec.different_first_page && sec_page_offset == 0 {
        sec.header_first
    } else if sec.different_odd_even && page_number.is_multiple_of(2) {
        sec.header_even.or(sec.header_default)
    } else {
        sec.header_default
    };
    let Some(sid) = story_id else {
        return (Vec::new(), None, sec.margin_top);
    };
    let Some(story) = doc.headers.get(&sid) else {
        return (Vec::new(), None, sec.margin_top);
    };
    let width = sec.content_width().max(Twip(120));
    let x = sec.margin_left + sec.gutter;
    let mut y = sec.header_distance;
    let mut lines = Vec::new();
    for blk in &story.blocks {
        if let Block::Paragraph(pid) = blk
            && let Some(p) = doc.paragraph(*pid)
        {
            let laid = ParagraphLayouter::layout_paragraph_full(
                doc,
                p,
                fonts,
                width,
                doc.settings.default_tab_stop,
                None,
                &[],
                Twip::ZERO,
                field_ctx,
            );
            for l in laid.lines {
                let h = l.height;
                lines.push(PlacedLine { x, y, line: l });
                y += h;
            }
        }
    }
    let header_h = (y - sec.header_distance).max_zero();
    // Dynamic header expansion pushes body top downward if header overflows top margin (`TC-LAY-010`)
    let eff_top = sec
        .margin_top
        .max(sec.header_distance + header_h + Twip(120));
    let rect = RectTwip::new(x, sec.header_distance, width, header_h);
    (lines, Some(rect), eff_top)
}

fn layout_page_footer(
    doc: &Document,
    sec: &kata_model::SectionProps,
    fonts: &FontDatabase,
    sec_page_offset: usize,
    page_number: u32,
    field_ctx: FieldEvalContext,
) -> (Vec<PlacedLine>, Option<RectTwip>, Twip) {
    let story_id = if sec.different_first_page && sec_page_offset == 0 {
        sec.footer_first
    } else if sec.different_odd_even && page_number.is_multiple_of(2) {
        sec.footer_even.or(sec.footer_default)
    } else {
        sec.footer_default
    };
    let default_bottom = sec.page_height - sec.margin_bottom;
    let Some(sid) = story_id else {
        return (Vec::new(), None, default_bottom);
    };
    let Some(story) = doc.footers.get(&sid) else {
        return (Vec::new(), None, default_bottom);
    };
    let width = sec.content_width().max(Twip(120));
    let x = sec.margin_left + sec.gutter;
    let mut raw_lines = Vec::new();
    let mut total_h = Twip::ZERO;
    for blk in &story.blocks {
        if let Block::Paragraph(pid) = blk
            && let Some(p) = doc.paragraph(*pid)
        {
            let laid = ParagraphLayouter::layout_paragraph_full(
                doc,
                p,
                fonts,
                width,
                doc.settings.default_tab_stop,
                None,
                &[],
                Twip::ZERO,
                field_ctx,
            );
            for l in laid.lines {
                total_h += l.height;
                raw_lines.push(l);
            }
        }
    }
    let footer_bottom = sec.page_height - sec.footer_distance;
    let footer_top = (footer_bottom - total_h).max(sec.margin_top + Twip(240));
    let mut y = footer_top;
    let mut placed = Vec::with_capacity(raw_lines.len());
    for l in raw_lines {
        let h = l.height;
        placed.push(PlacedLine { x, y, line: l });
        y += h;
    }
    // Dynamic footer expansion pushes body bottom upward if footer overflows bottom margin (`TC-LAY-010`)
    let eff_bottom = default_bottom.min(footer_top - Twip(120));
    let rect = RectTwip::new(x, footer_top, width, total_h);
    (placed, Some(rect), eff_bottom)
}

fn layout_footnote_story(
    doc: &Document,
    fn_id: u32,
    fonts: &FontDatabase,
    width: Twip,
) -> Option<Vec<LineBox>> {
    let note = doc.footnotes.get(&fn_id)?;
    let mut lines = Vec::new();
    let number = doc.note_label(fn_id, false);
    let mut label = Some(number.as_str());
    for blk in &note.blocks {
        if let Block::Paragraph(pid) = blk
            && let Some(p) = doc.paragraph(*pid)
        {
            let laid = ParagraphLayouter::layout_note_paragraph(doc, p, fonts, width, label.take());
            lines.extend(laid.lines);
        }
    }
    Some(lines)
}

fn drain_footnotes_into_page(
    pending: &mut VecDeque<(u32, Vec<LineBox>, bool)>,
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
) -> Twip {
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
            return total;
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
    total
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
    lines: &[PlacedLine],
    tables: &[(PlacedTableSlice, Arc<LaidOutTable>)],
    floats: &[(PlacedFloat, Vec<PlacedLine>)],
    footnote_lines: &[PlacedLine],
    footnote_rect: Option<RectTwip>,
    is_fn_continuation: bool,
    bar_tabs: &[(Twip, Twip, Twip)],
) -> PageDisplayList {
    let mut commands = Vec::with_capacity(lines.len() * 2 + 8);

    // 1. White page sheet background
    commands.push(DrawCommand::FillRect {
        rect: RectTwip::new(Twip::ZERO, Twip::ZERO, width, height),
        color: doc.settings.page_color.unwrap_or(Color::WHITE),
    });

    // 2. Watermark behind body content
    if let Some(wm) = &sec_props.watermark
        && !wm.text.is_empty()
    {
        let fid = fonts.resolve_font(&wm.font_family, true, false);
        let sz = HalfPt(96); // 48pt watermark
        let mut gx = Twip::ZERO;
        let mut glyphs = Vec::new();
        for (i, ch) in wm.text.char_indices() {
            let (gid, adv) = fonts.measure_char(fid, sz, ch);
            glyphs.push(PositionedGlyph {
                glyph_id: gid,
                x_offset: gx,
                y_offset: Twip::ZERO,
                advance: adv,
                byte_start: i,
                byte_end: i + ch.len_utf8(),
            });
            gx += adv;
        }
        if wm.diagonal {
            commands.push(DrawCommand::PushTransform {
                frame: RectTwip::new(Twip::ZERO, Twip::ZERO, width, height),
                transform: kata_model::ObjectTransform::default().with_degrees(-45.0),
            });
        }
        commands.push(DrawCommand::DrawGlyphRun {
            font_id: fid,
            font_size: sz,
            origin_x: Twip((width.0 - gx.0) / 2),
            baseline_y: Twip(height.0 / 2),
            color: wm.color,
            text: wm.text.clone(),
            glyphs,
        });
        if wm.diagonal {
            commands.push(DrawCommand::PopTransform);
        }
    }

    // 3. Page Borders
    let pb_inset = Twip(480);
    if let Some(b) = &sec_props.page_borders.top {
        emit_border_line(
            pb_inset,
            pb_inset,
            width - pb_inset,
            pb_inset,
            b,
            &doc.theme,
            &mut commands,
        );
    }
    if let Some(b) = &sec_props.page_borders.bottom {
        emit_border_line(
            pb_inset,
            height - pb_inset,
            width - pb_inset,
            height - pb_inset,
            b,
            &doc.theme,
            &mut commands,
        );
    }
    if let Some(b) = &sec_props.page_borders.left {
        emit_border_line(
            pb_inset,
            pb_inset,
            pb_inset,
            height - pb_inset,
            b,
            &doc.theme,
            &mut commands,
        );
    }
    if let Some(b) = &sec_props.page_borders.right {
        emit_border_line(
            width - pb_inset,
            pb_inset,
            width - pb_inset,
            height - pb_inset,
            b,
            &doc.theme,
            &mut commands,
        );
    }

    // 4. BehindText floating objects
    for (pf, tb_lines) in floats {
        if pf.wrap_mode == WrapMode::BehindText {
            emit_float_commands(doc, pf, tb_lines, &mut commands);
        }
    }

    // 5. Headers & Footers
    for pl in header_lines.iter().chain(footer_lines.iter()) {
        emit_placed_line_commands(doc, body_rect, pl, &mut commands);
    }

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
        emit_placed_line_commands(doc, body_rect, pl, &mut commands);
    }

    // 8. Placed Tables
    for (slice, laid_tbl) in tables {
        TableLayouter::emit_rows_display_commands(
            doc,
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
            emit_placed_line_commands(doc, body_rect, fl, &mut commands);
        }
    }

    // 10. Non-BehindText floating objects (Square, Tight, TopAndBottom, InFrontOfText)
    for (pf, tb_lines) in floats {
        if pf.wrap_mode != WrapMode::BehindText {
            emit_float_commands(doc, pf, tb_lines, &mut commands);
        }
    }

    PageDisplayList {
        page_index,
        width,
        height,
        commands,
    }
}

fn emit_float_commands(
    doc: &Document,
    pf: &PlacedFloat,
    tb_lines: &[PlacedLine],
    commands: &mut Vec<DrawCommand>,
) {
    let Some(fl) = doc.floats.get(&pf.float_id) else {
        return;
    };
    match &fl.content {
        FloatContent::Image {
            media_id,
            crop,
            transform,
            ..
        } => {
            commands.push(DrawCommand::DrawImage {
                media_id: media_id.clone(),
                dest: pf.rect,
                crop: *crop,
                transform: *transform,
            });
        }
        FloatContent::TextBox { fill, border, .. } => {
            let transform = fl.transform();
            if !transform.is_identity() {
                commands.push(DrawCommand::PushTransform {
                    frame: pf.rect,
                    transform,
                });
            }
            if let Some(f) = fill {
                commands.push(DrawCommand::FillRect {
                    rect: pf.rect,
                    color: f.resolve(&doc.theme, Color::WHITE),
                });
            }
            if let Some(b) = border {
                emit_border_line(
                    pf.rect.x,
                    pf.rect.y,
                    pf.rect.right(),
                    pf.rect.y,
                    b,
                    &doc.theme,
                    commands,
                );
                emit_border_line(
                    pf.rect.x,
                    pf.rect.bottom(),
                    pf.rect.right(),
                    pf.rect.bottom(),
                    b,
                    &doc.theme,
                    commands,
                );
                emit_border_line(
                    pf.rect.x,
                    pf.rect.y,
                    pf.rect.x,
                    pf.rect.bottom(),
                    b,
                    &doc.theme,
                    commands,
                );
                emit_border_line(
                    pf.rect.right(),
                    pf.rect.y,
                    pf.rect.right(),
                    pf.rect.bottom(),
                    b,
                    &doc.theme,
                    commands,
                );
            }
            commands.push(DrawCommand::PushClip(pf.rect));
            for pl in tb_lines {
                emit_placed_line_commands(doc, pf.rect, pl, commands);
            }
            commands.push(DrawCommand::PopClip);
            if !transform.is_identity() {
                commands.push(DrawCommand::PopTransform);
            }
        }
    }
}

pub(crate) fn emit_placed_line_commands(
    doc: &Document,
    body_rect: RectTwip,
    pl: &PlacedLine,
    commands: &mut Vec<DrawCommand>,
) {
    // Paragraph background shading & borders (Home Borders / Borders & Shading dialog)
    if let Some(rp) = doc.resolve_paragraph_props(pl.line.para_id) {
        let bx0 = pl.x + rp.indent_left;
        let bx1 = (pl.x + pl.line.right_edge).max(bx0 + Twip(120));
        if let Some(bg) = rp.shading
            && bg.a > 0
        {
            commands.push(DrawCommand::FillRect {
                rect: RectTwip::new(bx0, pl.y, bx1 - bx0, pl.line.height),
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
                && let Some(top) = &b.top
            {
                draw_edge(commands, top, bx0, pl.y, bx1, pl.y);
            }
            if pl.line.is_last_line
                && let Some(bot) = &b.bottom
            {
                draw_edge(
                    commands,
                    bot,
                    bx0,
                    pl.y + pl.line.height,
                    bx1,
                    pl.y + pl.line.height,
                );
            }
            if let Some(left) = &b.left {
                draw_edge(commands, left, bx0, pl.y, bx0, pl.y + pl.line.height);
            }
            if let Some(right) = &b.right {
                draw_edge(commands, right, bx1, pl.y, bx1, pl.y + pl.line.height);
            }
        }
    }

    // Left margin revision change bar in AllMarkup / SimpleMarkup (`TC-REV-002`)
    if pl.line.has_revision
        && matches!(
            doc.markup_mode,
            MarkupDisplayMode::AllMarkup | MarkupDisplayMode::SimpleMarkup
        )
    {
        let bar_x = (body_rect.x - Twip(240)).max(Twip(120));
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
            font_id: marker.font_id,
            font_size: marker.props.size,
            origin_x: pl.x + marker.x,
            baseline_y,
            color: marker.props.color,
            text: marker.text.clone(),
            glyphs: marker.glyphs.clone(),
        });
    }

    // Emit inline images (`TC-OBJ-001`)
    for img in &pl.line.images {
        commands.push(DrawCommand::DrawImage {
            media_id: img.media_id.clone(),
            dest: pl.image_frame(img),
            crop: img.crop,
            transform: img.transform,
        });
    }

    // Emit baseline-aligned OMML math boxes (`TC-OBJ-005`)
    for mb in &pl.line.math_boxes {
        crate::math::translate_commands(&mb.math.commands, pl.x + mb.x, baseline_y, commands);
    }

    for sp in &pl.line.spans {
        let origin_x = pl.x + sp.x;
        if let Some(hl) = sp.props.highlight {
            commands.push(DrawCommand::FillRect {
                rect: RectTwip::new(origin_x, text_top, sp.width, text_height),
                color: hl,
            });
        }

        if !sp.glyphs.is_empty() {
            commands.push(DrawCommand::DrawGlyphRun {
                font_id: sp.font_id,
                font_size: crate::paragraph::script_size(&sp.props),
                origin_x,
                baseline_y,
                color: sp.props.color,
                text: sp.text.clone(),
                glyphs: sp.glyphs.clone(),
            });
        }

        if sp.props.underline != UnderlineStyle::None {
            let uy = baseline_y + Twip(25);
            let stroke_w = match sp.props.underline {
                UnderlineStyle::Thick => Twip(25),
                _ => Twip(12),
            };
            commands.push(DrawCommand::StrokeLine {
                x0: origin_x,
                y0: uy,
                x1: origin_x + sp.width,
                y1: uy,
                width: stroke_w,
                dashed: sp.props.underline == UnderlineStyle::Dashed,
                dotted: sp.props.underline == UnderlineStyle::Dotted,
                color: sp.props.underline_color,
            });
            if sp.props.underline == UnderlineStyle::Double {
                commands.push(DrawCommand::StrokeLine {
                    x0: origin_x,
                    y0: uy + Twip(24),
                    x1: origin_x + sp.width,
                    y1: uy + Twip(24),
                    width: Twip(12),
                    dashed: false,
                    dotted: false,
                    color: sp.props.underline_color,
                });
            }
        }

        if sp.props.strike || sp.props.double_strike {
            let sy = baseline_y - Twip(sp.props.size.to_twip().0 * 28 / 100);
            commands.push(DrawCommand::StrokeLine {
                x0: origin_x,
                y0: sy,
                x1: origin_x + sp.width,
                y1: sy,
                width: Twip(12),
                dashed: false,
                dotted: false,
                color: sp.props.color,
            });
            if sp.props.double_strike {
                commands.push(DrawCommand::StrokeLine {
                    x0: origin_x,
                    y0: sy + Twip(24),
                    x1: origin_x + sp.width,
                    y1: sy + Twip(24),
                    width: Twip(12),
                    dashed: false,
                    dotted: false,
                    color: sp.props.color,
                });
            }
        }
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
                        hyperlinks: Vec::new(),
                        passthrough: None,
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
