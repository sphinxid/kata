//! The panes at the right edge for styles and for copied pieces.

use kata_model::{ParagraphProps, RunProps, StyleKind};
use kata_primitives::Color;
use kata_render::UiDrawCmd;

use crate::commands::WordCommand;
use crate::controller::{AppController, RibbonCommand};
use crate::forms::FormKind;
use crate::object_panels::draw_selection_pane;
use crate::paint::Paint;
use crate::popups::{PopupList, draw_scroll_mark};
use crate::widgets::{UiRect, WidgetAction};

pub use crate::review_panes::CheckKind;

/// Copied pieces that are kept, as in Word.
const CLIPS: usize = 24;
const TOP: f32 = 74.0;
const BOTTOM: f32 = 76.0;
const STYLE_ROW: f32 = 28.0;
const CLIP_ROW: f32 = 52.0;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SidePane {
    Selection,
    Styles,
    Clipboard,
    /// Tracked changes
    Changes,
    Checks(CheckKind),
    /// The way through a mail merge
    MergeSteps,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaneAction {
    Close,
    ApplyStyle(String),
    ModifyStyle(String),
    ShowAllStyles,
    PasteClip(usize),
    RemoveClip(usize),
    PasteAllClips,
    ClearClips,
    ClearFormats,
    GoToRow(usize),
    SettleRow(usize, bool),
    MergeStep(usize),
}

pub(crate) fn act(action: PaneAction) -> WidgetAction {
    WidgetAction::Pane(Box::new(action))
}

impl AppController {
    pub(crate) fn toggle_side_pane(&mut self, pane: SidePane) {
        self.side_pane = (self.side_pane != Some(pane)).then_some(pane);
        self.show_comments_pane = false;
        self.pane_scroll = 0;
    }

    pub(crate) fn side_pane_list(&self, height: f32) -> PopupList {
        if let Some(pane @ (SidePane::Changes | SidePane::Checks(_))) = self.side_pane {
            return self.review_pane_list(pane, height);
        }
        let (total, row) = match self.side_pane {
            Some(SidePane::Styles) => (self.style_list(self.all_styles_in_pane).len(), STYLE_ROW),
            Some(SidePane::MergeSteps) => (0, STYLE_ROW),
            _ => (self.clips.len(), CLIP_ROW),
        };
        PopupList {
            total,
            shown: (((height - TOP - BOTTOM) / row) as usize).max(1),
        }
    }

    /// Remembers what was copied, the newest first.
    pub(crate) fn keep_clip(&mut self, bundle: &kata_io::ClipboardBundle) {
        self.clips.retain(|c| c != bundle);
        self.clips.insert(0, bundle.clone());
        self.clips.truncate(CLIPS);
    }

    pub(crate) fn pane_action(&mut self, action: PaneAction) {
        match action {
            PaneAction::Close => self.side_pane = None,
            PaneAction::ApplyStyle(id) => self.apply_style(&id),
            PaneAction::ModifyStyle(id) => {
                self.style_target = Some(id);
                self.open_form(FormKind::ModifyStyle);
            }
            PaneAction::ShowAllStyles => {
                self.all_styles_in_pane = !self.all_styles_in_pane;
                self.pane_scroll = 0;
            }
            PaneAction::PasteClip(n) => {
                if let Some(clip) = self.clips.get(n).cloned() {
                    self.paste_bundle(&clip, kata_io::PasteMode::KeepSource);
                }
            }
            PaneAction::RemoveClip(n) => {
                if n < self.clips.len() {
                    self.clips.remove(n);
                }
            }
            PaneAction::PasteAllClips => {
                // In the order in which they were copied.
                for clip in self.clips.clone().iter().rev() {
                    self.paste_bundle(clip, kata_io::PasteMode::KeepSource);
                }
            }
            PaneAction::ClearClips => self.clips.clear(),
            PaneAction::MergeStep(n) => self.go_to_merge_step(n),
            PaneAction::GoToRow(n) => self.go_to_pane_row(n),
            PaneAction::SettleRow(n, accept) => self.settle_pane_row(n, accept),
            PaneAction::ClearFormats => {
                self.apply_style("Normal");
                self.handle_ribbon_command(RibbonCommand::ClearDirectCharFormat);
            }
        }
    }
}

pub(crate) fn draw_side_pane(paint: &mut Paint<'_>, ctrl: &AppController, pane: UiRect) {
    let which = match ctrl.side_pane {
        Some(SidePane::Selection) => return draw_selection_pane(paint, ctrl, pane),
        Some(which) => which,
        None => return,
    };
    let pal = paint.pal;
    paint.fill(pane, 0.0, pal.panel_bg);
    let edge = pane.x + 0.5;
    paint.line((edge, pane.y), (edge, pane.y + pane.h), 1.0, pal.divider);
    paint.hit(pane, WidgetAction::Noop, "");
    let title = match which {
        SidePane::Styles => "Styles",
        SidePane::Changes => "Revisions",
        SidePane::MergeSteps => "Mail Merge",
        SidePane::Checks(CheckKind::Accessibility) => "Accessibility",
        SidePane::Checks(CheckKind::Compatibility) => "Compatibility",
        _ => "Clipboard",
    };
    paint.write((pane.x + 14.0, pane.y + 24.0), 13.0, true, pal.text, title);
    let close = UiRect::new(pane.x + pane.w - 28.0, pane.y + 8.0, 20.0, 20.0);
    paint.icon_button(close, "Close", Some(act(PaneAction::Close)));
    let muted = pal.text_muted;
    paint.write((close.x + 6.0, close.y + 14.5), 12.0, true, muted, "x");

    if which == SidePane::MergeSteps {
        return crate::merge_steps::draw_merge_steps(paint, ctrl, pane);
    }
    if matches!(which, SidePane::Changes | SidePane::Checks(_)) {
        return crate::review_panes::draw_review_pane(paint, ctrl, pane, which);
    }

    let left = pane.x + 10.0;
    let room = pane.w - 24.0;
    let half = (room - 6.0) / 2.0;
    let top = UiRect::new(left, pane.y + 38.0, half, 24.0);
    let next = UiRect::new(left + half + 6.0, top.y, half, 24.0);
    let list = ctrl.side_pane_list(pane.h);
    let start = ctrl.pane_scroll.min(list.last_start());
    let mut y = pane.y + TOP;
    if which == SidePane::Styles {
        paint.button(top, "Clear All", false, Some(act(PaneAction::ClearFormats)));
        let label = if ctrl.all_styles_in_pane {
            "Recommended"
        } else {
            "All Styles"
        };
        paint.button(next, label, false, Some(act(PaneAction::ShowAllStyles)));
        let here = ctrl.style_here();
        let styles = ctrl.style_list(ctrl.all_styles_in_pane);
        for (id, name) in styles.into_iter().skip(start).take(list.shown) {
            let row = UiRect::new(left, y, room, STYLE_ROW - 2.0);
            if id == here {
                paint.fill(row, 4.0, pal.active_bg);
            } else if paint.over(row) {
                paint.fill(row, 4.0, pal.hover_bg);
            }
            let style = &ctrl.doc.styles.styles[&id];
            let is_text = style.kind == StyleKind::Character;
            let of = |style_id| ParagraphProps {
                style_id,
                ..ParagraphProps::default()
            };
            let own = RunProps {
                char_style: is_text.then(|| id.clone()),
                ..RunProps::default()
            };
            let ppr = of((!is_text).then(|| id.clone()));
            let theme = &ctrl.doc.theme;
            let look = ctrl.doc.styles.resolve_run_props(&ppr, &own, None, theme);
            let font = paint
                .fonts
                .resolve_font(&look.font_family, look.bold, look.italic);
            let size = (f32::from(look.size.0) * 0.5).clamp(11.0, 16.0);
            // White text would not be seen here.
            let pale = u32::from(look.color.r) + u32::from(look.color.g) + u32::from(look.color.b);
            let color = if look.color == Color::BLACK || pale > 600 {
                pal.text
            } else {
                look.color
            };
            paint.cmds.push(UiDrawCmd::PushClip {
                x: row.x,
                y: row.y,
                w: row.w - 50.0,
                h: row.h,
            });
            paint.cmds.push(UiDrawCmd::Text {
                font_id: font,
                font_size_px: size,
                x: row.x + 8.0,
                baseline_y: row.y + 18.0,
                color,
                text: name,
            });
            paint.cmds.push(UiDrawCmd::PopClip);
            paint.hit(row, act(PaneAction::ApplyStyle(id.clone())), "");
            let mark = if is_text { "a" } else { "\u{b6}" };
            paint.write(
                (row.x + row.w - 44.0, row.y + 17.0),
                11.0,
                false,
                muted,
                mark,
            );
            let more = UiRect::new(row.x + row.w - 28.0, row.y + 2.0, 24.0, 22.0);
            let color = paint.icon_button(more, "Modify", Some(act(PaneAction::ModifyStyle(id))));
            paint.arrow((more.x + 12.0, more.y + 11.0), (0.0, 1.0), 5.0, color);
            y += STYLE_ROW;
        }
        let form = |kind| Some(WidgetAction::Word(WordCommand::Form(kind)));
        let y = pane.y + pane.h - 64.0;
        let at =
            |n: f32, row: f32| UiRect::new(left + n * (half + 6.0), y + row * 30.0, half, 25.0);
        paint.button(
            at(0.0, 0.0),
            "New Style...",
            false,
            form(FormKind::NewStyle),
        );
        paint.button(
            at(1.0, 0.0),
            "Inspector...",
            false,
            form(FormKind::StyleInspector),
        );
        paint.button(
            at(0.0, 1.0),
            "Manage...",
            false,
            form(FormKind::ManageStyles),
        );
        paint.button(at(1.0, 1.0), "Apply...", false, form(FormKind::ApplyStyles));
    } else {
        let any = !ctrl.clips.is_empty();
        let all = any.then(|| act(PaneAction::PasteAllClips));
        paint.button(top, "Paste All", false, all);
        let clear = any.then(|| act(PaneAction::ClearClips));
        paint.button(next, "Clear All", false, clear);
        if !any {
            let hint = "What you copy or cut shows here. Click an entry to paste it.";
            paint.write_lines((left + 4.0, y + 16.0), room - 8.0, muted, hint);
        }
        for (n, clip) in ctrl.clips.iter().enumerate().skip(start).take(list.shown) {
            let row = UiRect::new(left, y, room, CLIP_ROW - 4.0);
            let fill = if paint.over(row) {
                pal.hover_bg
            } else {
                pal.ribbon_card_bg
            };
            paint.fill(row, 4.0, fill);
            paint.outline(row, 4.0, 1.0, pal.divider);
            let mut lines = clip.plain_text.lines().filter(|l| !l.trim().is_empty());
            for (k, line) in lines.by_ref().take(2).enumerate() {
                let text = paint.fitted(line.trim(), row.w - 44.0, 11.5, false);
                let at = (row.x + 8.0, row.y + 18.0 + 17.0 * k as f32);
                paint.write(at, 11.5, false, pal.text, &text);
            }
            if clip.plain_text.trim().is_empty() {
                paint.write((row.x + 8.0, row.y + 18.0), 11.5, false, muted, "(picture)");
            }
            paint.hit(row, act(PaneAction::PasteClip(n)), "Click to paste");
            let r = UiRect::new(row.x + row.w - 26.0, row.y + 4.0, 20.0, 20.0);
            paint.icon_button(r, "Remove", Some(act(PaneAction::RemoveClip(n))));
            paint.write((r.x + 6.0, r.y + 14.5), 12.0, false, muted, "x");
            y += CLIP_ROW;
        }
    }
    let row = if which == SidePane::Styles {
        STYLE_ROW
    } else {
        CLIP_ROW
    };
    let height = row * list.shown as f32;
    let track = UiRect::new(pane.x + pane.w - 9.0, pane.y + TOP, 6.0, height);
    draw_scroll_mark(paint.cmds, track, list, start, pal);
}
