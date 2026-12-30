use kata_layout::FontId;
use kata_render::UiDrawCmd;

use crate::controller::AppController;
use crate::overlays::{ModalDialogKind, draw_pill_btn, with_caret};
use crate::paint::Paint;
use crate::popups::{BOOKMARK_ROWS, FONT_MANAGER_ROWS, GO_TO_ROWS, draw_scroll_mark};
use crate::theme::WordPalette;
use crate::widgets::{HitTarget, UiRect, WidgetAction};

/// Curated 36-symbol Word `Insert -> Symbol (Ω)` grid.
pub const SYMBOL_PALETTE: [&str; 36] = [
    "©", "®", "™", "§", "¶", "†", "‡", "•", "—", "–", "…", "€", "£", "¥", "¢", "°", "±", "×", "÷",
    "≈", "≠", "≤", "≥", "∞", "√", "∑", "∫", "π", "α", "β", "γ", "Δ", "Ω", "←", "→", "↑",
];

#[allow(clippy::too_many_arguments)]
pub fn draw_extra_modal_content(
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<HitTarget>,
    ctrl: &AppController,
    kind: ModalDialogKind,
    pal: WordPalette,
    f_reg: FontId,
    f_bold: FontId,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    hx: f32,
    hy: f32,
) {
    let bx = x + 18.0;
    let by = y + 54.0;

    match kind {
        ModalDialogKind::GoTo => {
            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 10.0,
                color: pal.text_muted,
                text: format!(
                    "Jump to Page (1..{}) or Paragraph (1..{}):",
                    ctrl.print_pages().pages.len().max(1),
                    ctrl.doc.ordered_paragraph_ids().len().max(1)
                ),
            });
            // Input box
            let ir = UiRect::new(bx, by + 20.0, w - 36.0, 30.0);
            let text = with_caret(&ctrl.dialog_text_input, ctrl);
            draw_input_box(cmds, ir, &text, pal, f_reg);

            // Action buttons: Go To Page | Go To Paragraph
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx, by + 60.0, 128.0, 28.0),
                "Go To Page #",
                true,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::GoToSubmitPage,
            );
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx + 136.0, by + 60.0, 148.0, 28.0),
                "Go To Paragraph #",
                false,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::GoToSubmitParagraph,
            );

            // Quick jump headings & bookmarks
            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 112.0,
                color: pal.text_muted,
                text: "Quick Jump — Headings & Bookmarks".to_string(),
            });
            let mut ry = by + 122.0;
            let headings = ctrl.navigation_headings().into_iter().map(|hdg| {
                let label = format!("H{}: {}", hdg.level + 1, hdg.title);
                (label, WidgetAction::JumpToHeading(hdg.paragraph))
            });
            let bookmarks = ctrl.doc.named_bookmarks().map(|bm| {
                let label = format!("Bookmark: {}", bm.name);
                (label, WidgetAction::BookmarkGoTo(bm.id))
            });
            let track = UiRect::new(bx, ry, w - 26.0, 28.0 * GO_TO_ROWS as f32 - 4.0);
            draw_popup_mark(cmds, ctrl, track, pal);
            let places = headings.chain(bookmarks).skip(ctrl.popup_start());
            for (label, action) in places.take(GO_TO_ROWS) {
                let label: String = label.chars().take(52).collect();
                let r = UiRect::new(bx, ry, w - 36.0, 24.0);
                draw_pill_btn(
                    cmds, hits, r, &label, false, pal, f_reg, f_bold, hx, hy, action,
                );
                ry += 28.0;
            }
        }
        ModalDialogKind::Bookmark => {
            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 10.0,
                color: pal.text_muted,
                text: "Bookmark Name (no spaces):".to_string(),
            });
            let ir = UiRect::new(bx, by + 18.0, w - 134.0, 30.0);
            let text = with_caret(&ctrl.dialog_text_input, ctrl);
            draw_input_box(cmds, ir, &text, pal, f_reg);
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(x + w - 108.0, by + 18.0, 90.0, 30.0),
                "Add",
                true,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::BookmarkAdd,
            );

            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 70.0,
                color: pal.text_muted,
                text: format!(
                    "Document Bookmarks ({})",
                    ctrl.doc.named_bookmarks().count()
                ),
            });
            if ctrl.doc.named_bookmarks().next().is_none() {
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 11.5,
                    x: bx,
                    baseline_y: by + 96.0,
                    color: pal.text_muted,
                    text: "No bookmarks yet. Type a name above and click Add.".to_string(),
                });
            } else {
                let track = UiRect::new(bx, by + 80.0, w - 26.0, 30.0 * BOOKMARK_ROWS as f32 - 6.0);
                draw_popup_mark(cmds, ctrl, track, pal);
                let all = ctrl.doc.named_bookmarks();
                let shown = all.skip(ctrl.popup_start()).take(BOOKMARK_ROWS);
                for (i, bm) in shown.enumerate() {
                    let ry = by + 80.0 + (i as f32) * 30.0;
                    cmds.push(UiDrawCmd::Text {
                        font_id: f_bold,
                        font_size_px: 12.0,
                        x: bx + 6.0,
                        baseline_y: ry + 18.0,
                        color: pal.text,
                        text: bm.name.clone(),
                    });
                    draw_pill_btn(
                        cmds,
                        hits,
                        UiRect::new(x + w - 164.0, ry, 68.0, 24.0),
                        "Go To",
                        false,
                        pal,
                        f_reg,
                        f_bold,
                        hx,
                        hy,
                        WidgetAction::BookmarkGoTo(bm.id),
                    );
                    draw_pill_btn(
                        cmds,
                        hits,
                        UiRect::new(x + w - 90.0, ry, 72.0, 24.0),
                        "Delete",
                        false,
                        pal,
                        f_reg,
                        f_bold,
                        hx,
                        hy,
                        WidgetAction::BookmarkDelete(bm.id),
                    );
                }
            }
        }
        ModalDialogKind::Symbol => {
            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 10.0,
                color: pal.text_muted,
                text: "Click any symbol to insert at the caret:".to_string(),
            });
            for (idx, sym) in SYMBOL_PALETTE.iter().enumerate() {
                let col = idx % 9;
                let row = idx / 9;
                let r = UiRect::new(
                    bx + (col as f32) * 46.0,
                    by + 24.0 + (row as f32) * 46.0,
                    40.0,
                    40.0,
                );
                let hov = r.contains(hx, hy);
                cmds.push(UiDrawCmd::FillRoundedRect {
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                    radius: 5.0,
                    color: if hov { pal.active_bg } else { pal.input_bg },
                });
                cmds.push(UiDrawCmd::StrokeRoundedRect {
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                    radius: 5.0,
                    width: 1.0,
                    color: if hov { pal.accent } else { pal.border },
                });
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 18.0,
                    x: r.x + 12.0,
                    baseline_y: r.y + 27.0,
                    color: if hov { pal.accent } else { pal.text },
                    text: (*sym).to_string(),
                });
                hits.push(HitTarget {
                    rect: r,
                    action: WidgetAction::InsertSymbol((*sym).to_string()),
                    tooltip: "Insert symbol",
                });
            }
        }
        ModalDialogKind::FormatObject => {
            let mut paint = Paint {
                cmds,
                hits,
                fonts: ctrl.fonts(),
                pal,
                regular: f_reg,
                bold: f_bold,
                pointer: (hx, hy),
                caret: false,
            };
            crate::object_panels::draw_format_object(&mut paint, ctrl, bx, by);
        }
        ModalDialogKind::SaveChanges => {
            let doc_name = ctrl.display_document_title();
            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 13.0,
                x: bx,
                baseline_y: by + 18.0,
                color: pal.text,
                text: format!("Save changes to {doc_name}?"),
            });
            cmds.push(UiDrawCmd::Text {
                font_id: f_reg,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 44.0,
                color: pal.text_muted,
                text: "Your unsaved edits will be lost if you continue without saving.".to_string(),
            });

            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx, by + 78.0, 108.0, 30.0),
                if ctrl.current_file.is_some() {
                    "Save"
                } else {
                    "Save As..."
                },
                true,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::SaveChangesConfirmSave,
            );
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx + 118.0, by + 78.0, 114.0, 30.0),
                "Don't Save",
                false,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::SaveChangesDiscard,
            );
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx + 242.0, by + 78.0, 90.0, 30.0),
                "Cancel",
                false,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::SaveChangesCancel,
            );
        }
        ModalDialogKind::Problem => {
            let mut paint = Paint {
                cmds,
                hits,
                fonts: ctrl.fonts(),
                pal,
                regular: f_reg,
                bold: f_bold,
                pointer: (hx, hy),
                caret: false,
            };
            paint.write_lines((bx, by + 12.0), w - 36.0, pal.text, &ctrl.problem);
            let ok = UiRect::new(x + w - 110.0, y + h - 44.0, 92.0, 30.0);
            paint.button(ok, "OK", true, Some(WidgetAction::CloseModalDialog));
        }
        ModalDialogKind::FilePassword => {
            let file = ctrl.locked_file.as_ref();
            let name = file
                .and_then(|f| f.path.file_name())
                .map(|n| n.to_string_lossy().into_owned());
            let question = if file.is_some_and(|f| f.refused) {
                "That password did not work. Please try again:".to_string()
            } else {
                format!(
                    "Enter the password to open {}:",
                    name.unwrap_or_else(|| "this file".into())
                )
            };
            cmds.push(UiDrawCmd::Text {
                font_id: f_reg,
                font_size_px: 12.5,
                x: bx,
                baseline_y: by + 14.0,
                color: pal.text,
                text: question,
            });
            let hidden = "\u{2022}".repeat(ctrl.dialog_text_input.chars().count());
            let ir = UiRect::new(bx, by + 28.0, w - 36.0, 30.0);
            let hidden = with_caret(&hidden, ctrl);
            draw_input_box(cmds, ir, &hidden, pal, f_reg);
            for (n, (label, action)) in [
                ("Open", WidgetAction::UnlockFile),
                ("Cancel", WidgetAction::CloseModalDialog),
            ]
            .into_iter()
            .enumerate()
            {
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + 118.0 * n as f32, by + 78.0, 108.0, 30.0),
                    label,
                    n == 0,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    action,
                );
            }
        }
        ModalDialogKind::FontManager => {
            use kata_layout::kata_font_cache_dir;

            // Top action button: 1-click download of entire Default Global Pack
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx, by, 322.0, 28.0),
                "Download Default Global Pack (Office + Arabic + CJK)",
                true,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::FontDownloadDefaultPack,
            );

            // Filter tabs
            let filters = [
                (0_u8, "All"),
                (1, "Office"),
                (2, "Arabic"),
                (3, "CJK"),
                (4, "Global"),
            ];
            for (i, (fid, lbl)) in filters.into_iter().enumerate() {
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + (i as f32) * 74.0, by + 36.0, 68.0, 24.0),
                    lbl,
                    ctrl.font_manager_filter == fid,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::FontManagerFilter(fid),
                );
            }

            // Filtered catalog list
            let filtered = ctrl.font_manager_entries();
            let start = ctrl.popup_start();
            let list_y = by + 70.0;

            let track = UiRect::new(bx, list_y, w - 26.0, 32.0 * FONT_MANAGER_ROWS as f32 - 4.0);
            draw_popup_mark(cmds, ctrl, track, pal);
            let shown = filtered.iter().skip(start).take(FONT_MANAGER_ROWS);
            for (vi, entry) in shown.enumerate() {
                let ry = list_y + (vi as f32) * 32.0;
                let row_r = UiRect::new(bx, ry, w - 62.0, 28.0);
                cmds.push(UiDrawCmd::FillRoundedRect {
                    x: row_r.x,
                    y: row_r.y,
                    w: row_r.w,
                    h: row_r.h,
                    radius: 4.0,
                    color: if row_r.contains(hx, hy) {
                        pal.hover_bg
                    } else {
                        pal.panel_bg
                    },
                });
                cmds.push(UiDrawCmd::Text {
                    font_id: f_bold,
                    font_size_px: 11.5,
                    x: row_r.x + 8.0,
                    baseline_y: row_r.y + 18.0,
                    color: pal.text,
                    text: entry.family.to_string(),
                });
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 10.5,
                    x: row_r.x + 152.0,
                    baseline_y: row_r.y + 18.0,
                    color: pal.text_muted,
                    text: format!("{} ({})", entry.description, entry.license),
                });

                let installed = ctrl.fonts().has_family(entry.family);
                let downloading = ctrl.fonts_downloading.contains(entry.id);
                let btn_r = UiRect::new(row_r.x + row_r.w - 88.0, row_r.y + 3.0, 82.0, 22.0);
                if installed {
                    draw_pill_btn(
                        cmds,
                        hits,
                        btn_r,
                        "Installed",
                        true,
                        pal,
                        f_reg,
                        f_bold,
                        hx,
                        hy,
                        WidgetAction::SetFontFamily(entry.family.to_string()),
                    );
                } else if downloading {
                    cmds.push(UiDrawCmd::Text {
                        font_id: f_bold,
                        font_size_px: 10.0,
                        x: btn_r.x + 6.0,
                        baseline_y: btn_r.y + 15.0,
                        color: pal.accent,
                        text: "Loading...".to_string(),
                    });
                } else {
                    draw_pill_btn(
                        cmds,
                        hits,
                        btn_r,
                        "Download",
                        false,
                        pal,
                        f_reg,
                        f_bold,
                        hx,
                        hy,
                        WidgetAction::FontDownloadOne(entry.id.to_string()),
                    );
                }
            }

            let cache_str = kata_font_cache_dir().display().to_string();
            cmds.push(UiDrawCmd::Text {
                font_id: f_reg,
                font_size_px: 10.0,
                x: bx,
                baseline_y: y + h - 22.0,
                color: pal.text_muted,
                text: format!("Cache: {cache_str}"),
            });
        }
        _ => {}
    }
}

/// Shows how far the list of the dialog is scrolled.
fn draw_popup_mark(
    cmds: &mut Vec<UiDrawCmd>,
    ctrl: &AppController,
    track: UiRect,
    pal: WordPalette,
) {
    if let Some(list) = ctrl.popup_list() {
        draw_scroll_mark(cmds, track, list, ctrl.popup_start(), pal);
    }
}

fn draw_input_box(
    cmds: &mut Vec<UiDrawCmd>,
    r: UiRect,
    value: &str,
    pal: WordPalette,
    f_reg: FontId,
) {
    cmds.push(UiDrawCmd::FillRoundedRect {
        x: r.x,
        y: r.y,
        w: r.w,
        h: r.h,
        radius: 4.0,
        color: pal.input_bg,
    });
    cmds.push(UiDrawCmd::StrokeRoundedRect {
        x: r.x,
        y: r.y,
        w: r.w,
        h: r.h,
        radius: 4.0,
        width: 1.5,
        color: pal.accent,
    });
    cmds.push(UiDrawCmd::Text {
        font_id: f_reg,
        font_size_px: 12.0,
        x: r.x + 10.0,
        baseline_y: r.y + 19.5,
        color: pal.text,
        text: value.to_string(),
    });
}
