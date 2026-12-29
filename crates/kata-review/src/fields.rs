use std::collections::BTreeMap;

use kata_model::{Block, Document, InlineKind, Paragraph};
use kata_primitives::NodeId;
use serde::{Deserialize, Serialize};

use crate::formula::{self, Cells, parse_number};

/// Entry extracted for an auto-updating Table of Contents (`TOC`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TocEntry {
    pub level: u8,
    pub text: String,
    pub para_id: NodeId,
    pub bookmark_name: Option<String>,
}

/// Scans all body sections and returns headings (`Heading1`..`Heading6`) in document order.
pub fn generate_toc_entries(doc: &Document) -> Vec<TocEntry> {
    let mut entries = Vec::new();
    for sec in &doc.sections {
        for blk in &sec.blocks {
            if let Block::Paragraph(pid) = blk
                && let Some(p) = doc.paragraph(*pid)
                && let Some(level) = heading_level_of(p)
            {
                let bookmark_name = doc
                    .bookmarks
                    .values()
                    .find(|b| b.start_para == *pid)
                    .map(|b| b.name.clone());
                entries.push(TocEntry {
                    level,
                    text: p.plain_text().trim().to_string(),
                    para_id: *pid,
                    bookmark_name,
                });
            }
        }
    }
    entries
}

fn heading_level_of(p: &Paragraph) -> Option<u8> {
    match p.props.style_id.as_deref()? {
        "Heading1" => Some(1),
        "Heading2" => Some(2),
        "Heading3" => Some(3),
        "Heading4" => Some(4),
        "Heading5" => Some(5),
        "Heading6" => Some(6),
        _ => None,
    }
}

/// Evaluates and refreshes dynamic fields across the document:
/// - `TOC`: formatted heading outline
/// - `REF <bookmark>`: text inside the referenced bookmark span
/// - `SEQ <label>`: auto-incrementing caption sequence counter (`Figure 1`, `Figure 2`, ...)
/// - `STYLEREF <style>`: latest paragraph text matching `<style>`
/// - Table formulas: `=SUM(ABOVE)`, `=SUM(LEFT)`, `=AVERAGE(ABOVE)`, `=COUNT(ABOVE)`
///
/// Returns the total number of field runs updated.
pub fn update_document_fields(doc: &mut Document) -> usize {
    let toc_entries = generate_toc_entries(doc);
    let toc_text: String = toc_entries
        .iter()
        .map(|e| {
            format!(
                "{}{}",
                "  ".repeat(usize::from(e.level.saturating_sub(1))),
                e.text
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    // Precompute bookmark text values for `REF <name>`
    let mut bookmark_texts: BTreeMap<String, String> = BTreeMap::new();
    for bm in doc.bookmarks.values() {
        if let Some(p) = doc.paragraph(bm.start_para) {
            let txt = p.plain_text();
            let slice = if bm.start_para == bm.end_para && bm.end_offset <= txt.len() {
                txt[bm.start_offset.min(bm.end_offset)..bm.end_offset].to_string()
            } else {
                txt
            };
            bookmark_texts.insert(bm.name.clone(), slice);
        }
    }

    let mut seq_counters: BTreeMap<String, u32> = BTreeMap::new();
    let mut last_style_text: BTreeMap<String, String> = BTreeMap::new();
    let mut updated = 0_usize;

    // Collect ordered body blocks to avoid overlapping mutable borrows
    let ordered_blocks: Vec<Block> = doc
        .sections
        .iter()
        .flat_map(|s| s.blocks.iter().copied())
        .collect();

    for blk in ordered_blocks {
        match blk {
            Block::Paragraph(pid) => {
                if let Some(p) = doc.paragraphs.get(&pid)
                    && let Some(sid) = &p.props.style_id
                {
                    last_style_text.insert(sid.clone(), p.plain_text());
                }
                updated += update_para_fields(
                    doc,
                    pid,
                    &toc_text,
                    &bookmark_texts,
                    &mut seq_counters,
                    &last_style_text,
                    None,
                );
            }
            Block::Table(tid) => {
                updated += update_table_fields(
                    doc,
                    tid,
                    &toc_text,
                    &bookmark_texts,
                    &mut seq_counters,
                    &last_style_text,
                );
            }
        }
    }

    updated
}

fn update_table_fields(
    doc: &mut Document,
    tid: NodeId,
    toc_text: &str,
    bookmark_texts: &BTreeMap<String, String>,
    seq_counters: &mut BTreeMap<String, u32>,
    last_style_text: &BTreeMap<String, String>,
) -> usize {
    let Some(tbl) = doc.tables.get(&tid).cloned() else {
        return 0;
    };
    let mut updated = 0_usize;

    // Extract numeric cell matrix for `=SUM(...)` / `=AVERAGE(...)` / `=COUNT(...)`
    let mut grid_nums: Vec<Vec<Option<f64>>> = Vec::with_capacity(tbl.rows.len());
    for row in &tbl.rows {
        let mut rnums = Vec::with_capacity(row.cells.len());
        for cell in &row.cells {
            let mut val = None;
            for blk in &cell.blocks {
                if let Block::Paragraph(pid) = blk
                    && let Some(p) = doc.paragraphs.get(pid)
                    && let Some(n) = parse_number(&p.visible_text())
                {
                    val = Some(n);
                    break;
                }
            }
            rnums.push(val);
        }
        grid_nums.push(rnums);
    }

    for (ri, row) in tbl.rows.iter().enumerate() {
        for (ci, cell) in row.cells.iter().enumerate() {
            for blk in &cell.blocks {
                match blk {
                    Block::Paragraph(pid) => {
                        updated += update_para_fields(
                            doc,
                            *pid,
                            toc_text,
                            bookmark_texts,
                            seq_counters,
                            last_style_text,
                            Some((&grid_nums, ri, ci)),
                        );
                    }
                    Block::Table(ntid) => {
                        updated += update_table_fields(
                            doc,
                            *ntid,
                            toc_text,
                            bookmark_texts,
                            seq_counters,
                            last_style_text,
                        );
                    }
                }
            }
        }
    }
    updated
}

type TableFormulaCtx<'a> = (&'a [Vec<Option<f64>>], usize, usize);

fn update_para_fields(
    doc: &mut Document,
    pid: NodeId,
    toc_text: &str,
    bookmark_texts: &BTreeMap<String, String>,
    seq_counters: &mut BTreeMap<String, u32>,
    last_style_text: &BTreeMap<String, String>,
    table_ctx: Option<TableFormulaCtx<'_>>,
) -> usize {
    let Some(p) = doc.paragraphs.get_mut(&pid) else {
        return 0;
    };
    let mut count = 0_usize;
    for run in &mut p.runs {
        if let InlineKind::Field {
            code,
            cached_result,
        } = &mut run.content
        {
            let trimmed = code.trim();
            let upper = trimmed.to_ascii_uppercase();
            let evaluated = if upper.starts_with("TOC") {
                Some(toc_text.to_string())
            } else if let Some(rest) = strip_prefix_ci(trimmed, "REF ") {
                let target = rest.split_whitespace().next().unwrap_or("");
                bookmark_texts.get(target).cloned()
            } else if let Some(rest) = strip_prefix_ci(trimmed, "SEQ ") {
                let label = rest
                    .split_whitespace()
                    .next()
                    .unwrap_or("Default")
                    .to_string();
                let entry = seq_counters.entry(label).or_insert(0);
                *entry += 1;
                Some(entry.to_string())
            } else if let Some(rest) = strip_prefix_ci(trimmed, "STYLEREF ") {
                let target = rest.trim().trim_matches('"');
                last_style_text.get(target).cloned()
            } else if trimmed.starts_with('=') {
                table_ctx.and_then(|(grid, ri, ci)| {
                    let cells = Cells {
                        grid,
                        row: ri,
                        col: ci,
                    };
                    formula::evaluate(trimmed, &cells)
                })
            } else {
                None
            };

            if let Some(new_val) = evaluated {
                *cached_result = new_val;
                count += 1;
            }
        }
    }
    count
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}
