//! The dialog for the properties of a content control.

use kata_model::{
    Choice, ColorValue, ContentControl, ControlKind, ControlLook, Moment, Tick, Transaction,
};
use kata_primitives::Color;

use super::{FormData, FormKind};
use crate::controller::AppController;
use crate::form::{Form, Key};
use crate::grid::Grid;

const LOOKS: [(ControlLook, &str); 3] = [
    (ControlLook::Box, "Bounding Box"),
    (ControlLook::Tags, "Start/End Tag"),
    (ControlLook::Hidden, "None"),
];

const DAYS: [&str; 12] = [
    "M/d/yyyy",
    "dddd, MMMM d, yyyy",
    "MMMM d, yyyy",
    "d MMMM yyyy",
    "d-MMM-yy",
    "MMMM yy",
    "MMM-yy",
    "yyyy-MM-dd",
    "dd/MM/yyyy",
    "dd.MM.yyyy",
    "M/d/yyyy h:mm am/pm",
    "HH:mm",
];

const GALLERIES: [&str; 3] = ["Quick Parts", "AutoText", "Text Box"];

impl AppController {
    pub(super) fn control_form(&mut self) -> Option<Form> {
        let here = self.control_here();
        let Some((id, control)) = here.and_then(|id| Some((id, self.doc.control(id)?))) else {
            self.say("There is no content control at the cursor");
            return None;
        };
        // An item has nothing to set; its section does.
        let (id, control) = match control.kind {
            ControlKind::Item => {
                let outer = self.section_of(id).unwrap_or(id);
                (outer, self.doc.control(outer)?)
            }
            _ => (id, control),
        };
        let mut f = Form::new(FormKind::Control, "Content Control Properties", 470.0);
        f.data = FormData::Control(id);
        f.text("title", "Title:", 6, control.title.as_str());
        f.text("tag", "Tag:", 6, control.tag.as_str());
        let look = LOOKS.iter().position(|l| l.0 == control.look);
        f.pick("look", "Show as:", 6, LOOKS.map(|l| l.1), look);
        f.color(
            "color",
            "Color:",
            6,
            "Automatic",
            control.color.map(ColorValue::Rgb),
        );
        let has_hint = !matches!(
            control.kind,
            ControlKind::Picture | ControlKind::CheckBox { .. } | ControlKind::Group
        );
        if has_hint {
            f.text("hint", "Text while it is empty:", 12, control.hint.as_str());
        }
        f.title("Locking");
        f.check(
            "keep",
            "Content control cannot be deleted",
            12,
            Some(control.keep),
        );
        if control.kind != ControlKind::Group {
            f.check(
                "fixed",
                "Contents cannot be edited",
                12,
                Some(control.fixed),
            );
            f.check(
                "once",
                "Remove content control when contents are edited",
                12,
                Some(control.once),
            );
        }
        match &control.kind {
            ControlKind::Text { lines } => {
                f.title("Plain Text Properties");
                f.check("lines", "Allow carriage returns", 12, Some(*lines));
            }
            ControlKind::CheckBox { yes, no, .. } => {
                f.title("Check Box Properties");
                f.text("yes", "Checked symbol:", 5, yes.letter.to_string());
                f.text("yes_font", "Font:", 7, yes.font.as_str());
                f.text("no", "Unchecked symbol:", 5, no.letter.to_string());
                f.text("no_font", "Font:", 7, no.font.as_str());
            }
            ControlKind::ComboBox(items) | ControlKind::DropDown(items) => {
                f.title("List Properties");
                let columns = vec!["Display Name".into(), "Value".into()];
                let rows = items.iter().map(|i| vec![i.name.clone(), i.value.clone()]);
                let grid = Grid::editable(columns, rows.collect(), 6);
                f.grid("items", "", 12, grid);
                f.button("add", "Add", 3);
                f.button("remove", "Remove", 3);
                f.button("up", "Move Up", 3);
                f.button("down", "Move Down", 3);
            }
            ControlKind::Date { picture, .. } => {
                f.title("Date Picker Properties");
                let day = crate::commands::this_moment();
                let mut pictures: Vec<&str> = DAYS.to_vec();
                if !pictures.contains(&picture.as_str()) {
                    pictures.insert(0, picture);
                }
                let at = pictures.iter().position(|p| p == picture);
                let shown = pictures.iter().map(|p| format!("{p}   ({})", day.show(p)));
                f.pick("picture", "Display the date like this:", 12, shown, at);
            }
            ControlKind::Blocks { gallery, category } => {
                f.title("Building Block Properties");
                let mut names: Vec<&str> = GALLERIES.to_vec();
                let known = self.settings.blocks.iter().map(|b| b.gallery.as_str());
                for name in known.chain([gallery.as_str()]) {
                    if !name.is_empty() && !names.contains(&name) {
                        names.push(name);
                    }
                }
                let at = names.iter().position(|n| n == gallery);
                f.pick("gallery", "Gallery:", 6, names, at);
                let mut categories = vec!["(All categories)".to_string()];
                let known = self.settings.blocks.iter().map(|b| b.category.clone());
                for name in known.chain([category.clone()]) {
                    if !name.is_empty() && !categories.contains(&name) {
                        categories.push(name);
                    }
                }
                let at = categories.iter().position(|n| n == category);
                f.pick("category", "Category:", 6, categories, at.or(Some(0)));
            }
            ControlKind::Repeating { name, fixed_count } => {
                f.title("Repeating Section Properties");
                f.text("section", "Section title:", 12, name.as_str());
                f.check(
                    "count",
                    "Allow users to add and remove sections",
                    12,
                    Some(!fixed_count),
                );
            }
            ControlKind::RichText
            | ControlKind::Picture
            | ControlKind::Item
            | ControlKind::Group => {}
        }
        Some(f)
    }

    pub(super) fn press_in_control_form(&mut self, key: Key) {
        let Some(form) = &mut self.form else {
            return;
        };
        form.focus = Some("items");
        let Some(grid) = form.grid_mut("items") else {
            return;
        };
        let (row, col) = grid.at;
        match key {
            "add" => grid.add_row(),
            "remove" => grid.remove_row(),
            "up" if row > 0 => {
                grid.rows.swap(row, row - 1);
                grid.go_to(row - 1, col);
            }
            "down" if row + 1 < grid.rows.len() => {
                grid.rows.swap(row, row + 1);
                grid.go_to(row + 1, col);
            }
            _ => {}
        }
    }

    pub(super) fn apply_control_form(&mut self, f: &Form) -> Result<(), String> {
        let FormData::Control(id) = f.data else {
            return Ok(());
        };
        let Some(mark) = self.doc.bookmarks.get(&id) else {
            return Err("The control is not there any more".into());
        };
        let Some(old) = mark.control() else {
            return Ok(());
        };
        let mut new: ContentControl = old.clone();
        new.title = f.text_of("title").trim().to_string();
        new.tag = f.text_of("tag").trim().to_string();
        new.look = LOOKS[f.chosen("look").unwrap_or(0)].0;
        new.color = f
            .color_of("color")
            .map(|c| c.resolve(&self.doc.theme, Color::BLACK));
        new.keep = f.is_on("keep");
        if f.part("fixed").is_some() {
            new.fixed = f.is_on("fixed");
            new.once = f.is_on("once");
        }
        if f.part("hint").is_some() {
            let hint = f.text_of("hint");
            if hint.trim().is_empty() {
                return Err("Write what shows while the control is empty".into());
            }
            new.hint = hint.to_string();
        }
        let mut refill = None;
        match &mut new.kind {
            ControlKind::Text { lines } => *lines = f.is_on("lines"),
            ControlKind::CheckBox { on, yes, no } => {
                for (tick, letter, font) in
                    [(&mut *yes, "yes", "yes_font"), (&mut *no, "no", "no_font")]
                {
                    let mut letters = f.text_of(letter).trim().chars();
                    let (Some(letter), None) = (letters.next(), letters.next()) else {
                        return Err("A symbol is one character".into());
                    };
                    *tick = Tick {
                        letter,
                        font: f.text_of(font).trim().to_string(),
                    };
                }
                let tick = if *on { yes } else { no };
                refill = Some(tick.letter.to_string());
            }
            ControlKind::ComboBox(items) | ControlKind::DropDown(items) => {
                *items = entries(f, items)?;
            }
            ControlKind::Date { picture, value, .. } => {
                if f.was_changed("picture")
                    && let Some(chosen) = f.chosen_text("picture")
                {
                    *picture = chosen.split("   (").next().unwrap_or(chosen).to_string();
                    refill = Moment::read(value).map(|day| day.show(picture));
                }
            }
            ControlKind::Blocks { gallery, category } => {
                *gallery = f.chosen_text("gallery").unwrap_or_default().to_string();
                *category = match f.chosen("category") {
                    Some(0) | None => String::new(),
                    _ => f.chosen_text("category").unwrap_or_default().to_string(),
                };
            }
            ControlKind::Repeating { name, fixed_count } => {
                *name = f.text_of("section").trim().to_string();
                *fixed_count = !f.is_on("count");
            }
            ControlKind::RichText
            | ControlKind::Picture
            | ControlKind::Item
            | ControlKind::Group => {}
        }
        if new == *old {
            return Ok(());
        }
        let refill = refill.filter(|_| new.kind != old.kind && !new.fixed && !new.is_empty);
        let ops = match refill {
            // What shows follows the new symbols or the new form of the date.
            Some(text) => {
                let once = new.once;
                let filled = ContentControl {
                    once: false,
                    ..new.clone()
                };
                let mut ops = self.doc.fill_control(id, &text, filled);
                if once && let Some(kata_model::DocOp::UpsertBookmark { bookmark }) = ops.last_mut()
                {
                    bookmark.control = Some(Box::new(new));
                }
                ops
            }
            None => Self::changed_hint_ops(mark, new),
        };
        let tx = Transaction::new("Content Control Properties", ops).filling();
        self.commit_tx(tx.within(Some(id)));
        Ok(())
    }
}

/// The entries of a list as they were typed. A missing value is the name.
fn entries(f: &Form, old: &[Choice]) -> Result<Vec<Choice>, String> {
    let rows = f.grid_of("items").map(|g| g.rows.as_slice());
    let mut items: Vec<Choice> = Vec::new();
    for row in rows.unwrap_or_default() {
        let cell = |n: usize| row.get(n).map(|c| c.trim().to_string()).unwrap_or_default();
        let (name, value) = (cell(0), cell(1));
        if name.is_empty() && value.is_empty() {
            continue;
        }
        let name = if name.is_empty() { value.clone() } else { name };
        // An entry may only be there to say that one has to choose.
        let says = Choice {
            name: name.clone(),
            value: String::new(),
        };
        let value = if value.is_empty() && !old.contains(&says) {
            name.clone()
        } else {
            value
        };
        if items.iter().any(|i| i.name == name || i.value == value) {
            return Err(format!(
                "\u{201C}{name}\u{201D} or its value is in the list already"
            ));
        }
        items.push(Choice { name, value });
    }
    Ok(items)
}
