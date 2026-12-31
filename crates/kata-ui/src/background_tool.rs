//! "Remove Background": what Kata takes for the background is shown in one colour, and lines drawn
//! by the user correct it. The document changes only when the changes are kept.

use kata_layout::DrawCommand;
use kata_model::shape::BackgroundMark;
use kata_model::{ImageCrop, ObjectTransform};
use kata_primitives::{Color, RectTwip, Twip};
use kata_render::UiDrawCmd;
use kata_render::background::background_rows;

use crate::commands::WordCommand;
use crate::controller::{AppController, DragMode, RibbonTab, UiKey};
use crate::object_geometry::{ObjectRef, ScreenFrame};

/// Rows of the picture that are coloured one by one
const ROWS: usize = 240;
const GONE: Color = Color {
    r: 214,
    g: 40,
    b: 190,
    a: 150,
};
const KEEP: Color = Color {
    r: 20,
    g: 130,
    b: 50,
    a: 255,
};
const REMOVE: Color = Color {
    r: 190,
    g: 30,
    b: 30,
    a: 255,
};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum BackgroundCommand {
    /// Lines show what stays in the picture.
    MarkKeep,
    /// Lines show what belongs to the background.
    MarkRemove,
    DeleteMarks,
    /// Shows the whole picture again.
    Discard,
    Keep,
}

/// What is shown while the background is chosen.
#[derive(Clone, Debug)]
pub struct BackgroundTool {
    object: ObjectRef,
    /// The picture as it was inserted
    original: String,
    crop: ImageCrop,
    transform: ObjectTransform,
    pub marks: Vec<BackgroundMark>,
    /// Whether the next line keeps or removes.
    pub keep: bool,
    /// The line that is being drawn
    line: Option<BackgroundMark>,
    /// Pieces of rows that are background
    rows: Vec<(usize, u16, u16)>,
}

impl BackgroundTool {
    /// The place in the picture, in ten-thousandths, for a point of the window.
    fn place(&self, frame: &ScreenFrame, x: f32, y: f32) -> [u16; 2] {
        let (sin, cos) = (frame.degrees as f32).to_radians().sin_cos();
        let (dx, dy) = (x - frame.cx, y - frame.cy);
        let mut u = (dx * cos + dy * sin) / frame.w.max(1.0);
        let mut v = (-dx * sin + dy * cos) / frame.h.max(1.0);
        if self.transform.flip_h {
            u = -u;
        }
        if self.transform.flip_v {
            v = -v;
        }
        let share = |at: f32, before: u16, after: u16| {
            let shown = 1000.0 - f32::from(before + after);
            let at = f32::from(before) + (at.clamp(-0.5, 0.5) + 0.5) * shown;
            (at * 10.0).round() as u16
        };
        let c = &self.crop;
        [
            share(u, c.left_permille, c.right_permille),
            share(v, c.top_permille, c.bottom_permille),
        ]
    }
}

impl AppController {
    /// Starts choosing the background of the selected picture.
    pub(crate) fn begin_background(&mut self) {
        let Some(object) = self.selected_object() else {
            self.say("Select a picture first");
            return;
        };
        let Some(parts) = self.pixels_of(object) else {
            self.say("Select a picture first");
            return;
        };
        let Some(transform) = self.object_state(object).map(|s| s.transform) else {
            return;
        };
        let source = parts.format.look.source.as_ref();
        self.cropping = false;
        self.background = Some(BackgroundTool {
            object,
            original: source.map_or(parts.media_id, |s| s.media_id.clone()),
            crop: parts.crop,
            transform,
            marks: source.map(|s| s.marks.clone()).unwrap_or_default(),
            keep: true,
            line: None,
            rows: Vec::new(),
        });
        if self.find_background() {
            self.active_tab = RibbonTab::BackgroundRemoval;
            self.say("Draw lines over what should stay, then choose Keep Changes");
        }
    }

    /// Finds the background again after a change. Leaves if that is not possible.
    fn find_background(&mut self) -> bool {
        let Some(tool) = &mut self.background else {
            return false;
        };
        let found = match self.doc.media.get(&tool.original) {
            Some(bytes) => background_rows(bytes, &tool.marks, ROWS).map_err(|e| e.to_string()),
            None => Err("the original is not in the document".to_string()),
        };
        match found {
            Ok(rows) => {
                tool.rows = rows;
                true
            }
            Err(err) => {
                self.leave_background();
                self.say(format!("This picture cannot be changed: {err}"));
                false
            }
        }
    }

    fn leave_background(&mut self) -> Option<BackgroundTool> {
        let tool = self.background.take()?;
        if self.drag_mode == DragMode::Background {
            self.drag_mode = DragMode::None;
        }
        if self.active_tab == RibbonTab::BackgroundRemoval {
            self.active_tab = RibbonTab::PictureFormat;
        }
        self.status_message = None;
        Some(tool)
    }

    pub(crate) fn run_background_command(&mut self, command: BackgroundCommand) {
        let Some(tool) = &mut self.background else {
            // Undoing without the tab: the whole picture is back.
            if command == BackgroundCommand::Discard {
                self.whole_picture();
            } else {
                self.begin_background();
            }
            return;
        };
        match command {
            BackgroundCommand::MarkKeep => {
                tool.keep = true;
                self.say("Draw lines over what should stay");
            }
            BackgroundCommand::MarkRemove => {
                tool.keep = false;
                self.say("Draw lines over what should be removed");
            }
            BackgroundCommand::DeleteMarks => {
                tool.marks.clear();
                self.find_background();
            }
            BackgroundCommand::Discard => {
                self.leave_background();
                self.whole_picture();
            }
            BackgroundCommand::Keep => self.keep_background(),
        }
    }

    fn whole_picture(&mut self) {
        self.remake_picture("Restore Background", |s| {
            s.no_background = false;
            s.marks.clear();
        });
    }

    /// Changes the picture to what was shown.
    pub(crate) fn keep_background(&mut self) {
        let Some(tool) = self.leave_background() else {
            return;
        };
        if self.selected_object() != Some(tool.object) {
            return;
        }
        self.remake_picture("Remove Background", |s| {
            s.no_background = true;
            s.marks = tool.marks;
        });
    }

    /// Whether a click was for drawing a line. A click next to the picture keeps the changes.
    pub(crate) fn begin_background_line(&mut self, x: f32, y: f32) -> bool {
        let Some(tool) = &self.background else {
            return false;
        };
        let frame = self.object_frame(tool.object, (x, y));
        let Some(frame) = frame.filter(|f| f.contains(x, y)) else {
            self.keep_background();
            return false;
        };
        let line = BackgroundMark {
            keep: tool.keep,
            points: vec![tool.place(&frame, x, y)],
        };
        self.close_popups();
        if let Some(tool) = &mut self.background {
            tool.line = Some(line);
        }
        self.drag_mode = DragMode::Background;
        true
    }

    pub(crate) fn continue_background_line(&mut self, x: f32, y: f32) {
        let Some(tool) = &self.background else {
            return;
        };
        let Some(frame) = self.object_frame(tool.object, (x, y)) else {
            return;
        };
        let at = tool.place(&frame, x, y);
        if let Some(line) = self.background.as_mut().and_then(|t| t.line.as_mut())
            && line.points.last() != Some(&at)
        {
            line.points.push(at);
        }
    }

    pub(crate) fn finish_background_line(&mut self) {
        self.drag_mode = DragMode::None;
        if let Some(tool) = &mut self.background {
            tool.marks.extend(tool.line.take());
            self.find_background();
        }
    }

    /// Keys while the background is chosen. Returns `true` when the key was used.
    pub(crate) fn background_key(&mut self, key: UiKey, primary: bool) -> bool {
        let Some(tool) = &mut self.background else {
            return false;
        };
        match key {
            UiKey::Enter => self.keep_background(),
            UiKey::Escape => {
                self.leave_background();
                self.say("The picture was not changed");
            }
            UiKey::Char('z') if primary && !tool.marks.is_empty() => {
                tool.marks.pop();
                self.find_background();
            }
            _ => {
                self.keep_background();
                return false;
            }
        }
        true
    }

    /// Other commands work with the picture as it was shown.
    pub(crate) fn before_command(&mut self, command: &WordCommand) {
        let own = matches!(
            command,
            WordCommand::Background(_) | WordCommand::RemoveBackground
        );
        if self.background.is_some() && !own {
            self.keep_background();
        }
    }

    /// The whole picture with the background in one colour, and all lines.
    pub(crate) fn draw_background_tool(&self, frame: &ScreenFrame) -> Vec<UiDrawCmd> {
        let Some(tool) = self
            .background
            .as_ref()
            .filter(|t| t.object == frame.object)
        else {
            return Vec::new();
        };
        let dpi = self.effective_dpi();
        let twip = |px: f32| Twip::from_px_f32(px, dpi);
        let size = (twip(frame.w), twip(frame.h));
        let dest = RectTwip::new(Twip(0), Twip(0), size.0, size.1);
        // Places in the frame, some of them cut off
        let c = &tool.crop;
        let side = |at: u16, before: u16, after: u16, length: Twip| {
            let shown = 1000.0 - f32::from(before + after);
            let share = (f32::from(at) / 10.0 - f32::from(before)) / shown.max(1.0);
            Twip((share * length.0 as f32).round() as i32)
        };
        let across = |at: u16| side(at, c.left_permille, c.right_permille, size.0);
        let down = |at: u16| side(at, c.top_permille, c.bottom_permille, size.1);

        let mut commands = vec![
            DrawCommand::PushTransform {
                frame: dest,
                transform: tool.transform,
            },
            DrawCommand::PushClip(dest),
            // The colour of paper behind pictures that are see-through themselves
            DrawCommand::FillRect {
                rect: dest,
                color: Color::WHITE,
            },
            DrawCommand::DrawImage {
                media_id: tool.original.clone(),
                dest,
                crop: tool.crop,
                transform: ObjectTransform::default(),
                tint: kata_layout::PictureTint::default(),
            },
        ];
        for (row, from, to) in &tool.rows {
            let edge = |row: usize| down((row * 10_000 / ROWS) as u16);
            let (x, y) = (across(*from), edge(*row));
            commands.push(DrawCommand::FillRect {
                rect: RectTwip::new(x, y, across(*to) - x, edge(row + 1) - y),
                color: GONE,
            });
        }
        for mark in tool.marks.iter().chain(&tool.line) {
            let color = if mark.keep { KEEP } else { REMOVE };
            let points: Vec<_> = mark
                .points
                .iter()
                .map(|p| (across(p[0]), down(p[1])))
                .collect();
            // A click is a line as well.
            let first = points.first().copied().unwrap_or_default();
            let ends = points.iter().skip(1).copied();
            let mut from = first;
            for to in ends.chain((points.len() == 1).then_some((first.0 + twip(1.0), first.1))) {
                for (width, color) in [(twip(4.0), Color::WHITE), (twip(2.4), color)] {
                    commands.push(DrawCommand::StrokeLine {
                        x0: from.0,
                        y0: from.1,
                        x1: to.0,
                        y1: to.1,
                        width,
                        dashed: false,
                        dotted: false,
                        color,
                    });
                }
                from = to;
            }
        }
        commands.push(DrawCommand::PopClip);
        commands.push(DrawCommand::PopTransform);
        vec![UiDrawCmd::Drawing {
            x: frame.cx - frame.w / 2.0,
            y: frame.cy - frame.h / 2.0,
            dpi,
            commands,
        }]
    }
}
