//! Changes to diagrams (`SmartArt`): their entries, layout and look.

use kata_layout::graphic::{diagram_entry_at, diagram_entry_frame};
use kata_model::graphic::{
    AddPlace, Diagram, DiagramColors, DiagramLayout, DiagramNode, DiagramPicture, pixels,
};
use kata_model::{DocOp, FloatContent, Graphic, ImageCrop, ObjectTransform, PictureFormat};
use kata_primitives::{RectTwip, Twip};

use crate::controller::AppController;
use crate::file_panel::FilePanelMode;
use crate::object_edit::PictureParts;
use crate::object_geometry::{ObjectRef, ObjectState, ScreenFrame};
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
    /// Asks for the picture of the chosen shape.
    Picture,
    NoPicture,
    /// Turns the selected pictures into a graphic with this layout.
    FromPictures(DiagramLayout),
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
        self.edit_diagram_with(label, Vec::new(), edit);
    }

    /// The same, together with other changes that belong to it.
    fn edit_diagram_with(&mut self, label: &str, ops: Vec<DocOp>, edit: impl FnOnce(&mut Diagram)) {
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
        self.edit_picture(label, ops, None, |p| {
            if let Some(Graphic::Diagram(diagram)) = p.format.graphic.as_deref_mut() {
                *diagram = after;
            }
        });
    }

    pub(crate) fn run_diagram_command(&mut self, command: DiagramCommand) {
        if let DiagramCommand::FromPictures(layout) = command {
            self.pictures_to_diagram(layout);
            return;
        }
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
                | DiagramCommand::Picture
                | DiagramCommand::NoPicture
        );
        let Some(n) = chosen.or((!needs_entry).then_some(0)) else {
            self.say("Click a shape of the graphic first");
            return;
        };
        let mut next = chosen;
        let label = match command {
            DiagramCommand::Add(place) => {
                next = Some(diagram.add(chosen, place));
                if let Some(room) = diagram.too_few_places() {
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
            DiagramCommand::Picture => {
                self.open_builtin_file_browser(FilePanelMode::DiagramPicture, "");
                return;
            }
            DiagramCommand::NoPicture => {
                diagram.set_picture(n, None);
                "Remove Picture"
            }
            DiagramCommand::FromPictures(_) => return,
        };
        self.edit_diagram(label, |d| *d = diagram);
        self.choose_shape(next);
    }

    /// Shows a picture from a file at the chosen entry.
    pub(crate) fn use_entry_picture(&mut self, bytes: Vec<u8>, name: &str) {
        let Some(n) = self.chosen_entry() else {
            self.say("Click a shape of the graphic first");
            return;
        };
        let picture = match kata_render::picture::import_picture(bytes) {
            Ok(picture) => picture,
            Err(err) => {
                self.say(format!("Could not use {name}: {err}"));
                return;
            }
        };
        let media_id = self.unused_media_id(picture.extension);
        let new = DiagramPicture {
            media_id: media_id.clone(),
            size: pixels(&picture.bytes).unwrap_or_default(),
        };
        let shows = self.selected_diagram().is_some_and(|d| {
            let mut after = d.clone();
            after.set_picture(n, Some(new.clone()));
            after.shows_picture_of(n, &self.doc.theme)
        });
        let ops = vec![DocOp::AddMedia {
            media_id,
            bytes: picture.bytes,
        }];
        self.edit_diagram_with("Shape Picture", ops, |d| d.set_picture(n, Some(new)));
        self.choose_shape(Some(n));
        if !shows {
            self.say("This layout has no place for this picture. Choose one of the kind Picture");
        }
    }

    /// The pictures that are selected, with what they look like without what was cut off.
    fn pictures_for_diagram(&self) -> Vec<(ObjectRef, DiagramNode, Option<DocOp>)> {
        let mut objects: Vec<ObjectRef> = self
            .selected_floats()
            .into_iter()
            .map(ObjectRef::Float)
            .collect();
        if objects.is_empty() {
            objects.extend(self.selected_object());
        }
        // In the order they are read
        objects.sort_by_key(|o| self.object_state(*o).map(|s| (s.y, s.x)));
        let mut out = Vec::new();
        for object in objects {
            let Some(parts) = self.pixels_of(object) else {
                continue;
            };
            let Some(original) = self.doc.media.get(&parts.media_id) else {
                continue;
            };
            let crop = [
                parts.crop.left_permille,
                parts.crop.top_permille,
                parts.crop.right_permille,
                parts.crop.bottom_permille,
            ];
            let cut = (crop != [0; 4])
                .then(|| {
                    kata_render::picture_effects::compressed(original, crop, (u32::MAX, u32::MAX))
                })
                .flatten();
            let (picture, op) = if let Some((bytes, extension)) = cut {
                let media_id = self.new_media_id(extension, out.len());
                let picture = DiagramPicture {
                    media_id: media_id.clone(),
                    size: pixels(&bytes).unwrap_or_default(),
                };
                (picture, Some(DocOp::AddMedia { media_id, bytes }))
            } else {
                let picture = DiagramPicture {
                    size: pixels(original).unwrap_or_default(),
                    media_id: parts.media_id,
                };
                (picture, None)
            };
            let node = DiagramNode {
                picture: Some(picture),
                ..DiagramNode::default()
            };
            out.push((object, node, op));
        }
        out
    }

    /// The selected pictures as the entries of a graphic.
    pub(crate) fn selected_picture_nodes(&self) -> Vec<DiagramNode> {
        let found = self.pictures_for_diagram().into_iter();
        // A picture that is still to be cut has no name yet.
        let known = found.filter(|f| f.2.is_none());
        known.map(|f| f.1).collect()
    }

    /// `Picture Layout`: the selected pictures become the shapes of one graphic.
    fn pictures_to_diagram(&mut self, layout: DiagramLayout) {
        let mut found = self.pictures_for_diagram();
        let Some(first) = found.first().map(|f| f.0) else {
            self.say("Select one or more pictures first");
            return;
        };
        let states: Vec<ObjectState> = found
            .iter()
            .filter_map(|f| self.object_state(f.0))
            .collect();
        let Some(place) = crate::object_geometry::bounds_of(states) else {
            return;
        };
        let mut ops: Vec<DocOp> = found.iter_mut().filter_map(|f| f.2.take()).collect();
        let diagram = Diagram::of_pictures(layout, found.iter().map(|f| f.1.clone()).collect());
        // Words need some room beside a small picture.
        let state = ObjectState {
            width: place.width.max(Twip(3_600)),
            height: place.height.max(Twip(2_400)),
            transform: ObjectTransform::default(),
            ..place
        };
        let alt = self.pixels_of(first).map(|p| p.alt).unwrap_or_default();
        for (object, ..) in &found[1..] {
            if let ObjectRef::Float(id) = object {
                ops.push(DocOp::RemoveFloat { id: *id });
            }
        }
        let parts = PictureParts {
            media_id: String::new(),
            crop: ImageCrop::default(),
            alt,
            format: Box::new(PictureFormat {
                graphic: Some(Box::new(Graphic::Diagram(diagram))),
                ..PictureFormat::default()
            }),
        };
        self.select_object(first);
        if let ObjectRef::Float(id) = first
            && let Some(FloatContent::Shape(_)) = self.doc.floats.get(&id).map(|f| &f.content)
        {
            return;
        }
        self.edit_picture("Picture Layout", ops, Some(state), |p| *p = parts);
        self.choose_shape(Some(0));
        let places = self.selected_diagram().and_then(Diagram::too_few_places);
        self.say(match places {
            Some(places) => format!("{} shows only {places} pictures", layout.name()),
            None => "Double-click a shape to write in it".to_string(),
        });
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
