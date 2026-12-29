use std::path::PathBuf;

use kata_layout::{FontDatabase, FontId};
use kata_model::{
    Alignment, BorderStyle, CellMargins, CellVerticalAlign, LineSpacing, MarkupDisplayMode,
    Orientation, TabAlignment, TabLeader, Watermark, WrapMode,
};
use kata_primitives::{Color, HalfPt, Line240, NodeId, Twip};
use kata_render::UiDrawCmd;

use crate::commands::{Prompt, WordCommand};
use crate::controller::{
    AppController, FormatPainterState, RibbonCommand, RibbonTab, UiTheme, ViewMode,
};
use crate::file_panel::{SortBy, draw_file_browser};
use crate::object_geometry::{ObjectRef, ResizeHandle, ScreenFrame, format_inches};
use crate::overlays::{
    ModalDialogKind, draw_command_palette, draw_context_menu, draw_hover_tooltip, draw_keytips,
    draw_mini_toolbar, draw_modal_dialog, with_caret,
};
use crate::paint::Paint;
use crate::popups::{FONT_MENU_ROWS, PopupList, draw_scroll_mark};
use crate::print_panel::{PrintAction, draw_print_page, draw_sheet};
use crate::templates::StarterTemplate;
use crate::text_field::FieldId;
use crate::theme::{IconKind, WordPalette, draw_icon};

pub const TITLE_BAR_H: f32 = 34.0;
pub const TAB_BAR_H: f32 = 30.0;
pub const RIBBON_CARD_H: f32 = 98.0;
pub const RIBBON_TOTAL_H: f32 = TITLE_BAR_H + TAB_BAR_H + RIBBON_CARD_H + 6.0;
pub const RULER_H: f32 = 24.0;
pub const STATUS_BAR_H: f32 = 28.0;
pub const NAV_PANE_W: f32 = 220.0;
pub const COMMENTS_PANE_W: f32 = 250.0;
pub const SCROLLBAR_W: f32 = 14.0;

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct UiRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl UiRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ActivePopover {
    FontFamily,
    FontSize,
    FontColor,
    HighlightColor,
    LineSpacing,
    TableGrid,
    MarkupMode,
    Margins,
    Watermark,
    PasteMode,
    ChangeCase,
    ParagraphBorders,
    /// Further commands of a tab.
    More(RibbonTab),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CaseTransform {
    Sentence,
    Lower,
    Upper,
    CapitalizeWords,
    Toggle,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BorderPreset {
    None,
    Bottom,
    Top,
    Left,
    Right,
    Box,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BackstageSection {
    New,
    Info,
    Print,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum InlineModalKind {
    Equation,
    NewComment,
    Hyperlink,
    MergeField,
    ObjectWidth,
    ObjectHeight,
    ObjectRotation,
    Word(Prompt),
}

#[derive(Clone, Debug, PartialEq)]
pub enum WidgetAction {
    OpenBackstage(BackstageSection),
    CloseBackstage,
    BackstageNewTemplate(StarterTemplate),
    FileOpenDialog,
    FileSave,
    FileSaveAsDialog,
    FileExportPdfDialog,
    Print(PrintAction),
    /// Places the cursor in a text field whose text starts at `text_x`.
    ClickField {
        id: FieldId,
        text_x: f32,
    },
    SelectTab(RibbonTab),
    TogglePopover(ActivePopover),
    Ribbon(RibbonCommand),
    SetFontFamily(String),
    SetFontSize(HalfPt),
    GrowFont,
    ShrinkFont,
    SetTextColor(Option<Color>),
    SetHighlightColor(Option<Color>),
    ToggleStrikethrough,
    ToggleSubscript,
    ToggleSuperscript,
    ToggleList(u32),
    IndentDelta(Twip),
    SetParaShading(Option<Color>),
    InsertTable {
        rows: usize,
        cols: usize,
    },
    InsertPictureDialog,
    InsertTextBox,
    InsertHeaderFooter {
        is_header: bool,
    },
    InsertPageNumber,
    InsertFootnote,
    InsertCaption,
    InsertToc,
    UpdateAllFields,
    OpenInlineModal(InlineModalKind),
    SubmitInlineModal,
    CancelInlineModal,
    FocusInlineModalInput,
    ApplyDesignTheme(&'static str),
    SetWatermark(Option<Watermark>),
    SetPageBorders(bool),
    SetMargins(Twip),
    ToggleOrientation,
    SetPaperSize {
        width: Twip,
        height: Twip,
    },
    SetColumns(u8),
    SpaceBeforeDelta(Twip),
    SpaceAfterDelta(Twip),
    ToggleSpellcheck,
    ToggleCommentsPane,
    ResolveComment(u32),
    DeleteComment(u32),
    ToggleRuler,
    ToggleNavigationPane,
    SetTheme(UiTheme),
    CycleTheme,
    SetViewMode(ViewMode),
    SetZoom(u16),
    ZoomDelta(i16),
    ZoomFitWidth,
    JumpToHeading(NodeId),
    TableInsertRowBelow,
    TableInsertRowAbove,
    TableDeleteRow,
    TableDeleteCol,
    TableMergeRow,
    TableShadeCell(Option<Color>),
    OpenFind {
        with_replace: bool,
    },
    CloseFind,
    FocusFindInput,
    FocusReplaceInput,
    FindNext,
    FindPrev,
    FindReplaceOne,
    FindReplaceAll,
    ToggleFindCase,
    ToggleFindWildcards,
    RulerFirstLineHandle,
    RulerLeftIndentHandle,
    RulerTrackClick(f32),
    ScrollbarTrackClick(f32),
    ZoomSliderClick(f32),
    OpenCommandPalette,
    CloseCommandPalette,
    ExecutePaletteCommand(usize),
    OpenModalDialog(ModalDialogKind),
    CloseModalDialog,
    CloseContextMenu,
    ApplySpellSuggestion {
        para: NodeId,
        start: usize,
        end: usize,
        replacement: String,
    },
    AddWordToDictionary(String),
    ToggleAllCaps,
    ToggleKeepWithNext,
    ToggleKeepTogether,
    ToggleWidowControl,
    TogglePageBreakBefore,
    RightIndentDelta(Twip),
    FirstLineIndentDelta(Twip),
    MarginDelta {
        side: u8,
        delta: Twip,
    },
    MailLoadDataFile,
    MailLoadSampleData,
    MailInsertField(String),
    MailPrevRecord,
    MailNextRecord,
    MailTogglePreview,
    MailFinishMerge,
    // Custom File Browser Dialog Actions
    FileBrowserNavigate(PathBuf),
    FileBrowserUp,
    FileBrowserBack,
    FileBrowserForward,
    FileBrowserSort(SortBy),
    /// Selects a row; a double click opens it.
    FileBrowserClickEntry(usize),
    FileBrowserToggleTypes,
    FileBrowserSetFormat(String),
    FileBrowserNewFolder,
    /// The scroll bar: where the middle of its thumb can be.
    FileBrowserTrack {
        top: f32,
        height: f32,
    },
    /// The answer to whether an existing file may be replaced.
    FileBrowserReplace(bool),
    FileBrowserConfirm,
    FileBrowserCancel,
    /// Tries the password typed for a protected file.
    UnlockFile,
    // Group 1: Home Power Tools
    FormatPainterClick,
    FormatPainterStickyToggle,
    ChangeCase(CaseTransform),
    SetParagraphBorder(BorderPreset),
    SetBorderDialogStyle(BorderStyle),
    SetBorderDialogColor(Color),
    SetParaShadingDirect(Option<Color>),
    SortParagraphs {
        ascending: bool,
    },
    // Group 2: New Modal Dialog Actions
    GoToSubmitPage,
    GoToSubmitParagraph,
    TabsPosDelta(Twip),
    TabsSetAlign(TabAlignment),
    TabsSetLeader(TabLeader),
    TabsAdd,
    TabsRemove(Twip),
    TabsClearAll,
    BookmarkAdd,
    BookmarkGoTo(u32),
    BookmarkDelete(u32),
    InsertSymbol(String),
    StyleSelect(String),
    StyleSetSize(HalfPt),
    StyleToggleBold,
    StyleToggleItalic,
    StyleSetFont(String),
    StyleSetAlign(Alignment),
    StyleSetColor(Color),
    WatermarkSetPresetText(String),
    WatermarkSetDiagonal(bool),
    WatermarkApplyCustom,
    /// Closes Kata, after asking about unsaved changes.
    CloseWindow,
    SaveChangesConfirmSave,
    SaveChangesDiscard,
    SaveChangesCancel,
    // Group 3: Split Table Design/Layout, Picture Format, Header/Footer, Equation
    TableApplyStyle(&'static str),
    TableToggleHeaderRow,
    TableToggleBandedRows,
    TableSetCellVAlign(CellVerticalAlign),
    TableSetCellPadding(CellMargins),
    TableSplitCell,
    TableAutoFit,
    TableInsertColLeft,
    TableInsertColRight,
    TableInsertSumFormula,
    TableSelectAll(NodeId),
    TableResizeCol {
        table_id: NodeId,
        col_idx: usize,
    },
    TableResizeRow {
        table_id: NodeId,
        row_idx: usize,
    },
    TableResizeCorner(NodeId),
    ObjectSelect(ScreenFrame),
    ObjectResize {
        object: ObjectRef,
        handle: ResizeHandle,
        /// Cursor direction, see [`ResizeHandle::cursor_octant`].
        octant: u8,
    },
    ObjectRotate(ObjectRef),
    /// `None` puts a picture in line with the text.
    ObjectSetWrap(Option<WrapMode>),
    /// Percentage of the current size.
    ObjectScale(u16),
    ObjectRotateBy(i16),
    ObjectFlip {
        horizontal: bool,
    },
    ObjectReset,
    ObjectDelete,
    HeaderFooterToggleDiffFirst,
    HeaderFooterToggleDiffOddEven,
    HeaderFooterInsertDate,
    HeaderFooterClose,
    EquationInsertSnippet(&'static str),
    // Global Open-Source Font Manager & Downloader
    FontDownloadOne(String),
    FontDownloadDefaultPack,
    /// Moves the list in the open menu or dialog by some rows.
    ScrollPopup(i32),
    FontManagerFilter(u8),
    Word(WordCommand),
    /// What was typed into a prompt.
    Answer(Prompt, String),
    Noop,
}

#[derive(Clone, Debug)]
pub struct HitTarget {
    pub rect: UiRect,
    pub action: WidgetAction,
    pub tooltip: &'static str,
}

/// Complete computed UI frame (draw commands + synchronized hit targets).
pub struct UiFrame {
    pub behind: Vec<UiDrawCmd>,
    pub page_overlays: Vec<UiDrawCmd>,
    pub front: Vec<UiDrawCmd>,
    pub hits: Vec<HitTarget>,
    pub canvas_rect: UiRect,
    pub page_left_px: f32,
    pub page_width_px: f32,
    pub total_content_h: f32,
}

pub(crate) fn text_width_px(
    fonts: &FontDatabase,
    font_id: FontId,
    size_px: f32,
    text: &str,
) -> f32 {
    let half_pt = HalfPt((size_px * 1.5).round().max(2.0) as u16);
    let mut w = 0.0_f32;
    for ch in text.chars() {
        let (_, adv) = fonts.measure_char(font_id, half_pt, ch);
        w += adv.to_px_f32(96.0);
    }
    w
}

/// Comments with their replies below them, and whether each is a reply. If they do not all fit, the
/// list starts with the comment at the cursor.
fn comment_order(ctrl: &AppController, fit: usize) -> Vec<(u32, bool)> {
    let comments = &ctrl.doc.comments;
    let root = |id: u32| {
        let mut id = id;
        // Replies to replies belong to the same thread; damaged files could go in circles.
        for _ in 0..comments.len() {
            match comments.get(&id).and_then(|c| c.parent_id) {
                Some(parent) if comments.contains_key(&parent) => id = parent,
                _ => break,
            }
        }
        id
    };
    let ids = ctrl.doc.all_editable_paragraph_ids();
    let mut order: Vec<_> = comments
        .keys()
        .map(|id| {
            let top = root(*id);
            let start = comments.get(&top);
            let para = start.and_then(|c| ids.iter().position(|p| *p == c.start_para));
            (
                para,
                start.map_or(0, |c| c.start_offset),
                top,
                *id != top,
                *id,
            )
        })
        .collect();
    order.sort_unstable();
    if order.len() > fit
        && let Some(here) = ctrl.comment_here().map(root)
        && let Some(at) = order.iter().position(|o| o.2 == here)
    {
        order.drain(..at);
    }
    order.into_iter().map(|o| (o.4, o.3)).collect()
}

/// Builds the entire Microsoft Word 365–grade desktop UI frame (both draw commands and exact hit boxes).
pub fn build_word_ui_frame(ctrl: &AppController) -> UiFrame {
    let pal = WordPalette::for_theme(ctrl.theme);
    let fonts = ctrl.layout_engine.fonts();
    let f_reg = fonts.resolve_font("Liberation Sans", false, false);
    let f_bold = fonts.resolve_font("Liberation Sans", true, false);
    let f_italic = fonts.resolve_font("Liberation Sans", false, true);
    let f_serif = fonts.resolve_font("Liberation Serif", false, false);
    let f_mono = fonts.resolve_font("Liberation Mono", false, false);

    let vw = ctrl.viewport_width as f32;
    let vh = ctrl.viewport_height as f32;
    let hx = ctrl.hover_pos.0;
    let hy = ctrl.hover_pos.1;

    let mut behind = Vec::new();
    let mut page_overlays = Vec::new();
    let mut front = Vec::new();
    let mut hits = Vec::new();

    let ribbon_h = if ctrl.view_mode == ViewMode::FocusMode {
        TITLE_BAR_H
    } else {
        RIBBON_TOTAL_H
    };
    let ruler_h = if ctrl.show_ruler && ctrl.view_mode != ViewMode::FocusMode {
        RULER_H
    } else {
        0.0
    };
    let status_h = STATUS_BAR_H;
    let nav_w = if ctrl.show_navigation_pane && ctrl.view_mode != ViewMode::FocusMode {
        NAV_PANE_W
    } else {
        0.0
    };
    let comments_w = if ctrl.show_comments_pane && ctrl.view_mode != ViewMode::FocusMode {
        COMMENTS_PANE_W
    } else {
        0.0
    };

    let canvas_top = ribbon_h + ruler_h;
    let canvas_bottom = (vh - status_h).max(canvas_top + 40.0);
    let canvas_left = nav_w;
    let canvas_w = (vw - nav_w - comments_w - SCROLLBAR_W).max(160.0);
    let canvas_h = (canvas_bottom - canvas_top).max(40.0);
    let canvas_rect = UiRect::new(canvas_left, canvas_top, canvas_w, canvas_h);

    let dpi = ctrl.effective_dpi();
    let first_pw = ctrl
        .layout
        .pages
        .first()
        .map_or(816.0, |p| p.width.to_px_f32(dpi));
    let page_left_px = canvas_left + ((canvas_w - first_pw) * 0.5).max(20.0);

    // Compute total scrollable document height
    let mut total_content_h = AppController::PAGE_GAP_PX;
    for page in &ctrl.layout.pages {
        total_content_h += page.height.to_px_f32(dpi) + AppController::PAGE_GAP_PX;
    }

    // =========================================================================
    // 1. DOCUMENT CANVAS BACKDROP, PAGE SHADOWS, SELECTION, SQUIGGLES & CARET
    // =========================================================================
    behind.push(UiDrawCmd::PushClip {
        x: canvas_rect.x,
        y: canvas_rect.y,
        w: canvas_rect.w,
        h: canvas_rect.h,
    });
    page_overlays.push(UiDrawCmd::PushClip {
        x: canvas_rect.x,
        y: canvas_rect.y,
        w: canvas_rect.w,
        h: canvas_rect.h,
    });

    let selected_object = ctrl.selected_object();
    let mut selected_frames: Vec<ScreenFrame> = Vec::new();
    // A selected picture shows handles instead of a text highlight
    let sel_rects = if matches!(selected_object, Some(ObjectRef::Inline { .. })) {
        Vec::new()
    } else {
        ctrl.layout.selection_rects(&ctrl.doc, ctrl.doc.selection)
    };
    let caret = ctrl.caret_place(ctrl.doc.selection.head);

    let mut page_y = canvas_top + AppController::PAGE_GAP_PX - ctrl.scroll_y_px;
    for page in &ctrl.layout.pages {
        let pw = page.width.to_px_f32(dpi);
        let ph = page.height.to_px_f32(dpi);
        let px = canvas_left + ((canvas_w - pw) * 0.5).max(20.0);

        if page_y + ph >= canvas_top && page_y <= canvas_bottom {
            // Soft layered Word page drop shadow + crisp border
            behind.push(UiDrawCmd::FillRoundedRect {
                x: px + 3.0,
                y: page_y + 4.0,
                w: pw,
                h: ph,
                radius: 2.0,
                color: pal.page_shadow,
            });
            behind.push(UiDrawCmd::StrokeRect {
                x: px - 0.5,
                y: page_y - 0.5,
                w: pw + 1.0,
                h: ph + 1.0,
                width: 1.0,
                color: pal.border,
            });

            // Selection highlights (Word translucent blue)
            for &(p_idx, rect) in &sel_rects {
                if p_idx == page.page_index {
                    page_overlays.push(UiDrawCmd::FillRect {
                        x: px + rect.x.to_px_f32(dpi),
                        y: page_y + rect.y.to_px_f32(dpi),
                        w: rect.width.to_px_f32(dpi).max(4.0),
                        h: rect.height.to_px_f32(dpi),
                        color: pal.selection_bg,
                    });
                }
            }

            // Find match highlights
            for (m_idx, m) in ctrl.find_matches.iter().enumerate() {
                let col = if m_idx == ctrl.find_active_idx {
                    pal.find_active_bg
                } else {
                    pal.find_match_bg
                };
                for (p_idx, rect) in ctrl.layout.range_rects(m.paragraph, m.start, m.end) {
                    if p_idx == page.page_index {
                        page_overlays.push(UiDrawCmd::FillRect {
                            x: px + rect.x.to_px_f32(dpi),
                            y: page_y + rect.y.to_px_f32(dpi),
                            w: rect.width.to_px_f32(dpi).max(4.0),
                            h: rect.height.to_px_f32(dpi),
                            color: col,
                        });
                    }
                }
            }

            // Live Spellcheck red wavy underlines
            if ctrl.spellcheck_enabled {
                for issue in &ctrl.spell_issues {
                    for (p_idx, rect) in
                        ctrl.layout
                            .range_rects(issue.paragraph, issue.start, issue.end)
                    {
                        if p_idx == page.page_index {
                            let sx0 = px + rect.x.to_px_f32(dpi);
                            let sx1 = sx0 + rect.width.to_px_f32(dpi);
                            let sy = page_y + (rect.y + rect.height).to_px_f32(dpi) - 2.0;
                            let mut wx = sx0;
                            let mut up = true;
                            while wx + 3.0 <= sx1 {
                                let y0 = if up { sy } else { sy + 2.0 };
                                let y1 = if up { sy + 2.0 } else { sy };
                                page_overlays.push(UiDrawCmd::StrokeLine {
                                    x0: wx,
                                    y0,
                                    x1: wx + 3.0,
                                    y1,
                                    width: 1.1,
                                    color: pal.spell_red,
                                });
                                wx += 3.0;
                                up = !up;
                            }
                        }
                    }
                }
            }

            // Formatting marks (`¶`) when toggled on
            if ctrl.show_formatting_marks {
                for pl in page.editable_lines() {
                    if pl.line.is_last_line {
                        let mx = px
                            + (pl.x + pl.line.x_start + pl.line.content_width).to_px_f32(dpi)
                            + 3.0;
                        let my = page_y + (pl.y + pl.line.baseline).to_px_f32(dpi);
                        page_overlays.push(UiDrawCmd::Text {
                            font_id: f_reg,
                            font_size_px: 11.0 * (f32::from(ctrl.zoom_percent) / 100.0),
                            x: mx,
                            baseline_y: my,
                            color: pal.accent,
                            text: "¶".to_string(),
                        });
                    }
                }
            }

            // Blinking Caret & IME Preedit
            if ctrl.caret_visible
                && selected_object.is_none()
                && !ctrl.backstage_open
                && !ctrl.find_open
                && ctrl.inline_modal.is_none()
                && let Some((c_page, c_rect)) = caret
                && c_page == page.page_index
            {
                let cx = px + c_rect.x.to_px_f32(dpi);
                let cy = page_y + c_rect.y.to_px_f32(dpi);
                let ch = c_rect.height.to_px_f32(dpi).max(14.0);
                page_overlays.push(UiDrawCmd::FillRect {
                    x: cx,
                    y: cy,
                    w: 1.8,
                    h: ch,
                    color: pal.text,
                });
                if let Some(pre) = &ctrl.ime_preedit {
                    let pw_pre = text_width_px(fonts, f_reg, 13.0, pre);
                    page_overlays.push(UiDrawCmd::FillRect {
                        x: cx + 2.0,
                        y: cy,
                        w: pw_pre + 4.0,
                        h: ch,
                        color: pal.accent_soft,
                    });
                    page_overlays.push(UiDrawCmd::Text {
                        font_id: f_reg,
                        font_size_px: 13.0,
                        x: cx + 4.0,
                        baseline_y: cy + ch * 0.8,
                        color: pal.accent,
                        text: pre.clone(),
                    });
                    page_overlays.push(UiDrawCmd::StrokeLine {
                        x0: cx + 2.0,
                        y0: cy + ch - 1.0,
                        x1: cx + 4.0 + pw_pre,
                        y1: cy + ch - 1.0,
                        width: 1.2,
                        color: pal.accent,
                    });
                }
            }

            // Interactive Table Handles: Column border resize, Row height resize,
            // Whole-Table Select (`⊞` top-left), and Table Resize Grip (`□` bottom-right)!
            let active_tbl = ctrl
                .find_containing_table(ctrl.doc.selection.head.paragraph)
                .map(|(tid, _, _)| tid);
            for tslice in &page.tables {
                let tx = px + tslice.x.to_px_f32(dpi);
                let ty = page_y + tslice.y.to_px_f32(dpi);
                let tw = tslice.width.to_px_f32(dpi);
                let th = tslice.height.to_px_f32(dpi);
                let hover_near =
                    UiRect::new(tx - 24.0, ty - 24.0, tw + 40.0, th + 40.0).contains(hx, hy);
                let is_active = active_tbl == Some(tslice.table_id);

                // Vertical column divider resize hit targets (internal + right edge)
                let mut col_x = tx;
                for (ci, cw_tw) in tslice.col_widths.iter().enumerate() {
                    col_x += cw_tw.to_px_f32(dpi);
                    let cr = UiRect::new(col_x - 3.0, ty, 6.0, th);
                    if cr.contains(hx, hy) {
                        page_overlays.push(UiDrawCmd::StrokeLine {
                            x0: col_x,
                            y0: ty,
                            x1: col_x,
                            y1: ty + th,
                            width: 2.0,
                            color: pal.accent,
                        });
                    }
                    hits.push(HitTarget {
                        rect: cr,
                        action: WidgetAction::TableResizeCol {
                            table_id: tslice.table_id,
                            col_idx: ci,
                        },
                        tooltip: "Drag to resize column width",
                    });
                }

                // Horizontal row border resize hit targets
                let mut row_y = ty;
                for (idx_in_slice, rh_tw) in tslice.row_heights.iter().enumerate() {
                    row_y += rh_tw.to_px_f32(dpi);
                    if let Some(&actual_ri) = tslice.row_indices.get(idx_in_slice) {
                        let rr = UiRect::new(tx, row_y - 3.0, tw, 6.0);
                        if rr.contains(hx, hy) {
                            page_overlays.push(UiDrawCmd::StrokeLine {
                                x0: tx,
                                y0: row_y,
                                x1: tx + tw,
                                y1: row_y,
                                width: 2.0,
                                color: pal.accent,
                            });
                        }
                        hits.push(HitTarget {
                            rect: rr,
                            action: WidgetAction::TableResizeRow {
                                table_id: tslice.table_id,
                                row_idx: actual_ri,
                            },
                            tooltip: "Drag to resize row height",
                        });
                    }
                }

                // Top-left `⊞` Select Entire Table handle + Bottom-right `□` Table Resize Grip
                if is_active || hover_near {
                    let sel_r = UiRect::new(tx - 16.0, ty - 16.0, 15.0, 15.0);
                    page_overlays.push(UiDrawCmd::FillRoundedRect {
                        x: sel_r.x,
                        y: sel_r.y,
                        w: sel_r.w,
                        h: sel_r.h,
                        radius: 2.5,
                        color: if sel_r.contains(hx, hy) {
                            pal.accent
                        } else {
                            Color::WHITE
                        },
                    });
                    page_overlays.push(UiDrawCmd::StrokeRoundedRect {
                        x: sel_r.x,
                        y: sel_r.y,
                        w: sel_r.w,
                        h: sel_r.h,
                        radius: 2.5,
                        width: 1.2,
                        color: pal.accent,
                    });
                    let cross_col = if sel_r.contains(hx, hy) {
                        Color::WHITE
                    } else {
                        pal.accent
                    };
                    page_overlays.push(UiDrawCmd::StrokeLine {
                        x0: sel_r.x + 3.0,
                        y0: sel_r.y + 7.5,
                        x1: sel_r.x + 12.0,
                        y1: sel_r.y + 7.5,
                        width: 1.3,
                        color: cross_col,
                    });
                    page_overlays.push(UiDrawCmd::StrokeLine {
                        x0: sel_r.x + 7.5,
                        y0: sel_r.y + 3.0,
                        x1: sel_r.x + 7.5,
                        y1: sel_r.y + 12.0,
                        width: 1.3,
                        color: cross_col,
                    });
                    hits.push(HitTarget {
                        rect: sel_r,
                        action: WidgetAction::TableSelectAll(tslice.table_id),
                        tooltip: "Click to select entire table",
                    });

                    let grip_r = UiRect::new(tx + tw - 2.0, ty + th - 2.0, 10.0, 10.0);
                    page_overlays.push(UiDrawCmd::FillRect {
                        x: grip_r.x,
                        y: grip_r.y,
                        w: grip_r.w,
                        h: grip_r.h,
                        color: if grip_r.contains(hx, hy) {
                            pal.accent
                        } else {
                            Color::WHITE
                        },
                    });
                    page_overlays.push(UiDrawCmd::StrokeRect {
                        x: grip_r.x,
                        y: grip_r.y,
                        w: grip_r.w,
                        h: grip_r.h,
                        width: 1.4,
                        color: pal.accent,
                    });
                    hits.push(HitTarget {
                        rect: UiRect::new(grip_r.x - 3.0, grip_r.y - 3.0, 16.0, 16.0),
                        action: WidgetAction::TableResizeCorner(tslice.table_id),
                        tooltip: "Drag to resize entire table",
                    });
                }
            }

            // Pictures and text boxes: click to select, drag to move, resize or turn
            let page_px = [px, page_y, pw, ph];
            for (object, rect, transform) in ctrl.page_objects(page) {
                let frame = ScreenFrame::new(object, rect, transform, page_px, dpi);
                let [bx, by, bw, bh] = frame.bounds();
                hits.push(HitTarget {
                    rect: UiRect::new(bx - 4.0, by - 4.0, bw + 8.0, bh + 8.0),
                    action: WidgetAction::ObjectSelect(frame),
                    tooltip: "Click to select, drag to move",
                });
                if selected_object == Some(object) {
                    selected_frames.push(frame);
                }
            }
        }
        page_y += ph + AppController::PAGE_GAP_PX;
    }

    // Handles come last so they win over neighbouring pictures
    for frame in &selected_frames {
        draw_object_handles(&mut page_overlays, &mut hits, frame, canvas_top, pal.accent);
    }

    behind.push(UiDrawCmd::PopClip);
    page_overlays.push(UiDrawCmd::PopClip);

    // =========================================================================
    // 2. TITLE BAR & QUICK ACCESS TOOLBAR (QAT)
    // =========================================================================
    front.push(UiDrawCmd::FillRect {
        x: 0.0,
        y: 0.0,
        w: vw,
        h: TITLE_BAR_H,
        color: pal.title_bar_bg,
    });

    // QAT icon buttons (Save, Undo, Redo, Export to PDF, Print)
    let qat_items: [(IconKind, WidgetAction, &str, bool); 5] = [
        (
            IconKind::Save,
            WidgetAction::FileSave,
            "Save (Ctrl+S)",
            true,
        ),
        (
            IconKind::Undo,
            WidgetAction::Ribbon(RibbonCommand::Undo),
            "Undo (Ctrl+Z)",
            ctrl.doc.undo_stack.can_undo(),
        ),
        (
            IconKind::Redo,
            WidgetAction::Ribbon(RibbonCommand::Redo),
            "Redo (Ctrl+Y)",
            ctrl.doc.undo_stack.can_redo(),
        ),
        (
            IconKind::Pdf,
            WidgetAction::FileExportPdfDialog,
            "Export to PDF",
            true,
        ),
        (
            IconKind::Print,
            WidgetAction::OpenBackstage(BackstageSection::Print),
            "Print (Ctrl+P)",
            true,
        ),
    ];
    let mut qx = 10.0_f32;
    for (icon, action, tip, enabled) in qat_items {
        let r = UiRect::new(qx, 4.0, 28.0, 26.0);
        if r.contains(hx, hy) && enabled {
            front.push(UiDrawCmd::FillRoundedRect {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
                radius: 4.0,
                color: Color::rgba(255, 255, 255, 36),
            });
        }
        let col = if enabled {
            pal.title_bar_fg
        } else {
            Color::rgba(255, 255, 255, 110)
        };
        draw_icon(
            &mut front,
            icon,
            r.x + 14.0,
            r.y + 13.0,
            14.0,
            col,
            pal.title_bar_muted,
        );
        if enabled {
            hits.push(HitTarget {
                rect: r,
                action,
                tooltip: tip,
            });
        }
        qx += 30.0;
    }

    // Centered Document Title + Dirty status pill
    let doc_title = ctrl.display_document_title();
    let tw = text_width_px(fonts, f_bold, 12.5, &doc_title);
    front.push(UiDrawCmd::Text {
        font_id: f_bold,
        font_size_px: 12.5,
        x: ((vw - tw) * 0.5).max(172.0),
        baseline_y: 21.5,
        color: pal.title_bar_fg,
        text: doc_title,
    });

    // Right side of Title Bar: Tell Me Command Palette + Find + Fonts + Keys + Theme Switcher
    let tell_r = UiRect::new(vw - 404.0, 4.0, 152.0, 26.0);
    front.push(UiDrawCmd::FillRoundedRect {
        x: tell_r.x,
        y: tell_r.y,
        w: tell_r.w,
        h: tell_r.h,
        radius: 4.0,
        color: if tell_r.contains(hx, hy) || ctrl.command_palette_open {
            Color::rgba(255, 255, 255, 52)
        } else {
            Color::rgba(255, 255, 255, 26)
        },
    });
    draw_icon(
        &mut front,
        IconKind::Search,
        tell_r.x + 13.0,
        tell_r.y + 13.0,
        12.0,
        pal.title_bar_fg,
        pal.title_bar_fg,
    );
    front.push(UiDrawCmd::Text {
        font_id: f_reg,
        font_size_px: 11.0,
        x: tell_r.x + 24.0,
        baseline_y: 21.0,
        color: pal.title_bar_fg,
        text: "Tell me... (Alt+Q)".to_string(),
    });
    hits.push(HitTarget {
        rect: tell_r,
        action: WidgetAction::OpenCommandPalette,
        tooltip: "Tell Me Command Palette (Alt+Q)",
    });

    let search_r = UiRect::new(vw - 246.0, 4.0, 62.0, 26.0);
    front.push(UiDrawCmd::FillRoundedRect {
        x: search_r.x,
        y: search_r.y,
        w: search_r.w,
        h: search_r.h,
        radius: 4.0,
        color: if search_r.contains(hx, hy) {
            Color::rgba(255, 255, 255, 48)
        } else {
            Color::rgba(255, 255, 255, 24)
        },
    });
    draw_icon(
        &mut front,
        IconKind::Search,
        search_r.x + 13.0,
        search_r.y + 13.0,
        12.0,
        pal.title_bar_fg,
        pal.title_bar_fg,
    );
    front.push(UiDrawCmd::Text {
        font_id: f_reg,
        font_size_px: 11.5,
        x: search_r.x + 24.0,
        baseline_y: 21.0,
        color: pal.title_bar_fg,
        text: "Find".to_string(),
    });
    hits.push(HitTarget {
        rect: search_r,
        action: WidgetAction::OpenFind {
            with_replace: false,
        },
        tooltip: "Find in Document (Ctrl+F)",
    });

    let fonts_r = UiRect::new(vw - 178.0, 4.0, 54.0, 26.0);
    front.push(UiDrawCmd::FillRoundedRect {
        x: fonts_r.x,
        y: fonts_r.y,
        w: fonts_r.w,
        h: fonts_r.h,
        radius: 4.0,
        color: if fonts_r.contains(hx, hy)
            || ctrl.modal_dialog == Some(ModalDialogKind::FontManager)
        {
            Color::rgba(255, 255, 255, 48)
        } else {
            Color::rgba(255, 255, 255, 24)
        },
    });
    front.push(UiDrawCmd::Text {
        font_id: f_bold,
        font_size_px: 11.0,
        x: fonts_r.x + 9.0,
        baseline_y: 21.0,
        color: pal.title_bar_fg,
        text: if ctrl.fonts_downloading.is_empty() {
            "Fonts".to_string()
        } else {
            "Fonts*".to_string()
        },
    });
    hits.push(HitTarget {
        rect: fonts_r,
        action: WidgetAction::OpenModalDialog(ModalDialogKind::FontManager),
        tooltip: "Global Font Manager (Download Arabic, Chinese, Korean, Office Fonts)",
    });

    let help_r = UiRect::new(vw - 118.0, 4.0, 38.0, 26.0);
    front.push(UiDrawCmd::FillRoundedRect {
        x: help_r.x,
        y: help_r.y,
        w: help_r.w,
        h: help_r.h,
        radius: 4.0,
        color: if help_r.contains(hx, hy) {
            Color::rgba(255, 255, 255, 48)
        } else {
            Color::rgba(255, 255, 255, 24)
        },
    });
    front.push(UiDrawCmd::Text {
        font_id: f_bold,
        font_size_px: 11.5,
        x: help_r.x + 8.0,
        baseline_y: 21.0,
        color: pal.title_bar_fg,
        text: "Keys".to_string(),
    });
    hits.push(HitTarget {
        rect: help_r,
        action: WidgetAction::OpenModalDialog(ModalDialogKind::Shortcuts),
        tooltip: "Keyboard Shortcuts (Ctrl+/)",
    });

    let theme_r = UiRect::new(vw - 74.0, 4.0, 64.0, 26.0);
    front.push(UiDrawCmd::FillRoundedRect {
        x: theme_r.x,
        y: theme_r.y,
        w: theme_r.w,
        h: theme_r.h,
        radius: 4.0,
        color: if theme_r.contains(hx, hy) {
            Color::rgba(255, 255, 255, 48)
        } else {
            Color::rgba(255, 255, 255, 24)
        },
    });
    draw_icon(
        &mut front,
        IconKind::Theme,
        theme_r.x + 14.0,
        theme_r.y + 13.0,
        12.0,
        pal.title_bar_fg,
        pal.title_bar_fg,
    );
    front.push(UiDrawCmd::Text {
        font_id: f_reg,
        font_size_px: 11.0,
        x: theme_r.x + 25.0,
        baseline_y: 21.0,
        color: pal.title_bar_fg,
        text: match ctrl.theme {
            UiTheme::Light => "Light",
            UiTheme::Dark | UiTheme::DarkPage => "Dark",
            UiTheme::HighContrast => "HiCon",
        }
        .to_string(),
    });
    hits.push(HitTarget {
        rect: theme_r,
        action: WidgetAction::CycleTheme,
        tooltip: "Switch Light / Dark / High Contrast Theme",
    });

    // =========================================================================
    // 3. RIBBON TAB STRIP & ELEVATED FLUENT COMMAND CARD
    // =========================================================================
    let rstate = ctrl.ribbon_state();
    if ctrl.view_mode != ViewMode::FocusMode {
        front.push(UiDrawCmd::FillRect {
            x: 0.0,
            y: TITLE_BAR_H,
            w: vw,
            h: TAB_BAR_H + RIBBON_CARD_H + 6.0,
            color: pal.chrome_bg,
        });

        // "File" signature royal-blue button
        let file_r = UiRect::new(10.0, TITLE_BAR_H + 3.0, 52.0, TAB_BAR_H - 6.0);
        front.push(UiDrawCmd::FillRoundedRect {
            x: file_r.x,
            y: file_r.y,
            w: file_r.w,
            h: file_r.h,
            radius: 4.0,
            color: if file_r.contains(hx, hy) {
                pal.accent_hover
            } else {
                pal.accent
            },
        });
        front.push(UiDrawCmd::Text {
            font_id: f_bold,
            font_size_px: 12.0,
            x: file_r.x + 15.0,
            baseline_y: file_r.y + 16.5,
            color: Color::WHITE,
            text: "File".to_string(),
        });
        hits.push(HitTarget {
            rect: file_r,
            action: WidgetAction::OpenBackstage(BackstageSection::New),
            tooltip: "File (New, Open, Save, Print, Export)",
        });

        let mut tabs: Vec<(RibbonTab, &str, &'static str, bool)> = vec![
            (RibbonTab::Home, "Home", "H", false),
            (RibbonTab::Insert, "Insert", "N", false),
            (RibbonTab::Design, "Design", "G", false),
            (RibbonTab::Layout, "Layout", "P", false),
            (RibbonTab::References, "References", "S", false),
            (RibbonTab::Mailings, "Mailings", "M", false),
            (RibbonTab::Review, "Review", "R", false),
            (RibbonTab::View, "View", "W", false),
        ];
        if rstate.contextual_tabs.contains(&RibbonTab::TableDesign) {
            tabs.push((RibbonTab::TableDesign, "Table Design", "JT", true));
            tabs.push((RibbonTab::TableLayout, "Table Layout", "JL", true));
        }
        if rstate.contextual_tabs.contains(&RibbonTab::PictureFormat) {
            tabs.push((RibbonTab::PictureFormat, "Picture Format", "JP", true));
        }
        if rstate.contextual_tabs.contains(&RibbonTab::HeaderFooter) {
            tabs.push((RibbonTab::HeaderFooter, "Header & Footer", "JH", true));
        }
        if rstate.contextual_tabs.contains(&RibbonTab::Equation) {
            tabs.push((RibbonTab::Equation, "Equation", "JE", true));
        }

        let mut keytip_positions: Vec<(f32, &'static str)> = vec![(file_r.x + file_r.w * 0.5, "F")];
        let mut tx = 70.0_f32;
        for (tab, label, keytip, is_ctx) in tabs {
            let lw = text_width_px(fonts, f_bold, 12.0, label);
            let tw_btn = (lw + 22.0).max(52.0);
            let tr = UiRect::new(tx, TITLE_BAR_H + 2.0, tw_btn, TAB_BAR_H - 3.0);
            keytip_positions.push((tr.x + tr.w * 0.5, keytip));
            let is_active = ctrl.active_tab == tab;
            if is_ctx {
                front.push(UiDrawCmd::FillRoundedRect {
                    x: tr.x,
                    y: tr.y,
                    w: tr.w,
                    h: tr.h,
                    radius: 4.0,
                    color: if is_active {
                        pal.active_bg
                    } else {
                        pal.contextual_tab_bg
                    },
                });
            } else if tr.contains(hx, hy) && !is_active {
                front.push(UiDrawCmd::FillRoundedRect {
                    x: tr.x,
                    y: tr.y,
                    w: tr.w,
                    h: tr.h,
                    radius: 4.0,
                    color: pal.hover_bg,
                });
            }
            front.push(UiDrawCmd::Text {
                font_id: if is_active { f_bold } else { f_reg },
                font_size_px: 12.0,
                x: tr.x + 11.0,
                baseline_y: tr.y + 17.5,
                color: if is_active {
                    pal.accent
                } else if is_ctx {
                    pal.contextual_tab_fg
                } else {
                    pal.text
                },
                text: label.to_string(),
            });
            if is_active {
                front.push(UiDrawCmd::FillRoundedRect {
                    x: tr.x + 8.0,
                    y: tr.y + tr.h - 2.5,
                    w: tr.w - 16.0,
                    h: 2.5,
                    radius: 1.2,
                    color: pal.accent,
                });
            }
            hits.push(HitTarget {
                rect: tr,
                action: WidgetAction::SelectTab(tab),
                tooltip: label,
            });
            tx += tw_btn + 2.0;
        }

        // Further commands of the tab, at the right end of the tab strip
        if crate::commands::menu(ctrl.active_tab).next().is_some() {
            let menu = ActivePopover::More(ctrl.active_tab);
            let more = UiRect::new(vw - 90.0, TITLE_BAR_H + 3.0, 80.0, TAB_BAR_H - 6.0);
            let open = ctrl.active_popover == Some(menu);
            front.push(UiDrawCmd::FillRoundedRect {
                x: more.x,
                y: more.y,
                w: more.w,
                h: more.h,
                radius: 4.0,
                color: if open || more.contains(hx, hy) {
                    pal.active_bg
                } else {
                    pal.hover_bg
                },
            });
            front.push(UiDrawCmd::Text {
                font_id: f_reg,
                font_size_px: 12.0,
                x: more.x + 14.0,
                baseline_y: more.y + 16.5,
                color: pal.text,
                text: "More".to_string(),
            });
            draw_icon(
                &mut front,
                IconKind::ChevronDown,
                more.x + 60.0,
                more.y + more.h * 0.5,
                9.0,
                pal.text_muted,
                pal.accent,
            );
            hits.push(HitTarget {
                rect: more,
                action: WidgetAction::TogglePopover(menu),
                tooltip: "More commands of this tab",
            });
        }

        // Elevated Rounded Ribbon Card
        let card = UiRect::new(10.0, TITLE_BAR_H + TAB_BAR_H, vw - 20.0, RIBBON_CARD_H);
        front.push(UiDrawCmd::FillRoundedRect {
            x: card.x + 1.0,
            y: card.y + 2.0,
            w: card.w,
            h: card.h,
            radius: 6.0,
            color: pal.ribbon_card_shadow,
        });
        front.push(UiDrawCmd::FillRoundedRect {
            x: card.x,
            y: card.y,
            w: card.w,
            h: card.h,
            radius: 6.0,
            color: pal.ribbon_card_bg,
        });
        front.push(UiDrawCmd::StrokeRoundedRect {
            x: card.x,
            y: card.y,
            w: card.w,
            h: card.h,
            radius: 6.0,
            width: 1.0,
            color: pal.divider,
        });

        front.push(UiDrawCmd::PushClip {
            x: card.x + 2.0,
            y: card.y + 1.0,
            w: card.w - 4.0,
            h: card.h - 2.0,
        });

        let mut ctx = RibbonDrawCtx {
            cmds: &mut front,
            hits: &mut hits,
            pal,
            fonts,
            f_reg,
            f_bold,
            f_italic,
            hx,
            hy,
            card,
        };

        match ctrl.active_tab {
            RibbonTab::Insert => draw_insert_ribbon(&mut ctx),
            RibbonTab::Design => draw_design_ribbon(&mut ctx, ctrl),
            RibbonTab::Layout => draw_layout_ribbon(&mut ctx, ctrl),
            RibbonTab::References => draw_references_ribbon(&mut ctx),
            RibbonTab::Mailings => draw_mailings_ribbon(&mut ctx, ctrl),
            RibbonTab::Review => draw_review_ribbon(&mut ctx, ctrl),
            RibbonTab::View => draw_view_ribbon(&mut ctx, ctrl),
            RibbonTab::TableDesign => draw_table_design_ribbon(&mut ctx, ctrl),
            RibbonTab::TableLayout => draw_table_layout_ribbon(&mut ctx, ctrl),
            RibbonTab::PictureFormat => draw_picture_format_ribbon(&mut ctx, ctrl),
            RibbonTab::HeaderFooter => draw_header_footer_ribbon(&mut ctx, ctrl),
            RibbonTab::Equation => draw_equation_ribbon(&mut ctx),
            _ => draw_home_ribbon(&mut ctx, ctrl, &rstate),
        }

        front.push(UiDrawCmd::PopClip);

        if ctrl.keytips_active && !ctrl.backstage_open {
            draw_keytips(&mut front, &keytip_positions, f_bold);
        }
    }

    // =========================================================================
    // 4. HORIZONTAL RULER (aligned pixel-for-pixel with active page margins)
    // =========================================================================
    if ruler_h > 0.0 {
        let ry = ribbon_h;
        front.push(UiDrawCmd::FillRect {
            x: nav_w,
            y: ry,
            w: vw - nav_w - comments_w,
            h: ruler_h,
            color: pal.chrome_bg,
        });
        front.push(UiDrawCmd::StrokeLine {
            x0: nav_w,
            y0: ry + ruler_h - 0.5,
            x1: vw - comments_w,
            y1: ry + ruler_h - 0.5,
            width: 1.0,
            color: pal.divider,
        });

        if let Some(first_page) = ctrl.layout.pages.first() {
            let pw = first_page.width.to_px_f32(dpi);
            let ml = first_page.body_rect.x.to_px_f32(dpi);
            let bw = first_page.body_rect.width.to_px_f32(dpi);
            let mr_x = page_left_px + ml + bw;
            let bar_y = ry + 4.0;
            let bar_h = ruler_h - 8.0;

            // Margin grey bands + white printable band
            front.push(UiDrawCmd::FillRect {
                x: page_left_px,
                y: bar_y,
                w: pw,
                h: bar_h,
                color: pal.ruler_margin_bg,
            });
            front.push(UiDrawCmd::FillRect {
                x: page_left_px + ml,
                y: bar_y,
                w: bw,
                h: bar_h,
                color: pal.ruler_bg,
            });
            front.push(UiDrawCmd::StrokeRect {
                x: page_left_px,
                y: bar_y,
                w: pw,
                h: bar_h,
                width: 0.8,
                color: pal.border,
            });

            // Inch numbers & quarter-inch ticks
            let inch_px = Twip(Twip::PER_INCH).to_px_f32(dpi);
            if inch_px >= 24.0 {
                let body_inches = (bw / inch_px).floor() as i32;
                for inch in 0..=body_inches {
                    let ix = page_left_px + ml + (inch as f32) * inch_px;
                    if inch > 0 && ix < mr_x - 6.0 {
                        front.push(UiDrawCmd::Text {
                            font_id: f_reg,
                            font_size_px: 9.5,
                            x: ix - 3.0,
                            baseline_y: bar_y + bar_h - 3.5,
                            color: pal.ruler_tick,
                            text: inch.to_string(),
                        });
                    }
                    for q in 1..4 {
                        let qx = ix + (q as f32) * inch_px * 0.25;
                        if qx < mr_x - 2.0 {
                            let th = if q == 2 { 6.0 } else { 3.5 };
                            front.push(UiDrawCmd::StrokeLine {
                                x0: qx,
                                y0: bar_y + (bar_h - th) * 0.5,
                                x1: qx,
                                y1: bar_y + f32::midpoint(bar_h, th),
                                width: 0.8,
                                color: pal.ruler_tick,
                            });
                        }
                    }
                }
            }

            // Active paragraph indent handles + tab stops
            let head_para = ctrl.doc.selection.head.paragraph;
            let resolved_ppr = ctrl.doc.resolve_paragraph_props(head_para);
            let left_ind = resolved_ppr
                .as_ref()
                .map_or(0.0, |p| p.indent_left.to_px_f32(dpi));
            let first_ind = resolved_ppr
                .as_ref()
                .map_or(0.0, |p| p.first_line_indent.to_px_f32(dpi));

            if let Some(rp) = &resolved_ppr {
                for tab in &rp.tabs {
                    let tx = page_left_px + ml + tab.position.to_px_f32(dpi);
                    if tx >= page_left_px + ml && tx <= mr_x {
                        front.push(UiDrawCmd::StrokeLine {
                            x0: tx,
                            y0: bar_y + 4.0,
                            x1: tx,
                            y1: bar_y + bar_h - 2.0,
                            width: 1.5,
                            color: pal.text,
                        });
                        front.push(UiDrawCmd::StrokeLine {
                            x0: tx,
                            y0: bar_y + bar_h - 2.0,
                            x1: tx + 5.0,
                            y1: bar_y + bar_h - 2.0,
                            width: 1.5,
                            color: pal.text,
                        });
                    }
                }
            }

            // Clickable ruler track to add Left Tab Stop
            hits.push(HitTarget {
                rect: UiRect::new(page_left_px + ml, ry, bw, ruler_h),
                action: WidgetAction::RulerTrackClick(page_left_px + ml),
                tooltip: "Click ruler to add Tab Stop",
            });

            // First-line indent top triangle (draggable!)
            let fl_x = page_left_px + ml + left_ind + first_ind;
            front.push(UiDrawCmd::FillPolygon {
                points: vec![
                    (fl_x - 5.0, ry + 1.0),
                    (fl_x + 5.0, ry + 1.0),
                    (fl_x, ry + 9.0),
                ],
                color: pal.accent,
            });
            hits.push(HitTarget {
                rect: UiRect::new(fl_x - 7.0, ry, 14.0, 11.0),
                action: WidgetAction::RulerFirstLineHandle,
                tooltip: "Drag First-Line Indent",
            });

            // Left indent bottom triangle (draggable!)
            let li_x = page_left_px + ml + left_ind;
            front.push(UiDrawCmd::FillPolygon {
                points: vec![
                    (li_x, ry + ruler_h - 10.0),
                    (li_x - 5.0, ry + ruler_h - 2.0),
                    (li_x + 5.0, ry + ruler_h - 2.0),
                ],
                color: pal.accent,
            });
            hits.push(HitTarget {
                rect: UiRect::new(li_x - 7.0, ry + 11.0, 14.0, 13.0),
                action: WidgetAction::RulerLeftIndentHandle,
                tooltip: "Drag Left Indent",
            });
        }
    }

    // =========================================================================
    // 5. LEFT NAVIGATION PANE (Headings Outline)
    // =========================================================================
    if nav_w > 0.0 {
        let nr = UiRect::new(0.0, ribbon_h, nav_w, canvas_bottom - ribbon_h);
        front.push(UiDrawCmd::FillRect {
            x: nr.x,
            y: nr.y,
            w: nr.w,
            h: nr.h,
            color: pal.panel_bg,
        });
        front.push(UiDrawCmd::StrokeLine {
            x0: nr.w - 0.5,
            y0: nr.y,
            x1: nr.w - 0.5,
            y1: nr.y + nr.h,
            width: 1.0,
            color: pal.divider,
        });
        front.push(UiDrawCmd::Text {
            font_id: f_bold,
            font_size_px: 13.0,
            x: 14.0,
            baseline_y: nr.y + 24.0,
            color: pal.text,
            text: "Navigation".to_string(),
        });
        // Close X
        let close_r = UiRect::new(nav_w - 28.0, nr.y + 8.0, 20.0, 20.0);
        if close_r.contains(hx, hy) {
            front.push(UiDrawCmd::FillRoundedRect {
                x: close_r.x,
                y: close_r.y,
                w: close_r.w,
                h: close_r.h,
                radius: 4.0,
                color: pal.hover_bg,
            });
        }
        front.push(UiDrawCmd::Text {
            font_id: f_bold,
            font_size_px: 12.0,
            x: close_r.x + 6.0,
            baseline_y: close_r.y + 14.5,
            color: pal.text_muted,
            text: "x".to_string(),
        });
        hits.push(HitTarget {
            rect: close_r,
            action: WidgetAction::ToggleNavigationPane,
            tooltip: "Close Navigation Pane",
        });

        front.push(UiDrawCmd::Text {
            font_id: f_bold,
            font_size_px: 11.0,
            x: 14.0,
            baseline_y: nr.y + 46.0,
            color: pal.accent,
            text: "Headings".to_string(),
        });
        front.push(UiDrawCmd::StrokeLine {
            x0: 14.0,
            y0: nr.y + 52.0,
            x1: 72.0,
            y1: nr.y + 52.0,
            width: 2.0,
            color: pal.accent,
        });

        let headings = ctrl.navigation_headings();
        let mut hy_row = nr.y + 62.0;
        if headings.is_empty() {
            front.push(UiDrawCmd::Text {
                font_id: f_italic,
                font_size_px: 11.0,
                x: 14.0,
                baseline_y: hy_row + 14.0,
                color: pal.text_muted,
                text: "Apply Heading 1-3 styles".to_string(),
            });
            front.push(UiDrawCmd::Text {
                font_id: f_italic,
                font_size_px: 11.0,
                x: 14.0,
                baseline_y: hy_row + 30.0,
                color: pal.text_muted,
                text: "to build an outline.".to_string(),
            });
        } else {
            for h in headings {
                if hy_row + 26.0 > nr.y + nr.h {
                    break;
                }
                let hr = UiRect::new(8.0, hy_row, nav_w - 16.0, 26.0);
                let active = ctrl.doc.selection.head.paragraph == h.paragraph;
                if active || hr.contains(hx, hy) {
                    front.push(UiDrawCmd::FillRoundedRect {
                        x: hr.x,
                        y: hr.y,
                        w: hr.w,
                        h: hr.h,
                        radius: 4.0,
                        color: if active { pal.active_bg } else { pal.hover_bg },
                    });
                }
                let indent = f32::from(h.level.min(4)) * 12.0;
                let truncated: String = h.title.chars().take(24).collect();
                front.push(UiDrawCmd::Text {
                    font_id: if h.level == 0 { f_bold } else { f_reg },
                    font_size_px: 11.5,
                    x: hr.x + 8.0 + indent,
                    baseline_y: hr.y + 17.0,
                    color: if active { pal.accent } else { pal.text },
                    text: if truncated.is_empty() {
                        "(Untitled Heading)".to_string()
                    } else {
                        truncated
                    },
                });
                hits.push(HitTarget {
                    rect: hr,
                    action: WidgetAction::JumpToHeading(h.paragraph),
                    tooltip: "Jump to heading",
                });
                hy_row += 28.0;
            }
        }
    }

    // =========================================================================
    // 6. RIGHT COMMENTS PANE
    // =========================================================================
    if comments_w > 0.0 {
        let cr = UiRect::new(
            vw - comments_w,
            ribbon_h,
            comments_w,
            canvas_bottom - ribbon_h,
        );
        front.push(UiDrawCmd::FillRect {
            x: cr.x,
            y: cr.y,
            w: cr.w,
            h: cr.h,
            color: pal.panel_bg,
        });
        front.push(UiDrawCmd::StrokeLine {
            x0: cr.x + 0.5,
            y0: cr.y,
            x1: cr.x + 0.5,
            y1: cr.y + cr.h,
            width: 1.0,
            color: pal.divider,
        });
        front.push(UiDrawCmd::Text {
            font_id: f_bold,
            font_size_px: 13.0,
            x: cr.x + 14.0,
            baseline_y: cr.y + 24.0,
            color: pal.text,
            text: format!("Comments ({})", ctrl.doc.comments.len()),
        });
        let close_r = UiRect::new(vw - 28.0, cr.y + 8.0, 20.0, 20.0);
        if close_r.contains(hx, hy) {
            front.push(UiDrawCmd::FillRoundedRect {
                x: close_r.x,
                y: close_r.y,
                w: close_r.w,
                h: close_r.h,
                radius: 4.0,
                color: pal.hover_bg,
            });
        }
        front.push(UiDrawCmd::Text {
            font_id: f_bold,
            font_size_px: 12.0,
            x: close_r.x + 6.0,
            baseline_y: close_r.y + 14.5,
            color: pal.text_muted,
            text: "x".to_string(),
        });
        hits.push(HitTarget {
            rect: close_r,
            action: WidgetAction::ToggleCommentsPane,
            tooltip: "Close Comments Pane",
        });

        let mut cy = cr.y + 40.0;
        if ctrl.doc.comments.is_empty() {
            front.push(UiDrawCmd::Text {
                font_id: f_italic,
                font_size_px: 11.5,
                x: cr.x + 14.0,
                baseline_y: cy + 16.0,
                color: pal.text_muted,
                text: "No comments yet.".to_string(),
            });
            front.push(UiDrawCmd::Text {
                font_id: f_italic,
                font_size_px: 11.0,
                x: cr.x + 14.0,
                baseline_y: cy + 34.0,
                color: pal.text_muted,
                text: "Use Review > New Comment.".to_string(),
            });
        } else {
            for (cid, is_reply) in comment_order(ctrl, ((cr.h - 40.0) / 100.0) as usize) {
                let Some(cm) = ctrl.doc.comments.get(&cid) else {
                    continue;
                };
                if cy + 84.0 > cr.y + cr.h {
                    break;
                }
                let indent = if is_reply { 14.0 } else { 0.0 };
                let card_r =
                    UiRect::new(cr.x + 10.0 + indent, cy, comments_w - 20.0 - indent, 92.0);
                front.push(UiDrawCmd::FillRoundedRect {
                    x: card_r.x,
                    y: card_r.y,
                    w: card_r.w,
                    h: card_r.h,
                    radius: 6.0,
                    color: pal.ribbon_card_bg,
                });
                front.push(UiDrawCmd::StrokeRoundedRect {
                    x: card_r.x,
                    y: card_r.y,
                    w: card_r.w,
                    h: card_r.h,
                    radius: 6.0,
                    width: 1.0,
                    color: if cm.resolved { pal.divider } else { pal.accent },
                });
                let badge = if cm.resolved { " (Resolved)" } else { "" };
                front.push(UiDrawCmd::Text {
                    font_id: f_bold,
                    font_size_px: 11.5,
                    x: card_r.x + 10.0,
                    baseline_y: card_r.y + 18.0,
                    color: pal.accent,
                    text: format!("{}{badge}", cm.author),
                });
                let chars: Vec<char> = cm.text.replace('\n', " ").chars().collect();
                let line1: String = chars.iter().take(30).collect();
                let line2: String = chars.iter().skip(30).take(30).collect();
                front.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 11.0,
                    x: card_r.x + 10.0,
                    baseline_y: card_r.y + 36.0,
                    color: pal.text,
                    text: line1,
                });
                if !line2.is_empty() {
                    front.push(UiDrawCmd::Text {
                        font_id: f_reg,
                        font_size_px: 11.0,
                        x: card_r.x + 10.0,
                        baseline_y: card_r.y + 52.0,
                        color: pal.text,
                        text: line2,
                    });
                }

                let res_r = UiRect::new(card_r.x + 10.0, card_r.y + 64.0, 74.0, 20.0);
                front.push(UiDrawCmd::FillRoundedRect {
                    x: res_r.x,
                    y: res_r.y,
                    w: res_r.w,
                    h: res_r.h,
                    radius: 3.0,
                    color: if res_r.contains(hx, hy) {
                        pal.active_bg
                    } else {
                        pal.hover_bg
                    },
                });
                front.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 10.5,
                    x: res_r.x + 8.0,
                    baseline_y: res_r.y + 14.0,
                    color: pal.text,
                    text: if cm.resolved { "Reopen" } else { "Resolve" }.to_string(),
                });
                hits.push(HitTarget {
                    rect: res_r,
                    action: WidgetAction::ResolveComment(cid),
                    tooltip: "Toggle comment resolved state",
                });

                let del_r = UiRect::new(card_r.x + 92.0, card_r.y + 64.0, 56.0, 20.0);
                front.push(UiDrawCmd::FillRoundedRect {
                    x: del_r.x,
                    y: del_r.y,
                    w: del_r.w,
                    h: del_r.h,
                    radius: 3.0,
                    color: if del_r.contains(hx, hy) {
                        pal.hover_bg
                    } else {
                        pal.panel_bg
                    },
                });
                front.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 10.5,
                    x: del_r.x + 10.0,
                    baseline_y: del_r.y + 14.0,
                    color: pal.danger,
                    text: "Delete".to_string(),
                });
                hits.push(HitTarget {
                    rect: del_r,
                    action: WidgetAction::DeleteComment(cid),
                    tooltip: "Delete comment",
                });

                cy += 100.0;
            }
        }
    }

    // =========================================================================
    // 7. VERTICAL SCROLLBAR
    // =========================================================================
    let sb_x = canvas_left + canvas_w;
    let sb_r = UiRect::new(sb_x, canvas_top, SCROLLBAR_W, canvas_h);
    front.push(UiDrawCmd::FillRect {
        x: sb_r.x,
        y: sb_r.y,
        w: sb_r.w,
        h: sb_r.h,
        color: pal.chrome_bg,
    });
    let max_scroll = (total_content_h - canvas_h).max(0.0);
    if max_scroll > 1.0 {
        let thumb_h = ((canvas_h / total_content_h) * canvas_h).clamp(32.0, canvas_h - 8.0);
        let frac = (ctrl.scroll_y_px / max_scroll).clamp(0.0, 1.0);
        let thumb_y = canvas_top + 4.0 + frac * (canvas_h - thumb_h - 8.0);
        front.push(UiDrawCmd::FillRoundedRect {
            x: sb_x + 3.0,
            y: thumb_y,
            w: SCROLLBAR_W - 6.0,
            h: thumb_h,
            radius: 4.0,
            color: if sb_r.contains(hx, hy) {
                pal.text_muted
            } else {
                pal.border
            },
        });
        hits.push(HitTarget {
            rect: sb_r,
            action: WidgetAction::ScrollbarTrackClick(canvas_top),
            tooltip: "Scroll document",
        });
    }

    // =========================================================================
    // 8. RICH INTERACTIVE STATUS BAR
    // =========================================================================
    let sy = canvas_bottom;
    front.push(UiDrawCmd::FillRect {
        x: 0.0,
        y: sy,
        w: vw,
        h: status_h,
        color: pal.status_bg,
    });
    front.push(UiDrawCmd::StrokeLine {
        x0: 0.0,
        y0: sy + 0.5,
        x1: vw,
        y1: sy + 0.5,
        width: 1.0,
        color: pal.divider,
    });

    let active_page = caret.map_or(1, |(pi, _)| pi + 1);
    let page_lbl = format!("Page {active_page} of {}", ctrl.layout.pages.len().max(1));
    front.push(UiDrawCmd::Text {
        font_id: f_reg,
        font_size_px: 11.0,
        x: 14.0,
        baseline_y: sy + 18.0,
        color: pal.status_fg,
        text: page_lbl,
    });

    let words_lbl = format!("{} words", ctrl.stats.words);
    let words_r = UiRect::new(102.0, sy + 4.0, 78.0, 20.0);
    if words_r.contains(hx, hy) {
        front.push(UiDrawCmd::FillRoundedRect {
            x: words_r.x,
            y: words_r.y,
            w: words_r.w,
            h: words_r.h,
            radius: 3.0,
            color: pal.hover_bg,
        });
    }
    front.push(UiDrawCmd::Text {
        font_id: f_reg,
        font_size_px: 11.0,
        x: 108.0,
        baseline_y: sy + 18.0,
        color: pal.status_fg,
        text: words_lbl,
    });
    hits.push(HitTarget {
        rect: words_r,
        action: WidgetAction::OpenModalDialog(ModalDialogKind::WordCount),
        tooltip: "Word Count Statistics (Ctrl+Shift+G)",
    });

    // Clickable Track Changes status pill
    let tc_r = UiRect::new(186.0, sy + 4.0, 126.0, 20.0);
    if tc_r.contains(hx, hy) || ctrl.doc.track_changes {
        front.push(UiDrawCmd::FillRoundedRect {
            x: tc_r.x,
            y: tc_r.y,
            w: tc_r.w,
            h: tc_r.h,
            radius: 3.0,
            color: if ctrl.doc.track_changes {
                pal.active_bg
            } else {
                pal.hover_bg
            },
        });
    }
    front.push(UiDrawCmd::Text {
        font_id: if ctrl.doc.track_changes {
            f_bold
        } else {
            f_reg
        },
        font_size_px: 11.0,
        x: tc_r.x + 8.0,
        baseline_y: sy + 18.0,
        color: if ctrl.doc.track_changes {
            pal.danger
        } else {
            pal.status_fg
        },
        text: if ctrl.doc.track_changes {
            "Track Changes: On"
        } else {
            "Track Changes: Off"
        }
        .to_string(),
    });
    hits.push(HitTarget {
        rect: tc_r,
        action: WidgetAction::Ribbon(RibbonCommand::ToggleTrackChanges),
        tooltip: "Toggle Track Changes",
    });

    // Proofing status indicator
    let spell_r = UiRect::new(320.0, sy + 4.0, 96.0, 20.0);
    front.push(UiDrawCmd::Text {
        font_id: f_reg,
        font_size_px: 11.0,
        x: spell_r.x + 4.0,
        baseline_y: sy + 18.0,
        color: if !ctrl.spellcheck_enabled {
            pal.text_muted
        } else if ctrl.spell_issues.is_empty() {
            pal.success
        } else {
            pal.spell_red
        },
        text: if !ctrl.spellcheck_enabled {
            "Proofing: Off".to_string()
        } else if ctrl.spell_issues.is_empty() {
            "Proofing: OK".to_string()
        } else {
            format!("{} spelling", ctrl.spell_issues.len())
        },
    });
    hits.push(HitTarget {
        rect: spell_r,
        action: WidgetAction::ToggleSpellcheck,
        tooltip: "Toggle Live Spellcheck",
    });

    // Status message / toast
    if let Some(msg) = &ctrl.status_message {
        front.push(UiDrawCmd::Text {
            font_id: f_bold,
            font_size_px: 11.0,
            x: 428.0,
            baseline_y: sy + 18.0,
            color: pal.accent,
            text: msg.clone(),
        });
    }

    // Right side of Status Bar: View Modes + Zoom Slider
    let view_modes = [
        (ViewMode::PrintLayout, "Print"),
        (ViewMode::WebLayout, "Web"),
        (ViewMode::FocusMode, "Focus"),
    ];
    let mut vx = vw - 350.0;
    for (vm, lbl) in view_modes {
        let vr = UiRect::new(vx, sy + 3.0, 46.0, 22.0);
        let active = ctrl.view_mode == vm;
        if active || vr.contains(hx, hy) {
            front.push(UiDrawCmd::FillRoundedRect {
                x: vr.x,
                y: vr.y,
                w: vr.w,
                h: vr.h,
                radius: 3.0,
                color: if active { pal.active_bg } else { pal.hover_bg },
            });
        }
        front.push(UiDrawCmd::Text {
            font_id: if active { f_bold } else { f_reg },
            font_size_px: 10.5,
            x: vr.x + 8.0,
            baseline_y: sy + 17.5,
            color: if active { pal.accent } else { pal.status_fg },
            text: lbl.to_string(),
        });
        hits.push(HitTarget {
            rect: vr,
            action: WidgetAction::SetViewMode(vm),
            tooltip: "Switch document view mode",
        });
        vx += 48.0;
    }

    // Zoom `-` [===o===] `+` `100%`
    let zm_r = UiRect::new(vw - 196.0, sy + 4.0, 20.0, 20.0);
    front.push(UiDrawCmd::Text {
        font_id: f_bold,
        font_size_px: 13.0,
        x: zm_r.x + 7.0,
        baseline_y: sy + 18.0,
        color: pal.status_fg,
        text: "-".to_string(),
    });
    hits.push(HitTarget {
        rect: zm_r,
        action: WidgetAction::ZoomDelta(-10),
        tooltip: "Zoom Out",
    });

    let slider_r = UiRect::new(vw - 172.0, sy + 6.0, 96.0, 16.0);
    front.push(UiDrawCmd::StrokeLine {
        x0: slider_r.x,
        y0: sy + 14.0,
        x1: slider_r.x + slider_r.w,
        y1: sy + 14.0,
        width: 2.0,
        color: pal.border,
    });
    let z_frac = ((f32::from(ctrl.zoom_percent) - 50.0) / 200.0).clamp(0.0, 1.0);
    let thumb_x = slider_r.x + z_frac * slider_r.w;
    front.push(UiDrawCmd::FillRoundedRect {
        x: thumb_x - 4.0,
        y: sy + 8.0,
        w: 8.0,
        h: 12.0,
        radius: 3.0,
        color: pal.accent,
    });
    hits.push(HitTarget {
        rect: slider_r,
        action: WidgetAction::ZoomSliderClick(slider_r.x),
        tooltip: "Drag or click Zoom slider",
    });

    let zp_r = UiRect::new(vw - 72.0, sy + 4.0, 20.0, 20.0);
    front.push(UiDrawCmd::Text {
        font_id: f_bold,
        font_size_px: 13.0,
        x: zp_r.x + 5.0,
        baseline_y: sy + 18.0,
        color: pal.status_fg,
        text: "+".to_string(),
    });
    hits.push(HitTarget {
        rect: zp_r,
        action: WidgetAction::ZoomDelta(10),
        tooltip: "Zoom In",
    });

    let zpct_r = UiRect::new(vw - 50.0, sy + 3.0, 44.0, 22.0);
    if zpct_r.contains(hx, hy) {
        front.push(UiDrawCmd::FillRoundedRect {
            x: zpct_r.x,
            y: zpct_r.y,
            w: zpct_r.w,
            h: zpct_r.h,
            radius: 3.0,
            color: pal.hover_bg,
        });
    }
    front.push(UiDrawCmd::Text {
        font_id: f_reg,
        font_size_px: 11.0,
        x: zpct_r.x + 6.0,
        baseline_y: sy + 18.0,
        color: pal.status_fg,
        text: format!("{}%", ctrl.zoom_percent),
    });
    hits.push(HitTarget {
        rect: zpct_r,
        action: WidgetAction::SetZoom(100),
        tooltip: "Reset zoom to 100%",
    });

    // =========================================================================
    // 9. CONTEXTUAL MINI-TOOLBAR ON SELECTION
    // =========================================================================
    if ctrl.show_mini_toolbar
        && !ctrl.doc.selection.is_collapsed()
        && !ctrl.backstage_open
        && ctrl.context_menu.is_none()
        && ctrl.modal_dialog.is_none()
        && !ctrl.command_palette_open
    {
        draw_mini_toolbar(
            &mut front, &mut hits, ctrl, pal, f_reg, f_bold, f_italic, vw, canvas_top, hx, hy,
        );
    }

    // =========================================================================
    // 10. FLOATING FIND & REPLACE BAR
    // =========================================================================
    if ctrl.find_open && !ctrl.backstage_open {
        draw_find_bar(
            &mut front,
            &mut hits,
            ctrl,
            pal,
            f_reg,
            f_bold,
            canvas_left + canvas_w - 410.0,
            canvas_top + 10.0,
            hx,
            hy,
        );
    }

    // =========================================================================
    // 11. INLINE MODAL (EQUATION / NEW COMMENT / HYPERLINK / MERGE FIELD)
    // =========================================================================
    if let Some(kind) = ctrl.inline_modal
        && !ctrl.backstage_open
    {
        draw_inline_modal(
            &mut front,
            &mut hits,
            ctrl,
            kind,
            pal,
            f_reg,
            f_bold,
            f_mono,
            vw,
            canvas_top + 36.0,
            hx,
            hy,
        );
    }

    // =========================================================================
    // 12. DROPDOWN POPOVERS
    // =========================================================================
    if let Some(pop) = ctrl.active_popover
        && !ctrl.backstage_open
    {
        draw_popover(
            &mut front, &mut hits, ctrl, pop, pal, f_reg, f_bold, f_serif, f_mono, hx, hy,
        );
    }

    // =========================================================================
    // 13. RIGHT-CLICK CONTEXT MENU
    // =========================================================================
    if let Some(menu) = &ctrl.context_menu
        && !ctrl.backstage_open
    {
        draw_context_menu(
            &mut front, &mut hits, menu, pal, f_reg, f_bold, vw, vh, hx, hy,
        );
    }

    // =========================================================================
    // 14. "TELL ME" COMMAND PALETTE (`Alt+Q`)
    // =========================================================================
    if ctrl.command_palette_open && !ctrl.backstage_open {
        draw_command_palette(&mut front, &mut hits, ctrl, pal, f_reg, f_bold, vw, hx, hy);
    }

    // =========================================================================
    // 15. MODAL DIALOGS (Font / Paragraph / Page Setup / Word Count / Shortcuts)
    // =========================================================================
    if let Some(dlg) = ctrl.modal_dialog
        && !ctrl.backstage_open
    {
        draw_modal_dialog(
            &mut front, &mut hits, ctrl, dlg, pal, f_reg, f_bold, vw, vh, hx, hy,
        );
    }

    // =========================================================================
    // 16. FULL-WINDOW WORD BACKSTAGE VIEW (`File` Tab)
    // =========================================================================
    if ctrl.backstage_open {
        // It covers the whole window; the Print page shows other pages than the document.
        hits.clear();
        front.clear();
        behind.clear();
        page_overlays.clear();
        if let Some(sheet) = ctrl.print.as_ref().and_then(|p| p.preview(vw, vh)) {
            draw_sheet(&mut behind, sheet.sheet, pal.page_shadow);
        }
        draw_backstage(
            &mut front, &mut hits, ctrl, pal, f_reg, f_bold, vw, vh, hx, hy,
        );
        if let Some(panel) = &ctrl.print {
            let mut paint = Paint {
                cmds: &mut front,
                hits: &mut hits,
                fonts,
                pal,
                regular: f_reg,
                bold: f_bold,
                pointer: (hx, hy),
                caret: ctrl.caret_visible,
            };
            draw_print_page(&mut paint, panel, vw, vh);
        }
    }

    // =========================================================================
    // 16b. BUILT-IN FILE DIALOG
    // =========================================================================
    if let Some(fb) = &ctrl.file_browser {
        hits.clear();
        let mut paint = Paint {
            cmds: &mut front,
            hits: &mut hits,
            fonts,
            pal,
            regular: f_reg,
            bold: f_bold,
            pointer: (hx, hy),
            caret: ctrl.caret_visible,
        };
        draw_file_browser(&mut paint, fb, vw, vh);
    }

    // =========================================================================
    // 17. FLUENT HOVER TOOLTIP (topmost)
    // =========================================================================
    if ctrl.context_menu.is_none() && !ctrl.command_palette_open {
        draw_hover_tooltip(&mut front, &hits, fonts, pal, f_reg, vw, vh, hx, hy);
    }

    UiFrame {
        behind,
        page_overlays,
        front,
        hits,
        canvas_rect,
        page_left_px,
        page_width_px: first_pw,
        total_content_h,
    }
}

struct RibbonDrawCtx<'a> {
    cmds: &'a mut Vec<UiDrawCmd>,
    hits: &'a mut Vec<HitTarget>,
    pal: WordPalette,
    fonts: &'a FontDatabase,
    f_reg: FontId,
    f_bold: FontId,
    f_italic: FontId,
    hx: f32,
    hy: f32,
    card: UiRect,
}

impl RibbonDrawCtx<'_> {
    fn group_footer(&mut self, x0: f32, width: f32, title: &str, draw_sep: bool) {
        let tw = text_width_px(self.fonts, self.f_reg, 10.0, title);
        let cx = x0 + ((width - tw) * 0.5).max(2.0);
        self.cmds.push(UiDrawCmd::Text {
            font_id: self.f_reg,
            font_size_px: 10.0,
            x: cx,
            baseline_y: self.card.y + self.card.h - 6.0,
            color: self.pal.text_muted,
            text: title.to_string(),
        });
        if draw_sep {
            let sx = x0 + width + 4.0;
            self.cmds.push(UiDrawCmd::StrokeLine {
                x0: sx,
                y0: self.card.y + 8.0,
                x1: sx,
                y1: self.card.y + self.card.h - 8.0,
                width: 1.0,
                color: self.pal.divider,
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn large_btn(
        &mut self,
        x: f32,
        w: f32,
        icon: IconKind,
        label: &str,
        active: bool,
        action: WidgetAction,
        tooltip: &'static str,
    ) {
        let r = UiRect::new(x, self.card.y + 6.0, w, 68.0);
        let hovered = r.contains(self.hx, self.hy);
        if active || hovered {
            self.cmds.push(UiDrawCmd::FillRoundedRect {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
                radius: 4.0,
                color: if active {
                    self.pal.active_bg
                } else {
                    self.pal.hover_bg
                },
            });
            if active {
                self.cmds.push(UiDrawCmd::StrokeRoundedRect {
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                    radius: 4.0,
                    width: 1.0,
                    color: self.pal.active_border,
                });
            }
        }
        draw_icon(
            self.cmds,
            icon,
            r.x + r.w * 0.5,
            r.y + 24.0,
            24.0,
            if active {
                self.pal.accent
            } else {
                self.pal.text
            },
            self.pal.accent,
        );
        let lw = text_width_px(self.fonts, self.f_reg, 10.5, label);
        self.cmds.push(UiDrawCmd::Text {
            font_id: if active { self.f_bold } else { self.f_reg },
            font_size_px: 10.5,
            x: r.x + ((r.w - lw) * 0.5).max(2.0),
            baseline_y: r.y + 56.0,
            color: if active {
                self.pal.accent
            } else {
                self.pal.text
            },
            text: label.to_string(),
        });
        self.hits.push(HitTarget {
            rect: r,
            action,
            tooltip,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn small_btn(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        label: &str,
        font_id: FontId,
        active: bool,
        action: WidgetAction,
        tooltip: &'static str,
    ) {
        let r = UiRect::new(x, y, w, h);
        let hovered = r.contains(self.hx, self.hy);
        if active || hovered {
            self.cmds.push(UiDrawCmd::FillRoundedRect {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
                radius: 4.0,
                color: if active {
                    self.pal.active_bg
                } else {
                    self.pal.hover_bg
                },
            });
            if active {
                self.cmds.push(UiDrawCmd::StrokeRoundedRect {
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                    radius: 4.0,
                    width: 1.0,
                    color: self.pal.active_border,
                });
            }
        }
        let lw = text_width_px(self.fonts, font_id, 11.5, label);
        self.cmds.push(UiDrawCmd::Text {
            font_id,
            font_size_px: 11.5,
            x: r.x + ((r.w - lw) * 0.5).max(3.0),
            baseline_y: r.y + h * 0.68,
            color: if active {
                self.pal.accent
            } else {
                self.pal.text
            },
            text: label.to_string(),
        });
        self.hits.push(HitTarget {
            rect: r,
            action,
            tooltip,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn small_icon_btn(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        icon: IconKind,
        label: Option<&str>,
        active: bool,
        action: WidgetAction,
        tooltip: &'static str,
    ) {
        let r = UiRect::new(x, y, w, h);
        let hovered = r.contains(self.hx, self.hy);
        if active || hovered {
            self.cmds.push(UiDrawCmd::FillRoundedRect {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
                radius: 4.0,
                color: if active {
                    self.pal.active_bg
                } else {
                    self.pal.hover_bg
                },
            });
            if active {
                self.cmds.push(UiDrawCmd::StrokeRoundedRect {
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                    radius: 4.0,
                    width: 1.0,
                    color: self.pal.active_border,
                });
            }
        }
        let ic_cx = if label.is_some() {
            r.x + 13.0
        } else {
            r.x + r.w * 0.5
        };
        draw_icon(
            self.cmds,
            icon,
            ic_cx,
            r.y + r.h * 0.5,
            13.0,
            if active {
                self.pal.accent
            } else {
                self.pal.text
            },
            self.pal.accent,
        );
        if let Some(txt) = label {
            self.cmds.push(UiDrawCmd::Text {
                font_id: self.f_reg,
                font_size_px: 11.0,
                x: r.x + 24.0,
                baseline_y: r.y + r.h * 0.68,
                color: if active {
                    self.pal.accent
                } else {
                    self.pal.text
                },
                text: txt.to_string(),
            });
        }
        self.hits.push(HitTarget {
            rect: r,
            action,
            tooltip,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn dropdown_box(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        text: &str,
        open: bool,
        action: WidgetAction,
        tooltip: &'static str,
    ) {
        let r = UiRect::new(x, y, w, h);
        self.cmds.push(UiDrawCmd::FillRoundedRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius: 4.0,
            color: if open {
                self.pal.active_bg
            } else if r.contains(self.hx, self.hy) {
                self.pal.hover_bg
            } else {
                self.pal.input_bg
            },
        });
        self.cmds.push(UiDrawCmd::StrokeRoundedRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius: 4.0,
            width: 1.0,
            color: if open {
                self.pal.accent
            } else {
                self.pal.border
            },
        });
        self.cmds.push(UiDrawCmd::Text {
            font_id: self.f_reg,
            font_size_px: 11.5,
            x: r.x + 7.0,
            baseline_y: r.y + h * 0.68,
            color: self.pal.text,
            text: text.to_string(),
        });
        draw_icon(
            self.cmds,
            IconKind::ChevronDown,
            r.x + r.w - 10.0,
            r.y + h * 0.52,
            9.0,
            self.pal.text_muted,
            self.pal.accent,
        );
        self.hits.push(HitTarget {
            rect: r,
            action,
            tooltip,
        });
    }
}

fn draw_home_ribbon(
    ctx: &mut RibbonDrawCtx<'_>,
    ctrl: &AppController,
    rstate: &crate::controller::RibbonState,
) {
    let top_row = ctx.card.y + 8.0;
    let bot_row = ctx.card.y + 42.0;
    let mut x = ctx.card.x + 8.0;

    // 1. Clipboard group (Paste + Paste Mode dropdown + Cut + Copy + Format Painter)
    let g0_x = x;
    ctx.large_btn(
        x,
        42.0,
        IconKind::Paste,
        "Paste",
        false,
        WidgetAction::Ribbon(RibbonCommand::Paste(kata_io::PasteMode::KeepSource)),
        "Paste (Ctrl+V)",
    );
    ctx.small_btn(
        x + 42.0,
        ctx.card.y + 6.0,
        14.0,
        68.0,
        "v",
        ctx.f_reg,
        ctrl.active_popover == Some(ActivePopover::PasteMode),
        WidgetAction::TogglePopover(ActivePopover::PasteMode),
        "Paste Options (Keep Source / Merge / Plain Text)",
    );
    ctx.small_icon_btn(
        x + 58.0,
        ctx.card.y + 6.0,
        56.0,
        21.0,
        IconKind::Cut,
        Some("Cut"),
        false,
        WidgetAction::Ribbon(RibbonCommand::Cut),
        "Cut (Ctrl+X)",
    );
    ctx.small_icon_btn(
        x + 58.0,
        ctx.card.y + 29.0,
        56.0,
        21.0,
        IconKind::Copy,
        Some("Copy"),
        false,
        WidgetAction::Ribbon(RibbonCommand::Copy),
        "Copy (Ctrl+C)",
    );
    let fp_active = !matches!(ctrl.format_painter, FormatPainterState::Inactive);
    let fp_lbl = if matches!(ctrl.format_painter, FormatPainterState::Sticky(_)) {
        "Painter: locked"
    } else {
        "Format Painter"
    };
    ctx.small_btn(
        x + 58.0,
        ctx.card.y + 52.0,
        92.0,
        21.0,
        fp_lbl,
        if fp_active { ctx.f_bold } else { ctx.f_reg },
        fp_active,
        WidgetAction::FormatPainterClick,
        "Copies the look of the selected text: click here, then select the text that should look the same. Click twice for several places, Esc ends it.",
    );
    ctx.group_footer(g0_x, 152.0, "Clipboard", true);
    x += 160.0;

    // 2. Font group
    let g1_x = x;
    let active_rpr = ctrl.active_resolved_run_props();
    let font_short: String = active_rpr.font_family.chars().take(15).collect();
    ctx.dropdown_box(
        x,
        top_row,
        118.0,
        26.0,
        &font_short,
        ctrl.active_popover == Some(ActivePopover::FontFamily),
        WidgetAction::TogglePopover(ActivePopover::FontFamily),
        "Font Family",
    );
    let pt_val = active_rpr.size.to_pt_f32().round() as u16;
    ctx.dropdown_box(
        x + 118.0,
        top_row,
        44.0,
        26.0,
        &pt_val.to_string(),
        ctrl.active_popover == Some(ActivePopover::FontSize),
        WidgetAction::TogglePopover(ActivePopover::FontSize),
        "Font Size",
    );
    ctx.small_btn(
        x + 165.0,
        top_row,
        24.0,
        26.0,
        "A+",
        ctx.f_bold,
        false,
        WidgetAction::GrowFont,
        "Increase Font Size (Ctrl+])",
    );
    ctx.small_btn(
        x + 191.0,
        top_row,
        24.0,
        26.0,
        "A-",
        ctx.f_reg,
        false,
        WidgetAction::ShrinkFont,
        "Decrease Font Size (Ctrl+[)",
    );
    ctx.small_btn(
        x + 217.0,
        top_row,
        26.0,
        26.0,
        "Aa",
        ctx.f_reg,
        ctrl.active_popover == Some(ActivePopover::ChangeCase),
        WidgetAction::TogglePopover(ActivePopover::ChangeCase),
        "Change Case (Sentence / lower / UPPER / Title / Toggle)",
    );
    ctx.small_btn(
        x + 245.0,
        top_row,
        24.0,
        26.0,
        "Ax",
        ctx.f_reg,
        false,
        WidgetAction::Ribbon(RibbonCommand::ClearDirectCharFormat),
        "Clear Formatting (Ctrl+Space)",
    );

    // Row 2: B I U S x2 x^2 Highlight FontColor
    ctx.small_btn(
        x,
        bot_row,
        26.0,
        26.0,
        "B",
        ctx.f_bold,
        active_rpr.bold,
        WidgetAction::Ribbon(RibbonCommand::ToggleBold),
        "Bold (Ctrl+B)",
    );
    ctx.small_btn(
        x + 28.0,
        bot_row,
        26.0,
        26.0,
        "I",
        ctx.f_italic,
        active_rpr.italic,
        WidgetAction::Ribbon(RibbonCommand::ToggleItalic),
        "Italic (Ctrl+I)",
    );
    ctx.small_btn(
        x + 56.0,
        bot_row,
        26.0,
        26.0,
        "U",
        ctx.f_bold,
        active_rpr.underline != kata_model::UnderlineStyle::None,
        WidgetAction::Ribbon(RibbonCommand::ToggleUnderline),
        "Underline (Ctrl+U)",
    );
    ctx.small_btn(
        x + 84.0,
        bot_row,
        28.0,
        26.0,
        "ab",
        ctx.f_reg,
        active_rpr.strike,
        WidgetAction::ToggleStrikethrough,
        "Strikethrough",
    );
    // Strike line over `ab`
    ctx.cmds.push(UiDrawCmd::StrokeLine {
        x0: x + 90.0,
        y0: bot_row + 13.0,
        x1: x + 106.0,
        y1: bot_row + 13.0,
        width: 1.0,
        color: ctx.pal.text,
    });
    ctx.small_btn(
        x + 114.0,
        bot_row,
        26.0,
        26.0,
        "x₂",
        ctx.f_reg,
        active_rpr.vertical_align == kata_model::VerticalAlign::Subscript,
        WidgetAction::ToggleSubscript,
        "Subscript",
    );
    ctx.small_btn(
        x + 142.0,
        bot_row,
        26.0,
        26.0,
        "x²",
        ctx.f_reg,
        active_rpr.vertical_align == kata_model::VerticalAlign::Superscript,
        WidgetAction::ToggleSuperscript,
        "Superscript",
    );

    // Highlight color button with color bar
    let hl_r = UiRect::new(x + 174.0, bot_row, 40.0, 26.0);
    ctx.small_btn(
        hl_r.x,
        hl_r.y,
        hl_r.w,
        hl_r.h,
        "HL",
        ctx.f_bold,
        ctrl.active_popover == Some(ActivePopover::HighlightColor),
        WidgetAction::TogglePopover(ActivePopover::HighlightColor),
        "Text Highlight Color",
    );
    ctx.cmds.push(UiDrawCmd::FillRect {
        x: hl_r.x + 6.0,
        y: hl_r.y + hl_r.h - 4.0,
        w: hl_r.w - 12.0,
        h: 3.0,
        color: active_rpr.highlight.unwrap_or(Color::rgb(0xFF, 0xF2, 0x00)),
    });

    // Font color button with color bar
    let fc_r = UiRect::new(x + 218.0, bot_row, 42.0, 26.0);
    ctx.small_btn(
        fc_r.x,
        fc_r.y,
        fc_r.w,
        fc_r.h,
        "A",
        ctx.f_bold,
        ctrl.active_popover == Some(ActivePopover::FontColor),
        WidgetAction::TogglePopover(ActivePopover::FontColor),
        "Font Color",
    );
    ctx.cmds.push(UiDrawCmd::FillRect {
        x: fc_r.x + 8.0,
        y: fc_r.y + fc_r.h - 4.0,
        w: fc_r.w - 16.0,
        h: 3.0,
        color: active_rpr.color,
    });

    ctx.group_footer(g1_x, 270.0, "Font", true);
    x += 278.0;

    // 3. Paragraph group
    let g2_x = x;
    let cur_list = ctrl
        .doc
        .paragraph(ctrl.doc.selection.head.paragraph)
        .and_then(|p| p.props.list_ref)
        .map(|l| l.num_id);
    ctx.small_icon_btn(
        x,
        top_row,
        26.0,
        26.0,
        IconKind::Bullets,
        None,
        cur_list == Some(1),
        WidgetAction::ToggleList(1),
        "Bullets",
    );
    ctx.small_icon_btn(
        x + 28.0,
        top_row,
        26.0,
        26.0,
        IconKind::Numbering,
        None,
        cur_list == Some(2),
        WidgetAction::ToggleList(2),
        "Numbering",
    );
    ctx.small_icon_btn(
        x + 56.0,
        top_row,
        26.0,
        26.0,
        IconKind::OutlineList,
        None,
        cur_list == Some(3),
        WidgetAction::ToggleList(3),
        "Multilevel Outline List",
    );
    ctx.small_icon_btn(
        x + 88.0,
        top_row,
        26.0,
        26.0,
        IconKind::IndentDec,
        None,
        false,
        WidgetAction::IndentDelta(Twip(-720)),
        "Decrease Indent",
    );
    ctx.small_icon_btn(
        x + 116.0,
        top_row,
        26.0,
        26.0,
        IconKind::IndentInc,
        None,
        false,
        WidgetAction::IndentDelta(Twip(720)),
        "Increase Indent",
    );
    ctx.small_btn(
        x + 144.0,
        top_row,
        26.0,
        26.0,
        "AZ",
        ctx.f_reg,
        false,
        WidgetAction::SortParagraphs { ascending: true },
        "Sort Paragraphs A-Z",
    );
    ctx.small_btn(
        x + 172.0,
        top_row,
        24.0,
        26.0,
        "¶",
        ctx.f_bold,
        ctrl.show_formatting_marks,
        WidgetAction::Ribbon(RibbonCommand::ToggleFormattingMarks),
        "Show/Hide Formatting Marks (Ctrl+Shift+8)",
    );

    // Row 2: Left, Center, Right, Justify, Line Spacing, Shading
    ctx.small_icon_btn(
        x,
        bot_row,
        26.0,
        26.0,
        IconKind::AlignLeft,
        None,
        rstate.alignment == Alignment::Left,
        WidgetAction::Ribbon(RibbonCommand::Align(Alignment::Left)),
        "Align Left (Ctrl+L)",
    );
    ctx.small_icon_btn(
        x + 28.0,
        bot_row,
        26.0,
        26.0,
        IconKind::AlignCenter,
        None,
        rstate.alignment == Alignment::Center,
        WidgetAction::Ribbon(RibbonCommand::Align(Alignment::Center)),
        "Center (Ctrl+E)",
    );
    ctx.small_icon_btn(
        x + 56.0,
        bot_row,
        26.0,
        26.0,
        IconKind::AlignRight,
        None,
        rstate.alignment == Alignment::Right,
        WidgetAction::Ribbon(RibbonCommand::Align(Alignment::Right)),
        "Align Right (Ctrl+R)",
    );
    ctx.small_icon_btn(
        x + 84.0,
        bot_row,
        26.0,
        26.0,
        IconKind::AlignJustify,
        None,
        rstate.alignment == Alignment::Justify,
        WidgetAction::Ribbon(RibbonCommand::Align(Alignment::Justify)),
        "Justify (Ctrl+J)",
    );
    ctx.small_icon_btn(
        x + 116.0,
        bot_row,
        28.0,
        26.0,
        IconKind::LineSpacing,
        None,
        ctrl.active_popover == Some(ActivePopover::LineSpacing),
        WidgetAction::TogglePopover(ActivePopover::LineSpacing),
        "Line & Paragraph Spacing",
    );
    ctx.small_btn(
        x + 144.0,
        bot_row,
        24.0,
        26.0,
        "BG",
        ctx.f_reg,
        false,
        WidgetAction::SetParaShading(Some(Color::rgb(0xEE, 0xF4, 0xFC))),
        "Paragraph Shading",
    );
    ctx.small_btn(
        x + 170.0,
        bot_row,
        26.0,
        26.0,
        "[ ]",
        ctx.f_reg,
        ctrl.active_popover == Some(ActivePopover::ParagraphBorders),
        WidgetAction::TogglePopover(ActivePopover::ParagraphBorders),
        "Paragraph Borders & Shading",
    );

    ctx.group_footer(g2_x, 198.0, "Paragraph", true);
    x += 206.0;

    // 4. Visual Styles Gallery (rendered with actual visual typography previews!)
    let g3_x = x;
    let style_cards: [(&str, &str, FontId, f32, Color); 5] = [
        ("Normal", "Normal", ctx.f_reg, 12.0, ctx.pal.text),
        ("Heading1", "Heading 1", ctx.f_bold, 14.0, ctx.pal.accent),
        ("Heading2", "Heading 2", ctx.f_bold, 12.5, ctx.pal.accent),
        ("Title", "Title", ctx.f_bold, 15.0, ctx.pal.text),
        ("Quote", "Quote", ctx.f_italic, 12.0, ctx.pal.text_muted),
    ];
    let mut sx = x;
    for (style_id, label, fid, sz, col) in style_cards {
        if sx + 74.0 > ctx.card.x + ctx.card.w - 110.0 {
            break;
        }
        let sr = UiRect::new(sx, ctx.card.y + 8.0, 72.0, 62.0);
        let active = rstate.active_style == style_id;
        let hovered = sr.contains(ctx.hx, ctx.hy);
        ctx.cmds.push(UiDrawCmd::FillRoundedRect {
            x: sr.x,
            y: sr.y,
            w: sr.w,
            h: sr.h,
            radius: 4.0,
            color: if active {
                ctx.pal.active_bg
            } else if hovered {
                ctx.pal.hover_bg
            } else {
                ctx.pal.panel_bg
            },
        });
        ctx.cmds.push(UiDrawCmd::StrokeRoundedRect {
            x: sr.x,
            y: sr.y,
            w: sr.w,
            h: sr.h,
            radius: 4.0,
            width: if active { 1.5 } else { 1.0 },
            color: if active {
                ctx.pal.accent
            } else {
                ctx.pal.divider
            },
        });
        let sample = "AaBbCc";
        let sw = text_width_px(ctx.fonts, fid, sz, sample);
        ctx.cmds.push(UiDrawCmd::Text {
            font_id: fid,
            font_size_px: sz,
            x: sr.x + ((sr.w - sw) * 0.5).max(4.0),
            baseline_y: sr.y + 32.0,
            color: col,
            text: sample.to_string(),
        });
        let lw = text_width_px(ctx.fonts, ctx.f_reg, 9.5, label);
        ctx.cmds.push(UiDrawCmd::Text {
            font_id: if active { ctx.f_bold } else { ctx.f_reg },
            font_size_px: 9.5,
            x: sr.x + ((sr.w - lw) * 0.5).max(2.0),
            baseline_y: sr.y + 52.0,
            color: if active {
                ctx.pal.accent
            } else {
                ctx.pal.text_muted
            },
            text: label.to_string(),
        });
        ctx.hits.push(HitTarget {
            rect: sr,
            action: WidgetAction::Ribbon(RibbonCommand::ApplyStyle(style_id.to_string())),
            tooltip: label,
        });
        sx += 76.0;
    }
    if sx + 48.0 <= ctx.card.x + ctx.card.w - 92.0 {
        ctx.small_btn(
            sx,
            ctx.card.y + 8.0,
            46.0,
            28.0,
            "Edit",
            ctx.f_reg,
            false,
            WidgetAction::OpenModalDialog(ModalDialogKind::ModifyStyle),
            "Modify Document Styles",
        );
        ctx.small_btn(
            sx,
            ctx.card.y + 40.0,
            46.0,
            28.0,
            "Tabs",
            ctx.f_reg,
            false,
            WidgetAction::OpenModalDialog(ModalDialogKind::Tabs),
            "Tabs & Leaders Dialog",
        );
        sx += 50.0;
    }
    let styles_w = (sx - g3_x).max(76.0);
    ctx.group_footer(g3_x, styles_w, "Styles", true);
    x = g3_x + styles_w + 10.0;

    // 5. Editing group (Find / Replace / Go To)
    let g4_x = x;
    ctx.small_icon_btn(
        x,
        ctx.card.y + 6.0,
        78.0,
        22.0,
        IconKind::Search,
        Some("Find"),
        ctrl.find_open && !ctrl.find_replace_mode,
        WidgetAction::OpenFind {
            with_replace: false,
        },
        "Find (Ctrl+F)",
    );
    ctx.small_icon_btn(
        x,
        ctx.card.y + 29.0,
        78.0,
        22.0,
        IconKind::Replace,
        Some("Replace"),
        ctrl.find_open && ctrl.find_replace_mode,
        WidgetAction::OpenFind { with_replace: true },
        "Replace (Ctrl+H)",
    );
    ctx.small_btn(
        x,
        ctx.card.y + 52.0,
        78.0,
        20.0,
        "Go To...",
        ctx.f_reg,
        false,
        WidgetAction::OpenModalDialog(ModalDialogKind::GoTo),
        "Go To Page / Paragraph / Bookmark (Ctrl+G)",
    );
    ctx.group_footer(g4_x, 80.0, "Editing", false);
}

fn draw_insert_ribbon(ctx: &mut RibbonDrawCtx<'_>) {
    let mut x = ctx.card.x + 10.0;

    // Pages
    let g0 = x;
    ctx.large_btn(
        x,
        66.0,
        IconKind::PageBreak,
        "Page Break",
        false,
        WidgetAction::Ribbon(RibbonCommand::InsertPageBreak),
        "Insert Page Break (Ctrl+Enter)",
    );
    ctx.group_footer(g0, 68.0, "Pages", true);
    x += 78.0;

    // Tables (interactive grid picker!)
    let g1 = x;
    ctx.large_btn(
        x,
        58.0,
        IconKind::Table,
        "Table",
        false,
        WidgetAction::TogglePopover(ActivePopover::TableGrid),
        "Insert Table (choose dimensions)",
    );
    ctx.group_footer(g1, 60.0, "Tables", true);
    x += 70.0;

    // Illustrations
    let g2 = x;
    ctx.large_btn(
        x,
        62.0,
        IconKind::Image,
        "Pictures",
        false,
        WidgetAction::InsertPictureDialog,
        "Insert Picture from disk",
    );
    ctx.large_btn(
        x + 66.0,
        62.0,
        IconKind::TextBox,
        "Text Box",
        false,
        WidgetAction::InsertTextBox,
        "Insert Floating Text Box",
    );
    ctx.group_footer(g2, 130.0, "Illustrations", true);
    x += 140.0;

    // Header & Footer
    let g3 = x;
    ctx.large_btn(
        x,
        58.0,
        IconKind::HeaderFooter,
        "Header",
        false,
        WidgetAction::InsertHeaderFooter { is_header: true },
        "Insert Document Header",
    );
    ctx.large_btn(
        x + 62.0,
        58.0,
        IconKind::Footnote,
        "Footer",
        false,
        WidgetAction::InsertHeaderFooter { is_header: false },
        "Insert Document Footer",
    );
    ctx.large_btn(
        x + 124.0,
        74.0,
        IconKind::NewDoc,
        "Page Num",
        false,
        WidgetAction::InsertPageNumber,
        "Insert Live Page Number Field",
    );
    ctx.group_footer(g3, 200.0, "Header & Footer", true);
    x += 210.0;

    // Links & Bookmarks
    let g_lnk = x;
    ctx.large_btn(
        x,
        62.0,
        IconKind::Search,
        "Link",
        false,
        WidgetAction::OpenInlineModal(InlineModalKind::Hyperlink),
        "Insert Hyperlink (Ctrl+K)",
    );
    ctx.large_btn(
        x + 66.0,
        68.0,
        IconKind::Navigation,
        "Bookmark",
        false,
        WidgetAction::OpenModalDialog(ModalDialogKind::Bookmark),
        "Manage & Insert Bookmarks",
    );
    ctx.group_footer(g_lnk, 136.0, "Links", true);
    x += 144.0;

    // Symbols & Equations
    let g4 = x;
    ctx.large_btn(
        x,
        66.0,
        IconKind::Equation,
        "Equation",
        false,
        WidgetAction::OpenInlineModal(InlineModalKind::Equation),
        "Insert OMML Math Equation (activates Equation tab)",
    );
    ctx.large_btn(
        x + 70.0,
        62.0,
        IconKind::NewDoc,
        "Symbol Ω",
        false,
        WidgetAction::OpenModalDialog(ModalDialogKind::Symbol),
        "Insert Unicode / Math / Currency Symbol",
    );
    ctx.large_btn(
        x + 136.0,
        64.0,
        IconKind::Footnote,
        "Footnote",
        false,
        WidgetAction::InsertFootnote,
        "Insert Footnote",
    );
    ctx.group_footer(g4, 202.0, "Symbols & Notes", false);
}

fn draw_design_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    let mut x = ctx.card.x + 10.0;
    let g0 = x;
    for (name, label, accent) in [
        ("Office", "Office Blue", Color::rgb(0x18, 0x5A, 0xBD)),
        ("Classic", "Classic Serif", Color::rgb(0x2F, 0x54, 0x96)),
        ("Slate", "Modern Slate", Color::rgb(0x33, 0x4E, 0x68)),
        ("Warm", "Warm Editorial", Color::rgb(0x8C, 0x3B, 0x2B)),
    ] {
        let r = UiRect::new(x, ctx.card.y + 8.0, 96.0, 62.0);
        ctx.cmds.push(UiDrawCmd::FillRoundedRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius: 4.0,
            color: if r.contains(ctx.hx, ctx.hy) {
                ctx.pal.hover_bg
            } else {
                ctx.pal.panel_bg
            },
        });
        ctx.cmds.push(UiDrawCmd::StrokeRoundedRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius: 4.0,
            width: 1.0,
            color: ctx.pal.divider,
        });
        ctx.cmds.push(UiDrawCmd::FillRect {
            x: r.x + 8.0,
            y: r.y + 8.0,
            w: r.w - 16.0,
            h: 12.0,
            color: accent,
        });
        ctx.cmds.push(UiDrawCmd::Text {
            font_id: ctx.f_bold,
            font_size_px: 11.0,
            x: r.x + 8.0,
            baseline_y: r.y + 38.0,
            color: ctx.pal.text,
            text: label.to_string(),
        });
        ctx.cmds.push(UiDrawCmd::Text {
            font_id: ctx.f_reg,
            font_size_px: 9.5,
            x: r.x + 8.0,
            baseline_y: r.y + 52.0,
            color: ctx.pal.text_muted,
            text: "Aa Bb Cc".to_string(),
        });
        ctx.hits.push(HitTarget {
            rect: r,
            action: WidgetAction::ApplyDesignTheme(name),
            tooltip: label,
        });
        x += 102.0;
    }
    ctx.group_footer(g0, x - g0 - 6.0, "Document Formatting", true);
    x += 8.0;

    // Page Background (Watermark + Page Borders)
    let g1 = x;
    let has_wm = ctrl
        .doc
        .sections
        .first()
        .is_some_and(|s| s.props.watermark.is_some());
    ctx.large_btn(
        x,
        74.0,
        IconKind::Watermark,
        "Watermark",
        has_wm || ctrl.active_popover == Some(ActivePopover::Watermark),
        WidgetAction::OpenModalDialog(ModalDialogKind::CustomWatermark),
        "Custom Page Watermark Dialog",
    );
    ctx.large_btn(
        x + 158.0,
        88.0,
        IconKind::Margins,
        "Borders...",
        false,
        WidgetAction::OpenModalDialog(ModalDialogKind::BordersAndShading),
        "Paragraph Borders & Shading Dialog",
    );
    let has_border = ctrl
        .doc
        .sections
        .first()
        .is_some_and(|s| s.props.page_borders.top.is_some());
    ctx.large_btn(
        x + 78.0,
        82.0,
        IconKind::Margins,
        "Page Border",
        has_border,
        WidgetAction::SetPageBorders(!has_border),
        "Toggle Page Border Box",
    );
    ctx.group_footer(g1, 162.0, "Page Background", false);
}

fn draw_layout_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    let mut x = ctx.card.x + 10.0;
    let sec = ctrl.doc.sections.get(ctrl.current_section());
    let is_landscape = sec.is_some_and(|s| s.props.orientation == Orientation::Landscape);
    let cols = sec.map_or(1, |s| s.props.columns);

    let g0 = x;
    ctx.large_btn(
        x,
        62.0,
        IconKind::Margins,
        "Margins",
        ctrl.active_popover == Some(ActivePopover::Margins),
        WidgetAction::TogglePopover(ActivePopover::Margins),
        "Page Margins",
    );
    ctx.large_btn(
        x + 66.0,
        74.0,
        IconKind::Orientation,
        if is_landscape {
            "Landscape"
        } else {
            "Portrait"
        },
        is_landscape,
        WidgetAction::ToggleOrientation,
        "Toggle Portrait / Landscape",
    );
    ctx.small_btn(
        x + 146.0,
        ctx.card.y + 8.0,
        64.0,
        24.0,
        "US Letter",
        ctx.f_reg,
        false,
        WidgetAction::SetPaperSize {
            width: Twip(12240),
            height: Twip(15840),
        },
        "US Letter (8.5 x 11 in)",
    );
    ctx.small_btn(
        x + 146.0,
        ctx.card.y + 38.0,
        64.0,
        24.0,
        "A4",
        ctx.f_reg,
        false,
        WidgetAction::SetPaperSize {
            width: Twip(11906),
            height: Twip(16838),
        },
        "ISO A4 (210 x 297 mm)",
    );

    ctx.small_btn(
        x + 218.0,
        ctx.card.y + 8.0,
        52.0,
        24.0,
        "1 Col",
        ctx.f_reg,
        cols <= 1,
        WidgetAction::SetColumns(1),
        "Single Column",
    );
    ctx.small_btn(
        x + 274.0,
        ctx.card.y + 8.0,
        52.0,
        24.0,
        "2 Cols",
        ctx.f_reg,
        cols == 2,
        WidgetAction::SetColumns(2),
        "Two Columns",
    );
    ctx.small_btn(
        x + 218.0,
        ctx.card.y + 38.0,
        108.0,
        24.0,
        "3 Columns",
        ctx.f_reg,
        cols == 3,
        WidgetAction::SetColumns(3),
        "Three Columns",
    );
    ctx.group_footer(g0, 328.0, "Page Setup", true);
    x += 338.0;

    // Paragraph Spacing
    let g1 = x;
    ctx.small_btn(
        x,
        ctx.card.y + 8.0,
        84.0,
        24.0,
        "Before +6pt",
        ctx.f_reg,
        false,
        WidgetAction::SpaceBeforeDelta(Twip(120)),
        "Increase Spacing Before",
    );
    ctx.small_btn(
        x,
        ctx.card.y + 38.0,
        84.0,
        24.0,
        "Before -6pt",
        ctx.f_reg,
        false,
        WidgetAction::SpaceBeforeDelta(Twip(-120)),
        "Decrease Spacing Before",
    );
    ctx.small_btn(
        x + 90.0,
        ctx.card.y + 8.0,
        84.0,
        24.0,
        "After +6pt",
        ctx.f_reg,
        false,
        WidgetAction::SpaceAfterDelta(Twip(120)),
        "Increase Spacing After",
    );
    ctx.small_btn(
        x + 90.0,
        ctx.card.y + 38.0,
        84.0,
        24.0,
        "After -6pt",
        ctx.f_reg,
        false,
        WidgetAction::SpaceAfterDelta(Twip(-120)),
        "Decrease Spacing After",
    );
    ctx.group_footer(g1, 176.0, "Paragraph Spacing", true);
    x += 186.0;

    let g2 = x;
    ctx.large_btn(
        x,
        82.0,
        IconKind::Margins,
        "Page Setup",
        false,
        WidgetAction::OpenModalDialog(ModalDialogKind::PageSetup),
        "Open Page Setup Dialog",
    );
    ctx.large_btn(
        x + 86.0,
        82.0,
        IconKind::LineSpacing,
        "Paragraph...",
        false,
        WidgetAction::OpenModalDialog(ModalDialogKind::Paragraph),
        "Open Paragraph Settings Dialog",
    );
    ctx.group_footer(g2, 170.0, "Dialogs", false);
}

fn draw_mailings_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    let mut x = ctx.card.x + 10.0;
    let g0 = x;
    ctx.large_btn(
        x,
        88.0,
        IconKind::OpenFolder,
        "Load CSV/JSON",
        false,
        WidgetAction::MailLoadDataFile,
        "Load Mail Merge Recipients from CSV or JSON",
    );
    ctx.large_btn(
        x + 92.0,
        84.0,
        IconKind::Table,
        "Sample Data",
        !ctrl.mail_merge_records.is_empty(),
        WidgetAction::MailLoadSampleData,
        "Load Built-in 3-Recipient Sample CSV Dataset",
    );
    ctx.group_footer(g0, 178.0, "Start Mail Merge", true);
    x += 188.0;

    let g1 = x;
    let quick_fields = ["Name", "Company", "Date", "Amount"];
    for (idx, field) in quick_fields.iter().enumerate() {
        let col = idx % 2;
        let row = idx / 2;
        ctx.small_btn(
            x + (col as f32) * 84.0,
            ctx.card.y + 8.0 + (row as f32) * 30.0,
            80.0,
            24.0,
            &format!("«{field}»"),
            ctx.f_reg,
            false,
            WidgetAction::MailInsertField((*field).to_string()),
            "Insert MERGEFIELD at caret",
        );
    }
    ctx.small_btn(
        x + 170.0,
        ctx.card.y + 22.0,
        82.0,
        28.0,
        "Custom Field",
        ctx.f_reg,
        false,
        WidgetAction::OpenInlineModal(InlineModalKind::MergeField),
        "Insert custom MERGEFIELD",
    );
    ctx.group_footer(g1, 254.0, "Write & Insert Fields", true);
    x += 264.0;

    let g2 = x;
    let count = ctrl.mail_merge_records.len();
    let rec_lbl = if count == 0 {
        "0 records".to_string()
    } else {
        format!("Rec {} / {}", ctrl.mail_merge_index + 1, count)
    };
    ctx.small_btn(
        x,
        ctx.card.y + 8.0,
        32.0,
        24.0,
        "<",
        ctx.f_bold,
        false,
        WidgetAction::MailPrevRecord,
        "Previous Mail Merge Record",
    );
    ctx.small_btn(
        x + 36.0,
        ctx.card.y + 8.0,
        80.0,
        24.0,
        &rec_lbl,
        ctx.f_reg,
        ctrl.mail_merge_preview,
        WidgetAction::MailTogglePreview,
        "Toggle Record Preview",
    );
    ctx.small_btn(
        x + 120.0,
        ctx.card.y + 8.0,
        32.0,
        24.0,
        ">",
        ctx.f_bold,
        false,
        WidgetAction::MailNextRecord,
        "Next Mail Merge Record",
    );
    ctx.small_btn(
        x,
        ctx.card.y + 38.0,
        152.0,
        24.0,
        if ctrl.mail_merge_preview {
            "Preview: ON"
        } else {
            "Preview Results"
        },
        ctx.f_reg,
        ctrl.mail_merge_preview,
        WidgetAction::MailTogglePreview,
        "Preview Active Recipient Data",
    );
    ctx.group_footer(g2, 154.0, "Preview Results", true);
    x += 164.0;

    let g3 = x;
    ctx.large_btn(
        x,
        94.0,
        IconKind::Accept,
        "Finish & Merge",
        false,
        WidgetAction::MailFinishMerge,
        "Execute Mail Merge across all loaded records",
    );
    ctx.group_footer(g3, 96.0, "Finish", false);
}

fn draw_references_ribbon(ctx: &mut RibbonDrawCtx<'_>) {
    let mut x = ctx.card.x + 10.0;
    let g0 = x;
    ctx.large_btn(
        x,
        86.0,
        IconKind::Navigation,
        "Insert TOC",
        false,
        WidgetAction::InsertToc,
        "Insert Auto-Updating Table of Contents",
    );
    ctx.large_btn(
        x + 90.0,
        92.0,
        IconKind::Replace,
        "Update Fields",
        false,
        WidgetAction::UpdateAllFields,
        "Refresh TOC, REF, SEQ & Table Formulas",
    );
    ctx.group_footer(g0, 184.0, "Table of Contents", true);
    x += 194.0;

    let g1 = x;
    ctx.large_btn(
        x,
        86.0,
        IconKind::Footnote,
        "Footnote",
        false,
        WidgetAction::InsertFootnote,
        "Insert Footnote at Caret",
    );
    ctx.large_btn(
        x + 90.0,
        86.0,
        IconKind::NewDoc,
        "Caption",
        false,
        WidgetAction::InsertCaption,
        "Insert Auto-Numbered Figure Caption",
    );
    ctx.group_footer(g1, 178.0, "Footnotes & Captions", false);
}

fn draw_review_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    let mut x = ctx.card.x + 10.0;
    let g0 = x;
    ctx.large_btn(
        x,
        74.0,
        IconKind::Spellcheck,
        "Spellcheck",
        ctrl.spellcheck_enabled,
        WidgetAction::ToggleSpellcheck,
        "Toggle Live Multilingual Spellcheck",
    );
    ctx.large_btn(
        x + 78.0,
        76.0,
        IconKind::NewDoc,
        "Word Count",
        false,
        WidgetAction::OpenModalDialog(ModalDialogKind::WordCount),
        "Word Count Statistics (Ctrl+Shift+G)",
    );
    ctx.group_footer(g0, 156.0, "Proofing", true);
    x += 166.0;

    let g1 = x;
    ctx.large_btn(
        x,
        84.0,
        IconKind::Comment,
        "New Comment",
        false,
        WidgetAction::OpenInlineModal(InlineModalKind::NewComment),
        "Add Threaded Comment",
    );
    ctx.large_btn(
        x + 88.0,
        84.0,
        IconKind::Navigation,
        "Comments",
        ctrl.show_comments_pane,
        WidgetAction::ToggleCommentsPane,
        "Show/Hide Comments Pane",
    );
    ctx.group_footer(g1, 174.0, "Comments", true);
    x += 184.0;

    let g2 = x;
    ctx.large_btn(
        x,
        86.0,
        IconKind::TrackChanges,
        "Track Changes",
        ctrl.doc.track_changes,
        WidgetAction::Ribbon(RibbonCommand::ToggleTrackChanges),
        "Toggle Track Changes Recording",
    );
    let mode_lbl = match ctrl.doc.markup_mode {
        MarkupDisplayMode::AllMarkup => "All Markup",
        MarkupDisplayMode::SimpleMarkup => "Simple Markup",
        MarkupDisplayMode::NoMarkup => "No Markup",
        MarkupDisplayMode::Original => "Original",
    };
    ctx.dropdown_box(
        x + 92.0,
        ctx.card.y + 22.0,
        114.0,
        28.0,
        mode_lbl,
        ctrl.active_popover == Some(ActivePopover::MarkupMode),
        WidgetAction::TogglePopover(ActivePopover::MarkupMode),
        "Switch Markup Display Mode",
    );
    ctx.group_footer(g2, 208.0, "Tracking", true);
    x += 218.0;

    let g3 = x;
    ctx.large_btn(
        x,
        74.0,
        IconKind::Accept,
        "Accept All",
        false,
        WidgetAction::Ribbon(RibbonCommand::AcceptAllChanges),
        "Accept All Tracked Changes",
    );
    ctx.large_btn(
        x + 78.0,
        74.0,
        IconKind::Reject,
        "Reject All",
        false,
        WidgetAction::Ribbon(RibbonCommand::RejectAllChanges),
        "Reject All Tracked Changes",
    );
    ctx.group_footer(g3, 154.0, "Changes", false);
}

fn draw_view_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    let mut x = ctx.card.x + 10.0;
    let g0 = x;
    ctx.large_btn(
        x,
        74.0,
        IconKind::NewDoc,
        "Print Layout",
        ctrl.view_mode == ViewMode::PrintLayout,
        WidgetAction::SetViewMode(ViewMode::PrintLayout),
        "Print Layout View",
    );
    ctx.large_btn(
        x + 78.0,
        70.0,
        IconKind::Columns,
        "Web View",
        ctrl.view_mode == ViewMode::WebLayout,
        WidgetAction::SetViewMode(ViewMode::WebLayout),
        "Web Layout View",
    );
    ctx.large_btn(
        x + 152.0,
        66.0,
        IconKind::Margins,
        "Focus",
        ctrl.view_mode == ViewMode::FocusMode,
        WidgetAction::SetViewMode(ViewMode::FocusMode),
        "Distraction-Free Focus Mode",
    );
    ctx.group_footer(g0, 220.0, "Views", true);
    x += 230.0;

    let g1 = x;
    ctx.small_btn(
        x,
        ctx.card.y + 8.0,
        112.0,
        24.0,
        if ctrl.show_ruler {
            "[x] Ruler"
        } else {
            "[ ] Ruler"
        },
        ctx.f_reg,
        ctrl.show_ruler,
        WidgetAction::ToggleRuler,
        "Show/Hide Horizontal Ruler",
    );
    ctx.small_btn(
        x,
        ctx.card.y + 38.0,
        112.0,
        24.0,
        if ctrl.show_navigation_pane {
            "[x] Navigation"
        } else {
            "[ ] Navigation"
        },
        ctx.f_reg,
        ctrl.show_navigation_pane,
        WidgetAction::ToggleNavigationPane,
        "Show/Hide Navigation Pane",
    );
    ctx.group_footer(g1, 114.0, "Show", true);
    x += 124.0;

    let g2 = x;
    ctx.small_btn(
        x,
        ctx.card.y + 8.0,
        62.0,
        24.0,
        "100%",
        ctx.f_bold,
        ctrl.zoom_percent == 100,
        WidgetAction::SetZoom(100),
        "Zoom 100%",
    );
    ctx.small_btn(
        x + 66.0,
        ctx.card.y + 8.0,
        78.0,
        24.0,
        "Page Width",
        ctx.f_reg,
        false,
        WidgetAction::ZoomFitWidth,
        "Fit Page Width",
    );
    ctx.small_btn(
        x,
        ctx.card.y + 38.0,
        68.0,
        24.0,
        "Zoom -",
        ctx.f_reg,
        false,
        WidgetAction::ZoomDelta(-15),
        "Zoom Out",
    );
    ctx.small_btn(
        x + 72.0,
        ctx.card.y + 38.0,
        72.0,
        24.0,
        "Zoom +",
        ctx.f_reg,
        false,
        WidgetAction::ZoomDelta(15),
        "Zoom In",
    );
    ctx.group_footer(g2, 146.0, "Zoom", true);
    x += 156.0;

    let g3 = x;
    for (idx, (th, lbl)) in [
        (UiTheme::Light, "Light"),
        (UiTheme::Dark, "Dark"),
        (UiTheme::DarkPage, "Dark Page"),
        (UiTheme::HighContrast, "Contrast"),
    ]
    .iter()
    .enumerate()
    {
        let col = idx % 2;
        let row = idx / 2;
        ctx.small_btn(
            x + (col as f32) * 76.0,
            ctx.card.y + 8.0 + (row as f32) * 30.0,
            72.0,
            24.0,
            lbl,
            ctx.f_reg,
            ctrl.theme == *th,
            WidgetAction::SetTheme(*th),
            lbl,
        );
    }
    ctx.group_footer(g3, 150.0, "Appearance", false);
}

fn draw_table_design_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    let mut x = ctx.card.x + 10.0;
    let tbl = ctrl
        .find_containing_table(ctrl.doc.selection.head.paragraph)
        .and_then(|(tid, _, _)| ctrl.doc.tables.get(&tid));
    let header_on = tbl.is_some_and(|t| t.first_row);
    let banded_on = tbl.is_some_and(|t| t.band_rows);

    let g0 = x;
    ctx.small_btn(
        x,
        ctx.card.y + 8.0,
        106.0,
        26.0,
        if header_on {
            "[x] Header Row"
        } else {
            "[ ] Header Row"
        },
        ctx.f_reg,
        header_on,
        WidgetAction::TableToggleHeaderRow,
        "Toggle Bold/Shaded Header Row",
    );
    ctx.small_btn(
        x,
        ctx.card.y + 38.0,
        106.0,
        26.0,
        if banded_on {
            "[x] Banded Rows"
        } else {
            "[ ] Banded Rows"
        },
        ctx.f_reg,
        banded_on,
        WidgetAction::TableToggleBandedRows,
        "Toggle Alternating Row Shading",
    );
    ctx.group_footer(g0, 108.0, "Table Style Options", true);
    x += 118.0;

    let g1 = x;
    for (idx, (id, lbl, hdr_col)) in [
        ("PlainGrid", "Plain Grid", Color::rgb(0xE8, 0xE8, 0xEC)),
        ("AccentBlue", "Accent Blue", Color::rgb(0x18, 0x5A, 0xBD)),
        ("ClassicGreen", "Green", Color::rgb(0x10, 0x7C, 0x10)),
        ("SlateBanded", "Slate", Color::rgb(0x33, 0x4E, 0x68)),
    ]
    .into_iter()
    .enumerate()
    {
        let r = UiRect::new(x + (idx as f32) * 78.0, ctx.card.y + 8.0, 72.0, 62.0);
        ctx.cmds.push(UiDrawCmd::FillRoundedRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius: 4.0,
            color: if r.contains(ctx.hx, ctx.hy) {
                ctx.pal.hover_bg
            } else {
                ctx.pal.panel_bg
            },
        });
        ctx.cmds.push(UiDrawCmd::StrokeRoundedRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius: 4.0,
            width: 1.0,
            color: ctx.pal.border,
        });
        ctx.cmds.push(UiDrawCmd::FillRect {
            x: r.x + 8.0,
            y: r.y + 10.0,
            w: r.w - 16.0,
            h: 12.0,
            color: hdr_col,
        });
        ctx.cmds.push(UiDrawCmd::Text {
            font_id: ctx.f_reg,
            font_size_px: 10.0,
            x: r.x + 8.0,
            baseline_y: r.y + 46.0,
            color: ctx.pal.text,
            text: lbl.to_string(),
        });
        ctx.hits.push(HitTarget {
            rect: r,
            action: WidgetAction::TableApplyStyle(id),
            tooltip: "Apply Table Design Preset",
        });
    }
    ctx.group_footer(g1, 312.0, "Table Styles", true);
    x += 322.0;

    let g2 = x;
    let swatches = [
        (Some(Color::rgb(0xE8, 0xF1, 0xFC)), "Blue"),
        (Some(Color::rgb(0xE6, 0xF4, 0xEA)), "Green"),
        (Some(Color::rgb(0xFE, 0xF3, 0xC7)), "Amber"),
        (Some(Color::rgb(0xF3, 0xF2, 0xF1)), "Gray"),
        (None, "Clear"),
    ];
    for (idx, (col, lbl)) in swatches.iter().enumerate() {
        let r = UiRect::new(x + (idx as f32) * 44.0, ctx.card.y + 16.0, 38.0, 36.0);
        ctx.cmds.push(UiDrawCmd::FillRoundedRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius: 4.0,
            color: col.unwrap_or(Color::WHITE),
        });
        ctx.cmds.push(UiDrawCmd::StrokeRoundedRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius: 4.0,
            width: 1.0,
            color: ctx.pal.border,
        });
        ctx.cmds.push(UiDrawCmd::Text {
            font_id: ctx.f_reg,
            font_size_px: 9.5,
            x: r.x + 5.0,
            baseline_y: r.y + 22.0,
            color: Color::rgb(0x20, 0x1F, 0x1E),
            text: (*lbl).to_string(),
        });
        ctx.hits.push(HitTarget {
            rect: r,
            action: WidgetAction::TableShadeCell(*col),
            tooltip: lbl,
        });
    }
    ctx.group_footer(g2, 220.0, "Cell Shading", false);
}

fn draw_table_layout_ribbon(ctx: &mut RibbonDrawCtx<'_>, _ctrl: &AppController) {
    let mut x = ctx.card.x + 10.0;
    let g0 = x;
    ctx.small_btn(
        x,
        ctx.card.y + 8.0,
        92.0,
        24.0,
        "+ Row Above",
        ctx.f_reg,
        false,
        WidgetAction::TableInsertRowAbove,
        "Insert Row Above",
    );
    ctx.small_btn(
        x,
        ctx.card.y + 38.0,
        92.0,
        24.0,
        "+ Row Below",
        ctx.f_reg,
        false,
        WidgetAction::TableInsertRowBelow,
        "Insert Row Below",
    );
    ctx.small_btn(
        x + 96.0,
        ctx.card.y + 8.0,
        82.0,
        24.0,
        "+ Col Left",
        ctx.f_reg,
        false,
        WidgetAction::TableInsertColLeft,
        "Insert Column Left",
    );
    ctx.small_btn(
        x + 96.0,
        ctx.card.y + 38.0,
        82.0,
        24.0,
        "+ Col Right",
        ctx.f_reg,
        false,
        WidgetAction::TableInsertColRight,
        "Insert Column Right",
    );
    ctx.small_btn(
        x + 182.0,
        ctx.card.y + 8.0,
        78.0,
        24.0,
        "Del Row",
        ctx.f_reg,
        false,
        WidgetAction::TableDeleteRow,
        "Delete Current Row",
    );
    ctx.small_btn(
        x + 182.0,
        ctx.card.y + 38.0,
        78.0,
        24.0,
        "Del Col",
        ctx.f_reg,
        false,
        WidgetAction::TableDeleteCol,
        "Delete Current Column",
    );
    ctx.group_footer(g0, 262.0, "Rows & Columns", true);
    x += 272.0;

    let g1 = x;
    ctx.small_btn(
        x,
        ctx.card.y + 8.0,
        84.0,
        24.0,
        "Merge Row",
        ctx.f_reg,
        false,
        WidgetAction::TableMergeRow,
        "Merge Cells in Current Row",
    );
    ctx.small_btn(
        x,
        ctx.card.y + 38.0,
        84.0,
        24.0,
        "Split Cell",
        ctx.f_reg,
        false,
        WidgetAction::TableSplitCell,
        "Split Merged Cell Back Into Columns",
    );
    ctx.small_btn(
        x + 88.0,
        ctx.card.y + 8.0,
        84.0,
        24.0,
        "AutoFit",
        ctx.f_reg,
        false,
        WidgetAction::TableAutoFit,
        "AutoFit Table Columns Evenly",
    );
    ctx.small_btn(
        x + 88.0,
        ctx.card.y + 38.0,
        84.0,
        24.0,
        "fx SUM",
        ctx.f_bold,
        false,
        WidgetAction::TableInsertSumFormula,
        "Insert =SUM(ABOVE) Table Formula Field",
    );
    ctx.group_footer(g1, 174.0, "Merge & Data", true);
    x += 184.0;

    let g2 = x;
    for (i, (va, lbl)) in [
        (CellVerticalAlign::Top, "Top"),
        (CellVerticalAlign::Center, "Mid"),
        (CellVerticalAlign::Bottom, "Bot"),
    ]
    .into_iter()
    .enumerate()
    {
        ctx.small_btn(
            x + (i as f32) * 44.0,
            ctx.card.y + 8.0,
            40.0,
            24.0,
            lbl,
            ctx.f_reg,
            false,
            WidgetAction::TableSetCellVAlign(va),
            "Cell Vertical Alignment",
        );
    }
    ctx.small_btn(
        x,
        ctx.card.y + 38.0,
        128.0,
        24.0,
        "Table Properties...",
        ctx.f_reg,
        false,
        WidgetAction::OpenModalDialog(ModalDialogKind::TableProperties),
        "Open Table Properties Dialog",
    );
    ctx.group_footer(g2, 132.0, "Alignment & Props", false);
}

fn draw_object_handles(
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<HitTarget>,
    frame: &ScreenFrame,
    visible_top: f32,
    accent: Color,
) {
    let line = |(x0, y0): (f32, f32), (x1, y1): (f32, f32)| UiDrawCmd::StrokeLine {
        x0,
        y0,
        x1,
        y1,
        width: 1.4,
        color: accent,
    };
    let knob = |(x, y): (f32, f32), size: f32, color: Color| UiDrawCmd::FillRoundedRect {
        x: x - size * 0.5,
        y: y - size * 0.5,
        w: size,
        h: size,
        radius: size * 0.5,
        color,
    };
    let corners = frame.corners();
    for i in 0..4 {
        cmds.push(line(corners[i], corners[(i + 1) % 4]));
    }

    let (turn, arm) = frame.rotate_handle(visible_top);
    cmds.push(line(arm, turn));
    cmds.push(knob(turn, 13.0, accent));
    cmds.push(knob(turn, 6.0, Color::WHITE));
    hits.push(HitTarget {
        rect: UiRect::new(turn.0 - 10.0, turn.1 - 10.0, 20.0, 20.0),
        action: WidgetAction::ObjectRotate(frame.object),
        tooltip: "Drag to rotate (hold Shift for 15° steps)",
    });

    for (handle, pos) in frame.handles() {
        cmds.push(knob(pos, 11.0, accent));
        cmds.push(knob(pos, 8.0, Color::WHITE));
        hits.push(HitTarget {
            rect: UiRect::new(pos.0 - 7.0, pos.1 - 7.0, 14.0, 14.0),
            action: WidgetAction::ObjectResize {
                object: frame.object,
                handle,
                octant: handle.cursor_octant(frame.degrees),
            },
            tooltip: "Drag to resize (hold Ctrl to resize from the centre)",
        });
    }
}

fn draw_picture_format_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    let object = ctrl.selected_object();
    let state = object.and_then(|o| ctrl.object_state(o));
    // `Some(None)` is "in line with text"
    let wrap = object.map(|o| match o {
        ObjectRef::Float(id) => ctrl.doc.floats.get(&id).map(|f| f.wrap_mode),
        ObjectRef::Inline { .. } => None,
    });
    let (row1, row2) = (ctx.card.y + 8.0, ctx.card.y + 38.0);
    let btn = |ctx: &mut RibbonDrawCtx<'_>, x, y, w, label: &str, on, action, tip| {
        let font = ctx.f_reg;
        ctx.small_btn(x, y, w, 24.0, label, font, on, action, tip);
    };

    let mut x = ctx.card.x + 10.0;
    for (i, (mode, label)) in [
        (None, "In Line"),
        (Some(WrapMode::Square), "Square"),
        (Some(WrapMode::Tight), "Tight"),
        (Some(WrapMode::TopAndBottom), "Top/Bot"),
        (Some(WrapMode::BehindText), "Behind"),
        (Some(WrapMode::InFrontOfText), "In Front"),
    ]
    .into_iter()
    .enumerate()
    {
        btn(
            ctx,
            x + (i % 3) as f32 * 68.0,
            if i < 3 { row1 } else { row2 },
            64.0,
            label,
            wrap == Some(mode),
            WidgetAction::ObjectSetWrap(mode),
            "Choose how text flows around the object",
        );
    }
    ctx.group_footer(x, 204.0, "Wrap Text", true);
    x += 216.0;

    let field = |v: Option<String>| v.unwrap_or_else(|| "–".to_string());
    let height = field(state.map(|s| format_inches(s.height)));
    let width = field(state.map(|s| format_inches(s.width)));
    let angle = field(state.map(|s| format!("{:.0}°", s.transform.degrees())));
    let modal = WidgetAction::OpenInlineModal;
    let size: [(f32, f32, f32, String, WidgetAction, &'static str); 5] = [
        (
            0.0,
            row1,
            104.0,
            format!("Height {height}"),
            modal(InlineModalKind::ObjectHeight),
            "Type an exact height",
        ),
        (
            0.0,
            row2,
            104.0,
            format!("Width {width}"),
            modal(InlineModalKind::ObjectWidth),
            "Type an exact width",
        ),
        (
            110.0,
            row1,
            72.0,
            "Size +10%".into(),
            WidgetAction::ObjectScale(110),
            "Enlarge",
        ),
        (
            110.0,
            row2,
            72.0,
            "Size -10%".into(),
            WidgetAction::ObjectScale(90),
            "Shrink",
        ),
        (
            188.0,
            row1,
            60.0,
            "Reset".into(),
            WidgetAction::ObjectReset,
            "Restore the original size and orientation",
        ),
    ];
    for (dx, y, w, label, action, tip) in size {
        btn(ctx, x + dx, y, w, &label, false, action, tip);
    }
    ctx.group_footer(x, 248.0, "Size", true);
    x += 260.0;

    let arrange: [(f32, f32, f32, String, WidgetAction, &'static str); 6] = [
        (
            0.0,
            row1,
            92.0,
            "Rotate Left".into(),
            WidgetAction::ObjectRotateBy(-90),
            "Rotate left 90°",
        ),
        (
            0.0,
            row2,
            92.0,
            "Rotate Right".into(),
            WidgetAction::ObjectRotateBy(90),
            "Rotate right 90°",
        ),
        (
            98.0,
            row1,
            66.0,
            "Flip H".into(),
            WidgetAction::ObjectFlip { horizontal: true },
            "Flip horizontally",
        ),
        (
            98.0,
            row2,
            66.0,
            "Flip V".into(),
            WidgetAction::ObjectFlip { horizontal: false },
            "Flip vertically",
        ),
        (
            170.0,
            row1,
            84.0,
            format!("Angle {angle}"),
            modal(InlineModalKind::ObjectRotation),
            "Type an exact angle",
        ),
        (
            170.0,
            row2,
            84.0,
            "Delete".into(),
            WidgetAction::ObjectDelete,
            "Delete the object",
        ),
    ];
    for (dx, y, w, label, action, tip) in arrange {
        btn(ctx, x + dx, y, w, &label, false, action, tip);
    }
    ctx.group_footer(x, 254.0, "Arrange", false);
}

fn draw_header_footer_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    let mut x = ctx.card.x + 10.0;
    let sec = ctrl.doc.sections.get(ctrl.current_section());
    let diff_first = sec.is_some_and(|s| s.props.different_first_page);
    let diff_odd = sec.is_some_and(|s| s.props.different_odd_even);

    let g0 = x;
    ctx.large_btn(
        x,
        74.0,
        IconKind::NewDoc,
        "Page Num",
        false,
        WidgetAction::InsertPageNumber,
        "Insert Dynamic Page Number",
    );
    ctx.large_btn(
        x + 78.0,
        74.0,
        IconKind::HeaderFooter,
        "Date",
        false,
        WidgetAction::HeaderFooterInsertDate,
        "Insert Current Date",
    );
    ctx.group_footer(g0, 154.0, "Insert", true);
    x += 164.0;

    let g1 = x;
    ctx.small_btn(
        x,
        ctx.card.y + 8.0,
        148.0,
        24.0,
        if diff_first {
            "[x] Different First Page"
        } else {
            "[ ] Different First Page"
        },
        ctx.f_reg,
        diff_first,
        WidgetAction::HeaderFooterToggleDiffFirst,
        "Toggle Different First Page Header/Footer",
    );
    ctx.small_btn(
        x,
        ctx.card.y + 38.0,
        148.0,
        24.0,
        if diff_odd {
            "[x] Diff Odd & Even"
        } else {
            "[ ] Diff Odd & Even"
        },
        ctx.f_reg,
        diff_odd,
        WidgetAction::HeaderFooterToggleDiffOddEven,
        "Toggle Different Odd & Even Pages",
    );
    ctx.group_footer(g1, 150.0, "Options", true);
    x += 160.0;

    let g2 = x;
    ctx.large_btn(
        x,
        96.0,
        IconKind::Reject,
        "Close H&F",
        false,
        WidgetAction::HeaderFooterClose,
        "Close Header & Footer Tools",
    );
    ctx.group_footer(g2, 98.0, "Close", false);
}

fn draw_equation_ribbon(ctx: &mut RibbonDrawCtx<'_>) {
    let mut x = ctx.card.x + 10.0;
    let g0 = x;
    ctx.large_btn(
        x,
        78.0,
        IconKind::Equation,
        "Edit LaTeX",
        false,
        WidgetAction::OpenInlineModal(InlineModalKind::Equation),
        "Open OMML/LaTeX Equation Editor",
    );
    ctx.group_footer(g0, 80.0, "Tools", true);
    x += 90.0;

    let g1 = x;
    let structs = [
        ("a/b", r"\frac{a}{b}", "Insert Fraction"),
        ("√x", r"\sqrt{x^2 + y^2}", "Insert Radical"),
        ("xⁿ", r"x^{n} + y_{i}", "Insert Script"),
        ("∫", r"\int_{0}^{\infty} e^{-x^2} dx", "Insert Integral"),
        ("∑", r"\sum_{i=1}^{n} x_i", "Insert Summation"),
        ("lim", r"\lim_{x \to 0} \frac{\sin x}{x}", "Insert Limit"),
    ];
    for (idx, (lbl, latex, tip)) in structs.into_iter().enumerate() {
        ctx.small_btn(
            x + (idx as f32) * 58.0,
            ctx.card.y + 18.0,
            54.0,
            32.0,
            lbl,
            ctx.f_bold,
            false,
            WidgetAction::EquationInsertSnippet(latex),
            tip,
        );
    }
    ctx.group_footer(g1, 348.0, "Structures (OMML 2D)", true);
    x += 358.0;

    let g2 = x;
    for (idx, sym) in ["α", "β", "π", "θ", "∞", "±", "≠", "≤"]
        .into_iter()
        .enumerate()
    {
        let col = idx % 4;
        let row = idx / 4;
        ctx.small_btn(
            x + (col as f32) * 32.0,
            ctx.card.y + 8.0 + (row as f32) * 30.0,
            28.0,
            24.0,
            sym,
            ctx.f_reg,
            false,
            WidgetAction::InsertSymbol(sym.to_string()),
            "Insert Math Symbol",
        );
    }
    ctx.group_footer(g2, 128.0, "Symbols", false);
}

#[allow(clippy::too_many_arguments)]
fn draw_find_bar(
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<HitTarget>,
    ctrl: &AppController,
    pal: WordPalette,
    f_reg: FontId,
    f_bold: FontId,
    x: f32,
    y: f32,
    hx: f32,
    hy: f32,
) {
    let w = 398.0;
    let h = if ctrl.find_replace_mode { 84.0 } else { 46.0 };
    cmds.push(UiDrawCmd::FillRoundedRect {
        x: x + 2.0,
        y: y + 3.0,
        w,
        h,
        radius: 6.0,
        color: pal.ribbon_card_shadow,
    });
    cmds.push(UiDrawCmd::FillRoundedRect {
        x,
        y,
        w,
        h,
        radius: 6.0,
        color: pal.ribbon_card_bg,
    });
    cmds.push(UiDrawCmd::StrokeRoundedRect {
        x,
        y,
        w,
        h,
        radius: 6.0,
        width: 1.2,
        color: pal.accent,
    });

    // Find input box
    let fi = UiRect::new(x + 10.0, y + 9.0, 178.0, 26.0);
    cmds.push(UiDrawCmd::FillRoundedRect {
        x: fi.x,
        y: fi.y,
        w: fi.w,
        h: fi.h,
        radius: 4.0,
        color: pal.input_bg,
    });
    cmds.push(UiDrawCmd::StrokeRoundedRect {
        x: fi.x,
        y: fi.y,
        w: fi.w,
        h: fi.h,
        radius: 4.0,
        width: if ctrl.find_focus_replace { 1.0 } else { 1.6 },
        color: if ctrl.find_focus_replace {
            pal.border
        } else {
            pal.accent
        },
    });
    let find_text = if ctrl.find_focus_replace {
        ctrl.find_query.clone()
    } else {
        with_caret(&ctrl.find_query, ctrl)
    };
    let find_disp = if ctrl.find_query.is_empty() {
        "Find in document...".to_string()
    } else {
        find_text
    };
    cmds.push(UiDrawCmd::Text {
        font_id: f_reg,
        font_size_px: 11.5,
        x: fi.x + 8.0,
        baseline_y: fi.y + 17.5,
        color: if ctrl.find_query.is_empty() {
            pal.text_muted
        } else {
            pal.text
        },
        text: find_disp,
    });
    hits.push(HitTarget {
        rect: fi,
        action: WidgetAction::FocusFindInput,
        tooltip: "Find text",
    });

    // Match counter
    let counter = if ctrl.find_matches.is_empty() {
        "0/0".to_string()
    } else {
        format!("{}/{}", ctrl.find_active_idx + 1, ctrl.find_matches.len())
    };
    cmds.push(UiDrawCmd::Text {
        font_id: f_reg,
        font_size_px: 10.5,
        x: x + 194.0,
        baseline_y: y + 26.5,
        color: pal.text_muted,
        text: counter,
    });

    // Buttons: Prev, Next, Case, Wildcards, Close
    let btns: [(f32, f32, &str, bool, WidgetAction, &str); 5] = [
        (
            x + 234.0,
            24.0,
            "<",
            false,
            WidgetAction::FindPrev,
            "Previous Match",
        ),
        (
            x + 260.0,
            24.0,
            ">",
            false,
            WidgetAction::FindNext,
            "Next Match",
        ),
        (
            x + 288.0,
            28.0,
            "Aa",
            ctrl.find_match_case,
            WidgetAction::ToggleFindCase,
            "Match Case",
        ),
        (
            x + 320.0,
            28.0,
            ".*",
            ctrl.find_wildcards,
            WidgetAction::ToggleFindWildcards,
            "Word Wildcards",
        ),
        (
            x + 362.0,
            26.0,
            "x",
            false,
            WidgetAction::CloseFind,
            "Close (Esc)",
        ),
    ];
    for (bx, bw, lbl, active, act, tip) in btns {
        let br = UiRect::new(bx, y + 9.0, bw, 26.0);
        if active || br.contains(hx, hy) {
            cmds.push(UiDrawCmd::FillRoundedRect {
                x: br.x,
                y: br.y,
                w: br.w,
                h: br.h,
                radius: 4.0,
                color: if active { pal.active_bg } else { pal.hover_bg },
            });
        }
        cmds.push(UiDrawCmd::Text {
            font_id: f_bold,
            font_size_px: 11.0,
            x: br.x + 7.0,
            baseline_y: br.y + 17.0,
            color: if active { pal.accent } else { pal.text },
            text: lbl.to_string(),
        });
        hits.push(HitTarget {
            rect: br,
            action: act,
            tooltip: tip,
        });
    }

    if ctrl.find_replace_mode {
        let ri = UiRect::new(x + 10.0, y + 46.0, 178.0, 26.0);
        cmds.push(UiDrawCmd::FillRoundedRect {
            x: ri.x,
            y: ri.y,
            w: ri.w,
            h: ri.h,
            radius: 4.0,
            color: pal.input_bg,
        });
        cmds.push(UiDrawCmd::StrokeRoundedRect {
            x: ri.x,
            y: ri.y,
            w: ri.w,
            h: ri.h,
            radius: 4.0,
            width: if ctrl.find_focus_replace { 1.6 } else { 1.0 },
            color: if ctrl.find_focus_replace {
                pal.accent
            } else {
                pal.border
            },
        });
        let replace_text = if ctrl.find_focus_replace {
            with_caret(&ctrl.replace_query, ctrl)
        } else {
            ctrl.replace_query.clone()
        };
        let rep_disp = if ctrl.replace_query.is_empty() {
            "Replace with...".to_string()
        } else {
            replace_text
        };
        cmds.push(UiDrawCmd::Text {
            font_id: f_reg,
            font_size_px: 11.5,
            x: ri.x + 8.0,
            baseline_y: ri.y + 17.5,
            color: if ctrl.replace_query.is_empty() {
                pal.text_muted
            } else {
                pal.text
            },
            text: rep_disp,
        });
        hits.push(HitTarget {
            rect: ri,
            action: WidgetAction::FocusReplaceInput,
            tooltip: "Replacement text",
        });

        let r1 = UiRect::new(x + 196.0, y + 46.0, 82.0, 26.0);
        cmds.push(UiDrawCmd::FillRoundedRect {
            x: r1.x,
            y: r1.y,
            w: r1.w,
            h: r1.h,
            radius: 4.0,
            color: if r1.contains(hx, hy) {
                pal.hover_bg
            } else {
                pal.panel_bg
            },
        });
        cmds.push(UiDrawCmd::StrokeRoundedRect {
            x: r1.x,
            y: r1.y,
            w: r1.w,
            h: r1.h,
            radius: 4.0,
            width: 1.0,
            color: pal.border,
        });
        cmds.push(UiDrawCmd::Text {
            font_id: f_reg,
            font_size_px: 11.0,
            x: r1.x + 14.0,
            baseline_y: r1.y + 17.0,
            color: pal.text,
            text: "Replace".to_string(),
        });
        hits.push(HitTarget {
            rect: r1,
            action: WidgetAction::FindReplaceOne,
            tooltip: "Replace current match",
        });

        let ra = UiRect::new(x + 286.0, y + 46.0, 98.0, 26.0);
        cmds.push(UiDrawCmd::FillRoundedRect {
            x: ra.x,
            y: ra.y,
            w: ra.w,
            h: ra.h,
            radius: 4.0,
            color: if ra.contains(hx, hy) {
                pal.accent_hover
            } else {
                pal.accent
            },
        });
        cmds.push(UiDrawCmd::Text {
            font_id: f_bold,
            font_size_px: 11.0,
            x: ra.x + 14.0,
            baseline_y: ra.y + 17.0,
            color: Color::WHITE,
            text: "Replace All".to_string(),
        });
        hits.push(HitTarget {
            rect: ra,
            action: WidgetAction::FindReplaceAll,
            tooltip: "Replace all matches",
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_inline_modal(
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<HitTarget>,
    ctrl: &AppController,
    kind: InlineModalKind,
    pal: WordPalette,
    f_reg: FontId,
    f_bold: FontId,
    f_mono: FontId,
    vw: f32,
    y: f32,
    hx: f32,
    hy: f32,
) {
    let w = 460.0;
    let h = 114.0;
    let x = ((vw - w) * 0.5).max(20.0);
    cmds.push(UiDrawCmd::FillRoundedRect {
        x: x + 3.0,
        y: y + 4.0,
        w,
        h,
        radius: 8.0,
        color: pal.ribbon_card_shadow,
    });
    cmds.push(UiDrawCmd::FillRoundedRect {
        x,
        y,
        w,
        h,
        radius: 8.0,
        color: pal.ribbon_card_bg,
    });
    cmds.push(UiDrawCmd::StrokeRoundedRect {
        x,
        y,
        w,
        h,
        radius: 8.0,
        width: 1.5,
        color: pal.accent,
    });

    let title = match kind {
        InlineModalKind::Equation => "Insert OMML Equation (LaTeX syntax, e.g. \\frac{a+b}{c})",
        InlineModalKind::NewComment => "Add Review Comment",
        InlineModalKind::Hyperlink => "Insert Hyperlink URL (Ctrl+K, e.g. https://example.com)",
        InlineModalKind::MergeField => "Insert Mail Merge Field Name (e.g. Email, City)",
        InlineModalKind::ObjectWidth => "Width (e.g. 3.5 in, 9 cm, 90 mm)",
        InlineModalKind::ObjectHeight => "Height (e.g. 3.5 in, 9 cm, 90 mm)",
        InlineModalKind::ObjectRotation => "Rotation in degrees, clockwise (e.g. 45, -90)",
        InlineModalKind::Word(prompt) => prompt.title(),
    };
    cmds.push(UiDrawCmd::Text {
        font_id: f_bold,
        font_size_px: 12.0,
        x: x + 16.0,
        baseline_y: y + 24.0,
        color: pal.text,
        text: title.to_string(),
    });

    let ir = UiRect::new(x + 16.0, y + 36.0, w - 32.0, 30.0);
    cmds.push(UiDrawCmd::FillRoundedRect {
        x: ir.x,
        y: ir.y,
        w: ir.w,
        h: ir.h,
        radius: 4.0,
        color: pal.input_bg,
    });
    cmds.push(UiDrawCmd::StrokeRoundedRect {
        x: ir.x,
        y: ir.y,
        w: ir.w,
        h: ir.h,
        radius: 4.0,
        width: 1.5,
        color: pal.accent,
    });
    cmds.push(UiDrawCmd::Text {
        font_id: if kind == InlineModalKind::Equation {
            f_mono
        } else {
            f_reg
        },
        font_size_px: 12.0,
        x: ir.x + 10.0,
        baseline_y: ir.y + 19.5,
        color: pal.text,
        text: with_caret(&ctrl.inline_modal_text, ctrl),
    });
    hits.push(HitTarget {
        rect: ir,
        action: WidgetAction::FocusInlineModalInput,
        tooltip: "Type text and press Enter",
    });

    let ok_r = UiRect::new(x + w - 180.0, y + 76.0, 82.0, 26.0);
    cmds.push(UiDrawCmd::FillRoundedRect {
        x: ok_r.x,
        y: ok_r.y,
        w: ok_r.w,
        h: ok_r.h,
        radius: 4.0,
        color: if ok_r.contains(hx, hy) {
            pal.accent_hover
        } else {
            pal.accent
        },
    });
    cmds.push(UiDrawCmd::Text {
        font_id: f_bold,
        font_size_px: 11.5,
        x: ok_r.x + 22.0,
        baseline_y: ok_r.y + 17.5,
        color: Color::WHITE,
        text: "Insert".to_string(),
    });
    hits.push(HitTarget {
        rect: ok_r,
        action: WidgetAction::SubmitInlineModal,
        tooltip: "Insert (Enter)",
    });

    let cancel_r = UiRect::new(x + w - 90.0, y + 76.0, 74.0, 26.0);
    cmds.push(UiDrawCmd::FillRoundedRect {
        x: cancel_r.x,
        y: cancel_r.y,
        w: cancel_r.w,
        h: cancel_r.h,
        radius: 4.0,
        color: if cancel_r.contains(hx, hy) {
            pal.hover_bg
        } else {
            pal.panel_bg
        },
    });
    cmds.push(UiDrawCmd::StrokeRoundedRect {
        x: cancel_r.x,
        y: cancel_r.y,
        w: cancel_r.w,
        h: cancel_r.h,
        radius: 4.0,
        width: 1.0,
        color: pal.border,
    });
    cmds.push(UiDrawCmd::Text {
        font_id: f_reg,
        font_size_px: 11.5,
        x: cancel_r.x + 16.0,
        baseline_y: cancel_r.y + 17.5,
        color: pal.text,
        text: "Cancel".to_string(),
    });
    hits.push(HitTarget {
        rect: cancel_r,
        action: WidgetAction::CancelInlineModal,
        tooltip: "Cancel (Esc)",
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_popover(
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<HitTarget>,
    ctrl: &AppController,
    pop: ActivePopover,
    pal: WordPalette,
    f_reg: FontId,
    f_bold: FontId,
    f_serif: FontId,
    f_mono: FontId,
    hx: f32,
    hy: f32,
) {
    let top_y = TITLE_BAR_H + TAB_BAR_H + 38.0;
    let draw_shell = |cmds: &mut Vec<UiDrawCmd>, r: UiRect| {
        cmds.push(UiDrawCmd::FillRoundedRect {
            x: r.x + 2.0,
            y: r.y + 4.0,
            w: r.w,
            h: r.h,
            radius: 6.0,
            color: pal.ribbon_card_shadow,
        });
        cmds.push(UiDrawCmd::FillRoundedRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius: 6.0,
            color: pal.ribbon_card_bg,
        });
        cmds.push(UiDrawCmd::StrokeRoundedRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius: 6.0,
            width: 1.0,
            color: pal.border,
        });
    };

    match pop {
        ActivePopover::More(tab) => {
            const COLUMN: f32 = 292.0;
            const ROW: f32 = 22.0;
            let mut groups: Vec<(&str, Vec<&crate::commands::CommandInfo>)> = Vec::new();
            for command in crate::commands::menu(tab) {
                match groups.last_mut() {
                    Some((name, list)) if *name == command.group => list.push(command),
                    _ => groups.push((command.group, vec![command])),
                }
            }
            let rows = groups.iter().map(|(_, list)| list.len()).max().unwrap_or(0);
            let w = COLUMN * groups.len() as f32 + 12.0;
            let x = (ctrl.viewport_width as f32 - w - 10.0).max(4.0);
            let y = TITLE_BAR_H + TAB_BAR_H + 2.0;
            let shell = UiRect::new(x, y, w, ROW * (rows as f32 + 1.0) + 16.0);
            draw_shell(cmds, shell);
            hits.push(HitTarget {
                rect: shell,
                action: WidgetAction::Noop,
                tooltip: "",
            });
            for (column, (name, list)) in groups.iter().enumerate() {
                let left = shell.x + 6.0 + COLUMN * column as f32;
                cmds.push(UiDrawCmd::Text {
                    font_id: f_bold,
                    font_size_px: 11.0,
                    x: left + 8.0,
                    baseline_y: shell.y + 21.0,
                    color: pal.text_muted,
                    text: (*name).to_string(),
                });
                for (row, command) in list.iter().enumerate() {
                    let top = shell.y + 8.0 + ROW * (row as f32 + 1.0);
                    let rect = UiRect::new(left, top, COLUMN - 6.0, ROW - 1.0);
                    if rect.contains(hx, hy) {
                        cmds.push(UiDrawCmd::FillRoundedRect {
                            x: rect.x,
                            y: rect.y,
                            w: rect.w,
                            h: rect.h,
                            radius: 4.0,
                            color: pal.hover_bg,
                        });
                    }
                    let baseline_y = rect.y + 15.0;
                    cmds.push(UiDrawCmd::Text {
                        font_id: f_reg,
                        font_size_px: 11.5,
                        x: rect.x + 8.0,
                        baseline_y,
                        color: pal.text,
                        text: command.title.trim().to_string(),
                    });
                    if !command.shortcut.is_empty() {
                        let size = 10.0;
                        let wide = text_width_px(ctrl.fonts(), f_reg, size, command.shortcut);
                        cmds.push(UiDrawCmd::Text {
                            font_id: f_reg,
                            font_size_px: size,
                            x: rect.x + rect.w - wide - 8.0,
                            baseline_y,
                            color: pal.text_muted,
                            text: command.shortcut.to_string(),
                        });
                    }
                    hits.push(HitTarget {
                        rect,
                        action: WidgetAction::Word(command.command),
                        tooltip: command.title,
                    });
                }
            }
        }
        ActivePopover::FontFamily => {
            let names = ctrl.font_menu();
            let list = PopupList {
                total: names.len(),
                shown: FONT_MENU_ROWS,
            };
            let start = ctrl.popup_start();
            let look = |name: &str| match name {
                "Liberation Serif" | "Times New Roman" | "Georgia" => f_serif,
                "Liberation Mono" | "Courier New" => f_mono,
                _ => f_reg,
            };
            let shown = names.into_iter().skip(start).take(FONT_MENU_ROWS);
            let items: Vec<(String, FontId)> = shown.map(|n| (n.clone(), look(&n))).collect();
            let r = UiRect::new(168.0, top_y, 200.0, (items.len() as f32) * 24.0 + 40.0);
            draw_shell(cmds, r);
            let track = UiRect::new(r.x, r.y + 5.0, r.w - 2.0, r.h - 44.0);
            draw_scroll_mark(cmds, track, list, start, pal);
            for (idx, (name, fid)) in items.iter().enumerate() {
                let ir = UiRect::new(r.x + 5.0, r.y + 5.0 + (idx as f32) * 24.0, r.w - 10.0, 22.0);
                if ir.contains(hx, hy) {
                    cmds.push(UiDrawCmd::FillRoundedRect {
                        x: ir.x,
                        y: ir.y,
                        w: ir.w,
                        h: ir.h,
                        radius: 4.0,
                        color: pal.hover_bg,
                    });
                }
                cmds.push(UiDrawCmd::Text {
                    font_id: *fid,
                    font_size_px: 11.5,
                    x: ir.x + 8.0,
                    baseline_y: ir.y + 15.5,
                    color: pal.text,
                    text: name.clone(),
                });
                hits.push(HitTarget {
                    rect: ir,
                    action: WidgetAction::SetFontFamily(name.clone()),
                    tooltip: "Set font family",
                });
            }
            let mgr_r = UiRect::new(r.x + 6.0, r.y + r.h - 30.0, r.w - 12.0, 24.0);
            cmds.push(UiDrawCmd::FillRoundedRect {
                x: mgr_r.x,
                y: mgr_r.y,
                w: mgr_r.w,
                h: mgr_r.h,
                radius: 4.0,
                color: if mgr_r.contains(hx, hy) {
                    pal.accent_hover
                } else {
                    pal.accent
                },
            });
            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.0,
                x: mgr_r.x + 12.0,
                baseline_y: mgr_r.y + 16.0,
                color: Color::WHITE,
                text: "+ Download Global Fonts...".to_string(),
            });
            hits.push(HitTarget {
                rect: mgr_r,
                action: WidgetAction::OpenModalDialog(ModalDialogKind::FontManager),
                tooltip: "Open Global Font Manager (Arabic, Chinese, Korean, Office)",
            });
        }
        ActivePopover::FontSize => {
            let sizes: [u16; 12] = [8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 36];
            let r = UiRect::new(258.0, top_y, 72.0, (sizes.len() as f32) * 22.0 + 10.0);
            draw_shell(cmds, r);
            for (idx, &pt) in sizes.iter().enumerate() {
                let ir = UiRect::new(r.x + 5.0, r.y + 5.0 + (idx as f32) * 22.0, r.w - 10.0, 20.0);
                if ir.contains(hx, hy) {
                    cmds.push(UiDrawCmd::FillRoundedRect {
                        x: ir.x,
                        y: ir.y,
                        w: ir.w,
                        h: ir.h,
                        radius: 3.0,
                        color: pal.hover_bg,
                    });
                }
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 11.5,
                    x: ir.x + 14.0,
                    baseline_y: ir.y + 14.5,
                    color: pal.text,
                    text: pt.to_string(),
                });
                hits.push(HitTarget {
                    rect: ir,
                    action: WidgetAction::SetFontSize(HalfPt(pt * 2)),
                    tooltip: "Set font size",
                });
            }
        }
        ActivePopover::FontColor => {
            let colors: [Color; 15] = [
                Color::rgb(0x00, 0x00, 0x00),
                Color::rgb(0x44, 0x54, 0x6A),
                Color::rgb(0x18, 0x5A, 0xBD),
                Color::rgb(0xED, 0x7D, 0x31),
                Color::rgb(0x70, 0xAD, 0x47),
                Color::rgb(0xC0, 0x00, 0x00),
                Color::rgb(0xFF, 0x00, 0x00),
                Color::rgb(0xFF, 0xC0, 0x00),
                Color::rgb(0x00, 0xB0, 0x50),
                Color::rgb(0x00, 0x70, 0xC0),
                Color::rgb(0x00, 0x20, 0x60),
                Color::rgb(0x70, 0x30, 0xA0),
                Color::rgb(0x59, 0x59, 0x59),
                Color::rgb(0x80, 0x80, 0x80),
                Color::rgb(0xA6, 0xA6, 0xA6),
            ];
            let r = UiRect::new(310.0, top_y + 32.0, 152.0, 114.0);
            draw_shell(cmds, r);
            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 10.5,
                x: r.x + 10.0,
                baseline_y: r.y + 16.0,
                color: pal.text_muted,
                text: "Theme & Standard Colors".to_string(),
            });
            for (idx, &c) in colors.iter().enumerate() {
                let col = idx % 5;
                let row = idx / 5;
                let sr = UiRect::new(
                    r.x + 10.0 + (col as f32) * 27.0,
                    r.y + 24.0 + (row as f32) * 27.0,
                    22.0,
                    22.0,
                );
                cmds.push(UiDrawCmd::FillRoundedRect {
                    x: sr.x,
                    y: sr.y,
                    w: sr.w,
                    h: sr.h,
                    radius: 3.0,
                    color: c,
                });
                if sr.contains(hx, hy) {
                    cmds.push(UiDrawCmd::StrokeRoundedRect {
                        x: sr.x - 1.5,
                        y: sr.y - 1.5,
                        w: sr.w + 3.0,
                        h: sr.h + 3.0,
                        radius: 4.0,
                        width: 1.5,
                        color: pal.accent,
                    });
                }
                hits.push(HitTarget {
                    rect: sr,
                    action: WidgetAction::SetTextColor(Some(c)),
                    tooltip: "Set font color",
                });
            }
        }
        ActivePopover::HighlightColor => {
            let swatches: [(Option<Color>, &str); 6] = [
                (Some(Color::rgb(0xFF, 0xF2, 0x00)), "Yellow"),
                (Some(Color::rgb(0x90, 0xEE, 0x90)), "Green"),
                (Some(Color::rgb(0x80, 0xEC, 0xFF)), "Cyan"),
                (Some(Color::rgb(0xFF, 0xB6, 0xC1)), "Pink"),
                (Some(Color::rgb(0xFF, 0xD5, 0x80)), "Orange"),
                (None, "No Color"),
            ];
            let r = UiRect::new(
                280.0,
                top_y + 32.0,
                134.0,
                (swatches.len() as f32) * 24.0 + 10.0,
            );
            draw_shell(cmds, r);
            for (idx, (col, lbl)) in swatches.iter().enumerate() {
                let ir = UiRect::new(r.x + 5.0, r.y + 5.0 + (idx as f32) * 24.0, r.w - 10.0, 22.0);
                if ir.contains(hx, hy) {
                    cmds.push(UiDrawCmd::FillRoundedRect {
                        x: ir.x,
                        y: ir.y,
                        w: ir.w,
                        h: ir.h,
                        radius: 3.0,
                        color: pal.hover_bg,
                    });
                }
                cmds.push(UiDrawCmd::FillRect {
                    x: ir.x + 6.0,
                    y: ir.y + 4.0,
                    w: 14.0,
                    h: 14.0,
                    color: col.unwrap_or(Color::WHITE),
                });
                cmds.push(UiDrawCmd::StrokeRect {
                    x: ir.x + 6.0,
                    y: ir.y + 4.0,
                    w: 14.0,
                    h: 14.0,
                    width: 0.8,
                    color: pal.border,
                });
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 11.0,
                    x: ir.x + 26.0,
                    baseline_y: ir.y + 15.0,
                    color: pal.text,
                    text: (*lbl).to_string(),
                });
                hits.push(HitTarget {
                    rect: ir,
                    action: WidgetAction::SetHighlightColor(*col),
                    tooltip: lbl,
                });
            }
        }
        ActivePopover::LineSpacing => {
            let opts = [
                ("1.0 (Single)", LineSpacing::Auto(Line240::SINGLE)),
                ("1.15 (Word Default)", LineSpacing::Auto(Line240(276))),
                ("1.5 Lines", LineSpacing::Auto(Line240::ONE_HALF)),
                ("2.0 (Double)", LineSpacing::Auto(Line240::DOUBLE)),
            ];
            let r = UiRect::new(
                490.0,
                top_y + 32.0,
                152.0,
                (opts.len() as f32) * 26.0 + 10.0,
            );
            draw_shell(cmds, r);
            for (idx, (lbl, ls)) in opts.iter().enumerate() {
                let ir = UiRect::new(r.x + 5.0, r.y + 5.0 + (idx as f32) * 26.0, r.w - 10.0, 24.0);
                if ir.contains(hx, hy) {
                    cmds.push(UiDrawCmd::FillRoundedRect {
                        x: ir.x,
                        y: ir.y,
                        w: ir.w,
                        h: ir.h,
                        radius: 4.0,
                        color: pal.hover_bg,
                    });
                }
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 11.5,
                    x: ir.x + 8.0,
                    baseline_y: ir.y + 16.0,
                    color: pal.text,
                    text: (*lbl).to_string(),
                });
                hits.push(HitTarget {
                    rect: ir,
                    action: WidgetAction::Ribbon(RibbonCommand::LineSpacing(*ls)),
                    tooltip: lbl,
                });
            }
        }
        ActivePopover::TableGrid => {
            // Microsoft Word's signature 6x6 interactive Table Grid Picker!
            let cell_sz = 22.0_f32;
            let gap = 3.0_f32;
            let r = UiRect::new(
                88.0,
                top_y + 42.0,
                6.0 * (cell_sz + gap) + 20.0,
                6.0 * (cell_sz + gap) + 38.0,
            );
            draw_shell(cmds, r);

            let mut hover_r = 0_usize;
            let mut hover_c = 0_usize;
            for rr in 0..6 {
                for cc in 0..6 {
                    let cx = r.x + 10.0 + (cc as f32) * (cell_sz + gap);
                    let cy = r.y + 28.0 + (rr as f32) * (cell_sz + gap);
                    if UiRect::new(cx, cy, cell_sz, cell_sz).contains(hx, hy) {
                        hover_r = rr + 1;
                        hover_c = cc + 1;
                    }
                }
            }
            let title = if hover_r > 0 {
                format!("{hover_c} x {hover_r} Table")
            } else {
                "Insert Table".to_string()
            };
            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 11.5,
                x: r.x + 10.0,
                baseline_y: r.y + 18.0,
                color: pal.accent,
                text: title,
            });
            for rr in 0..6 {
                for cc in 0..6 {
                    let cr = UiRect::new(
                        r.x + 10.0 + (cc as f32) * (cell_sz + gap),
                        r.y + 28.0 + (rr as f32) * (cell_sz + gap),
                        cell_sz,
                        cell_sz,
                    );
                    let selected = rr < hover_r && cc < hover_c;
                    cmds.push(UiDrawCmd::FillRoundedRect {
                        x: cr.x,
                        y: cr.y,
                        w: cr.w,
                        h: cr.h,
                        radius: 2.0,
                        color: if selected {
                            pal.active_bg
                        } else {
                            pal.input_bg
                        },
                    });
                    cmds.push(UiDrawCmd::StrokeRoundedRect {
                        x: cr.x,
                        y: cr.y,
                        w: cr.w,
                        h: cr.h,
                        radius: 2.0,
                        width: 1.0,
                        color: if selected { pal.accent } else { pal.border },
                    });
                    hits.push(HitTarget {
                        rect: cr,
                        action: WidgetAction::InsertTable {
                            rows: rr + 1,
                            cols: cc + 1,
                        },
                        tooltip: "Insert table",
                    });
                }
            }
        }
        ActivePopover::MarkupMode => {
            let items = [
                ("All Markup", MarkupDisplayMode::AllMarkup),
                ("Simple Markup", MarkupDisplayMode::SimpleMarkup),
                ("No Markup", MarkupDisplayMode::NoMarkup),
                ("Original", MarkupDisplayMode::Original),
            ];
            let r = UiRect::new(
                368.0,
                top_y + 16.0,
                144.0,
                (items.len() as f32) * 26.0 + 10.0,
            );
            draw_shell(cmds, r);
            for (idx, (lbl, m)) in items.iter().enumerate() {
                let ir = UiRect::new(r.x + 5.0, r.y + 5.0 + (idx as f32) * 26.0, r.w - 10.0, 24.0);
                if ir.contains(hx, hy) {
                    cmds.push(UiDrawCmd::FillRoundedRect {
                        x: ir.x,
                        y: ir.y,
                        w: ir.w,
                        h: ir.h,
                        radius: 4.0,
                        color: pal.hover_bg,
                    });
                }
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 11.5,
                    x: ir.x + 8.0,
                    baseline_y: ir.y + 16.0,
                    color: pal.text,
                    text: (*lbl).to_string(),
                });
                hits.push(HitTarget {
                    rect: ir,
                    action: WidgetAction::Ribbon(RibbonCommand::SetMarkupMode(*m)),
                    tooltip: lbl,
                });
            }
        }
        ActivePopover::Margins => {
            let items = [
                ("Normal (1.0 in)", Twip(1440)),
                ("Narrow (0.5 in)", Twip(720)),
                ("Moderate (0.75 in)", Twip(1080)),
                ("Wide (1.5 in)", Twip(2160)),
            ];
            let r = UiRect::new(
                18.0,
                top_y + 42.0,
                152.0,
                (items.len() as f32) * 26.0 + 10.0,
            );
            draw_shell(cmds, r);
            for (idx, (lbl, tw)) in items.iter().enumerate() {
                let ir = UiRect::new(r.x + 5.0, r.y + 5.0 + (idx as f32) * 26.0, r.w - 10.0, 24.0);
                if ir.contains(hx, hy) {
                    cmds.push(UiDrawCmd::FillRoundedRect {
                        x: ir.x,
                        y: ir.y,
                        w: ir.w,
                        h: ir.h,
                        radius: 4.0,
                        color: pal.hover_bg,
                    });
                }
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 11.5,
                    x: ir.x + 8.0,
                    baseline_y: ir.y + 16.0,
                    color: pal.text,
                    text: (*lbl).to_string(),
                });
                hits.push(HitTarget {
                    rect: ir,
                    action: WidgetAction::SetMargins(*tw),
                    tooltip: lbl,
                });
            }
        }
        ActivePopover::Watermark => {
            let items: [(&str, Option<&str>); 4] = [
                ("No Watermark", None),
                ("CONFIDENTIAL", Some("CONFIDENTIAL")),
                ("DRAFT", Some("DRAFT")),
                ("DO NOT COPY", Some("DO NOT COPY")),
            ];
            let r = UiRect::new(
                426.0,
                top_y + 42.0,
                148.0,
                (items.len() as f32) * 26.0 + 10.0,
            );
            draw_shell(cmds, r);
            for (idx, (lbl, txt)) in items.iter().enumerate() {
                let ir = UiRect::new(r.x + 5.0, r.y + 5.0 + (idx as f32) * 26.0, r.w - 10.0, 24.0);
                if ir.contains(hx, hy) {
                    cmds.push(UiDrawCmd::FillRoundedRect {
                        x: ir.x,
                        y: ir.y,
                        w: ir.w,
                        h: ir.h,
                        radius: 4.0,
                        color: pal.hover_bg,
                    });
                }
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 11.5,
                    x: ir.x + 8.0,
                    baseline_y: ir.y + 16.0,
                    color: pal.text,
                    text: (*lbl).to_string(),
                });
                let wm = txt.map(|t| Watermark {
                    text: t.to_string(),
                    font_family: "Liberation Sans".to_string(),
                    color: Color::rgb(0xC8, 0xC8, 0xD0),
                    diagonal: true,
                });
                hits.push(HitTarget {
                    rect: ir,
                    action: WidgetAction::SetWatermark(wm),
                    tooltip: lbl,
                });
            }
        }
        ActivePopover::PasteMode => {
            let items = [
                ("Keep Source Formatting", kata_io::PasteMode::KeepSource),
                ("Merge Formatting", kata_io::PasteMode::MergeFormatting),
                ("Keep Text Only (Plain)", kata_io::PasteMode::KeepTextOnly),
            ];
            let r = UiRect::new(
                16.0,
                top_y + 42.0,
                178.0,
                (items.len() as f32) * 26.0 + 10.0,
            );
            draw_shell(cmds, r);
            for (idx, (lbl, mode)) in items.into_iter().enumerate() {
                let ir = UiRect::new(r.x + 5.0, r.y + 5.0 + (idx as f32) * 26.0, r.w - 10.0, 24.0);
                if ir.contains(hx, hy) {
                    cmds.push(UiDrawCmd::FillRoundedRect {
                        x: ir.x,
                        y: ir.y,
                        w: ir.w,
                        h: ir.h,
                        radius: 4.0,
                        color: pal.hover_bg,
                    });
                }
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 11.5,
                    x: ir.x + 8.0,
                    baseline_y: ir.y + 16.0,
                    color: pal.text,
                    text: lbl.to_string(),
                });
                hits.push(HitTarget {
                    rect: ir,
                    action: WidgetAction::Ribbon(RibbonCommand::Paste(mode)),
                    tooltip: lbl,
                });
            }
        }
        ActivePopover::ChangeCase => {
            let items = [
                ("Sentence case.", CaseTransform::Sentence),
                ("lowercase", CaseTransform::Lower),
                ("UPPERCASE", CaseTransform::Upper),
                ("Capitalize Each Word", CaseTransform::CapitalizeWords),
                ("tOGGLE cASE", CaseTransform::Toggle),
            ];
            let r = UiRect::new(330.0, top_y, 168.0, (items.len() as f32) * 26.0 + 10.0);
            draw_shell(cmds, r);
            for (idx, (lbl, mode)) in items.into_iter().enumerate() {
                let ir = UiRect::new(r.x + 5.0, r.y + 5.0 + (idx as f32) * 26.0, r.w - 10.0, 24.0);
                if ir.contains(hx, hy) {
                    cmds.push(UiDrawCmd::FillRoundedRect {
                        x: ir.x,
                        y: ir.y,
                        w: ir.w,
                        h: ir.h,
                        radius: 4.0,
                        color: pal.hover_bg,
                    });
                }
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 11.5,
                    x: ir.x + 8.0,
                    baseline_y: ir.y + 16.0,
                    color: pal.text,
                    text: lbl.to_string(),
                });
                hits.push(HitTarget {
                    rect: ir,
                    action: WidgetAction::ChangeCase(mode),
                    tooltip: lbl,
                });
            }
        }
        ActivePopover::ParagraphBorders => {
            let items: [(&str, WidgetAction); 7] = [
                (
                    "Bottom Border",
                    WidgetAction::SetParagraphBorder(BorderPreset::Bottom),
                ),
                (
                    "Top Border",
                    WidgetAction::SetParagraphBorder(BorderPreset::Top),
                ),
                (
                    "Left Border",
                    WidgetAction::SetParagraphBorder(BorderPreset::Left),
                ),
                (
                    "Right Border",
                    WidgetAction::SetParagraphBorder(BorderPreset::Right),
                ),
                (
                    "Outside Box Border",
                    WidgetAction::SetParagraphBorder(BorderPreset::Box),
                ),
                (
                    "No Border",
                    WidgetAction::SetParagraphBorder(BorderPreset::None),
                ),
                (
                    "Borders & Shading...",
                    WidgetAction::OpenModalDialog(ModalDialogKind::BordersAndShading),
                ),
            ];
            let r = UiRect::new(
                540.0,
                top_y + 32.0,
                174.0,
                (items.len() as f32) * 26.0 + 10.0,
            );
            draw_shell(cmds, r);
            for (idx, (lbl, act)) in items.into_iter().enumerate() {
                let ir = UiRect::new(r.x + 5.0, r.y + 5.0 + (idx as f32) * 26.0, r.w - 10.0, 24.0);
                if ir.contains(hx, hy) {
                    cmds.push(UiDrawCmd::FillRoundedRect {
                        x: ir.x,
                        y: ir.y,
                        w: ir.w,
                        h: ir.h,
                        radius: 4.0,
                        color: pal.hover_bg,
                    });
                }
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 11.5,
                    x: ir.x + 8.0,
                    baseline_y: ir.y + 16.0,
                    color: pal.text,
                    text: lbl.to_string(),
                });
                hits.push(HitTarget {
                    rect: ir,
                    action: act,
                    tooltip: lbl,
                });
            }
        }
    }
}

/// An entry of the File menu: some open a page there, the others act at once.
pub(crate) struct FileMenuEntry {
    pub label: &'static str,
    /// Chooses it on the keyboard.
    pub letter: &'static str,
    pub icon: IconKind,
    pub action: WidgetAction,
}

pub(crate) fn file_menu() -> [FileMenuEntry; 8] {
    let entry = |label, letter, icon, action| FileMenuEntry {
        label,
        letter,
        icon,
        action,
    };
    let page = WidgetAction::OpenBackstage;
    [
        entry("New", "n", IconKind::NewDoc, page(BackstageSection::New)),
        entry(
            "Open",
            "o",
            IconKind::OpenFolder,
            WidgetAction::FileOpenDialog,
        ),
        entry(
            "Info",
            "i",
            IconKind::Navigation,
            page(BackstageSection::Info),
        ),
        entry("Save", "s", IconKind::Save, WidgetAction::FileSave),
        entry(
            "Save As",
            "a",
            IconKind::Save,
            WidgetAction::FileSaveAsDialog,
        ),
        entry("Print", "p", IconKind::Print, page(BackstageSection::Print)),
        entry(
            "Export to PDF",
            "e",
            IconKind::Pdf,
            WidgetAction::FileExportPdfDialog,
        ),
        entry("Close", "c", IconKind::Close, WidgetAction::CloseWindow),
    ]
}

/// Width of the File menu.
pub(crate) const BACKSTAGE_RAIL_W: f32 = 200.0;

#[allow(clippy::too_many_arguments)]
fn draw_backstage(
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<HitTarget>,
    ctrl: &AppController,
    pal: WordPalette,
    f_reg: FontId,
    f_bold: FontId,
    vw: f32,
    vh: f32,
    hx: f32,
    hy: f32,
) {
    let rail_w = BACKSTAGE_RAIL_W;
    // Left royal-blue rail
    cmds.push(UiDrawCmd::FillRect {
        x: 0.0,
        y: 0.0,
        w: rail_w,
        h: vh,
        color: pal.backstage_rail,
    });
    // The Print page draws its own background, around the preview.
    if ctrl.backstage_section != BackstageSection::Print {
        cmds.push(UiDrawCmd::FillRect {
            x: rail_w,
            y: 0.0,
            w: vw - rail_w,
            h: vh,
            color: pal.panel_bg,
        });
    }

    // Back Arrow button
    let back_r = UiRect::new(16.0, 18.0, 120.0, 34.0);
    if back_r.contains(hx, hy) {
        cmds.push(UiDrawCmd::FillRoundedRect {
            x: back_r.x,
            y: back_r.y,
            w: back_r.w,
            h: back_r.h,
            radius: 4.0,
            color: pal.backstage_rail_hover,
        });
    }
    draw_icon(
        cmds,
        IconKind::BackArrow,
        back_r.x + 18.0,
        back_r.y + 17.0,
        20.0,
        Color::WHITE,
        Color::WHITE,
    );
    cmds.push(UiDrawCmd::Text {
        font_id: f_bold,
        font_size_px: 13.0,
        x: back_r.x + 36.0,
        baseline_y: back_r.y + 21.5,
        color: Color::WHITE,
        text: "Back".to_string(),
    });
    hits.push(HitTarget {
        rect: back_r,
        action: WidgetAction::CloseBackstage,
        tooltip: "Return to document (Esc)",
    });

    let mut ry = 66.0_f32;
    for entry in file_menu() {
        let r = UiRect::new(10.0, ry, rail_w - 20.0, 40.0);
        let FileMenuEntry { label, icon, .. } = entry;
        let active = matches!(entry.action, WidgetAction::OpenBackstage(section)
            if section == ctrl.backstage_section);
        if active || r.contains(hx, hy) {
            cmds.push(UiDrawCmd::FillRoundedRect {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
                radius: 4.0,
                color: if active {
                    pal.backstage_rail_active
                } else {
                    pal.backstage_rail_hover
                },
            });
        }
        draw_icon(
            cmds,
            icon,
            r.x + 22.0,
            r.y + 21.0,
            16.0,
            Color::WHITE,
            Color::WHITE,
        );
        cmds.push(UiDrawCmd::Text {
            font_id: if active { f_bold } else { f_reg },
            font_size_px: 13.5,
            x: r.x + 42.0,
            baseline_y: r.y + 26.0,
            color: Color::WHITE,
            text: label.to_string(),
        });
        hits.push(HitTarget {
            rect: r,
            action: entry.action,
            tooltip: "",
        });
        ry += 44.0;
    }

    // Content Panel
    let cx = rail_w + 42.0;
    match ctrl.backstage_section {
        BackstageSection::New => {
            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 24.0,
                x: cx,
                baseline_y: 66.0,
                color: pal.text,
                text: "New Document".to_string(),
            });
            cmds.push(UiDrawCmd::Text {
                font_id: f_reg,
                font_size_px: 13.0,
                x: cx,
                baseline_y: 92.0,
                color: pal.text_muted,
                text: "Start from a blank page or choose a professionally styled Microsoft Word–compatible template.".to_string(),
            });
            let templates = [
                (
                    StarterTemplate::Blank,
                    "Blank Document",
                    "Clean US Letter page",
                    Color::rgb(0x18, 0x5A, 0xBD),
                ),
                (
                    StarterTemplate::BusinessReport,
                    "Executive Report",
                    "Title, Headings & Metrics Table",
                    Color::rgb(0x10, 0x7C, 0x10),
                ),
                (
                    StarterTemplate::ModernResume,
                    "Modern Resume",
                    "Centered Header & Bullet List",
                    Color::rgb(0x5C, 0x2D, 0x91),
                ),
                (
                    StarterTemplate::AcademicPaper,
                    "Academic Paper",
                    "OMML Math & Structured Body",
                    Color::rgb(0xC5, 0x0F, 0x1F),
                ),
            ];
            for (idx, (kind, name, desc, accent)) in templates.iter().enumerate() {
                let card_r = UiRect::new(cx + (idx as f32) * 204.0, 122.0, 184.0, 236.0);
                if card_r.x + card_r.w > vw - 16.0 {
                    break;
                }
                cmds.push(UiDrawCmd::FillRoundedRect {
                    x: card_r.x + 2.0,
                    y: card_r.y + 3.0,
                    w: card_r.w,
                    h: card_r.h,
                    radius: 6.0,
                    color: pal.ribbon_card_shadow,
                });
                cmds.push(UiDrawCmd::FillRoundedRect {
                    x: card_r.x,
                    y: card_r.y,
                    w: card_r.w,
                    h: card_r.h,
                    radius: 6.0,
                    color: pal.ribbon_card_bg,
                });
                cmds.push(UiDrawCmd::StrokeRoundedRect {
                    x: card_r.x,
                    y: card_r.y,
                    w: card_r.w,
                    h: card_r.h,
                    radius: 6.0,
                    width: if card_r.contains(hx, hy) { 2.0 } else { 1.0 },
                    color: if card_r.contains(hx, hy) {
                        pal.accent
                    } else {
                        pal.border
                    },
                });
                // Mini page preview graphic
                cmds.push(UiDrawCmd::FillRect {
                    x: card_r.x + 18.0,
                    y: card_r.y + 18.0,
                    w: card_r.w - 36.0,
                    h: 136.0,
                    color: Color::WHITE,
                });
                cmds.push(UiDrawCmd::StrokeRect {
                    x: card_r.x + 18.0,
                    y: card_r.y + 18.0,
                    w: card_r.w - 36.0,
                    h: 136.0,
                    width: 1.0,
                    color: pal.divider,
                });
                if *kind != StarterTemplate::Blank {
                    cmds.push(UiDrawCmd::FillRect {
                        x: card_r.x + 28.0,
                        y: card_r.y + 30.0,
                        w: 96.0,
                        h: 10.0,
                        color: *accent,
                    });
                    for k in 0..5 {
                        cmds.push(UiDrawCmd::FillRect {
                            x: card_r.x + 28.0,
                            y: card_r.y + 52.0 + (k as f32) * 14.0,
                            w: if k % 2 == 0 { 120.0 } else { 92.0 },
                            h: 5.0,
                            color: Color::rgb(0xD6, 0xD4, 0xD2),
                        });
                    }
                }
                cmds.push(UiDrawCmd::Text {
                    font_id: f_bold,
                    font_size_px: 13.0,
                    x: card_r.x + 14.0,
                    baseline_y: card_r.y + 182.0,
                    color: pal.text,
                    text: (*name).to_string(),
                });
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 10.5,
                    x: card_r.x + 14.0,
                    baseline_y: card_r.y + 204.0,
                    color: pal.text_muted,
                    text: (*desc).to_string(),
                });
                hits.push(HitTarget {
                    rect: card_r,
                    action: WidgetAction::BackstageNewTemplate(*kind),
                    tooltip: name,
                });
            }
        }
        BackstageSection::Print => {}
        BackstageSection::Info => {
            cmds.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 24.0,
                x: cx,
                baseline_y: 66.0,
                color: pal.text,
                text: "Document Information".to_string(),
            });
            let file_label = ctrl.current_file.as_ref().map_or_else(
                || "Unsaved Document".to_string(),
                |p| p.display().to_string(),
            );
            let rows = [
                ("File Path", file_label),
                ("Pages", ctrl.layout.pages.len().to_string()),
                ("Words", ctrl.stats.words.to_string()),
                (
                    "Characters (with spaces)",
                    ctrl.stats.chars_with_spaces.to_string(),
                ),
                ("Paragraphs", ctrl.doc.paragraphs.len().to_string()),
                ("Tables", ctrl.doc.tables.len().to_string()),
                ("Comments", ctrl.doc.comments.len().to_string()),
                ("Footnotes", ctrl.doc.footnotes.len().to_string()),
            ];
            for (idx, (k, v)) in rows.iter().enumerate() {
                let y = 112.0 + (idx as f32) * 30.0;
                cmds.push(UiDrawCmd::Text {
                    font_id: f_bold,
                    font_size_px: 12.5,
                    x: cx,
                    baseline_y: y,
                    color: pal.text_muted,
                    text: (*k).to_string(),
                });
                cmds.push(UiDrawCmd::Text {
                    font_id: f_reg,
                    font_size_px: 12.5,
                    x: cx + 210.0,
                    baseline_y: y,
                    color: pal.text,
                    text: v.clone(),
                });
            }
        }
    }
}
