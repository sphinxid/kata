//! The Format Object dialog and the pane that lists all objects.

use kata_model::FloatContent;
use kata_model::shape::{TextAnchor, TextTurn};

use crate::commands::{Prompt, WordCommand, WordCommand as C};
use crate::controller::AppController;
use crate::object_change::{Change, Setting};
use crate::paint::Paint;
use crate::popups::{PopupList, draw_scroll_mark};
use crate::shape_edit::Order;
use crate::widgets::{UiRect, WidgetAction};

const ROW: f32 = 27.0;
const PANE_ROW: f32 = 28.0;
const PANE_TOP: f32 = 76.0;

fn value(ctrl: &AppController, setting: Setting) -> String {
    let Some(v) = ctrl.setting(setting) else {
        return "None".to_string();
    };
    let rounded = (v * 100.0).round() / 100.0;
    let gap = if setting.unit() == "pt" { " " } else { "" };
    format!("{rounded}{gap}{}", setting.unit())
}

fn draw_setting(paint: &mut Paint<'_>, ctrl: &AppController, setting: Setting, at: (f32, f32)) {
    let (x, y) = at;
    let text = paint.pal.text;
    paint.write((x, y + 15.0), 12.0, false, text, setting.name());
    let change = |by| Some(WidgetAction::Change(Box::new(Change::Step(setting, by))));
    paint.button(
        UiRect::new(x + 154.0, y, 24.0, 22.0),
        "\u{2212}",
        false,
        change(-1),
    );
    let exact = WidgetAction::Word(WordCommand::Ask(Prompt::Setting(setting)));
    let label = value(ctrl, setting);
    paint.button(
        UiRect::new(x + 181.0, y, 66.0, 22.0),
        &label,
        false,
        Some(exact),
    );
    paint.button(UiRect::new(x + 250.0, y, 24.0, 22.0), "+", false, change(1));
}

/// Numbers for the fill, the line, the effects and the text of the selected object.
pub(crate) fn draw_format_object(paint: &mut Paint<'_>, ctrl: &AppController, x: f32, y: f32) {
    let (text, muted) = (paint.pal.text, paint.pal.text_muted);
    if ctrl.selected_object().is_none() {
        let message = "Select a shape, text box or picture first.";
        paint.write((x, y + 16.0), 12.0, false, text, message);
        return;
    }
    let is_picture = ctrl
        .selected_object()
        .is_some_and(|o| ctrl.picture_source(o).is_some());
    paint.write((x, y + 10.0), 11.5, true, muted, "Fill, Line and Effects");
    let mut top = y + 18.0;
    for setting in Setting::LOOK {
        if is_picture && setting == Setting::FillTransparency {
            continue;
        }
        draw_setting(paint, ctrl, setting, (x, top));
        top += ROW;
    }
    let right = x + 306.0;
    let mut top = y + 18.0;
    let title = if is_picture {
        "Picture"
    } else {
        "Text in the Shape"
    };
    paint.write((right, y + 10.0), 11.5, true, muted, title);
    let settings: &[Setting] = if is_picture {
        &Setting::PICTURE
    } else {
        &Setting::TEXT
    };
    for setting in settings {
        draw_setting(paint, ctrl, *setting, (right, top));
        top += ROW;
    }
    let mut buttons = |title: &str, entries: &[(&str, bool, WordCommand)], top: &mut f32| {
        paint.write((right, *top + 16.0), 11.5, true, muted, title);
        *top += 23.0;
        let w = (274.0 + 4.0) / entries.len() as f32;
        for (n, (label, on, command)) in entries.iter().enumerate() {
            let r = UiRect::new(right + w * n as f32, *top, w - 4.0, 24.0);
            paint.button(r, label, *on, Some(WidgetAction::Word(*command)));
        }
        *top += 30.0;
    };
    if let Some(shape) = ctrl.selected_shape().filter(|_| !is_picture) {
        let (anchor, turn) = (shape.text.anchor, shape.text.turn);
        let at = |title, a| (title, anchor == a, C::AnchorText(a));
        buttons(
            "Vertical alignment",
            &[
                at("Top", TextAnchor::Top),
                at("Middle", TextAnchor::Middle),
                at("Bottom", TextAnchor::Bottom),
            ],
            &mut top,
        );
        let to = |title, t| (title, turn == t, C::TurnText(t));
        buttons(
            "Text direction",
            &[
                to("Horizontal", TextTurn::None),
                to("Rotate 90°", TextTurn::Right),
                to("Rotate 270°", TextTurn::Left),
            ],
            &mut top,
        );
        let grows = shape.text.grows;
        buttons(
            "Resize shape to fit text",
            &[
                ("On", grows, C::FitToText(true)),
                ("Off", !grows, C::FitToText(false)),
            ],
            &mut top,
        );
    } else {
        buttons(
            "Look",
            &[
                ("Reset Picture", false, C::ResetPictureLook),
                ("Remove Background", false, C::RemoveBackground),
            ],
            &mut top,
        );
    }
    buttons(
        "Description",
        &[("Alt Text...", false, C::Ask(Prompt::AltText))],
        &mut top,
    );
    paint.write_lines(
        (right, top + 22.0),
        270.0,
        muted,
        "Click a number to type an exact value. Changes show at once and can be undone.",
    );
}

impl AppController {
    /// The name in the selection pane.
    pub fn object_name(&self, id: u32) -> String {
        let Some(float) = self.doc.floats.get(&id) else {
            return String::new();
        };
        if !float.name.is_empty() {
            return float.name.clone();
        }
        let kind = match &float.content {
            FloatContent::Image { .. } => "Picture",
            FloatContent::Shape(shape) if shape.canvas => "Canvas",
            FloatContent::Shape(shape) if shape.text_box => "Text Box",
            FloatContent::Shape(shape) => match &shape.geometry {
                kata_model::shape::Geometry::Preset { name, .. } => {
                    return format!("{} {id}", crate::gallery::shape_title(name));
                }
                kata_model::shape::Geometry::Custom(_) => "Graphic",
            },
        };
        format!("{kind} {id}")
    }

    fn pane_list(&self, height: f32) -> PopupList {
        PopupList {
            total: self.doc.floats.len(),
            shown: (((height - PANE_TOP) / PANE_ROW) as usize).max(1),
        }
    }

    pub(crate) fn toggle_crop_tool(&mut self) {
        let is_picture = |o| self.pixels_of(o).is_some();
        if self.cropping {
            self.cropping = false;
            self.status_message = None;
        } else if self.selected_object().is_some_and(is_picture) {
            self.cropping = true;
            self.say("Drag the black marks at the edges, then press Enter");
        } else {
            self.say("Select a picture first");
        }
    }

    pub(crate) fn over_right_pane(&self) -> bool {
        self.hover_pos.0 > self.viewport_width as f32 - crate::widgets::COMMENTS_PANE_W
    }

    pub(crate) fn comments_that_fit(&self) -> usize {
        let chrome = self.chrome();
        let high = self.viewport_height as f32 - chrome.top - chrome.status;
        ((high - 40.0) / 100.0) as usize
    }

    pub(crate) fn scroll_comments(&mut self, steps: i32) {
        let fit = self.comments_that_fit();
        let count = self.doc.comments.len();
        let first = crate::widgets::comment_order(self, fit);
        let shown = count - first.len().min(count);
        let most = count.saturating_sub(fit.max(1));
        let next = shown.saturating_add_signed(steps as isize).min(most);
        self.comments_scroll = Some(next);
    }

    pub(crate) fn scroll_selection_pane(&mut self, steps: i32) {
        let height = self.viewport_height as f32 - 200.0;
        let list = if self.side_pane == Some(crate::side_panes::SidePane::Selection) {
            self.pane_list(height)
        } else {
            self.side_pane_list(height)
        };
        let last = list.total.saturating_sub(list.shown);
        self.pane_scroll = self
            .pane_scroll
            .saturating_add_signed(steps as isize)
            .min(last);
    }

    pub(crate) fn toggle_hidden(&mut self, id: u32) {
        if let Some(mut float) = self.doc.floats.get(&id).cloned() {
            float.hidden = !float.hidden;
            let label = if float.hidden {
                "Hide Object"
            } else {
                "Show Object"
            };
            let ops = vec![crate::object_edit::upsert(float)];
            self.commit_in_place(label, ops, self.doc.selection);
        }
    }

    pub(crate) fn hide_all(&mut self, hidden: bool) {
        let floats = self.doc.floats.values().filter(|f| f.hidden != hidden);
        let ops: Vec<_> = floats
            .map(|f| {
                crate::object_edit::upsert(kata_model::FloatingObject {
                    hidden,
                    ..f.clone()
                })
            })
            .collect();
        if !ops.is_empty() {
            let label = if hidden { "Hide All" } else { "Show All" };
            self.commit_in_place(label, ops, self.doc.selection);
        }
    }

    pub(crate) fn rename_object(&mut self, name: &str) {
        if let Some(mut float) = self
            .selected_float
            .and_then(|id| self.doc.floats.get(&id))
            .cloned()
        {
            float.name = name.to_string();
            let ops = vec![crate::object_edit::upsert(float)];
            self.commit_in_place("Rename Object", ops, self.doc.selection);
        }
    }
}

/// All floating objects, the topmost first.
pub(crate) fn draw_selection_pane(paint: &mut Paint<'_>, ctrl: &AppController, pane: UiRect) {
    let pal = paint.pal;
    paint.fill(pane, 0.0, pal.panel_bg);
    paint.line(
        (pane.x + 0.5, pane.y),
        (pane.x + 0.5, pane.y + pane.h),
        1.0,
        pal.divider,
    );
    paint.hit(pane, WidgetAction::Noop, "");
    paint.write(
        (pane.x + 14.0, pane.y + 24.0),
        13.0,
        true,
        pal.text,
        "Selection",
    );
    let close = UiRect::new(pane.x + pane.w - 28.0, pane.y + 8.0, 20.0, 20.0);
    paint.icon_button(
        close,
        "Close",
        Some(WidgetAction::Word(WordCommand::SelectionPane)),
    );
    paint.write(
        (close.x + 6.0, close.y + 14.5),
        12.0,
        true,
        pal.text_muted,
        "x",
    );

    let left = pane.x + 10.0;
    let any = !ctrl.doc.floats.is_empty();
    let selected = ctrl.selected_floats();
    let on = |command| Some(WidgetAction::Word(command));
    let y = pane.y + 38.0;
    let show = UiRect::new(left, y, 70.0, 24.0);
    paint.button(
        show,
        "Show All",
        false,
        on(WordCommand::HideAll(false)).filter(|_| any),
    );
    let hide = UiRect::new(left + 74.0, y, 70.0, 24.0);
    paint.button(
        hide,
        "Hide All",
        false,
        on(WordCommand::HideAll(true)).filter(|_| any),
    );
    for (n, (order, up, tip)) in [
        (Order::Forward, -1.0, "Bring Forward"),
        (Order::Backward, 1.0, "Send Backward"),
    ]
    .into_iter()
    .enumerate()
    {
        let r = UiRect::new(pane.x + pane.w - 62.0 + 27.0 * n as f32, y, 24.0, 24.0);
        let action = on(WordCommand::Arrange(order)).filter(|_| !selected.is_empty());
        let color = paint.icon_button(r, tip, action);
        paint.arrow((r.x + 12.0, r.y + 12.0), (0.0, up), 6.0, color);
    }
    if !any {
        let hint = "Floating pictures, shapes and text boxes are listed here.";
        paint.write_lines(
            (pane.x + 14.0, pane.y + 90.0),
            pane.w - 28.0,
            pal.text_muted,
            hint,
        );
        return;
    }
    let list = ctrl.pane_list(pane.h);
    let start = ctrl.pane_scroll.min(list.total.saturating_sub(list.shown));
    let mut layers = ctrl.layers();
    layers.reverse();
    let mut y = pane.y + PANE_TOP;
    for id in layers.into_iter().skip(start).take(list.shown) {
        let Some(float) = ctrl.doc.floats.get(&id) else {
            continue;
        };
        let row = UiRect::new(left, y, pane.w - 24.0, PANE_ROW - 2.0);
        if selected.contains(&id) {
            paint.fill(row, 4.0, pal.active_bg);
        } else if paint.over(row) {
            paint.fill(row, 4.0, pal.hover_bg);
        }
        let indent = if float.group.is_some() { 16.0 } else { 0.0 };
        let color = if float.hidden {
            pal.text_muted
        } else {
            pal.text
        };
        let label = UiRect::new(row.x + 8.0 + indent, y, row.w - 44.0 - indent, row.h);
        paint.write_in(label, false, color, &ctrl.object_name(id));
        paint.hit(
            row,
            WidgetAction::PaneSelect(id),
            "Click to select, double-click to rename",
        );
        // An open or a crossed eye
        let eye = UiRect::new(row.x + row.w - 30.0, y, 28.0, row.h);
        let tip = if float.hidden { "Show" } else { "Hide" };
        paint.icon_button(eye, tip, Some(WidgetAction::PaneToggle(id)));
        let (cx, cy) = (eye.x + 14.0, eye.y + 13.0);
        for side in [-1.0, 1.0] {
            let tops = [
                (-8.0, 0.0),
                (-3.5, 4.0 * side),
                (3.5, 4.0 * side),
                (8.0, 0.0),
            ];
            for pair in tops.windows(2) {
                let at = |p: (f32, f32)| (cx + p.0, cy + p.1);
                paint.line(at(pair[0]), at(pair[1]), 1.2, color);
            }
        }
        if float.hidden {
            paint.line((cx - 6.0, cy + 6.0), (cx + 6.0, cy - 6.0), 1.4, color);
        } else {
            paint.fill(UiRect::new(cx - 2.0, cy - 2.0, 4.0, 4.0), 2.0, color);
        }
        y += PANE_ROW;
    }
    let track = UiRect::new(
        pane.x + pane.w - 10.0,
        pane.y + PANE_TOP,
        6.0,
        PANE_ROW * list.shown as f32,
    );
    draw_scroll_mark(paint.cmds, track, list, start, pal);
}
