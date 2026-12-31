//! The dialog that changes a spreadsheet in the document.

use kata_model::graphic::EmbeddedObject;
use kata_model::workbook::Book;
use kata_model::{ColorValue, Graphic, Moment};
use kata_primitives::Color;

use super::FormKind;
use crate::controller::{AppController, DragMode, Modifiers, UiKey};
use crate::form::{Form, FormAction, Key, Unit};
use crate::grid::Grid;
use crate::sheet_grid::{CELLS, EDGES, FORMATS, SIDES, can_change};
use crate::widgets::{WidgetAction, build_word_ui_frame};

const ROWS: usize = 13;
/// The line above the cells with the formula of the chosen one
const FORMULA: Key = "formula";

pub(super) fn is_sheet(kind: FormKind) -> bool {
    matches!(kind, FormKind::InsertSheet | FormKind::SheetObject)
}

fn time_here() -> Option<Moment> {
    let now = chrono::Local::now().format("%Y-%m-%dT%H:%M:%SZ");
    Moment::read(&now.to_string())
}

/// Shows what the chosen cell is and looks like. The field that is being changed stays as it is.
fn sync(form: &mut Form, but: Option<Key>) {
    let Some(grid) = form.grid_of(CELLS) else {
        return;
    };
    let look = grid.look();
    let text = grid.field.text().to_string();
    let name = grid.area().name();
    let (names, sheet) = (grid.sheet_names(), grid.sheet_at());
    let (width, size) = (grid.column_width(), grid.font_size());
    let wrong = grid.draft.as_ref().and_then(|d| d.wrong.clone());
    if let Some(part) = form.part_mut(FORMULA) {
        part.label = format!("Cell {name}:");
    }
    if but != Some(FORMULA) && form.text_of(FORMULA) != text {
        form.set_text(FORMULA, text);
    }
    for (key, on) in [
        ("bold", look.bold),
        ("italic", look.italic),
        ("underline", look.underline),
        ("wrap", look.wrap),
    ] {
        form.set_check(key, on);
    }
    let format = FORMATS.iter().position(|f| f.1 == look.format);
    let formats = FORMATS.iter().map(|f| f.0.to_string()).collect();
    form.set_options("format", formats, format);
    let side = SIDES.iter().position(|s| s.1 == look.side);
    let sides = SIDES.iter().map(|s| s.0.to_string()).collect();
    form.set_options("side", sides, side);
    let edges = EDGES.iter().map(|s| s.0.to_string()).collect();
    form.set_options("edges", edges, None);
    form.set_color("color", look.color.map(ColorValue::Rgb));
    form.set_color("fill", look.fill.map(ColorValue::Rgb));
    form.set_options("sheet", names, Some(sheet));
    if but != Some("width") {
        form.set_number("width", width);
    }
    if but != Some("size") {
        form.set_number("size", size);
    }
    form.error = wrong;
}

impl AppController {
    /// A new spreadsheet, or the selected one.
    pub(super) fn sheet_form(&mut self, new: bool) -> Option<Form> {
        let object = self.selected_embedded().filter(|_| !new).cloned();
        if !new && object.as_ref().is_none_or(|o| !o.is_sheet()) {
            self.say("Select a spreadsheet first");
            return None;
        }
        let book = match &object {
            None => Ok(Book::new()),
            Some(object) => Self::book_of(object),
        };
        let book = match book {
            Ok(book) => book,
            Err(why) => {
                self.say(why);
                return None;
            }
        };
        let kind = if new {
            FormKind::InsertSheet
        } else {
            FormKind::SheetObject
        };
        let mut f = Form::new(kind, "Excel Spreadsheet", 860.0);
        f.check("bold", "Bold", 2, Some(false));
        f.check("italic", "Italic", 2, Some(false));
        f.check("underline", "Underline", 2, Some(false));
        f.check("wrap", "Wrap Text", 2, Some(false));
        f.button("merge", "Merge Cells", 2);
        f.button("sum", "AutoSum", 2);
        f.pick("format", "Number format:", 3, FORMATS.map(|f| f.0), Some(0));
        f.button("more", "More Decimals", 2);
        f.button("less", "Fewer Decimals", 2);
        f.pick("side", "Alignment:", 2, SIDES.map(|s| s.0), Some(0));
        f.pick("edges", "Borders:", 3, EDGES.map(|s| s.0), None);
        f.color("color", "Font color:", 3, "Automatic", None);
        f.color("fill", "Fill color:", 3, "No Fill", None);
        let count = Unit::Count;
        f.number("size", "Font size:", 2, count, Some(11.0), 1.0, (4.0, 72.0));
        f.number(
            "width",
            "Column width:",
            2,
            count,
            Some(8.43),
            1.0,
            (1.0, 150.0),
        );
        f.button("fit", "AutoFit Width", 2);
        f.text(FORMULA, "Cell A1:", 12, "");
        f.grid(
            CELLS,
            "",
            12,
            Grid::of_book(book, object, time_here(), ROWS),
        );
        f.pick("sheet", "Sheet:", 2, [""], Some(0));
        f.button("add_sheet", "New Sheet", 2);
        f.button("add_row", "Insert Rows", 2);
        f.button("remove_row", "Delete Rows", 2);
        f.button("add_column", "Insert Columns", 2);
        f.button("remove_column", "Delete Columns", 2);
        sync(&mut f, None);
        f.focus = Some(CELLS);
        Some(f)
    }

    /// The workbook in an object, if the dialog can change it.
    pub(crate) fn book_of(object: &EmbeddedObject) -> Result<Book, String> {
        let book = kata_io::read_book(object.data.bytes()).map_err(|e| e.to_string())?;
        can_change(&book)?;
        Ok(book)
    }

    pub(super) fn press_in_sheet(f: &mut Form, key: Key) {
        if let Some(grid) = f.grid_mut(CELLS) {
            match key {
                "merge" => grid.merge(),
                "sum" => grid.sum_up(),
                "more" => grid.change_places(true),
                "less" => grid.change_places(false),
                "fit" => grid.fit_width(),
                "add_sheet" => grid.open_sheet(None),
                "add_row" => grid.shift(true, true),
                "remove_row" => grid.shift(true, false),
                "add_column" => grid.shift(false, true),
                _ => grid.shift(false, false),
            }
        }
        f.focus = Some(CELLS);
        sync(f, None);
    }

    pub(super) fn sheet_form_changed(&self, f: &mut Form, key: Key) {
        let text = f.text_of(key).to_string();
        let (chosen, on) = (f.chosen(key), f.is_on(key));
        let color = f.color_of(key);
        let color = color.map(|c| c.resolve(&self.doc.theme, Color::BLACK));
        let number = f.number_of(key);
        let Some(grid) = f.grid_mut(CELLS) else {
            return;
        };
        match key {
            FORMULA => {
                let (row, col) = grid.at;
                grid.field = crate::text_field::TextField::new(text.clone());
                grid.rows[row][col] = text;
            }
            "bold" => grid.style(|l| l.bold = on),
            "italic" => grid.style(|l| l.italic = on),
            "underline" => grid.style(|l| l.underline = on),
            "wrap" => grid.style(|l| l.wrap = on),
            "color" => grid.style(|l| l.color = color),
            "fill" => grid.style(|l| l.fill = color),
            "format" => {
                if let Some((_, code)) = chosen.and_then(|n| FORMATS.get(n)) {
                    grid.style(|l| l.format = (*code).into());
                }
            }
            "side" => {
                if let Some((_, side)) = chosen.and_then(|n| SIDES.get(n)) {
                    grid.style(|l| l.side = *side);
                }
            }
            "edges" => {
                if let Some((_, edges)) = chosen.and_then(|n| EDGES.get(n)) {
                    grid.draw_edges(*edges);
                }
            }
            "sheet" => grid.open_sheet(chosen),
            "size" => {
                if let Some(size) = number.filter(|n| (4.0..=72.0).contains(n)) {
                    grid.set_font_size(size);
                }
            }
            "width" => {
                if let Some(width) = number.filter(|n| (1.0..=150.0).contains(n)) {
                    grid.set_column_width(width);
                }
            }
            _ => {}
        }
        sync(f, Some(key));
    }

    /// After the chosen cell of a sheet became another one.
    pub(crate) fn sheet_cell_changed(&mut self) {
        if let Some(form) = self.form.as_mut().filter(|f| is_sheet(f.kind)) {
            if let Some(grid) = form.grid_mut(CELLS).filter(|g| !g.is_typing()) {
                grid.settle();
            }
            sync(form, None);
        }
    }

    /// A click on a cell, the number of a row or the letter of a column. Says whether it was in a
    /// sheet.
    pub(crate) fn click_in_sheet(&mut self, action: &FormAction) -> bool {
        let (extend, twice) = (self.held_modifiers.shift, self.clicks == 2);
        let Some(form) = self.form.as_mut().filter(|f| is_sheet(f.kind)) else {
            return false;
        };
        let Some(grid) = form.grid_mut(CELLS) else {
            return false;
        };
        let pointed = match action {
            FormAction::Cell(_, row, col) if grid.point_at(*row, *col) => true,
            FormAction::Cell(..) | FormAction::Row(..) | FormAction::Head(..) => {
                grid.settle();
                false
            }
            _ => return false,
        };
        let mut drags = false;
        if !pointed {
            match action {
                FormAction::Cell(_, row, col) if extend => grid.extend_to(*row, *col),
                FormAction::Cell(_, row, col) => {
                    grid.go_to(*row, *col);
                    drags = !twice;
                    if twice {
                        grid.field.place_cursor(grid.field.text().len(), false);
                    }
                }
                FormAction::Row(_, row) => grid.choose_lines(true, *row, extend),
                FormAction::Head(_, column) => grid.choose_lines(false, *column, extend),
                _ => {}
            }
        }
        (form.focus, form.open) = (Some(CELLS), None);
        sync(form, None);
        if drags {
            self.drag_mode = DragMode::Cells;
        }
        true
    }

    /// Chooses the cells between the one where the mouse went down and the one below it now.
    pub(crate) fn drag_in_sheet(&mut self, x: f32, y: f32) {
        let frame = build_word_ui_frame(self);
        let mut over = frame.hits.iter().rev().filter(|h| h.rect.contains(x, y));
        let cell = over.find_map(|hit| match &hit.action {
            WidgetAction::Form(action) => match **action {
                FormAction::Cell(CELLS, row, col) => Some((row, col)),
                _ => None,
            },
            _ => None,
        });
        if let Some((row, col)) = cell
            && let Some(form) = &mut self.form
            && let Some(grid) = form.grid_mut(CELLS)
        {
            grid.extend_to(row, col);
            sync(form, None);
        }
    }

    /// Enter and Escape in the line with the formula go back to the cells.
    pub(crate) fn key_in_formula(&mut self, key: UiKey, mods: Modifiers) -> bool {
        let Some(form) = self.form.as_mut().filter(|f| is_sheet(f.kind)) else {
            return false;
        };
        let closes = matches!(key, UiKey::Enter | UiKey::Escape | UiKey::Tab);
        if form.focus != Some(FORMULA) || !closes || mods.primary() {
            return false;
        }
        form.focus = Some(CELLS);
        if let Some(grid) = form.grid_mut(CELLS) {
            grid.press_in_sheet(key, mods);
        }
        self.sheet_cell_changed();
        true
    }

    pub(super) fn apply_sheet_form(&mut self, f: &mut Form) -> Result<(), String> {
        let grid = f.grid_mut(CELLS).ok_or("The sheet is gone")?;
        // A formula that was just typed and cannot be read is no result.
        if grid.settle()
            && let Some(wrong) = grid.draft.as_ref().and_then(|d| d.wrong.clone())
        {
            return Err(wrong);
        }
        let draft = grid.draft.as_mut().ok_or("The sheet is gone")?;
        let sheet = draft.book.active;
        if draft.book.sheets[sheet].size() == (0, 0) {
            return Err("There is nothing in the sheet yet".into());
        }
        let Some(old) = draft.old.clone() else {
            draft.book.fit_columns(sheet);
            let new = kata_io::embed_book("Worksheet.xlsx", &draft.book);
            self.insert_embedded(new.ok_or("The sheet could not be written")?);
            return Ok(());
        };
        if !draft.is_changed() {
            return Ok(());
        }
        let new = kata_io::embed_book(&old.file_name, &draft.book);
        let new = EmbeddedObject {
            as_icon: old.as_icon,
            program: old.program.clone(),
            ..new.ok_or("The sheet could not be written")?
        };
        // The size only follows the sheet if that became larger or smaller.
        let (was, is) = (old.natural_size(), new.natural_size());
        let now = self.selected_object().and_then(|o| self.object_state(o));
        let size = (was != is && !new.as_icon).then(|| match now {
            Some(now) => (
                f64::from(now.width.0) / 20.0 * is.0 / was.0,
                f64::from(now.height.0) / 20.0 * is.1 / was.1,
            ),
            None => is,
        });
        self.change_old_graphic("Edit Spreadsheet", Graphic::Object(new), size);
        Ok(())
    }
}
