//! Changes to the grid of a table: merging, splitting and removing cells, and their lines.
//!
//! Cells are named by row and place in the row; columns are those of the grid, of which a merged
//! cell covers several.

use std::ops::Range;

use kata_primitives::{NodeId, Twip};

use crate::node::{Block, Table, TableCell, TableRow, VMerge};
use crate::style::{BorderSpec, BorderStyle, ColorValue};

/// A rectangle of cells, in rows and columns of the grid.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CellBlock {
    pub rows: Range<usize>,
    pub cols: Range<usize>,
}

/// Lines of a block of cells.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum CellSide {
    Top,
    Bottom,
    Left,
    Right,
    /// Between the rows of the block.
    InsideAcross,
    /// Between its columns.
    InsideDown,
    /// From the top left corner of every cell.
    DiagonalDown,
    /// From the bottom left corner.
    DiagonalUp,
}

impl CellSide {
    pub const OUTSIDE: [Self; 4] = [Self::Top, Self::Bottom, Self::Left, Self::Right];
    pub const INSIDE: [Self; 2] = [Self::InsideAcross, Self::InsideDown];
    pub const ALL: [Self; 6] = [
        Self::Top,
        Self::Bottom,
        Self::Left,
        Self::Right,
        Self::InsideAcross,
        Self::InsideDown,
    ];
}

/// Says that there is no line, also where a table style would draw one.
pub fn no_border() -> BorderSpec {
    BorderSpec {
        style: BorderStyle::None,
        width: kata_primitives::EighthPt(0),
        color: ColorValue::Auto,
        space_pt: 0,
    }
}

fn span(cell: &TableCell) -> usize {
    usize::from(cell.grid_span.max(1))
}

fn paragraphs(blocks: &[Block]) -> impl Iterator<Item = NodeId> + '_ {
    blocks.iter().filter_map(|b| match b {
        Block::Paragraph(id) => Some(*id),
        Block::Table(_) => None,
    })
}

impl Table {
    /// Number of columns of the grid.
    pub fn column_count(&self) -> usize {
        let widest = self.rows.iter().map(|r| r.cells.iter().map(span).sum());
        widest.max().unwrap_or(0).max(self.grid_cols.len())
    }

    /// The columns a cell covers.
    pub fn columns_of(&self, row: usize, cell: usize) -> Range<usize> {
        let cells = &self.rows[row].cells;
        let start: usize = cells[..cell].iter().map(span).sum();
        start..start + cells.get(cell).map_or(0, span)
    }

    /// The cell of a row that covers this column.
    pub fn cell_at(&self, row: usize, col: usize) -> Option<usize> {
        let cells = &self.rows.get(row)?.cells;
        (0..cells.len()).find(|&c| self.columns_of(row, c).contains(&col))
    }

    /// The rows a cell covers if it is merged with those above or below.
    pub fn rows_of(&self, row: usize, cell: usize) -> Range<usize> {
        let col = self.columns_of(row, cell).start;
        let merge = |r: usize| {
            let c = self.cell_at(r, col)?;
            Some(self.rows[r].cells[c].v_merge)
        };
        let mut start = row;
        while start > 0 && merge(start) == Some(VMerge::Continue) {
            start -= 1;
        }
        let mut end = row + 1;
        if merge(start).is_some_and(|m| m != VMerge::None) {
            while merge(end) == Some(VMerge::Continue) {
                end += 1;
            }
        }
        start..end
    }

    /// The smallest block that holds two cells and cuts through none.
    pub fn block_between(&self, a: (usize, usize), b: (usize, usize)) -> CellBlock {
        let of = |(row, cell)| CellBlock {
            rows: self.rows_of(row, cell),
            cols: self.columns_of(row, cell),
        };
        let (a, b) = (of(a), of(b));
        self.widened(CellBlock {
            rows: a.rows.start.min(b.rows.start)..a.rows.end.max(b.rows.end),
            cols: a.cols.start.min(b.cols.start)..a.cols.end.max(b.cols.end),
        })
    }

    fn widened(&self, mut block: CellBlock) -> CellBlock {
        loop {
            let mut wider = block.clone();
            for (row, cell) in self.cells_in(&block) {
                let (rows, cols) = (self.rows_of(row, cell), self.columns_of(row, cell));
                wider.rows = wider.rows.start.min(rows.start)..wider.rows.end.max(rows.end);
                wider.cols = wider.cols.start.min(cols.start)..wider.cols.end.max(cols.end);
            }
            if wider == block {
                return block;
            }
            block = wider;
        }
    }

    /// The cells that touch a block, by row and place in the row.
    pub fn cells_in(&self, block: &CellBlock) -> Vec<(usize, usize)> {
        let mut found = Vec::new();
        for row in block.rows.clone() {
            for cell in 0..self.rows.get(row).map_or(0, |r| r.cells.len()) {
                let cols = self.columns_of(row, cell);
                if cols.start < block.cols.end && cols.end > block.cols.start {
                    found.push((row, cell));
                }
            }
        }
        found
    }

    /// Every cell of the table.
    pub fn whole(&self) -> CellBlock {
        CellBlock {
            rows: 0..self.rows.len(),
            cols: 0..self.column_count(),
        }
    }

    /// Makes one cell of a block. `is_empty` says which text is not worth keeping, `new` makes
    /// paragraphs. Returns the paragraphs that are gone.
    pub fn merge_block(
        &mut self,
        block: &CellBlock,
        is_empty: impl Fn(NodeId) -> bool,
        mut new: impl FnMut() -> NodeId,
    ) -> Vec<NodeId> {
        let block = self.widened(block.clone());
        let Some(&(first_row, first_cell)) = self.cells_in(&block).first() else {
            return Vec::new();
        };
        let mut blocks = Vec::new();
        let mut gone = Vec::new();
        for (row, cell) in self.cells_in(&block) {
            for b in std::mem::take(&mut self.rows[row].cells[cell].blocks) {
                match b {
                    Block::Paragraph(id) if is_empty(id) => gone.push(id),
                    b => blocks.push(b),
                }
            }
        }
        if !matches!(blocks.last(), Some(Block::Paragraph(_))) {
            // Every cell ends with a paragraph.
            blocks.push(Block::Paragraph(gone.pop().unwrap_or_else(&mut new)));
        }
        let whole_rows = block.cols == (0..self.column_count());
        let last = self.cells_in(&block).last().copied();
        let bottom = last.and_then(|(r, c)| self.rows[r].cells[c].borders.bottom.clone());
        let right = last.and_then(|(r, c)| self.rows[r].cells[c].borders.right.clone());
        for row in block.rows.clone() {
            let cells = self.cells_in(&CellBlock {
                rows: row..row + 1,
                cols: block.cols.clone(),
            });
            let Some(&(_, keep)) = cells.first() else {
                continue;
            };
            self.rows[row].cells.drain(keep + 1..keep + cells.len());
            let mut look = self.rows[first_row].cells[first_cell].clone();
            look.grid_span = block.cols.len() as u16;
            look.width = self.width_of(&block.cols);
            look.width_pct = None;
            look.borders.right.clone_from(&right);
            look.v_merge = match () {
                () if block.rows.len() == 1 || whole_rows => VMerge::None,
                () if row == first_row => VMerge::Restart,
                () => VMerge::Continue,
            };
            look.blocks = if row == first_row {
                std::mem::take(&mut blocks)
            } else if whole_rows {
                Vec::new()
            } else {
                vec![Block::Paragraph(gone.pop().unwrap_or_else(&mut new))]
            };
            self.rows[row].cells[keep] = look;
        }
        if whole_rows && block.rows.len() > 1 {
            let heights = self.rows[block.rows.clone()].iter().map(|r| r.height);
            let height: Option<i32> = heights.map(|h| h.map(|h| h.0)).sum();
            self.rows.drain(first_row + 1..block.rows.end);
            self.rows[first_row].height = height.map(Twip);
            self.rows[first_row].cells[first_cell].borders.bottom = bottom;
        } else {
            for row in block.rows.clone() {
                if let Some(c) = self.cell_at(row, block.cols.start) {
                    self.rows[row].cells[c].borders.bottom.clone_from(&bottom);
                }
            }
        }
        gone
    }

    fn width_of(&self, cols: &Range<usize>) -> Option<Twip> {
        let widths = self.grid_cols.get(cols.clone())?;
        Some(Twip(widths.iter().map(|w| w.0).sum()))
    }

    /// Makes sure that a line of the grid is at `x` from the left, and says before which column
    /// it is. Cells in the way get wider in columns, not in size.
    pub fn cut_grid(&mut self, x: Twip) -> usize {
        const NEAR: i32 = 60;
        let mut left = 0;
        for col in 0..self.grid_cols.len() {
            let right = left + self.grid_cols[col].0;
            if (x.0 - left).abs() <= NEAR {
                return col;
            }
            if x.0 < right - NEAR {
                let cells: Vec<Option<usize>> = (0..self.rows.len())
                    .map(|row| self.cell_at(row, col))
                    .collect();
                self.grid_cols[col] = Twip(x.0 - left);
                self.grid_cols.insert(col + 1, Twip(right - x.0));
                for (row, cell) in self.rows.iter_mut().zip(cells) {
                    if let Some(cell) = cell {
                        row.cells[cell].grid_span += 1;
                    }
                }
                return col + 1;
            }
            left = right;
        }
        self.grid_cols.len()
    }

    /// Divides a cell, and those merged with it, at places from the left of the table.
    pub fn split_down(
        &mut self,
        row: usize,
        cell: usize,
        places: &[Twip],
        mut new: impl FnMut() -> NodeId,
    ) {
        let first = self.columns_of(row, cell).start;
        let rows = self.rows_of(row, cell);
        let mut cuts: Vec<usize> = Vec::new();
        for &x in places {
            let before = self.grid_cols.len();
            let col = self.cut_grid(x);
            // A new column moves the ones after it.
            for cut in &mut cuts {
                if self.grid_cols.len() > before && *cut >= col {
                    *cut += 1;
                }
            }
            cuts.push(col);
        }
        for r in rows {
            let Some(c) = self.cell_at(r, first) else {
                continue;
            };
            let cols = self.columns_of(r, c);
            let mut edges = vec![cols.start];
            edges.extend(cuts.iter().filter(|c| **c > cols.start && **c < cols.end));
            edges.push(cols.end);
            edges.sort_unstable();
            edges.dedup();
            let old = self.rows[r].cells.remove(c);
            for (n, pair) in edges.windows(2).enumerate() {
                let mut part = old.clone();
                part.grid_span = (pair[1] - pair[0]) as u16;
                part.width = self.width_of(&(pair[0]..pair[1]));
                part.width_pct = None;
                if n > 0 {
                    part.blocks = vec![Block::Paragraph(new())];
                }
                self.rows[r].cells.insert(c + n, part);
            }
        }
    }

    /// Divides a cell into `parts` below each other. A cell of several rows is divided between
    /// them; otherwise rows are added, over which the other cells reach.
    pub fn split_across(
        &mut self,
        row: usize,
        cell: usize,
        parts: usize,
        mut new: impl FnMut() -> NodeId,
    ) {
        let col = self.columns_of(row, cell).start;
        let rows = self.rows_of(row, cell);
        let mut have = rows.len();
        while have < parts {
            let last = rows.start + have - 1;
            self.add_row_inside(last, &mut new);
            have += 1;
        }
        for (n, r) in (rows.start..rows.start + have).enumerate() {
            let Some(c) = self.cell_at(r, col) else {
                continue;
            };
            // The rows go to the parts as evenly as possible.
            let part = n * parts / have;
            let starts = n == 0 || (n - 1) * parts / have != part;
            let alone = starts && (n + 1 >= have || (n + 1) * parts / have != part);
            self.rows[r].cells[c].v_merge = match (starts, alone) {
                (_, true) => VMerge::None,
                (true, false) => VMerge::Restart,
                (false, _) => VMerge::Continue,
            };
        }
    }

    /// Adds a row below `row` that all of its cells reach into.
    fn add_row_inside(&mut self, row: usize, new: &mut impl FnMut() -> NodeId) {
        let mut below = self.rows[row].clone();
        for (cell, copy) in self.rows[row].cells.iter_mut().zip(&mut below.cells) {
            if cell.v_merge == VMerge::None {
                cell.v_merge = VMerge::Restart;
            }
            copy.v_merge = VMerge::Continue;
            copy.blocks = vec![Block::Paragraph(new())];
        }
        if let Some(height) = self.rows[row].height {
            let half = Twip(height.0 / 2);
            self.rows[row].height = Some(half);
            below.height = Some(height - half);
        }
        below.is_header = false;
        self.rows.insert(row + 1, below);
    }

    /// Puts empty rows before row `at`, made like the row `like` next to it. `new` makes a
    /// paragraph for a cell like the given one.
    pub fn insert_rows(
        &mut self,
        at: usize,
        count: usize,
        like: usize,
        mut new: impl FnMut(&TableCell) -> NodeId,
    ) {
        let Some(model) = self.rows.get(like) else {
            return;
        };
        let mut row = TableRow {
            is_header: false,
            ..model.clone()
        };
        for cell in 0..row.cells.len() {
            let covered = self.rows_of(like, cell);
            // Cells merged across this place reach over the new rows as well.
            row.cells[cell].v_merge = if covered.start < at && at < covered.end {
                VMerge::Continue
            } else {
                VMerge::None
            };
        }
        for _ in 0..count {
            let mut row = row.clone();
            for cell in &mut row.cells {
                let id = new(cell);
                cell.blocks = vec![Block::Paragraph(id)];
            }
            self.rows.insert(at.min(self.rows.len()), row);
        }
    }

    /// Puts empty columns before column `at`, made like the column `like` next to it. The table
    /// keeps its width. Cells merged across this place become wider.
    pub fn insert_columns(
        &mut self,
        at: usize,
        count: usize,
        like: usize,
        mut new: impl FnMut(&TableCell) -> NodeId,
    ) {
        let total: i64 = self.grid_cols.iter().map(|w| i64::from(w.0)).sum();
        if let Some(width) = self.grid_cols.get(like).copied() {
            let at = at.min(self.grid_cols.len());
            self.grid_cols.splice(at..at, vec![width; count]);
            let grown = (total + i64::from(width.0) * count as i64).max(1);
            for w in &mut self.grid_cols {
                w.0 = (i64::from(w.0) * total / grown).max(120) as i32;
            }
        }
        for row in 0..self.rows.len() {
            let cells = self.rows[row].cells.len();
            let own = |c: usize| self.columns_of(row, c);
            if let Some(c) = (0..cells).find(|&c| own(c).start < at && at < own(c).end) {
                self.rows[row].cells[c].grid_span += count as u16;
                continue;
            }
            let place = (0..cells).find(|&c| own(c).start >= at).unwrap_or(cells);
            let Some(model) = self.cell_at(row, like).or(cells.checked_sub(1)) else {
                continue;
            };
            let model = TableCell {
                grid_span: 1,
                v_merge: VMerge::None,
                spacer: false,
                ..self.rows[row].cells[model].clone()
            };
            let added = (0..count).map(|_| TableCell {
                blocks: vec![Block::Paragraph(new(&model))],
                ..model.clone()
            });
            let added: Vec<TableCell> = added.collect();
            self.rows[row].cells.splice(place..place, added);
        }
        self.fit_cells();
    }

    /// Makes the widths of the cells agree with the grid.
    pub fn fit_cells(&mut self) {
        for row in 0..self.rows.len() {
            for cell in 0..self.rows[row].cells.len() {
                let width = self.width_of(&self.columns_of(row, cell));
                if let Some(width) = width.filter(|w| w.0 > 0) {
                    self.rows[row].cells[cell].width = Some(width);
                    self.rows[row].cells[cell].width_pct = None;
                }
            }
        }
    }

    /// Takes rows out. Returns the paragraphs in them.
    pub fn remove_rows(&mut self, rows: Range<usize>) -> Vec<NodeId> {
        let rows = rows.start..rows.end.min(self.rows.len());
        let mut gone = Vec::new();
        for row in rows.clone() {
            for cell in 0..self.rows[row].cells.len() {
                let covered = self.rows_of(row, cell);
                let start = covered.start == row;
                if start && covered.end > rows.end {
                    // The cell goes on below, so it begins there from now on.
                    let blocks = std::mem::take(&mut self.rows[row].cells[cell].blocks);
                    let col = self.columns_of(row, cell).start;
                    if let Some(c) = self.cell_at(rows.end, col) {
                        let below = &mut self.rows[rows.end].cells[c];
                        gone.extend(paragraphs(&std::mem::replace(&mut below.blocks, blocks)));
                    }
                }
                gone.extend(paragraphs(&self.rows[row].cells[cell].blocks));
            }
        }
        self.rows.drain(rows);
        self.mend_merges();
        gone
    }

    /// Takes columns out. Returns the paragraphs in them.
    pub fn remove_columns(&mut self, cols: Range<usize>) -> Vec<NodeId> {
        let mut gone = Vec::new();
        for row in 0..self.rows.len() {
            for cell in (0..self.rows[row].cells.len()).rev() {
                let own = self.columns_of(row, cell);
                let lost = own
                    .end
                    .min(cols.end)
                    .saturating_sub(own.start.max(cols.start));
                if lost == 0 {
                    continue;
                }
                if lost == own.len() {
                    let cell = self.rows[row].cells.remove(cell);
                    gone.extend(paragraphs(&cell.blocks));
                } else {
                    let cell = &mut self.rows[row].cells[cell];
                    cell.grid_span -= lost as u16;
                    cell.width = None;
                }
            }
        }
        let end = cols.end.min(self.grid_cols.len());
        if cols.start < end {
            self.grid_cols.drain(cols.start..end);
        }
        self.rows.retain(|r| !r.cells.is_empty());
        self.mend_merges();
        gone
    }

    /// Takes the cells of a block out; those to the right move over.
    pub fn remove_cells(&mut self, block: &CellBlock) -> Vec<NodeId> {
        let mut gone = Vec::new();
        for (row, cell) in self.cells_in(block).into_iter().rev() {
            let cell = self.rows[row].cells.remove(cell);
            gone.extend(paragraphs(&cell.blocks));
        }
        self.rows.retain(|r| !r.cells.is_empty());
        self.mend_merges();
        gone
    }

    /// Empties the cells of a block and moves up what is in the cells below.
    pub fn pull_up(&mut self, block: &CellBlock, mut new: impl FnMut() -> NodeId) -> Vec<NodeId> {
        let mut gone = Vec::new();
        for (row, cell) in self.cells_in(block) {
            gone.extend(paragraphs(&std::mem::take(
                &mut self.rows[row].cells[cell].blocks,
            )));
        }
        for col in block.cols.clone() {
            for row in block.rows.start..self.rows.len() {
                let Some(cell) = self.cell_at(row, col) else {
                    continue;
                };
                if self.columns_of(row, cell).start != col {
                    continue;
                }
                let from = row + block.rows.len();
                let below = self.cell_at(from, col);
                let blocks = below.map(|c| std::mem::take(&mut self.rows[from].cells[c].blocks));
                let mut blocks = blocks.unwrap_or_default();
                if blocks.is_empty() {
                    blocks.push(Block::Paragraph(new()));
                }
                self.rows[row].cells[cell].blocks = blocks;
            }
        }
        gone
    }

    /// Puts right cells that go on from nothing, or begin and do not go on.
    fn mend_merges(&mut self) {
        for row in 0..self.rows.len() {
            for cell in 0..self.rows[row].cells.len() {
                let cols = self.columns_of(row, cell);
                let merge_at = |r: usize| {
                    let c = self.cell_at(r, cols.start)?;
                    (self.columns_of(r, c) == cols).then(|| self.rows[r].cells[c].v_merge)
                };
                let above = row > 0 && merge_at(row - 1).is_some_and(|m| m != VMerge::None);
                let below = merge_at(row + 1) == Some(VMerge::Continue);
                let own = self.rows[row].cells[cell].v_merge;
                self.rows[row].cells[cell].v_merge = match own {
                    VMerge::Continue if !above && below => VMerge::Restart,
                    VMerge::Continue if !above => VMerge::None,
                    VMerge::Restart if !below => VMerge::None,
                    own => own,
                };
            }
        }
    }

    /// Gives lines of a block another look. Cells next to it get the same, as two cells share
    /// each line.
    pub fn set_lines(&mut self, block: &CellBlock, sides: &[CellSide], line: &BorderSpec) {
        let on = |side| sides.contains(&side);
        for (row, cell) in self.cells_in(block) {
            let cols = self.columns_of(row, cell);
            let rows = self.rows_of(row, cell);
            let inner = |from: usize, to: usize| from > to;
            let top = if inner(row, block.rows.start) {
                on(CellSide::InsideAcross) && row == rows.start
            } else {
                on(CellSide::Top)
            };
            let bottom = if inner(block.rows.end, row + 1) {
                on(CellSide::InsideAcross) && row + 1 == rows.end
            } else {
                on(CellSide::Bottom)
            };
            let left = if inner(cols.start, block.cols.start) {
                on(CellSide::InsideDown)
            } else {
                on(CellSide::Left)
            };
            let right = if inner(block.cols.end, cols.end) {
                on(CellSide::InsideDown)
            } else {
                on(CellSide::Right)
            };
            let own = &mut self.rows[row].cells[cell];
            for (wanted, slot) in [
                (top, &mut own.borders.top),
                (bottom, &mut own.borders.bottom),
                (left, &mut own.borders.left),
                (right, &mut own.borders.right),
            ] {
                if wanted {
                    *slot = Some(line.clone());
                }
            }
            for (n, side) in [CellSide::DiagonalDown, CellSide::DiagonalUp]
                .into_iter()
                .enumerate()
            {
                if on(side) {
                    own.diagonals[n] = (line.style != BorderStyle::None).then(|| line.clone());
                }
            }
            if top && row == block.rows.start && row > 0 {
                for (r, c) in self.cells_in(&CellBlock {
                    rows: row - 1..row,
                    cols: cols.clone(),
                }) {
                    self.rows[r].cells[c].borders.bottom = Some(line.clone());
                }
            }
            if bottom && row + 1 == block.rows.end && row + 1 < self.rows.len() {
                for (r, c) in self.cells_in(&CellBlock {
                    rows: row + 1..row + 2,
                    cols: cols.clone(),
                }) {
                    self.rows[r].cells[c].borders.top = Some(line.clone());
                }
            }
            if left && cols.start == block.cols.start && cell > 0 {
                self.rows[row].cells[cell - 1].borders.right = Some(line.clone());
            }
            if right
                && cols.end == block.cols.end
                && let Some(next) = self.rows[row].cells.get_mut(cell + 1)
            {
                next.borders.left = Some(line.clone());
            }
        }
    }

    /// An empty row with the cells of `like`.
    pub fn empty_row(like: &TableRow, mut new: impl FnMut() -> NodeId) -> TableRow {
        let mut row = like.clone();
        row.is_header = false;
        for cell in &mut row.cells {
            cell.blocks = vec![Block::Paragraph(new())];
            cell.v_merge = VMerge::None;
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cells hold the paragraphs 11, 12, 13, 21 and so on.
    fn table(rows: usize, cols: usize) -> Table {
        let cell = |r: usize, c: usize| TableCell::simple(NodeId((r * 10 + c + 11) as u64));
        Table {
            grid_cols: vec![Twip(1000); cols],
            rows: (0..rows)
                .map(|r| TableRow {
                    cells: (0..cols).map(|c| cell(r, c)).collect(),
                    ..TableRow::default()
                })
                .collect(),
            ..Table::default()
        }
    }

    fn ids(from: u64) -> impl FnMut() -> NodeId {
        let mut next = from;
        move || {
            next += 1;
            NodeId(next)
        }
    }

    fn block(rows: Range<usize>, cols: Range<usize>) -> CellBlock {
        CellBlock { rows, cols }
    }

    /// Every row as its cells: columns, and `v` for merged from above.
    fn shape(t: &Table) -> Vec<String> {
        let cell = |c: &TableCell| {
            let mark = match c.v_merge {
                VMerge::None => "",
                VMerge::Restart => "r",
                VMerge::Continue => "v",
            };
            format!("{}{mark}", c.grid_span)
        };
        let row = |r: &TableRow| r.cells.iter().map(cell).collect::<Vec<_>>().join(" ");
        t.rows.iter().map(row).collect()
    }

    #[test]
    fn merging_keeps_all_text() {
        let mut t = table(3, 3);
        let gone = t.merge_block(&block(0..2, 0..2), |id| id == NodeId(12), ids(100));
        assert_eq!(shape(&t), ["2r 1", "2v 1", "1 1 1"]);
        let kept: Vec<NodeId> = paragraphs(&t.rows[0].cells[0].blocks).collect();
        assert_eq!(kept, [NodeId(11), NodeId(21), NodeId(22)]);
        // The empty paragraph is used again for the cell below.
        assert_eq!(gone, []);
        assert_eq!(t.rows[1].cells[0].blocks, [Block::Paragraph(NodeId(12))]);
        // Touching a merged cell takes all of it.
        assert_eq!(t.block_between((1, 1), (2, 1)), block(0..3, 0..3));
        assert_eq!(t.block_between((1, 0), (2, 1)), block(0..3, 0..2));
    }

    #[test]
    fn merging_whole_rows_leaves_one() {
        let mut t = table(3, 2);
        t.merge_block(&block(0..2, 0..2), |_| false, ids(100));
        assert_eq!(shape(&t), ["2", "1 1"]);
        assert_eq!(t.rows[0].cells[0].blocks.len(), 4);
    }

    #[test]
    fn splitting_in_both_directions() {
        let mut t = table(2, 2);
        t.split_down(0, 0, &[Twip(500)], ids(100));
        assert_eq!(shape(&t), ["1 1 1", "2 1"]);
        assert_eq!(t.grid_cols, [500, 500, 1000].map(Twip));
        t.split_across(0, 1, 2, ids(200));
        assert_eq!(shape(&t), ["1r 1 1r", "1v 1 1v", "2 1"]);
        // And back again.
        t.merge_block(&block(0..2, 1..2), |id| id.0 > 200, ids(300));
        assert_eq!(shape(&t), ["1r 1r 1r", "1v 1v 1v", "2 1"]);
        t.split_across(0, 0, 2, ids(400));
        assert_eq!(shape(&t)[..2], ["1 1r 1r", "1 1v 1v"]);
    }

    #[test]
    fn removing_rows_columns_and_cells() {
        let mut t = table(3, 3);
        t.merge_block(&block(0..3, 0..1), |id| id.0 != 11, ids(100));
        // The merged cell loses its first row but not its text.
        let gone = t.remove_rows(0..1);
        assert_eq!(shape(&t), ["1r 1 1", "1v 1 1"]);
        assert_eq!(t.rows[0].cells[0].blocks, [Block::Paragraph(NodeId(11))]);
        assert!(gone.contains(&NodeId(12)) && !gone.contains(&NodeId(11)));
        t.remove_rows(1..2);
        assert_eq!(shape(&t), ["1 1 1"]);

        let mut t = table(2, 3);
        t.merge_block(&block(0..1, 0..2), |_| false, ids(100));
        t.remove_columns(1..2);
        assert_eq!(shape(&t), ["1 1", "1 1"]);
        assert_eq!(t.remove_cells(&block(0..1, 0..1)).len(), 2);
        assert_eq!(shape(&t), ["1", "1 1"]);

        let mut t = table(3, 2);
        assert_eq!(t.pull_up(&block(0..1, 0..1), ids(100)), [NodeId(11)]);
        assert_eq!(t.rows[0].cells[0].blocks, [Block::Paragraph(NodeId(21))]);
        assert_eq!(t.rows[2].cells[0].blocks, [Block::Paragraph(NodeId(101))]);
        assert_eq!(t.rows[2].cells[1].blocks, [Block::Paragraph(NodeId(32))]);
    }

    #[test]
    fn lines_are_shared_with_the_cells_next_to_them() {
        let mut t = table(3, 3);
        let line = BorderSpec {
            style: BorderStyle::Double,
            ..no_border()
        };
        t.set_lines(&block(1..2, 1..2), &[CellSide::Top, CellSide::Right], &line);
        let lined = |r: usize, c: usize| {
            let b = &t.rows[r].cells[c].borders;
            [&b.top, &b.bottom, &b.left, &b.right].map(Option::is_some)
        };
        assert_eq!(lined(1, 1), [true, false, false, true]);
        assert_eq!(lined(0, 1), [false, true, false, false]);
        assert_eq!(lined(1, 2), [false, false, true, false]);
        assert_eq!(lined(0, 0), [false; 4]);
        t.set_lines(&block(0..3, 0..3), &CellSide::INSIDE, &line);
        let b = &t.rows[0].cells[0].borders;
        assert!(b.top.is_none() && b.left.is_none() && b.right.is_some() && b.bottom.is_some());
    }
}
