//! Makes the pages of the document hold what the pages of the PDF held.
//!
//! Text here is a little higher or wider now and then, so that the last line of a page would move
//! to a page of its own. Then the space between the paragraphs of that page gets smaller.
use std::collections::HashMap;
use std::sync::Arc;

use kata_layout::{LayoutConfig, LayoutEngine, LayoutPage};
use kata_model::{Block, Document, LineSpacing};
use kata_primitives::{NodeId, Twip};

use super::build::fonts;

/// Longer documents are not checked, because that would take too long.
const MAX_PAGES: usize = 2000;
const ROUNDS: usize = 5;
/// Each round lays out the whole document, so that long ones get only two.
const LONG: usize = 400;

/// How far down the page is filled.
fn filled(page: &LayoutPage) -> i64 {
    let lines = page.body_lines().map(|l| l.y.0 + l.line.height.0);
    let end = lines.max().unwrap_or(page.body_rect.y.0);
    i64::from(end - page.body_rect.y.0).max(20)
}

fn scaled(value: Twip, share: f64) -> Twip {
    Twip((f64::from(value.0) * share).floor() as i32)
}

struct Shrink {
    spaces: f64,
    lines: f64,
}

fn paragraphs<'a>(doc: &'a Document, blocks: &'a [Block]) -> impl Iterator<Item = NodeId> + 'a {
    blocks
        .iter()
        .filter_map(|b| match b {
            Block::Paragraph(id) => Some(*id),
            Block::Table(_) => None,
        })
        .filter(|id| doc.paragraphs.contains_key(id))
}

/// `starts` are the paragraphs that begin a page, with the number of that page in the PDF.
pub(super) fn fit(doc: &mut Document, starts: &[(usize, NodeId)], pages: usize) {
    if pages > MAX_PAGES || starts.is_empty() {
        return;
    }
    let blocks: Vec<Block> = doc.sections.iter().flat_map(|s| s.blocks.clone()).collect();
    let place = |id: NodeId| {
        let is_it = |b: &Block| match b {
            Block::Paragraph(p) => *p == id,
            Block::Table(t) => doc.tables.get(t).is_some_and(|t| {
                let first = t.rows.first().and_then(|r| r.cells.first());
                first.is_some_and(|c| c.blocks.first() == Some(&Block::Paragraph(id)))
            }),
        };
        blocks.iter().position(is_it)
    };
    // Page of the PDF, first paragraph and first block of each part that starts a page
    let parts: Vec<(usize, NodeId, usize)> = starts
        .iter()
        .filter_map(|(page, id)| Some((*page, *id, place(*id)?)))
        .collect();
    let mut engine = LayoutEngine::new(Arc::clone(fonts()), LayoutConfig::default());
    for _ in 0..if pages > LONG { 2 } else { ROUNDS } {
        let Ok(laid) = engine.layout_full(doc) else {
            return;
        };
        let mut first_page: HashMap<NodeId, usize> = HashMap::new();
        for page in &laid.pages {
            for line in page.body_lines() {
                first_page
                    .entry(line.line.para_id)
                    .or_insert(page.page_index);
            }
        }
        let mut changed = false;
        for (n, (page, id, from)) in parts.iter().enumerate() {
            let next = parts.get(n + 1);
            let (next_page, to) = next.map_or((pages, blocks.len()), |p| (p.0, p.2));
            let Some(start) = first_page.get(id).copied() else {
                continue;
            };
            let end = match next {
                Some(next) => first_page.get(&next.1).copied(),
                None => Some(laid.pages.len()),
            };
            let end = end.unwrap_or(start);
            let room = next_page.saturating_sub(*page).max(1);
            if end <= start + room || to <= *from {
                continue;
            }
            let extra = laid.pages.get(start + room..end).unwrap_or(&[]);
            let too_much: i64 = extra.iter().map(|p| filled(p)).sum::<i64>() + 30;
            let part = &blocks[*from..to];
            let shrink = measure(doc, part, too_much as f64);
            apply(doc, part, &shrink);
            changed = true;
        }
        if !changed {
            return;
        }
        doc.mark_all_dirty();
    }
}

fn measure(doc: &Document, part: &[Block], too_much: f64) -> Shrink {
    let (mut spaces, mut lines) = (0.0, 0.0);
    for block in part {
        if let Block::Table(id) = block
            && let Some(table) = doc.tables.get(id)
        {
            let heights = table.rows.iter().filter_map(|r| r.height);
            lines += heights.map(|h| f64::from(h.0)).sum::<f64>();
        }
    }
    for id in paragraphs(doc, part) {
        let paragraph = &doc.paragraphs[&id];
        let props = &paragraph.props;
        for space in [props.space_before, props.space_after] {
            spaces += space.map_or(0.0, |s| f64::from(s.0));
        }
        if let Some(LineSpacing::Exact(height)) = props.line_spacing
            && paragraph.runs.is_empty()
        {
            spaces += f64::from(height.0);
        }
        lines += 240.0 * (1.0 + paragraph.plain_text().len() as f64 / 90.0).floor();
    }
    let from_spaces = (too_much / spaces.max(1.0)).min(0.8);
    let rest = too_much - from_spaces * spaces;
    Shrink {
        spaces: 1.0 - from_spaces,
        lines: 1.0 - (rest.max(0.0) / lines.max(1.0)).clamp(0.0, 0.05),
    }
}

fn apply(doc: &mut Document, part: &[Block], shrink: &Shrink) {
    let ids: Vec<NodeId> = paragraphs(doc, part).collect();
    for id in ids {
        let Some(paragraph) = doc.paragraphs.get_mut(&id) else {
            continue;
        };
        let is_empty = paragraph.runs.is_empty();
        let props = &mut paragraph.props;
        for space in [&mut props.space_before, &mut props.space_after] {
            *space = space.map(|s| scaled(s, shrink.spaces));
        }
        let share = if is_empty {
            shrink.spaces
        } else {
            shrink.lines
        };
        if share < 1.0 {
            props.line_spacing = props.line_spacing.map(|spacing| match spacing {
                LineSpacing::Exact(h) => LineSpacing::Exact(scaled(h, share).max(Twip(20))),
                // Lines that are as high as the font wants them have to be told otherwise.
                LineSpacing::AtLeast(h) => LineSpacing::Exact(scaled(h, share)),
                other @ LineSpacing::Auto(_) => other,
            });
        }
    }
    if shrink.lines >= 1.0 {
        return;
    }
    // Tables take the most room on many pages.
    for block in part {
        let Block::Table(id) = block else {
            continue;
        };
        let mut inside = Vec::new();
        if let Some(table) = doc.tables.get_mut(id) {
            for row in &mut table.rows {
                row.height = row.height.map(|h| scaled(h, shrink.lines));
                for cell in &mut row.cells {
                    cell.margins.top = cell.margins.top.map(|m| scaled(m, 0.7));
                    inside.extend(cell.blocks.iter().filter_map(|b| match b {
                        Block::Paragraph(id) => Some(*id),
                        Block::Table(_) => None,
                    }));
                }
            }
        }
        for id in inside {
            if let Some(paragraph) = doc.paragraphs.get_mut(&id) {
                let props = &mut paragraph.props;
                props.space_before = props.space_before.map(|s| scaled(s, 0.7));
                props.space_after = props.space_after.map(|s| scaled(s, 0.7));
                props.line_spacing = props.line_spacing.map(|spacing| match spacing {
                    LineSpacing::Exact(h) | LineSpacing::AtLeast(h) => {
                        LineSpacing::Exact(scaled(h, shrink.lines).max(Twip(20)))
                    }
                    other @ LineSpacing::Auto(_) => other,
                });
            }
        }
    }
}
