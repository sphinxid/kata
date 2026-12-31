//! A sheet of a workbook in a dialog: its cells show results and looks, and take formulas.

use kata_model::Moment;
use kata_model::graphic::EmbeddedObject;
use kata_model::graphic::chart::column_name;
use kata_model::workbook::{
    Area, Book, GENERAL, Look, Move, Shift, Side, Value, moved, with_places,
};
use kata_primitives::{Color, HalfPt};
use kata_render::UiDrawCmd;

use crate::controller::{Modifiers, UiKey};
use crate::form::Key;
use crate::grid::{Grid, Pressed};
use crate::paint::{Paint, TEXT};
use crate::widgets::UiRect;

/// The largest sheet that can be changed here
const MOST_ROWS: usize = 2000;
const MOST_COLUMNS: usize = 100;
const MOST_STEPS: usize = 40;

/// Names of number formats and their codes
pub(crate) const FORMATS: [(&str, &str); 11] = [
    ("General", GENERAL),
    ("Number", "#,##0.00"),
    ("Currency", "\"$\"#,##0.00"),
    (
        "Accounting",
        "_(\"$\"* #,##0.00_);_(\"$\"* \\(#,##0.00\\);_(\"$\"* \"-\"??_);_(@_)",
    ),
    ("Short Date", "m/d/yyyy"),
    ("Long Date", "dddd, mmmm d, yyyy"),
    ("Time", "h:mm:ss AM/PM"),
    ("Percentage", "0.00%"),
    ("Fraction", "# ?/?"),
    ("Scientific", "0.00E+00"),
    ("Text", "@"),
];

pub(crate) const SIDES: [(&str, Side); 4] = [
    ("Automatic", Side::Usual),
    ("Left", Side::Left),
    ("Center", Side::Center),
    ("Right", Side::Right),
];

/// Which lines around cells are drawn
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Edges {
    None,
    Bottom,
    Top,
    Left,
    Right,
    All,
    Outside,
}

pub(crate) const EDGES: [(&str, Edges); 7] = [
    ("No Border", Edges::None),
    ("Bottom Border", Edges::Bottom),
    ("Top Border", Edges::Top),
    ("Left Border", Edges::Left),
    ("Right Border", Edges::Right),
    ("All Borders", Edges::All),
    ("Outside Borders", Edges::Outside),
];

/// Cells that were copied, to be put in again with their formulas and looks.
#[derive(Clone, Debug)]
struct Copied {
    from: Area,
    cells: Vec<Vec<(String, Look)>>,
    /// What went to the clipboard
    text: String,
    /// Formulas of cells that were cut stay as they are.
    cut: bool,
}

/// The workbook behind a table.
#[derive(Clone, Debug, Default)]
pub struct Draft {
    pub book: Book,
    /// The object that is changed
    pub old: Option<EmbeddedObject>,
    /// What the cells of the table said when the book last heard of them
    known: Vec<Vec<String>>,
    undo: Vec<Book>,
    redo: Vec<Book>,
    copied: Option<Copied>,
    now: Option<Moment>,
    pub(crate) wrong: Option<String>,
}

/// Whether a workbook can be changed in the dialog. If not: why.
pub(crate) fn can_change(book: &Book) -> Result<(), String> {
    let sheet = &book.sheets[book.active];
    let (rows, columns) = sheet.size();
    if sheet.locked {
        Err("This sheet is protected".into())
    } else if rows > MOST_ROWS || columns > MOST_COLUMNS {
        Err("This sheet is too large for the dialog".into())
    } else {
        Ok(())
    }
}

/// The part of a used column above a cell, or the row before it, that holds numbers.
fn numbers_near(book: &Book, row: usize, column: usize) -> Option<Area> {
    let sheet = &book.sheets[book.active];
    let is_number = |r: usize, c: usize| {
        let cell = sheet.cells.get(&(r, c));
        cell.is_some_and(|c| matches!(c.value, Value::Number(_)))
    };
    let above = (0..row).rev().take_while(|r| is_number(*r, column)).last();
    let before = || (0..column).rev().take_while(|c| is_number(row, *c)).last();
    if let Some(first) = above {
        return Some(Area {
            rows: [first, row - 1],
            cols: [column, column],
        });
    }
    before().map(|first| Area {
        rows: [row, row],
        cols: [first, column - 1],
    })
}

impl Draft {
    /// Whether anything is other than when the dialog opened.
    pub(crate) fn is_changed(&self) -> bool {
        !self.undo.is_empty()
    }
}

impl Grid {
    /// The chosen sheet of a workbook, to be changed.
    pub(crate) fn of_book(
        book: Book,
        old: Option<EmbeddedObject>,
        now: Option<Moment>,
        shown: usize,
    ) -> Self {
        let mut grid = Self::sheet(Vec::new(), shown);
        grid.draft = Some(Box::new(Draft {
            book,
            old,
            now,
            ..Draft::default()
        }));
        grid.load();
        grid.go_to(0, 0);
        grid
    }

    /// Fills the table from the book.
    fn load(&mut self) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        let book = &draft.book;
        let sheet = &book.sheets[book.active];
        let (rows, columns) = sheet.size();
        let rows = (rows + 1).max(self.shown).max(self.at.0 + 1);
        let columns = (columns + 1).max(14).max(self.at.1 + 1);
        self.columns = (0..columns).map(column_name).collect();
        self.widths = (0..columns)
            .map(|c| (sheet.width(c) * 4.0 / 3.0).clamp(24.0, 400.0) as f32)
            .collect();
        self.rows = (0..rows)
            .map(|r| {
                (0..columns)
                    .map(|c| book.input(book.active, r, c))
                    .collect()
            })
            .collect();
        draft.known.clone_from(&self.rows);
        self.go_back();
    }

    /// Shows the chosen cells again after the table changed.
    fn go_back(&mut self) {
        let (at, mark) = (self.at, self.mark);
        self.go_to(at.0, at.1);
        self.mark = (
            mark.0.min(self.rows.len() - 1),
            mark.1.min(self.columns.len() - 1),
        );
    }

    /// The chosen cells
    pub fn area(&self) -> Area {
        Area::cell(self.at.0, self.at.1).with(self.mark.0, self.mark.1)
    }

    /// The chosen cells that are not beyond the end of the sheet.
    fn used_area(&self) -> Area {
        let mut area = self.area();
        if let Some(draft) = &self.draft {
            let (rows, columns) = draft.book.sheets[draft.book.active].size();
            if area.rows == [0, self.rows.len() - 1] {
                area.rows[1] = rows.max(1) - 1;
            }
            if area.cols == [0, self.columns.len() - 1] {
                area.cols[1] = columns.max(1) - 1;
            }
        }
        area
    }

    /// Whether the text of the chosen cell is being changed.
    pub(crate) fn is_typing(&self) -> bool {
        self.field.selection() != (0..self.field.text().len())
    }

    /// Chooses all cells from the current one to this one.
    pub(crate) fn extend_to(&mut self, row: usize, col: usize) {
        self.mark = (
            row.min(self.rows.len().saturating_sub(1)),
            col.min(self.columns.len().saturating_sub(1)),
        );
        self.show_cell(self.mark.0, self.mark.1);
    }

    /// Gives the book what was typed, and works everything out. Says whether that changed anything.
    pub(crate) fn settle(&mut self) -> bool {
        let Some(draft) = &mut self.draft else {
            return false;
        };
        let mut typed = Vec::new();
        for (r, row) in self.rows.iter().enumerate() {
            let known = draft.known.get(r);
            for (c, text) in row.iter().enumerate() {
                let before = known.and_then(|k| k.get(c)).map_or("", String::as_str);
                if text != before {
                    typed.push((r, c));
                }
            }
        }
        if typed.is_empty() {
            return false;
        }
        draft.wrong = None;
        let before = draft.book.clone();
        let sheet = draft.book.active;
        for (row, column) in &typed {
            let text = &self.rows[*row][*column];
            let place = Area::cell(*row, *column).name();
            let own = &draft.book.sheets[sheet];
            let frozen = own.cells.get(&(*row, *column)).is_some_and(|c| c.frozen);
            if frozen || own.fixed.iter().any(|a| a.holds(*row, *column)) {
                let part = if frozen {
                    "part of a larger formula"
                } else {
                    "part of a table"
                };
                draft.wrong = Some(format!("{place} is {part} and cannot be changed here"));
                continue;
            }
            draft.book.enter(sheet, *row, *column, text);
            draft.book.fit(sheet, [*column, *column], true, false);
            if let Some(formula) = text.strip_prefix('=')
                && let Err(why) = draft.book.knows(formula, sheet)
            {
                draft.wrong = Some(format!("{place}: {}", lower(&why)));
            }
        }
        self.finish(before);
        true
    }

    /// Works everything out after a change, and keeps how it was before.
    fn finish(&mut self, before: Book) {
        if let Some(draft) = &mut self.draft {
            if draft.book.calculate(draft.now) && draft.wrong.is_none() {
                draft.wrong = Some("A formula uses its own result".into());
            }
            draft.undo.push(before);
            if draft.undo.len() > MOST_STEPS {
                draft.undo.remove(0);
            }
            draft.redo.clear();
        }
        self.load();
    }

    /// Changes the book in one step.
    fn change(&mut self, what: impl FnOnce(&mut Book, usize, Area) -> Result<(), String>) {
        self.settle();
        let area = self.used_area();
        let Some(draft) = &mut self.draft else {
            return;
        };
        draft.wrong = None;
        let before = draft.book.clone();
        let sheet = draft.book.active;
        match what(&mut draft.book, sheet, area) {
            Ok(()) if draft.book == before => {}
            Ok(()) => self.finish(before),
            Err(why) => {
                draft.book = before;
                draft.wrong = Some(why);
            }
        }
    }

    pub(crate) fn style(&mut self, how: impl Fn(&mut Look)) {
        self.change(|book, sheet, area| {
            book.style(sheet, area, how);
            Ok(())
        });
    }

    /// How the chosen cell looks
    pub(crate) fn look(&self) -> Look {
        let look = |d: &Draft| d.book.look(d.book.active, self.at.0, self.at.1).clone();
        self.draft.as_deref().map(look).unwrap_or_default()
    }

    pub(crate) fn draw_edges(&mut self, edges: Edges) {
        self.change(|book, sheet, area| {
            let [top, bottom] = area.rows;
            let [left, right] = area.cols;
            for row in top..=bottom {
                for column in left..=right {
                    let outer = [column == left, row == top, column == right, row == bottom];
                    let on = match edges {
                        Edges::None => None,
                        Edges::All => Some([true; 4]),
                        Edges::Outside => Some(outer),
                        Edges::Left => Some([outer[0], false, false, false]),
                        Edges::Top => Some([false, outer[1], false, false]),
                        Edges::Right => Some([false, false, outer[2], false]),
                        Edges::Bottom => Some([false, false, false, outer[3]]),
                    };
                    book.style(sheet, Area::cell(row, column), |look| match on {
                        None => look.edges = [None; 4],
                        Some(on) => {
                            for (edge, on) in look.edges.iter_mut().zip(on) {
                                if on {
                                    *edge = Some(Color::BLACK);
                                }
                            }
                        }
                    });
                }
            }
            // The line between two cells may belong to either of them.
            if edges == Edges::None {
                let mut around = vec![];
                around.extend((left..=right).flat_map(|c| {
                    let above = top.checked_sub(1).map(|r| (r, c, 3));
                    above.into_iter().chain([(bottom + 1, c, 1)])
                }));
                around.extend((top..=bottom).flat_map(|r| {
                    let before = left.checked_sub(1).map(|c| (r, c, 2));
                    before.into_iter().chain([(r, right + 1, 0)])
                }));
                for (row, column, edge) in around {
                    if book.sheets[sheet].cells.contains_key(&(row, column)) {
                        book.style(sheet, Area::cell(row, column), |l| l.edges[edge] = None);
                    }
                }
            }
            Ok(())
        });
    }

    /// Shows one decimal place more or less.
    pub(crate) fn change_places(&mut self, more: bool) {
        self.change(|book, sheet, area| {
            for row in area.rows[0]..=area.rows[1] {
                for column in area.cols[0]..=area.cols[1] {
                    let shown = book.shown(sheet, row, column).text;
                    book.style(sheet, Area::cell(row, column), |look| {
                        look.format = with_places(&look.format, more, &shown);
                    });
                }
            }
            Ok(())
        });
    }

    /// Makes one cell of several, or takes them apart again.
    pub(crate) fn merge(&mut self) {
        self.change(|book, sheet, area| {
            let own = &mut book.sheets[sheet];
            let apart = |a: &Area, b: &Area| {
                a.rows[1] < b.rows[0]
                    || b.rows[1] < a.rows[0]
                    || a.cols[1] < b.cols[0]
                    || b.cols[1] < a.cols[0]
            };
            let count = own.merged.len();
            own.merged.retain(|m| apart(m, &area));
            if own.merged.len() < count {
                return Ok(());
            }
            if area.is_cell() {
                return Err("Choose several cells to make one of them".into());
            }
            if own.fixed.iter().any(|f| !apart(f, &area)) {
                return Err("Cells of a table cannot be merged".into());
            }
            own.merged.push(area);
            for row in area.rows[0]..=area.rows[1] {
                for column in area.cols[0]..=area.cols[1] {
                    if (row, column) != (area.rows[0], area.cols[0]) {
                        book.enter(sheet, row, column, "");
                    }
                }
            }
            Ok(())
        });
    }

    /// Adds or removes as many rows or columns as are chosen.
    pub(crate) fn shift(&mut self, rows: bool, add: bool) {
        self.change(|book, sheet, area| {
            let [from, to] = if rows { area.rows } else { area.cols };
            let by = (to - from + 1) as i64;
            let by = if add { by } else { -by };
            book.shift(sheet, Shift { rows, at: from, by })
        });
        if !add {
            self.mark = self.at;
        }
    }

    /// Puts the sum of the numbers above or before into the chosen cell, or sums below chosen ones.
    pub(crate) fn sum_up(&mut self) {
        self.settle();
        if self.area().is_cell() {
            let (row, col) = self.at;
            let near = self.draft.as_ref();
            let near = near.and_then(|d| numbers_near(&d.book, row, col));
            let text = format!("=SUM({})", near.map(Area::name).unwrap_or_default());
            let cursor = text.len() - 1;
            self.rows[row][col].clone_from(&text);
            self.field = crate::text_field::TextField::new(text);
            if near.is_none() {
                self.field.place_cursor(cursor, false);
                return;
            }
            self.settle();
            return;
        }
        self.change(|book, sheet, area| {
            for column in area.cols[0]..=area.cols[1] {
                let last = book.input(sheet, area.rows[1], column).is_empty()
                    && area.rows[0] < area.rows[1];
                let end = area.rows[1] - usize::from(last);
                let part = Area {
                    rows: [area.rows[0], end],
                    cols: [column, column],
                };
                if !book.input(sheet, end + 1, column).is_empty() {
                    return Err("There is no empty cell below for the sum".into());
                }
                let sum = format!("=SUM({})", part.name());
                book.enter(sheet, end + 1, column, &sum);
            }
            Ok(())
        });
    }

    /// Copies the first row of the chosen cells to the others; a single row gets the one above it.
    pub(crate) fn fill_down(&mut self) {
        self.change(|book, sheet, area| {
            let from = if area.rows[0] == area.rows[1] {
                area.rows[0].checked_sub(1)
            } else {
                Some(area.rows[0])
            };
            let from = from.ok_or("There is nothing above to copy")?;
            for column in area.cols[0]..=area.cols[1] {
                let text = book.input(sheet, from, column);
                let look = book.look(sheet, from, column).clone();
                for row in from + 1..=area.rows[1] {
                    put(
                        book,
                        sheet,
                        (row, column),
                        (from, column),
                        &text,
                        &look,
                        true,
                    );
                }
            }
            Ok(())
        });
    }

    pub(crate) fn clear(&mut self) {
        self.change(|book, sheet, area| {
            for row in area.rows[0]..=area.rows[1] {
                for column in area.cols[0]..=area.cols[1] {
                    book.enter(sheet, row, column, "");
                }
            }
            Ok(())
        });
    }

    /// Width of the chosen column in letters, as spreadsheet programs count them.
    pub(crate) fn column_width(&self) -> f64 {
        let sheet = self.draft.as_ref().map(|d| &d.book.sheets[d.book.active]);
        let points = sheet.map_or(48.0, |s| s.width(self.at.1));
        (((points / 0.75 - 5.0) / 7.0 * 100.0).round() / 100.0).max(0.0)
    }

    pub(crate) fn set_column_width(&mut self, letters: f64) {
        self.change(|book, sheet, area| {
            for column in area.cols[0]..=area.cols[1] {
                book.sheets[sheet].set_width(column, (letters * 7.0 + 5.0) * 0.75);
            }
            Ok(())
        });
    }

    /// Makes the chosen columns as wide as what is in them.
    pub(crate) fn fit_width(&mut self) {
        self.change(|book, sheet, area| {
            book.fit(sheet, area.cols, false, true);
            Ok(())
        });
    }

    /// Chooses a whole row or column, or all from the one chosen before.
    pub(crate) fn choose_lines(&mut self, rows: bool, at: usize, extend: bool) {
        let start = self.start;
        let last = (self.rows.len() - 1, self.columns.len() - 1);
        let (from, to) = match (rows, extend) {
            (true, false) => ((at, 0), (at, last.1)),
            (true, true) => ((self.at.0, 0), (at, last.1)),
            (false, false) => ((0, at), (last.0, at)),
            (false, true) => ((0, self.at.1), (last.0, at)),
        };
        self.go_to(from.0, from.1);
        (self.mark, self.start) = (to, start);
    }

    pub(crate) fn sheet_names(&self) -> Vec<String> {
        let sheets = self.draft.iter().flat_map(|d| &d.book.sheets);
        sheets
            .filter(|s| !s.hidden)
            .map(|s| s.name.clone())
            .collect()
    }

    /// Which of the sheets that show is the current one.
    pub(crate) fn sheet_at(&self) -> usize {
        self.draft.as_ref().map_or(0, |d| {
            let before = d.book.sheets[..d.book.active].iter();
            before.filter(|s| !s.hidden).count()
        })
    }

    /// Goes to another sheet, or to a new one.
    pub(crate) fn open_sheet(&mut self, at: Option<usize>) {
        self.settle();
        let Some(draft) = &mut self.draft else {
            return;
        };
        draft.wrong = None;
        let before = draft.book.clone();
        let sheets = draft.book.sheets.iter().enumerate();
        let mut shown = sheets.filter(|(_, s)| !s.hidden).map(|(n, _)| n);
        let to = match at {
            Some(at) => shown.nth(at),
            None => Some(draft.book.add_sheet()),
        };
        let Some(to) = to.filter(|to| *to != before.active) else {
            return;
        };
        draft.book.active = to;
        // The part that shows belongs to the sheet before.
        draft.book.shown = None;
        if let Err(why) = can_change(&draft.book) {
            draft.book = before;
            draft.wrong = Some(why);
            return;
        }
        (self.at, self.mark, self.start) = ((0, 0), (0, 0), (0, 0));
        self.finish(before);
    }

    pub(crate) fn step_back(&mut self, forward: bool) {
        self.settle();
        let Some(draft) = &mut self.draft else {
            return;
        };
        draft.wrong = None;
        let (from, to) = if forward {
            (&mut draft.redo, &mut draft.undo)
        } else {
            (&mut draft.undo, &mut draft.redo)
        };
        if let Some(book) = from.pop() {
            to.push(std::mem::replace(&mut draft.book, book));
            self.load();
        }
    }

    // ---------------------------------------------------------------------------- copy and paste

    /// The chosen cells as text for the clipboard. `None`: a part of the text in a cell is meant.
    pub(crate) fn copy_cells(&mut self, cut: bool) -> Option<String> {
        if self.draft.is_none() || self.is_typing() {
            return None;
        }
        self.settle();
        let area = self.used_area();
        let draft = self.draft.as_mut()?;
        let (book, sheet) = (&draft.book, draft.book.active);
        let columns = area.cols[0]..=area.cols[1];
        let mut cells = Vec::new();
        let mut lines = Vec::new();
        for row in area.rows[0]..=area.rows[1] {
            let own = |c| (book.input(sheet, row, c), book.look(sheet, row, c).clone());
            cells.push(columns.clone().map(own).collect());
            let shown = |c| book.shown(sheet, row, c).text.replace(['\t', '\n'], " ");
            let line: Vec<String> = columns.clone().map(shown).collect();
            lines.push(line.join("\t"));
        }
        let text = lines.join("\n");
        draft.copied = Some(Copied {
            from: area,
            cells,
            text: text.clone(),
            cut,
        });
        if cut {
            self.clear();
        }
        Some(text)
    }

    /// Puts cells in from the first chosen one on. Says whether there were any.
    pub(crate) fn paste_cells(&mut self, text: &str) -> bool {
        if self.draft.is_none() || self.is_typing() {
            return false;
        }
        self.settle();
        let clean = |t: &str| t.replace('\r', "").trim_end_matches('\n').to_string();
        let text = clean(text);
        let own = self.draft.as_ref().and_then(|d| d.copied.clone());
        let own = own.filter(|c| clean(&c.text) == text);
        if own.is_none() && text.is_empty() {
            return false;
        }
        self.change(|book, sheet, area| {
            let (row, col) = (area.rows[0], area.cols[0]);
            if let Some(own) = own {
                // One cell or row fills all chosen ones.
                let high = own.cells.len();
                let wide = own.cells.first().map_or(1, Vec::len).max(1);
                let times = |span: [usize; 2], size: usize| {
                    let room = span[1] - span[0] + 1;
                    if room.is_multiple_of(size) {
                        room
                    } else {
                        size
                    }
                };
                for r in 0..times(area.rows, high) {
                    for c in 0..times(area.cols, wide) {
                        let (text, look) = &own.cells[r % high][c % wide];
                        let from = (own.from.rows[0] + r % high, own.from.cols[0] + c % wide);
                        put(book, sheet, (row + r, col + c), from, text, look, !own.cut);
                    }
                }
                return Ok(());
            }
            let lines: Vec<Vec<&str>> = text.split('\n').map(|l| l.split('\t').collect()).collect();
            let wide = lines.iter().map(Vec::len).max().unwrap_or(0);
            if row + lines.len() > MOST_ROWS || col + wide > MOST_COLUMNS {
                return Err("These are more cells than fit into the sheet".into());
            }
            for (r, line) in lines.into_iter().enumerate() {
                for (c, value) in line.into_iter().enumerate() {
                    book.enter(sheet, row + r, col + c, value.trim());
                }
            }
            Ok(())
        });
        true
    }

    // -------------------------------------------------------------------------------------- keys

    /// Handles the keys that a sheet has besides those of other tables.
    pub(crate) fn press_in_sheet(&mut self, key: UiKey, mods: Modifiers) -> Option<Pressed> {
        self.draft.as_ref()?;
        let typing = self.is_typing();
        let several = !self.area().is_cell();
        let arrow = match key {
            UiKey::Up => Some((-1, 0)),
            UiKey::Down => Some((1, 0)),
            UiKey::Left => Some((0, -1)),
            UiKey::Right => Some((0, 1)),
            _ => None,
        };
        match key {
            _ if arrow.is_some() && mods.shift && !typing => {
                let (down, right) = arrow.unwrap_or_default();
                let (row, col) = self.mark;
                if row + 1 == self.rows.len() && down > 0 {
                    self.grow();
                }
                self.extend_to(
                    row.saturating_add_signed(down),
                    col.saturating_add_signed(right),
                );
            }
            // To the end of a block of cells
            _ if arrow.is_some() && mods.primary() && !typing => {
                let (down, right) = arrow.unwrap_or_default();
                let to = self.end_of_block(down, right);
                self.go_to(to.0, to.1);
            }
            UiKey::Down if self.at.0 + 1 == self.rows.len() => {
                self.grow();
                self.go_to(self.at.0 + 1, self.at.1);
            }
            UiKey::Enter if mods.shift => self.go_to(self.at.0.saturating_sub(1), self.at.1),
            UiKey::Enter if !mods.primary() => {
                if self.at.0 + 1 == self.rows.len() {
                    self.grow();
                }
                self.go_to(self.at.0 + 1, self.at.1);
            }
            UiKey::Escape if typing => {
                let (row, col) = self.at;
                if let Some(draft) = &self.draft {
                    let known = draft.known.get(row).and_then(|r| r.get(col));
                    self.rows[row][col] = known.cloned().unwrap_or_default();
                }
                self.go_to(row, col);
                return Some(Pressed::Typed);
            }
            UiKey::F(2) => self.field.place_cursor(self.field.text().len(), false),
            UiKey::Home if !typing => {
                let row = if mods.primary() { 0 } else { self.at.0 };
                self.go_to(row, 0);
            }
            UiKey::Delete | UiKey::Backspace if several && !typing => self.clear(),
            UiKey::Char(letter) if mods.primary() && !mods.alt => {
                match letter.to_ascii_lowercase() {
                    'z' => self.step_back(mods.shift),
                    'y' => self.step_back(true),
                    'd' => self.fill_down(),
                    'b' => {
                        let on = !self.look().bold;
                        self.style(|l| l.bold = on);
                    }
                    'i' => {
                        let on = !self.look().italic;
                        self.style(|l| l.italic = on);
                    }
                    'u' => {
                        let on = !self.look().underline;
                        self.style(|l| l.underline = on);
                    }
                    'a' if !typing => {
                        self.mark = (self.rows.len() - 1, self.columns.len() - 1);
                        (self.at, self.start) = ((0, 0), (0, 0));
                        self.go_back();
                    }
                    _ => return None,
                }
            }
            UiKey::Char('=') if mods.alt => self.sum_up(),
            _ => return None,
        }
        Some(Pressed::Moved)
    }

    fn grow(&mut self) {
        if self.rows.len() < MOST_ROWS {
            self.rows.push(vec![String::new(); self.columns.len()]);
        }
    }

    fn end_of_block(&self, down: isize, right: isize) -> (usize, usize) {
        let full = |(r, c): (usize, usize)| !self.cell(r, c).is_empty();
        let next = |(r, c): (usize, usize)| {
            let to = (r.checked_add_signed(down)?, c.checked_add_signed(right)?);
            (to.0 < self.rows.len() && to.1 < self.columns.len()).then_some(to)
        };
        let mut at = self.at;
        let inside = full(at) && next(at).is_some_and(full);
        while let Some(to) = next(at) {
            if inside && !full(to) {
                break;
            }
            at = to;
            if !inside && full(at) {
                break;
            }
        }
        at
    }

    /// Whether a click on another cell writes its name into the formula that is typed.
    pub(crate) fn point_at(&mut self, row: usize, col: usize) -> bool {
        let text = self.field.text();
        let before = text[..self.field.selection().start].trim_end();
        let waits = text.starts_with('=')
            && self.is_typing()
            && (row, col) != self.at
            && before.ends_with([
                '=', '(', ',', ';', '+', '-', '*', '/', '^', '&', '<', '>', ':',
            ]);
        if self.draft.is_some() && waits {
            self.field.insert(&Area::cell(row, col).name());
            self.typed();
            return true;
        }
        false
    }

    // ----------------------------------------------------------------------------------- drawing

    /// Draws a cell as it looks in the workbook.
    pub(crate) fn draw_cell(&self, p: &mut Paint<'_>, at: (usize, usize), r: UiRect) {
        let Some(draft) = &self.draft else {
            return;
        };
        let (book, sheet) = (&draft.book, draft.book.active);
        let merged = book.sheets[sheet].merged.iter();
        let mut merged = merged.filter(|m| m.holds(at.0, at.1));
        if merged.any(|m| (m.rows[0], m.cols[0]) != at) {
            return;
        }
        let look = book.look(sheet, at.0, at.1);
        let shown = book.shown(sheet, at.0, at.1);
        if let Some(fill) = look.fill {
            p.fill(
                UiRect::new(r.x + 1.0, r.y + 1.0, r.w - 1.0, r.h - 1.0),
                0.0,
                fill,
            );
        }
        let ink = shown.color.or(look.color).unwrap_or(match look.fill {
            Some(_) => Color::BLACK,
            None => p.pal.text,
        });
        let line = shown.text.lines().next().unwrap_or("");
        let cell = book.sheets[sheet].cells.get(&at);
        let value = cell.map_or(&Value::Empty, |c| &c.value);
        let number = !matches!(value, Value::Empty | Value::Text(_));
        let room = r.w - 8.0;
        let text = if number && p.width(line, TEXT, look.bold) > room {
            // A part of a number would be a wrong number.
            "#".repeat((room / p.width("#", TEXT, look.bold)).max(1.0) as usize)
        } else {
            p.fitted(line, room, TEXT, look.bold)
        };
        let wide = p.width(&text, TEXT, look.bold);
        let side = match (look.side, value) {
            (Side::Usual, Value::Number(_)) => Side::Right,
            (Side::Usual, Value::Bool(_) | Value::Error(_)) => Side::Center,
            (side, _) => side,
        };
        let x = match side {
            Side::Right => r.x + r.w - 4.0 - wide,
            Side::Center => r.x + (r.w - wide) * 0.5,
            _ => r.x + 4.0,
        };
        let baseline = r.y + r.h * 0.5 + TEXT * 0.36;
        if !text.is_empty() {
            let font = p
                .fonts
                .resolve_font("Liberation Sans", look.bold, look.italic);
            p.cmds.push(UiDrawCmd::Text {
                font_id: font,
                font_size_px: TEXT,
                x,
                baseline_y: baseline,
                color: ink,
                text,
            });
            if look.underline {
                p.line((x, baseline + 2.0), (x + wide, baseline + 2.0), 1.0, ink);
            }
            if look.strike {
                p.line((x, baseline - 4.0), (x + wide, baseline - 4.0), 1.0, ink);
            }
        }
    }

    /// Draws the lines around a cell, over those of the table.
    pub(crate) fn draw_cell_edges(&self, p: &mut Paint<'_>, at: (usize, usize), r: UiRect) {
        let Some(draft) = &self.draft else {
            return;
        };
        let [left, top, right, bottom] = draft.book.look(draft.book.active, at.0, at.1).edges;
        let (x, y, to_x, to_y) = (r.x, r.y, r.x + r.w, r.y + r.h);
        for (edge, from, to) in [
            (left, (x, y), (x, to_y)),
            (top, (x, y), (to_x, y)),
            (right, (to_x, y), (to_x, to_y)),
            (bottom, (x, to_y), (to_x, to_y)),
        ] {
            if let Some(color) = edge {
                // Black lines do not show in the dark.
                let color = if color == Color::BLACK {
                    p.pal.text
                } else {
                    color
                };
                p.line(from, to, 1.5, color);
            }
        }
    }

    /// What a cell says to those who cannot see it.
    pub(crate) fn spoken(&self, row: usize, col: usize) -> String {
        match &self.draft {
            Some(d) => d.book.shown(d.book.active, row, col).text,
            None => self.cell(row, col).to_string(),
        }
    }

    pub(crate) fn font_size(&self) -> f64 {
        f64::from(self.look().size.0) / 2.0
    }

    pub(crate) fn set_font_size(&mut self, points: f64) {
        let size = HalfPt((points * 2.0).round() as u16);
        self.style(|l| l.size = size);
    }
}

fn lower(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().map(|c| c.to_lowercase().to_string());
    format!("{}{}", first.unwrap_or_default(), chars.as_str())
}

/// Puts a copied cell into a sheet. Its formula may move with it.
fn put(
    book: &mut Book,
    sheet: usize,
    to: (usize, usize),
    from: (usize, usize),
    text: &str,
    look: &Look,
    moves: bool,
) {
    let away = |to: usize, from: usize| to as i64 - from as i64;
    let text = match text.strip_prefix('=') {
        Some(formula) if moves => {
            let by = Move::Copy(away(to.0, from.0), away(to.1, from.1));
            format!("={}", moved(formula, by))
        }
        _ => text.to_string(),
    };
    book.enter(sheet, to.0, to.1, &text);
    book.style(sheet, Area::cell(to.0, to.1), |own| *own = look.clone());
}

/// The name under which a table with a workbook is found in its dialog.
pub(crate) const CELLS: Key = "data";
