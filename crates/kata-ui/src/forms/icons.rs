//! The dialog to look for an icon by its name.

use super::FormKind;
use crate::controller::AppController;
use crate::form::{Form, Input, Key, Sample};
use crate::icons;
use crate::object_change::Change;

const ALL: &str = "All Icons";

/// Icons whose name or group has all the words.
fn found(group: Option<&str>, search: &str) -> Vec<String> {
    let words = search.to_lowercase();
    let words: Vec<&str> = words.split_whitespace().collect();
    let all = icons::groups().iter();
    let some = all.filter(|(title, _)| group.is_none_or(|g| g == *title));
    let mut names = Vec::new();
    for (title, icons) in some {
        for icon in icons {
            let about = format!("{} {}", icon.name, title).to_lowercase();
            if words.iter().all(|w| about.contains(w)) {
                names.push(icon.name.to_string());
            }
        }
    }
    names
}

impl AppController {
    pub(super) fn icons_form() -> Form {
        let mut f = Form::new(FormKind::Icons, "Insert Icon", 560.0);
        f.text("search", "Search icons:", 12, "");
        let groups = icons::groups().iter().map(|g| g.0);
        let groups = std::iter::once(ALL).chain(groups);
        f.list("group", "Category:", 4, 9, groups, Some(0));
        f.list("icon", "Icon:", 4, 9, found(None, ""), Some(0));
        f.add("sample", "Preview:", 4, Input::Preview(150.0));
        f.note(
            "Icons are shapes: their colors and outlines can be changed on the Shape Format tab.",
        );
        f
    }

    pub(super) fn icons_changed(f: &mut Form, key: Key) {
        if matches!(key, "search" | "group") {
            let group = f.chosen_text("group").filter(|g| *g != ALL);
            let names = found(group, f.text_of("search"));
            f.set_options("icon", names, Some(0));
        }
    }

    pub(super) fn icon_sample(&self, f: &Form, room: (f32, f32)) -> Option<Sample> {
        let icon = icons::find(f.chosen_text("icon")?)?;
        let side = room.0.min(room.1) - 40.0;
        let edge = [(room.0 - side) / 2.0, (room.1 - side) / 2.0, side, side];
        let [x, y, w, h] = edge.map(|px| kata_primitives::Twip((px * 15.0) as i32));
        let rect = kata_primitives::RectTwip::new(x, y, w, h);
        Some(Sample {
            commands: kata_layout::objects::shape_commands(&self.doc, &icons::shape(icon), rect),
            dpi: 96.0,
        })
    }

    pub(super) fn apply_icon(&mut self, f: &Form) -> Result<(), String> {
        let icon = f.chosen_text("icon").and_then(icons::find);
        let icon = icon.ok_or("No icon has all these words")?;
        self.apply_change(Change::Icon(icon.name));
        Ok(())
    }
}
