//! Tables: selecting, sizing, sorting, splitting, and turning them into text and back.

use std::cmp::Ordering;

use kata_model::{
    Block, CellBorders, CellMargins, DocOp, DocPos, InlineKind, Paragraph, ParagraphProps, Run,
    RunProps, Selection, Table, TableAutoFit, TableCell, TableRow, Transaction, VMerge,
};
use kata_primitives::{NodeId, Twip};

use super::TablePart;
use crate::controller::AppController;
use crate::object_geometry::parse_length;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Cell,
    Row,
    Table,
}

fn cells(table: &Table) -> impl Iterator<Item = &TableCell> {
    table.rows.iter().flat_map(|r| &r.cells)
}

fn has_nested(table: &Table) -> bool {
    cells(table).any(|c| c.blocks.iter().any(|b| matches!(b, Block::Table(_))))
}

/// The columns of the grid a cell covers.
fn columns_of(row: &TableRow, cell: usize) -> std::ops::Range<usize> {
    let start: usize = row.cells[..cell]
        .iter()
        .map(|c| usize::from(c.grid_span))
        .sum();
    start..start + usize::from(row.cells[cell].grid_span)
}

/// Makes the widths of the cells agree with the grid.
fn fit_cells(table: &mut Table) {
    let grid = table.grid_cols.clone();
    for row in &mut table.rows {
        for i in 0..row.cells.len() {
            let columns = columns_of(row, i);
            let width: i32 = columns.filter_map(|c| grid.get(c)).map(|w| w.0).sum();
            if width > 0 {
                row.cells[i].width = Some(Twip(width));
                row.cells[i].width_pct = None;
            }
        }
    }
}

/// Numbers sort by value and before words, as in Word.
fn compare(a: &str, b: &str) -> Ordering {
    let number = |s: &str| {
        let plain: String = s
            .chars()
            .filter(|c| !matches!(c, ',' | '$' | '€' | '£' | '%' | ' '))
            .collect();
        plain.parse::<f64>().ok()
    };
    match (number(a), number(b)) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => a.to_lowercase().cmp(&b.to_lowercase()),
    }
}

/// Splits a paragraph at `separator` into pieces with their formatting and links.
fn split_at(p: &Paragraph, separator: char) -> Vec<Paragraph> {
    let mut ranges = Vec::new();
    let mut start = 0;
    for (i, c) in p.plain_text().char_indices() {
        if c == separator {
            ranges.push(start..i);
            start = i + c.len_utf8();
        }
    }
    ranges.push(start..p.logical_len());
    ranges
        .into_iter()
        .map(|range| {
            let mut piece = Paragraph::new(p.id, p.props.clone());
            let mut at = 0;
            for run in &p.runs {
                let (from, to) = (at, at + run.logical_len());
                at = to;
                let (lo, hi) = (range.start.max(from), range.end.min(to));
                if lo >= hi {
                    continue;
                }
                let mut run = run.clone();
                if let InlineKind::Text(text) = &mut run.content {
                    *text = text[lo - from..hi - from].to_string();
                }
                piece.runs.push(run);
            }
            for link in &p.hyperlinks {
                if link.start_offset >= range.start && link.end_offset <= range.end {
                    let mut link = link.clone();
                    link.start_offset -= range.start;
                    link.end_offset -= range.start;
                    piece.hyperlinks.push(link);
                }
            }
            piece
        })
        .collect()
}

impl AppController {
    /// The table at the cursor with the row and cell, or a message that there is none.
    fn table_here(&mut self) -> Option<(NodeId, usize, usize)> {
        let found = self.find_containing_table(self.doc.selection.head.paragraph);
        if found.is_none() {
            self.say("Put the cursor in a table first");
        }
        found
    }

    pub(super) fn select_in_table(&mut self, part: Part) {
        let Some((id, row, cell)) = self.table_here() else {
            return;
        };
        let table = &self.doc.tables[&id];
        let last_cell = table.rows[row].cells.len() - 1;
        let last_row = table.rows.len() - 1;
        let ((r0, c0), (r1, c1)) = match part {
            Part::Cell => ((row, cell), (row, cell)),
            Part::Row => ((row, 0), (row, last_cell)),
            Part::Table => ((0, 0), (last_row, table.rows[last_row].cells.len() - 1)),
        };
        let first = table.rows[r0].cells[c0]
            .blocks
            .iter()
            .find_map(paragraph_of);
        let last = table.rows[r1].cells[c1]
            .blocks
            .iter()
            .rev()
            .find_map(paragraph_of);
        if let (Some(first), Some(last)) = (first, last) {
            let end = self.doc.paragraph(last).map_or(0, Paragraph::logical_len);
            self.pending_run_props = None;
            self.doc.selection = Selection {
                anchor: DocPos::body(first, 0),
                head: DocPos::body(last, end),
            };
        }
    }

    pub(super) fn delete_table(&mut self) {
        let Some((id, ..)) = self.table_here() else {
            return;
        };
        let Some((section_idx, block_idx)) = self.doc.find_table_location(id) else {
            self.say("A table inside another one goes away with its cell");
            return;
        };
        // Something has to stay for the cursor to be in.
        let blocks = &self.doc.sections[section_idx].blocks;
        let next = blocks[block_idx + 1..].iter().find_map(paragraph_of);
        let next = next.or_else(|| blocks[..block_idx].iter().rev().find_map(paragraph_of));
        let mut ops = Vec::new();
        let para = next.unwrap_or_else(|| {
            let para = self.doc.alloc_node_id();
            ops.push(DocOp::InsertParagraph {
                section_idx,
                block_idx: block_idx + 1,
                paragraph: Paragraph::new(para, ParagraphProps::default()),
            });
            para
        });
        ops.push(DocOp::DeleteTable {
            section_idx,
            block_idx,
        });
        let sel = self.doc.selection;
        let after = Selection::caret(DocPos::body(para, 0));
        self.commit_tx(Transaction::new("Delete Table", ops).with_selections(sel, after));
    }

    /// The row with the cursor starts a new table.
    pub(super) fn split_table(&mut self) {
        let Some((id, row, _)) = self.table_here() else {
            return;
        };
        let Some((section_idx, block_idx)) = self.doc.find_table_location(id) else {
            self.say("A table inside another one cannot be split");
            return;
        };
        let mut upper = self.doc.tables[&id].clone();
        if row == 0 {
            self.say("Put the cursor in the row that should start the new table");
            return;
        }
        let mut lower = upper.clone();
        lower.rows.drain(..row);
        upper.rows.truncate(row);
        if has_nested(&lower) {
            self.say("A table with another table inside cannot be split");
            return;
        }
        lower.id = self.doc.alloc_node_id();
        for cell in &mut lower.rows[0].cells {
            if cell.v_merge == VMerge::Continue {
                cell.v_merge = VMerge::Restart;
            }
        }
        let moved: Vec<NodeId> = cells(&lower)
            .flat_map(|c| &c.blocks)
            .filter_map(paragraph_of)
            .collect();
        let owned_paragraphs = moved
            .iter()
            .filter_map(|p| self.doc.paragraph(*p).cloned())
            .collect();
        let between = Paragraph::new(self.doc.alloc_node_id(), ParagraphProps::default());
        let ops = vec![
            DocOp::ReplaceTable {
                table_id: id,
                table: upper,
                upsert_paragraphs: Vec::new(),
                remove_paragraphs: moved,
            },
            DocOp::InsertParagraph {
                section_idx,
                block_idx: block_idx + 1,
                paragraph: between,
            },
            DocOp::InsertTable {
                section_idx,
                block_idx: block_idx + 2,
                table: lower,
                owned_paragraphs,
                owned_nested_tables: Vec::new(),
            },
        ];
        let sel = self.doc.selection;
        self.commit_tx(Transaction::new("Split Table", ops).with_selections(sel, sel));
    }

    /// Heights of the rows as they are drawn.
    fn row_heights(&self, id: NodeId) -> Vec<(usize, Twip)> {
        let slices = self.layout.pages.iter().flat_map(|p| &p.tables);
        slices
            .filter(|t| t.table_id == id)
            .flat_map(|t| {
                t.row_indices
                    .iter()
                    .copied()
                    .zip(t.row_heights.iter().copied())
            })
            .collect()
    }

    pub(super) fn distribute_rows(&mut self) {
        let Some((id, ..)) = self.table_here() else {
            return;
        };
        let highest = self.row_heights(id).into_iter().map(|(_, h)| h).max();
        let Some(highest) = highest else { return };
        self.edit_table("Distribute Rows", id, |t| {
            for row in &mut t.rows {
                row.height = Some(highest);
            }
        });
    }

    pub(super) fn distribute_columns(&mut self) {
        let Some((id, ..)) = self.table_here() else {
            return;
        };
        self.edit_table("Distribute Columns", id, |t| {
            let total: i32 = t.grid_cols.iter().map(|w| w.0).sum();
            let even = Twip(total / t.grid_cols.len().max(1) as i32);
            t.grid_cols.fill(even);
            t.auto_fit = TableAutoFit::Fixed;
            fit_cells(t);
        });
    }

    pub(super) fn set_row_height(&mut self, text: &str) -> bool {
        let Some(height) = parse_length(text) else {
            return false;
        };
        if let Some((id, row, _)) = self.table_here() {
            self.edit_table("Row Height", id, |t| t.rows[row].height = Some(height));
        }
        true
    }

    pub(super) fn set_column_width(&mut self, text: &str) -> bool {
        let Some(width) = parse_length(text) else {
            return false;
        };
        if let Some((id, row, cell)) = self.table_here() {
            self.edit_table("Column Width", id, |t| {
                let columns = columns_of(&t.rows[row], cell);
                let each = Twip((width.0 / columns.len().max(1) as i32).max(120));
                for column in columns {
                    if let Some(w) = t.grid_cols.get_mut(column) {
                        *w = each;
                    }
                }
                t.auto_fit = TableAutoFit::Fixed;
                fit_cells(t);
            });
        }
        true
    }

    /// The rows down to the cursor show again at the top of every page.
    pub(super) fn toggle_header_rows(&mut self) {
        let Some((id, row, _)) = self.table_here() else {
            return;
        };
        self.edit_table("Repeat Header Rows", id, |t| {
            let on = !t.rows[row].is_header;
            for (i, r) in t.rows.iter_mut().enumerate() {
                r.is_header = on && i <= row;
            }
        });
    }

    pub(super) fn toggle_keep_rows_whole(&mut self) {
        let Some((id, row, _)) = self.table_here() else {
            return;
        };
        self.edit_table("Keep Rows on One Page", id, |t| {
            let on = !t.rows[row].cant_split;
            for r in &mut t.rows {
                r.cant_split = on;
            }
        });
    }

    pub(super) fn toggle_table_part(&mut self, part: TablePart) {
        let Some((id, ..)) = self.table_here() else {
            return;
        };
        self.edit_table("Table Style Options", id, |t| {
            let flag = match part {
                TablePart::FirstColumn => &mut t.first_col,
                TablePart::LastColumn => &mut t.last_col,
                TablePart::TotalRow => &mut t.last_row,
                TablePart::BandedColumns => &mut t.band_cols,
            };
            *flag = !*flag;
        });
    }

    /// Sorts the rows by the column with the cursor. A header row stays on top.
    pub(super) fn sort_table(&mut self, ascending: bool) {
        let Some((id, row, cell)) = self.table_here() else {
            return;
        };
        let table = &self.doc.tables[&id];
        if cells(table).any(|c| c.v_merge != VMerge::None) {
            self.say("A table with cells merged across rows cannot be sorted");
            return;
        }
        let column = columns_of(&table.rows[row], cell).start;
        let marked = table.rows.iter().take_while(|r| r.is_header).count();
        let headers = marked
            .max(usize::from(table.first_row))
            .min(table.rows.len());
        let key = |row: &TableRow| {
            let at = (0..row.cells.len()).find(|&i| columns_of(row, i).contains(&column));
            let blocks = at.map_or(&[][..], |i| &row.cells[i].blocks);
            let texts = blocks.iter().filter_map(paragraph_of);
            let texts = texts.filter_map(|p| self.doc.paragraph(p));
            texts
                .map(Paragraph::plain_text)
                .collect::<Vec<_>>()
                .join(" ")
        };
        let mut rows: Vec<(String, TableRow)> = table.rows[headers..]
            .iter()
            .map(|r| (key(r).trim().to_string(), r.clone()))
            .collect();
        rows.sort_by(|(a, _), (b, _)| {
            let order = compare(a, b);
            if ascending { order } else { order.reverse() }
        });
        self.edit_table("Sort Table", id, |t| {
            t.rows.truncate(headers);
            t.rows.extend(rows.into_iter().map(|(_, r)| r));
        });
    }

    pub(super) fn table_to_text(&mut self) {
        let Some((id, ..)) = self.table_here() else {
            return;
        };
        let Some((section_idx, block_idx)) = self.doc.find_table_location(id) else {
            self.say("A table inside another one cannot become text");
            return;
        };
        let table = self.doc.tables[&id].clone();
        if has_nested(&table) {
            self.say("A table with another table inside cannot become text");
            return;
        }
        let mut ops = Vec::new();
        let mut first = None;
        for (i, row) in table.rows.iter().enumerate() {
            let mut line = Paragraph::new(self.doc.alloc_node_id(), ParagraphProps::default());
            first.get_or_insert(line.id);
            for (c, cell) in row.cells.iter().enumerate() {
                if c > 0 {
                    line.runs.push(Run {
                        content: InlineKind::Tab,
                        ..Run::text("", RunProps::default())
                    });
                }
                let paras = cell.blocks.iter().filter_map(paragraph_of);
                for (n, p) in paras.filter_map(|p| self.doc.paragraph(p)).enumerate() {
                    if n > 0 {
                        line.runs.push(Run::soft_break(RunProps::default()));
                    }
                    let shift = line.logical_len();
                    line.runs.extend(p.runs.iter().cloned());
                    for link in &p.hyperlinks {
                        let mut link = link.clone();
                        link.id = line.hyperlinks.len() as u32 + 1;
                        link.start_offset += shift;
                        link.end_offset += shift;
                        line.hyperlinks.push(link);
                    }
                }
            }
            ops.push(DocOp::InsertParagraph {
                section_idx,
                block_idx: block_idx + 1 + i,
                paragraph: line,
            });
        }
        ops.push(DocOp::DeleteTable {
            section_idx,
            block_idx,
        });
        let sel = self.doc.selection;
        let after = first.map_or(sel, |p| Selection::caret(DocPos::body(p, 0)));
        self.commit_tx(Transaction::new("Convert to Text", ops).with_selections(sel, after));
    }

    /// Tabs separate the columns, or commas when there are none.
    pub(super) fn text_to_table(&mut self) {
        let paras = self.selected_paragraphs();
        let places: Option<Vec<_>> = paras
            .iter()
            .map(|p| self.doc.find_paragraph_location(*p))
            .collect();
        let Some(places) = places else {
            self.say("Select text outside tables first");
            return;
        };
        let (section_idx, first) = places[0];
        let whole = (0..places.len()).all(|i| places[i] == (section_idx, first + i));
        if !whole {
            self.say("Select paragraphs without a table or section break between them");
            return;
        }
        let lines: Vec<Paragraph> = paras
            .iter()
            .filter_map(|p| self.doc.paragraph(*p).cloned())
            .collect();
        let used = |c: char| lines.iter().any(|p| p.plain_text().contains(c));
        let separator = if used('\t') || !used(',') { '\t' } else { ',' };
        let mut rows: Vec<Vec<Paragraph>> = lines.iter().map(|p| split_at(p, separator)).collect();
        let columns = rows.iter().map(Vec::len).max().unwrap_or(1);
        let width = self.doc.sections[section_idx].props.content_width();
        let even = Twip((width.0 / columns as i32).max(360));
        let mut owned_paragraphs = Vec::new();
        let mut table_rows = Vec::new();
        for row in &mut rows {
            let blank = Paragraph::new(paras[0], ParagraphProps::default());
            row.resize(columns, blank);
            let mut cells = Vec::new();
            for mut p in row.drain(..) {
                p.id = self.doc.alloc_node_id();
                let mut cell = TableCell::simple(p.id);
                cell.width = Some(even);
                cells.push(cell);
                owned_paragraphs.push(p);
            }
            table_rows.push(TableRow {
                is_header: false,
                cant_split: false,
                height: None,
                cells,
            });
        }
        let caret = DocPos::body(owned_paragraphs[0].id, 0);
        let table = Table {
            id: self.doc.alloc_node_id(),
            style_id: Some("TableGrid".into()),
            auto_fit: TableAutoFit::Fixed,
            width_pct: None,
            indent: None,
            borders: CellBorders::default(),
            outer_borders: CellBorders::default(),
            cell_margins: CellMargins::default(),
            first_row: true,
            last_row: false,
            first_col: true,
            last_col: false,
            band_rows: true,
            band_cols: false,
            grid_cols: vec![even; columns],
            rows: table_rows,
            passthrough: None,
        };
        let mut ops = vec![DocOp::InsertTable {
            section_idx,
            block_idx: first,
            table,
            owned_paragraphs,
            owned_nested_tables: Vec::new(),
        }];
        ops.extend(paras.iter().map(|_| DocOp::DeleteParagraph {
            section_idx,
            block_idx: first + 1,
        }));
        let sel = self.doc.selection;
        let tx = Transaction::new("Convert Text to Table", ops);
        self.commit_tx(tx.with_selections(sel, Selection::caret(caret)));
    }
}

fn paragraph_of(block: &Block) -> Option<NodeId> {
    match block {
        Block::Paragraph(id) => Some(*id),
        Block::Table(_) => None,
    }
}
