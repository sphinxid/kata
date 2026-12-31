//! The dialogs for diagrams: choosing one, and the text of its shapes.

use kata_layout::graphic::graphic_commands;
use kata_model::Graphic;
use kata_model::graphic::{Diagram, DiagramLayout};
use kata_primitives::{RectTwip, Twip};

use super::{FormData, FormKind};
use crate::controller::{AppController, Modifiers, UiKey};
use crate::form::{Form, Input, Key, Sample};

fn layouts(group: usize) -> &'static [DiagramLayout] {
    DiagramLayout::groups().get(group).map_or(&[], |g| &g.1)
}

fn chosen_layout(f: &Form) -> DiagramLayout {
    let list = layouts(f.chosen("group").unwrap_or(0));
    list.get(f.chosen("layout").unwrap_or(0))
        .copied()
        .unwrap_or_default()
}

/// Number and start of the line the cursor is in.
fn line_at(text: &str, cursor: usize) -> (usize, usize) {
    let before = &text[..cursor.min(text.len())];
    let start = before.rfind('\n').map_or(0, |n| n + 1);
    (before.matches('\n').count(), start)
}

impl AppController {
    pub(super) fn diagram_form() -> Form {
        let mut f = Form::new(FormKind::InsertDiagram, "Choose a SmartArt Graphic", 660.0);
        let groups = DiagramLayout::groups().iter().map(|g| g.0);
        f.list("group", "Kind:", 3, 9, groups, Some(0));
        let names: Vec<&str> = layouts(0).iter().map(|l| l.name()).collect();
        f.list("layout", "Layout:", 4, 9, names, Some(0));
        f.add("sample", "Preview:", 5, Input::Preview(212.0));
        f.note("The text of the shapes comes next.");
        f
    }

    pub(super) fn diagram_changed(f: &mut Form, key: Key) {
        if key == "group" {
            let names = layouts(f.chosen("group").unwrap_or(0)).iter();
            let names = names.map(|l| l.name().to_string()).collect();
            f.set_options("layout", names, Some(0));
        }
    }

    pub(super) fn insert_diagram(&mut self, f: &Form) {
        let graphic = Graphic::Diagram(Diagram::sample(chosen_layout(f)));
        self.insert_graphic("Insert SmartArt", graphic, (6.0, 3.5));
        self.diagram_entry = None;
        self.open_form(FormKind::DiagramText);
    }

    /// The entries as lines, with the cursor in the chosen one.
    pub(super) fn diagram_text_form(&mut self) -> Option<Form> {
        let Some(diagram) = self.selected_diagram().cloned() else {
            self.say("Select a SmartArt graphic first");
            return None;
        };
        let mut f = Form::new(FormKind::DiagramText, "SmartArt Text", 820.0);
        f.note("One line for each shape. Tab moves a line in, Shift+Tab moves it out.");
        let text = diagram.outline();
        f.lines("outline", "", 5, 13, &text);
        f.add("sample", "", 7, Input::Preview(300.0));
        f.button("promote", "Promote", 3);
        f.button("demote", "Demote", 3);
        f.button("up", "Move Up", 3);
        f.button("down", "Move Down", 3);
        f.focus_on("outline");
        let line = self.chosen_entry().unwrap_or(0);
        let lines: Vec<&str> = text.split('\n').collect();
        let start: usize = lines.iter().take(line).map(|l| l.len() + 1).sum();
        let own = lines.get(line).map_or("", |l| *l);
        let lead = own.len() - own.trim_start().len();
        if let Some(field) = f.field("outline") {
            field.select(start + lead..start + own.len());
        }
        f.data = FormData::Diagram(Box::new(diagram));
        Some(f)
    }

    fn typed_diagram(f: &Form) -> Option<Diagram> {
        let FormData::Diagram(diagram) = &f.data else {
            return None;
        };
        let mut diagram = diagram.as_ref().clone();
        diagram.set_outline(f.text_of("outline"));
        Some(diagram)
    }

    pub(super) fn press_in_diagram_text(f: &mut Form, key: Key) {
        let Some(mut diagram) = Self::typed_diagram(f) else {
            return;
        };
        let Some(field) = f.field("outline") else {
            return;
        };
        let (line, start) = line_at(field.text(), field.cursor());
        let own = field.text()[start..].split('\n').next().unwrap_or("");
        let from_end = (start + own.len()).saturating_sub(field.cursor());
        let to = match key {
            "promote" => diagram.shift(line, false).then_some(line),
            "demote" => diagram.shift(line, true).then_some(line),
            "up" => diagram.reorder(line, false),
            _ => diagram.reorder(line, true),
        };
        if let Some(to) = to {
            let text = diagram.outline();
            let end = text.split('\n').take(to + 1).map(|l| l.len() + 1);
            let end = end.sum::<usize>() - 1;
            f.set_text("outline", text);
            if let Some(field) = f.field("outline") {
                field.place_cursor(end.saturating_sub(from_end), false);
            }
        }
        // The keyboard goes on in the text.
        f.focus = Some("outline");
        f.data = FormData::Diagram(Box::new(diagram));
    }

    /// Keys that work differently in the text of a diagram. Says whether this is one.
    pub(crate) fn key_in_outline(&mut self, key: UiKey, mods: Modifiers) -> bool {
        let Some(form) = &mut self.form else {
            return false;
        };
        if form.kind != FormKind::DiagramText || form.focus != Some("outline") {
            return false;
        }
        match key {
            UiKey::Tab if !mods.primary() => {
                self.press_form_button(if mods.shift { "promote" } else { "demote" });
            }
            UiKey::Up | UiKey::Down if mods.alt && mods.shift => {
                self.press_form_button(if key == UiKey::Up { "up" } else { "down" });
            }
            UiKey::Enter if !mods.primary() => {
                if let Some(field) = form.field("outline") {
                    // A new line is as far in as the one before it.
                    let (_, start) = line_at(field.text(), field.cursor());
                    let own = &field.text()[start..field.cursor().max(start)];
                    let lead = own.len() - own.trim_start().len();
                    let new = format!("\n{}", " ".repeat(lead));
                    field.insert(&new);
                }
                self.form_typed("outline");
            }
            _ => return false,
        }
        true
    }

    pub(super) fn apply_diagram_text(&mut self, f: &Form) {
        if let Some(mut diagram) = Self::typed_diagram(f) {
            diagram.trim_end();
            let line = f.line_of("outline");
            self.edit_diagram("SmartArt Text", |d| *d = diagram);
            self.diagram_entry = self.selected_object().zip(line);
        }
    }

    pub(super) fn diagram_sample(&self, f: &Form, room: (f32, f32)) -> Option<Sample> {
        let diagram = if f.kind == FormKind::InsertDiagram {
            Diagram::sample(chosen_layout(f))
        } else {
            Self::typed_diagram(f)?
        };
        let side = |px: f32| Twip((px * 15.0) as i32);
        let gap = side(6.0);
        let (w, h) = (side(room.0 - 12.0), side(room.1 - 12.0));
        let rect = RectTwip::new(gap, gap, w, h);
        let graphic = Graphic::Diagram(diagram);
        Some(Sample {
            commands: graphic_commands(&graphic, &self.doc.theme, self.fonts(), rect),
            dpi: 96.0,
        })
    }
}

impl Form {
    /// The line of a text the cursor is in.
    fn line_of(&self, key: Key) -> Option<usize> {
        match &self.part(key)?.input {
            Input::Lines(field, _) => Some(line_at(field.text(), field.cursor()).0),
            _ => None,
        }
    }
}
