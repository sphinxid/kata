use std::sync::Arc;

use kata_model::{
    Block, BorderSpec, BorderStyle, CellBorders, CellDirection, CellMargins, CellVerticalAlign,
    ChangeShown, Document, ListCounterEvaluator, ObjectTransform, RevisionKind, Table, TableAlign,
    TableAutoFit, TableCell, Theme, VMerge, resolve_border_conflict,
};
use kata_primitives::{Color, NodeId, RectTwip, Twip};
use serde::{Deserialize, Serialize};

use crate::display::DrawCommand;
use crate::fonts::FontDatabase;
use crate::margins::PageFields;
use crate::objects::PlacedText;
use crate::paginator::with_page_texts;
use crate::paginator::{PlacedLine, emit_placed_line_commands};
use crate::paragraph::{LineBox, ParagraphLayouter};

/// The margins that apply to a cell.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sides {
    pub top: Twip,
    pub left: Twip,
    pub bottom: Twip,
    pub right: Twip,
}

impl Sides {
    fn of(table: &Table, cell: &TableCell) -> Self {
        let margins = cell.margins.or(table.cell_margins).or(CellMargins::WORD);
        let side = |v: Option<Twip>| v.unwrap_or(Twip::ZERO);
        Self {
            top: side(margins.top),
            left: side(margins.left),
            bottom: side(margins.bottom),
            right: side(margins.right),
        }
    }
}

/// A line of text in a cell, placed from the top of the contents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellLine {
    pub top: Twip,
    pub line: Arc<LineBox>,
}

/// Keeps the text of a dark cell readable, also in tables inside it.
fn stand_out(lines: &mut [CellLine], tables: &mut [LaidOutTable], behind: Color) {
    for line in lines {
        Arc::make_mut(&mut line.line).stand_out(Some(behind));
    }
    let cells = tables.iter_mut().flat_map(|t| &mut t.rows);
    for cell in cells.flat_map(|r| &mut r.cells) {
        stand_out(&mut cell.lines, &mut cell.nested_tables, behind);
    }
}

#[derive(Default)]
struct CellContents {
    lines: Vec<CellLine>,
    nested_tables: Vec<LaidOutTable>,
    nested_tops: Vec<Twip>,
    height: Twip,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaidOutCell {
    /// Its place in the row of the document.
    #[serde(default)]
    pub index: usize,
    /// Counted from the left, also in tables that run from right to left.
    pub grid_col: usize,
    pub grid_span: u16,
    pub v_merge: VMerge,
    pub x_rel: Twip,
    pub width: Twip,
    pub margins: Sides,
    pub shading: Option<Color>,
    pub borders: CellBorders,
    pub v_align: CellVerticalAlign,
    #[serde(default)]
    pub diagonals: [Option<BorderSpec>; 2],
    #[serde(default)]
    pub direction: CellDirection,
    #[serde(default)]
    pub spacer: bool,
    /// Flattened visual lines belonging to paragraphs in this cell.
    pub lines: Vec<CellLine>,
    /// Nested laid-out tables inside this cell (`TC-TBL-002`).
    pub nested_tables: Vec<LaidOutTable>,
    /// Where each nested table starts, from the top of the contents.
    pub nested_tops: Vec<Twip>,
    pub content_height: Twip,
    pub natural_height: Twip,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaidOutRow {
    pub row_index: usize,
    pub is_header: bool,
    pub cant_split: bool,
    /// Text that does not fit is cut off.
    #[serde(default)]
    pub exact: bool,
    pub height: Twip,
    pub cells: Vec<LaidOutCell>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaidOutTable {
    pub table_id: NodeId,
    /// From the left edge of the text area to that of the table.
    #[serde(default)]
    pub indent: Twip,
    pub col_widths: Vec<Twip>,
    pub total_width: Twip,
    pub rows: Vec<LaidOutRow>,
}

impl LaidOutTable {
    pub(crate) fn height(&self) -> Twip {
        self.rows
            .iter()
            .map(|r| r.height)
            .fold(Twip::ZERO, |a, b| a + b)
    }

    /// The height of a cell in the rows shown on one page.
    fn shown_height(&self, cell: &LaidOutCell, rows: &[usize], position: usize) -> Twip {
        let mut height = self.rows[rows[position]].height;
        if cell.v_merge != VMerge::None {
            // Centre in all of the merged rows, not just the first.
            for row in &rows[position + 1..] {
                let row = &self.rows[*row];
                let below = row.cells.iter().find(|c| c.grid_col == cell.grid_col);
                if below.is_none_or(|c| c.v_merge != VMerge::Continue) {
                    break;
                }
                height += row.height;
            }
        }
        height
    }

    /// Where the contents of a cell go.
    fn room(&self, cell: &LaidOutCell, rows: &[usize], position: usize, x: Twip, y: Twip) -> Room {
        let m = cell.margins;
        let high = (self.shown_height(cell, rows, position) - m.top - m.bottom).max_zero();
        let wide = (cell.width - m.left - m.right).max_zero();
        let (left, top) = (x + cell.x_rel + m.left, y + m.top);
        let (frame, transform) = match cell.direction {
            CellDirection::Across => (
                RectTwip::new(left, top, wide, high),
                ObjectTransform::default(),
            ),
            direction => {
                let degrees = if direction == CellDirection::Down {
                    90.0
                } else {
                    270.0
                };
                let shift = Twip((wide.0 - high.0) / 2);
                (
                    RectTwip::new(left + shift, top - shift, high, wide),
                    ObjectTransform::default().with_degrees(degrees),
                )
            }
        };
        let free = (frame.height - cell.content_height).max_zero();
        let down = match cell.v_align {
            CellVerticalAlign::Top => Twip::ZERO,
            CellVerticalAlign::Center => Twip(free.0 / 2),
            CellVerticalAlign::Bottom => free,
        };
        Room {
            frame,
            transform,
            top: frame.y + down,
        }
    }

    /// The cells shown on a page. One that is merged over rows is there once.
    pub fn placed_cells(&self, rows: &[usize], x: Twip, y: Twip) -> Vec<PlacedCell> {
        let mut top = y;
        let mut placed = Vec::new();
        for (position, &r) in rows.iter().enumerate() {
            for cell in &self.rows[r].cells {
                if (cell.v_merge == VMerge::Continue && position > 0) || cell.spacer {
                    continue;
                }
                let height = self.shown_height(cell, rows, position);
                placed.push(PlacedCell {
                    row: r,
                    cell: cell.index,
                    rect: RectTwip::new(x + cell.x_rel, top, cell.width, height),
                });
            }
            top += self.rows[r].height;
        }
        placed
    }

    /// All lines of the grid between or around cells, also those that do not show.
    pub fn edges(&self, rows: &[usize], x: Twip, y: Twip, theme: &Theme) -> Vec<Edge> {
        let columns = self.col_widths.len();
        let mut lefts = vec![x];
        for w in &self.col_widths {
            lefts.push(lefts[lefts.len() - 1] + *w);
        }
        let mut tops = vec![y];
        for &r in rows {
            tops.push(tops[tops.len() - 1] + self.rows[r].height);
        }
        // Which cell covers a column of a row.
        let owners: Vec<Vec<Option<&LaidOutCell>>> = rows
            .iter()
            .map(|&r| {
                let mut row = vec![None; columns];
                for cell in &self.rows[r].cells {
                    let end = cell.grid_col + usize::from(cell.grid_span.max(1));
                    for slot in &mut row[cell.grid_col.min(columns)..end.min(columns)] {
                        *slot = Some(cell);
                    }
                }
                row
            })
            .collect();
        let at = |row: usize, col: usize| owners.get(row).and_then(|r| r.get(col)).copied()?;
        let visible = |a: Option<&LaidOutCell>, b: Option<&LaidOutCell>| {
            a.is_some_and(|c| !c.spacer) || b.is_some_and(|c| !c.spacer)
        };
        let mut edges: Vec<Edge> = Vec::new();
        // Columns of tables in PDF files are found by where these lines end, so those of one row
        // only become one line below or above a wide cell.
        let mut add = |from: (Twip, Twip),
                       to: (Twip, Twip),
                       border: Option<BorderSpec>,
                       on: bool| {
            match edges.last_mut() {
                Some(last) if on && last.to == from && last.border == border => last.to = to,
                _ => edges.push(Edge { from, to, border }),
            }
        };
        let cut_above = rows.first().is_some_and(|r| *r > 0);
        let cut_below = rows.last().is_some_and(|r| r + 1 < self.rows.len());
        for (k, y) in tops.iter().enumerate().take(rows.len() + 1) {
            for col in 0..columns {
                let above = k.checked_sub(1).and_then(|r| at(r, col));
                let below = at(k, col);
                let merged =
                    above.is_some() && below.is_some_and(|c| c.v_merge == VMerge::Continue);
                if merged || !visible(above, below) {
                    continue;
                }
                let own = above.and_then(|c| c.borders.bottom.as_ref());
                let next = below.and_then(|c| c.borders.top.as_ref());
                // A table that goes on is closed at the end of the page.
                let own = own.or_else(|| {
                    above
                        .filter(|_| k == rows.len() && cut_below)
                        .and_then(|c| c.borders.top.as_ref())
                });
                let next = next.or_else(|| {
                    below
                        .filter(|_| k == 0 && cut_above)
                        .and_then(|c| c.borders.bottom.as_ref())
                });
                let border = resolve_border_conflict(own, next, theme);
                // Within a cell on both sides.
                let begins = |c: Option<&LaidOutCell>| c.is_none_or(|c| c.grid_col == col);
                let on = !begins(above) && !begins(below)
                    || (above.is_none() || below.is_none()) && !begins(above.or(below));
                add((lefts[col], *y), (lefts[col + 1], *y), border, on);
            }
        }
        for (col, x) in lefts.iter().enumerate().take(columns + 1) {
            for row in 0..rows.len() {
                let left = col.checked_sub(1).and_then(|c| at(row, c));
                let right = at(row, col);
                let same = matches!((left, right), (Some(a), Some(b)) if std::ptr::eq(a, b));
                if same || !visible(left, right) {
                    continue;
                }
                let border = resolve_border_conflict(
                    left.and_then(|c| c.borders.right.as_ref()),
                    right.and_then(|c| c.borders.left.as_ref()),
                    theme,
                );
                add((*x, tops[row]), (*x, tops[row + 1]), border, false);
            }
        }
        edges
    }
}

/// Room for the contents of a cell, before it is turned.
struct Room {
    frame: RectTwip,
    transform: ObjectTransform,
    /// Where the first line begins.
    top: Twip,
}

/// A line of the grid of a table on the page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edge {
    pub from: (Twip, Twip),
    pub to: (Twip, Twip),
    pub border: Option<BorderSpec>,
}

/// A cell on the page, by row and place in the row.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedCell {
    pub row: usize,
    pub cell: usize,
    pub rect: RectTwip,
}

/// Placed table slice on a concrete page (supports cross-page splits & repeating headers — `TC-TBL-003`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedTableSlice {
    pub table_id: NodeId,
    pub x: Twip,
    pub y: Twip,
    pub width: Twip,
    pub height: Twip,
    pub row_indices: Vec<usize>,
    #[serde(default)]
    pub col_widths: Vec<Twip>,
    #[serde(default)]
    pub row_heights: Vec<Twip>,
    pub repeated_header_rows: usize,
    pub is_continuation: bool,
    #[serde(default)]
    pub cells: Vec<PlacedCell>,
    /// Lines of the grid without a border.
    #[serde(default)]
    pub bare: Vec<Edge>,
}

pub struct TableLayouter;

impl TableLayouter {
    /// Lays out a table (including arbitrary nested tables up to depth 8 — `TC-TBL-002`)
    /// using two-pass `AutoFit` column solving (`Fixed`, `Contents`, `Window`),
    /// conditional Table Styles (`TC-STY-005`), and OOXML §17.4.40 border conflict resolution (`TC-TBL-006`).
    pub fn layout_table(
        doc: &Document,
        table: &Table,
        fonts: &FontDatabase,
        available_width: Twip,
        depth: usize,
    ) -> LaidOutTable {
        let mut lists = ListCounterEvaluator::new();
        let fields = PageFields::default();
        Self::layout_table_with_lists(
            doc,
            table,
            fonts,
            available_width,
            depth,
            &mut lists,
            fields,
        )
    }

    /// Like [`Self::layout_table`], continuing the numbering of the lists before the table.
    pub fn layout_table_with_lists(
        doc: &Document,
        table: &Table,
        fonts: &FontDatabase,
        available_width: Twip,
        depth: usize,
        lists: &mut ListCounterEvaluator,
        fields: PageFields<'_>,
    ) -> LaidOutTable {
        let avail = available_width.max(Twip(360));
        let col_count = table
            .grid_cols
            .len()
            .max(
                table
                    .rows
                    .iter()
                    .map(|r| r.cells.iter().map(|c| usize::from(c.grid_span)).sum())
                    .max()
                    .unwrap_or(1),
            )
            .max(1);

        // Pass 1: Solve column widths according to TableAutoFit mode (`TC-TBL-005`)
        let col_widths = solve_column_widths(doc, table, fonts, avail, col_count);
        let total_width: Twip = col_widths.iter().copied().fold(Twip::ZERO, |a, b| a + b);

        // Prefix x offsets per grid column
        let mut col_x = Vec::with_capacity(col_count + 1);
        let mut cx = Twip::ZERO;
        for &w in &col_widths {
            col_x.push(cx);
            cx += w;
        }
        col_x.push(cx);

        let table_style = table
            .style_id
            .as_deref()
            .and_then(|id| doc.table_styles.get(id));
        let flags = table.style_flags();
        let row_count = table.rows.len();

        // Pass 2: Lay out every cell & compute row heights (accounting for vMerge spans)
        let mut laid_rows = Vec::with_capacity(row_count);
        for (r_idx, row) in table.rows.iter().enumerate() {
            let mut cursor_col = 0_usize;
            let mut cells = Vec::with_capacity(row.cells.len());
            let mut max_row_h = match row.height {
                Some(height) if row.exact => height.max(Twip(20)),
                height => height.unwrap_or(Twip(260)).max(Twip(180)),
            };

            for (index, cell) in row.cells.iter().enumerate() {
                let span = usize::from(cell.grid_span.max(1));
                let start_col = cursor_col.min(col_count.saturating_sub(1));
                let end_col = (start_col + span).min(col_count);
                let x_rel = col_x[start_col];
                let cell_w = (col_x[end_col] - x_rel).max(Twip(120));
                let margins = Sides::of(table, cell);
                let inner_w = (cell_w - margins.left - margins.right).max(Twip(40));

                // Resolve conditional table style + table borders + direct cell overrides
                let mut resolved_shading = None;
                let mut borders = CellBorders::default();
                if let Some(ts) = table_style {
                    let col = kata_model::table_style::style_column(start_col..end_col, col_count);
                    let cs = ts.resolve_cell(r_idx, row_count, col, col_count, flags, &doc.theme);
                    resolved_shading = cs.shading;
                    borders.merge_from(&cs.borders);
                }
                borders.merge_from(&table.borders);
                borders.merge_from(&table.outer_borders.on_outline(
                    r_idx,
                    start_col..end_col,
                    (row_count, col_count),
                ));
                if let Some(sh) = &cell.shading {
                    let color = sh.resolve(&doc.theme, Color::TRANSPARENT);
                    resolved_shading = Some(color).filter(|c| c.a > 0);
                }
                let change = row.revision.as_ref();
                match change.filter(|r| doc.change_shown(r) == ChangeShown::Marked) {
                    Some(r) if r.kind == RevisionKind::Insert => {
                        resolved_shading = Some(Color::rgb(0xDC, 0xEE, 0xFA));
                    }
                    Some(_) => resolved_shading = Some(Color::rgb(0xFA, 0xDC, 0xE4)),
                    None => {}
                }
                borders.merge_from(&cell.borders);

                let turned = cell.direction != CellDirection::Across;
                // Turned lines are as long as the cell is high.
                let line_w = if turned {
                    let own = row.height.map(|h| h - margins.top - margins.bottom);
                    let natural = || natural_width(doc, cell, fonts).min(MOST_TURNED);
                    own.unwrap_or_else(natural).max(Twip(240))
                } else {
                    inner_w
                };
                let mut contents = if cell.v_merge == VMerge::Continue || cell.spacer {
                    CellContents::default()
                } else {
                    Self::layout_cell(doc, cell, fonts, line_w, depth, lists, fields)
                };
                if let Some(color) = resolved_shading {
                    stand_out(&mut contents.lines, &mut contents.nested_tables, color);
                }
                let content_h = if turned { line_w } else { contents.height };

                let cell_nat_h = (content_h + margins.top + margins.bottom).max(Twip(220));
                if cell.v_merge == VMerge::None && !row.exact && cell_nat_h > max_row_h {
                    max_row_h = cell_nat_h;
                }

                cells.push(LaidOutCell {
                    index,
                    grid_col: start_col,
                    grid_span: cell.grid_span,
                    v_merge: cell.v_merge,
                    x_rel,
                    width: cell_w,
                    margins,
                    shading: resolved_shading,
                    borders,
                    v_align: cell.v_align,
                    diagonals: cell.diagonals.clone(),
                    direction: cell.direction,
                    spacer: cell.spacer,
                    lines: contents.lines,
                    nested_tables: contents.nested_tables,
                    nested_tops: contents.nested_tops,
                    content_height: contents.height,
                    natural_height: cell_nat_h,
                });

                cursor_col = end_col;
            }

            laid_rows.push(LaidOutRow {
                row_index: r_idx,
                is_header: row.is_header,
                cant_split: row.cant_split,
                exact: row.exact && row.height.is_some(),
                height: max_row_h,
                cells,
            });
        }

        // Adjust row heights for vertically merged cells (`vMerge::Restart..Continue`)
        // so tall merged cells expand cleanly across their spanned rows (`TC-TBL-004`).
        let mut r = 0;
        while r < laid_rows.len() {
            let restart_cells: Vec<(usize, Twip)> = laid_rows[r]
                .cells
                .iter()
                .filter(|c| c.v_merge == VMerge::Restart)
                .map(|c| (c.grid_col, c.natural_height))
                .collect();
            for (gcol, needed_h) in restart_cells {
                let mut end_r = r;
                while end_r + 1 < laid_rows.len()
                    && laid_rows[end_r + 1]
                        .cells
                        .iter()
                        .any(|c| c.grid_col == gcol && c.v_merge == VMerge::Continue)
                {
                    end_r += 1;
                }
                let span_h: Twip = laid_rows[r..=end_r]
                    .iter()
                    .map(|row| row.height)
                    .fold(Twip::ZERO, |a, b| a + b);
                if needed_h > span_h && !laid_rows[end_r].exact {
                    laid_rows[end_r].height += needed_h - span_h;
                }
            }
            r += 1;
        }

        let mut col_widths = col_widths;
        if table.right_to_left {
            col_widths.reverse();
            for cell in laid_rows.iter_mut().flat_map(|r| &mut r.cells) {
                cell.x_rel = total_width - cell.x_rel - cell.width;
                cell.grid_col =
                    col_count.saturating_sub(cell.grid_col + usize::from(cell.grid_span.max(1)));
                std::mem::swap(&mut cell.borders.left, &mut cell.borders.right);
                std::mem::swap(&mut cell.margins.left, &mut cell.margins.right);
            }
        }
        let free = avail - total_width;
        let indent = match (table.align, table.right_to_left) {
            (TableAlign::Left, false) => table.edge_indent(doc),
            (TableAlign::Center, _) => Twip(free.0 / 2),
            (TableAlign::Right, false) | (TableAlign::Left, true) => free,
            (TableAlign::Right, true) => Twip::ZERO,
        };
        LaidOutTable {
            table_id: table.id,
            indent,
            col_widths,
            total_width,
            rows: laid_rows,
        }
    }

    fn layout_cell(
        doc: &Document,
        cell: &TableCell,
        fonts: &FontDatabase,
        width: Twip,
        depth: usize,
        lists: &mut ListCounterEvaluator,
        fields: PageFields<'_>,
    ) -> CellContents {
        let mut out = CellContents::default();
        let mut space_after = Twip::ZERO;
        let mut style_above = None;
        for block in &cell.blocks {
            match block {
                Block::Paragraph(id) => {
                    let Some(paragraph) = doc.paragraph(*id) else {
                        continue;
                    };
                    let marker = doc
                        .resolve_paragraph_props(*id)
                        .and_then(|p| p.list_ref)
                        .and_then(|list| lists.next_marker(&doc.numbering, list));
                    let laid = ParagraphLayouter::layout_paragraph_full(
                        doc,
                        &with_page_texts(paragraph, fields.texts),
                        fonts,
                        width,
                        doc.settings.default_tab_stop,
                        marker,
                        &[],
                        Twip::ZERO,
                        fields.ctx,
                    );
                    let props = &laid.resolved_ppr;
                    let style = &paragraph.props.style_id;
                    if !(props.contextual_spacing && style_above == Some(style)) {
                        out.height += space_after.max(props.space_before);
                    }
                    space_after = props.space_after;
                    style_above = Some(style);
                    for line in laid.lines {
                        let top = out.height;
                        out.height += line.height;
                        out.lines.push(CellLine { top, line });
                    }
                }
                Block::Table(id) if depth < 8 => {
                    if let Some(table) = doc.tables.get(id) {
                        let laid = Self::layout_table_with_lists(
                            doc,
                            table,
                            fonts,
                            width,
                            depth + 1,
                            lists,
                            fields,
                        );
                        out.height += space_after;
                        out.nested_tops.push(out.height);
                        out.height += laid.height();
                        out.nested_tables.push(laid);
                        space_after = Twip::ZERO;
                        style_above = None;
                    }
                }
                Block::Table(_) => {}
            }
        }
        out.height += space_after;
        out
    }

    /// Collects absolute page-space `(x, y, LineBox)` entries for every paragraph inside the placed
    /// table rows (including nested tables) so mouse hit-testing, caret placement, and selection
    /// highlights work seamlessly inside table cells. Text in turned cells goes to `turned`.
    pub fn collect_rows_placed_lines(
        laid: &LaidOutTable,
        row_indices: &[usize],
        origin_x: Twip,
        origin_y: Twip,
        out_lines: &mut Vec<(Twip, Twip, Arc<LineBox>)>,
        turned: &mut Vec<PlacedText>,
    ) -> Twip {
        let mut cur_y = origin_y;
        for (slice_pos, &r_idx) in row_indices.iter().enumerate() {
            let row = &laid.rows[r_idx];
            for cell in &row.cells {
                if cell.lines.is_empty() && cell.nested_tables.is_empty() {
                    continue;
                }
                let room = laid.room(cell, row_indices, slice_pos, origin_x, cur_y);
                let left = room.frame.x;
                let mut own = Vec::new();
                for l in &cell.lines {
                    own.push((left, room.top + l.top, Arc::clone(&l.line)));
                }
                for (nt, offset) in cell.nested_tables.iter().zip(&cell.nested_tops) {
                    let all_rows: Vec<usize> = (0..nt.rows.len()).collect();
                    let (x, y) = (left + nt.indent, room.top + *offset);
                    Self::collect_rows_placed_lines(nt, &all_rows, x, y, &mut own, turned);
                }
                if cell.direction == CellDirection::Across {
                    out_lines.extend(own);
                } else {
                    let lines = own.into_iter();
                    turned.push(PlacedText {
                        float_id: 0,
                        frame: room.frame,
                        transform: room.transform,
                        lines: lines
                            .map(|(x, y, line)| PlacedLine { x, y, line })
                            .collect(),
                    });
                }
            }
            cur_y += row.height;
        }
        cur_y - origin_y
    }

    /// Emits `DrawCommand`s for a slice of rows of `laid` placed at `(origin_x, origin_y)`,
    /// applying OOXML §17.4.40 border conflict resolution across every shared edge (`TC-TBL-006`).
    #[allow(clippy::too_many_arguments)]
    pub fn emit_rows_display_commands(
        doc: &Document,
        fonts: &FontDatabase,
        body_rect: RectTwip,
        laid: &LaidOutTable,
        row_indices: &[usize],
        origin_x: Twip,
        origin_y: Twip,
        out_cmds: &mut Vec<DrawCommand>,
    ) -> Twip {
        // Shading goes below everything, as text of merged cells can reach into the next rows.
        let mut cur_y = origin_y;
        for r_idx in row_indices {
            let row = &laid.rows[*r_idx];
            for cell in row.cells.iter().filter(|c| !c.spacer) {
                if let Some(color) = cell.shading {
                    let x = origin_x + cell.x_rel;
                    out_cmds.push(DrawCommand::FillRect {
                        rect: RectTwip::new(x, cur_y, cell.width, row.height),
                        color,
                    });
                }
            }
            cur_y += row.height;
        }
        let total_slice_h = cur_y - origin_y;

        cur_y = origin_y;
        for (slice_pos, &r_idx) in row_indices.iter().enumerate() {
            let row = &laid.rows[r_idx];
            for cell in &row.cells {
                let height = laid.shown_height(cell, row_indices, slice_pos);
                let cx = origin_x + cell.x_rel;
                if cell.v_merge != VMerge::Continue || slice_pos == 0 {
                    let (l, t, r, b) = (cx, cur_y, cx + cell.width, cur_y + height);
                    for (line, (y0, y1)) in cell.diagonals.iter().zip([(t, b), (b, t)]) {
                        if let Some(line) = line {
                            emit_border_line(l, y0, r, y1, line, &doc.theme, out_cmds);
                        }
                    }
                }
                if cell.lines.is_empty() && cell.nested_tables.is_empty() {
                    continue;
                }
                let room = laid.room(cell, row_indices, slice_pos, origin_x, cur_y);
                if row.exact {
                    let shown = RectTwip::new(cx, cur_y, cell.width, height);
                    out_cmds.push(DrawCommand::PushClip(shown));
                }
                let turned = cell.direction != CellDirection::Across;
                if turned {
                    out_cmds.push(DrawCommand::PushTransform {
                        frame: room.frame,
                        transform: room.transform,
                    });
                }
                for l in &cell.lines {
                    let placed = PlacedLine {
                        x: room.frame.x,
                        y: room.top + l.top,
                        line: l.line.clone(),
                    };
                    emit_placed_line_commands(doc, fonts, body_rect, &placed, out_cmds);
                }
                for (nt, offset) in cell.nested_tables.iter().zip(&cell.nested_tops) {
                    let all_rows: Vec<usize> = (0..nt.rows.len()).collect();
                    Self::emit_rows_display_commands(
                        doc,
                        fonts,
                        body_rect,
                        nt,
                        &all_rows,
                        room.frame.x + nt.indent,
                        room.top + *offset,
                        out_cmds,
                    );
                }
                if turned {
                    out_cmds.push(DrawCommand::PopTransform);
                }
                if row.exact {
                    out_cmds.push(DrawCommand::PopClip);
                }
            }
            cur_y += row.height;
        }

        for edge in laid.edges(row_indices, origin_x, origin_y, &doc.theme) {
            if let Some(border) = &edge.border {
                let ((x0, y0), (x1, y1)) = (edge.from, edge.to);
                emit_border_line(x0, y0, x1, y1, border, &doc.theme, out_cmds);
            }
        }
        total_slice_h
    }
}

/// Lines in turned cells of rows without a height are at most this long.
const MOST_TURNED: Twip = Twip(9_000);

/// How wide the text of a cell is if no line is broken.
fn natural_width(doc: &Document, cell: &TableCell, fonts: &FontDatabase) -> Twip {
    text_widths(doc, cell, fonts).1
}

/// The widths of the longest word and of the longest line of a cell.
fn text_widths(doc: &Document, cell: &TableCell, fonts: &FontDatabase) -> (Twip, Twip) {
    let mut word = Twip::ZERO;
    let mut widest = Twip::ZERO;
    for block in &cell.blocks {
        if let Block::Paragraph(id) = block
            && let Some(p) = doc.paragraph(*id)
        {
            let laid = ParagraphLayouter::layout_paragraph(
                doc,
                p,
                fonts,
                Twip(100_000),
                doc.settings.default_tab_stop,
            );
            let ppr = &laid.resolved_ppr;
            let around = ppr.indent_left + ppr.indent_right + Twip(40);
            for l in &laid.lines {
                widest = widest.max(l.content_width + around);
                word = word.max(longest_word(l) + around);
            }
        } else if let Block::Table(id) = block {
            // A table keeps its own widths.
            let wide = doc
                .tables
                .get(id)
                .map(|t| t.grid_cols.iter().map(|w| w.0).sum());
            let wide = Twip(wide.unwrap_or(0));
            (word, widest) = (word.max(wide), widest.max(wide));
        }
    }
    (word, widest)
}

/// The width of the longest piece of a line that has no space in it.
fn longest_word(line: &LineBox) -> Twip {
    let objects = line.images.iter().map(|i| i.width);
    let formulas = line.math_boxes.iter().map(|m| m.math.width);
    let mut longest = objects.chain(formulas).max().unwrap_or_default();
    let mut word = 0;
    for span in &line.spans {
        let chars = span.text.chars().count();
        if span.glyphs.len() == chars {
            for (glyph, c) in span.glyphs.iter().zip(span.text.chars()) {
                word = if c.is_whitespace() {
                    0
                } else {
                    word + glyph.advance.0
                };
                longest = longest.max(Twip(word));
            }
        } else {
            // Joined letters: shares of the whole are close enough.
            let each = f64::from(span.width.0) / chars.max(1) as f64;
            for piece in span.text.split_inclusive(char::is_whitespace) {
                word += (piece.trim_end().chars().count() as f64 * each).ceil() as i32;
                longest = longest.max(Twip(word));
                if piece.ends_with(char::is_whitespace) {
                    word = 0;
                }
            }
        }
    }
    longest
}

fn solve_column_widths(
    doc: &Document,
    table: &Table,
    fonts: &FontDatabase,
    avail: Twip,
    col_count: usize,
) -> Vec<Twip> {
    let target_total = table
        .width_pct
        .map_or(avail, |pct| pct.apply_to(avail).max(Twip(360)));

    match table.auto_fit {
        TableAutoFit::Fixed => {
            if table.grid_cols.len() == col_count {
                table
                    .grid_cols
                    .iter()
                    .map(|w| (*w).max(Twip(120)))
                    .collect()
            } else {
                let w = Twip((target_total.0 / (col_count as i32)).max(120));
                vec![w; col_count]
            }
        }
        TableAutoFit::Contents | TableAutoFit::Window => {
            // Measure min & max content width per column across single-span cells
            let mut max_w = vec![Twip(360); col_count];
            let mut min_w = vec![Twip(360); col_count];
            for row in &table.rows {
                let mut col = 0_usize;
                for cell in &row.cells {
                    let span = usize::from(cell.grid_span.max(1));
                    if span == 1 && col < col_count {
                        let margins = Sides::of(table, cell);
                        let (word, own) = text_widths(doc, cell, fonts);
                        let across = cell.direction == CellDirection::Across;
                        let own = if across {
                            own
                        } else {
                            // The lines of a turned cell lie next to each other.
                            let mut lists = ListCounterEvaluator::new();
                            let width = own.min(MOST_TURNED).max(Twip(240));
                            TableLayouter::layout_cell(
                                doc,
                                cell,
                                fonts,
                                width,
                                1,
                                &mut lists,
                                PageFields::default(),
                            )
                            .height
                        };
                        let mut cell_max = (own + margins.left + margins.right).max(Twip(240));
                        if let Some(pct) = cell.width_pct {
                            cell_max = pct.apply_to(target_total).max(Twip(120));
                        }
                        max_w[col] = max_w[col].max(cell_max);
                        let least = if across { word } else { own };
                        min_w[col] = min_w[col].max(least + margins.left + margins.right);
                    }
                    col += span;
                }
            }

            let sum: i64 = max_w.iter().map(|w| i64::from(w.0)).sum::<i64>().max(1);
            let target = i64::from(target_total.0);

            if table.auto_fit == TableAutoFit::Contents && sum <= target {
                return max_w;
            }
            let least: i64 = min_w.iter().map(|w| i64::from(w.0)).sum();
            let mut fitted: Vec<Twip> = if sum > target && least < target {
                // Every column gets its longest word, and what is left goes to those with long
                // lines.
                let (free, wanted) = (target - least, (sum - least).max(1));
                let columns = min_w.iter().zip(&max_w);
                columns
                    .map(|(min, max)| {
                        let more = i64::from((max.0 - min.0).max(0)) * free / wanted;
                        Twip(min.0 + more as i32)
                    })
                    .collect()
            } else {
                let scaled = max_w.iter();
                scaled
                    .map(|w| Twip(((i64::from(w.0) * target) / sum).max(120) as i32))
                    .collect()
            };
            let total: i32 = fitted.iter().map(|w| w.0).sum();
            if let Some(widest) = fitted.iter_mut().max_by_key(|w| w.0) {
                widest.0 = (widest.0 + target_total.0 - total).max(120);
            }
            fitted
        }
    }
}

pub fn emit_border_line(
    x0: Twip,
    y0: Twip,
    x1: Twip,
    y1: Twip,
    border: &BorderSpec,
    theme: &kata_model::Theme,
    out: &mut Vec<DrawCommand>,
) {
    if border.style == BorderStyle::None {
        return;
    }
    let color = border.color.resolve(theme, Color::BLACK);
    let w = border.width.to_twip().max(Twip(10));
    let dashed = border.style == BorderStyle::Dashed;
    let dotted = border.style == BorderStyle::Dotted;
    out.push(DrawCommand::StrokeLine {
        x0,
        y0,
        x1,
        y1,
        width: w,
        dashed,
        dotted,
        color,
    });
    if border.style == BorderStyle::Double {
        let off = (w + Twip(15)).max(Twip(25));
        if y0 == y1 {
            out.push(DrawCommand::StrokeLine {
                x0,
                y0: y0 + off,
                x1,
                y1: y1 + off,
                width: w,
                dashed: false,
                dotted: false,
                color,
            });
        } else {
            out.push(DrawCommand::StrokeLine {
                x0: x0 + off,
                y0,
                x1: x1 + off,
                y1,
                width: w,
                dashed: false,
                dotted: false,
                color,
            });
        }
    }
}
