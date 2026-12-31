//! The outline view: headings and text indented by level, with parts that can be folded away.
//!
//! It is a changed copy of the document with the same paragraphs in it, laid out on one long
//! page. The cursor, typing and all commands work on the document itself.

use std::collections::BTreeSet;

use kata_layout::{LayoutConfig, LayoutEngine};
use kata_model::{
    Alignment, Block, DocOp, DocPos, Document, InlineKind, LineSpacing, ParagraphProps, Run,
    RunProps, SectionProps, Selection, Transaction,
};
use kata_primitives::{NodeId, Twip};

use crate::controller::{AppController, RibbonTab, ViewMode};

/// Level of what is not a heading.
const BODY: u8 = 10;
const STEP: i32 = 460;
/// Room for the signs on the left.
const LEFT: i32 = 700;
const PAGE_HEIGHT: i32 = 200_000;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum OutlineCommand {
    /// 1 to 9 for a heading, 0 for body text.
    Level(u8),
    Shift(i8),
    Move {
        up: bool,
    },
    Expand,
    Collapse,
    /// Headings down to this level; 0 shows everything.
    Show(u8),
    TextFormatting,
    FirstLineOnly,
    /// Selects a heading with all that belongs to it. Again folds it or opens it.
    Pick(NodeId),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Outline {
    /// Paragraphs and tables that do not show.
    hidden: BTreeSet<NodeId>,
    pub level: u8,
    pub plain: bool,
    pub first_line: bool,
}

/// A paragraph or table of the text with its level.
#[derive(Copy, Clone, Debug)]
struct Entry {
    block: Block,
    section_idx: usize,
    block_idx: usize,
    level: u8,
}

/// What stands in front of a paragraph.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Sign {
    /// A heading with something below it, which shows or not.
    Parent {
        folded: bool,
    },
    Alone,
    Text,
}

/// Paragraphs and tables share their numbers.
fn key(block: Block) -> NodeId {
    match block {
        Block::Paragraph(id) | Block::Table(id) => id,
    }
}

fn entries(doc: &Document) -> Vec<Entry> {
    let mut out = Vec::new();
    for (section_idx, section) in doc.sections.iter().enumerate() {
        for (block_idx, block) in section.blocks.iter().enumerate() {
            let level = match block {
                Block::Paragraph(id) => doc.paragraph(*id).and_then(|p| doc.heading_level(p)),
                Block::Table(_) => None,
            };
            out.push(Entry {
                block: *block,
                section_idx,
                block_idx,
                level: level.unwrap_or(BODY),
            });
        }
    }
    out
}

/// Where the text of the heading at `at` ends.
fn end_of(all: &[Entry], at: usize) -> usize {
    let level = all[at].level;
    let rest = all[at + 1..].iter();
    let len = if level == BODY {
        0
    } else {
        rest.take_while(|e| e.level > level).count()
    };
    at + 1 + len
}

impl Outline {
    fn hides(&self, block: Block) -> bool {
        self.hidden.contains(&key(block))
    }

    fn hide(&mut self, block: Block, on: bool) {
        if on {
            self.hidden.insert(key(block));
        } else {
            self.hidden.remove(&key(block));
        }
    }
}

/// The copy that the view lays out.
fn folded(source: &Document, view: &Outline) -> Document {
    let mut doc = source.clone();
    let mut blocks = Vec::new();
    let mut level = 0_u8;
    let labels = source.list_labels();
    for entry in entries(source) {
        if entry.level < BODY {
            level = entry.level;
        }
        if view.hides(entry.block) {
            continue;
        }
        blocks.push(entry.block);
        let Block::Paragraph(id) = entry.block else {
            continue;
        };
        let depth = if entry.level == BODY {
            level
        } else {
            entry.level - 1
        };
        let resolved = source.resolve_paragraph_props(id);
        let Some(p) = doc.paragraphs.get_mut(&id) else {
            continue;
        };
        let old = std::mem::take(&mut p.props);
        let hanging = if labels.contains_key(&id) { 500 } else { 0 };
        p.props = ParagraphProps {
            style_id: old.style_id,
            alignment: Some(Alignment::Left),
            indent_left: Some(Twip(STEP * i32::from(depth) + hanging)),
            indent_right: Some(Twip::ZERO),
            first_line_indent: Some(Twip(-hanging)),
            space_before: Some(Twip(40)),
            space_after: Some(Twip(40)),
            line_spacing: Some(LineSpacing::default()),
            keep_next: Some(false),
            keep_lines: Some(false),
            widow_control: Some(false),
            page_break_before: Some(false),
            contextual_spacing: Some(false),
            bidi: old.bidi,
            tabs: old.tabs,
            rpr_mark: old.rpr_mark,
            list_ref: resolved.and_then(|r| r.list_ref),
            no_line_numbers: Some(true),
            ..ParagraphProps::default()
        };
        if view.plain {
            p.props.style_id = None;
            p.props.rpr_mark = None;
        }
        for run in &mut p.runs {
            if matches!(run.content, InlineKind::PageBreak | InlineKind::ColumnBreak) {
                run.content = InlineKind::SoftBreak;
            }
            if view.plain {
                run.props = RunProps {
                    vanish: run.props.vanish,
                    ..RunProps::default()
                };
            }
        }
    }
    doc.floats.clear();
    doc.footnotes.clear();
    doc.endnotes.clear();
    let mut section = doc.sections.swap_remove(0);
    section.blocks = blocks;
    section.props = SectionProps {
        page_width: Twip(13_000),
        page_height: Twip(PAGE_HEIGHT),
        margin_top: Twip(360),
        margin_bottom: Twip(360),
        margin_left: Twip(LEFT),
        margin_right: Twip(500),
        header_distance: Twip::ZERO,
        footer_distance: Twip::ZERO,
        ..SectionProps::default()
    };
    doc.sections = vec![section];
    doc.settings.page_color = None;
    doc.selection = Selection::caret(DocPos::body(doc.first_paragraph_id(), 0));
    doc.mark_all_dirty();
    doc
}

impl AppController {
    pub fn set_view(&mut self, mode: ViewMode) {
        let was = self.view_mode;
        let had_paper = self.has_paper();
        self.view_mode = mode;
        if had_paper && !self.has_paper() {
            // A zoom that shows whole pages is too small to read text.
            self.paper_zoom = Some(self.zoom_percent);
            self.zoom_percent = self.zoom_percent.max(100);
        } else if !had_paper
            && self.has_paper()
            && let Some(zoom) = self.paper_zoom.take()
        {
            self.zoom_percent = zoom;
        }
        if mode == ViewMode::Outline && was != mode {
            self.outline = Outline::default();
            if self.editing_header_footer {
                self.close_margin_text();
            }
            self.selected_float = None;
            self.active_tab = RibbonTab::Outlining;
        } else if was == ViewMode::Outline && mode != was && self.active_tab == RibbonTab::Outlining
        {
            self.active_tab = RibbonTab::View;
        }
        if was == mode {
            return;
        }
        if self.is_reading() {
            self.put_pen_away();
            self.selected_float = None;
            self.show_mini_toolbar = false;
            if self.editing_header_footer {
                self.close_margin_text();
            }
        }
        if was == ViewMode::Outline || mode == ViewMode::Outline {
            self.relayout();
            self.ensure_caret_visible();
        } else {
            // The text that shows stays, also if the cursor is somewhere else.
            let place = self.place_in_view();
            self.rebuild_view();
            if let Some(pos) = place {
                self.show_pos(pos);
            }
        }
    }

    pub(crate) fn has_ruler(&self) -> bool {
        self.show_ruler
            && matches!(
                self.view_mode,
                ViewMode::PrintLayout | ViewMode::Draft | ViewMode::WebLayout
            )
    }

    /// Lays the outline out, or takes the pages back when another view is on.
    pub(crate) fn lay_out_view(&mut self) {
        if self.view_mode != ViewMode::Outline {
            self.lay_out_for_screen();
            return;
        }
        // Headers, notes and text boxes have no place in an outline.
        let head = self.doc.selection.head.paragraph;
        if !self.doc.all_editable_paragraph_ids().contains(&head) {
            self.view_mode = ViewMode::PrintLayout;
            if self.active_tab == RibbonTab::Outlining {
                self.active_tab = RibbonTab::Home;
            }
            self.print_layout = None;
            return;
        }
        self.reveal(head);
        let mut doc = folded(&self.doc, &self.outline);
        let fonts = self.layout_engine.fonts_arc();
        let mut engine = LayoutEngine::new(fonts, LayoutConfig::default());
        let Ok(mut view) = engine.layout_full(&doc) else {
            return;
        };
        if self.outline.first_line {
            for entry in entries(&self.doc).iter().filter(|e| e.level == BODY) {
                let Block::Paragraph(id) = entry.block else {
                    continue;
                };
                // The line with the cursor stays, so that typing goes on.
                if id == head {
                    continue;
                }
                let lines = view.pages.iter().flat_map(|p| &p.lines);
                let second = lines
                    .filter(|l| l.line.para_id == id)
                    .find(|l| l.line.line_index == 1);
                if let (Some(line), Some(p)) = (second, doc.paragraphs.get_mut(&id)) {
                    cut(&mut p.runs, line.line.byte_start);
                    doc.mark_paragraph_dirty(id);
                }
            }
            if let Ok(shorter) = engine.layout_full(&doc) {
                view = shorter;
            }
        }
        for page in view.pages.iter_mut().map(std::sync::Arc::make_mut) {
            let lines = page.lines.iter().chain(&page.table_lines);
            let bottom = lines.map(|l| l.y.0 + l.line.height.0);
            let tables = page.tables.iter().map(|t| t.y.0 + t.height.0);
            let bottom = bottom.chain(tables).max().unwrap_or(0);
            let height = Twip((bottom + 900).max(4000));
            page.height = height;
            page.display_list.height = height;
        }
        let pages = std::mem::replace(&mut self.layout, view);
        self.print_layout = Some(pages);
    }

    /// Whether the outline has to change for the cursor to show.
    pub(crate) fn caret_is_folded(&self) -> bool {
        let head = self.doc.selection.head.paragraph;
        let body = self.doc.all_editable_paragraph_ids();
        !body.contains(&head) || self.outline.hides(self.top_block_of(head).0)
    }

    /// Opens all headings above a paragraph that is folded away.
    fn reveal(&mut self, para: NodeId) {
        if self.outline.hidden.is_empty() {
            return;
        }
        let (block, _) = self.top_block_of(para);
        if !self.outline.hides(block) {
            return;
        }
        let all = entries(&self.doc);
        let Some(at) = all.iter().position(|e| e.block == block) else {
            return;
        };
        self.outline.hide(block, false);
        let mut level = all[at].level;
        for entry in all[..at].iter().rev() {
            if entry.level < level {
                level = entry.level;
                self.outline.hide(entry.block, false);
            }
        }
    }

    /// The paragraph or the table around it that stands in the text itself.
    fn top_block_of(&self, para: NodeId) -> (Block, usize) {
        let all = entries(&self.doc);
        let own = Block::Paragraph(para);
        if let Some(at) = all.iter().position(|e| e.block == own) {
            return (own, at);
        }
        let holds = |e: &Entry| match e.block {
            Block::Table(id) => {
                let mut open = vec![id];
                let mut found = false;
                while let Some(id) = open.pop() {
                    let Some(t) = self.doc.tables.get(&id) else {
                        continue;
                    };
                    for block in t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks) {
                        match block {
                            Block::Table(id) => open.push(*id),
                            Block::Paragraph(id) => found |= *id == para,
                        }
                    }
                }
                found
            }
            Block::Paragraph(_) => false,
        };
        let at = all.iter().position(holds).unwrap_or(0);
        (all.get(at).map_or(own, |e| e.block), at)
    }

    /// The signs of the paragraphs that show, whether something below them is folded, and
    /// where they start.
    pub(crate) fn outline_signs(&self) -> Vec<(NodeId, Sign, bool, Twip)> {
        let all = entries(&self.doc);
        let mut out = Vec::new();
        let mut above = 0;
        for (at, entry) in all.iter().enumerate() {
            let depth = if entry.level == BODY {
                above
            } else {
                above = entry.level;
                above - 1
            };
            let Block::Paragraph(id) = entry.block else {
                continue;
            };
            if self.outline.hides(entry.block) {
                continue;
            }
            let below = &all[at + 1..end_of(&all, at)];
            let folded = below.iter().any(|e| self.outline.hides(e.block));
            let sign = if entry.level == BODY {
                Sign::Text
            } else if below.is_empty() {
                Sign::Alone
            } else {
                Sign::Parent { folded }
            };
            let left = Twip(LEFT + STEP * i32::from(depth));
            out.push((id, sign, folded, left));
        }
        out
    }

    pub(crate) fn run_outline(&mut self, command: OutlineCommand) {
        if self.view_mode != ViewMode::Outline {
            let here = self.doc.selection.head.paragraph;
            if !self.doc.all_editable_paragraph_ids().contains(&here) {
                self.say("The outline has the text itself only");
                return;
            }
            self.set_view(ViewMode::Outline);
        }
        let head = self.doc.selection.head.paragraph;
        let (_, at) = self.top_block_of(head);
        match command {
            OutlineCommand::Level(level) => self.set_outline_level(level),
            OutlineCommand::Shift(change) => self.shift_outline(change),
            OutlineCommand::Move { up } => self.move_outline(up),
            OutlineCommand::Expand => self.unfold(at, false),
            OutlineCommand::Collapse => self.fold(at),
            OutlineCommand::Show(level) => self.show_levels(level),
            OutlineCommand::TextFormatting => self.outline.plain = !self.outline.plain,
            OutlineCommand::FirstLineOnly => self.outline.first_line = !self.outline.first_line,
            OutlineCommand::Pick(para) => self.pick_outline(para),
        }
        self.relayout();
        self.ensure_caret_visible();
    }

    fn pick_outline(&mut self, para: NodeId) {
        let all = entries(&self.doc);
        let block = Block::Paragraph(para);
        let Some(at) = all.iter().position(|e| e.block == block) else {
            return;
        };
        let end = end_of(&all, at);
        let last = all[at..end].iter().rev().find_map(|e| match e.block {
            Block::Paragraph(id) => Some(id),
            Block::Table(_) => None,
        });
        let last = last.unwrap_or(para);
        let len = self
            .doc
            .paragraph(last)
            .map_or(0, kata_model::Paragraph::logical_len);
        let wanted = Selection {
            anchor: DocPos::body(last, len),
            head: DocPos::body(para, 0),
        };
        if self.doc.selection == wanted && end > at + 1 {
            let folded = all[at + 1..end].iter().any(|e| self.outline.hides(e.block));
            if folded {
                self.unfold(at, true);
            } else {
                for entry in &all[at + 1..end] {
                    self.outline.hide(entry.block, true);
                }
            }
        }
        self.doc.selection = wanted;
    }

    /// Shows the next level below a heading, or all of it.
    fn unfold(&mut self, at: usize, whole: bool) {
        let all = entries(&self.doc);
        let Some(entry) = all.get(at) else { return };
        if entry.level == BODY {
            return;
        }
        let below = &all[at + 1..end_of(&all, at)];
        let hidden = below.iter().filter(|e| self.outline.hides(e.block));
        let next = hidden.map(|e| e.level).min();
        for entry in below {
            if whole || Some(entry.level) == next {
                self.outline.hide(entry.block, false);
            }
        }
    }

    /// Hides the deepest level that shows below a heading.
    fn fold(&mut self, at: usize) {
        let all = entries(&self.doc);
        // From body text, the heading above it folds.
        let above = (0..=at.min(all.len() - 1)).rev();
        let Some(at) = { above }.find(|n| all[*n].level < BODY) else {
            return;
        };
        let below = &all[at + 1..end_of(&all, at)];
        let shown = below.iter().filter(|e| !self.outline.hides(e.block));
        let deepest = shown.map(|e| e.level).max();
        for entry in below.iter().filter(|e| Some(e.level) == deepest) {
            self.outline.hide(entry.block, true);
        }
        self.caret_out_of_folds(&all, at);
    }

    /// Text that is folded away cannot keep the cursor.
    fn caret_out_of_folds(&mut self, all: &[Entry], heading: usize) {
        let (block, _) = self.top_block_of(self.doc.selection.head.paragraph);
        if self.outline.hides(block)
            && let Block::Paragraph(id) = all[heading].block
        {
            self.doc.selection = Selection::caret(DocPos::body(id, 0));
        }
    }

    fn show_levels(&mut self, level: u8) {
        let all = entries(&self.doc);
        self.outline.level = level;
        self.outline.hidden.clear();
        if level == 0 {
            return;
        }
        let fits = |e: &&Entry| e.level <= level;
        if !all.iter().any(|e| fits(&e)) {
            self.say("The document has no headings of this level");
            self.outline.level = 0;
            return;
        }
        let deeper = all.iter().filter(|e| !fits(e));
        self.outline.hidden = deeper.map(|e| key(e.block)).collect();
        let (_, at) = self.top_block_of(self.doc.selection.head.paragraph);
        let above = (0..=at).rev().find(|n| all[*n].level <= level);
        let near = above.or_else(|| all.iter().position(|e| e.level <= level));
        if let Some(near) = near {
            self.caret_out_of_folds(&all, near);
        }
    }

    // ----------------------------------------------------------------------------------- changes

    /// Headings in the selection with what is folded below them, or the paragraphs if none.
    fn outline_targets(&self, all: &[Entry]) -> Vec<usize> {
        let chosen = self.selected_paragraphs();
        let is_chosen = |e: &Entry| matches!(e.block, Block::Paragraph(id) if chosen.contains(&id));
        let mut out: Vec<usize> = Vec::new();
        for (at, entry) in all.iter().enumerate() {
            if !is_chosen(entry) || out.contains(&at) {
                continue;
            }
            out.push(at);
            let below = at + 1..end_of(all, at);
            out.extend(below.filter(|n| all[*n].level < BODY && self.outline.hides(all[*n].block)));
        }
        if out.iter().any(|n| all[*n].level < BODY) {
            out.retain(|n| all[*n].level < BODY);
        }
        out
    }

    fn level_props(&self, para: NodeId, level: Option<u8>) -> Option<DocOp> {
        let mut props = self.doc.paragraph(para)?.props.clone();
        props.outline_level = None;
        let style = level.map_or("Normal".to_string(), |l| format!("Heading{l}"));
        if self.doc.styles.styles.contains_key(&style) {
            props.style_id = Some(style);
        } else {
            props.outline_level = level.map(|l| l - 1);
        }
        Some(DocOp::SetParagraphProps { para, props })
    }

    fn change_outline(&mut self, new: impl Fn(&[Entry], usize) -> Option<u8>) {
        let all = entries(&self.doc);
        let targets = self.outline_targets(&all);
        let ops: Vec<DocOp> = targets
            .into_iter()
            .filter_map(|n| match all[n].block {
                Block::Paragraph(id) => self.level_props(id, new(&all, n)),
                Block::Table(_) => None,
            })
            .collect();
        if ops.is_empty() {
            self.say("Put the cursor in a paragraph of the text first");
            return;
        }
        let sel = self.doc.selection;
        self.commit_tx(Transaction::new("Outline Level", ops).with_selections(sel, sel));
    }

    fn set_outline_level(&mut self, level: u8) {
        self.change_outline(|_, _| (1..=9).contains(&level).then_some(level));
    }

    fn shift_outline(&mut self, change: i8) {
        self.change_outline(|all, n| {
            let now = all[n].level;
            if now < BODY {
                return Some(now.saturating_add_signed(change).clamp(1, 9));
            }
            // Text becomes a heading like the one above it, or one below that.
            let above = all[..n].iter().rev().find(|e| e.level < BODY);
            let above = above.map_or(1, |e| e.level);
            Some(if change < 0 {
                above
            } else {
                (above + 1).min(9)
            })
        });
    }

    /// Moves a heading with its text, or the selected paragraphs, past the next line that shows.
    fn move_outline(&mut self, up: bool) {
        let all = entries(&self.doc);
        let chosen = self.selected_paragraphs();
        let is_chosen = |e: &Entry| match e.block {
            Block::Paragraph(id) => chosen.contains(&id),
            Block::Table(id) => self.doc.tables.get(&id).is_some_and(|t| {
                let cells = t.rows.iter().flat_map(|r| &r.cells);
                let mut blocks = cells.flat_map(|c| &c.blocks);
                blocks.any(|b| matches!(b, Block::Paragraph(id) if chosen.contains(id)))
            }),
        };
        let Some(first) = all.iter().position(is_chosen) else {
            return;
        };
        let last = all.iter().rposition(is_chosen).unwrap_or(first);
        let end = (first..=last)
            .map(|n| end_of(&all, n))
            .max()
            .unwrap_or(last + 1);
        let section_idx = all[first].section_idx;
        if all[end - 1].section_idx != section_idx {
            self.say("Text cannot move across a section break in one piece");
            return;
        }
        let shows = |n: &usize| !self.outline.hides(all[*n].block);
        let to = if up {
            let Some(before) = (0..first).rev().find(shows) else {
                return;
            };
            before
        } else {
            let Some(next) = (end..all.len()).find(shows) else {
                return;
            };
            // Behind all that is folded below that line
            let after = (next + 1..all.len()).find(shows);
            after.unwrap_or(all.len())
        };
        let place = if up { to } else { to - 1 };
        if all[place].section_idx != section_idx {
            self.say("There is a section break in the way");
            return;
        }
        let from = all[first].block_idx;
        let len = end - first;
        let to = if up {
            all[to].block_idx
        } else {
            all[to - 1].block_idx + 1 - len
        };
        let op = DocOp::MoveBlocks {
            section_idx,
            from,
            len,
            to,
        };
        let label = if up { "Move Up" } else { "Move Down" };
        let sel = self.doc.selection;
        self.commit_tx(Transaction::new(label, vec![op]).with_selections(sel, sel));
    }
}

/// Leaves out what comes after an offset.
fn cut(runs: &mut Vec<Run>, at: usize) {
    let mut start = 0;
    runs.retain_mut(|run| {
        let from = start;
        start += run.logical_len();
        if start <= at {
            return true;
        }
        if let InlineKind::Text(text) = &mut run.content
            && from < at
            && text.is_char_boundary(at - from)
        {
            text.truncate(at - from);
            return true;
        }
        from < at
    });
}
