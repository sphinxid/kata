//! Draws the parts that the file browser and the Print page are made of.

use kata_layout::{FontDatabase, FontId};
use kata_primitives::{Color, HalfPt};
use kata_render::UiDrawCmd;

use crate::text_field::{FieldId, TextField};
use crate::theme::{IconKind, WordPalette, draw_icon};
use crate::widgets::{HitTarget, UiRect, WidgetAction};

/// Size of the text in fields, lists and buttons.
pub(crate) const TEXT: f32 = 12.0;

/// One entry of an open drop-down list.
pub(crate) struct Choice {
    pub label: String,
    pub chosen: bool,
    pub action: WidgetAction,
}

pub(crate) struct Paint<'a> {
    pub cmds: &'a mut Vec<UiDrawCmd>,
    pub hits: &'a mut Vec<HitTarget>,
    pub fonts: &'a FontDatabase,
    pub pal: WordPalette,
    pub regular: FontId,
    pub bold: FontId,
    pub pointer: (f32, f32),
    /// Whether a blinking cursor shows at the moment.
    pub caret: bool,
}

pub(crate) fn width(fonts: &FontDatabase, font: FontId, size: f32, text: &str) -> f32 {
    let half_pt = HalfPt((size * 1.5).round().max(2.0) as u16);
    text.chars()
        .map(|ch| {
            let (_, _, advance) = fonts.measure_char_with_fallback(font, false, false, half_pt, ch);
            advance.to_px_f32(96.0)
        })
        .sum()
}

impl Paint<'_> {
    pub fn over(&self, r: UiRect) -> bool {
        r.contains(self.pointer.0, self.pointer.1)
    }

    pub fn fill(&mut self, r: UiRect, radius: f32, color: Color) {
        self.cmds.push(UiDrawCmd::FillRoundedRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius,
            color,
        });
    }

    /// From left to right or from top to bottom; stops are at thousandths.
    pub fn gradient(&mut self, r: UiRect, down: bool, stops: Vec<(u16, Color)>) {
        use kata_layout::{DrawCommand, PathOp};
        let at = |x: f32, y: f32| [(x * 9_525.0) as i32, (y * 9_525.0) as i32];
        let to = if down { at(0.0, r.h) } else { at(r.w, 0.0) };
        self.cmds.push(UiDrawCmd::Drawing {
            x: r.x,
            y: r.y,
            dpi: 96.0,
            commands: vec![DrawCommand::DrawPath {
                path: vec![
                    PathOp::Move([0, 0]),
                    PathOp::Line(at(r.w, 0.0)),
                    PathOp::Line(at(r.w, r.h)),
                    PathOp::Line(at(0.0, r.h)),
                    PathOp::Close,
                ],
                paint: kata_layout::Paint::Linear {
                    from: [0, 0],
                    to,
                    stops,
                },
                stroke: None,
            }],
        });
    }

    pub fn outline(&mut self, r: UiRect, radius: f32, width: f32, color: Color) {
        self.cmds.push(UiDrawCmd::StrokeRoundedRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius,
            width,
            color,
        });
    }

    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), width: f32, color: Color) {
        self.cmds.push(UiDrawCmd::StrokeLine {
            x0: from.0,
            y0: from.1,
            x1: to.0,
            y1: to.1,
            width,
            color,
        });
    }

    pub fn write(&mut self, at: (f32, f32), size: f32, bold: bool, color: Color, text: &str) {
        self.cmds.push(UiDrawCmd::Text {
            font_id: if bold { self.bold } else { self.regular },
            font_size_px: size,
            x: at.0,
            baseline_y: at.1,
            color,
            text: text.to_string(),
        });
    }

    pub fn width(&self, text: &str, size: f32, bold: bool) -> f32 {
        let font = if bold { self.bold } else { self.regular };
        width(self.fonts, font, size, text)
    }

    /// The text, or its start and `…` if there is not enough room.
    pub fn fitted(&self, text: &str, room: f32, size: f32, bold: bool) -> String {
        if self.width(text, size, bold) <= room {
            return text.to_string();
        }
        let room = room - self.width("\u{2026}", size, bold);
        let mut used = 0.0;
        let mut short = String::new();
        for c in text.chars() {
            used += self.width(c.encode_utf8(&mut [0; 4]), size, bold);
            if used > room {
                break;
            }
            short.push(c);
        }
        short.push('\u{2026}');
        short
    }

    /// Writes into a box, vertically centred and shortened to its width.
    pub fn write_in(&mut self, r: UiRect, bold: bool, color: Color, text: &str) {
        let text = self.fitted(text, r.w, TEXT, bold);
        let baseline = r.y + r.h * 0.5 + TEXT * 0.36;
        self.write((r.x, baseline), TEXT, bold, color, &text);
    }

    /// Writes one or more lines, broken between words. Returns the baseline after the last one.
    pub fn write_lines(&mut self, at: (f32, f32), room: f32, color: Color, text: &str) -> f32 {
        let mut y = at.1;
        let mut line = String::new();
        for word in text.split_whitespace() {
            let longer = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && self.width(&longer, TEXT, false) > room {
                self.write((at.0, y), TEXT, false, color, &line);
                y += 18.0;
                line = word.to_string();
            } else {
                line = longer;
            }
        }
        if !line.is_empty() {
            let line = self.fitted(&line, room, TEXT, false);
            self.write((at.0, y), TEXT, false, color, &line);
            y += 18.0;
        }
        y
    }

    pub fn icon(&mut self, icon: IconKind, center: (f32, f32), size: f32, color: Color) {
        let accent = self.pal.accent;
        draw_icon(self.cmds, icon, center.0, center.1, size, color, accent);
    }

    pub fn hit(&mut self, rect: UiRect, action: WidgetAction, tooltip: &'static str) {
        self.hits.push(HitTarget {
            rect,
            action,
            tooltip,
        });
    }

    /// Dims everything drawn so far and keeps clicks away from it.
    pub fn dim(&mut self, view: UiRect) {
        self.fill(view, 0.0, Color::rgba(0, 0, 0, 96));
        self.hit(view, WidgetAction::Noop, "");
    }

    /// A window with a title bar.
    pub fn window(&mut self, r: UiRect, title: &str, close: WidgetAction) {
        let pal = self.pal;
        let shadow = UiRect::new(r.x + 3.0, r.y + 6.0, r.w, r.h);
        self.fill(shadow, 9.0, Color::rgba(0, 0, 0, 60));
        self.fill(r, 8.0, pal.ribbon_card_bg);
        self.outline(r, 8.0, 1.0, pal.border);
        self.hit(r, WidgetAction::Noop, "");
        self.write((r.x + 18.0, r.y + 26.0), 14.0, true, pal.text, title);
        let button = UiRect::new(r.x + r.w - 38.0, r.y + 8.0, 26.0, 26.0);
        if self.over(button) {
            self.fill(button, 4.0, pal.hover_bg);
        }
        let (x, y) = (button.x + 13.0, button.y + 13.0);
        for turn in [-1.0, 1.0] {
            let (from, to) = ((x - 4.5, y - 4.5 * turn), (x + 4.5, y + 4.5 * turn));
            self.line(from, to, 1.4, pal.text_muted);
        }
        self.hit(button, close, "Cancel (Esc)");
    }

    /// A push button. Without an action it is greyed out.
    pub fn button(&mut self, r: UiRect, label: &str, main: bool, action: Option<WidgetAction>) {
        let pal = self.pal;
        let hover = self.over(r) && action.is_some();
        let (background, text) = match (main, action.is_some()) {
            (true, true) if hover => (pal.accent_hover, Color::WHITE),
            (true, true) => (pal.accent, Color::WHITE),
            (false, true) if hover => (pal.hover_bg, pal.text),
            (false, true) => (pal.input_bg, pal.text),
            (_, false) => (pal.chrome_bg, pal.text_muted),
        };
        self.fill(r, 4.0, background);
        if !main || action.is_none() {
            self.outline(r, 4.0, 1.0, pal.border);
        }
        let label = self.fitted(label, r.w - 8.0, TEXT, main);
        let w = self.width(&label, TEXT, main);
        let at = (r.x + (r.w - w) * 0.5, r.y + r.h * 0.5 + TEXT * 0.36);
        self.write(at, TEXT, main, text, &label);
        if let Some(action) = action {
            self.hit(r, action, "");
        }
    }

    /// A square button with an icon only.
    pub fn icon_button(
        &mut self,
        r: UiRect,
        tooltip: &'static str,
        action: Option<WidgetAction>,
    ) -> Color {
        let pal = self.pal;
        let Some(action) = action else {
            return pal.border;
        };
        if self.over(r) {
            self.fill(r, 4.0, pal.hover_bg);
        }
        self.hit(r, action, tooltip);
        pal.text
    }

    /// An arrow head pointing left, right, up or down.
    pub fn arrow(&mut self, center: (f32, f32), direction: (f32, f32), size: f32, color: Color) {
        let (dx, dy) = (direction.0 * size * 0.5, direction.1 * size * 0.5);
        let tip = (center.0 + dx, center.1 + dy);
        for side in [-1.0, 1.0] {
            let end = (
                center.0 - dx + dy * side * 2.0,
                center.1 - dy + dx * side * 2.0,
            );
            self.line(end, tip, 1.5, color);
        }
    }

    /// A text field. When it has the focus it shows the selection and a blinking cursor.
    pub fn field(&mut self, r: UiRect, id: FieldId, field: &TextField, focused: bool) {
        const EDGE: f32 = 8.0;
        let pal = self.pal;
        self.fill(r, 4.0, pal.input_bg);
        let (thick, color) = if focused {
            (2.0, pal.accent)
        } else {
            (1.0, pal.border)
        };
        self.outline(r, 4.0, thick, color);
        let room = r.w - 2.0 * EDGE;
        let offset = |p: &Self, at: usize| p.width(&field.text()[..at], TEXT, false);
        // Long text moves to the left, so that the cursor always shows.
        let cursor = offset(self, field.cursor());
        let start = r.x + EDGE
            - if focused {
                (cursor - room).max(0.0)
            } else {
                0.0
            };
        self.cmds.push(UiDrawCmd::PushClip {
            x: r.x + EDGE - 2.0,
            y: r.y + 2.0,
            w: room + 5.0,
            h: r.h - 4.0,
        });
        let middle = r.y + r.h * 0.5;
        let selected = field.selection();
        if focused && !selected.is_empty() {
            let (from, to) = (offset(self, selected.start), offset(self, selected.end));
            let mark = UiRect::new(start + from, middle - 9.0, to - from, 18.0);
            self.fill(mark, 1.0, pal.selection_bg);
        }
        let baseline = middle + TEXT * 0.36;
        self.write((start, baseline), TEXT, false, pal.text, field.text());
        if focused && self.caret {
            let bar = UiRect::new(start + cursor, middle - 9.0, 1.5, 18.0);
            self.fill(bar, 0.0, pal.text);
        }
        self.cmds.push(UiDrawCmd::PopClip);
        self.hit(r, WidgetAction::ClickField { id, text_x: start }, "");
    }

    /// A closed drop-down list that shows the current choice.
    pub fn drop_down(&mut self, r: UiRect, label: &str, focused: bool, action: WidgetAction) {
        let pal = self.pal;
        let hover = self.over(r);
        self.fill(r, 4.0, if hover { pal.hover_bg } else { pal.input_bg });
        let (thick, color) = if focused {
            (2.0, pal.accent)
        } else {
            (1.0, pal.border)
        };
        self.outline(r, 4.0, thick, color);
        let text = UiRect::new(r.x + 8.0, r.y, r.w - 34.0, r.h);
        self.write_in(text, false, pal.text, label);
        let arrow = (r.x + r.w - 15.0, r.y + r.h * 0.5);
        self.arrow(arrow, (0.0, 1.0), 5.0, pal.text_muted);
        self.hit(r, action, "");
    }

    /// The entries of an open drop-down list below its box, or above it if there is more room.
    pub fn open_list(
        &mut self,
        view: UiRect,
        anchor: UiRect,
        close: WidgetAction,
        choices: Vec<Choice>,
    ) -> UiRect {
        const ROW: f32 = 28.0;
        let pal = self.pal;
        self.hit(view, close, "");
        let h = ROW * choices.len() as f32 + 8.0;
        let below = anchor.y + anchor.h + 2.0;
        let y = if below + h > view.y + view.h - 4.0 {
            (anchor.y - h - 2.0).max(view.y + 2.0)
        } else {
            below
        };
        let r = UiRect::new(anchor.x, y, anchor.w, h);
        let shadow = UiRect::new(r.x + 1.0, r.y + 3.0, r.w, r.h);
        self.fill(shadow, 5.0, Color::rgba(0, 0, 0, 50));
        self.fill(r, 4.0, pal.ribbon_card_bg);
        self.outline(r, 4.0, 1.0, pal.border);
        for (n, choice) in choices.into_iter().enumerate() {
            let row = UiRect::new(r.x + 4.0, r.y + 4.0 + ROW * n as f32, r.w - 8.0, ROW);
            if self.over(row) {
                self.fill(row, 3.0, pal.hover_bg);
            } else if choice.chosen {
                self.fill(row, 3.0, pal.active_bg);
            }
            let text = UiRect::new(row.x + 8.0, row.y, row.w - 16.0, row.h);
            self.write_in(text, choice.chosen, pal.text, &choice.label);
            self.hit(row, choice.action, "");
        }
        r
    }

    pub fn check_box(
        &mut self,
        at: (f32, f32),
        label: &str,
        on: bool,
        action: Option<WidgetAction>,
    ) {
        let pal = self.pal;
        let square = UiRect::new(at.0, at.1, 16.0, 16.0);
        let enabled = action.is_some();
        if on {
            let color = if enabled { pal.accent } else { pal.border };
            self.fill(square, 3.0, color);
            let (x, y) = (square.x, square.y);
            self.line((x + 3.5, y + 8.5), (x + 6.8, y + 11.8), 1.8, Color::WHITE);
            self.line((x + 6.8, y + 11.8), (x + 12.5, y + 4.8), 1.8, Color::WHITE);
        } else {
            self.fill(square, 3.0, pal.input_bg);
            self.outline(square, 3.0, 1.0, pal.text_muted);
        }
        let color = if enabled { pal.text } else { pal.text_muted };
        self.write((at.0 + 24.0, at.1 + 12.5), TEXT, false, color, label);
        if let Some(action) = action {
            let w = 28.0 + self.width(label, TEXT, false);
            self.hit(UiRect::new(at.0, at.1 - 3.0, w, 22.0), action, "");
        }
    }
}
