//! What is done to a block of selected cells: merging, splitting, taking out, shading and lines.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use kata_model::table_design::{design, design_groups, is_design};
use kata_model::table_grid::no_border;
use kata_model::{
    Alignment, Block, BorderSpec, CellBlock, CellDirection, CellSide, CellVerticalAlign,
    ColorValue, DocOp, DocPos, Paragraph, ParagraphProps, Selection, Table, TableAlign,
    TableAutoFit, TableCell, TableRow, TableStyleDef, Transaction, VMerge,
};
use kata_primitives::{NodeId, Pct50, RectTwip, Twip};

use crate::controller::AppController;
use crate::forms::FormKind;
use crate::marked::TextRange;

/// What fills the gap when cells are deleted.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DeleteCells {
    ShiftLeft,
    ShiftUp,
    Rows,
    Columns,
}

/// Lines of the selected cells that a menu sets at once.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CellLines {
    None,
    All,
    Outside,
    Inside,
    One(CellSide),
}

impl CellLines {
    pub fn sides(self) -> Vec<CellSide> {
        match self {
            Self::None | Self::All => CellSide::ALL.to_vec(),
            Self::Outside => CellSide::OUTSIDE.to_vec(),
            Self::Inside => CellSide::INSIDE.to_vec(),
            Self::One(side) => vec![side],
        }
    }
}

/// Copied cells with their text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CopiedCells {
    pub table: Table,
    pub paragraphs: Vec<Paragraph>,
}

/// What a new paragraph of a table begins with.
pub(crate) enum Seed {
    Empty,
    /// The formatting of the first paragraph of a cell.
    Like(Option<NodeId>),
    Text(Box<Paragraph>),
}

fn like(cell: &TableCell) -> Seed {
    Seed::Like(cell.blocks.iter().find_map(paragraph_of))
}

/// Where a cell is: table, row and place in the row.
type CellPlace = (NodeId, usize, usize);

fn paragraph_of(block: &Block) -> Option<NodeId> {
    match block {
        Block::Paragraph(id) => Some(*id),
        Block::Table(_) => None,
    }
}

fn blocks_of(table: &Table) -> impl Iterator<Item = Block> + '_ {
    let cells = table.rows.iter().flat_map(|r| &r.cells);
    cells.flat_map(|c| c.blocks.iter().copied())
}

fn tables_in(table: &Table) -> BTreeSet<NodeId> {
    let blocks = blocks_of(table);
    blocks
        .filter_map(|b| match b {
            Block::Table(id) => Some(id),
            Block::Paragraph(_) => None,
        })
        .collect()
}

impl AppController {
    /// The tables a paragraph is in, the innermost first.
    fn tables_around(&self, para: NodeId) -> Vec<CellPlace> {
        let mut found: Vec<CellPlace> = Vec::new();
        let mut next = self.find_containing_table(para);
        while let Some(place) = next.filter(|p| found.iter().all(|f| f.0 != p.0)) {
            found.push(place);
            next = self.doc.tables.iter().find_map(|(&id, table)| {
                let mut rows = table.rows.iter().enumerate();
                rows.find_map(|(r, row)| {
                    let holds = |c: &TableCell| c.blocks.contains(&Block::Table(place.0));
                    Some((id, r, row.cells.iter().position(holds)?))
                })
            });
        }
        found
    }

    /// The selected cells if the selection reaches from one into another of the same table.
    pub fn cell_block(&self) -> Option<(NodeId, CellBlock)> {
        let sel = self.doc.selection;
        if sel.anchor.paragraph == sel.head.paragraph || self.has_marks() {
            return None;
        }
        let from = self.tables_around(sel.anchor.paragraph);
        if from.is_empty() {
            return None;
        }
        let to = self.tables_around(sel.head.paragraph);
        let (a, b) = from
            .iter()
            .find_map(|a| to.iter().find(|b| b.0 == a.0).map(|b| (*a, *b)))?;
        if a == b {
            return None;
        }
        let table = self.doc.tables.get(&a.0)?;
        Some((a.0, table.block_between((a.1, a.2), (b.1, b.2))))
    }

    /// The selected cells or the one with the cursor.
    pub(crate) fn block_here(&self) -> Option<(NodeId, CellBlock)> {
        self.cell_block().or_else(|| {
            let (id, row, cell) = self.find_containing_table(self.doc.selection.head.paragraph)?;
            let table = &self.doc.tables[&id];
            Some((id, table.block_between((row, cell), (row, cell))))
        })
    }

    /// The same, or a message that there are none.
    pub(crate) fn cells_here(&mut self) -> Option<(NodeId, CellBlock)> {
        let found = self.block_here();
        if found.is_none() {
            self.say("Put the cursor in a table first");
        }
        found
    }

    /// All text of the selected cells.
    pub(crate) fn text_of_cells(&self) -> Option<Cow<'_, [TextRange]>> {
        let (id, block) = self.cell_block()?;
        let mut ranges = Vec::new();
        self.add_text_of(&self.doc.tables[&id], &block, &mut ranges);
        Some(Cow::Owned(ranges))
    }

    fn add_text_of(&self, table: &Table, block: &CellBlock, ranges: &mut Vec<TextRange>) {
        for (row, cell) in table.cells_in(block) {
            let cell = &table.rows[row].cells[cell];
            if cell.v_merge == VMerge::Continue || cell.spacer {
                continue;
            }
            for block in &cell.blocks {
                match block {
                    Block::Paragraph(id) => {
                        let len = self.doc.paragraph(*id).map_or(0, Paragraph::logical_len);
                        ranges.push((*id, 0, len));
                    }
                    Block::Table(id) => {
                        if let Some(inner) = self.doc.tables.get(id) {
                            self.add_text_of(inner, &inner.whole(), ranges);
                        }
                    }
                }
            }
        }
    }

    /// Where the selected cells are on the pages.
    pub(crate) fn cell_rects(&self) -> Option<Vec<(usize, RectTwip)>> {
        let (id, block) = self.cell_block()?;
        let inside = self.doc.tables[&id].cells_in(&block);
        let mut rects = Vec::new();
        for page in &self.layout.pages {
            for slice in page.tables.iter().filter(|t| t.table_id == id) {
                let own = slice.cells.iter();
                let own = own.filter(|c| inside.contains(&(c.row, c.cell)));
                rects.extend(own.map(|c| (page.page_index, c.rect)));
            }
        }
        (!rects.is_empty()).then_some(rects)
    }

    /// The columns as wide as they are drawn, from the first one of the table.
    fn drawn_columns(&self, table: &Table) -> Option<Vec<Twip>> {
        let slices = self.layout.pages.iter().flat_map(|p| &p.tables);
        let slice = { slices }.find(|t| t.table_id == table.id)?;
        let mut widths = slice.col_widths.clone();
        if table.right_to_left {
            widths.reverse();
        }
        (widths.len() == table.column_count()).then_some(widths)
    }

    /// Changes a table in one step. `edit` makes new paragraphs with its second argument and
    /// returns those that are gone.
    pub(crate) fn change_table(
        &mut self,
        label: &str,
        id: NodeId,
        edit: impl FnOnce(&mut Table, &mut dyn FnMut(Seed) -> NodeId) -> Vec<NodeId>,
    ) -> bool {
        let Some(before) = self.doc.tables.get(&id).cloned() else {
            return false;
        };
        let sel = self.doc.selection;
        let at = self.block_here().filter(|b| b.0 == id).map(|b| b.1);
        let mut table = before.clone();
        if table.grid_cols.len() != table.column_count() || table.auto_fit != TableAutoFit::Fixed {
            // Their real widths, so that shares of them come out right.
            if let Some(widths) = self.drawn_columns(&table) {
                table.grid_cols = widths;
            }
        }
        let seeded = table.clone();
        let mut added: Vec<Paragraph> = Vec::new();
        let doc = &mut self.doc;
        let mut gone = edit(&mut table, &mut |seed| {
            let props = match seed {
                Seed::Text(p) => {
                    let id = p.id;
                    added.push(*p);
                    return id;
                }
                Seed::Empty => None,
                Seed::Like(p) => p.and_then(|p| doc.paragraph(p)).map(|p| p.props.clone()),
            };
            let id = doc.alloc_node_id();
            added.push(Paragraph::new(id, props.unwrap_or_default()));
            id
        });
        if table == seeded {
            return false;
        }
        if table.rows.is_empty() || table.column_count() == 0 {
            self.delete_table();
            return true;
        }
        // Paragraphs that were made and replaced on the way
        added.retain(|p| {
            let at = gone.iter().position(|g| *g == p.id);
            at.map(|n| gone.remove(n)).is_none()
        });
        let kept = tables_in(&table);
        let mut lost: Vec<NodeId> = tables_in(&before).difference(&kept).copied().collect();
        let mut remove_tables = Vec::new();
        while let Some(inner) = lost.pop() {
            if let Some(table) = self.doc.tables.get(&inner) {
                lost.extend(tables_in(table));
                gone.extend(blocks_of(table).filter_map(|b| paragraph_of(&b)));
                remove_tables.push(inner);
            }
        }
        let floats = self.doc.floats.values();
        let mut ops: Vec<DocOp> = floats
            .filter(|f| gone.contains(&f.anchor_para))
            .map(|f| DocOp::RemoveFloat { id: f.id })
            .collect();
        if !remove_tables.is_empty() {
            ops.push(DocOp::StoreTables {
                tables: Vec::new(),
                paragraphs: Vec::new(),
                remove_tables,
                remove_paragraphs: Vec::new(),
            });
        }
        let after = if gone.contains(&sel.head.paragraph) || gone.contains(&sel.anchor.paragraph) {
            let at = at.unwrap_or_else(|| table.whole());
            let row = at.rows.start.min(table.rows.len() - 1);
            let cell = table.cell_at(row, at.cols.start);
            let cell = cell.unwrap_or(table.rows[row].cells.len() - 1);
            let blocks = &table.rows[row].cells[cell].blocks;
            let first = blocks.iter().find_map(paragraph_of);
            first.map_or(sel, |p| Selection::caret(DocPos::body(p, 0)))
        } else {
            sel
        };
        ops.push(DocOp::ReplaceTable {
            table_id: id,
            table,
            upsert_paragraphs: added,
            remove_paragraphs: gone,
        });
        let scroll = self.scroll_y_px;
        self.commit_tx(Transaction::new(label, ops).with_selections(sel, after));
        self.scroll_y_px = scroll;
        self.clamp_scroll();
        true
    }

    // ------------------------------------------------------------------------------- selecting

    pub(crate) fn select_cells(&mut self, id: NodeId, block: &CellBlock) {
        let Some(table) = self.doc.tables.get(&id) else {
            return;
        };
        let corner = |row: usize, col: usize| {
            let cell = table.cell_at(row, col)?;
            Some(&table.rows[row].cells[cell].blocks)
        };
        let first = corner(block.rows.start, block.cols.start);
        let last = corner(block.rows.end.max(1) - 1, block.cols.end.max(1) - 1);
        let first = first.and_then(|b| b.iter().find_map(paragraph_of));
        let last = last.and_then(|b| b.iter().rev().find_map(paragraph_of));
        if let (Some(first), Some(last)) = (first, last) {
            let end = self.doc.paragraph(last).map_or(0, Paragraph::logical_len);
            self.pending_run_props = None;
            self.doc.selection = Selection {
                anchor: DocPos::body(first, 0),
                head: DocPos::body(last, end),
            };
        }
    }

    pub(crate) fn select_table_column(&mut self, id: NodeId, col: usize) {
        if let Some(rows) = self.doc.tables.get(&id).map(|t| t.rows.len()) {
            let block = CellBlock {
                rows: 0..rows,
                cols: col..col + 1,
            };
            self.select_cells(id, &block);
        }
    }

    pub(crate) fn select_table_row(&mut self, id: NodeId, row: usize) {
        if let Some(cols) = self.doc.tables.get(&id).map(Table::column_count) {
            let block = CellBlock {
                rows: row..row + 1,
                cols: 0..cols,
            };
            self.select_cells(id, &block);
        }
    }

    // ------------------------------------------------------------------------ rows and columns

    /// As many rows as are selected, above or below them.
    pub(crate) fn insert_table_rows(&mut self, below: bool) {
        let Some((id, block)) = self.cells_here() else {
            return;
        };
        let (at, model) = if below {
            (block.rows.end, block.rows.end - 1)
        } else {
            (block.rows.start, block.rows.start)
        };
        self.change_table("Insert Rows", id, |t, new| {
            t.insert_rows(at, block.rows.len(), model, |c| new(like(c)));
            Vec::new()
        });
        self.enter_cell(id, at, block.cols.start);
    }

    pub(crate) fn insert_table_columns(&mut self, right: bool) {
        let Some((id, block)) = self.cells_here() else {
            return;
        };
        let (at, model) = if right {
            (block.cols.end, block.cols.end - 1)
        } else {
            (block.cols.start, block.cols.start)
        };
        self.change_table("Insert Columns", id, |t, new| {
            t.insert_columns(at, block.cols.len(), model, |c| new(like(c)));
            Vec::new()
        });
        self.enter_cell(id, block.rows.start, at);
    }

    fn enter_cell(&mut self, id: NodeId, row: usize, col: usize) {
        let first = self.doc.tables.get(&id).and_then(|t| {
            let cell = t.cell_at(row, col)?;
            t.rows[row].cells[cell].blocks.iter().find_map(paragraph_of)
        });
        if let Some(first) = first {
            self.doc.selection = Selection::caret(DocPos::body(first, 0));
        }
    }

    pub(crate) fn delete_cells(&mut self, how: DeleteCells) {
        let Some((id, block)) = self.cells_here() else {
            return;
        };
        let label = match how {
            DeleteCells::Rows => "Delete Rows",
            DeleteCells::Columns => "Delete Columns",
            _ => "Delete Cells",
        };
        self.change_table(label, id, |t, new| match how {
            DeleteCells::Rows => t.remove_rows(block.rows),
            DeleteCells::Columns => t.remove_columns(block.cols),
            DeleteCells::ShiftLeft => t.remove_cells(&block),
            DeleteCells::ShiftUp => t.pull_up(&block, || new(Seed::Empty)),
        });
    }

    /// Backspace with cells selected. Whole rows, columns and tables go away as such.
    pub(crate) fn delete_selected_cells(&mut self) -> bool {
        let Some((id, block)) = self.cell_block() else {
            return false;
        };
        let whole = self.doc.tables[&id].whole();
        if block == whole {
            self.delete_table();
        } else if block.cols == whole.cols {
            self.delete_cells(DeleteCells::Rows);
        } else if block.rows == whole.rows {
            self.delete_cells(DeleteCells::Columns);
        } else {
            self.open_form(FormKind::DeleteCells);
        }
        true
    }

    // --------------------------------------------------------------------- merging and splitting

    pub(crate) fn merge_cells(&mut self) {
        let Some((id, block)) = self.cell_block() else {
            self.say("Select the cells to merge first");
            return;
        };
        self.merge_into_one(id, &block);
    }

    fn merge_into_one(&mut self, id: NodeId, block: &CellBlock) {
        let empty: BTreeSet<NodeId> = blocks_of(&self.doc.tables[&id])
            .filter_map(|b| paragraph_of(&b))
            .filter(|p| {
                let anchors = self.doc.floats.values().any(|f| f.anchor_para == *p);
                !anchors && self.doc.paragraph(*p).is_none_or(|p| p.logical_len() == 0)
            })
            .collect();
        self.change_table("Merge Cells", id, |t, new| {
            t.merge_block(block, |p| empty.contains(&p), || new(Seed::Empty))
        });
    }

    /// Divides every selected cell, or all of them as if they were one.
    pub(crate) fn split_cells(&mut self, columns: usize, rows: usize, merge_first: bool) {
        let Some((id, block)) = self.cells_here() else {
            return;
        };
        let several = self.cell_block().is_some();
        if several && merge_first {
            self.merge_into_one(id, &block);
        }
        let block = if several && merge_first {
            CellBlock {
                rows: block.rows.start..block.rows.start + 1,
                cols: block.cols.start..block.cols.start + 1,
            }
        } else {
            block
        };
        self.change_table("Split Cells", id, |t, new| {
            for (row, cell) in t.cells_in(&block).into_iter().rev() {
                if t.rows[row].cells[cell].v_merge == VMerge::Continue {
                    continue;
                }
                let covered = t.columns_of(row, cell);
                let left: i32 = t.grid_cols[..covered.start].iter().map(|w| w.0).sum();
                let wide: i32 = t.grid_cols[covered].iter().map(|w| w.0).sum();
                let places: Vec<Twip> = (1..columns)
                    .map(|n| Twip(left + wide * n as i32 / columns as i32))
                    .collect();
                let had = t.rows[row].cells.len();
                if !places.is_empty() {
                    t.split_down(row, cell, &places, || new(Seed::Empty));
                }
                let made = t.rows[row].cells.len() - had + 1;
                if rows > 1 {
                    for c in cell..cell + made {
                        t.split_across(row, c, rows, || new(Seed::Empty));
                    }
                }
            }
            t.auto_fit = TableAutoFit::Fixed;
            t.fit_cells();
            Vec::new()
        });
    }

    // ------------------------------------------------------------------------------------- looks

    /// Changes every selected cell, or the one with the cursor.
    pub(crate) fn edit_cells(&mut self, label: &str, edit: impl Fn(&mut TableCell)) {
        if let Some((id, block)) = self.cells_here() {
            self.edit_table(label, id, |t| {
                for (row, cell) in t.cells_in(&block) {
                    edit(&mut t.rows[row].cells[cell]);
                }
            });
        }
    }

    pub(crate) fn shade_cells(&mut self, color: Option<&ColorValue>) {
        self.edit_cells("Shade Cells", |c| c.shading = color.cloned());
    }

    pub(crate) fn align_cells(&mut self, align: CellVerticalAlign) {
        self.edit_cells("Cell Alignment", |c| c.v_align = align);
    }

    /// Text at the top, in the middle or at the bottom, and to the left or right.
    pub(super) fn place_in_cells(&mut self, down: CellVerticalAlign, across: Alignment) {
        let Some((id, block)) = self.cells_here() else {
            return;
        };
        let mut table = self.doc.tables[&id].clone();
        let mut ops = Vec::new();
        for (row, cell) in table.cells_in(&block) {
            let cell = &mut table.rows[row].cells[cell];
            cell.v_align = down;
            for block in &cell.blocks {
                if let Block::Paragraph(para) = block
                    && let Some(there) = self.doc.paragraph(*para)
                {
                    let mut props = there.props.clone();
                    props.alignment = Some(across);
                    ops.push(DocOp::SetParagraphProps { para: *para, props });
                }
            }
        }
        ops.push(DocOp::ReplaceTable {
            table_id: id,
            table,
            upsert_paragraphs: Vec::new(),
            remove_paragraphs: Vec::new(),
        });
        self.commit_tx(Transaction::new("Cell Alignment", ops));
    }

    /// Across, then down, then up.
    pub(crate) fn turn_cell_text(&mut self) {
        let Some((id, block)) = self.cells_here() else {
            return;
        };
        let table = &self.doc.tables[&id];
        let first = table.cells_in(&block).first().copied();
        let now = first.map_or(CellDirection::Across, |(r, c)| {
            table.rows[r].cells[c].direction
        });
        let next = match now {
            CellDirection::Across => CellDirection::Down,
            CellDirection::Down => CellDirection::Up,
            CellDirection::Up => CellDirection::Across,
        };
        self.edit_cells("Text Direction", |c| c.direction = next);
    }

    pub(crate) fn set_cell_lines(&mut self, lines: CellLines) {
        let line = if lines == CellLines::None {
            no_border()
        } else {
            self.table_pen.clone()
        };
        let Some((id, block)) = self.cells_here() else {
            return;
        };
        // The same line again takes it away, as buttons do that show whether it is there.
        let sides = lines.sides();
        let own = &self.doc.tables[&id];
        let mut same = own.clone();
        same.set_lines(&block, &sides, &line);
        let line = if same == *own && matches!(lines, CellLines::One(_)) {
            no_border()
        } else {
            line
        };
        self.edit_table("Borders", id, |t| t.set_lines(&block, &sides, &line));
    }

    pub(crate) fn set_table_lines(&mut self, lines: &[(Vec<CellSide>, BorderSpec)], all: bool) {
        let Some((id, block)) = self.cells_here() else {
            return;
        };
        self.edit_table("Borders", id, |t| {
            let block = if all { t.whole() } else { block };
            for (sides, line) in lines {
                t.set_lines(&block, sides, line);
            }
        });
    }

    pub(crate) fn auto_fit(&mut self, how: TableAutoFit) {
        let Some((id, _)) = self.cells_here() else {
            return;
        };
        self.change_table("AutoFit", id, |t, _| {
            t.auto_fit = how;
            match how {
                TableAutoFit::Window => t.width_pct = Some(Pct50::FULL),
                TableAutoFit::Contents => {
                    t.width_pct = None;
                    // Widths of their own would hold the cells open.
                    for cell in t.rows.iter_mut().flat_map(|r| &mut r.cells) {
                        (cell.width, cell.width_pct) = (None, None);
                    }
                }
                TableAutoFit::Fixed => {
                    t.width_pct = None;
                    t.fit_cells();
                }
            }
            Vec::new()
        });
    }

    pub(crate) fn table_direction(&mut self, right_to_left: bool) {
        if let Some((id, _)) = self.cells_here() {
            self.edit_table("Table Direction", id, |t| t.right_to_left = right_to_left);
        }
    }

    pub(crate) fn align_table(&mut self, align: TableAlign) {
        if let Some((id, _)) = self.cells_here() {
            self.edit_table("Table Alignment", id, |t| t.align = align);
        }
    }

    // ------------------------------------------------------------------------------------ styles

    /// The styles of the gallery: those that come with Word, and then those of the document.
    pub(crate) fn table_style_names(&self) -> Vec<(&'static str, Vec<TableStyleDef>)> {
        let mut groups: Vec<(&'static str, Vec<TableStyleDef>)> = design_groups()
            .into_iter()
            .map(|(title, names)| {
                let known = names.iter().filter_map(|n| design(n));
                // A changed design shows as it is in this document.
                let own = |d: TableStyleDef| self.doc.table_styles.get(&d.id).cloned().unwrap_or(d);
                (title, known.map(own).collect())
            })
            .collect();
        let own = self.doc.table_styles.values();
        let own: Vec<TableStyleDef> = own.filter(|d| !is_design(&d.id)).cloned().collect();
        if !own.is_empty() {
            groups.push(("Custom", own));
        }
        groups
    }

    pub(crate) fn table_style_at(&self, n: usize) -> Option<TableStyleDef> {
        let all = self.table_style_names().into_iter();
        all.flat_map(|(_, styles)| styles).nth(n)
    }

    pub(crate) fn apply_table_style(&mut self, n: usize) {
        let Some(style) = self.table_style_at(n) else {
            return;
        };
        if let Some((id, _)) = self.cells_here() {
            self.use_table_style(id, style, "Table Style");
        }
    }

    pub(crate) fn use_table_style(&mut self, id: NodeId, style: TableStyleDef, label: &str) {
        let Some(before) = self.doc.tables.get(&id) else {
            return;
        };
        let mut table = before.clone();
        table.style_id = Some(style.id.clone());
        // Looks given to single cells would hide the style.
        table.borders = kata_model::CellBorders::default();
        table.outer_borders = kata_model::CellBorders::default();
        for cell in table.rows.iter_mut().flat_map(|r| &mut r.cells) {
            cell.shading = None;
            if !cell.spacer {
                cell.borders = kata_model::CellBorders::default();
            }
        }
        let mut ops = Vec::new();
        if self.doc.table_styles.get(&style.id) != Some(&style) {
            ops.push(DocOp::UpsertTableStyle { style });
        }
        if table != *before {
            ops.push(DocOp::ReplaceTable {
                table_id: id,
                table,
                upsert_paragraphs: Vec::new(),
                remove_paragraphs: Vec::new(),
            });
        }
        if !ops.is_empty() {
            let sel = self.doc.selection;
            let scroll = self.scroll_y_px;
            self.commit_tx(Transaction::new(label, ops).with_selections(sel, sel));
            self.scroll_y_px = scroll;
        }
    }

    /// The style of the table at the cursor goes away. Tables that have it get a plain grid.
    pub(crate) fn delete_table_style(&mut self) {
        let Some((id, _)) = self.cells_here() else {
            return;
        };
        let name = self.doc.tables[&id].style_id.clone();
        let Some(name) = name.filter(|n| !is_design(n) && self.doc.table_styles.contains_key(n))
        else {
            self.say("Styles that come with the program cannot be deleted");
            return;
        };
        let users = self
            .doc
            .tables
            .values()
            .filter(|t| t.style_id.as_ref() == Some(&name));
        let mut ops: Vec<DocOp> = users
            .map(|t| DocOp::ReplaceTable {
                table_id: t.id,
                table: Table {
                    style_id: Some("TableGrid".into()),
                    ..t.clone()
                },
                upsert_paragraphs: Vec::new(),
                remove_paragraphs: Vec::new(),
            })
            .collect();
        ops.push(DocOp::RemoveTableStyle { style_id: name });
        let sel = self.doc.selection;
        self.commit_tx(Transaction::new("Delete Table Style", ops).with_selections(sel, sel));
    }

    // ------------------------------------------------------------------------------ new tables

    /// Puts a table after the paragraph with the cursor, or into its cell, in one step.
    pub(crate) fn insert_table(
        &mut self,
        label: &str,
        mut table: Table,
        paragraphs: Vec<Paragraph>,
        style: Option<TableStyleDef>,
    ) {
        let sel = self.doc.selection;
        table.id = self.doc.alloc_node_id();
        let id = table.id;
        let first = blocks_of(&table).find_map(|b| paragraph_of(&b));
        let after = first.map_or(sel, |p| Selection::caret(DocPos::body(p, 0)));
        let mut ops: Vec<DocOp> = Vec::new();
        if let Some(style) = style.filter(|s| self.doc.table_styles.get(&s.id) != Some(s)) {
            ops.push(DocOp::UpsertTableStyle { style });
        }
        let here = sel.head.paragraph;
        if let Some((outer, row, cell)) = self.find_containing_table(here) {
            let mut around = self.doc.tables[&outer].clone();
            let blocks = &mut around.rows[row].cells[cell].blocks;
            let at = blocks.iter().position(|b| *b == Block::Paragraph(here));
            let at = at.map_or(blocks.len(), |n| n + 1);
            blocks.insert(at, Block::Table(id));
            let mut upsert_paragraphs = Vec::new();
            if !matches!(blocks.get(at + 1), Some(Block::Paragraph(_))) {
                let below = Paragraph::new(self.doc.alloc_node_id(), ParagraphProps::default());
                blocks.insert(at + 1, Block::Paragraph(below.id));
                upsert_paragraphs.push(below);
            }
            ops.push(DocOp::StoreTables {
                tables: vec![table],
                paragraphs,
                remove_tables: Vec::new(),
                remove_paragraphs: Vec::new(),
            });
            ops.push(DocOp::ReplaceTable {
                table_id: outer,
                table: around,
                upsert_paragraphs,
                remove_paragraphs: Vec::new(),
            });
        } else if let Some((section_idx, at)) = self.doc.find_paragraph_location(here) {
            self.insert_table_ops(&mut ops, (section_idx, at + 1), table, paragraphs);
        } else {
            self.say("A table cannot go here");
            return;
        }
        self.commit_tx(Transaction::new(label, ops).with_selections(sel, after));
        self.ensure_caret_visible();
    }

    /// A paragraph follows every table, so that the cursor can get below it.
    pub(crate) fn insert_table_ops(
        &mut self,
        ops: &mut Vec<DocOp>,
        (section_idx, block_idx): (usize, usize),
        table: Table,
        owned_paragraphs: Vec<Paragraph>,
    ) {
        let next = self.doc.sections[section_idx].blocks.get(block_idx);
        let followed = matches!(next, Some(Block::Paragraph(_)));
        ops.push(DocOp::InsertTable {
            section_idx,
            block_idx,
            table,
            owned_paragraphs,
            owned_nested_tables: Vec::new(),
        });
        if !followed {
            let below = Paragraph::new(self.doc.alloc_node_id(), ParagraphProps::default());
            ops.push(DocOp::InsertParagraph {
                section_idx,
                block_idx: block_idx + 1,
                paragraph: below,
            });
        }
    }

    /// Room for a table where the cursor is.
    pub(crate) fn room_for_table(&self) -> Twip {
        let here = self.doc.selection.head.paragraph;
        if let Some((id, row, cell)) = self.find_containing_table(here) {
            let table = &self.doc.tables[&id];
            let widths = self.drawn_columns(table);
            let widths = widths.unwrap_or_else(|| table.grid_cols.clone());
            let own = widths.get(table.columns_of(row, cell));
            let wide: i32 = own.map_or(0, |w| w.iter().map(|w| w.0).sum());
            return Twip((wide - 230).max(720));
        }
        let section = self.doc.find_paragraph_location(here).map_or(0, |p| p.0);
        self.doc.sections[section].props.content_width()
    }

    /// An empty or filled table. Texts are given row by row.
    pub(crate) fn make_table(&mut self, texts: &[Vec<String>], wide: Twip) -> CopiedCells {
        let columns = texts.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let even = Twip((wide.0 / columns as i32).max(120));
        let mut paragraphs = Vec::new();
        let mut rows = Vec::new();
        for row in texts {
            let mut cells = Vec::new();
            for n in 0..columns {
                let mut p = Paragraph::new(self.doc.alloc_node_id(), ParagraphProps::default());
                if let Some(text) = row.get(n).filter(|t| !t.is_empty()) {
                    p.runs.push(kata_model::Run::text(
                        text.clone(),
                        kata_model::RunProps::default(),
                    ));
                }
                let mut cell = TableCell::simple(p.id);
                cell.width = Some(even);
                cells.push(cell);
                paragraphs.push(p);
            }
            rows.push(TableRow {
                cells,
                ..TableRow::default()
            });
        }
        let table = Table {
            style_id: Some("TableGrid".into()),
            first_row: true,
            first_col: true,
            band_rows: true,
            grid_cols: vec![even; columns],
            rows,
            ..Table::default()
        };
        CopiedCells { table, paragraphs }
    }

    // -------------------------------------------------------------------------- copying cells

    /// Selected cells as a table of their own.
    pub(crate) fn packed_cells(&self) -> Option<CopiedCells> {
        let (id, block) = self.cell_block()?;
        let mut table = self.doc.tables[&id].clone();
        let whole = table.whole();
        if let Some(widths) = self.drawn_columns(&table) {
            table.grid_cols = widths;
        }
        table.remove_rows(block.rows.end..whole.rows.end);
        table.remove_rows(0..block.rows.start);
        table.remove_columns(block.cols.end..whole.cols.end);
        table.remove_columns(0..block.cols.start);
        for cell in table.rows.iter_mut().flat_map(|r| &mut r.cells) {
            cell.blocks.retain(|b| matches!(b, Block::Paragraph(_)));
        }
        let ids = blocks_of(&table).filter_map(|b| paragraph_of(&b));
        let paragraphs = ids.filter_map(|p| self.doc.paragraph(p).cloned()).collect();
        Some(CopiedCells { table, paragraphs })
    }

    /// Pastes copied cells over those from the cursor on, or as a new table.
    pub(crate) fn paste_cells(&mut self) {
        let Some(mut copied) = self.copied_cells.clone() else {
            return;
        };
        let mut ids = BTreeMap::new();
        for p in &mut copied.paragraphs {
            let id = self.doc.alloc_node_id();
            ids.insert(p.id, id);
            p.id = id;
        }
        for block in copied
            .table
            .rows
            .iter_mut()
            .flat_map(|r| &mut r.cells)
            .flat_map(|c| &mut c.blocks)
        {
            if let Block::Paragraph(id) = block
                && let Some(new) = ids.get(id)
            {
                *id = *new;
            }
        }
        let CopiedCells { table, paragraphs } = copied;
        let Some((id, block)) = self.block_here() else {
            self.insert_table("Paste", table, paragraphs, None);
            return;
        };
        let mut texts: BTreeMap<NodeId, Paragraph> =
            paragraphs.into_iter().map(|p| (p.id, p)).collect();
        let last = (
            block.rows.start + table.rows.len(),
            block.cols.start + table.column_count(),
        );
        self.change_table("Paste Cells", id, |t, new| {
            let (rows, cols) = (t.rows.len(), t.column_count());
            if last.0 > rows {
                t.insert_rows(rows, last.0 - rows, rows - 1, |c| new(like(c)));
            }
            if last.1 > cols {
                t.insert_columns(cols, last.1 - cols, cols - 1, |c| new(like(c)));
            }
            let mut gone = Vec::new();
            for (r, row) in table.rows.iter().enumerate() {
                for (c, cell) in row.cells.iter().enumerate() {
                    let col = block.cols.start + table.columns_of(r, c).start;
                    let Some(at) = t.cell_at(block.rows.start + r, col) else {
                        continue;
                    };
                    let to = &mut t.rows[block.rows.start + r].cells[at];
                    let own = cell.blocks.iter().filter_map(paragraph_of);
                    let own = own.map(|p| {
                        texts
                            .remove(&p)
                            .map_or(Seed::Empty, |p| Seed::Text(Box::new(p)))
                    });
                    let made: Vec<Block> = own.map(|p| Block::Paragraph(new(p))).collect();
                    let old = std::mem::replace(&mut to.blocks, made);
                    gone.extend(old.iter().filter_map(paragraph_of));
                    if cell.shading.is_some() {
                        to.shading.clone_from(&cell.shading);
                    }
                }
            }
            gone
        });
    }
}
