//! A table in a dialog whose cells can be typed in, such as a list of recipients or the data of a
//! chart.

use kata_primitives::Color;
use kata_render::UiDrawCmd;

use crate::controller::{Modifiers, UiKey};
use crate::form::{FormAction, Key, act};
use crate::paint::Paint;
use crate::popups::{PopupList, draw_scroll_mark};
use crate::sheet_grid::Draft;
use crate::text_field::{FieldId, TextField};
use crate::widgets::UiRect;

pub(crate) const CELL: f32 = 24.0;
const NUMBERS: f32 = 34.0;
const TICKS: f32 = 26.0;
const NARROWEST: f32 = 104.0;

#[derive(Clone, Debug, Default)]
pub struct Grid {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// Which rows are ticked. `None`: the table has no boxes to tick.
    pub ticks: Option<Vec<bool>>,
    /// Whether cells can be changed and rows be added.
    pub editable: bool,
    /// Row and column of the chosen cell
    pub at: (usize, usize),
    /// The text of the chosen cell while it is typed in
    pub(crate) field: TextField,
    pub(crate) start: (usize, usize),
    /// Rows that show at once
    pub shown: usize,
    pub(crate) wide: f32,
    /// Whether its columns have letters, as in a workbook, and grow with what is pasted.
    pub(crate) lettered: bool,
    /// A column to show as sorted, and whether downwards
    pub sorted: Option<(usize, bool)>,
    /// The other corner of the chosen cells. Only sheets of workbooks can have several.
    pub(crate) mark: (usize, usize),
    /// Widths of the columns, if they are not all the same
    pub(crate) widths: Vec<f32>,
    /// The workbook that the cells belong to
    pub(crate) draft: Option<Box<Draft>>,
}

/// What a key did in a table.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pressed {
    /// Nothing, or it moved
    Moved,
    Typed,
    /// Goes on to the next or previous field
    Leaves,
    Ignored,
}

impl Grid {
    pub fn new(columns: Vec<String>, rows: Vec<Vec<String>>, shown: usize) -> Self {
        let mut grid = Self {
            columns,
            rows,
            shown,
            ..Self::default()
        };
        grid.go_to(0, 0);
        grid
    }

    /// A table that can be changed; it always has a row to type in.
    pub fn editable(columns: Vec<String>, mut rows: Vec<Vec<String>>, shown: usize) -> Self {
        if rows.is_empty() {
            rows.push(vec![String::new(); columns.len()]);
        }
        Self {
            editable: true,
            ..Self::new(columns, rows, shown)
        }
    }

    /// A sheet of a workbook with room for more at its right and its end.
    pub fn sheet(mut rows: Vec<Vec<String>>, shown: usize) -> Self {
        let wide = rows.iter().map(Vec::len).max().unwrap_or(0).max(2) + 1;
        for row in &mut rows {
            row.resize(wide, String::new());
        }
        while rows.len() < shown {
            rows.push(vec![String::new(); wide]);
        }
        let mut sheet = Self {
            lettered: true,
            ..Self::editable(vec![String::new(); wide], rows, shown)
        };
        sheet.name_columns();
        sheet
    }

    fn name_columns(&mut self) {
        if self.lettered {
            for (n, name) in self.columns.iter_mut().enumerate() {
                *name = kata_model::graphic::chart::column_name(n);
            }
        }
    }

    /// Adds a row above the chosen one.
    pub fn insert_row(&mut self) {
        let (row, col) = self.at;
        let row = row.min(self.rows.len());
        self.rows
            .insert(row, vec![String::new(); self.columns.len()]);
        if let Some(ticks) = &mut self.ticks {
            ticks.insert(row.min(ticks.len()), true);
        }
        self.go_to(row, col);
    }

    fn narrowest(&self) -> f32 {
        if self.lettered { 74.0 } else { NARROWEST }
    }

    fn lead(&self) -> f32 {
        NUMBERS + if self.ticks.is_some() { TICKS } else { 0.0 }
    }

    /// Where the columns that show are, from the left edge of the table.
    fn places(&self) -> Vec<(usize, f32, f32)> {
        let lead = self.lead();
        if self.widths.is_empty() {
            let across = self.across();
            let wide = (self.wide - lead - 8.0) / across as f32;
            let end = (self.start.1 + across).min(self.columns.len());
            let place = |(n, c)| (c, lead + wide * n as f32, wide);
            return (self.start.1..end).enumerate().map(place).collect();
        }
        let mut x = lead;
        let mut out = Vec::new();
        for (c, wide) in self.widths.iter().enumerate().skip(self.start.1) {
            let room = self.wide - 8.0 - x;
            if room < 20.0 {
                break;
            }
            out.push((c, x, wide.min(room)));
            x += wide;
        }
        out
    }

    /// How many columns show at once.
    fn across(&self) -> usize {
        if !self.widths.is_empty() {
            let mut room = self.wide - self.lead() - 8.0;
            let fits = |w: &&f32| {
                room -= **w;
                room >= 0.0
            };
            let from = self.start.1.min(self.widths.len());
            return self.widths[from..].iter().take_while(fits).count().max(1);
        }
        let room = (self.wide - self.lead() - 8.0) / self.narrowest();
        (room as usize).clamp(1, self.columns.len().max(1))
    }

    fn list(&self) -> PopupList {
        PopupList {
            total: self.rows.len(),
            shown: self.shown,
        }
    }

    pub(crate) fn cell(&self, row: usize, col: usize) -> &str {
        let cells = self.rows.get(row);
        cells.and_then(|r| r.get(col)).map_or("", String::as_str)
    }

    /// Chooses a cell and makes it show.
    pub fn go_to(&mut self, row: usize, col: usize) {
        let row = row.min(self.rows.len().saturating_sub(1));
        let col = col.min(self.columns.len().saturating_sub(1));
        (self.at, self.mark) = ((row, col), (row, col));
        self.field = TextField::new(self.cell(row, col));
        self.field.select_all();
        self.show_cell(row, col);
    }

    pub(crate) fn show_cell(&mut self, row: usize, col: usize) {
        let first = (row + 1).saturating_sub(self.shown);
        self.start.0 = self.start.0.clamp(first, row);
        self.start.1 = self.start.1.min(col);
        while self.start.1 < col && self.start.1 + self.across() <= col {
            self.start.1 += 1;
        }
    }

    /// Takes over what was typed.
    pub(crate) fn typed(&mut self) {
        let (row, col) = self.at;
        let width = self.columns.len();
        if let Some(cells) = self.rows.get_mut(row) {
            cells.resize(width, String::new());
            if let Some(cell) = cells.get_mut(col) {
                self.field.text().clone_into(cell);
            }
        }
    }

    pub fn add_row(&mut self) {
        self.rows.push(vec![String::new(); self.columns.len()]);
        if let Some(ticks) = &mut self.ticks {
            ticks.push(true);
        }
        self.go_to(self.rows.len() - 1, 0);
    }

    pub fn remove_row(&mut self) {
        let (row, col) = self.at;
        if row < self.rows.len() {
            self.rows.remove(row);
            if let Some(ticks) = self.ticks.as_mut().filter(|t| row < t.len()) {
                ticks.remove(row);
            }
        }
        if self.rows.is_empty() && self.editable {
            self.add_row();
        }
        self.go_to(row, col);
    }

    /// Adds a column after the chosen one.
    pub fn add_column(&mut self, name: &str) {
        let at = (self.at.1 + 1).min(self.columns.len());
        self.columns.insert(at, name.to_string());
        for row in &mut self.rows {
            row.insert(at.min(row.len()), String::new());
        }
        self.name_columns();
        self.go_to(self.at.0, at);
    }

    pub fn remove_column(&mut self) {
        let at = self.at.1;
        if self.columns.len() > 1 {
            self.columns.remove(at);
            for row in self.rows.iter_mut().filter(|r| at < r.len()) {
                row.remove(at);
            }
            self.name_columns();
            self.go_to(self.at.0, at);
        }
    }

    pub(crate) fn scroll(&mut self, rows: i32) {
        let to = self.start.0.saturating_add_signed(rows as isize);
        self.start.0 = to.min(self.list().last_start());
    }

    pub(crate) fn scrolls(&self) -> bool {
        self.list().last_start() > 0
    }

    pub(crate) fn scroll_across(&mut self, columns: i32) {
        let last = self.columns.len() - self.across().min(self.columns.len());
        let to = self.start.1.saturating_add_signed(columns as isize);
        self.start.1 = to.min(last);
    }

    /// Puts copied cells into the table, from the chosen one on. Says whether the text had cells.
    pub(crate) fn paste(&mut self, text: &str) -> bool {
        let text = text.trim_end_matches(['\r', '\n']);
        if !self.editable || !text.contains(['\t', '\n']) {
            return false;
        }
        let (row, col) = self.at;
        if self.lettered {
            let wide = text.split('\n').map(|l| l.split('\t').count()).max();
            let wide = (col + wide.unwrap_or(0)).min(1000);
            if wide > self.columns.len() {
                self.columns.resize(wide, String::new());
                self.name_columns();
            }
        }
        for (r, line) in text.split('\n').enumerate() {
            while self.rows.len() <= row + r {
                self.add_row();
            }
            let cells = &mut self.rows[row + r];
            cells.resize(self.columns.len(), String::new());
            for (c, value) in line.trim_end_matches('\r').split('\t').enumerate() {
                if let Some(cell) = cells.get_mut(col + c) {
                    value.trim().clone_into(cell);
                }
            }
        }
        self.go_to(row, col);
        true
    }

    pub(crate) fn press(&mut self, key: UiKey, mods: Modifiers) -> Pressed {
        if let Some(done) = self.press_in_sheet(key, mods) {
            return done;
        }
        let (row, col) = self.at;
        let (last_row, last_col) = (
            self.rows.len().saturating_sub(1),
            self.columns.len().saturating_sub(1),
        );
        let whole = self.field.selection() == (0..self.field.text().len());
        match key {
            UiKey::Tab if mods.shift => match (row, col) {
                (0, 0) => return Pressed::Leaves,
                (_, 0) => self.go_to(row - 1, last_col),
                _ => self.go_to(row, col - 1),
            },
            UiKey::Tab if col < last_col => self.go_to(row, col + 1),
            UiKey::Tab if row < last_row => self.go_to(row + 1, 0),
            UiKey::Tab => {
                let is_blank = self
                    .rows
                    .last()
                    .is_none_or(|r| r.iter().all(String::is_empty));
                if !self.editable || is_blank {
                    return Pressed::Leaves;
                }
                self.add_row();
                return Pressed::Typed;
            }
            UiKey::Enter if self.editable && !mods.primary() => {
                if row == last_row {
                    return Pressed::Ignored;
                }
                self.go_to(row + 1, col);
            }
            UiKey::Up => self.go_to(row.saturating_sub(1), col),
            UiKey::Down => self.go_to(row + 1, col),
            UiKey::PageUp => self.go_to(row.saturating_sub(self.shown), col),
            UiKey::PageDown => self.go_to(row + self.shown, col),
            // As long as nothing was typed, the arrows go from cell to cell.
            UiKey::Left if whole && !mods.shift && !mods.primary() => {
                self.go_to(row, col.saturating_sub(1));
            }
            UiKey::Right if whole && !mods.shift && !mods.primary() => self.go_to(row, col + 1),
            _ if self.editable => {
                let before = self.field.text().to_string();
                if !self.field.press(key, mods) {
                    return Pressed::Ignored;
                }
                if self.field.text() != before {
                    self.typed();
                    return Pressed::Typed;
                }
            }
            _ => return Pressed::Ignored,
        }
        Pressed::Moved
    }

    pub(crate) fn draw(&self, p: &mut Paint<'_>, key: Key, r: UiRect, focused: bool) {
        let pal = p.pal;
        p.fill(r, 4.0, pal.input_bg);
        let across = self.across();
        let area = self.area();
        let several = !area.is_cell();
        let head = UiRect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, CELL);
        p.fill(head, 3.0, pal.active_bg);
        let hidden = self.columns.len() > across;
        let columns = self.places();
        for (c, x, wide) in columns.iter().copied() {
            let cell = UiRect::new(r.x + x, head.y, wide, CELL);
            if self.draft.is_some() && (area.cols[0]..=area.cols[1]).contains(&c) {
                p.fill(cell, 0.0, pal.hover_bg);
            }
            let label = UiRect::new(cell.x + 6.0, cell.y, cell.w - 24.0, cell.h);
            p.write_in(label, true, pal.text, &self.columns[c]);
            if let Some((_, down)) = self.sorted.filter(|s| s.0 == c) {
                let turn = if down { 1.0 } else { -1.0 };
                let at = (cell.x + cell.w - 10.0, cell.y + CELL * 0.5);
                p.arrow(at, (0.0, turn), 4.0, pal.text_muted);
            }
            p.hit(cell, act(FormAction::Head(key, c)), "");
        }
        if hidden {
            for (n, step) in [-1_i32, 1].into_iter().enumerate() {
                let b = UiRect::new(r.x + 3.0 + 14.0 * n as f32, head.y + 3.0, 13.0, 18.0);
                if p.over(b) {
                    p.fill(b, 2.0, pal.hover_bg);
                }
                let middle = (b.x + 6.5, b.y + 9.0);
                p.arrow(middle, (step as f32, 0.0), 4.0, pal.text);
                p.hit(b, act(FormAction::Across(key, step)), "More columns");
            }
        }
        if let Some(ticks) = &self.ticks {
            let all = !ticks.is_empty() && ticks.iter().all(|t| *t);
            let at = (r.x + NUMBERS + 4.0, head.y + 4.0);
            p.check_box(at, "", all, Some(act(FormAction::Tick(key, None))));
        }
        let start = self.start.0.min(self.list().last_start());
        for row in start..(start + self.shown).min(self.rows.len()) {
            let y = r.y + 1.0 + CELL * (row - start + 1) as f32;
            let line = UiRect::new(r.x + 1.0, y, r.w - 2.0, CELL);
            if row == self.at.0 && self.draft.is_none() {
                p.fill(line, 0.0, pal.hover_bg);
            }
            let number = format!("{}", row + 1);
            let x = r.x + NUMBERS - 6.0 - p.width(&number, 11.0, false);
            p.write((x, y + 16.0), 11.0, false, pal.text_muted, &number);
            if let Some(ticks) = &self.ticks {
                let on = ticks.get(row).copied().unwrap_or(false);
                let at = (r.x + NUMBERS + 4.0, y + 4.0);
                p.check_box(at, "", on, Some(act(FormAction::Tick(key, Some(row)))));
            }
            if self.draft.is_some() {
                let head = UiRect::new(r.x + 1.0, y, NUMBERS - 1.0, CELL);
                if (area.rows[0]..=area.rows[1]).contains(&row) {
                    p.fill(head, 0.0, pal.hover_bg);
                    p.write((x, y + 16.0), 11.0, true, pal.text, &number);
                }
                p.hit(head, act(FormAction::Row(key, row)), "");
            }
            for (c, x, wide) in columns.iter().copied() {
                let cell = UiRect::new(r.x + x, y, wide, CELL);
                let sheet = self.draft.is_some();
                if sheet && !(self.at == (row, c) && focused && self.is_typing()) {
                    self.draw_cell(p, (row, c), cell);
                    if several && area.holds(row, c) && self.at != (row, c) {
                        let mark = Color {
                            a: 60,
                            ..pal.accent
                        };
                        p.fill(cell, 0.0, mark);
                    }
                    p.hit(cell, act(FormAction::Cell(key, row, c)), "");
                    continue;
                }
                if self.at == (row, c) && focused && self.editable {
                    p.field(cell, FieldId::Form(key), &self.field, true);
                    continue;
                }
                let label = UiRect::new(cell.x + 6.0, cell.y, cell.w - 10.0, cell.h);
                // Only the first line of longer texts
                let text = self.cell(row, c).lines().next().unwrap_or("");
                p.write_in(label, false, pal.text, text);
                if self.at == (row, c) && focused {
                    p.outline(cell, 2.0, 1.5, pal.accent);
                }
                p.hit(cell, act(FormAction::Cell(key, row, c)), "");
            }
            p.line((r.x + 1.0, y), (r.x + r.w - 1.0, y), 1.0, pal.divider);
        }
        let bottom = r.y + 1.0 + CELL * (self.rows.len().min(self.shown) + 1) as f32;
        for (_, x, _) in columns.iter().skip(1) {
            let x = r.x + x;
            p.line((x, r.y + 1.0), (x, bottom), 1.0, pal.divider);
        }
        if self.draft.is_some() {
            let last = (start + self.shown).min(self.rows.len());
            for row in start..last {
                let y = r.y + 1.0 + CELL * (row - start + 1) as f32;
                for (c, x, wide) in columns.iter().copied() {
                    let cell = UiRect::new(r.x + x, y, wide, CELL);
                    self.draw_cell_edges(p, (row, c), cell);
                    if self.at == (row, c) && !(focused && self.is_typing()) {
                        p.outline(cell, 1.0, 2.0, pal.accent);
                    }
                }
            }
        }
        let edge = if focused { pal.accent } else { pal.border };
        p.outline(r, 4.0, 1.0, edge);
        let track = UiRect::new(r.x + r.w - 6.0, r.y + CELL + 3.0, 3.0, r.h - CELL - 6.0);
        draw_scroll_mark(p.cmds, track, self.list(), start, pal);
    }
}

/// Text of several lines. Shows the part around the cursor.
pub(crate) fn draw_lines(
    p: &mut Paint<'_>,
    key: Key,
    r: UiRect,
    field: &TextField,
    focused: bool,
    enabled: bool,
) {
    let pal = p.pal;
    p.fill(r, 4.0, pal.input_bg);
    let (thick, color) = if focused {
        (2.0, pal.accent)
    } else {
        (1.0, pal.border)
    };
    p.outline(r, 4.0, thick, color);
    p.cmds.push(UiDrawCmd::PushClip {
        x: r.x + 2.0,
        y: r.y + 2.0,
        w: r.w - 4.0,
        h: r.h - 4.0,
    });
    let shown = ((r.h - 6.0) / LINE) as usize;
    let text = field.text();
    let cursor_line = text[..field.cursor()].matches('\n').count();
    let first = if focused {
        (cursor_line + 1).saturating_sub(shown)
    } else {
        0
    };
    let selected = field.selection();
    let mut start = 0;
    for (n, line) in text.split('\n').enumerate() {
        let end = start + line.len();
        if n >= first && n < first + shown {
            let y = r.y + 3.0 + LINE * (n - first) as f32;
            let x = r.x + 8.0;
            let to = |p: &Paint<'_>, at: usize| {
                let at = at.clamp(start, end) - start;
                x + p.width(&line[..at], crate::paint::TEXT, false)
            };
            if focused && selected.start < selected.end && selected.start <= end {
                let (from, till) = (to(p, selected.start), to(p, selected.end));
                let more = if selected.end > end { 5.0 } else { 0.0 };
                if till + more > from && selected.end > start {
                    let mark = UiRect::new(from, y, till + more - from, LINE);
                    p.fill(mark, 1.0, pal.selection_bg);
                }
            }
            let ink = if enabled { pal.text } else { pal.text_muted };
            p.write((x, y + 13.5), crate::paint::TEXT, false, ink, line);
            if focused && p.caret && n == cursor_line {
                let bar = UiRect::new(to(p, field.cursor()), y, 1.5, LINE);
                p.fill(bar, 0.0, pal.text);
            }
            if enabled {
                let last = text.matches('\n').count() == n;
                let h = if last { r.y + r.h - y } else { LINE };
                let id = FieldId::Line(key, n);
                let action = crate::widgets::WidgetAction::ClickField { id, text_x: x };
                p.hit(UiRect::new(r.x, y, r.w, h), action, "");
            }
        }
        start = end + 1;
    }
    p.cmds.push(UiDrawCmd::PopClip);
}

pub(crate) const LINE: f32 = 18.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> Grid {
        let columns = vec!["A".to_string(), "B".to_string()];
        let mut grid = Grid::editable(columns, vec![vec!["1".into(), "2".into()]], 4);
        grid.wide = 600.0;
        grid
    }

    #[test]
    fn keys_fill_a_table() {
        let mut g = grid();
        let none = Modifiers::default();
        assert_eq!(g.press(UiKey::Char('x'), none), Pressed::Typed);
        assert_eq!(g.press(UiKey::Tab, none), Pressed::Moved);
        assert_eq!(g.press(UiKey::Tab, none), Pressed::Typed);
        assert_eq!(g.at, (1, 0));
        g.press(UiKey::Char('y'), none);
        assert_eq!(g.rows, [["x", "2"], ["y", ""]]);
        g.press(UiKey::Up, none);
        g.press(UiKey::Left, none);
        assert_eq!(g.at, (0, 0));
        assert!(g.paste("a\tb\tc\r\nd\te\n"));
        assert_eq!(g.rows, [["a", "b"], ["d", "e"]]);
        assert!(!g.paste("plain"));
        g.remove_row();
        g.remove_row();
        assert_eq!(g.rows, [["", ""]]);
        assert_eq!(g.press(UiKey::Tab, none), Pressed::Moved);
        assert_eq!(g.press(UiKey::Tab, none), Pressed::Leaves);
    }
}
