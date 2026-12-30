//! Dialogs for tables: new ones, their properties, lines, splitting and deleting cells, and styles.

use kata_model::table_design::is_design;
use kata_model::table_grid::no_border;
use kata_model::{
    Alignment, Block, BorderSpec, BorderStyle, CellBorders, CellDirection, CellMargins, CellSide,
    CellVerticalAlign, ColorValue, DocOp, FontRef, TableAlign, TableAutoFit, TableCondKind,
    TableCondStyle, TableStyleDef, ToggleProp, Transaction,
};
use kata_primitives::{Color, HalfPt, Pct50, Twip};

use super::text::{add_line_fields, draw_line_style, line_of};
use super::{FormData, FormKind, on_off, place, to_twips, twips};
use crate::commands::DeleteCells;
use crate::controller::AppController;
use crate::form::{Form, Input, Key, Sample, Unit};
use crate::paint::Paint;
use crate::table_draw::sample_table;
use crate::widgets::UiRect;

/// 22 inches, as in Word.
const LARGEST: f64 = 31_680.0;
const TABLE_ALIGN: [(TableAlign, &str); 3] = [
    (TableAlign::Left, "Left"),
    (TableAlign::Center, "Center"),
    (TableAlign::Right, "Right"),
];
const CELL_ALIGN: [(CellVerticalAlign, &str); 3] = [
    (CellVerticalAlign::Top, "Top"),
    (CellVerticalAlign::Center, "Center"),
    (CellVerticalAlign::Bottom, "Bottom"),
];
const DIRECTIONS: [(CellDirection, &str); 3] = [
    (CellDirection::Across, "Horizontal"),
    (CellDirection::Down, "Turned right (downwards)"),
    (CellDirection::Up, "Turned left (upwards)"),
];
const FITS: [(TableAutoFit, &str); 3] = [
    (TableAutoFit::Fixed, "Fixed column width"),
    (TableAutoFit::Contents, "AutoFit to contents"),
    (TableAutoFit::Window, "AutoFit to window"),
];
const MARGIN_KEYS: [Key; 4] = ["m_top", "m_bottom", "m_left", "m_right"];
const CELL_MARGIN_KEYS: [Key; 4] = ["c_top", "c_bottom", "c_left", "c_right"];

/// Lines of the border dialog with the key of their box.
const LINES: [(Key, &str, CellSide); 8] = [
    ("top", "Top", CellSide::Top),
    ("bottom", "Bottom", CellSide::Bottom),
    ("left", "Left", CellSide::Left),
    ("right", "Right", CellSide::Right),
    ("across", "Inside horizontal", CellSide::InsideAcross),
    ("down", "Inside vertical", CellSide::InsideDown),
    ("falling", "Diagonal down", CellSide::DiagonalDown),
    ("rising", "Diagonal up", CellSide::DiagonalUp),
];

/// What a table style can format on its own.
const PARTS: [(TableCondKind, &str); 13] = [
    (TableCondKind::WholeTable, "Whole table"),
    (TableCondKind::FirstRow, "Header row"),
    (TableCondKind::LastRow, "Total row"),
    (TableCondKind::FirstCol, "First column"),
    (TableCondKind::LastCol, "Last column"),
    (TableCondKind::Band1Vert, "Odd banded columns"),
    (TableCondKind::Band2Vert, "Even banded columns"),
    (TableCondKind::Band1Horz, "Odd banded rows"),
    (TableCondKind::Band2Horz, "Even banded rows"),
    (TableCondKind::NeCell, "Top right cell"),
    (TableCondKind::NwCell, "Top left cell"),
    (TableCondKind::SeCell, "Bottom right cell"),
    (TableCondKind::SwCell, "Bottom left cell"),
];
const STYLE_LINES: [&str; 9] = [
    "As it is",
    "No borders",
    "All borders",
    "Outside borders",
    "Inside borders",
    "Top border",
    "Bottom border",
    "Left border",
    "Right border",
];
const STYLE_ALIGN: [(Option<Alignment>, &str); 5] = [
    (None, "As the text"),
    (Some(Alignment::Left), "Left"),
    (Some(Alignment::Center), "Center"),
    (Some(Alignment::Right), "Right"),
    (Some(Alignment::Justify), "Justified"),
];

fn count(f: &Form, key: Key) -> usize {
    f.number_of(key).unwrap_or(1.0).round().max(1.0) as usize
}

fn margins_of(f: &Form, keys: [Key; 4]) -> CellMargins {
    let [top, bottom, left, right] = keys.map(|k| f.number_of(k).map(to_twips));
    CellMargins {
        top,
        left,
        bottom,
        right,
    }
}

fn add_margins(f: &mut Form, keys: [Key; 4], m: CellMargins) {
    let labels = ["Top:", "Bottom:", "Left:", "Right:"];
    let own = [m.top, m.bottom, m.left, m.right];
    for ((key, label), v) in keys.into_iter().zip(labels).zip(own) {
        let v = v.map_or(0.0, twips);
        f.number(key, label, 3, Unit::Inches, Some(v), 14.4, (0.0, LARGEST));
    }
}

impl AppController {
    // -------------------------------------------------------------------------------- new tables

    pub(super) fn insert_table_form() -> Form {
        let mut f = Form::new(FormKind::InsertTable, "Insert Table", 380.0);
        f.title("Table size");
        let whole = |f: &mut Form, key, label, value, most| {
            f.number(key, label, 6, Unit::Count, Some(value), 1.0, (1.0, most));
        };
        whole(&mut f, "columns", "Number of columns:", 5.0, 63.0);
        whole(&mut f, "rows", "Number of rows:", 2.0, 1000.0);
        f.title("AutoFit behavior");
        f.pick("fit", "", 12, FITS.map(|(_, n)| n), Some(0));
        f
    }

    pub(super) fn apply_insert_table(&mut self, f: &Form) {
        let (columns, rows) = (count(f, "columns").min(63), count(f, "rows").min(1000));
        let texts = vec![vec![String::new(); columns]; rows];
        let mut made = self.make_table(&texts, self.room_for_table());
        let fit = FITS[f.chosen("fit").unwrap_or(0)].0;
        made.table.auto_fit = fit;
        if fit == TableAutoFit::Window {
            made.table.width_pct = Some(Pct50::FULL);
        }
        self.insert_table("Insert Table", made.table, made.paragraphs, None);
    }

    // ------------------------------------------------------------------------------- properties

    pub(super) fn table_properties_form(&mut self) -> Option<Form> {
        let (id, block) = self.cells_here()?;
        let t = self.doc.tables[&id].clone();
        let cells = t.cells_in(&block);
        let (r, c) = *cells.first()?;
        let (row, cell) = (&t.rows[r], &t.rows[r].cells[c]);
        let slices = self.layout.pages.iter().flat_map(|p| &p.tables);
        let drawn = { slices }.find(|s| s.table_id == id).cloned();
        let mut f = Form::new(FormKind::TableProperties, "Table Properties", 480.0);

        f.tab("Table");
        f.title("Size");
        let wide = drawn.as_ref().map_or(Twip(7200), |s| s.width);
        f.check(
            "sized",
            "Preferred width in percent",
            6,
            Some(t.width_pct.is_some()),
        );
        let percent = t.width_pct.map_or(100.0, |p| f64::from(p.0) / 50.0);
        f.number(
            "percent",
            "Percent of the page:",
            6,
            Unit::Percent,
            Some(percent),
            5.0,
            (1.0, 600.0),
        );
        f.enable("percent", t.width_pct.is_some());
        f.number(
            "wide",
            "Width:",
            6,
            Unit::Inches,
            Some(twips(wide)),
            144.0,
            (120.0, LARGEST),
        );
        f.enable("wide", t.width_pct.is_none());
        let fit = place(FITS.map(|(v, _)| v), &t.auto_fit);
        f.pick("fit", "Columns:", 6, FITS.map(|(_, n)| n), fit);
        f.title("Alignment");
        let align = place(TABLE_ALIGN.map(|(v, _)| v), &t.align);
        f.pick("align", "Alignment:", 6, TABLE_ALIGN.map(|(_, n)| n), align);
        f.number(
            "indent",
            "Indent from left:",
            6,
            Unit::Inches,
            Some(t.indent.map_or(0.0, twips)),
            144.0,
            (-LARGEST, LARGEST),
        );
        f.pick(
            "direction",
            "Table direction:",
            6,
            ["Left-to-right", "Right-to-left"],
            Some(usize::from(t.right_to_left)),
        );
        f.title("Default cell margins");
        add_margins(&mut f, MARGIN_KEYS, t.cell_margins.or(CellMargins::WORD));

        f.tab("Row");
        let many = block.rows.len() > 1;
        f.title(&if many {
            format!("Rows {} to {}", block.rows.start + 1, block.rows.end)
        } else {
            format!("Row {}", block.rows.start + 1)
        });
        f.check("tall", "Specify height", 4, Some(row.height.is_some()));
        let shown = drawn.as_ref().and_then(|s| {
            let at = s.row_indices.iter().position(|i| *i == r)?;
            s.row_heights.get(at).copied()
        });
        let height = row.height.or(shown).unwrap_or(Twip(300));
        f.number(
            "height",
            "Height:",
            4,
            Unit::Inches,
            Some(twips(height)),
            144.0,
            (0.0, LARGEST),
        );
        f.pick(
            "rule",
            "Row height is:",
            4,
            ["At least", "Exactly"],
            Some(usize::from(row.exact)),
        );
        f.title("Options");
        f.check(
            "break",
            "Allow row to break across pages",
            12,
            Some(!row.cant_split),
        );
        f.check(
            "header",
            "Repeat as header row at the top of each page",
            12,
            Some(row.is_header),
        );

        f.tab("Column");
        let many = block.cols.len() > 1;
        f.title(&if many {
            format!("Columns {} to {}", block.cols.start + 1, block.cols.end)
        } else {
            format!("Column {}", block.cols.start + 1)
        });
        let widths = drawn.as_ref().map(|s| {
            let mut own = s.col_widths.clone();
            if t.right_to_left {
                own.reverse();
            }
            own
        });
        let widths = widths.unwrap_or_else(|| t.grid_cols.clone());
        let width = widths.get(block.cols.start).copied();
        f.number(
            "column",
            "Preferred width:",
            6,
            Unit::Inches,
            width.map(twips),
            144.0,
            (120.0, LARGEST),
        );

        f.tab("Cell");
        f.title("Text in the cell");
        let align = place(CELL_ALIGN.map(|(v, _)| v), &cell.v_align);
        f.pick(
            "cell_align",
            "Vertical alignment:",
            6,
            CELL_ALIGN.map(|(_, n)| n),
            align,
        );
        let turned = place(DIRECTIONS.map(|(v, _)| v), &cell.direction);
        f.pick(
            "turned",
            "Text direction:",
            6,
            DIRECTIONS.map(|(_, n)| n),
            turned,
        );
        f.title("Cell margins");
        let own = cell.margins != CellMargins::default();
        f.check("same", "Same as the whole table", 12, Some(!own));
        let shown = cell.margins.or(t.cell_margins.or(CellMargins::WORD));
        add_margins(&mut f, CELL_MARGIN_KEYS, shown);

        f.tab("Alt Text");
        f.note("Title and description are read to people who cannot see the table.");
        f.text("title", "Title:", 12, t.title.clone());
        f.text("description", "Description:", 12, t.description);
        f.tab = 0;
        Some(f)
    }

    pub(super) fn table_properties_changed(f: &mut Form, key: Key) {
        match key {
            "sized" => {
                let on = f.is_on("sized");
                f.enable("percent", on);
                f.enable("wide", !on);
            }
            "height" | "rule" if !f.is_on("tall") => f.set_check("tall", true),
            k if CELL_MARGIN_KEYS.contains(&k) => f.set_check("same", false),
            _ => {}
        }
    }

    pub(super) fn apply_table_properties(&mut self, f: &Form) {
        let Some((id, block)) = self.cells_here() else {
            return;
        };
        let changed = |k: Key| f.was_changed(k);
        let last_header = block.rows.end;
        self.change_table("Table Properties", id, |t, _| {
            if changed("fit") {
                t.auto_fit = FITS[f.chosen("fit").unwrap_or(0)].0;
            }
            if f.any_changed(&["sized", "percent"]) {
                let percent = f.number_of("percent").unwrap_or(100.0) * 50.0;
                let on = f.is_on("sized");
                t.width_pct = on.then_some(Pct50(percent.round() as i32));
                if on && t.auto_fit == TableAutoFit::Fixed {
                    t.auto_fit = TableAutoFit::Window;
                }
            }
            if changed("wide") && !f.is_on("sized") {
                let total: i64 = t.grid_cols.iter().map(|w| i64::from(w.0)).sum();
                let wide = f.number_of("wide").unwrap_or(7200.0).round() as i64;
                for w in &mut t.grid_cols {
                    w.0 = (i64::from(w.0) * wide / total.max(1)).max(120) as i32;
                }
                t.auto_fit = TableAutoFit::Fixed;
                t.fit_cells();
            }
            if changed("align") {
                t.align = TABLE_ALIGN[f.chosen("align").unwrap_or(0)].0;
            }
            if changed("indent") {
                let indent = f.number_of("indent").map(to_twips);
                t.indent = indent.filter(|i| i.0 != 0);
            }
            if changed("direction") {
                t.right_to_left = f.chosen("direction") == Some(1);
            }
            if f.any_changed(&MARGIN_KEYS) {
                t.cell_margins = margins_of(f, MARGIN_KEYS);
            }
            for row in &mut t.rows[block.rows.clone()] {
                if f.any_changed(&["tall", "height", "rule"]) {
                    let on = f.is_on("tall");
                    let height = f.number_of("height").map(to_twips);
                    row.height = height.filter(|_| on);
                    row.exact = on && f.chosen("rule") == Some(1);
                }
                if changed("break") {
                    row.cant_split = !f.is_on("break");
                }
            }
            if changed("header") {
                // Only rows from the first one on can repeat.
                let on = f.is_on("header");
                for (n, row) in t.rows.iter_mut().enumerate() {
                    row.is_header = on && n < last_header;
                }
            }
            if changed("column")
                && let Some(width) = f.number_of("column").map(to_twips)
            {
                let last = block.cols.end.min(t.grid_cols.len());
                t.grid_cols[block.cols.start.min(last)..last].fill(width);
                t.auto_fit = TableAutoFit::Fixed;
                t.fit_cells();
            }
            for (row, cell) in t.cells_in(&block) {
                let cell = &mut t.rows[row].cells[cell];
                if changed("cell_align") {
                    cell.v_align = CELL_ALIGN[f.chosen("cell_align").unwrap_or(0)].0;
                }
                if changed("turned") {
                    cell.direction = DIRECTIONS[f.chosen("turned").unwrap_or(0)].0;
                }
                if f.is_on("same") {
                    if changed("same") {
                        cell.margins = CellMargins::default();
                    }
                } else if changed("same") || f.any_changed(&CELL_MARGIN_KEYS) {
                    cell.margins = margins_of(f, CELL_MARGIN_KEYS);
                }
            }
            if changed("title") {
                t.title = f.text_of("title").trim().to_string();
            }
            if changed("description") {
                t.description = f.text_of("description").trim().to_string();
            }
            Vec::new()
        });
    }

    // --------------------------------------------------------------------- borders and shading

    /// Whether the sides of the selected cells have a line, in the order of [`LINES`].
    pub(crate) fn lines_shown(&self) -> Option<[bool; 8]> {
        let (id, block) = self.block_here()?;
        let table = &self.doc.tables[&id];
        let style = table.style_id.as_ref();
        let style = style.and_then(|s| self.doc.table_styles.get(s));
        let size = (table.rows.len(), table.column_count());
        let mut on = [true; 8];
        let mut seen = [false; 8];
        for (row, cell) in table.cells_in(&block) {
            let own = &table.rows[row].cells[cell];
            let cols = table.columns_of(row, cell);
            let rows = table.rows_of(row, cell);
            let look = style.map(|s| {
                let col = kata_model::table_style::style_column(cols.clone(), size.1);
                let flags = table.style_flags();
                s.resolve_cell(row, size.0, col, size.1, flags, &self.doc.theme)
            });
            let mut borders = look.map(|l| l.borders).unwrap_or_default();
            borders.merge_from(&table.borders);
            borders.merge_from(&table.outer_borders.on_outline(row, cols.clone(), size));
            borders.merge_from(&own.borders);
            let line =
                |b: &Option<BorderSpec>| b.as_ref().is_some_and(|b| b.style != BorderStyle::None);
            let mut note = |n: usize, there: bool| {
                seen[n] = true;
                on[n] &= there;
            };
            if row == rows.start {
                let n = if row == block.rows.start { 0 } else { 4 };
                note(n, line(&borders.top));
            }
            if row + 1 == block.rows.end {
                note(1, line(&borders.bottom));
            }
            note(
                if cols.start == block.cols.start { 2 } else { 5 },
                line(&borders.left),
            );
            if cols.end == block.cols.end {
                note(3, line(&borders.right));
            }
            note(6, line(&own.diagonals[0]));
            note(7, line(&own.diagonals[1]));
        }
        Some(std::array::from_fn(|n| on[n] && seen[n]))
    }

    pub(super) fn table_borders_form(&mut self) -> Option<Form> {
        let (id, block) = self.cells_here()?;
        let table = &self.doc.tables[&id];
        let cells = table.cells_in(&block);
        let (row, cell) = *cells.first()?;
        let fill = table.rows[row].cells[cell].shading.clone();
        let whole = block == table.whole();
        let on = self.lines_shown().unwrap_or_default();
        let several = self.cell_block().is_some();
        let mut f = Form::new(FormKind::TableBorders, "Borders and Shading", 500.0);
        f.tab("Borders");
        let setting = match on {
            [false, false, false, false, false, false, false, false] => 0,
            [true, true, true, true, false, false, false, false] => 1,
            [true, true, true, true, true, true, false, false] => 2,
            _ => 3,
        };
        f.pick(
            "setting",
            "Setting:",
            6,
            ["None", "Box", "All", "Custom"],
            Some(setting),
        );
        let to = usize::from(!whole && (several || self.table_pen != BorderSpec::default()));
        f.pick(
            "to",
            "Apply to:",
            6,
            ["Table", "Cell"],
            Some(to.max(usize::from(!whole))),
        );
        let pen = self.table_pen.clone();
        add_line_fields(&mut f, Some(&pen), None);
        f.title("Lines");
        for ((key, label, _), on) in LINES.into_iter().zip(on) {
            f.check(key, label, 4, Some(on));
        }
        f.add("sample", "", 12, Input::Preview(110.0));
        f.tab("Shading");
        let fill = fill.filter(|c| *c != ColorValue::Auto);
        f.color("fill", "Fill:", 6, "No color", fill);
        f.pick(
            "to2",
            "Apply to:",
            6,
            ["Table", "Cell"],
            Some(usize::from(!whole)),
        );
        f.tab = 0;
        Some(f)
    }

    pub(super) fn table_borders_changed(f: &mut Form, key: Key) {
        let set = |f: &mut Form, on: [bool; 6]| {
            for ((key, ..), on) in LINES.into_iter().zip(on) {
                f.set_check(key, on);
            }
        };
        match key {
            "setting" => match f.chosen(key) {
                Some(0) => {
                    set(f, [false; 6]);
                    f.set_check("falling", false);
                    f.set_check("rising", false);
                }
                Some(1) => set(f, [true, true, true, true, false, false]),
                Some(2) => set(f, [true; 6]),
                _ => {}
            },
            "to" | "to2" => {
                let other = if key == "to" { "to2" } else { "to" };
                if let Some(at) = f.chosen(key).filter(|at| f.chosen(other) != Some(*at)) {
                    f.choose(other, at);
                }
            }
            "style" | "line_color" | "width" if f.chosen("setting") == Some(0) => {
                f.choose("setting", 2);
                set(f, [true; 6]);
            }
            k if LINES.iter().any(|l| l.0 == k) => f.choose("setting", 3),
            _ => {}
        }
    }

    pub(super) fn apply_table_borders(&mut self, f: &Form) {
        let line = line_of(f, 0.0);
        let new_look = f.any_changed(&["setting", "style", "width", "line_color"]);
        let mut lines: Vec<(Vec<CellSide>, BorderSpec)> = Vec::new();
        for (key, _, side) in LINES {
            // Lines that stay as they were keep their own look.
            if f.is_on(key) && (new_look || f.was_changed(key)) {
                lines.push((vec![side], line.clone()));
            } else if !f.is_on(key) && f.was_changed(key) {
                lines.push((vec![side], no_border()));
            }
        }
        let all = f.chosen("to") == Some(0);
        if !lines.is_empty() {
            self.set_table_lines(&lines, all);
            self.table_pen = line;
        }
        if f.was_changed("fill")
            && let Some((id, block)) = self.cells_here()
        {
            let fill = f.color_of("fill").or(Some(ColorValue::Auto));
            self.edit_table("Shade Cells", id, |t| {
                let block = if all { t.whole() } else { block };
                for (row, cell) in t.cells_in(&block) {
                    t.rows[row].cells[cell].shading.clone_from(&fill);
                }
            });
        }
    }

    pub(super) fn draw_table_border_preview(&self, p: &mut Paint<'_>, f: &Form, r: UiRect) {
        p.fill(r, 3.0, Color::WHITE);
        p.outline(r, 3.0, 1.0, p.pal.border);
        let area = UiRect::new(r.x + r.w * 0.5 - 90.0, r.y + 14.0, 180.0, r.h - 28.0);
        if let Some(color) = f.color_of("fill") {
            p.fill(area, 0.0, color.resolve(&self.doc.theme, Color::WHITE));
        }
        let line = line_of(f, 0.0);
        let color = line.color.resolve(&self.doc.theme, Color::BLACK);
        let wide = (f32::from(line.width.0) / 6.0).max(1.0);
        let (x0, y0, x1, y1) = (area.x, area.y, area.x + area.w, area.y + area.h);
        let (mx, my) = (area.x + area.w * 0.5, area.y + area.h * 0.5);
        for (cx, cy) in [(x0, y0), (mx, y0), (x0, my), (mx, my)] {
            for n in 0..2 {
                let bar = UiRect::new(cx + 14.0, cy + 12.0 + n as f32 * 9.0, 62.0, 2.0);
                p.fill(bar, 0.0, Color::rgb(0xC0, 0xC4, 0xCA));
            }
        }
        for (key, lines) in [
            ("top", vec![((x0, y0), (x1, y0))]),
            ("bottom", vec![((x0, y1), (x1, y1))]),
            ("left", vec![((x0, y0), (x0, y1))]),
            ("right", vec![((x1, y0), (x1, y1))]),
            ("across", vec![((x0, my), (x1, my))]),
            ("down", vec![((mx, y0), (mx, y1))]),
        ] {
            for (from, to) in lines.into_iter().filter(|_| f.is_on(key)) {
                draw_line_style(p, from, to, wide, line.style, color);
            }
        }
        for (cx, cy) in [(x0, y0), (mx, y0), (x0, my), (mx, my)] {
            let (ex, ey) = (cx + area.w * 0.5, cy + area.h * 0.5);
            if f.is_on("falling") {
                p.line((cx, cy), (ex, ey), wide, color);
            }
            if f.is_on("rising") {
                p.line((cx, ey), (ex, cy), wide, color);
            }
        }
    }

    // -------------------------------------------------------------------- splitting and deleting

    pub(super) fn split_cells_form(&mut self) -> Option<Form> {
        self.cells_here()?;
        let several = self.cell_block().is_some();
        let mut f = Form::new(FormKind::SplitCells, "Split Cells", 340.0);
        let whole = |f: &mut Form, key, label, value, most| {
            f.number(key, label, 6, Unit::Count, Some(value), 1.0, (1.0, most));
        };
        whole(&mut f, "columns", "Number of columns:", 2.0, 63.0);
        whole(&mut f, "rows", "Number of rows:", 1.0, 100.0);
        f.check("merge", "Merge cells before split", 12, Some(several));
        f.enable("merge", several);
        Some(f)
    }

    pub(super) fn apply_split_cells(&mut self, f: &Form) -> Result<(), String> {
        let (columns, rows) = (count(f, "columns").min(63), count(f, "rows").min(100));
        if columns * rows == 1 {
            return Err("Enter more than one column or row".into());
        }
        self.split_cells(columns, rows, f.is_on("merge"));
        Ok(())
    }

    pub(super) fn delete_cells_form(&mut self) -> Option<Form> {
        self.cells_here()?;
        let mut f = Form::new(FormKind::DeleteCells, "Delete Cells", 340.0);
        let ways = [
            "Shift cells left",
            "Shift cells up",
            "Delete entire row",
            "Delete entire column",
        ];
        f.list("how", "", 12, 4, ways, Some(0));
        Some(f)
    }

    pub(super) fn apply_delete_cells(&mut self, f: &Form) {
        self.delete_cells(match f.chosen("how") {
            Some(1) => DeleteCells::ShiftUp,
            Some(2) => DeleteCells::Rows,
            Some(3) => DeleteCells::Columns,
            _ => DeleteCells::ShiftLeft,
        });
    }

    // ------------------------------------------------------------------------------ table styles

    pub(super) fn table_style_form(&mut self, is_new: bool) -> Option<Form> {
        let (id, _) = self.cells_here()?;
        let own = self.doc.tables[&id].style_id.clone();
        let base = own.and_then(|s| self.doc.table_styles.get(&s).cloned());
        let base = base.unwrap_or_else(TableStyleDef::table_grid);
        let draft = if is_new {
            let name = (1..10_000)
                .map(|n| format!("Table Style {n}"))
                .find(|n| self.doc.table_styles.values().all(|s| s.name != *n));
            TableStyleDef {
                name: name.unwrap_or_default(),
                id: String::new(),
                ..base
            }
        } else {
            base
        };
        let (kind, title) = if is_new {
            (FormKind::NewTableStyle, "New Table Style")
        } else {
            (FormKind::ModifyTableStyle, "Modify Table Style")
        };
        let mut f = Form::new(kind, title, 520.0);
        f.title("Properties");
        f.text("name", "Name:", 6, draft.name.clone());
        f.enable("name", is_new || !is_design(&draft.id));
        let all = self.table_style_names().into_iter();
        let names: Vec<String> = std::iter::once("(keep)".to_string())
            .chain(all.flat_map(|(_, s)| s).map(|s| s.name))
            .collect();
        f.pick("base", "Start from:", 6, names, Some(0));
        f.title("Formatting");
        f.pick(
            "part",
            "Apply formatting to:",
            6,
            PARTS.map(|(_, n)| n),
            Some(0),
        );
        f.pick(
            "align",
            "Text alignment:",
            6,
            STYLE_ALIGN.map(|(_, n)| n),
            None,
        );
        f.pick("font", "Font:", 6, self.font_menu(), None);
        f.text("size", "Size:", 3, "");
        f.color("color", "Font color:", 3, "Automatic", None);
        f.check("bold", "Bold", 3, Some(false));
        f.check("italic", "Italic", 3, Some(false));
        f.color("fill", "Shading:", 6, "No color", None);
        let pen = self.table_pen.clone();
        add_line_fields(&mut f, Some(&pen), None);
        f.pick("lines", "Borders:", 6, STYLE_LINES, Some(0));
        f.add("sample", "", 12, Input::Preview(128.0));
        f.data = FormData::TableStyle(Box::new(draft));
        Self::sync_table_style(&mut f);
        Some(f)
    }

    /// Shows what the chosen part of the style has.
    fn sync_table_style(f: &mut Form) {
        let part = PARTS[f.chosen("part").unwrap_or(0)].0;
        let FormData::TableStyle(draft) = &f.data else {
            return;
        };
        let look = draft.conditionals.get(&part).cloned().unwrap_or_default();
        let on = |t: ToggleProp| t == ToggleProp::ToggleOn;
        let align = place(STYLE_ALIGN.map(|(a, _)| a), &look.ppr.alignment);
        let font = match &look.rpr.font {
            Some(FontRef::Direct(name)) => Some(name.clone()),
            _ => None,
        };
        let size = look
            .rpr
            .size
            .map_or(String::new(), |s| (f64::from(s.0) / 2.0).to_string());
        f.set_check("bold", on(look.rpr.bold));
        f.set_check("italic", on(look.rpr.italic));
        f.set_text("size", size);
        f.set_color("color", look.rpr.color.clone());
        f.set_color("fill", look.shading.clone());
        f.choose("align", align.unwrap_or(0));
        f.choose("lines", 0);
        let at = f.part("font").and_then(|p| match &p.input {
            Input::Pick { options, .. } => options.iter().position(|o| Some(o) == font.as_ref()),
            _ => None,
        });
        if let Some(part) = f.part_mut("font")
            && let Input::Pick { chosen, .. } = &mut part.input
        {
            *chosen = at;
        }
    }

    pub(super) fn table_style_changed(&self, f: &mut Form, key: Key) {
        let part = PARTS[f.chosen("part").unwrap_or(0)].0;
        let line = line_of(f, 0.0);
        let on = f.is_on(key);
        let size = f.text_of("size").trim().replace(',', ".").parse::<f64>();
        let size = size.ok().filter(|s| (1.0..=1638.0).contains(s));
        let color = f.color_of("color");
        let fill = f.color_of("fill");
        let align = STYLE_ALIGN[f.chosen("align").unwrap_or(0)].0;
        let font = f.chosen_text("font").map(String::from);
        let lines = f.chosen("lines").unwrap_or(0);
        let base = f.chosen("base").unwrap_or(0);
        let start = (key == "base" && base > 0).then(|| self.table_style_at(base - 1));
        let FormData::TableStyle(draft) = &mut f.data else {
            return;
        };
        if let Some(Some(start)) = start {
            draft.conditionals = start.conditionals;
            draft.outer_borders = start.outer_borders;
            Self::sync_table_style(f);
            return;
        }
        let look = draft.conditionals.entry(part).or_default();
        match key {
            "part" => {
                Self::sync_table_style(f);
                return;
            }
            "bold" => look.rpr.bold = on_off(on),
            "italic" => look.rpr.italic = on_off(on),
            "size" => look.rpr.size = size.map(|s| HalfPt((s * 2.0).round() as u16)),
            "font" => look.rpr.font = font.map(FontRef::Direct),
            "color" => look.rpr.color = color,
            "fill" => look.shading = fill,
            "align" => look.ppr.alignment = align,
            "lines" | "style" | "width" | "line_color" if lines > 0 => {
                Self::set_style_lines(draft, part, lines, &line);
            }
            _ => {}
        }
        draft
            .conditionals
            .retain(|_, look| *look != TableCondStyle::default());
    }

    fn set_style_lines(
        draft: &mut TableStyleDef,
        part: TableCondKind,
        n: usize,
        line: &BorderSpec,
    ) {
        let whole = part == TableCondKind::WholeTable;
        let outside = draft.outer_borders.clone();
        let look = draft.conditionals.entry(part).or_default();
        let b = &mut look.borders;
        let some = || Some(line.clone());
        let mut around = if whole {
            outside
        } else {
            CellBorders::default()
        };
        match n {
            1 => {
                *b = CellBorders::all(no_border());
                around = CellBorders::default();
            }
            2 => {
                *b = CellBorders::all(line.clone());
                around = CellBorders::default();
            }
            3 if whole => around = CellBorders::all(line.clone()),
            4 if whole => {
                // The outline keeps the look it has.
                let keep = |old: &Option<BorderSpec>, own: &Option<BorderSpec>| {
                    old.clone().or_else(|| own.clone()).or(Some(no_border()))
                };
                around = CellBorders {
                    top: keep(&around.top, &b.top),
                    bottom: keep(&around.bottom, &b.bottom),
                    left: keep(&around.left, &b.left),
                    right: keep(&around.right, &b.right),
                };
                *b = CellBorders::all(line.clone());
            }
            3 | 4 => *b = CellBorders::all(line.clone()),
            5 if whole => around.top = some(),
            6 if whole => around.bottom = some(),
            7 if whole => around.left = some(),
            8 if whole => around.right = some(),
            5 => b.top = some(),
            6 => b.bottom = some(),
            7 => b.left = some(),
            8 => b.right = some(),
            _ => {}
        }
        if whole {
            draft.outer_borders = around;
        }
    }

    pub(super) fn apply_table_style_form(&mut self, f: &Form, is_new: bool) -> Result<(), String> {
        let FormData::TableStyle(draft) = &f.data else {
            return Ok(());
        };
        let mut style = (**draft).clone();
        let name = f.text_of("name").trim().to_string();
        if name.is_empty() {
            return Err("Enter a name for the style".into());
        }
        let known = self.table_style_names().into_iter();
        let mut known = known.flat_map(|(_, s)| s);
        if known.any(|s| s.name.eq_ignore_ascii_case(&name) && s.id != style.id) {
            return Err("There is a table style with this name already".into());
        }
        style.name = name;
        if is_new {
            let plain: String = style.name.chars().filter(|c| c.is_alphanumeric()).collect();
            let plain = if plain.is_empty() {
                "Table".into()
            } else {
                plain
            };
            let taken = |id: &str| {
                self.doc.table_styles.contains_key(id)
                    || self.doc.styles.styles.contains_key(id)
                    || is_design(id)
            };
            let mut id = plain.clone();
            let mut n = 1;
            while taken(&id) {
                n += 1;
                id = format!("{plain}{n}");
            }
            style.id = id;
            if let Some((id, _)) = self.cells_here() {
                self.use_table_style(id, style, "New Table Style");
            }
        } else if self.doc.table_styles.get(&style.id) != Some(&style) {
            let sel = self.doc.selection;
            let ops = vec![DocOp::UpsertTableStyle { style }];
            self.commit_tx(Transaction::new("Modify Table Style", ops).with_selections(sel, sel));
        }
        Ok(())
    }

    pub(super) fn table_style_sample(&self, f: &Form, room: (f32, f32)) -> Option<Sample> {
        let FormData::TableStyle(draft) = &f.data else {
            return None;
        };
        let words = [
            ["", "Jan", "Feb", "Mar", "Total"],
            ["East", "7", "7", "5", "19"],
            ["West", "6", "4", "7", "17"],
            ["South", "8", "7", "9", "24"],
            ["Total", "21", "18", "21", "60"],
        ];
        let mut doc = self.sample_document();
        let mut style = (**draft).clone();
        style.id = "Sample".into();
        doc.table_styles.insert(style.id.clone(), style);
        let first = doc.first_paragraph_id();
        let id = doc.alloc_node_id();
        let mut table = sample_table(words.len(), words[0].len());
        table.id = id;
        table.style_id = Some("Sample".into());
        (table.last_row, table.last_col, table.band_cols) = (true, true, true);
        let width = Twip((room.0 * 15.0 / 0.75) as i32 - 700);
        table.grid_cols = vec![Twip(width.0 / 5); 5];
        for (row, words) in table.rows.iter_mut().zip(words) {
            for (cell, word) in row.cells.iter_mut().zip(words) {
                let p = doc.alloc_node_id();
                let mut text = kata_model::Paragraph::new(
                    p,
                    kata_model::ParagraphProps {
                        space_before: Some(Twip::ZERO),
                        space_after: Some(Twip::ZERO),
                        ..kata_model::ParagraphProps::default()
                    },
                );
                text.runs
                    .push(kata_model::Run::text(word, kata_model::RunProps::default()));
                doc.paragraphs.insert(p, text);
                cell.blocks = vec![Block::Paragraph(p)];
            }
        }
        doc.tables.insert(id, table);
        doc.sections[0].blocks = vec![Block::Table(id), Block::Paragraph(first)];
        doc.refresh_cell_text();
        self.sample(doc, room, 0.75, |s| {
            s.margin_top = Twip(140);
            s.margin_left = Twip(300);
        })
    }
}
