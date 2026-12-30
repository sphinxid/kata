//! Moving around, formatting text and paragraphs, lists and styles.

use kata_model::{
    Block, BorderSpec, BorderStyle, CellBorders, ColorValue, DocOp, DocPos, Paragraph,
    ParagraphProps, ResolvedRunProps, RunProps, Selection, StyleDef, StyleKind, ToggleProp,
    Transaction, UnderlineStyle,
};
use kata_primitives::{CaretAffinity, Color, EighthPt, NodeId, PointTwip, StoryId, Twip};
use unicode_segmentation::UnicodeSegmentation;

use crate::controller::{AppController, RibbonCommand};
use crate::widgets::{CaseTransform, WidgetAction};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Motion {
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    ParagraphUp,
    ParagraphDown,
    DocumentStart,
    DocumentEnd,
    PageUp,
    PageDown,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Unit {
    Word,
    Sentence,
    Paragraph,
}

fn is_word(piece: &str) -> bool {
    piece.chars().any(char::is_alphanumeric)
}

/// The start of the word before `at`.
fn word_left(text: &str, at: usize) -> usize {
    let before = text[..at].split_word_bound_indices().rev();
    let mut found = 0;
    for (start, piece) in before {
        found = start;
        if !piece.trim().is_empty() {
            break;
        }
    }
    found
}

/// The start of the word after `at`.
fn word_right(text: &str, at: usize) -> usize {
    let mut passed = false;
    for (start, piece) in text[at..].split_word_bound_indices() {
        if passed && !piece.trim().is_empty() {
            return at + start;
        }
        passed = true;
    }
    text.len()
}

fn unit_around(text: &str, at: usize, unit: Unit) -> (usize, usize) {
    let pieces: Vec<(usize, &str)> = match unit {
        Unit::Paragraph => return (0, text.len()),
        Unit::Word => text.split_word_bound_indices().collect(),
        Unit::Sentence => text.split_sentence_bound_indices().collect(),
    };
    let holds = |(start, piece): &&(usize, &str)| at >= *start && at < start + piece.len();
    let mut found = pieces.iter().find(holds).or(pieces.last()).copied();
    if unit == Unit::Word && found.is_some_and(|(_, piece)| !is_word(piece)) {
        // Right behind a word still means that word.
        let before = pieces
            .iter()
            .find(|(start, piece)| start + piece.len() == at);
        found = before
            .filter(|(_, piece)| is_word(piece))
            .copied()
            .or(found);
    }
    found.map_or((at, at), |(start, piece)| (start, start + piece.len()))
}

impl AppController {
    /// The paragraphs the selection touches, in reading order.
    pub(crate) fn selected_paragraphs(&self) -> Vec<NodeId> {
        if !self.marked_ranges().is_empty() {
            let mut ids: Vec<NodeId> = self.marked_ranges().iter().map(|r| r.0).collect();
            ids.dedup();
            return ids;
        }
        let sel = self.doc.selection;
        let ids = self.doc.story_paragraph_ids(sel.head.paragraph);
        let place = |id| ids.iter().position(|&other| other == id);
        let (Some(a), Some(b)) = (place(sel.anchor.paragraph), place(sel.head.paragraph)) else {
            return vec![sel.head.paragraph];
        };
        let last = if a > b { sel.anchor } else { sel.head };
        let (from, mut to) = (a.min(b), a.max(b));
        // A selection up to the start of a paragraph leaves that paragraph alone.
        if to > from && last.byte_offset == 0 {
            to -= 1;
        }
        ids[from..=to].to_vec()
    }

    pub(crate) fn edit_paragraphs(
        &mut self,
        label: &str,
        mut edit: impl FnMut(&mut ParagraphProps),
    ) {
        let ops: Vec<DocOp> = self
            .selected_paragraphs()
            .into_iter()
            .filter_map(|para| {
                let before = &self.doc.paragraph(para)?.props;
                let mut props = before.clone();
                edit(&mut props);
                (props != *before).then_some(DocOp::SetParagraphProps { para, props })
            })
            .collect();
        if !ops.is_empty() {
            self.commit_tx(Transaction::new(label, ops));
        }
    }

    pub(super) fn toggle_text(
        &mut self,
        is_on: impl FnOnce(&ResolvedRunProps) -> bool,
        prop: impl FnOnce(&mut RunProps) -> &mut ToggleProp,
    ) {
        self.toggle_run_format(|cur, delta| {
            *prop(delta) = if is_on(cur) {
                ToggleProp::ForceOff
            } else {
                ToggleProp::ToggleOn
            };
        });
    }

    pub(super) fn set_underline(&mut self, style: UnderlineStyle) {
        self.toggle_run_format(|cur, delta| {
            delta.underline = Some(if cur.underline == style {
                UnderlineStyle::None
            } else {
                style
            });
        });
    }

    pub(super) fn set_underline_color(&mut self, color: Option<Color>) {
        self.toggle_run_format(|cur, delta| {
            delta.underline_color = Some(ColorValue::Rgb(color.unwrap_or(cur.color)));
            if cur.underline == UnderlineStyle::None {
                delta.underline = Some(UnderlineStyle::Single);
            }
        });
    }

    pub(super) fn change_character_spacing(&mut self, change: Twip) {
        self.toggle_run_format(|cur, delta| {
            delta.spacing = Some(if change == Twip::ZERO {
                change
            } else {
                cur.spacing + change
            });
        });
    }

    pub(super) fn set_default_font(&mut self) {
        let cur = self.active_resolved_run_props();
        let id = "Normal";
        let Some(mut style) = self.doc.styles.styles.get(id).cloned() else {
            return;
        };
        style.rpr.font = Some(kata_model::FontRef::Direct(cur.font_family.clone()));
        style.rpr.size = Some(cur.size);
        self.commit_tx(Transaction::new(
            "Default Font",
            vec![DocOp::UpsertStyle {
                style: Box::new(style),
            }],
        ));
        let size = f32::from(cur.size.0) / 2.0;
        self.say(format!(
            "The default font is now {} {size}",
            cur.font_family
        ));
    }

    pub(super) fn next_case(&mut self) {
        let sel = self.doc.selection;
        if sel.is_collapsed() {
            self.select_around(Unit::Word);
        }
        let text = kata_io::selected_text(&self.doc, self.doc.selection);
        let next = if text == text.to_uppercase() {
            CaseTransform::Lower
        } else if text == text.to_lowercase() {
            CaseTransform::CapitalizeWords
        } else {
            CaseTransform::Upper
        };
        self.dispatch_widget_action(WidgetAction::ChangeCase(next), 0.0, 0.0);
    }

    pub(super) fn paste_as(&mut self, mode: kata_io::PasteMode) {
        self.handle_ribbon_command(RibbonCommand::Paste(mode));
    }

    // --- Moving and selecting ---

    pub(super) fn move_caret(&mut self, motion: Motion, extend: bool) {
        let head = self.doc.selection.head;
        self.preferred_caret_x = None;
        if matches!(motion, Motion::PageUp | Motion::PageDown) {
            self.move_by_page(motion == Motion::PageDown, extend);
            return;
        }
        let ids = self.doc.story_paragraph_ids(head.paragraph);
        let place = ids.iter().position(|id| *id == head.paragraph);
        let len = |id: NodeId| self.doc.paragraph(id).map_or(0, Paragraph::logical_len);
        let text = self
            .doc
            .paragraph(head.paragraph)
            .map(Paragraph::plain_text)
            .unwrap_or_default();
        let at = head.byte_offset.min(text.len());
        let previous = place.and_then(|i| i.checked_sub(1)).map(|i| ids[i]);
        let next = place.and_then(|i| ids.get(i + 1)).copied();
        let pos = match motion {
            Motion::WordLeft if at > 0 => DocPos::body(head.paragraph, word_left(&text, at)),
            Motion::WordLeft => previous.map_or(head, |id| DocPos::body(id, len(id))),
            Motion::WordRight if at < text.len() => {
                DocPos::body(head.paragraph, word_right(&text, at))
            }
            Motion::WordRight => next.map_or(head, |id| DocPos::body(id, 0)),
            Motion::ParagraphUp if at > 0 => DocPos::body(head.paragraph, 0),
            Motion::ParagraphUp => previous.map_or(head, |id| DocPos::body(id, 0)),
            Motion::ParagraphDown => next.map_or(DocPos::body(head.paragraph, text.len()), |id| {
                DocPos::body(id, 0)
            }),
            Motion::DocumentStart => DocPos::body(self.doc.first_paragraph_id(), 0),
            Motion::DocumentEnd => ids.last().map_or(head, |id| DocPos::body(*id, len(*id))),
            Motion::LineStart | Motion::LineEnd => {
                let (start, end) = self.line_around(head).unwrap_or((0, text.len()));
                let is_start = motion == Motion::LineStart;
                DocPos {
                    story: StoryId::Body,
                    paragraph: head.paragraph,
                    byte_offset: if is_start { start } else { end },
                    affinity: if is_start {
                        CaretAffinity::Downstream
                    } else {
                        CaretAffinity::Upstream
                    },
                }
            }
            Motion::PageUp | Motion::PageDown => head,
        };
        self.update_selection_head(pos, extend);
        if matches!(motion, Motion::LineStart | Motion::LineEnd) {
            self.step_out_at(motion == Motion::LineEnd);
        }
    }

    /// First and last position on the line that shows `pos`.
    fn line_around(&self, pos: DocPos) -> Option<(usize, usize)> {
        let mut lines = self
            .layout
            .pages
            .iter()
            .flat_map(|page| page.editable_lines().chain(page.margin_lines()))
            .map(|placed| &placed.line)
            .filter(|line| line.para_id == pos.paragraph)
            .filter(|line| (line.byte_start..=line.byte_end).contains(&pos.byte_offset));
        let line = match pos.affinity {
            CaretAffinity::Upstream => lines.next(),
            // Between two lines the caret shows at the start of the second.
            CaretAffinity::Downstream => lines.last(),
        }?;
        let mut end = line.byte_end;
        if line.ended_with_soft_break || line.ended_with_page_break {
            end = end.saturating_sub(1).max(line.byte_start);
        }
        Some((line.byte_start, end))
    }

    fn move_by_page(&mut self, down: bool, extend: bool) {
        let head = self.doc.selection.head;
        let Some((index, caret)) = self.caret_place(head) else {
            return;
        };
        let dpi = self.effective_dpi();
        let step = (self.active_part().canvas.h - 40.0).max(120.0);
        let spots = self.spots().pages;
        let from = spots[index][1] + caret.y.to_px_f32(dpi);
        let to = if down { from + step } else { from - step };
        // In rows of pages it goes on in the same column.
        let x = spots[index][0] + caret.x.to_px_f32(dpi);
        let off = |[left, _, w, _]: &[f32; 4]| (left - x).max(x - left - w).max(0.0);
        let mut page = index;
        for (n, spot) in spots.iter().enumerate() {
            let starts = spot[1] <= to || n == 0;
            if starts && (spot[1] > spots[page][1] || !down || n >= index) {
                let nearer = off(spot) <= off(&spots[page]);
                if spots[page][1] > to || spot[1] > spots[page][1] || nearer {
                    page = n;
                }
            }
        }
        let height = self.layout.pages[page].height;
        let y = Twip::from_px_f32(to - spots[page][1], dpi);
        let point = PointTwip {
            x: caret.x,
            y: Twip(y.0.clamp(0, height.0)),
        };
        if let Some(pos) = self.layout.hit_test(page, point) {
            let scroll = self.scroll_y_px + (to - from);
            self.update_selection_head(pos, extend);
            self.scroll_y_px = scroll.max(0.0);
            self.clamp_scroll();
            self.ensure_caret_visible();
        }
    }

    pub(super) fn delete_word(&mut self, forward: bool) {
        let sel = self.doc.selection;
        if sel.is_collapsed() {
            let motion = if forward {
                Motion::WordRight
            } else {
                Motion::WordLeft
            };
            self.move_caret(motion, true);
            if self.doc.selection.head.paragraph != sel.head.paragraph {
                // At the edge of a paragraph this is the plain key.
                self.doc.selection = sel;
            }
        }
        if forward {
            self.handle_delete();
        } else {
            self.handle_backspace(0);
        }
    }

    pub(super) fn select_around(&mut self, unit: Unit) {
        let head = self.doc.selection.head;
        let Some(text) = self
            .doc
            .paragraph(head.paragraph)
            .map(Paragraph::plain_text)
        else {
            return;
        };
        let (start, end) = unit_around(&text, head.byte_offset, unit);
        self.pending_run_props = None;
        self.doc.selection = Selection {
            anchor: DocPos::body(head.paragraph, start),
            head: DocPos::body(head.paragraph, end),
        };
    }

    /// F8: first turns on extending, then takes a word, a sentence, the paragraph and everything.
    pub(super) fn extend_selection(&mut self) {
        if !self.extending {
            self.extending = true;
            self.say("Extending the selection. Move the cursor, or press F8 again. Esc stops.");
            return;
        }
        let before = self.doc.selection;
        let size = |s: Selection| {
            (s.anchor.paragraph == s.head.paragraph)
                .then(|| s.anchor.byte_offset.abs_diff(s.head.byte_offset))
        };
        for unit in [Unit::Word, Unit::Sentence, Unit::Paragraph] {
            self.doc.selection = Selection::caret(before.anchor);
            self.select_around(unit);
            if size(self.doc.selection) > size(before) && size(before).is_some() {
                return;
            }
        }
        self.handle_ribbon_command(RibbonCommand::SelectAll);
    }

    // --- Paragraphs ---

    pub(super) fn change_hanging_indent(&mut self, change: Twip) {
        self.edit_paragraphs("Hanging Indent", |p| {
            let left = p.indent_left.unwrap_or_default();
            let first = p.first_line_indent.unwrap_or_default();
            let new_left = (left + change).max_zero();
            p.indent_left = Some(new_left);
            p.first_line_indent = Some((first - (new_left - left)).max(-new_left).min(Twip::ZERO));
        });
    }

    pub(super) fn toggle_space_before(&mut self) {
        let first = self.selected_paragraphs()[0];
        let on = self
            .doc
            .resolve_paragraph_props(first)
            .is_some_and(|p| p.space_before > Twip::ZERO);
        let space = if on { Twip::ZERO } else { Twip(240) };
        self.edit_paragraphs("Space Before", |p| p.space_before = Some(space));
    }

    pub(super) fn insert_horizontal_line(&mut self) {
        self.edit_paragraphs("Horizontal Line", |p| {
            let line = BorderSpec {
                style: BorderStyle::Single,
                width: EighthPt(6),
                color: ColorValue::Auto,
                space_pt: 1,
            };
            p.borders.get_or_insert_with(CellBorders::default).bottom = Some(line);
        });
    }

    /// The list the paragraph at the cursor is in, and the paragraphs from there on.
    fn list_from_here(&self) -> Option<(kata_model::ListRef, Vec<NodeId>, Vec<NodeId>)> {
        let start = *self.selected_paragraphs().first()?;
        let list = self.doc.resolve_paragraph_props(start)?.list_ref?;
        let ids = self.doc.story_paragraph_ids(start);
        let at = ids.iter().position(|id| *id == start)?;
        let same = |id: &&NodeId| {
            let props = self.doc.resolve_paragraph_props(**id);
            props
                .and_then(|p| p.list_ref)
                .is_some_and(|l| l.num_id == list.num_id)
        };
        let rest = ids[at..].iter().filter(same).copied().collect();
        Some((list, ids[..at].to_vec(), rest))
    }

    fn use_number_list(&mut self, label: &str, mut ops: Vec<DocOp>, paras: &[NodeId], num_id: u32) {
        for &para in paras {
            let Some(p) = self.doc.paragraph(para) else {
                continue;
            };
            let mut props = p.props.clone();
            let ilvl = self
                .doc
                .resolve_paragraph_props(para)
                .and_then(|r| r.list_ref)
                .map_or(0, |l| l.ilvl);
            props.list_ref = Some(kata_model::ListRef { num_id, ilvl });
            ops.push(DocOp::SetParagraphProps { para, props });
        }
        self.commit_tx(Transaction::new(label, ops));
    }

    pub(super) fn restart_numbering(&mut self) {
        self.restart_numbering_at(1);
    }

    pub(crate) fn restart_numbering_at(&mut self, value: u32) {
        let Some((list, _, rest)) = self.list_from_here() else {
            self.say("Put the cursor in a numbered list first");
            return;
        };
        let mut numbering = self.doc.numbering.clone();
        let num_id = numbering.create_restarted_num(list.num_id, list.ilvl, value);
        let ops = vec![DocOp::SetNumberingRegistry { numbering }];
        self.use_number_list("Restart Numbering", ops, &rest, num_id);
    }

    pub(super) fn continue_numbering(&mut self) {
        let Some((list, before, rest)) = self.list_from_here() else {
            self.say("Put the cursor in a numbered list first");
            return;
        };
        let kind = |num_id| {
            self.doc
                .numbering
                .nums
                .get(&num_id)
                .map(|n| n.abstract_num_id)
        };
        let previous = before.iter().rev().find_map(|id| {
            let other = self.doc.resolve_paragraph_props(*id)?.list_ref?;
            let fits = other.num_id != list.num_id && kind(other.num_id) == kind(list.num_id);
            fits.then_some(other.num_id)
        });
        match previous {
            Some(num_id) => self.use_number_list("Continue Numbering", Vec::new(), &rest, num_id),
            None => self.say("There is no earlier list to go on from"),
        }
    }

    /// Moves headings and list items one level up or down; text becomes a heading.
    pub(super) fn change_level(&mut self, change: i8) {
        let styles = self.doc.styles.styles.clone();
        self.edit_paragraphs("Change Level", |p| {
            if let Some(list) = &mut p.list_ref {
                list.ilvl = list.ilvl.saturating_add_signed(change).min(8);
                return;
            }
            let style = p.style_id.as_deref().unwrap_or("Normal");
            let level = style
                .strip_prefix("Heading")
                .and_then(|n| n.parse::<u8>().ok());
            let new = match level {
                Some(n) => n.saturating_add_signed(change).max(1),
                None if change < 0 => 1,
                None => 2,
            };
            let id = format!("Heading{new}");
            if styles.contains_key(&id) {
                p.style_id = Some(id);
            }
        });
    }

    pub(super) fn make_body_text(&mut self) {
        self.edit_paragraphs("Body Text", |p| {
            p.style_id = Some("Normal".into());
            p.outline_level = None;
            p.list_ref = None;
        });
    }

    pub(super) fn move_paragraphs(&mut self, up: bool) {
        let paras = self.selected_paragraphs();
        let places: Option<Vec<_>> = paras
            .iter()
            .map(|id| self.doc.find_paragraph_location(*id))
            .collect();
        let Some(places) = places else {
            self.say("Paragraphs inside tables stay in their cell");
            return;
        };
        let (section_idx, first) = places[0];
        let last = first + places.len() - 1;
        if places.last() != Some(&(section_idx, last)) {
            self.say("Select paragraphs without a table or section break between them");
            return;
        }
        // The neighbour moves to the other side, which leaves the selection as it is.
        let blocks = &self.doc.sections[section_idx].blocks;
        let (from, to) = if up {
            (first.checked_sub(1), last)
        } else {
            (Some(last + 1), first)
        };
        let Some((from, block)) = from.and_then(|i| Some((i, *blocks.get(i)?))) else {
            return;
        };
        let Block::Paragraph(id) = block else {
            self.say("Move the table instead: paragraphs cannot jump over it");
            return;
        };
        let Some(paragraph) = self.doc.paragraph(id).cloned() else {
            return;
        };
        let marks: Vec<_> = self
            .doc
            .bookmarks
            .values()
            .filter(|b| b.start_para == id || b.end_para == id)
            .cloned()
            .collect();
        let mut ops = vec![
            DocOp::DeleteParagraph {
                section_idx,
                block_idx: from,
            },
            DocOp::InsertParagraph {
                section_idx,
                block_idx: to,
                paragraph,
            },
        ];
        // Deleting a paragraph drops the bookmarks in it.
        let keep = marks
            .iter()
            .cloned()
            .map(|bookmark| DocOp::UpsertBookmark { bookmark });
        ops.extend(keep);
        for (i, mark) in marks.iter().enumerate() {
            ops.insert(i, DocOp::RemoveBookmark { id: mark.id });
        }
        let sel = self.doc.selection;
        self.commit_tx(
            Transaction::new("Move Paragraph", ops)
                .untracked()
                .with_selections(sel, sel),
        );
    }

    // --- Styles ---

    pub(crate) fn formatting_here(&self) -> Option<(ParagraphProps, RunProps)> {
        let head = self.doc.selection.head;
        let p = self.doc.paragraph(head.paragraph)?;
        let mut run = p.run_props_at(head.byte_offset);
        run.char_style = None;
        Some((p.props.clone(), run))
    }

    /// Gives the paragraph a style and removes the settings the style now has.
    fn style_ops(&self, style: StyleDef) -> Vec<DocOp> {
        let para = self.doc.selection.head.paragraph;
        let end = self.doc.paragraph(para).map_or(0, Paragraph::logical_len);
        let list_ref = self.doc.paragraph(para).and_then(|p| p.props.list_ref);
        let props = ParagraphProps {
            style_id: Some(style.id.clone()),
            list_ref,
            ..ParagraphProps::default()
        };
        let mut ops = vec![
            DocOp::UpsertStyle {
                style: Box::new(style),
            },
            DocOp::SetParagraphProps { para, props },
        ];
        if end > 0 {
            let start = 0;
            ops.push(DocOp::ClearDirectRunFormat { para, start, end });
        }
        ops
    }

    pub(crate) fn create_style(&mut self, name: &str) {
        let taken = |s: &StyleDef| s.name.eq_ignore_ascii_case(name);
        if self.doc.styles.styles.values().any(taken) {
            self.say(format!("There already is a style called {name}"));
            return;
        }
        let Some((mut ppr, rpr)) = self.formatting_here() else {
            return;
        };
        let mut id: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
        if id.is_empty() {
            id.push_str("Style");
        }
        while self.doc.styles.styles.contains_key(&id) {
            id.push('1');
        }
        let based_on = ppr.style_id.take().or_else(|| Some("Normal".into()));
        ppr.list_ref = None;
        let style = StyleDef {
            id: id.clone(),
            name: name.to_string(),
            kind: StyleKind::Paragraph,
            based_on,
            next: Some(id),
            linked_style: None,
            is_default: false,
            ppr,
            rpr,
            ..StyleDef::default()
        };
        let ops = self.style_ops(style);
        self.commit_tx(Transaction::new("Create Style", ops));
        self.say(format!("Created the style {name}"));
    }

    pub(super) fn update_style_to_match(&mut self) {
        let Some((mut ppr, rpr)) = self.formatting_here() else {
            return;
        };
        let id = ppr.style_id.take().unwrap_or_else(|| "Normal".into());
        ppr.list_ref = None;
        let Some(mut style) = self.doc.styles.styles.get(&id).cloned() else {
            return;
        };
        style.ppr.apply_delta(&ppr);
        style.rpr.apply_delta(&rpr);
        let name = style.name.clone();
        let ops = self.style_ops(style);
        self.commit_tx(Transaction::new("Update Style", ops));
        self.say(format!("{name} now looks like the selection"));
    }

    pub(super) fn delete_style(&mut self) {
        let para = self.doc.selection.head.paragraph;
        let id = self
            .doc
            .paragraph(para)
            .and_then(|p| p.props.style_id.clone());
        match self.remove_style(&id.unwrap_or_else(|| "Normal".into())) {
            Ok(name) => self.say(format!("Deleted the style {name}")),
            Err(why) => self.say(why),
        }
    }

    /// Text in the style falls back to Normal. Returns the name of the style.
    pub(crate) fn remove_style(&mut self, id: &str) -> Result<String, String> {
        let builtin = kata_model::StyleRegistry::with_word_defaults();
        if builtin.styles.contains_key(id) {
            return Err("Built-in styles cannot be deleted".into());
        }
        let Some(style) = self.doc.styles.styles.get(id) else {
            return Err("This style is not in the document".into());
        };
        let (id, name) = (id.to_string(), style.name.clone());
        let mut ops = Vec::new();
        for (&para, p) in &self.doc.paragraphs {
            if p.props.style_id.as_ref() == Some(&id) {
                let mut props = p.props.clone();
                props.style_id = Some("Normal".into());
                ops.push(DocOp::SetParagraphProps { para, props });
            }
            if p.runs
                .iter()
                .any(|r| r.props.char_style.as_ref() == Some(&id))
            {
                let mut runs = p.runs.clone();
                for run in &mut runs {
                    if run.props.char_style.as_ref() == Some(&id) {
                        run.props.char_style = None;
                    }
                }
                ops.push(DocOp::ReplaceRuns { para, runs });
            }
        }
        for style in self.doc.styles.styles.values() {
            if style.based_on.as_ref() == Some(&id) || style.next.as_ref() == Some(&id) {
                let mut style = style.clone();
                if style.id == id {
                    continue;
                }
                style.based_on = style.based_on.filter(|s| *s != id);
                style.next = style.next.filter(|s| *s != id);
                ops.push(DocOp::UpsertStyle {
                    style: Box::new(style),
                });
            }
        }
        ops.push(DocOp::RemoveStyle {
            style_id: id.clone(),
        });
        self.commit_tx(Transaction::new("Delete Style", ops));
        Ok(name)
    }
}
