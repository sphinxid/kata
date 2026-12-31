use std::path::PathBuf;

use kata_layout::{FontDatabase, FontId};
use kata_model::{BorderStyle, CellVerticalAlign, MarkupDisplayMode, Watermark, WrapMode};
use kata_primitives::{Color, HalfPt, NodeId, RectTwip, Twip};
use kata_render::UiDrawCmd;

use crate::commands::{Prompt, WordCommand};
use crate::controller::{AppController, DragMode, RibbonCommand, RibbonTab, UiTheme, ViewMode};
use crate::file_panel::{SortBy, draw_file_browser};
use crate::form::FormAction;
use crate::forms::FormKind;
use crate::gallery::Gallery;
use crate::nav_pane::NavTab;
use crate::object_change::Change;
use crate::object_geometry::{ObjectRef, ResizeHandle, ScreenFrame};
use crate::overlays::{
    ModalDialogKind, draw_command_palette, draw_context_menu, draw_hover_tooltip, draw_keytips,
    draw_mini_toolbar, draw_modal_dialog, with_caret,
};
use crate::page_view::MarginSide;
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
    /// Whether any of a frame of left, top, width and height is in it.
    pub(crate) fn shows(&self, [x, y, w, h]: [f32; 4]) -> bool {
        x + w >= self.x && x <= self.x + self.w && y + h >= self.y && y <= self.y + self.h
    }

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
    TableGrid,
    /// Further commands of a tab.
    More(RibbonTab),
    /// A menu that shows what its entries do.
    Gallery(Gallery),
    /// The list or the calendar of a content control.
    Control,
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
    ObjectWidth,
    ObjectHeight,
    ObjectRotation,
    Word(Prompt),
}

#[derive(Clone, Debug, PartialEq)]
pub enum WidgetAction {
    Control(crate::control_edit::ControlAction),
    OpenBackstage(BackstageSection),
    CloseBackstage,
    /// Starts a document from a file of the user.
    UseTemplate(std::path::PathBuf),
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
    Pane(Box<crate::side_panes::PaneAction>),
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
    TableSelectColumn {
        table_id: NodeId,
        col: usize,
    },
    TableSelectRow {
        table_id: NodeId,
        row: usize,
    },
    TableInsertRowBelow,
    TableInsertRowAbove,
    TableDeleteRow,
    TableDeleteCol,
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
    SideScrollClick,
    /// Shows what is further left or right on a ribbon without enough room.
    TurnRibbon(i32),
    SplitBar,
    RulerMargin(MarginSide),
    NavTab(NavTab),
    /// Counted from 0
    GoToPage(usize),
    GoToMatch(usize),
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
    MailInsertField(String),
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
    OpenForm(FormKind),
    /// Something in an open dialog.
    Form(Box<FormAction>),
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
    BookmarkAdd,
    BookmarkGoTo(u32),
    BookmarkDelete(u32),
    InsertSymbol(String),
    /// Closes Kata, after asking about unsaved changes.
    CloseWindow,
    SaveChangesConfirmSave,
    SaveChangesDiscard,
    SaveChangesCancel,
    // Group 3: Split Table Design/Layout, Picture Format, Header/Footer, Equation
    TableToggleHeaderRow,
    TableToggleBandedRows,
    TableSetCellVAlign(CellVerticalAlign),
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
    Change(Box<Change>),
    /// An entry of the selection pane.
    PaneSelect(u32),
    /// Its eye, which hides or shows the object.
    PaneToggle(u32),
    /// Like resizing, but the picture keeps its scale and loses its edges.
    ObjectCrop {
        object: ObjectRef,
        handle: ResizeHandle,
        octant: u8,
    },
    /// A yellow handle, which changes the form of a shape.
    ShapeHandle {
        id: u32,
        handle: usize,
    },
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
    /// Where the last button of the ribbon ends if the ribbon is not turned.
    pub ribbon_end: f32,
}

/// The text, or its start and `…` if there is not enough room.
pub(crate) fn fit_text_px(
    fonts: &FontDatabase,
    font_id: FontId,
    size_px: f32,
    text: &str,
    room: f32,
) -> String {
    let width = |t: &str| text_width_px(fonts, font_id, size_px, t);
    if width(text) <= room {
        return text.to_string();
    }
    let room = room - width("\u{2026}");
    if room <= 0.0 {
        return String::new();
    }
    let mut used = 0.0;
    let mut short = String::new();
    for c in text.chars() {
        used += width(c.encode_utf8(&mut [0; 4]));
        if used > room {
            break;
        }
        short.push(c);
    }
    short.push('\u{2026}');
    short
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

/// Comments with their replies below them, and whether each is a reply. If they do not all fit,
/// the list starts with the comment at the cursor, or where the wheel turned it to.
pub(crate) fn comment_order(ctrl: &AppController, fit: usize) -> Vec<(u32, bool)> {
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
    let here = ctrl.comment_here().map(root);
    let here = order.iter().position(|o| Some(o.2) == here);
    let start = ctrl.comments_scroll.or(here).unwrap_or(0);
    let start = if ctrl.comments_scroll.is_some() {
        start.min(order.len().saturating_sub(fit.max(1)))
    } else {
        start
    };
    if order.len() > fit {
        order.drain(..start);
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

    let around = ctrl.chrome();
    let (ribbon_h, ruler_h, status_h) = (around.top, around.ruler, around.status);
    let (nav_w, comments_w) = (around.nav, around.right);
    let area = ctrl.page_area();
    let canvas_top = area.y;
    let canvas_bottom = vh - status_h;
    let canvas_rect = ctrl.active_part().canvas;

    let dpi = ctrl.effective_dpi();
    let page_left_px = ctrl.page_rects().first().map_or(area.x, |p| p.1[0]);
    let total_content_h = ctrl.spots().size.1;

    // =========================================================================
    // 1. DOCUMENT CANVAS BACKDROP, PAGE SHADOWS, SELECTION, SQUIGGLES & CARET
    // =========================================================================
    let selected_object = ctrl.selected_object();
    let mut selected_frames: Vec<ScreenFrame> = Vec::new();
    let also_selected = if ctrl.also_selected.is_empty() {
        Vec::new()
    } else {
        ctrl.selected_floats()
    };
    // A selected picture shows handles instead of a text highlight
    let sel_rects = if matches!(selected_object, Some(ObjectRef::Inline { .. })) {
        Vec::new()
    } else {
        let marked = ctrl.marked_ranges();
        if let Some(cells) = ctrl.cell_rects() {
            cells
        } else if marked.is_empty() {
            ctrl.layout.selection_rects(&ctrl.doc, ctrl.doc.selection)
        } else {
            let rects = |r: &crate::marked::TextRange| ctrl.layout.range_rects(r.0, r.1, r.2);
            marked.iter().flat_map(rects).collect()
        }
    };
    let caret = ctrl.caret_place(ctrl.caret_shown());
    let shown_controls = ctrl.shown_controls();

    for part in ctrl.page_parts() {
        let clip = UiDrawCmd::PushClip {
            x: part.canvas.x,
            y: part.canvas.y,
            w: part.canvas.w,
            h: part.canvas.h,
        };
        behind.push(clip.clone());
        if let Some(color) = ctrl.ground() {
            behind.push(UiDrawCmd::FillRect {
                x: part.canvas.x,
                y: part.canvas.y,
                w: part.canvas.w,
                h: part.canvas.h,
                color,
            });
        }
        page_overlays.push(clip);
        let hits_before = hits.len();
        for (page, rect) in ctrl.layout.pages.iter().zip(ctrl.rects_in(&part)) {
            if !part.canvas.shows(rect) {
                continue;
            }
            let [px, page_y, pw, ph] = rect;
            // Soft layered Word page drop shadow + crisp border
            if !ctrl.is_seamless() && !ctrl.turns_pages() {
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
            }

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

            // Text that has comments, in the color of who wrote them
            if ctrl.doc.change_view.show_comments
                && ctrl.doc.markup_mode == MarkupDisplayMode::AllMarkup
            {
                let roots = ctrl.doc.comments.values().filter(|c| c.parent_id.is_none());
                for comment in roots {
                    let color = ctrl.doc.change_view.color_of(&comment.author);
                    let alpha = if comment.resolved { 18 } else { 46 };
                    let color = Color::rgba(color.r, color.g, color.b, alpha);
                    for (p_idx, rect) in ctrl.span_rects(
                        (comment.start_para, comment.start_offset),
                        (comment.end_para, comment.end_offset),
                    ) {
                        if p_idx == page.page_index {
                            page_overlays.push(UiDrawCmd::FillRect {
                                x: px + rect.x.to_px_f32(dpi),
                                y: page_y + rect.y.to_px_f32(dpi),
                                w: rect.width.to_px_f32(dpi).max(3.0),
                                h: rect.height.to_px_f32(dpi),
                                color,
                            });
                        }
                    }
                }
            }

            // Parts of a protected document that may be changed
            if ctrl.doc.protection().is_some() {
                for part in ctrl.doc.open_parts() {
                    for (p_idx, rect) in ctrl.span_rects(
                        (part.start_para, part.start_offset),
                        (part.end_para, part.end_offset),
                    ) {
                        if p_idx == page.page_index {
                            page_overlays.push(UiDrawCmd::FillRect {
                                x: px + rect.x.to_px_f32(dpi),
                                y: page_y + rect.y.to_px_f32(dpi),
                                w: rect.width.to_px_f32(dpi).max(4.0),
                                h: rect.height.to_px_f32(dpi),
                                color: Color::rgba(0xFF, 0xF1, 0x76, 90),
                            });
                        }
                    }
                }
            }

            // The sentence that is read aloud
            if let Some(s) = ctrl.aloud.as_ref().and_then(|a| a.sentence()) {
                for (p_idx, rect) in ctrl.layout.range_rects(s.para, s.start, s.end) {
                    if p_idx == page.page_index {
                        page_overlays.push(UiDrawCmd::FillRect {
                            x: px + rect.x.to_px_f32(dpi),
                            y: page_y + rect.y.to_px_f32(dpi),
                            w: rect.width.to_px_f32(dpi).max(4.0),
                            h: rect.height.to_px_f32(dpi),
                            color: Color::rgba(0x4C, 0x9A, 0xFF, 80),
                        });
                    }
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
            if ctrl.spellcheck_enabled && !ctrl.is_reading() {
                for issue in &ctrl.spell_issues {
                    let (from, to) = (issue.start, issue.end);
                    for (p_idx, ends) in ctrl.layout.underlines(issue.paragraph, from, to) {
                        if p_idx != page.page_index {
                            continue;
                        }
                        let [a, b] = ends.map(|p| {
                            let (x, y) = (p.x.to_px_f32(dpi), p.y.to_px_f32(dpi));
                            (px + x, page_y + y)
                        });
                        let length = (b.0 - a.0).hypot(b.1 - a.1);
                        // Along the text, and away from it
                        let (ux, uy) = ((b.0 - a.0) / length, (b.1 - a.1) / length);
                        let at = |along: f32, off: f32| {
                            (a.0 + ux * along - uy * off, a.1 + uy * along + ux * off)
                        };
                        let steps = (length / 3.0) as usize;
                        for n in 0..steps {
                            let (off, next) = if n % 2 == 0 { (-2.0, 0.0) } else { (0.0, -2.0) };
                            let (x0, y0) = at(n as f32 * 3.0, off);
                            let (x1, y1) = at((n + 1) as f32 * 3.0, next);
                            page_overlays.push(UiDrawCmd::StrokeLine {
                                x0,
                                y0,
                                x1,
                                y1,
                                width: 1.1,
                                color: pal.spell_red,
                            });
                        }
                    }
                }
            }

            // Formatting marks (`¶`) when toggled on
            if ctrl.show_formatting_marks {
                let vertical = page.vertical_text();
                for pl in page.own_lines() {
                    if pl.line.is_last_line {
                        let x = pl.x + pl.line.x_start + pl.line.content_width;
                        let end = RectTwip::new(x, pl.y + pl.line.baseline, Twip::ZERO, Twip::ZERO);
                        let end = vertical.map_or(end, |t| t.to_page(end));
                        // Below or above the end of vertical text
                        let below = if vertical.is_some() { 12.0 } else { 0.0 };
                        let mx = px + end.x.to_px_f32(dpi) + 3.0;
                        let my = page_y + end.y.to_px_f32(dpi) + below;
                        page_overlays.push(UiDrawCmd::Text {
                            font_id: f_reg,
                            font_size_px: 11.0 * ctrl.page_scale(),
                            x: mx,
                            baseline_y: my,
                            color: pal.accent,
                            text: "¶".to_string(),
                        });
                    }
                }
            }

            if let DragMode::Draw(drag) = ctrl.drag_mode
                && drag.page == page.page_index
            {
                let (rect, flip_h, flip_v) = drag.frame(ctrl.held_modifiers.shift);
                page_overlays.push(UiDrawCmd::Drawing {
                    x: px,
                    y: page_y,
                    dpi,
                    commands: crate::gallery::drawn_preview(ctrl, drag.what, rect, flip_h, flip_v),
                });
            }

            let mut by_hand = ctrl.ink_overlay(page.page_index);
            by_hand.extend(ctrl.outline_overlay(page.page_index, (px, page_y)));
            if !by_hand.is_empty() {
                page_overlays.push(UiDrawCmd::Drawing {
                    x: px,
                    y: page_y,
                    dpi,
                    commands: by_hand,
                });
            }

            // Blinking Caret & IME Preedit
            if ctrl.caret_visible
                && !ctrl.is_reading()
                && (selected_object.is_none() || ctrl.text_object().is_some())
                && !ctrl.backstage_open
                && !ctrl.find_open
                && ctrl.inline_modal.is_none()
                && ctrl.equation().is_none()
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
                    color: ctrl.caret_color(),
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

            if ctrl.view_mode == ViewMode::Outline {
                draw_outline_signs(
                    ctrl,
                    page,
                    (px, page_y),
                    &pal,
                    &mut page_overlays,
                    &mut hits,
                );
            }
            ctrl.draw_equation_aids(&mut page_overlays, page, (px, page_y), pal);
            ctrl.draw_table_aids(&mut page_overlays, page, (px, page_y), pal.accent);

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

                // Above a column and beside a row the pointer selects them.
                let mirrored = ctrl
                    .doc
                    .tables
                    .get(&tslice.table_id)
                    .is_some_and(|t| t.right_to_left);
                let mut left = tx;
                for (ci, wide) in tslice.col_widths.iter().enumerate() {
                    let wide = wide.to_px_f32(dpi);
                    let r = UiRect::new(left, ty - 9.0, wide, 7.0);
                    if r.contains(hx, hy) {
                        page_overlays.push(UiDrawCmd::FillRect {
                            x: r.x,
                            y: r.y,
                            w: r.w,
                            h: r.h,
                            color: pal.accent_soft,
                        });
                    }
                    hits.push(HitTarget {
                        rect: r,
                        action: WidgetAction::TableSelectColumn {
                            table_id: tslice.table_id,
                            col: if mirrored {
                                tslice.col_widths.len() - 1 - ci
                            } else {
                                ci
                            },
                        },
                        tooltip: "Click to select the column",
                    });
                    left += wide;
                }
                let mut top = ty;
                for (row, high) in tslice.row_indices.iter().zip(&tslice.row_heights) {
                    let high = high.to_px_f32(dpi);
                    let r = UiRect::new(tx - 15.0, top, 10.0, high);
                    if r.contains(hx, hy) {
                        page_overlays.push(UiDrawCmd::FillRect {
                            x: r.x,
                            y: r.y,
                            w: r.w,
                            h: r.h,
                            color: pal.accent_soft,
                        });
                    }
                    hits.push(HitTarget {
                        rect: r,
                        action: WidgetAction::TableSelectRow {
                            table_id: tslice.table_id,
                            row: *row,
                        },
                        tooltip: "Click to select the row",
                    });
                    top += high;
                }

                // Vertical column divider resize hit targets (internal + right edge)
                let mut col_x = tx;
                for (ci, cw_tw) in tslice.col_widths.iter().enumerate() {
                    if mirrored {
                        break;
                    }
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
                if !matches!(object, ObjectRef::Group(_)) {
                    hits.push(HitTarget {
                        rect: UiRect::new(bx - 4.0, by - 4.0, bw + 8.0, bh + 8.0),
                        action: WidgetAction::ObjectSelect(frame),
                        tooltip: if ctrl.background.is_some() {
                            "Drag to draw a line; click next to the picture to finish"
                        } else {
                            "Click to select, drag to move"
                        },
                    });
                }
                if selected_object == Some(object) {
                    selected_frames.push(frame);
                } else if let ObjectRef::Float(id) = object
                    && also_selected.contains(&id)
                {
                    draw_frame(&mut page_overlays, &frame, pal.accent);
                }
            }
            if !shown_controls.is_empty() {
                let mut paint = Paint {
                    cmds: &mut page_overlays,
                    hits: &mut hits,
                    fonts,
                    pal,
                    regular: f_reg,
                    bold: f_bold,
                    pointer: (hx, hy),
                    caret: false,
                };
                ctrl.draw_controls(&mut paint, &shown_controls, page, (px, page_y));
            }
            crate::reading::draw_reading_marks(
                &mut page_overlays,
                ctrl,
                page.page_index,
                page,
                rect,
                part.canvas,
            );
            crate::view_draw::draw_page_extras(&mut page_overlays, ctrl, page, rect);
        }
        // Clicks go to the other part first.
        if !part.active {
            hits.truncate(hits_before);
            selected_frames.clear();
            behind.push(UiDrawCmd::PopClip);
            page_overlays.push(UiDrawCmd::PopClip);
        }
    }

    // Handles come last so they win over neighbouring pictures
    for frame in &selected_frames {
        if ctrl.background.is_some() {
            page_overlays.extend(ctrl.draw_background_tool(frame));
            continue;
        }
        if ctrl.cropping {
            draw_crop_handles(&mut page_overlays, &mut hits, frame, pal);
            continue;
        }
        let turns = ctrl
            .selected_graphic()
            .is_none_or(kata_model::Graphic::turns);
        draw_object_handles(
            &mut page_overlays,
            &mut hits,
            frame,
            canvas_top,
            pal.accent,
            turns,
        );
        if let Some(r) = ctrl.chosen_entry_frame(frame) {
            page_overlays.push(UiDrawCmd::StrokeRect {
                x: r.x - 2.0,
                y: r.y - 2.0,
                w: r.w + 4.0,
                h: r.h + 4.0,
                width: 2.0,
                color: pal.accent,
            });
        }
        if let ObjectRef::Float(id) = frame.object {
            draw_shape_handles(&mut page_overlays, &mut hits, ctrl, id, frame);
        }
    }
    if let Some(radius) = ctrl.eraser_px()
        && canvas_rect.contains(hx, hy)
        && !ctrl.backstage_open
    {
        page_overlays.push(UiDrawCmd::StrokeRoundedRect {
            x: hx - radius,
            y: hy - radius,
            w: radius * 2.0,
            h: radius * 2.0,
            radius,
            width: 1.2,
            color: pal.text_muted,
        });
    }
    behind.push(UiDrawCmd::PopClip);
    page_overlays.push(UiDrawCmd::PopClip);

    // =========================================================================
    // 2. TITLE BAR & QUICK ACCESS TOOLBAR (QAT)
    // =========================================================================
    let before_title = (front.len(), hits.len());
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

    // Narrow windows leave out what has another place as well.
    let tight = vw < 900.0;
    let tiny = vw < 640.0;
    let before_auto = (front.len(), hits.len());
    let r = UiRect::new(qx + 4.0, 4.0, 98.0, 26.0);
    let on = ctrl.settings.auto_save;
    if r.contains(hx, hy) || on {
        front.push(UiDrawCmd::FillRoundedRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius: 4.0,
            color: Color::rgba(255, 255, 255, if on { 26 } else { 36 }),
        });
    }
    front.push(UiDrawCmd::Text {
        font_id: f_reg,
        font_size_px: 11.5,
        x: r.x + 9.0,
        baseline_y: r.y + 17.0,
        color: pal.title_bar_fg,
        text: if on { "AutoSave: On" } else { "AutoSave: Off" }.to_string(),
    });
    hits.push(HitTarget {
        rect: r,
        action: WidgetAction::Word(WordCommand::AutoSave),
        tooltip: "Save changes by itself, a few seconds after you make them",
    });

    if tiny {
        front.truncate(before_auto.0);
        hits.truncate(before_auto.1);
    }

    // Centered Document Title + Dirty status pill
    let title_from = if tiny { qx + 10.0 } else { qx + 116.0 };
    let title_to = if tiny {
        vw - 156.0
    } else if tight {
        vw - 292.0
    } else {
        vw - 414.0
    };
    let room = (title_to - title_from).max(0.0);
    let doc_title = fit_text_px(fonts, f_bold, 12.5, &ctrl.numbered_title(), room);
    let tw = text_width_px(fonts, f_bold, 12.5, &doc_title);
    front.push(UiDrawCmd::Text {
        font_id: f_bold,
        font_size_px: 12.5,
        x: ((vw - tw) * 0.5).clamp(title_from, (title_to - tw).max(title_from)),
        baseline_y: 21.5,
        color: pal.title_bar_fg,
        text: doc_title,
    });

    // Right side of Title Bar: Tell Me Command Palette + Find + Fonts + Keys + Theme Switcher
    let tell_r = if tiny {
        UiRect::new(vw - 146.0, 4.0, 26.0, 26.0)
    } else if tight {
        UiRect::new(vw - 278.0, 4.0, 26.0, 26.0)
    } else {
        UiRect::new(vw - 404.0, 4.0, 152.0, 26.0)
    };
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
        text: if tight { "" } else { "Tell me... (Alt+Q)" }.to_string(),
    });
    hits.push(HitTarget {
        rect: tell_r,
        action: WidgetAction::OpenCommandPalette,
        tooltip: "Tell Me Command Palette (Alt+Q)",
    });

    let search_r = if tiny {
        UiRect::new(vw - 114.0, 4.0, 62.0, 26.0)
    } else {
        UiRect::new(vw - 246.0, 4.0, 62.0, 26.0)
    };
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

    let before_rest = (front.len(), hits.len());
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
    if tiny {
        front.truncate(before_rest.0);
        hits.truncate(before_rest.1);
    }

    // =========================================================================
    // 3. RIBBON TAB STRIP & ELEVATED FLUENT COMMAND CARD
    // =========================================================================
    if ctrl.full_screen {
        front.truncate(before_title.0);
        hits.truncate(before_title.1);
    }
    let mut ribbon_end = 0.0_f32;
    if ctrl.shows_ribbon() {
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

        let mut tabs = ribbon_tabs(ctrl);

        let mut keytip_positions: Vec<(f32, &'static str)> = vec![(file_r.x + file_r.w * 0.5, "F")];
        let mut tx = 70.0_f32;
        let has_more = crate::commands::menu(ctrl.shown_tab()).next().is_some();
        let strip_end = vw - if has_more { 96.0 } else { 10.0 };
        let wide = |label: &str| (text_width_px(fonts, f_bold, 12.0, label) + 22.0).max(52.0);
        // Tabs without room are in a menu, except for the one that shows.
        let all: f32 = tabs.iter().map(|t| wide(&t.1) + 2.0).sum();
        if tx + all > strip_end {
            let menu = 30.0;
            let shown = ctrl.shown_tab();
            let own = tabs.iter().find(|t| t.0 == shown);
            let own = own.map_or(0.0, |t| wide(&t.1) + 2.0);
            let mut left = strip_end - tx - menu - own;
            tabs.retain(|t| {
                if t.0 == shown {
                    return true;
                }
                left -= wide(&t.1) + 2.0;
                left >= 0.0
            });
            let menu = ActivePopover::Gallery(Gallery::MoreTabs);
            let r = UiRect::new(strip_end - 28.0, TITLE_BAR_H + 3.0, 26.0, TAB_BAR_H - 6.0);
            if r.contains(hx, hy) || ctrl.active_popover == Some(menu) {
                front.push(UiDrawCmd::FillRoundedRect {
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                    radius: 4.0,
                    color: pal.active_bg,
                });
            }
            front.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 13.0,
                x: r.x + 8.0,
                baseline_y: r.y + 16.5,
                color: pal.text,
                text: "\u{bb}".to_string(),
            });
            hits.push(HitTarget {
                rect: r,
                action: WidgetAction::TogglePopover(menu),
                tooltip: "More tabs",
            });
        }
        for (tab, label, keytip, is_ctx) in tabs {
            let tw_btn = wide(&label);
            let tr = UiRect::new(tx, TITLE_BAR_H + 2.0, tw_btn, TAB_BAR_H - 3.0);
            if !keytip.is_empty() {
                keytip_positions.push((tr.x + tr.w * 0.5, keytip));
            }
            let is_active = ctrl.shown_tab() == tab;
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
                text: label.clone(),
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
                tooltip: "",
            });
            tx += tw_btn + 2.0;
        }

        // Further commands of the tab, at the right end of the tab strip
        if crate::commands::menu(ctrl.shown_tab()).next().is_some() {
            let menu = ActivePopover::More(ctrl.shown_tab());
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

        let hits_before = hits.len();
        let turned = ctrl.ribbon_turned();
        let mut paint = Paint {
            cmds: &mut front,
            hits: &mut hits,
            fonts,
            pal,
            regular: f_reg,
            bold: f_bold,
            pointer: (hx, hy),
            caret: false,
        };
        let whole = UiRect::new(card.x - turned, card.y, card.w, card.h);
        crate::ribbon::draw(&mut paint, ctrl, whole, f_italic);
        // A ribbon without enough room is turned with arrows or the wheel.
        let right = card.x + card.w - 2.0;
        let content = hits[hits_before..].iter().map(|h| h.rect.x + h.rect.w);
        ribbon_end = content.fold(0.0, f32::max) + turned;
        let mut n = 0;
        hits.retain_mut(|h| {
            n += 1;
            if n <= hits_before {
                return true;
            }
            let to = (h.rect.x + h.rect.w).min(right);
            h.rect.x = h.rect.x.max(card.x);
            h.rect.w = to - h.rect.x;
            h.rect.w > 3.0
        });
        for (shows, x, label, by) in [
            (turned > 0.0, card.x, "\u{2039}", -1),
            (
                ribbon_end - turned > right + 1.0,
                right - 18.0,
                "\u{203a}",
                1,
            ),
        ] {
            if !shows {
                continue;
            }
            let r = UiRect::new(x, card.y + 1.0, 20.0, card.h - 2.0);
            front.push(UiDrawCmd::FillRect {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
                color: if r.contains(hx, hy) {
                    pal.active_bg
                } else {
                    pal.chrome_bg
                },
            });
            front.push(UiDrawCmd::Text {
                font_id: f_bold,
                font_size_px: 18.0,
                x: r.x + 6.0,
                baseline_y: r.y + r.h * 0.5 + 5.0,
                color: pal.text,
                text: label.to_string(),
            });
            hits.push(HitTarget {
                rect: r,
                action: WidgetAction::TurnRibbon(by),
                tooltip: "More of this tab",
            });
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

        let index = ctrl.ruler_page();
        let page_left_px = ctrl.page_rects().get(index).map_or(area.x, |p| p.1[0]);
        if let Some(first_page) = ctrl.layout.pages.get(index) {
            front.push(UiDrawCmd::PushClip {
                x: area.x,
                y: ry,
                w: area.w,
                h: ruler_h,
            });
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
                x: page_left_px + ml - 8.0,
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

            for (side, x, tooltip) in [
                // Beside the marks for the indents
                (
                    MarginSide::Left,
                    page_left_px + ml - 10.0,
                    "Drag to change the left margin",
                ),
                (MarginSide::Right, mr_x, "Drag to change the right margin"),
            ] {
                hits.push(HitTarget {
                    rect: UiRect::new(x - 3.0, ry + 4.0, 6.0, ruler_h - 8.0),
                    action: WidgetAction::RulerMargin(side),
                    tooltip,
                });
            }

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
            front.push(UiDrawCmd::PopClip);
        }
    }
    {
        let mut paint = Paint {
            cmds: &mut front,
            hits: &mut hits,
            fonts,
            pal,
            regular: f_reg,
            bold: f_bold,
            pointer: (hx, hy),
            caret: false,
        };
        crate::view_draw::draw_side_ruler(&mut paint, ctrl);
        crate::view_draw::draw_scroll_bars(&mut paint, ctrl);
        crate::view_draw::draw_dragged_margin(&mut paint, ctrl);
        crate::reading::draw_read_bar(&mut paint, ctrl);
        crate::read_aloud::draw_aloud_bar(&mut paint, ctrl);
        if nav_w > 0.0 {
            crate::nav_pane::draw_nav_pane(&mut paint, &mut behind, ctrl);
        }
    }

    if ctrl.notice_bar().is_some() {
        let mut paint = Paint {
            cmds: &mut front,
            hits: &mut hits,
            fonts,
            pal,
            regular: f_reg,
            bold: f_bold,
            pointer: (hx, hy),
            caret: false,
        };
        crate::review_panes::draw_notice_bar(&mut paint, ctrl, canvas_rect);
    }

    // =========================================================================
    // 6. RIGHT COMMENTS PANE
    // =========================================================================
    if comments_w > 0.0 && ctrl.side_pane.is_some() {
        let mut paint = Paint {
            cmds: &mut front,
            hits: &mut hits,
            fonts,
            pal,
            regular: f_reg,
            bold: f_bold,
            pointer: (hx, hy),
            caret: false,
        };
        let pane = UiRect::new(
            vw - comments_w,
            ribbon_h,
            comments_w,
            canvas_bottom - ribbon_h,
        );
        crate::side_panes::draw_side_pane(&mut paint, ctrl, pane);
    } else if comments_w > 0.0 {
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
            for (cid, is_reply) in comment_order(ctrl, ctrl.comments_that_fit()) {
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
    // 8. RICH INTERACTIVE STATUS BAR
    // =========================================================================
    let sy = canvas_bottom;
    let before_status = (front.len(), hits.len());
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

    let active_page = match &ctrl.print_layout {
        Some(pages) => pages.caret_rect(ctrl.doc.selection.head),
        None => caret,
    };
    let active_page = active_page.map_or(1, |(page, _)| page + 1);
    let page_lbl = format!(
        "Page {active_page} of {}",
        ctrl.print_pages().pages.len().max(1)
    );
    // Views and zoom at the right need the room in a narrow window.
    let status_end = vw - 402.0;
    front.push(UiDrawCmd::Text {
        font_id: f_reg,
        font_size_px: 11.0,
        x: 14.0,
        baseline_y: sy + 18.0,
        color: pal.status_fg,
        text: fit_text_px(fonts, f_reg, 11.0, &page_lbl, status_end - 14.0),
    });

    let before_words = (front.len(), hits.len());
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

    if status_end < 180.0 {
        front.truncate(before_words.0);
        hits.truncate(before_words.1);
    }
    let before_track = (front.len(), hits.len());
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
    if status_end < 312.0 {
        front.truncate(before_track.0);
        hits.truncate(before_track.1);
    }
    let before_spell = (front.len(), hits.len());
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

    if status_end < 416.0 {
        front.truncate(before_spell.0);
        hits.truncate(before_spell.1);
    }

    // Status message / toast
    if let Some(msg) = &ctrl.status_message {
        // Without room of its own it takes that of the words and changes.
        let mut x = 428.0;
        if status_end - x < 120.0 {
            x = 102.0;
            front.truncate(before_track.0);
            hits.truncate(before_track.1);
            front.push(UiDrawCmd::FillRect {
                x: x - 6.0,
                y: sy + 1.0,
                w: (status_end - x).max(0.0),
                h: STATUS_BAR_H - 1.0,
                color: pal.status_bg,
            });
        }
        let room = (status_end - x - 6.0).max(0.0);
        front.push(UiDrawCmd::Text {
            font_id: f_bold,
            font_size_px: 11.0,
            x,
            baseline_y: sy + 18.0,
            color: pal.accent,
            text: fit_text_px(fonts, f_bold, 11.0, msg, room),
        });
    }

    // Right side of Status Bar: View Modes + Zoom Slider
    let view_modes = [
        (ViewMode::Read, "Read"),
        (ViewMode::PrintLayout, "Print"),
        (ViewMode::WebLayout, "Web"),
        (ViewMode::FocusMode, "Focus"),
    ];
    let mut vx = vw - 398.0;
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

    if ctrl.full_screen {
        front.truncate(before_status.0);
        hits.truncate(before_status.1);
    }

    // =========================================================================
    // 9. CONTEXTUAL MINI-TOOLBAR ON SELECTION
    // =========================================================================
    if ctrl.show_mini_toolbar
        && !ctrl.doc.selection.is_collapsed()
        && !ctrl.backstage_open
        && ctrl.context_menu.is_none()
        && ctrl.modal_dialog.is_none()
        && ctrl.form.is_none()
        && !ctrl.command_palette_open
    {
        let mut paint = Paint {
            cmds: &mut front,
            hits: &mut hits,
            fonts,
            pal,
            regular: f_reg,
            bold: f_bold,
            pointer: (hx, hy),
            caret: false,
        };
        draw_mini_toolbar(&mut paint, ctrl, f_italic, vw, canvas_top);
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
            area.x + area.w - 410.0,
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
            &mut front, &mut hits, ctrl, menu, pal, f_reg, f_bold, vw, vh, hx, hy,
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
            &mut front, &mut hits, ctrl, fonts, pal, f_reg, f_bold, vw, vh, hx, hy,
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

    if let Some(form) = &ctrl.form {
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
        form.draw(&mut paint, ctrl, UiRect::new(0.0, 0.0, vw, vh));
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
        // Hints of what lies below would hide where the pen goes.
        let draws = ctrl.ink.tool.is_some() || ctrl.drawing.is_some();
        if !(draws && canvas_rect.contains(hx, hy)) {
            // The button of an open menu needs no hint, which would cover the menu.
            let menu = ctrl.active_popover.map(WidgetAction::TogglePopover);
            let pointed = hits.iter().rev().find(|h| h.rect.contains(hx, hy));
            let open = menu.is_some() && pointed.map(|h| &h.action) == menu.as_ref();
            let hits = if open { &[][..] } else { &hits[..] };
            draw_hover_tooltip(&mut front, hits, fonts, pal, f_reg, vw, vh, hx, hy);
        }
    }

    UiFrame {
        behind,
        page_overlays,
        front,
        hits,
        canvas_rect,
        page_left_px,
        page_width_px: ctrl.page_rects().first().map_or(816.0, |p| p.1[2]),
        total_content_h,
        ribbon_end,
    }
}

/// A tab, its name and key, and whether it comes and goes by itself.
type TabOnStrip = (RibbonTab, String, &'static str, bool);

/// The tabs there are right now, in their order.
pub(crate) fn ribbon_tabs(ctrl: &AppController) -> Vec<TabOnStrip> {
    let context = ctrl.ribbon_state().contextual_tabs;
    let kept = crate::forms::all_tabs(&ctrl.settings.ribbon);
    let mut tabs: Vec<TabOnStrip> = Vec::new();
    for (n, tab) in kept.iter().enumerate().filter(|(_, t)| !t.hidden) {
        let (kind, letter) = if tab.own {
            (RibbonTab::Own(n as u8), "")
        } else {
            usual_tab(&tab.name)
        };
        tabs.push((kind, tab.name.clone(), letter, false));
    }
    if context.contains(&RibbonTab::TableDesign) {
        tabs.push((
            RibbonTab::TableDesign,
            "Table Design".to_string(),
            "JT",
            true,
        ));
        tabs.push((
            RibbonTab::TableLayout,
            "Table Layout".to_string(),
            "JL",
            true,
        ));
    }
    if context.contains(&RibbonTab::ChartDesign) {
        tabs.push((
            RibbonTab::ChartDesign,
            "Chart Design".to_string(),
            "JC",
            true,
        ));
    }
    if context.contains(&RibbonTab::SmartArtDesign) {
        tabs.push((
            RibbonTab::SmartArtDesign,
            "SmartArt Design".to_string(),
            "JS",
            true,
        ));
    }
    if context.contains(&RibbonTab::PictureFormat) {
        let name = if ctrl.selected_graphic().is_some() {
            "Format"
        } else {
            "Picture Format"
        };
        tabs.push((RibbonTab::PictureFormat, name.to_string(), "JP", true));
    }
    if ctrl.background.is_some() {
        let name = "Background Removal".to_string();
        tabs.push((RibbonTab::BackgroundRemoval, name, "JB", true));
    }
    if context.contains(&RibbonTab::ShapeFormat) {
        tabs.push((
            RibbonTab::ShapeFormat,
            "Shape Format".to_string(),
            "JD",
            true,
        ));
    }
    if context.contains(&RibbonTab::HeaderFooter) {
        tabs.push((
            RibbonTab::HeaderFooter,
            "Header & Footer".to_string(),
            "JH",
            true,
        ));
    }
    if context.contains(&RibbonTab::Equation) {
        tabs.push((RibbonTab::Equation, "Equation".to_string(), "JE", true));
    }
    if context.contains(&RibbonTab::Outlining) {
        tabs.push((RibbonTab::Outlining, "Outlining".to_string(), "U", true));
    }
    tabs
}

/// A tab of the program and its key.
pub(crate) fn usual_tab(name: &str) -> (RibbonTab, &'static str) {
    match name {
        "Insert" => (RibbonTab::Insert, "N"),
        "Draw" => (RibbonTab::Draw, "D"),
        "Design" => (RibbonTab::Design, "G"),
        "Layout" => (RibbonTab::Layout, "P"),
        "References" => (RibbonTab::References, "S"),
        "Mailings" => (RibbonTab::Mailings, "M"),
        "Review" => (RibbonTab::Review, "R"),
        "View" => (RibbonTab::View, "W"),
        "Developer" => (RibbonTab::Developer, "L"),
        _ => (RibbonTab::Home, "H"),
    }
}

/// The signs in front of headings and text in the outline.
fn draw_outline_signs(
    ctrl: &AppController,
    page: &kata_layout::LayoutPage,
    (px, py): (f32, f32),
    pal: &WordPalette,
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<HitTarget>,
) {
    use crate::outline::{OutlineCommand, Sign};

    let dpi = ctrl.effective_dpi();
    let (hx, hy) = ctrl.hover_pos;
    let signs = ctrl.outline_signs();
    let signs: std::collections::BTreeMap<_, _> = signs
        .into_iter()
        .map(|(id, sign, folded, left)| (id, (sign, folded, left)))
        .collect();
    let bottom = ctrl.viewport_height as f32;
    let first = page.lines.iter().filter(|l| l.line.line_index == 0);
    for placed in first {
        let Some((sign, folded, left)) = signs.get(&placed.line.para_id) else {
            continue;
        };
        let y = py + placed.y.to_px_f32(dpi);
        let h = placed.line.height.to_px_f32(dpi);
        if y + h < 0.0 || y > bottom {
            continue;
        }
        let x = px + left.to_px_f32(dpi) - 24.0;
        let r = UiRect::new(x, y + (h - 14.0) * 0.5, 14.0, 14.0);
        let hot = r.contains(hx, hy);
        let ink = if hot { pal.accent } else { pal.text_muted };
        let (cx, cy) = (r.x + 7.0, r.y + 7.0);
        let mut dash = |x0: f32, y0: f32, x1: f32, y1: f32| {
            cmds.push(UiDrawCmd::StrokeLine {
                x0,
                y0,
                x1,
                y1,
                width: 1.4,
                color: ink,
            });
        };
        if *sign != Sign::Text {
            dash(cx - 3.5, cy, cx + 3.5, cy);
        }
        if matches!(sign, Sign::Parent { .. }) {
            dash(cx, cy - 3.5, cx, cy + 3.5);
        }
        if *folded {
            // Something below is folded away.
            let y = y + h - 0.5;
            dash(r.x + 24.0, y, r.x + 24.0 + 120.0, y);
        }
        let (size, radius) = if *sign == Sign::Text {
            (5.0, 1.0)
        } else {
            (13.0, 6.5)
        };
        cmds.push(UiDrawCmd::StrokeRoundedRect {
            x: cx - size * 0.5,
            y: cy - size * 0.5,
            w: size,
            h: size,
            radius,
            width: 1.0,
            color: ink,
        });
        hits.push(HitTarget {
            rect: r,
            action: WidgetAction::Word(WordCommand::Outline(OutlineCommand::Pick(
                placed.line.para_id,
            ))),
            tooltip: "Click to select with everything below; click again to fold or open",
        });
    }
}

fn draw_frame(cmds: &mut Vec<UiDrawCmd>, frame: &ScreenFrame, color: Color) {
    let corners = frame.corners();
    for i in 0..4 {
        let ((x0, y0), (x1, y1)) = (corners[i], corners[(i + 1) % 4]);
        cmds.push(UiDrawCmd::StrokeLine {
            x0,
            y0,
            x1,
            y1,
            width: 1.4,
            color,
        });
    }
}

/// Yellow handles, which change the form of a shape.
fn draw_shape_handles(
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<HitTarget>,
    ctrl: &AppController,
    id: u32,
    frame: &ScreenFrame,
) {
    let Some(shape) = ctrl.doc.floats.get(&id).and_then(|f| f.shape()) else {
        return;
    };
    if shape.canvas {
        return;
    }
    let size = RectTwip::new(
        Twip::ZERO,
        Twip::ZERO,
        ctrl.doc.floats[&id].width,
        ctrl.doc.floats[&id].height,
    );
    let (w, h) = (
        f64::from(size.width.0) * 635.0,
        f64::from(size.height.0) * 635.0,
    );
    let outline = kata_layout::objects::shape_outline(shape, size);
    for (n, handle) in outline.handles.iter().enumerate() {
        let mut u = (handle.x / w.max(1.0) - 0.5) as f32;
        let mut v = (handle.y / h.max(1.0) - 0.5) as f32;
        if shape.transform.flip_h {
            u = -u;
        }
        if shape.transform.flip_v {
            v = -v;
        }
        let (x, y) = frame.to_window(u * frame.w, v * frame.h);
        for (r, color) in [
            (5.5, Color::rgb(0x7F, 0x60, 0)),
            (4.0, Color::rgb(0xFF, 0xD2, 0x33)),
        ] {
            cmds.push(UiDrawCmd::FillPolygon {
                points: vec![(x, y - r), (x + r, y), (x, y + r), (x - r, y)],
                color,
            });
        }
        hits.push(HitTarget {
            rect: UiRect::new(x - 7.0, y - 7.0, 14.0, 14.0),
            action: WidgetAction::ShapeHandle { id, handle: n },
            tooltip: "Drag to change the shape",
        });
    }
}

/// Black marks at the edges of the visible part of a picture.
fn draw_crop_handles(
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<HitTarget>,
    frame: &ScreenFrame,
    pal: WordPalette,
) {
    draw_frame(cmds, frame, pal.text_muted);
    for (handle, _) in frame.handles() {
        let (hx, hy) = handle.direction();
        let (u, v) = (hx as f32 * frame.w * 0.5, hy as f32 * frame.h * 0.5);
        let pos = frame.to_window(u, v);
        let arm = 14.0_f32.min(frame.w * 0.3).min(frame.h * 0.3);
        let mut mark = |from: (f32, f32), to: (f32, f32)| {
            let ((x0, y0), (x1, y1)) =
                (frame.to_window(from.0, from.1), frame.to_window(to.0, to.1));
            for (width, color) in [(6.0, Color::WHITE), (4.0, Color::BLACK)] {
                cmds.push(UiDrawCmd::StrokeLine {
                    x0,
                    y0,
                    x1,
                    y1,
                    width,
                    color,
                });
            }
        };
        if handle.is_corner() {
            mark((u, v), (u - hx as f32 * arm, v));
            mark((u, v), (u, v - hy as f32 * arm));
        } else if hx == 0.0 {
            mark((u - arm * 0.6, v), (u + arm * 0.6, v));
        } else {
            mark((u, v - arm * 0.6), (u, v + arm * 0.6));
        }
        hits.push(HitTarget {
            rect: UiRect::new(pos.0 - 9.0, pos.1 - 9.0, 18.0, 18.0),
            action: WidgetAction::ObjectCrop {
                object: frame.object,
                handle,
                octant: handle.cursor_octant(frame.degrees),
            },
            tooltip: "Drag to crop, press Enter when done",
        });
    }
}

fn draw_object_handles(
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<HitTarget>,
    frame: &ScreenFrame,
    visible_top: f32,
    accent: Color,
    turns: bool,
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

    if turns {
        let (turn, arm) = frame.rotate_handle(visible_top);
        cmds.push(line(arm, turn));
        cmds.push(knob(turn, 13.0, accent));
        cmds.push(knob(turn, 6.0, Color::WHITE));
        hits.push(HitTarget {
            rect: UiRect::new(turn.0 - 10.0, turn.1 - 10.0, 20.0, 20.0),
            action: WidgetAction::ObjectRotate(frame.object),
            tooltip: "Drag to rotate (hold Shift for 15° steps)",
        });
    }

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
        InlineModalKind::Equation => "Equation as LaTeX (e.g. \\frac{a+b}{c})",
        InlineModalKind::NewComment => "Add Review Comment",
        InlineModalKind::Hyperlink => "Insert Hyperlink URL (Ctrl+K, e.g. https://example.com)",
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
    let (left, top_y) = ctrl.menu_place;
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
        ActivePopover::Control => {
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
            ctrl.draw_control_menu(&mut paint);
        }
        ActivePopover::Gallery(gallery) => {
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
            crate::gallery::draw(&mut paint, ctrl, gallery, left, top_y);
        }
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
            // Each name in its own font, as far as that has the letters.
            let look = |name: &str| {
                let own = ctrl.fonts().font_for_name(name);
                own.unwrap_or(match name {
                    "Times New Roman" | "Georgia" => f_serif,
                    "Courier New" => f_mono,
                    _ => f_reg,
                })
            };
            let shown = names.into_iter().skip(start).take(FONT_MENU_ROWS);
            let items: Vec<(String, FontId)> = shown.map(|n| (n.clone(), look(&n))).collect();
            let r = UiRect::new(left, top_y, 250.0, (items.len() as f32) * 24.0 + 40.0);
            draw_shell(cmds, r);
            let track = UiRect::new(r.x, r.y + 5.0, r.w - 2.0, r.h - 44.0);
            draw_scroll_mark(cmds, track, list, start, pal);
            for (idx, (name, fid)) in items.iter().enumerate() {
                let ir = UiRect::new(r.x + 5.0, r.y + 5.0 + (idx as f32) * 24.0, r.w - 10.0, 22.0);
                if ir.contains(hx, hy) || ctrl.font_choice == Some(start + idx) {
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
                    font_size_px: 13.0,
                    x: ir.x + 8.0,
                    baseline_y: ir.y + 15.5,
                    color: pal.text,
                    text: fit_text_px(ctrl.fonts(), *fid, 13.0, name, ir.w - 20.0),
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
            let sizes: [u16; 16] = [8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72];
            let r = UiRect::new(left, top_y, 72.0, (sizes.len() as f32) * 22.0 + 10.0);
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
        ActivePopover::TableGrid => {
            // Point at the number of columns and rows, as in Word.
            const COLUMNS: usize = 10;
            const ROWS: usize = 8;
            let (cell, step) = (18.0_f32, 20.0_f32);
            let entries = crate::gallery::menus::table_entries();
            let grid = ROWS as f32 * step;
            let r = UiRect::new(
                left,
                top_y,
                COLUMNS as f32 * step + 20.0,
                grid + 38.0 + entries.len() as f32 * 26.0 + 8.0,
            );
            draw_shell(cmds, r);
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
            paint.hit(r, WidgetAction::Noop, "");
            let place = |row: usize, col: usize| {
                let (x, y) = (r.x + 10.0, r.y + 28.0);
                UiRect::new(x + col as f32 * step, y + row as f32 * step, cell, cell)
            };
            let all = (0..ROWS).flat_map(|row| (0..COLUMNS).map(move |col| (row, col)));
            let pointed = all.clone().find(|&(row, col)| paint.over(place(row, col)));
            let title = pointed.map_or("Insert Table".to_string(), |(row, col)| {
                format!("{} x {} Table", col + 1, row + 1)
            });
            paint.write((r.x + 10.0, r.y + 18.0), 11.5, true, pal.accent, &title);
            for (row, col) in all {
                let square = place(row, col);
                let on = pointed.is_some_and(|(r, c)| row <= r && col <= c);
                let (back, edge) = if on {
                    (pal.active_bg, pal.accent)
                } else {
                    (pal.input_bg, pal.border)
                };
                paint.fill(square, 2.0, back);
                paint.outline(square, 2.0, 1.0, edge);
                let (rows, cols) = (row + 1, col + 1);
                let action = WidgetAction::InsertTable { rows, cols };
                paint.hit(square, action, "Insert table");
            }
            for (n, (icon, label, action)) in entries.into_iter().enumerate() {
                let y = r.y + 34.0 + grid + n as f32 * 26.0;
                let row = UiRect::new(r.x + 6.0, y, r.w - 12.0, 25.0);
                if paint.over(row) {
                    paint.fill(row, 4.0, pal.hover_bg);
                }
                let colors = crate::button_icons::IconColors {
                    text: pal.text,
                    accent: pal.accent,
                    own: None,
                };
                let middle = (row.x + 14.0, row.y + 12.5);
                crate::button_icons::draw_svg_icon(paint.cmds, icon, middle, 16.0, colors);
                paint.write((row.x + 30.0, row.y + 16.5), 11.5, false, pal.text, label);
                paint.hit(row, action, label);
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

pub(crate) fn file_menu() -> [FileMenuEntry; 10] {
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
        entry(
            "Export Pictures",
            "x",
            IconKind::Image,
            WidgetAction::Word(WordCommand::ExportImages),
        ),
        entry("Close", "c", IconKind::Close, WidgetAction::CloseWindow),
        entry(
            "Options",
            "t",
            IconKind::Lines,
            WidgetAction::Word(WordCommand::Form(FormKind::Options)),
        ),
    ]
}

/// Width of the File menu.
pub(crate) const BACKSTAGE_RAIL_W: f32 = 200.0;

#[allow(clippy::too_many_arguments)]
fn draw_backstage(
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<HitTarget>,
    ctrl: &AppController,
    fonts: &FontDatabase,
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
            let mut paint = Paint {
                cmds,
                hits,
                fonts,
                pal,
                regular: f_reg,
                bold: f_bold,
                pointer: (hx, hy),
                caret: ctrl.caret_visible,
            };
            crate::info_page::draw_own_templates(&mut paint, ctrl, cx, (vw, vh));
        }
        BackstageSection::Print => {}
        BackstageSection::Info => {
            let mut paint = Paint {
                cmds,
                hits,
                fonts,
                pal,
                regular: f_reg,
                bold: f_bold,
                pointer: (hx, hy),
                caret: ctrl.caret_visible,
            };
            crate::info_page::draw(&mut paint, ctrl, cx, vw);
        }
    }
}
