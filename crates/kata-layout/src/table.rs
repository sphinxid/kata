use std::collections::BTreeMap;

use kata_model::{
    Block, BorderSpec, BorderStyle, CellBorders, CellMargins, CellVerticalAlign, Document,
    ListCounterEvaluator, Table, TableAutoFit, TableCell, VMerge, resolve_border_conflict,
};
use kata_primitives::{Color, NodeId, RectTwip, Twip};
use serde::{Deserialize, Serialize};

use crate::display::DrawCommand;
use crate::fonts::FontDatabase;
use crate::paginator::{PlacedLine, emit_placed_line_commands};
use crate::paragraph::{FieldEvalContext, LineBox, ParagraphLayouter};

/// Laid-out single cell inside a table row.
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
    pub line: LineBox,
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
    pub grid_col: usize,
    pub grid_span: u16,
    pub v_merge: VMerge,
    pub x_rel: Twip,
    pub width: Twip,
    pub margins: Sides,
    pub shading: Option<Color>,
    pub borders: CellBorders,
    pub v_align: CellVerticalAlign,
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
    fn height(&self) -> Twip {
        self.rows
            .iter()
            .map(|r| r.height)
            .fold(Twip::ZERO, |a, b| a + b)
    }

    /// Distance from the top of a cell to its contents, for the rows shown on one page.
    fn content_offset(&self, cell: &LaidOutCell, rows: &[usize], position: usize) -> Twip {
        let mut height = self.rows[rows[position]].height;
        if cell.v_merge == VMerge::Restart {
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
        let inner = (height - cell.margins.top - cell.margins.bottom).max_zero();
        let free = (inner - cell.content_height).max_zero();
        cell.margins.top
            + match cell.v_align {
                CellVerticalAlign::Top => Twip::ZERO,
                CellVerticalAlign::Center => Twip(free.0 / 2),
                CellVerticalAlign::Bottom => free,
            }
    }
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
        Self::layout_table_with_lists(doc, table, fonts, available_width, depth, &mut lists)
    }

    /// Like [`Self::layout_table`], continuing the numbering of the lists before the table.
    pub fn layout_table_with_lists(
        doc: &Document,
        table: &Table,
        fonts: &FontDatabase,
        available_width: Twip,
        depth: usize,
        lists: &mut ListCounterEvaluator,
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
            let mut max_row_h = row.height.unwrap_or(Twip(260)).max(Twip(180));

            for cell in &row.cells {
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
                    let cs =
                        ts.resolve_cell(r_idx, row_count, start_col, col_count, flags, &doc.theme);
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
                    resolved_shading = Some(sh.resolve(&doc.theme, Color::TRANSPARENT));
                }
                borders.merge_from(&cell.borders);

                let contents = if cell.v_merge == VMerge::Continue {
                    CellContents::default()
                } else {
                    Self::layout_cell(doc, cell, fonts, inner_w, depth, lists)
                };
                let content_h = contents.height;

                let cell_nat_h = (content_h + margins.top + margins.bottom).max(Twip(220));
                if cell.v_merge == VMerge::None && cell_nat_h > max_row_h {
                    max_row_h = cell_nat_h;
                }

                cells.push(LaidOutCell {
                    grid_col: start_col,
                    grid_span: cell.grid_span,
                    v_merge: cell.v_merge,
                    x_rel,
                    width: cell_w,
                    margins,
                    shading: resolved_shading,
                    borders,
                    v_align: cell.v_align,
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
                if needed_h > span_h {
                    laid_rows[end_r].height += needed_h - span_h;
                }
            }
            r += 1;
        }

        LaidOutTable {
            table_id: table.id,
            indent: table.edge_indent(doc),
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
                        paragraph,
                        fonts,
                        width,
                        doc.settings.default_tab_stop,
                        marker,
                        &[],
                        Twip::ZERO,
                        FieldEvalContext::default(),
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
    /// highlights work seamlessly inside table cells.
    pub fn collect_rows_placed_lines(
        laid: &LaidOutTable,
        row_indices: &[usize],
        origin_x: Twip,
        origin_y: Twip,
        out_lines: &mut Vec<(Twip, Twip, LineBox)>,
    ) -> Twip {
        let mut cur_y = origin_y;
        for (slice_pos, &r_idx) in row_indices.iter().enumerate() {
            let row = &laid.rows[r_idx];
            let ry = cur_y;
            for cell in &row.cells {
                let cx = origin_x + cell.x_rel;
                let top = ry + laid.content_offset(cell, row_indices, slice_pos);
                let left = cx + cell.margins.left;
                for l in &cell.lines {
                    out_lines.push((left, top + l.top, l.line.clone()));
                }
                for (nt, offset) in cell.nested_tables.iter().zip(&cell.nested_tops) {
                    let all_rows: Vec<usize> = (0..nt.rows.len()).collect();
                    let x = left + nt.indent;
                    Self::collect_rows_placed_lines(nt, &all_rows, x, top + *offset, out_lines);
                }
            }
            cur_y += row.height;
        }
        cur_y - origin_y
    }

    /// Emits `DrawCommand`s for a slice of rows of `laid` placed at `(origin_x, origin_y)`,
    /// applying OOXML §17.4.40 border conflict resolution across every shared edge (`TC-TBL-006`).
    pub fn emit_rows_display_commands(
        doc: &Document,
        body_rect: RectTwip,
        laid: &LaidOutTable,
        row_indices: &[usize],
        origin_x: Twip,
        origin_y: Twip,
        out_cmds: &mut Vec<DrawCommand>,
    ) -> Twip {
        let mut cur_y = origin_y;
        // Track row top Y for vMerge continuation rendering
        let mut row_tops: BTreeMap<usize, Twip> = BTreeMap::new();
        for &r_idx in row_indices {
            row_tops.insert(r_idx, cur_y);
            cur_y += laid.rows[r_idx].height;
        }
        let total_slice_h = cur_y - origin_y;

        // Shading goes below everything, as text of merged cells can reach into the next rows.
        for r_idx in row_indices {
            let row = &laid.rows[*r_idx];
            for cell in &row.cells {
                if let Some(color) = cell.shading {
                    let x = origin_x + cell.x_rel;
                    out_cmds.push(DrawCommand::FillRect {
                        rect: RectTwip::new(x, row_tops[r_idx], cell.width, row.height),
                        color,
                    });
                }
            }
        }

        for (slice_pos, &r_idx) in row_indices.iter().enumerate() {
            let row = &laid.rows[r_idx];
            let ry = row_tops[&r_idx];
            let is_slice_first = slice_pos == 0;
            let is_slice_last = slice_pos + 1 == row_indices.len();

            for (c_idx, cell) in row.cells.iter().enumerate() {
                let cx = origin_x + cell.x_rel;
                // Draw cell content (for vMerge::Continue at top of a continuation slice, show continuation cleanly)
                let top = ry + laid.content_offset(cell, row_indices, slice_pos);
                let left = cx + cell.margins.left;
                for l in &cell.lines {
                    let placed = PlacedLine {
                        x: left,
                        y: top + l.top,
                        line: l.line.clone(),
                    };
                    emit_placed_line_commands(doc, body_rect, &placed, out_cmds);
                }
                for (nt, offset) in cell.nested_tables.iter().zip(&cell.nested_tops) {
                    let all_rows: Vec<usize> = (0..nt.rows.len()).collect();
                    Self::emit_rows_display_commands(
                        doc,
                        body_rect,
                        nt,
                        &all_rows,
                        left + nt.indent,
                        top + *offset,
                        out_cmds,
                    );
                }

                // Resolve & emit cell borders (shared horizontal & vertical edge conflict resolution!)
                let top_border = if cell.v_merge == VMerge::Continue && !is_slice_first {
                    None // Interior of vertical merge: no horizontal divider!
                } else {
                    let above_bottom = if slice_pos > 0 {
                        let prev_r = &laid.rows[row_indices[slice_pos - 1]];
                        prev_r
                            .cells
                            .iter()
                            .find(|c| c.grid_col == cell.grid_col)
                            .and_then(|c| c.borders.bottom.as_ref())
                    } else {
                        None
                    };
                    resolve_border_conflict(cell.borders.top.as_ref(), above_bottom, &doc.theme)
                };

                let bottom_border = if is_slice_last {
                    // Always close bottom border of a page slice cleanly (even mid-vMerge!) (`TC-TBL-004`)
                    cell.borders
                        .bottom
                        .clone()
                        .or_else(|| cell.borders.top.clone())
                } else {
                    let next_r = &laid.rows[row_indices[slice_pos + 1]];
                    let next_cell = next_r.cells.iter().find(|c| c.grid_col == cell.grid_col);
                    if next_cell.is_some_and(|c| c.v_merge == VMerge::Continue) {
                        None
                    } else {
                        resolve_border_conflict(
                            cell.borders.bottom.as_ref(),
                            next_cell.and_then(|c| c.borders.top.as_ref()),
                            &doc.theme,
                        )
                    }
                };

                let left_border = if c_idx == 0 {
                    cell.borders.left.clone()
                } else {
                    resolve_border_conflict(
                        cell.borders.left.as_ref(),
                        row.cells[c_idx - 1].borders.right.as_ref(),
                        &doc.theme,
                    )
                };
                let right_border = if c_idx + 1 == row.cells.len() {
                    cell.borders.right.clone()
                } else {
                    None // Emitted by right neighbor's resolved left_border to avoid double-drawing!
                };

                if let Some(b) = top_border {
                    emit_border_line(cx, ry, cx + cell.width, ry, &b, &doc.theme, out_cmds);
                }
                if let Some(b) = bottom_border {
                    emit_border_line(
                        cx,
                        ry + row.height,
                        cx + cell.width,
                        ry + row.height,
                        &b,
                        &doc.theme,
                        out_cmds,
                    );
                }
                if let Some(b) = left_border {
                    emit_border_line(cx, ry, cx, ry + row.height, &b, &doc.theme, out_cmds);
                }
                if let Some(b) = right_border {
                    emit_border_line(
                        cx + cell.width,
                        ry,
                        cx + cell.width,
                        ry + row.height,
                        &b,
                        &doc.theme,
                        out_cmds,
                    );
                }
            }
        }

        total_slice_h
    }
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
            for row in &table.rows {
                let mut col = 0_usize;
                for cell in &row.cells {
                    let span = usize::from(cell.grid_span.max(1));
                    if span == 1 && col < col_count {
                        let margins = Sides::of(table, cell);
                        let mut cell_max = Twip(240);
                        for blk in &cell.blocks {
                            if let Block::Paragraph(pid) = blk
                                && let Some(p) = doc.paragraph(*pid)
                            {
                                let laid = ParagraphLayouter::layout_paragraph(
                                    doc,
                                    p,
                                    fonts,
                                    Twip(100_000), // unconstrained width to get natural content width
                                    doc.settings.default_tab_stop,
                                );
                                for l in &laid.lines {
                                    let w =
                                        l.content_width + margins.left + margins.right + Twip(40);
                                    if w > cell_max {
                                        cell_max = w;
                                    }
                                }
                            }
                        }
                        if let Some(pct) = cell.width_pct {
                            cell_max = pct.apply_to(target_total).max(Twip(120));
                        }
                        if cell_max > max_w[col] {
                            max_w[col] = cell_max;
                        }
                    }
                    col += span;
                }
            }

            let sum: i64 = max_w.iter().map(|w| i64::from(w.0)).sum::<i64>().max(1);
            let target = i64::from(target_total.0);

            if table.auto_fit == TableAutoFit::Contents && sum <= target {
                max_w
            } else {
                // Scale proportionally to fit `target_total` cleanly (`AutoFit to Window` or overflow)
                let mut scaled: Vec<Twip> = max_w
                    .iter()
                    .map(|w| Twip(((i64::from(w.0) * target) / sum).max(120) as i32))
                    .collect();
                let scaled_sum: i32 = scaled.iter().map(|w| w.0).sum();
                if let Some(last) = scaled.last_mut() {
                    last.0 = (last.0 + (target_total.0 - scaled_sum)).max(120);
                }
                scaled
            }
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
