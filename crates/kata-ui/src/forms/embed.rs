//! The dialogs for embedded files and lines to sign on.

use kata_layout::graphic::graphic_commands;
use kata_model::Graphic;
use kata_model::graphic::{EmbeddedObject, SignatureLine};
use kata_primitives::{RectTwip, Twip};

use super::{FormData, FormKind};
use crate::controller::AppController;
use crate::form::{Form, Input, Key, Sample};
use crate::grid::Grid;

const ROWS: usize = 14;

/// The values of a sheet without the empty rows and columns at its end.
fn typed_cells(f: &Form) -> Vec<Vec<String>> {
    let Some(grid) = f.grid_of("data") else {
        return Vec::new();
    };
    let mut rows = grid.rows.clone();
    let empty = |row: &Vec<String>| row.iter().all(|c| c.trim().is_empty());
    while rows.last().is_some_and(empty) {
        rows.pop();
    }
    let used = |row: &Vec<String>| row.iter().rposition(|c| !c.trim().is_empty());
    let wide = rows.iter().filter_map(used).max().map_or(0, |n| n + 1);
    for row in &mut rows {
        row.truncate(wide);
    }
    rows
}

impl AppController {
    /// A new spreadsheet, or the selected one.
    pub(super) fn sheet_form(&mut self, new: bool) -> Option<Form> {
        let object = self.selected_embedded().filter(|_| !new).cloned();
        if !new && object.as_ref().is_none_or(|o| !o.is_sheet()) {
            self.say("Select a spreadsheet first");
            return None;
        }
        let kind = if new {
            FormKind::InsertSheet
        } else {
            FormKind::SheetObject
        };
        let mut f = Form::new(kind, "Excel Spreadsheet", 760.0);
        f.note("Type values, or paste cells from a spreadsheet program.");
        let cells = object.as_ref().map_or_else(
            || vec![vec![String::new(); 4]; 4],
            |object| object.cells.clone(),
        );
        f.grid("data", "", 12, Grid::sheet(cells, ROWS));
        f.button("add_row", "Add Row", 3);
        f.button("remove_row", "Delete Row", 3);
        f.button("add_column", "Add Column", 3);
        f.button("remove_column", "Delete Column", 3);
        if let Some(object) = object {
            f.data = FormData::Object(Box::new(object));
        }
        Some(f)
    }

    pub(super) fn press_in_sheet(f: &mut Form, key: Key) {
        if let Some(grid) = f.grid_mut("data") {
            match key {
                "add_row" => grid.insert_row(),
                "remove_row" => grid.remove_row(),
                "add_column" => grid.add_column(""),
                _ => grid.remove_column(),
            }
        }
        f.focus = Some("data");
    }

    pub(super) fn apply_sheet_form(&mut self, f: &Form) -> Result<(), String> {
        let cells = typed_cells(f);
        if cells.is_empty() {
            return Err("There is nothing in the sheet yet".into());
        }
        let old = match &f.data {
            FormData::Object(object) => Some(object.as_ref().clone()),
            _ => None,
        };
        let name = old.as_ref().map_or("Worksheet.xlsx", |o| &o.file_name);
        let new = kata_io::embed_sheet(name, &cells).ok_or("The sheet could not be written")?;
        let Some(old) = old else {
            self.insert_embedded(new);
            return Ok(());
        };
        if old.cells == new.cells {
            return Ok(());
        }
        let new = EmbeddedObject {
            as_icon: old.as_icon,
            ..new
        };
        // The size only follows the sheet if that has other rows or columns.
        let shape = |o: &EmbeddedObject| (o.cells.len(), o.cells.first().map(Vec::len));
        let size = (shape(&old) != shape(&new) && !new.as_icon).then(|| new.natural_size());
        self.change_old_graphic("Edit Spreadsheet", Graphic::Object(new), size);
        Ok(())
    }

    /// The question before a file from a document goes to another program.
    pub(super) fn open_object_form(&mut self) -> Option<Form> {
        let object = self.selected_embedded()?;
        let mut f = Form::new(FormKind::OpenObject, "Open Object", 460.0);
        f.note(format!(
            "\u{201c}{}\u{201d} opens in the program your system uses for such files.",
            object.file_name
        ));
        f.note("Only open files from people you trust. What you save there comes back into this document.");
        Some(f)
    }

    /// Asks who is to sign. Changes the selected line if there is one.
    pub(super) fn signature_form(&mut self) -> Form {
        let old = match self.selected_graphic() {
            Some(Graphic::Signature(line)) => Some(line.clone()),
            _ => None,
        };
        let line = old.clone().unwrap_or_default();
        let mut f = Form::new(FormKind::Signature, "Signature Setup", 480.0);
        f.text(
            "signer",
            "Suggested signer (for example, Jane Doe):",
            12,
            &line.signer,
        );
        f.text(
            "title",
            "Suggested signer's title (for example, Manager):",
            12,
            &line.title,
        );
        f.text(
            "email",
            "Suggested signer's e-mail address:",
            12,
            &line.email,
        );
        f.lines(
            "note",
            "Instructions to the signer:",
            12,
            3,
            &line.instructions,
        );
        f.check(
            "comments",
            "Allow the signer to add comments in the Sign dialog",
            12,
            Some(line.allow_comments),
        );
        f.check(
            "date",
            "Show sign date in signature line",
            12,
            Some(line.show_date),
        );
        f.add("sample", "Preview:", 12, Input::Preview(110.0));
        if old.is_some() {
            f.data = FormData::Signature(Box::new(line));
        }
        f
    }

    fn typed_signature(f: &Form) -> SignatureLine {
        let old = match &f.data {
            FormData::Signature(line) => line.as_ref().clone(),
            _ => SignatureLine::default(),
        };
        let text = |key| f.text_of(key).trim().to_string();
        SignatureLine {
            signer: text("signer"),
            title: text("title"),
            email: text("email"),
            instructions: text("note"),
            allow_comments: f.is_on("comments"),
            show_date: f.is_on("date"),
            ..old
        }
    }

    pub(super) fn apply_signature(&mut self, f: &Form) {
        let mut line = Self::typed_signature(f);
        if matches!(f.data, FormData::Signature(_)) {
            self.change_old_graphic("Signature Setup", Graphic::Signature(line), None);
        } else {
            line.id = new_id();
            self.insert_signature(line);
        }
    }

    pub(super) fn signature_sample(&self, f: &Form, room: (f32, f32)) -> Sample {
        let side = |px: f32| Twip((px * 15.0) as i32);
        let (w, h) = (192.0, 96.0);
        let rect = RectTwip::new(side((room.0 - w) / 2.0), side(8.0), side(w), side(h));
        let graphic = Graphic::Signature(Self::typed_signature(f));
        Sample {
            commands: graphic_commands(&graphic, &self.doc.theme, self.fonts(), rect),
            dpi: 96.0,
        }
    }
}

/// Something that no other signature line has.
fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let part = || RandomState::new().build_hasher().finish();
    let (a, b) = (part(), part());
    format!(
        "{{{:08X}-{:04X}-4{:03X}-8{:03X}-{:012X}}}",
        a >> 32,
        a >> 16 & 0xFFFF,
        a & 0xFFF,
        b >> 48 & 0xFFF,
        b & 0xFFFF_FFFF_FFFF
    )
}
