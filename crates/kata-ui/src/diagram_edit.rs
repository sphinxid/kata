//! Changes to diagrams (`SmartArt`): their entries, layout and look.

use kata_layout::graphic::{diagram_entry_at, diagram_entry_frame};
use kata_model::Graphic;
use kata_model::graphic::{AddPlace, Diagram, DiagramColors, DiagramLayout};
use kata_primitives::{RectTwip, Twip};

use crate::controller::AppController;
use crate::object_geometry::{ObjectRef, ScreenFrame};
use crate::widgets::UiRect;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DiagramCommand {
    Add(AddPlace),
    Promote,
    Demote,
    Up,
    Down,
    /// From left to right, or the other way.
    TurnAround,
    Layout(DiagramLayout),
    Colors(DiagramColors),
    Style(u8),
    Reset,
}

fn whole(frame: &ScreenFrame) -> RectTwip {
    let side = |px: f32| Twip((px * 15.0) as i32);
    RectTwip::new(Twip::ZERO, Twip::ZERO, side(frame.w), side(frame.h))
}

impl AppController {
    pub fn selected_diagram(&self) -> Option<&Diagram> {
        self.selected_graphic()?.diagram()
    }

    /// The entry that was clicked in the selected diagram.
    pub fn chosen_entry(&self) -> Option<usize> {
        let (object, n) = self.diagram_entry?;
        let count = self.selected_diagram()?.nodes.len();
        (self.selected_object() == Some(object) && n < count).then_some(n)
    }

    fn choose_shape(&mut self, n: Option<usize>) {
        self.diagram_entry = self.selected_object().zip(n);
    }

    /// Chooses the entry at a point of the window. Says whether there is one.
    pub(crate) fn choose_entry_at(&mut self, object: ObjectRef, x: f32, y: f32) -> bool {
        let Some(frame) = self.object_frame(object, (x, y)) else {
            return false;
        };
        let (left, top) = (frame.cx - frame.w / 2.0, frame.cy - frame.h / 2.0);
        let at = (
            Twip(((x - left) * 15.0) as i32),
            Twip(((y - top) * 15.0) as i32),
        );
        let theme = &self.doc.theme;
        let found = self
            .selected_diagram()
            .and_then(|d| diagram_entry_at(d, theme, whole(&frame), at));
        self.choose_shape(found);
        found.is_some()
    }

    /// Where the chosen entry is in the window.
    pub(crate) fn chosen_entry_frame(&self, frame: &ScreenFrame) -> Option<UiRect> {
        let n = self.chosen_entry()?;
        let diagram = self.selected_diagram()?;
        let rect = diagram_entry_frame(diagram, &self.doc.theme, whole(frame), n)?;
        let px = |v: Twip| v.0 as f32 / 15.0;
        Some(UiRect::new(
            frame.cx - frame.w / 2.0 + px(rect.x),
            frame.cy - frame.h / 2.0 + px(rect.y),
            px(rect.width),
            px(rect.height),
        ))
    }

    /// Changes the selected diagram as one step.
    pub(crate) fn edit_diagram(&mut self, label: &str, edit: impl FnOnce(&mut Diagram)) {
        let Some(before) = self.selected_diagram().cloned() else {
            self.say("Select a SmartArt graphic first");
            return;
        };
        let mut after = before.clone();
        edit(&mut after);
        if after == before {
            return;
        }
        let redrawn = before.drawn.is_some() && after.drawn.is_none();
        if redrawn && after.own.layout.is_some() {
            let name = after.layout.name();
            self.say(format!(
                "Kata does not have this layout and shows it as \u{201c}{name}\u{201d}. \
                 Other programs still use the original"
            ));
        }
        self.edit_picture(label, Vec::new(), None, |p| {
            if let Some(Graphic::Diagram(diagram)) = p.format.graphic.as_deref_mut() {
                *diagram = after;
            }
        });
    }

    pub(crate) fn run_diagram_command(&mut self, command: DiagramCommand) {
        let Some(diagram) = self.selected_diagram() else {
            self.say("Select a SmartArt graphic first");
            return;
        };
        let chosen = self.chosen_entry();
        let mut diagram = diagram.clone();
        let needs_entry = matches!(
            command,
            DiagramCommand::Promote
                | DiagramCommand::Demote
                | DiagramCommand::Up
                | DiagramCommand::Down
        );
        let Some(n) = chosen.or((!needs_entry).then_some(0)) else {
            self.say("Click a shape of the graphic first");
            return;
        };
        let mut next = chosen;
        let label = match command {
            DiagramCommand::Add(place) => {
                next = Some(diagram.add(chosen, place));
                let room = diagram.layout.room();
                if diagram.nodes.iter().filter(|n| n.level == 0).count() > room {
                    self.say(format!("This layout shows only {room} shapes"));
                }
                "Add Shape"
            }
            DiagramCommand::Promote | DiagramCommand::Demote => {
                let inwards = command == DiagramCommand::Demote;
                if !diagram.shift(n, inwards) {
                    self.say(if inwards {
                        "The first shape of its level cannot be moved further in"
                    } else {
                        "This is the highest level"
                    });
                    return;
                }
                if inwards { "Demote" } else { "Promote" }
            }
            DiagramCommand::Up | DiagramCommand::Down => {
                let down = command == DiagramCommand::Down;
                next = diagram.reorder(n, down);
                if next.is_none() {
                    self.say("There is no shape of the same level to change places with");
                    return;
                }
                "Move Shape"
            }
            DiagramCommand::TurnAround => {
                diagram.turn_around();
                "Right to Left"
            }
            DiagramCommand::Layout(layout) => {
                diagram.set_layout(layout);
                "SmartArt Layout"
            }
            DiagramCommand::Colors(colors) => {
                diagram.set_colors(colors);
                "SmartArt Colors"
            }
            DiagramCommand::Style(style) => {
                diagram.set_style(style);
                "SmartArt Style"
            }
            DiagramCommand::Reset => {
                diagram.reset();
                "Reset Graphic"
            }
        };
        self.edit_diagram(label, |d| *d = diagram);
        self.choose_shape(next);
    }

    /// Deletes the chosen entry. Says whether there was one.
    pub(crate) fn delete_chosen_entry(&mut self) -> bool {
        let Some(n) = self.chosen_entry() else {
            return false;
        };
        if self.selected_diagram().is_none_or(|d| d.nodes.len() < 2) {
            return false;
        }
        self.edit_diagram("Delete Shape", |d| d.remove(n));
        self.choose_shape(None);
        true
    }

    /// Goes from one shape of a diagram to the next. Says whether one was chosen.
    pub(crate) fn choose_next_entry(&mut self, back: bool) -> bool {
        let (Some(n), Some(diagram)) = (self.chosen_entry(), self.selected_diagram()) else {
            return false;
        };
        let count = diagram.nodes.len();
        let step = if back { count - 1 } else { 1 };
        self.choose_shape(Some((n + step) % count));
        true
    }
}
