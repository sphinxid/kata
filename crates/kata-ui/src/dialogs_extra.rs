use kata_layout::FontId;
use kata_model::{
    Alignment, BorderStyle, CellMargins, CellVerticalAlign, TabAlignment, TabLeader, TableAutoFit,
};
use kata_primitives::{Color, HalfPt, Twip};
use kata_render::UiDrawCmd;

use crate::controller::AppController;
use crate::overlays::{ModalDialogKind, draw_pill_btn, with_caret};
use crate::paint::Paint;
use crate::popups::{BOOKMARK_ROWS, FONT_MANAGER_ROWS, GO_TO_ROWS, TAB_ROWS, draw_scroll_mark};
use crate::theme::WordPalette;
use crate::widgets::{BorderPreset, HitTarget, UiRect, WidgetAction};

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
                    ctrl.layout.pages.len().max(1),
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
            let bookmarks = ctrl.doc.bookmarks.values().map(|bm| {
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
        ModalDialogKind::Tabs => {
            let head = ctrl.doc.selection.head.paragraph;
            let tabs = ctrl
                .doc
                .resolve_paragraph_props(head)
                .map(|p| p.tabs)
                .unwrap_or_default();

            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 10.0,
                color: pal.text_muted,
                text: "Tab Stop Position".to_string(),
            });
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx, by + 18.0, 44.0, 26.0),
                "-0.25",
                false,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::TabsPosDelta(Twip(-360)),
            );
            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 13.0,
                x: bx + 54.0,
                baseline_y: by + 35.0,
                color: pal.accent,
                text: format!("{:.2} in", ctrl.tabs_pos_twips as f32 / 1440.0),
            });
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx + 118.0, by + 18.0, 44.0, 26.0),
                "+0.25",
                false,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::TabsPosDelta(Twip(360)),
            );
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx + 180.0, by + 18.0, 108.0, 26.0),
                "Set Tab Stop",
                true,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::TabsAdd,
            );
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx + 296.0, by + 18.0, 88.0, 26.0),
                "Clear All",
                false,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::TabsClearAll,
            );

            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 66.0,
                color: pal.text_muted,
                text: "Alignment".to_string(),
            });
            for (i, (al, lbl)) in [
                (TabAlignment::Left, "Left"),
                (TabAlignment::Center, "Center"),
                (TabAlignment::Right, "Right"),
                (TabAlignment::Decimal, "Decimal"),
            ]
            .into_iter()
            .enumerate()
            {
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + (i as f32) * 98.0, by + 74.0, 92.0, 24.0),
                    lbl,
                    ctrl.tabs_align == al,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::TabsSetAlign(al),
                );
            }

            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 118.0,
                color: pal.text_muted,
                text: "Leader".to_string(),
            });
            for (i, (ld, lbl)) in [
                (TabLeader::None, "None"),
                (TabLeader::Dot, "Dots (...)"),
                (TabLeader::Hyphen, "Dash (---)"),
                (TabLeader::Underscore, "Line (___)"),
            ]
            .into_iter()
            .enumerate()
            {
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + (i as f32) * 98.0, by + 126.0, 92.0, 24.0),
                    lbl,
                    ctrl.tabs_leader == ld,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::TabsSetLeader(ld),
                );
            }

            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 172.0,
                color: pal.text_muted,
                text: format!("Active Paragraph Tab Stops ({})", tabs.len()),
            });
            let track = UiRect::new(bx, by + 182.0, w - 26.0, 26.0 * TAB_ROWS as f32 - 4.0);
            draw_popup_mark(cmds, ctrl, track, pal);
            let shown = tabs.iter().skip(ctrl.popup_start()).take(TAB_ROWS);
            for (i, t) in shown.enumerate() {
                let ry = by + 182.0 + (i as f32) * 26.0;
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 11.5,
                    x: bx + 6.0,
                    baseline_y: ry + 16.0,
                    color: pal.text,
                    text: format!(
                        "{:.2}\" — {:?} (Leader: {:?})",
                        t.position.0 as f32 / 1440.0,
                        t.alignment,
                        t.leader
                    ),
                });
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(x + w - 92.0, ry, 72.0, 22.0),
                    "Remove",
                    false,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::TabsRemove(t.position),
                );
            }
        }
        ModalDialogKind::BordersAndShading => {
            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 10.0,
                color: pal.text_muted,
                text: "Paragraph Border Preset".to_string(),
            });
            let presets = [
                (BorderPreset::None, "No Border"),
                (BorderPreset::Bottom, "Bottom"),
                (BorderPreset::Top, "Top"),
                (BorderPreset::Left, "Left"),
                (BorderPreset::Right, "Right"),
                (BorderPreset::Box, "Outside Box"),
            ];
            for (i, (preset, lbl)) in presets.into_iter().enumerate() {
                let col = i % 3;
                let row = i / 3;
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(
                        bx + (col as f32) * 138.0,
                        by + 18.0 + (row as f32) * 30.0,
                        130.0,
                        25.0,
                    ),
                    lbl,
                    false,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::SetParagraphBorder(preset),
                );
            }

            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 98.0,
                color: pal.text_muted,
                text: "Border Line Style".to_string(),
            });
            for (i, (st, lbl)) in [
                (BorderStyle::Single, "Single"),
                (BorderStyle::Double, "Double"),
                (BorderStyle::Dashed, "Dashed"),
                (BorderStyle::Dotted, "Dotted"),
            ]
            .into_iter()
            .enumerate()
            {
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + (i as f32) * 102.0, by + 106.0, 96.0, 25.0),
                    lbl,
                    ctrl.border_dialog_style == st,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::SetBorderDialogStyle(st),
                );
            }

            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 154.0,
                color: pal.text_muted,
                text: "Border Color".to_string(),
            });
            let bcols = [
                Color::rgb(0x20, 0x20, 0x20),
                Color::rgb(0x18, 0x5A, 0xBD),
                Color::rgb(0xC5, 0x0F, 0x1F),
                Color::rgb(0x10, 0x7C, 0x10),
                Color::rgb(0x88, 0x88, 0x88),
            ];
            for (i, c) in bcols.into_iter().enumerate() {
                let r = UiRect::new(bx + (i as f32) * 34.0, by + 162.0, 26.0, 22.0);
                cmds.push(UiDrawCmd::FillRoundedRect {
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                    radius: 4.0,
                    color: c,
                });
                if ctrl.border_dialog_color == c {
                    cmds.push(UiDrawCmd::StrokeRoundedRect {
                        x: r.x - 1.5,
                        y: r.y - 1.5,
                        w: r.w + 3.0,
                        h: r.h + 3.0,
                        radius: 5.0,
                        width: 2.0,
                        color: pal.accent,
                    });
                }
                hits.push(HitTarget {
                    rect: r,
                    action: WidgetAction::SetBorderDialogColor(c),
                    tooltip: "Select Border Color",
                });
            }

            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 206.0,
                color: pal.text_muted,
                text: "Paragraph Shading Fill".to_string(),
            });
            let fills = [
                (None, "Clear", Color::WHITE),
                (
                    Some(Color::rgb(0xE8, 0xF1, 0xFC)),
                    "Blue",
                    Color::rgb(0xE8, 0xF1, 0xFC),
                ),
                (
                    Some(Color::rgb(0xE6, 0xF4, 0xEA)),
                    "Green",
                    Color::rgb(0xE6, 0xF4, 0xEA),
                ),
                (
                    Some(Color::rgb(0xFE, 0xF3, 0xC7)),
                    "Amber",
                    Color::rgb(0xFE, 0xF3, 0xC7),
                ),
                (
                    Some(Color::rgb(0xF3, 0xF2, 0xF1)),
                    "Gray",
                    Color::rgb(0xF3, 0xF2, 0xF1),
                ),
            ];
            for (i, (opt, lbl, vis)) in fills.into_iter().enumerate() {
                let r = UiRect::new(bx + (i as f32) * 80.0, by + 214.0, 74.0, 26.0);
                cmds.push(UiDrawCmd::FillRoundedRect {
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                    radius: 4.0,
                    color: vis,
                });
                cmds.push(UiDrawCmd::StrokeRoundedRect {
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                    radius: 4.0,
                    width: 1.0,
                    color: pal.border,
                });
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 10.5,
                    x: r.x + 14.0,
                    baseline_y: r.y + 17.0,
                    color: Color::rgb(0x20, 0x1F, 0x1E),
                    text: lbl.to_string(),
                });
                hits.push(HitTarget {
                    rect: r,
                    action: WidgetAction::SetParaShadingDirect(opt),
                    tooltip: "Apply Paragraph Shading",
                });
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
                text: format!("Document Bookmarks ({})", ctrl.doc.bookmarks.len()),
            });
            if ctrl.doc.bookmarks.is_empty() {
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
                let all = ctrl.doc.bookmarks.values();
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
        ModalDialogKind::TableProperties => {
            if let Some((tid, ri, ci)) =
                ctrl.find_containing_table(ctrl.doc.selection.head.paragraph)
                && let Some(tbl) = ctrl.doc.tables.get(&tid)
            {
                let cur_va = tbl
                    .rows
                    .get(ri)
                    .and_then(|r| r.cells.get(ci))
                    .map_or(CellVerticalAlign::Top, |c| c.v_align);
                cmds.push(UiDrawCmd::Text {
                    font_id: f_bold,
                    font_size_px: 12.0,
                    x: bx,
                    baseline_y: by + 12.0,
                    color: pal.text,
                    text: format!(
                        "Active Table: {} row(s) x {} col(s) — Cell ({}, {})",
                        tbl.rows.len(),
                        tbl.grid_cols.len(),
                        ri + 1,
                        ci + 1
                    ),
                });
                cmds.push(UiDrawCmd::Text {
                    font_id: f_bold,
                    font_size_px: 11.5,
                    x: bx,
                    baseline_y: by + 42.0,
                    color: pal.text_muted,
                    text: "Table Style Options".to_string(),
                });
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx, by + 50.0, 126.0, 26.0),
                    "Header Row",
                    tbl.first_row,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::TableToggleHeaderRow,
                );
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + 134.0, by + 50.0, 126.0, 26.0),
                    "Banded Rows",
                    tbl.band_rows,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::TableToggleBandedRows,
                );
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + 268.0, by + 50.0, 140.0, 26.0),
                    "AutoFit Window",
                    tbl.auto_fit == TableAutoFit::Window,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::TableAutoFit,
                );

                cmds.push(UiDrawCmd::Text {
                    font_id: f_bold,
                    font_size_px: 11.5,
                    x: bx,
                    baseline_y: by + 100.0,
                    color: pal.text_muted,
                    text: "Cell Vertical Alignment".to_string(),
                });
                for (i, (va, lbl)) in [
                    (CellVerticalAlign::Top, "Top"),
                    (CellVerticalAlign::Center, "Center"),
                    (CellVerticalAlign::Bottom, "Bottom"),
                ]
                .into_iter()
                .enumerate()
                {
                    draw_pill_btn(
                        cmds,
                        hits,
                        UiRect::new(bx + (i as f32) * 116.0, by + 108.0, 108.0, 26.0),
                        lbl,
                        cur_va == va,
                        pal,
                        f_reg,
                        f_bold,
                        hx,
                        hy,
                        WidgetAction::TableSetCellVAlign(va),
                    );
                }

                let margins = tbl.cell_margins.or(CellMargins::WORD);
                let margin = |v: Option<Twip>| f64::from(v.map_or(0, |t| t.0)) / 20.0;
                cmds.push(UiDrawCmd::Text {
                    font_id: f_bold,
                    font_size_px: 11.5,
                    x: bx,
                    baseline_y: by + 158.0,
                    color: pal.text_muted,
                    text: format!(
                        "Cell margins: {} pt at the sides, {} pt above and below",
                        margin(margins.left),
                        margin(margins.top),
                    ),
                });
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx, by + 168.0, 88.0, 26.0),
                    "Compact",
                    false,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::TableSetCellPadding(CellMargins::new(Twip(0), Twip(58))),
                );
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + 96.0, by + 168.0, 88.0, 26.0),
                    "Normal",
                    false,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::TableSetCellPadding(CellMargins::WORD),
                );
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + 192.0, by + 168.0, 88.0, 26.0),
                    "Spacious",
                    false,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::TableSetCellPadding(CellMargins::new(Twip(72), Twip(180))),
                );
            } else {
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 12.0,
                    x: bx,
                    baseline_y: by + 24.0,
                    color: pal.text_muted,
                    text: "Place the caret inside a table to edit Table Properties.".to_string(),
                });
            }
        }
        ModalDialogKind::ModifyStyle => {
            let styles = [
                "Normal", "Heading1", "Heading2", "Heading3", "Title", "Quote",
            ];
            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 10.0,
                color: pal.text_muted,
                text: "Select Style to Modify (updates all paragraphs using this style):"
                    .to_string(),
            });
            for (i, st) in styles.into_iter().enumerate() {
                let col = i % 3;
                let row = i / 3;
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(
                        bx + (col as f32) * 140.0,
                        by + 18.0 + (row as f32) * 30.0,
                        132.0,
                        25.0,
                    ),
                    st,
                    ctrl.style_editor_target == st,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::StyleSelect(st.to_string()),
                );
            }

            let cur_def = ctrl.doc.styles.styles.get(&ctrl.style_editor_target);
            let cur_size_pt = cur_def.and_then(|s| s.rpr.size).map_or(11, |hp| hp.0 / 2);
            let cur_bold = cur_def.is_some_and(|s| s.rpr.bold == kata_model::ToggleProp::ToggleOn);
            let cur_italic =
                cur_def.is_some_and(|s| s.rpr.italic == kata_model::ToggleProp::ToggleOn);
            let cur_align = cur_def
                .and_then(|s| s.ppr.alignment)
                .unwrap_or(Alignment::Left);

            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 98.0,
                color: pal.text_muted,
                text: format!(
                    "Style Formatting — {} ({} pt)",
                    ctrl.style_editor_target, cur_size_pt
                ),
            });
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx, by + 106.0, 56.0, 26.0),
                "-2 pt",
                false,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::StyleSetSize(HalfPt(cur_size_pt.saturating_sub(2).max(8) * 2)),
            );
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx + 62.0, by + 106.0, 56.0, 26.0),
                "+2 pt",
                false,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::StyleSetSize(HalfPt((cur_size_pt + 2).min(48) * 2)),
            );
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx + 126.0, by + 106.0, 66.0, 26.0),
                "Bold",
                cur_bold,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::StyleToggleBold,
            );
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx + 198.0, by + 106.0, 66.0, 26.0),
                "Italic",
                cur_italic,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::StyleToggleItalic,
            );
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx + 272.0, by + 106.0, 68.0, 26.0),
                "Serif",
                false,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::StyleSetFont("Liberation Serif".into()),
            );
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx + 346.0, by + 106.0, 68.0, 26.0),
                "Sans",
                false,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::StyleSetFont("Liberation Sans".into()),
            );

            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 154.0,
                color: pal.text_muted,
                text: "Style Alignment & Accent Color".to_string(),
            });
            for (i, (al, lbl)) in [
                (Alignment::Left, "Left"),
                (Alignment::Center, "Center"),
                (Alignment::Right, "Right"),
                (Alignment::Justify, "Justify"),
            ]
            .into_iter()
            .enumerate()
            {
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + (i as f32) * 102.0, by + 162.0, 96.0, 25.0),
                    lbl,
                    cur_align == al,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::StyleSetAlign(al),
                );
            }

            let scols = [
                Color::rgb(0x20, 0x1F, 0x1E),
                Color::rgb(0x18, 0x5A, 0xBD),
                Color::rgb(0x2F, 0x54, 0x96),
                Color::rgb(0x8C, 0x3B, 0x2B),
                Color::rgb(0x10, 0x7C, 0x10),
                Color::rgb(0x59, 0x59, 0x59),
            ];
            for (i, c) in scols.into_iter().enumerate() {
                let r = UiRect::new(bx + (i as f32) * 34.0, by + 202.0, 26.0, 22.0);
                cmds.push(UiDrawCmd::FillRoundedRect {
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                    radius: 4.0,
                    color: c,
                });
                hits.push(HitTarget {
                    rect: r,
                    action: WidgetAction::StyleSetColor(c),
                    tooltip: "Set Style Color",
                });
            }
        }
        ModalDialogKind::CustomWatermark => {
            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 10.0,
                color: pal.text_muted,
                text: "Custom Watermark Text:".to_string(),
            });
            let ir = UiRect::new(bx, by + 18.0, w - 36.0, 30.0);
            let text = with_caret(&ctrl.dialog_text_input, ctrl);
            draw_input_box(cmds, ir, &text, pal, f_reg);

            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 70.0,
                color: pal.text_muted,
                text: "Quick Presets".to_string(),
            });
            for (i, preset) in ["CONFIDENTIAL", "DRAFT", "DO NOT COPY", "SAMPLE"]
                .into_iter()
                .enumerate()
            {
                draw_pill_btn(
                    cmds,
                    hits,
                    UiRect::new(bx + (i as f32) * 104.0, by + 78.0, 98.0, 25.0),
                    preset,
                    ctrl.dialog_text_input == preset,
                    pal,
                    f_reg,
                    f_bold,
                    hx,
                    hy,
                    WidgetAction::WatermarkSetPresetText(preset.to_string()),
                );
            }

            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: bx,
                baseline_y: by + 128.0,
                color: pal.text_muted,
                text: "Layout Orientation".to_string(),
            });
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx, by + 136.0, 120.0, 26.0),
                "Diagonal",
                ctrl.watermark_diagonal,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::WatermarkSetDiagonal(true),
            );
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx + 128.0, by + 136.0, 120.0, 26.0),
                "Horizontal",
                !ctrl.watermark_diagonal,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::WatermarkSetDiagonal(false),
            );

            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx, by + 186.0, 152.0, 30.0),
                "Apply Watermark",
                true,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::WatermarkApplyCustom,
            );
            draw_pill_btn(
                cmds,
                hits,
                UiRect::new(bx + 162.0, by + 186.0, 152.0, 30.0),
                "Remove Watermark",
                false,
                pal,
                f_reg,
                f_bold,
                hx,
                hy,
                WidgetAction::SetWatermark(None),
            );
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
