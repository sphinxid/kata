//! Drawing tables with the mouse, rubbing lines out, and painting borders one by one.

use kata_model::table_grid::no_border;
use kata_model::{Block, BorderSpec, CellBlock, CellSide, Table, TableRow, Transaction, VMerge};
use kata_primitives::{Color, NodeId, PointTwip, RectTwip, Twip};
use kata_render::UiDrawCmd;

use crate::commands::Seed;
use crate::controller::{AppController, DragMode};
use crate::forms::draw_line_style;
use crate::paint::Paint;
use crate::widgets::UiRect;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TableTool {
    /// New tables, and lines in those that are there.
    Draw,
    Erase,
    /// Gives lines the look of the pen.
    Paint,
}

/// One side of a cell on a page. The cell is named by its row and first column.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Side {
    table: NodeId,
    row: usize,
    col: usize,
    which: CellSide,
    from: PointTwip,
    to: PointTwip,
}

impl Side {
    fn distance(&self, at: PointTwip) -> i32 {
        let dx = (self.from.x.0 - at.x.0).max(at.x.0 - self.to.x.0).max(0);
        let dy = (self.from.y.0 - at.y.0).max(at.y.0 - self.to.y.0).max(0);
        dx.max(dy)
    }
}

/// A drag with one of the tools.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stroke {
    page: usize,
    start: PointTwip,
    now: PointTwip,
    touched: Vec<Side>,
}

/// How far from a line the pointer may be, in twips.
const REACH: i32 = 90;
/// The least size of a table that is drawn.
const LEAST: i32 = 200;

fn sides_of(rect: RectTwip) -> [(CellSide, PointTwip, PointTwip); 4] {
    let at = |x: Twip, y: Twip| PointTwip { x, y };
    let (l, t) = (rect.x, rect.y);
    let (r, b) = (rect.x + rect.width, rect.y + rect.height);
    [
        (CellSide::Top, at(l, t), at(r, t)),
        (CellSide::Bottom, at(l, b), at(r, b)),
        (CellSide::Left, at(l, t), at(l, b)),
        (CellSide::Right, at(r, t), at(r, b)),
    ]
}

/// In a table from right to left the first column is at the right.
fn as_stored(side: CellSide, right_to_left: bool) -> CellSide {
    match side {
        CellSide::Left if right_to_left => CellSide::Right,
        CellSide::Right if right_to_left => CellSide::Left,
        side => side,
    }
}

impl AppController {
    /// The tool stays until it is chosen again or Esc is pressed.
    pub(crate) fn use_table_tool(&mut self, tool: TableTool) {
        self.table_stroke = None;
        if self.table_tool == Some(tool) {
            self.table_tool = None;
            self.status_message = None;
            return;
        }
        self.drawing = None;
        self.put_pen_away();
        self.deselect_object();
        self.table_tool = Some(tool);
        self.say(match tool {
            TableTool::Draw => {
                "Drag to draw a table, or lines and diagonals in one. Press Esc to stop"
            }
            TableTool::Erase => "Click or drag along lines of a table to remove them. Esc stops",
            TableTool::Paint => "Click or drag along borders to paint them. Press Esc to stop",
        });
    }

    /// A new look of the pen is meant for painting, as in Word.
    pub(crate) fn pick_up_pen(&mut self) {
        if self.table_tool.is_none() {
            self.use_table_tool(TableTool::Paint);
        }
    }

    pub(crate) fn begin_table_stroke(&mut self, x: f32, y: f32) -> bool {
        if self.table_tool.is_none() {
            return false;
        }
        if let Some((page, at)) = self.page_point(x, y) {
            self.table_stroke = Some(Stroke {
                page,
                start: at,
                now: at,
                touched: Vec::new(),
            });
            self.drag_mode = DragMode::TableTool;
            self.touch_lines(at, at);
        }
        true
    }

    pub(crate) fn continue_table_stroke(&mut self, x: f32, y: f32) {
        let Some(stroke) = &self.table_stroke else {
            return;
        };
        let rects = self.page_rects();
        let page = rects.into_iter().find(|(i, _)| *i == stroke.page);
        let Some((_, [left, top, ..])) = page else {
            return;
        };
        let dpi = self.effective_dpi();
        let now = PointTwip {
            x: Twip::from_px_f32(x - left, dpi),
            y: Twip::from_px_f32(y - top, dpi),
        };
        let before = stroke.now;
        self.touch_lines(before, now);
        if let Some(stroke) = &mut self.table_stroke {
            stroke.now = now;
        }
    }

    /// The side of a cell that is closest to a point.
    fn side_near(&self, page: usize, at: PointTwip) -> Option<Side> {
        let slices = self.layout.pages.get(page)?.tables.iter();
        slices
            .flat_map(|slice| {
                let table = self.doc.tables.get(&slice.table_id);
                let cells = slice.cells.iter().filter_map(move |c| Some((table?, c)));
                cells.filter(|(t, c)| c.cell < t.rows.get(c.row).map_or(0, |r| r.cells.len()))
            })
            .flat_map(|(table, cell)| {
                sides_of(cell.rect).map(|(side, from, to)| Side {
                    table: table.id,
                    row: cell.row,
                    col: table.columns_of(cell.row, cell.cell).start,
                    which: as_stored(side, table.right_to_left),
                    from,
                    to,
                })
            })
            .map(|s| (s.distance(at), s))
            .filter(|(d, _)| *d <= REACH)
            .min_by_key(|(d, _)| *d)
            .map(|(_, s)| s)
    }

    /// Remembers the lines that lie on the way from one point to the next.
    fn touch_lines(&mut self, from: PointTwip, to: PointTwip) {
        if self.table_tool == Some(TableTool::Draw) {
            return;
        }
        let Some(page) = self.table_stroke.as_ref().map(|s| s.page) else {
            return;
        };
        let (dx, dy) = (to.x.0 - from.x.0, to.y.0 - from.y.0);
        let steps = (dx.abs().max(dy.abs()) / 60).clamp(1, 500);
        for n in 0..=steps {
            let at = PointTwip {
                x: Twip(from.x.0 + dx * n / steps),
                y: Twip(from.y.0 + dy * n / steps),
            };
            if let Some(side) = self.side_near(page, at)
                && let Some(stroke) = &mut self.table_stroke
                && !stroke.touched.contains(&side)
            {
                stroke.touched.push(side);
            }
        }
    }

    pub(crate) fn finish_table_stroke(&mut self) {
        self.drag_mode = DragMode::None;
        let Some(stroke) = self.table_stroke.take() else {
            return;
        };
        match self.table_tool {
            Some(TableTool::Draw) => self.draw_table_line(&stroke),
            Some(TableTool::Erase) => self.erase_lines(&stroke),
            Some(TableTool::Paint) => {
                let pen = self.table_pen.clone();
                self.for_tables(&stroke, "Border Painter", |t, s| {
                    if let Some(block) = block_of(t, s) {
                        t.set_lines(&block, &[s.which], &pen);
                    }
                });
            }
            None => {}
        }
    }

    fn for_tables(&mut self, stroke: &Stroke, label: &str, edit: impl Fn(&mut Table, &Side)) {
        let mut ids: Vec<NodeId> = stroke.touched.iter().map(|s| s.table).collect();
        ids.sort();
        ids.dedup();
        for id in ids {
            self.edit_table(label, id, |t| {
                for side in stroke.touched.iter().filter(|s| s.table == id) {
                    edit(t, side);
                }
            });
        }
    }

    /// Cells on both sides of a line become one. A line at the outside is only hidden.
    fn erase_lines(&mut self, stroke: &Stroke) {
        let mut touched = stroke.touched.clone();
        // From the last row on, as rows can go away.
        touched.sort_by_key(|s| std::cmp::Reverse((s.row, s.col)));
        let mut ids: Vec<NodeId> = touched.iter().map(|s| s.table).collect();
        ids.sort();
        ids.dedup();
        let used = self
            .doc
            .floats
            .values()
            .map(|f| f.anchor_para)
            .collect::<Vec<_>>();
        let texts = self.doc.paragraphs.values();
        let empty: std::collections::BTreeSet<NodeId> = texts
            .filter(|p| p.logical_len() == 0 && !used.contains(&p.id))
            .map(|p| p.id)
            .collect();
        for id in ids {
            self.change_table("Eraser", id, |t, new| {
                let mut gone = Vec::new();
                for s in touched.iter().filter(|s| s.table == id) {
                    let Some(own) = block_of(t, s) else {
                        continue;
                    };
                    let other = match s.which {
                        CellSide::Top => own.rows.start.checked_sub(1).map(|r| (r, own.cols.start)),
                        CellSide::Bottom => Some((own.rows.end, own.cols.start)),
                        CellSide::Left => {
                            own.cols.start.checked_sub(1).map(|c| (own.rows.start, c))
                        }
                        _ => Some((own.rows.start, own.cols.end)),
                    };
                    let other = other.and_then(|(r, c)| Some((r, t.cell_at(r, c)?)));
                    let joined = other.and_then(|other| {
                        let first = t.cell_at(own.rows.start, own.cols.start)?;
                        let both = t.block_between((own.rows.start, first), other);
                        let cells = t.cells_in(&both).into_iter();
                        let real =
                            cells.filter(|(r, c)| t.rows[*r].cells[*c].v_merge != VMerge::Continue);
                        (real.count() == 2).then_some(both)
                    });
                    match joined {
                        Some(both) => {
                            let made =
                                t.merge_block(&both, |p| empty.contains(&p), || new(Seed::Empty));
                            gone.extend(made);
                        }
                        None => t.set_lines(&own, &[s.which], &no_border()),
                    }
                }
                gone
            });
        }
    }

    /// A line in the table under the pointer, or a new table of one cell.
    fn draw_table_line(&mut self, stroke: &Stroke) {
        let (a, b) = (stroke.start, stroke.now);
        let (dx, dy) = ((b.x - a.x).0.abs(), (b.y - a.y).0.abs());
        if dx.max(dy) < LEAST {
            return;
        }
        let Some(page) = self.layout.pages.get(stroke.page) else {
            return;
        };
        let middle = PointTwip {
            x: Twip(i32::midpoint(a.x.0, b.x.0)),
            y: Twip(i32::midpoint(a.y.0, b.y.0)),
        };
        let within = |t: &&kata_layout::PlacedTableSlice| {
            RectTwip::new(t.x, t.y, t.width, t.height).contains(middle)
        };
        let Some(slice) = page.tables.iter().find(within).cloned() else {
            if dx < LEAST || dy < LEAST {
                self.say("Drag from corner to corner to draw a table");
            } else {
                self.draw_new_table(stroke);
            }
            return;
        };
        let id = slice.table_id;
        let Some(table) = self.doc.tables.get(&id) else {
            return;
        };
        let pen = self.table_pen.clone();
        let cell_with = |p: PointTwip| slice.cells.iter().find(|c| c.rect.contains(p)).copied();
        let sloped = dx > LEAST && dy > LEAST && dx < dy * 5 && dy < dx * 5;
        if let (Some(from), Some(to)) = (cell_with(a), cell_with(b))
            && from == to
            && sloped
        {
            let down = (b.x > a.x) == (b.y > a.y);
            self.edit_table("Draw Table", id, |t| {
                let line = &mut t.rows[from.row].cells[from.cell].diagonals[usize::from(!down)];
                *line = Some(pen);
            });
            return;
        }
        if dx > dy {
            let (left, right) = (a.x.min(b.x), a.x.max(b.x));
            // A line counts for a cell if it goes through at least half of it.
            let mut crossed: Vec<(usize, usize, RectTwip)> = Vec::new();
            for c in &slice.cells {
                let r = c.rect;
                let shared = right.min(r.x + r.width) - left.max(r.x);
                if r.y < middle.y && middle.y < r.y + r.height && shared.0 * 2 > r.width.0 {
                    crossed.push((c.row, table.columns_of(c.row, c.cell).start, r));
                }
            }
            let Some(top) = crossed.iter().map(|c| c.2.y).min() else {
                self.say("Draw the line across a whole cell");
                return;
            };
            let bottom = crossed.iter().map(|c| c.2.y + c.2.height).max();
            let bottom = bottom.unwrap_or(top);
            self.change_table("Draw Table", id, |t, new| {
                let rows = t.rows.len();
                for &(row, col, _) in &crossed {
                    let Some(cell) = t.cell_at(row, col) else {
                        continue;
                    };
                    t.split_across(row, cell, 2, || new(Seed::Empty));
                    if let Some(upper) = t.cell_at(row, col) {
                        let above = CellBlock {
                            rows: t.rows_of(row, upper),
                            cols: t.columns_of(row, upper),
                        };
                        t.set_lines(&above, &[CellSide::Bottom], &pen);
                    }
                }
                let row = crossed[0].0;
                if t.rows.len() == rows + 1 {
                    t.rows[row].height = Some(middle.y - top);
                    t.rows[row + 1].height = Some(bottom - middle.y);
                }
                Vec::new()
            });
        } else {
            let (top, bottom) = (a.y.min(b.y), a.y.max(b.y));
            let mut crossed: Vec<(usize, usize)> = Vec::new();
            for c in &slice.cells {
                let r = c.rect;
                let shared = bottom.min(r.y + r.height) - top.max(r.y);
                if r.x < middle.x && middle.x < r.x + r.width && shared.0 * 2 > r.height.0 {
                    crossed.push((c.row, table.columns_of(c.row, c.cell).start));
                }
            }
            if crossed.is_empty() {
                self.say("Draw the line through a whole cell");
                return;
            }
            let from_left = middle.x - slice.x;
            let place = if table.right_to_left {
                slice.width - from_left
            } else {
                from_left
            };
            self.change_table("Draw Table", id, |t, new| {
                for &(row, col) in &crossed {
                    // An earlier line may have added a column on the left.
                    let mut left = 0;
                    let mut cell = None;
                    for c in 0..t.rows[row].cells.len() {
                        let cols = t.columns_of(row, c);
                        let wide: i32 = t.grid_cols[cols].iter().map(|w| w.0).sum();
                        if left < place.0 && place.0 < left + wide {
                            cell = Some(c);
                        }
                        left += wide;
                    }
                    let Some(cell) = cell.or_else(|| t.cell_at(row, col)) else {
                        continue;
                    };
                    let had = t.rows[row].cells.len();
                    t.split_down(row, cell, &[place], || new(Seed::Empty));
                    if t.rows[row].cells.len() > had {
                        let block = CellBlock {
                            rows: t.rows_of(row, cell),
                            cols: t.columns_of(row, cell),
                        };
                        t.set_lines(&block, &[CellSide::Right], &pen);
                    }
                }
                t.auto_fit = kata_model::TableAutoFit::Fixed;
                t.fit_cells();
                Vec::new()
            });
        }
    }

    fn draw_new_table(&mut self, stroke: &Stroke) {
        let (a, b) = (stroke.start, stroke.now);
        let (left, top) = (a.x.min(b.x), a.y.min(b.y));
        let (wide, high) = ((b.x - a.x).0.abs(), (b.y - a.y).0.abs());
        let Some((anchor, line_top)) = self.anchor_near(stroke.page, top) else {
            return;
        };
        let Some((section, block)) = self.doc.find_paragraph_location(anchor) else {
            return;
        };
        let body = self.layout.pages[stroke.page].body_rect;
        let mut made = self.make_table(&[vec![String::new()]], Twip(wide));
        let id = self.doc.alloc_node_id();
        let table = &mut made.table;
        table.id = id;
        table.indent = Some(left - body.x).filter(|i| i.0.abs() > 60);
        table.rows[0].height = Some(Twip(high));
        let pen = self.table_pen.clone();
        table.set_lines(&table.whole(), &CellSide::OUTSIDE, &pen);
        let first = made.paragraphs[0].id;
        let at = if top < line_top { block } else { block + 1 };
        let mut ops = Vec::new();
        self.insert_table_ops(&mut ops, (section, at), made.table, made.paragraphs);
        let sel = self.doc.selection;
        let after = kata_model::Selection::caret(kata_model::DocPos::body(first, 0));
        self.commit_tx(Transaction::new("Draw Table", ops).with_selections(sel, after));
    }

    /// Lines between cells that have no border, and what a tool is about to do.
    pub(crate) fn draw_table_aids(
        &self,
        cmds: &mut Vec<UiDrawCmd>,
        page: &kata_layout::LayoutPage,
        (left, top): (f32, f32),
        accent: Color,
    ) {
        let dpi = self.effective_dpi();
        let place = |p: PointTwip| (left + p.x.to_px_f32(dpi), top + p.y.to_px_f32(dpi));
        let mut line = |from: (f32, f32), to: (f32, f32), width: f32, color: Color| {
            cmds.push(UiDrawCmd::StrokeLine {
                x0: from.0,
                y0: from.1,
                x1: to.0,
                y1: to.1,
                width,
                color,
            });
        };
        if self.show_gridlines {
            let gray = Color::rgb(0xA6, 0xAC, 0xB4);
            for edge in page.tables.iter().flat_map(|t| &t.bare) {
                let at = |p: (Twip, Twip)| place(PointTwip { x: p.0, y: p.1 });
                let (from, to) = (at(edge.from), at(edge.to));
                let long = (to.0 - from.0) + (to.1 - from.1);
                let across = to.0 - from.0 > to.1 - from.1;
                let mut n = 0.0;
                while n < long {
                    let end = (n + 3.0).min(long);
                    let on = |d: f32| {
                        if across {
                            (from.0 + d, from.1)
                        } else {
                            (from.0, from.1 + d)
                        }
                    };
                    line(on(n), on(end), 1.0, gray);
                    n += 6.0;
                }
            }
        }
        let near = self
            .table_tool
            .filter(|t| *t != TableTool::Draw)
            .and_then(|_| {
                let at = PointTwip {
                    x: Twip::from_px_f32(self.hover_pos.0 - left, dpi),
                    y: Twip::from_px_f32(self.hover_pos.1 - top, dpi),
                };
                self.side_near(page.page_index, at)
            });
        if let Some(side) = &near {
            line(place(side.from), place(side.to), 2.5, accent);
        }
        let stroke = self.table_stroke.as_ref();
        let Some(stroke) = stroke.filter(|s| s.page == page.page_index) else {
            return;
        };
        for side in &stroke.touched {
            line(place(side.from), place(side.to), 2.5, accent);
        }
        if self.table_tool == Some(TableTool::Draw) {
            let (from, to) = (place(stroke.start), place(stroke.now));
            let in_table = page.tables.iter().any(|t| {
                let middle = PointTwip {
                    x: Twip(i32::midpoint(stroke.start.x.0, stroke.now.x.0)),
                    y: Twip(i32::midpoint(stroke.start.y.0, stroke.now.y.0)),
                };
                RectTwip::new(t.x, t.y, t.width, t.height).contains(middle)
            });
            if in_table {
                line(from, to, 1.4, accent);
            } else {
                for (a, b) in [
                    (from, (to.0, from.1)),
                    ((to.0, from.1), to),
                    (to, (from.0, to.1)),
                    ((from.0, to.1), from),
                ] {
                    line(a, b, 1.4, accent);
                }
            }
        }
    }
}

fn block_of(table: &Table, side: &Side) -> Option<CellBlock> {
    let cell = table.cell_at(side.row, side.col)?;
    Some(table.block_between((side.row, cell), (side.row, cell)))
}

/// A small picture of a table with lines and colours. Its rows are all like the first.
pub(crate) fn thumbnail(
    table: &Table,
    style: Option<&kata_model::TableStyleDef>,
    theme: &kata_model::Theme,
    (width, height): (f32, f32),
) -> Vec<(UiRect, Color)> {
    let (rows, cols) = (table.rows.len().max(1), table.column_count().max(1));
    let (w, h) = (width / cols as f32, height / rows as f32);
    let mut fills = Vec::new();
    let mut lines = Vec::new();
    let flags = table.style_flags();
    let mut line = |border: Option<&BorderSpec>, r: UiRect| {
        if let Some(b) = border.filter(|b| b.style != kata_model::BorderStyle::None) {
            lines.push((r, b.color.resolve(theme, Color::rgb(0x40, 0x40, 0x40))));
        }
    };
    for (row, own) in table.rows.iter().enumerate() {
        for (cell, own) in own.cells.iter().enumerate() {
            let at = table.columns_of(row, cell);
            let look = style.map(|s| s.resolve_cell(row, rows, at.start, cols, flags, theme));
            let look = look.unwrap_or_default();
            let r = UiRect::new(at.start as f32 * w, row as f32 * h, at.len() as f32 * w, h);
            if let Some(color) = look.shading.filter(|c| c.a > 0) {
                fills.push((r, color));
            }
            let ink = look.rpr_override.color.as_ref();
            let ink = ink.map_or(Color::rgb(0x70, 0x70, 0x70), |c| {
                c.resolve(theme, Color::rgb(0x70, 0x70, 0x70))
            });
            let thick = if look.rpr_override.bold == kata_model::ToggleProp::ToggleOn {
                2.0
            } else {
                1.0
            };
            // The text
            let bar = UiRect::new(r.x + 3.0, r.y + h * 0.5 - 0.5, (w - 6.0).max(2.0), thick);
            fills.push((bar, ink));
            let pick = |own: &Option<BorderSpec>, style: &Option<BorderSpec>| {
                own.clone().or_else(|| style.clone())
            };
            let b = (&own.borders, &look.borders);
            let edge = 1.0;
            line(
                pick(&b.0.top, &b.1.top).as_ref(),
                UiRect::new(r.x, r.y, r.w, edge),
            );
            let low = UiRect::new(r.x, r.y + r.h - edge * 0.5, r.w, edge);
            line(pick(&b.0.bottom, &b.1.bottom).as_ref(), low);
            line(
                pick(&b.0.left, &b.1.left).as_ref(),
                UiRect::new(r.x, r.y, edge, r.h),
            );
            let far = UiRect::new(r.x + r.w - edge * 0.5, r.y, edge, r.h);
            line(pick(&b.0.right, &b.1.right).as_ref(), far);
        }
    }
    fills.extend(lines);
    fills
}

/// A table without text to show designs with.
pub(crate) fn sample_table(rows: usize, cols: usize) -> Table {
    let cell = |_| kata_model::TableCell {
        grid_span: 1,
        blocks: vec![Block::Paragraph(NodeId(0))],
        ..kata_model::TableCell::default()
    };
    Table {
        first_row: true,
        first_col: true,
        band_rows: true,
        rows: (0..rows)
            .map(|_| TableRow {
                cells: (0..cols).map(cell).collect(),
                ..TableRow::default()
            })
            .collect(),
        ..Table::default()
    }
}

/// The pen as a line, for menus and the ribbon.
pub(crate) fn draw_pen(p: &mut Paint<'_>, pen: &BorderSpec, r: UiRect, theme: &kata_model::Theme) {
    let y = r.y + r.h * 0.5;
    let color = pen.color.resolve(theme, p.pal.text);
    let wide = (f32::from(pen.width.0) / 6.0).clamp(1.0, 8.0);
    draw_line_style(p, (r.x, y), (r.x + r.w, y), wide, pen.style, color);
}
