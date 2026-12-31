//! Headers and footers: their paragraphs, tables and frames.

use std::collections::BTreeMap;
use std::sync::Arc;

use kata_model::{Block, Document, ListCounterEvaluator, Paragraph, SectionProps};
use kata_primitives::{RectTwip, Twip};

use crate::fonts::FontDatabase;
use crate::paginator::{PlacedLine, PlacedTable, with_page_texts};
use crate::paragraph::{FieldEvalContext, LaidOutParagraph, ParagraphLayouter};
use crate::table::{PlacedTableSlice, TableLayouter};

/// What fields show on a page.
#[derive(Copy, Clone, Default)]
pub struct PageFields<'a> {
    pub ctx: FieldEvalContext,
    /// Results of fields that depend on the text of the page.
    pub(crate) texts: Option<&'a BTreeMap<String, String>>,
}

/// A header or footer on its page.
pub(crate) struct Margin {
    pub lines: Vec<PlacedLine>,
    pub tables: Vec<PlacedTable>,
    pub rect: Option<RectTwip>,
    /// Where the text of the page starts or ends.
    pub edge: Twip,
}

struct Story<'a> {
    doc: &'a Document,
    fonts: &'a FontDatabase,
    fields: PageFields<'a>,
    section: &'a SectionProps,
    left: Twip,
    width: Twip,
    lines: Vec<PlacedLine>,
    tables: Vec<PlacedTable>,
    height: Twip,
}

/// The setting of a frame as it is in the file.
fn frame_of(paragraph: &Paragraph) -> Option<&str> {
    let mut extras = paragraph.props.extras.iter();
    let found = extras.find(|(name, _)| name.ends_with("framePr"));
    found.map(|(_, setting)| setting.as_str())
}

/// Where a frame stands: the numbers and words of its setting.
fn frame_settings(paragraph: &Paragraph) -> Option<BTreeMap<&str, &str>> {
    let mut rest = frame_of(paragraph)?;
    let mut out = BTreeMap::new();
    while let Some((name, after)) = rest.split_once("=\"") {
        let (value, after) = after.split_once('"')?;
        out.insert(name.trim().trim_start_matches("w:"), value);
        rest = after;
    }
    Some(out)
}

impl Story<'_> {
    fn paragraph(
        &self,
        paragraph: &Paragraph,
        width: Twip,
        lists: &mut ListCounterEvaluator,
    ) -> LaidOutParagraph {
        let doc = self.doc;
        let list = doc
            .resolve_paragraph_props(paragraph.id)
            .and_then(|p| p.list_ref);
        let marker = list.and_then(|list| lists.next_marker(&doc.numbering, list));
        ParagraphLayouter::layout_paragraph_full(
            doc,
            &with_page_texts(paragraph, self.fields.texts),
            self.fonts,
            width,
            doc.settings.default_tab_stop,
            marker,
            &[],
            Twip::ZERO,
            self.fields.ctx,
        )
    }

    fn add_all(&mut self, blocks: &[Block]) {
        let doc = self.doc;
        let mut lists = ListCounterEvaluator::new();
        let mut space_after = Twip::ZERO;
        let mut style_above = None;
        let mut n = 0;
        while let Some(block) = blocks.get(n) {
            n += 1;
            match block {
                Block::Paragraph(id) => {
                    let Some(paragraph) = doc.paragraph(*id) else {
                        continue;
                    };
                    if let Some(frame) = frame_settings(paragraph) {
                        let mut all = vec![paragraph];
                        while let Some(Block::Paragraph(id)) = blocks.get(n)
                            && let Some(next) = doc.paragraph(*id)
                            && frame_of(next) == frame_of(paragraph)
                        {
                            all.push(next);
                            n += 1;
                        }
                        self.add_frame(&all, &frame, &mut lists);
                        continue;
                    }
                    let laid = self.paragraph(paragraph, self.width, &mut lists);
                    let props = &laid.resolved_ppr;
                    let style = &paragraph.props.style_id;
                    if !(props.contextual_spacing && style_above == Some(style)) {
                        self.height += space_after.max(props.space_before);
                    }
                    space_after = props.space_after;
                    style_above = Some(style);
                    for line in laid.lines {
                        let height = line.height;
                        self.lines.push(PlacedLine {
                            x: self.left,
                            y: self.height,
                            line,
                        });
                        self.height += height;
                    }
                }
                Block::Table(id) => {
                    let Some(table) = doc.tables.get(id) else {
                        continue;
                    };
                    self.height += std::mem::take(&mut space_after);
                    style_above = None;
                    let laid = Arc::new(TableLayouter::layout_table_with_lists(
                        doc,
                        table,
                        self.fonts,
                        self.width,
                        0,
                        &mut lists,
                        self.fields,
                    ));
                    let height = laid.height();
                    let slice = PlacedTableSlice {
                        table_id: laid.table_id,
                        x: self.left + laid.indent,
                        y: self.height,
                        width: laid.total_width,
                        height,
                        row_indices: (0..laid.rows.len()).collect(),
                        col_widths: laid.col_widths.clone(),
                        row_heights: laid.rows.iter().map(|r| r.height).collect(),
                        repeated_header_rows: 0,
                        is_continuation: false,
                        cells: Vec::new(),
                        bare: Vec::new(),
                    };
                    self.tables.push((slice, laid));
                    self.height += height;
                }
            }
        }
        self.height += space_after;
    }

    /// Paragraphs that stand on their own, such as a page number at the right. The others go on as
    /// if they were not there.
    fn add_frame(
        &mut self,
        paragraphs: &[&Paragraph],
        frame: &BTreeMap<&str, &str>,
        lists: &mut ListCounterEvaluator,
    ) {
        let number = |name: &str| frame.get(name).and_then(|n| n.parse().ok()).map(Twip);
        let own = number("w").filter(|w| *w > Twip::ZERO);
        let mut laid: Vec<LaidOutParagraph> = paragraphs
            .iter()
            .map(|p| self.paragraph(p, own.unwrap_or(self.width), lists))
            .collect();
        let lines = || laid.iter().flat_map(|p| &p.lines);
        let width = own.unwrap_or_else(|| {
            let widest = lines().map(|l| l.content_width).max();
            widest.unwrap_or(Twip::ZERO).max(Twip(20))
        });
        if own.is_none() && lines().count() == paragraphs.len() {
            // As wide as its text, which is then not aligned in it.
            laid = paragraphs
                .iter()
                .map(|p| self.paragraph(p, width + Twip(20), lists))
                .collect();
        }
        let (left, room) = if frame.get("hAnchor") == Some(&"page") {
            (Twip::ZERO, self.section.page_width)
        } else {
            (self.left, self.width)
        };
        let free = room - width;
        let x = match frame.get("xAlign").copied() {
            Some("center") => left + Twip(free.0 / 2),
            Some("right" | "outside") => left + free,
            Some(_) => left,
            None => left + number("x").unwrap_or(Twip::ZERO),
        };
        // Only distances from the text can be told here.
        let below = frame.get("vAnchor").is_none_or(|a| *a == "text");
        let down = number("y").filter(|_| below).unwrap_or(Twip::ZERO);
        let mut y = self.height + down;
        for line in laid.into_iter().flat_map(|p| p.lines) {
            let height = line.height;
            self.lines.push(PlacedLine { x, y, line });
            y += height;
        }
    }

    fn placed(mut self, top: Twip, edge: Twip) -> Margin {
        self.lines.iter_mut().for_each(|l| l.y += top);
        self.tables.iter_mut().for_each(|(slice, _)| slice.y += top);
        Margin {
            lines: self.lines,
            tables: self.tables,
            rect: Some(RectTwip::new(self.left, top, self.width, self.height)),
            edge,
        }
    }
}

fn story<'a>(
    doc: &'a Document,
    fonts: &'a FontDatabase,
    section: &'a SectionProps,
    fields: PageFields<'a>,
    blocks: &[Block],
) -> Story<'a> {
    let mut story = Story {
        doc,
        fonts,
        fields,
        section,
        left: section.margin_left + section.gutter,
        width: section.content_width().max(Twip(120)),
        lines: Vec::new(),
        tables: Vec::new(),
        height: Twip::ZERO,
    };
    story.add_all(blocks);
    story
}

fn nothing(edge: Twip) -> Margin {
    Margin {
        lines: Vec::new(),
        tables: Vec::new(),
        rect: None,
        edge,
    }
}

/// Which of the three stories a page shows.
fn chosen(
    section: &SectionProps,
    is_first: bool,
    page_number: u32,
    [usual, first, even]: [Option<u32>; 3],
) -> Option<u32> {
    if section.different_first_page && is_first {
        first
    } else if section.different_odd_even && page_number.is_multiple_of(2) {
        even.or(usual)
    } else {
        usual
    }
}

/// The header of a page. One that is higher than the margin pushes the text down (`TC-LAY-010`).
pub(crate) fn page_header<'a>(
    doc: &'a Document,
    fonts: &'a FontDatabase,
    section: &'a SectionProps,
    is_first: bool,
    fields: PageFields<'a>,
) -> Margin {
    let all = [
        section.header_default,
        section.header_first,
        section.header_even,
    ];
    let id = chosen(section, is_first, fields.ctx.page_number, all);
    let Some(header) = id.and_then(|id| doc.headers.get(&id)) else {
        return nothing(section.margin_top);
    };
    let story = story(doc, fonts, section, fields, &header.blocks);
    let top = section.header_distance;
    let edge = section.margin_top.max(top + story.height + Twip(120));
    story.placed(top, edge)
}

/// The footer of a page, whose last line is above its distance from the edge of the paper.
pub(crate) fn page_footer<'a>(
    doc: &'a Document,
    fonts: &'a FontDatabase,
    section: &'a SectionProps,
    is_first: bool,
    fields: PageFields<'a>,
) -> Margin {
    let all = [
        section.footer_default,
        section.footer_first,
        section.footer_even,
    ];
    let bottom = section.page_height - section.margin_bottom;
    let id = chosen(section, is_first, fields.ctx.page_number, all);
    let Some(footer) = id.and_then(|id| doc.footers.get(&id)) else {
        return nothing(bottom);
    };
    let story = story(doc, fonts, section, fields, &footer.blocks);
    let top = section.page_height - section.footer_distance - story.height;
    let top = top.max(section.margin_top + Twip(240));
    story.placed(top, bottom.min(top - Twip(120)))
}
