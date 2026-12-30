use std::path::PathBuf;

use kata_layout::{FontDatabase, FontId};
use kata_model::graphic::{InkPen, PenTip};
use kata_model::{
    Alignment, BorderStyle, CellVerticalAlign, LineSpacing, MarkupDisplayMode, Orientation,
    Watermark, WrapMode,
};
use kata_primitives::{Color, HalfPt, Line240, NodeId, RectTwip, Twip};
use kata_render::UiDrawCmd;

use crate::commands::{Prompt, TablePart, WordCommand};
use crate::controller::{
    AppController, DragMode, FormatPainterState, RibbonCommand, RibbonTab, UiTheme, ViewMode,
};
use crate::file_panel::{SortBy, draw_file_browser};
use crate::form::FormAction;
use crate::forms::{FormKind, Target};
use crate::gallery::Gallery;
use crate::ink_edit::{Eraser, InkCommand, InkTool};
use crate::nav_pane::NavTab;
use crate::object_change::Change;
use crate::object_geometry::{ObjectRef, ResizeHandle, ScreenFrame, format_inches};
use crate::overlays::{
    ModalDialogKind, draw_command_palette, draw_context_menu, draw_hover_tooltip, draw_keytips,
    draw_mini_toolbar, draw_modal_dialog, with_caret,
};
use crate::page_view::{MarginSide, PageFlow, ViewCommand};
use crate::paint::Paint;
use crate::popups::{FONT_MENU_ROWS, PopupList, draw_scroll_mark};
use crate::print_panel::{PrintAction, draw_print_page, draw_sheet};
use crate::side_panes::SidePane;
use crate::table_draw::TableTool;
use crate::templates::StarterTemplate;
use crate::text_field::FieldId;
use crate::theme::{IconKind, WordPalette, draw_icon};
use crate::workspace::WindowCommand;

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
                        tooltip: "Click to select, drag to move",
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
    let rstate = ctrl.ribbon_state();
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
            card: UiRect::new(card.x - turned, card.y, card.w, card.h),
        };

        match ctrl.shown_tab() {
            RibbonTab::Insert => draw_insert_ribbon(&mut ctx),
            RibbonTab::Draw => draw_draw_ribbon(&mut ctx, ctrl),
            RibbonTab::Design => draw_design_ribbon(&mut ctx, ctrl),
            RibbonTab::Layout => draw_layout_ribbon(&mut ctx, ctrl),
            RibbonTab::References => draw_references_ribbon(&mut ctx),
            RibbonTab::Mailings => draw_mailings_ribbon(&mut ctx, ctrl),
            RibbonTab::Review => draw_review_ribbon(&mut ctx, ctrl),
            RibbonTab::View => draw_view_ribbon(&mut ctx, ctrl),
            RibbonTab::Developer => draw_developer_ribbon(&mut ctx, ctrl),
            RibbonTab::TableDesign => draw_table_design_ribbon(&mut ctx, ctrl),
            RibbonTab::TableLayout => draw_table_layout_ribbon(&mut ctx, ctrl),
            RibbonTab::ChartDesign => draw_chart_design_ribbon(&mut ctx),
            RibbonTab::SmartArtDesign => draw_smart_art_ribbon(&mut ctx),
            RibbonTab::PictureFormat => draw_picture_format_ribbon(&mut ctx, ctrl),
            RibbonTab::ShapeFormat => draw_shape_format_ribbon(&mut ctx, ctrl),
            RibbonTab::HeaderFooter => draw_header_footer_ribbon(&mut ctx, ctrl),
            RibbonTab::Equation => draw_equation_ribbon(&mut ctx, ctrl),
            RibbonTab::Outlining => draw_outlining_ribbon(&mut ctx, ctrl),
            RibbonTab::Own(n) => draw_own_ribbon(&mut ctx, ctrl, n),
            _ => draw_home_ribbon(&mut ctx, ctrl, &rstate),
        }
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
            draw_hover_tooltip(&mut front, &hits, fonts, pal, f_reg, vw, vh, hx, hy);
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

/// Label, whether it is on, action and hint of a small button.
type SmallButton = (&'static str, bool, WidgetAction, &'static str);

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
    fn paint(&mut self) -> Paint<'_> {
        Paint {
            cmds: &mut *self.cmds,
            hits: &mut *self.hits,
            fonts: self.fonts,
            pal: self.pal,
            regular: self.f_reg,
            bold: self.f_bold,
            pointer: (self.hx, self.hy),
            caret: false,
        }
    }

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
    /// A button in the upper (0) or lower row.
    fn row_btn(
        &mut self,
        x: f32,
        row: usize,
        w: f32,
        label: &str,
        action: WidgetAction,
        tooltip: &'static str,
    ) {
        let y = self.card.y + 8.0 + 30.0 * row as f32;
        self.small_btn(x, y, w, 24.0, label, self.f_reg, false, action, tooltip);
    }

    /// One of three buttons below each other.
    #[allow(clippy::too_many_arguments)]
    fn line_btn(
        &mut self,
        x: f32,
        row: usize,
        w: f32,
        label: &str,
        on: Option<bool>,
        action: WidgetAction,
        tooltip: &'static str,
    ) {
        let y = self.card.y + 6.0 + 23.0 * row as f32;
        let on = on == Some(true);
        self.small_btn(x, y, w, 21.0, label, self.f_reg, on, action, tooltip);
    }

    fn check_row(
        &mut self,
        x: f32,
        row: usize,
        w: f32,
        label: &'static str,
        on: bool,
        action: WidgetAction,
    ) {
        let r = UiRect::new(x, self.card.y + 6.0 + 23.0 * row as f32, w, 21.0);
        let mut paint = self.paint();
        if paint.over(r) {
            paint.fill(r, 4.0, paint.pal.hover_bg);
        }
        paint.check_box((r.x + 4.0, r.y + 2.5), label, on, Some(action.clone()));
        paint.hit(r, action, "Show or hide");
    }

    fn gallery_btn(
        &mut self,
        x: f32,
        row: usize,
        w: f32,
        label: &str,
        gallery: Gallery,
        tooltip: &'static str,
    ) {
        let action = WidgetAction::TogglePopover(ActivePopover::Gallery(gallery));
        self.row_btn(x, row, w, label, action, tooltip);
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
        // Not every font has the arrow of a menu, so it is drawn.
        let menu = label.strip_suffix(" \u{25BE}");
        let label = menu.unwrap_or(label);
        let arrow = if menu.is_some() { 13.0 } else { 0.0 };
        let lw = text_width_px(self.fonts, font_id, 11.5, label);
        let x = r.x + ((r.w - lw - arrow) * 0.5).max(3.0);
        self.cmds.push(UiDrawCmd::Text {
            font_id,
            font_size_px: 11.5,
            x,
            baseline_y: r.y + h * 0.68,
            color: if active {
                self.pal.accent
            } else {
                self.pal.text
            },
            text: label.to_string(),
        });
        if menu.is_some() {
            let (muted, accent) = (self.pal.text_muted, self.pal.accent);
            let middle = r.y + h * 0.52;
            draw_icon(
                self.cmds,
                IconKind::ChevronDown,
                x + lw + 4.0,
                middle,
                8.0,
                muted,
                accent,
            );
        }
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
    // Without room for the cards, this menu still has all styles.
    ctx.small_btn(
        sx,
        ctx.card.y + 8.0,
        46.0,
        28.0,
        "More \u{25BE}",
        ctx.f_reg,
        false,
        WidgetAction::TogglePopover(ActivePopover::Gallery(Gallery::Styles)),
        "All styles",
    );
    ctx.small_btn(
        sx,
        ctx.card.y + 40.0,
        46.0,
        28.0,
        "Pane",
        ctx.f_reg,
        ctrl.side_pane == Some(SidePane::Styles),
        WidgetAction::Word(WordCommand::Pane(SidePane::Styles)),
        "Styles Pane (Ctrl+Alt+Shift+S)",
    );
    sx += 50.0;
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
    let menus: [(&str, Gallery, &'static str); 4] = [
        (
            "Shapes \u{25BE}",
            Gallery::Shapes,
            "Draw lines, rectangles, arrows and other shapes",
        ),
        ("Icons \u{25BE}", Gallery::Icons, "Insert an icon"),
        (
            "WordArt \u{25BE}",
            Gallery::WordArt,
            "Insert text with colours and effects",
        ),
        (
            "Screenshot \u{25BE}",
            Gallery::Screenshot,
            "Insert a picture of the screen",
        ),
    ];
    for (n, (label, gallery, tip)) in menus.into_iter().enumerate() {
        ctx.gallery_btn(
            x + 132.0 + 84.0 * (n / 2) as f32,
            n % 2,
            82.0,
            label,
            gallery,
            tip,
        );
    }
    let form = |kind| WidgetAction::Word(WordCommand::Form(kind));
    let tip = "Show numbers as columns, lines, slices and more";
    ctx.row_btn(
        x + 300.0,
        0,
        76.0,
        "Chart...",
        form(FormKind::InsertChart),
        tip,
    );
    let tip = "Lists, processes, cycles and organization charts";
    ctx.row_btn(
        x + 300.0,
        1,
        76.0,
        "SmartArt...",
        form(FormKind::InsertDiagram),
        tip,
    );
    ctx.group_footer(g2, 376.0, "Illustrations", true);
    x += 386.0;

    // Header & Footer
    let header = WidgetAction::InsertHeaderFooter { is_header: true };
    let footer = WidgetAction::InsertHeaderFooter { is_header: false };
    ctx.row_btn(x, 0, 64.0, "Header", header, "Insert Document Header");
    ctx.row_btn(x, 1, 64.0, "Footer", footer, "Insert Document Footer");
    let tip = "Insert Live Page Number Field";
    ctx.row_btn(
        x + 66.0,
        0,
        88.0,
        "Page Number",
        WidgetAction::InsertPageNumber,
        tip,
    );
    ctx.group_footer(x, 154.0, "Header & Footer", true);
    x += 164.0;

    // Links & Bookmarks
    let link = WidgetAction::OpenInlineModal(InlineModalKind::Hyperlink);
    let bookmark = WidgetAction::OpenModalDialog(ModalDialogKind::Bookmark);
    ctx.row_btn(x, 0, 78.0, "Link", link, "Insert Hyperlink (Ctrl+K)");
    ctx.row_btn(
        x,
        1,
        78.0,
        "Bookmark",
        bookmark,
        "Manage & Insert Bookmarks",
    );
    ctx.group_footer(x, 78.0, "Links", true);
    x += 88.0;

    // Symbols & Equations
    let g4 = x;
    ctx.large_btn(
        x,
        66.0,
        IconKind::Equation,
        "Equation",
        false,
        WidgetAction::TogglePopover(ActivePopover::Gallery(Gallery::Equations)),
        "Insert a common equation, or write your own (Alt+=)",
    );
    let symbol = WidgetAction::OpenModalDialog(ModalDialogKind::Symbol);
    let tip = "Insert Unicode / Math / Currency Symbol";
    ctx.row_btn(x + 70.0, 0, 76.0, "Symbol Ω", symbol, tip);
    let footnote = WidgetAction::InsertFootnote;
    ctx.row_btn(x + 70.0, 1, 76.0, "Footnote", footnote, "Insert Footnote");
    ctx.group_footer(g4, 146.0, "Symbols & Notes", true);
    x += 156.0;

    ctx.gallery_btn(
        x,
        0,
        110.0,
        "Quick Parts \u{25BE}",
        Gallery::QuickParts,
        "Insert text you keep, a property of the document or a field",
    );
    ctx.row_btn(
        x,
        1,
        110.0,
        "Cross-reference...",
        WidgetAction::Word(crate::commands::WordCommand::Form(
            crate::forms::FormKind::CrossReference,
        )),
        "Refer to a heading, a caption, a note or a bookmark",
    );
    let tip = "A file, a spreadsheet, a place to sign or text from a file";
    ctx.gallery_btn(x + 114.0, 0, 92.0, "Object \u{25BE}", Gallery::Objects, tip);
    ctx.row_btn(
        x + 114.0,
        1,
        92.0,
        "Signature...",
        WidgetAction::Word(WordCommand::Form(FormKind::Signature)),
        "A line that says who is to sign",
    );
    ctx.group_footer(x, 206.0, "Text", false);
}

/// One pen, standing on its tip above a line of its width.
fn draw_pen_btn(
    ctx: &mut RibbonDrawCtx<'_>,
    x: f32,
    pen: &InkPen,
    active: bool,
    action: WidgetAction,
) {
    let r = UiRect::new(x, ctx.card.y + 6.0, 38.0, 66.0);
    if active || r.contains(ctx.hx, ctx.hy) {
        ctx.cmds.push(UiDrawCmd::FillRoundedRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius: 4.0,
            color: if active {
                ctx.pal.accent_soft
            } else {
                ctx.pal.hover_bg
            },
        });
    }
    if active {
        ctx.cmds.push(UiDrawCmd::StrokeRoundedRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius: 4.0,
            width: 1.2,
            color: ctx.pal.accent,
        });
    }
    let (middle, top) = (r.x + r.w / 2.0, r.y + 5.0);
    let barrel = match pen.tip {
        PenTip::Pencil => Color::rgb(0xE8, 0xB4, 0x4C),
        _ => Color::rgb(0x5A, 0x5F, 0x68),
    };
    ctx.cmds.push(UiDrawCmd::FillRoundedRect {
        x: middle - 7.0,
        y: top,
        w: 14.0,
        h: 26.0,
        radius: 2.0,
        color: barrel,
    });
    ctx.cmds.push(UiDrawCmd::FillRect {
        x: middle - 7.0,
        y: top + 20.0,
        w: 14.0,
        h: 6.0,
        color: pen.color,
    });
    // The highlighter has a slanted end, the others a point.
    let tip = match pen.tip {
        PenTip::Highlighter => vec![
            (middle - 5.0, top + 27.0),
            (middle + 5.0, top + 27.0),
            (middle + 5.0, top + 34.0),
            (middle - 5.0, top + 39.0),
        ],
        _ => vec![
            (middle - 7.0, top + 27.0),
            (middle + 7.0, top + 27.0),
            (middle, top + 41.0),
        ],
    };
    ctx.cmds.push(UiDrawCmd::FillPolygon {
        points: tip,
        color: pen.color,
    });
    let thick = (pen.width as f32 / 9_525.0).clamp(1.0, 9.0);
    ctx.cmds.push(UiDrawCmd::FillRoundedRect {
        x: r.x + 6.0,
        y: r.y + 56.0 - thick / 2.0,
        w: r.w - 12.0,
        h: thick,
        radius: thick / 2.0,
        color: pen.color,
    });
    ctx.hits.push(HitTarget {
        rect: r,
        action,
        tooltip: match (pen.tip, active) {
            (_, true) => "Click again for color and thickness",
            (PenTip::Pen, _) => "Pen",
            (PenTip::Pencil, _) => "Pencil",
            (PenTip::Highlighter, _) => "Highlighter",
        },
    });
}

fn draw_draw_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    let run = |command| WidgetAction::Word(WordCommand::Ink(command));
    let tool = ctrl.ink.tool;
    let mut x = ctx.card.x + 10.0;
    let start = x;
    ctx.large_btn(
        x,
        52.0,
        IconKind::Pointer,
        "Select",
        tool.is_none() && ctrl.drawing.is_none(),
        run(InkCommand::Select),
        "Put the pen away to select text and objects (Esc)",
    );
    ctx.large_btn(
        x + 56.0,
        52.0,
        IconKind::Lasso,
        "Lasso",
        tool == Some(InkTool::Lasso),
        run(InkCommand::Use(InkTool::Lasso)),
        "Select ink by drawing around it",
    );
    ctx.large_btn(
        x + 112.0,
        52.0,
        IconKind::Eraser,
        "Eraser",
        tool == Some(InkTool::Eraser),
        run(InkCommand::Use(InkTool::Eraser)),
        "Take ink away",
    );
    let kind = match ctrl.ink.eraser {
        Eraser::Stroke => "Stroke \u{25BE}",
        Eraser::Small => "Small \u{25BE}",
        Eraser::Medium => "Medium \u{25BE}",
        Eraser::Large => "Large \u{25BE}",
    };
    let tip = "Erase whole strokes, or only what is below the eraser";
    ctx.gallery_btn(x + 168.0, 0, 76.0, kind, Gallery::Eraser, tip);
    ctx.group_footer(start, 244.0, "Tools", true);
    x += 254.0;

    let start = x;
    for (n, pen) in ctrl.pens().iter().enumerate() {
        let active = tool == Some(InkTool::Pen(n));
        let action = if active {
            WidgetAction::TogglePopover(ActivePopover::Gallery(Gallery::PenOptions))
        } else {
            run(InkCommand::Use(InkTool::Pen(n)))
        };
        draw_pen_btn(ctx, x, pen, active, action);
        x += 40.0;
    }
    x += 4.0;
    let tip = "Another pen, pencil or highlighter";
    ctx.gallery_btn(x, 0, 84.0, "Add Pen \u{25BE}", Gallery::AddPen, tip);
    let tip = "Color and thickness of the chosen pen";
    ctx.gallery_btn(x, 1, 84.0, "Options \u{25BE}", Gallery::PenOptions, tip);
    x += 84.0;
    ctx.group_footer(start, x - start, "Pens", true);
    x += 10.0;

    ctx.large_btn(
        x,
        80.0,
        IconKind::InkToShape,
        "Ink to Shape",
        ctrl.ink.to_shape,
        run(InkCommand::ToShape),
        "Turn rectangles, circles, triangles, lines and arrows you draw into shapes",
    );
    ctx.group_footer(x, 80.0, "Convert", true);
    x += 90.0;

    ctx.large_btn(
        x,
        72.0,
        IconKind::Replay,
        "Ink Replay",
        ctrl.replays_ink(),
        run(InkCommand::Replay),
        "Watch the ink being drawn again",
    );
    let label = if ctrl.doc.hide_ink {
        "Show Ink"
    } else {
        "Hide Ink"
    };
    let tip = "Show the document without what was drawn by hand";
    ctx.row_btn(x + 76.0, 0, 84.0, label, run(InkCommand::Hide), tip);
    let canvas = WidgetAction::Word(WordCommand::Draw(crate::shape_edit::Drawing::Canvas));
    let tip = "An area that keeps drawings together";
    ctx.row_btn(x + 76.0, 1, 84.0, "New Canvas", canvas, tip);
    ctx.group_footer(x, 160.0, "Ink", false);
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
    for (n, (label, gallery, tip)) in [
        (
            "Style Sets \u{25BE}",
            Gallery::StyleSets,
            "Looks for headings and text",
        ),
        (
            "Colors \u{25BE}",
            Gallery::ThemeColors,
            "Colors of the theme",
        ),
        (
            "Spacing \u{25BE}",
            Gallery::Spacing,
            "Room between paragraphs",
        ),
        ("Fonts \u{25BE}", Gallery::ThemeFonts, "Fonts of the theme"),
    ]
    .into_iter()
    .enumerate()
    {
        let left = x + if n % 2 == 0 { 0.0 } else { 88.0 };
        ctx.gallery_btn(left, n / 2, 84.0, label, gallery, tip);
    }
    x += 180.0;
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
        WidgetAction::OpenForm(FormKind::Watermark),
        "Custom Page Watermark Dialog",
    );
    ctx.large_btn(
        x + 158.0,
        88.0,
        IconKind::Margins,
        "Borders...",
        false,
        WidgetAction::OpenForm(FormKind::Borders(Target::Selection)),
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
        WidgetAction::OpenForm(FormKind::PageBorders),
        "Page Borders",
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
        "Size \u{25BE}",
        ctx.f_reg,
        ctrl.active_popover == Some(ActivePopover::Gallery(Gallery::Papers)),
        WidgetAction::TogglePopover(ActivePopover::Gallery(Gallery::Papers)),
        "Paper size",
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
        WidgetAction::OpenForm(FormKind::PageSetup),
        "Open Page Setup Dialog",
    );
    ctx.large_btn(
        x + 86.0,
        82.0,
        IconKind::LineSpacing,
        "Paragraph...",
        false,
        WidgetAction::OpenForm(FormKind::Paragraph(Target::Selection)),
        "Open Paragraph Settings Dialog",
    );
    ctx.group_footer(g2, 170.0, "Dialogs", true);
    x += 180.0;

    draw_arrange_group(ctx, x);
}

/// Buttons for the place of objects, on the Layout and Shape Format tabs.
fn draw_arrange_group(ctx: &mut RibbonDrawCtx<'_>, x: f32) -> f32 {
    use crate::shape_edit::Order;
    ctx.gallery_btn(
        x,
        0,
        76.0,
        "Position \u{25BE}",
        Gallery::Position,
        "Place on the page",
    );
    ctx.gallery_btn(
        x,
        1,
        76.0,
        "Wrap Text \u{25BE}",
        Gallery::Wrap,
        "How text flows around it",
    );
    let forward = WidgetAction::Word(WordCommand::Arrange(Order::Forward));
    let backward = WidgetAction::Word(WordCommand::Arrange(Order::Backward));
    ctx.row_btn(x + 80.0, 0, 96.0, "Bring Forward", forward, "One layer up");
    ctx.row_btn(
        x + 80.0,
        1,
        96.0,
        "Send Backward",
        backward,
        "One layer down",
    );
    ctx.gallery_btn(
        x + 180.0,
        0,
        62.0,
        "Align \u{25BE}",
        Gallery::Align,
        "Line objects up",
    );
    ctx.gallery_btn(
        x + 180.0,
        1,
        62.0,
        "Rotate \u{25BE}",
        Gallery::Turn,
        "Rotate or flip",
    );
    let group = WidgetAction::Word(WordCommand::GroupObjects);
    let ungroup = WidgetAction::Word(WordCommand::UngroupObjects);
    ctx.row_btn(
        x + 246.0,
        0,
        62.0,
        "Group",
        group,
        "Make one object of several",
    );
    ctx.row_btn(x + 246.0, 1, 62.0, "Ungroup", ungroup, "Take a group apart");
    ctx.group_footer(x, 308.0, "Arrange", true);
    x + 318.0
}

fn draw_shape_format_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    use WordCommand as C;
    let mut x = ctx.card.x + 10.0;
    ctx.gallery_btn(
        x,
        0,
        92.0,
        "Shapes \u{25BE}",
        Gallery::Shapes,
        "Draw another shape",
    );
    ctx.gallery_btn(
        x,
        1,
        92.0,
        "Edit Shape \u{25BE}",
        Gallery::ChangeShape,
        "Another outline",
    );
    ctx.group_footer(x, 92.0, "Insert Shapes", true);
    x += 102.0;

    ctx.gallery_btn(
        x,
        0,
        62.0,
        "Styles \u{25BE}",
        Gallery::ShapeStyles,
        "Ready-made looks",
    );
    ctx.gallery_btn(
        x,
        1,
        62.0,
        "Fill \u{25BE}",
        Gallery::Fill,
        "Colour, gradient or picture",
    );
    ctx.gallery_btn(
        x + 66.0,
        0,
        70.0,
        "Outline \u{25BE}",
        Gallery::Outline,
        "The line around it",
    );
    ctx.gallery_btn(
        x + 66.0,
        1,
        70.0,
        "Effects \u{25BE}",
        Gallery::Effects,
        "Shadow, glow and more",
    );
    ctx.group_footer(x, 136.0, "Shape Styles", true);
    x += 146.0;

    let tip = "For the selected text, or all text of the shape";
    ctx.gallery_btn(x, 0, 72.0, "Text Fill \u{25BE}", Gallery::TextFill, tip);
    ctx.gallery_btn(x, 1, 72.0, "Outline \u{25BE}", Gallery::TextOutline, tip);
    ctx.gallery_btn(
        x + 76.0,
        0,
        84.0,
        "Effects \u{25BE}",
        Gallery::TextEffects,
        tip,
    );
    let bend = "Bend the text along a path";
    ctx.gallery_btn(
        x + 76.0,
        1,
        84.0,
        "Transform \u{25BE}",
        Gallery::Transform,
        bend,
    );
    ctx.group_footer(x, 160.0, "WordArt Styles", true);
    x += 170.0;

    let turn = "Turn the text in the shape";
    ctx.gallery_btn(
        x,
        0,
        78.0,
        "Direction \u{25BE}",
        Gallery::TextDirection,
        turn,
    );
    ctx.gallery_btn(
        x,
        1,
        78.0,
        "Align \u{25BE}",
        Gallery::AlignText,
        "Text at the top or bottom",
    );
    let link = "Text that does not fit goes on in another text box";
    if ctrl.selected_shape().is_some_and(|s| s.next.is_some()) {
        ctx.row_btn(
            x + 82.0,
            0,
            80.0,
            "Break Link",
            WidgetAction::Word(C::BreakLink),
            link,
        );
    } else {
        ctx.row_btn(
            x + 82.0,
            0,
            80.0,
            "Create Link",
            WidgetAction::Word(C::LinkTextBox),
            link,
        );
    }
    let alt = WidgetAction::Word(C::Ask(Prompt::AltText));
    ctx.row_btn(
        x + 82.0,
        1,
        80.0,
        "Alt Text...",
        alt,
        "Describe it for people who cannot see it",
    );
    ctx.group_footer(x, 162.0, "Text", true);
    x += 172.0;

    x = draw_arrange_group(ctx, x);

    let state = ctrl.selected_state();
    let inches = |side: Option<Twip>| side.map_or_else(|| "\u{2013}".to_string(), format_inches);
    let modal = WidgetAction::OpenInlineModal;
    let height = format!("Height {}", inches(state.map(|s| s.height)));
    let width = format!("Width {}", inches(state.map(|s| s.width)));
    let action = modal(InlineModalKind::ObjectHeight);
    ctx.row_btn(x, 0, 100.0, &height, action, "Type an exact height");
    let action = modal(InlineModalKind::ObjectWidth);
    ctx.row_btn(x, 1, 100.0, &width, action, "Type an exact width");
    let format = WidgetAction::OpenModalDialog(ModalDialogKind::FormatObject);
    ctx.row_btn(
        x + 104.0,
        0,
        70.0,
        "Format...",
        format,
        "Exact numbers for all settings",
    );
    let pane = WidgetAction::Word(C::SelectionPane);
    ctx.row_btn(x + 104.0, 1, 70.0, "Selection", pane, "List of all objects");
    ctx.group_footer(x, 174.0, "Size", false);
}

fn draw_mailings_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    use crate::forms::FormKind;
    use crate::mailing::{MailCommand as Mail, Step};

    let form = |kind| WidgetAction::Word(WordCommand::Form(kind));
    let mail = |command| WidgetAction::Word(WordCommand::Mail(command));
    let menu = |g| WidgetAction::TogglePopover(ActivePopover::Gallery(g));
    let open = |g| ctrl.active_popover == Some(ActivePopover::Gallery(g));
    let mut x = ctx.card.x + 10.0;
    ctx.large_btn(
        x,
        64.0,
        IconKind::Envelope,
        "Envelopes",
        false,
        form(FormKind::Envelope),
        "Put an envelope in front of the document or print one",
    );
    ctx.large_btn(
        x + 66.0,
        52.0,
        IconKind::Labels,
        "Labels",
        false,
        form(FormKind::Labels),
        "Make a sheet of labels",
    );
    ctx.group_footer(x, 118.0, "Create", true);
    x += 128.0;

    ctx.large_btn(
        x,
        72.0,
        IconKind::Envelope,
        "Start Merge",
        open(Gallery::StartMerge),
        menu(Gallery::StartMerge),
        "Choose what to make for each recipient",
    );
    ctx.large_btn(
        x + 74.0,
        66.0,
        IconKind::People,
        "Recipients",
        open(Gallery::Recipients),
        menu(Gallery::Recipients),
        "Choose the list of people to write to",
    );
    ctx.large_btn(
        x + 142.0,
        54.0,
        IconKind::Table,
        "Edit List",
        false,
        mail(Mail::EditRecipients),
        "Choose who gets a letter, sort and filter the list",
    );
    ctx.group_footer(x, 196.0, "Start Mail Merge", true);
    x += 206.0;

    ctx.large_btn(
        x,
        56.0,
        IconKind::Watermark,
        "Highlight",
        ctrl.doc.highlight_merge,
        mail(Mail::Highlight),
        "Show where the merge fields are",
    );
    ctx.row_btn(
        x + 60.0,
        0,
        96.0,
        "Address Block",
        form(FormKind::AddressBlock),
        "Insert the whole address of the recipient",
    );
    ctx.row_btn(
        x + 60.0,
        1,
        96.0,
        "Greeting Line",
        form(FormKind::Greeting),
        "Insert a line such as Dear Mr. Randall,",
    );
    ctx.gallery_btn(
        x + 160.0,
        0,
        96.0,
        "Insert Field",
        Gallery::MergeFields,
        "Insert a column of the list",
    );
    ctx.gallery_btn(
        x + 160.0,
        1,
        96.0,
        "Rules",
        Gallery::MergeRules,
        "Decide by the data of the recipient",
    );
    ctx.row_btn(
        x + 260.0,
        0,
        92.0,
        "Match Fields",
        form(FormKind::MatchFields),
        "Say which column holds which part of the address",
    );
    ctx.row_btn(
        x + 260.0,
        1,
        92.0,
        "Update Labels",
        mail(Mail::UpdateLabels),
        "Make all labels like the first one",
    );
    ctx.group_footer(x, 352.0, "Write & Insert Fields", true);
    x += 362.0;

    ctx.large_btn(
        x,
        54.0,
        IconKind::Search,
        "Preview",
        ctrl.mail.preview,
        mail(Mail::Preview),
        "Show the document with the data of a recipient",
    );
    let count = ctrl.recipients().len();
    let number = if count == 0 {
        "-".to_string()
    } else {
        format!("{} / {count}", ctrl.mail.at.min(count - 1) + 1)
    };
    let go = |step| mail(Mail::Go(step));
    let nav = x + 58.0;
    ctx.row_btn(nav, 0, 24.0, "\u{23EE}", go(Step::First), "First Record");
    ctx.row_btn(
        nav + 26.0,
        0,
        24.0,
        "\u{25C2}",
        go(Step::Back),
        "Previous Record",
    );
    ctx.row_btn(
        nav + 52.0,
        0,
        66.0,
        &number,
        form(FormKind::GoToRecipient),
        "Go to Record",
    );
    ctx.row_btn(
        nav + 120.0,
        0,
        24.0,
        "\u{25B8}",
        go(Step::Next),
        "Next Record",
    );
    ctx.row_btn(
        nav + 146.0,
        0,
        24.0,
        "\u{23ED}",
        go(Step::Last),
        "Last Record",
    );
    ctx.row_btn(
        nav,
        1,
        62.0,
        "Find...",
        form(FormKind::FindRecipient),
        "Find a recipient",
    );
    ctx.row_btn(
        nav + 64.0,
        1,
        106.0,
        "Check for Errors",
        form(FormKind::CheckMerge),
        "Look for what would go wrong",
    );
    ctx.group_footer(x, 228.0, "Preview Results", true);
    x += 238.0;

    ctx.large_btn(
        x,
        92.0,
        IconKind::Accept,
        "Finish & Merge",
        open(Gallery::FinishMerge),
        menu(Gallery::FinishMerge),
        "Make the letters or print them",
    );
    ctx.group_footer(x, 92.0, "Finish", false);
}

fn draw_references_ribbon(ctx: &mut RibbonDrawCtx<'_>) {
    use crate::commands::WordCommand as C;
    use crate::forms::FormKind;

    let form = |kind| WidgetAction::Word(C::Form(kind));
    let mut x = ctx.card.x + 10.0;
    ctx.large_btn(
        x,
        72.0,
        IconKind::Navigation,
        "Contents \u{25BE}",
        false,
        WidgetAction::TogglePopover(ActivePopover::Gallery(Gallery::TablesOfContents)),
        "Insert, change or remove a table of contents",
    );
    ctx.gallery_btn(
        x + 76.0,
        0,
        96.0,
        "Add Text \u{25BE}",
        Gallery::ContentsLevel,
        "Choose the level of this paragraph in the table of contents",
    );
    ctx.row_btn(
        x + 76.0,
        1,
        96.0,
        "Update Table",
        WidgetAction::UpdateAllFields,
        "Bring all tables, references and fields up to date (F9)",
    );
    ctx.group_footer(x, 172.0, "Table of Contents", true);
    x += 182.0;

    ctx.large_btn(
        x,
        64.0,
        IconKind::Footnote,
        "Footnote",
        false,
        WidgetAction::InsertFootnote,
        "Insert a footnote at the cursor (Ctrl+Alt+F)",
    );
    ctx.row_btn(
        x + 68.0,
        0,
        98.0,
        "Insert Endnote",
        WidgetAction::Word(C::Endnote),
        "Insert an endnote at the cursor (Ctrl+Alt+D)",
    );
    ctx.row_btn(
        x + 68.0,
        1,
        98.0,
        "Note Options...",
        form(FormKind::Notes),
        "Position, format and numbering of footnotes and endnotes",
    );
    ctx.group_footer(x, 166.0, "Footnotes", true);
    x += 176.0;

    ctx.large_btn(
        x,
        68.0,
        IconKind::Comment,
        "Citation \u{25BE}",
        false,
        WidgetAction::TogglePopover(ActivePopover::Gallery(Gallery::Citations)),
        "Cite a source in the text",
    );
    ctx.row_btn(
        x + 72.0,
        0,
        108.0,
        "Manage Sources...",
        form(FormKind::ManageSources),
        "All sources of this document and of the others",
    );
    ctx.gallery_btn(
        x + 72.0,
        1,
        108.0,
        "Bibliography \u{25BE}",
        Gallery::Bibliographies,
        "List the sources of the document",
    );
    ctx.gallery_btn(
        x + 184.0,
        0,
        70.0,
        "Style \u{25BE}",
        Gallery::CitationStyles,
        "Style of citations and of the bibliography",
    );
    ctx.group_footer(x, 254.0, "Citations & Bibliography", true);
    x += 264.0;

    ctx.large_btn(
        x,
        64.0,
        IconKind::NewDoc,
        "Caption",
        false,
        WidgetAction::InsertCaption,
        "Label a picture, a table or an equation",
    );
    ctx.row_btn(
        x + 68.0,
        0,
        104.0,
        "Table of Figures...",
        form(FormKind::Figures),
        "List the captions with their pages",
    );
    ctx.row_btn(
        x + 68.0,
        1,
        104.0,
        "Cross-reference...",
        form(FormKind::CrossReference),
        "Refer to a heading, a caption, a note or a bookmark",
    );
    ctx.group_footer(x, 172.0, "Captions", true);
    x += 182.0;

    ctx.row_btn(
        x,
        0,
        88.0,
        "Mark Entry...",
        form(FormKind::MarkIndex),
        "Put the selected words into the index (Alt+Shift+X)",
    );
    ctx.row_btn(
        x,
        1,
        88.0,
        "Insert Index...",
        form(FormKind::Index),
        "List the marked words with their pages",
    );
    ctx.group_footer(x, 88.0, "Index", true);
    x += 98.0;

    ctx.row_btn(
        x,
        0,
        104.0,
        "Mark Citation...",
        form(FormKind::MarkAuthority),
        "Put the selected case or statute into the table of authorities (Alt+Shift+I)",
    );
    ctx.row_btn(
        x,
        1,
        104.0,
        "Insert Table...",
        form(FormKind::Authorities),
        "List the marked cases and statutes with their pages",
    );
    ctx.group_footer(x, 104.0, "Table of Authorities", false);
}

fn draw_outlining_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    use crate::outline::OutlineCommand as O;

    let act = |command| WidgetAction::Word(WordCommand::Outline(command));
    let mut x = ctx.card.x + 10.0;
    let g0 = x;
    ctx.row_btn(
        x,
        0,
        84.0,
        "\u{226A} Heading 1",
        act(O::Level(1)),
        "Promote to Heading 1",
    );
    ctx.row_btn(
        x,
        1,
        84.0,
        "Body text \u{226B}",
        act(O::Level(0)),
        "Demote to body text",
    );
    let here = ctrl.doc.paragraph(ctrl.doc.selection.head.paragraph);
    let level = here.and_then(|p| ctrl.doc.heading_level(p));
    let level = level.map_or("Body Text \u{25BE}".to_string(), |l| {
        format!("Level {l} \u{25BE}")
    });
    ctx.gallery_btn(
        x + 90.0,
        0,
        168.0,
        &level,
        Gallery::OutlineLevel,
        "Outline level of this paragraph",
    );
    ctx.row_btn(
        x + 90.0,
        1,
        82.0,
        "< Promote",
        act(O::Shift(-1)),
        "Promote by one level (Shift+Tab)",
    );
    ctx.row_btn(
        x + 176.0,
        1,
        82.0,
        "Demote >",
        act(O::Shift(1)),
        "Demote by one level (Tab)",
    );
    ctx.row_btn(
        x + 264.0,
        0,
        88.0,
        "Move Up",
        act(O::Move { up: true }),
        "Move this heading with its text up (Alt+Shift+Up)",
    );
    ctx.row_btn(
        x + 264.0,
        1,
        88.0,
        "Move Down",
        act(O::Move { up: false }),
        "Move this heading with its text down (Alt+Shift+Down)",
    );
    ctx.row_btn(
        x + 358.0,
        0,
        78.0,
        "+ Expand",
        act(O::Expand),
        "Show the next level below this heading",
    );
    ctx.row_btn(
        x + 358.0,
        1,
        78.0,
        "\u{2212} Collapse",
        act(O::Collapse),
        "Hide the deepest level below this heading",
    );
    x += 446.0;
    let shown = match ctrl.outline.level {
        0 => "Show: All Levels \u{25BE}".to_string(),
        n => format!("Show: Level {n} \u{25BE}"),
    };
    ctx.gallery_btn(
        x,
        0,
        150.0,
        &shown,
        Gallery::OutlineShow,
        "Show headings down to a level",
    );
    let check = |on: bool, label: &str| format!("{} {label}", if on { "[x]" } else { "[ ]" });
    ctx.row_btn(
        x,
        1,
        150.0,
        &check(!ctrl.outline.plain, "Text Formatting"),
        act(O::TextFormatting),
        "Show the fonts and colours of the text",
    );
    ctx.row_btn(
        x + 156.0,
        0,
        140.0,
        &check(ctrl.outline.first_line, "First Line Only"),
        act(O::FirstLineOnly),
        "Show only the first line of each paragraph of text",
    );
    ctx.group_footer(g0, 742.0, "Outline Tools", true);
    x += 306.0;
    ctx.large_btn(
        x,
        84.0,
        IconKind::Close,
        "Close Outline",
        false,
        WidgetAction::SetViewMode(ViewMode::PrintLayout),
        "Close Outline View and go back to the pages",
    );
    ctx.group_footer(x, 84.0, "Close", false);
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

fn draw_review_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    let word = |command| WidgetAction::Word(command);
    let form = |kind| WidgetAction::Word(WordCommand::Form(kind));
    let pane = |pane| WidgetAction::Word(WordCommand::Pane(pane));
    let mut x = ctx.card.x + 10.0;
    ctx.large_btn(
        x,
        70.0,
        IconKind::Spellcheck,
        "Spelling",
        false,
        form(crate::forms::FormKind::Proofing),
        "Go through the spelling and grammar of the document (F7)",
    );
    ctx.row_btn(
        x + 170.0,
        0,
        92.0,
        "Thesaurus",
        form(crate::forms::FormKind::Thesaurus),
        "Words with a similar meaning (Shift+F7)",
    );
    ctx.row_btn(
        x + 170.0,
        1,
        92.0,
        if ctrl.spellcheck_enabled {
            "[x] Underline"
        } else {
            "[ ] Underline"
        },
        WidgetAction::ToggleSpellcheck,
        "Underline words that are not in the dictionary",
    );
    ctx.row_btn(
        x + 74.0,
        0,
        92.0,
        "Word Count",
        WidgetAction::OpenModalDialog(ModalDialogKind::WordCount),
        "Pages, words and characters (Ctrl+Shift+G)",
    );
    ctx.row_btn(
        x + 74.0,
        1,
        92.0,
        "Accessibility",
        pane(SidePane::Checks(
            crate::side_panes::CheckKind::Accessibility,
        )),
        "List what makes the document hard to use for some people",
    );
    ctx.group_footer(x, 262.0, "Proofing", true);
    x += 272.0;
    ctx.large_btn(
        x,
        54.0,
        IconKind::Speaker,
        "Read Aloud",
        ctrl.aloud.is_some(),
        word(WordCommand::Aloud(crate::read_aloud::AloudCommand::Toggle)),
        "Have the text read to you from the cursor on (Ctrl+Alt+Space)",
    );
    ctx.group_footer(x, 54.0, "Speech", true);
    x += 62.0;

    ctx.large_btn(
        x,
        66.0,
        IconKind::Comment,
        "New Comment",
        false,
        WidgetAction::OpenInlineModal(InlineModalKind::NewComment),
        "Add a comment to the selected text",
    );
    ctx.row_btn(
        x + 70.0,
        0,
        74.0,
        "Show Pane",
        WidgetAction::ToggleCommentsPane,
        "Show or hide the comments",
    );
    let back = |back| word(WordCommand::NextComment { back });
    ctx.row_btn(
        x + 70.0,
        1,
        35.0,
        "\u{25C2}",
        back(true),
        "Previous Comment",
    );
    ctx.row_btn(x + 109.0, 1, 35.0, "\u{25B8}", back(false), "Next Comment");
    ctx.group_footer(x, 144.0, "Comments", true);
    x += 154.0;

    ctx.large_btn(
        x,
        66.0,
        IconKind::TrackChanges,
        "Track Changes",
        ctrl.doc.track_changes,
        WidgetAction::Ribbon(RibbonCommand::ToggleTrackChanges),
        "Record who changes what (Ctrl+Shift+E)",
    );
    let mode_lbl = match ctrl.doc.markup_mode {
        MarkupDisplayMode::AllMarkup => "All Markup",
        MarkupDisplayMode::SimpleMarkup => "Simple Markup",
        MarkupDisplayMode::NoMarkup => "No Markup",
        MarkupDisplayMode::Original => "Original",
    };
    ctx.dropdown_box(
        x + 70.0,
        ctx.card.y + 8.0,
        118.0,
        24.0,
        mode_lbl,
        ctrl.active_popover == Some(ActivePopover::MarkupMode),
        WidgetAction::TogglePopover(ActivePopover::MarkupMode),
        "How the document with its changes is shown",
    );
    ctx.gallery_btn(
        x + 70.0,
        1,
        118.0,
        "Show Markup",
        Gallery::ShowMarkup,
        "Choose which kinds of changes, and whose, are marked",
    );
    ctx.row_btn(
        x + 192.0,
        0,
        92.0,
        "Review Pane",
        pane(SidePane::Changes),
        "List all changes",
    );
    ctx.row_btn(
        x + 192.0,
        1,
        92.0,
        "Options...",
        form(crate::forms::FormKind::TrackOptions),
        "Colors and marks of tracked changes, and your name",
    );
    ctx.group_footer(x, 284.0, "Tracking", true);
    x += 294.0;

    let gallery = |g| WidgetAction::TogglePopover(ActivePopover::Gallery(g));
    ctx.large_btn(
        x,
        54.0,
        IconKind::Accept,
        "Accept",
        false,
        gallery(Gallery::Accept),
        "Keep changes",
    );
    ctx.large_btn(
        x + 56.0,
        54.0,
        IconKind::Reject,
        "Reject",
        false,
        gallery(Gallery::Reject),
        "Undo changes",
    );
    let next = |back| word(WordCommand::NextChange { back });
    ctx.row_btn(
        x + 114.0,
        0,
        72.0,
        "Previous",
        next(true),
        "Previous change",
    );
    ctx.row_btn(x + 114.0, 1, 72.0, "Next", next(false), "Next change");
    ctx.group_footer(x, 186.0, "Changes", true);
    x += 196.0;

    ctx.gallery_btn(
        x,
        0,
        92.0,
        "Compare",
        Gallery::Compare,
        "Mark the differences of two documents",
    );
    ctx.gallery_btn(
        x,
        1,
        92.0,
        "Protect",
        Gallery::Protect,
        "Passwords, and who may change what",
    );
    ctx.group_footer(x, 92.0, "Compare & Protect", true);
    x += 102.0;
    let label = if ctrl.doc.hide_ink {
        "Show Ink"
    } else {
        "Hide Ink"
    };
    let hide = word(WordCommand::Ink(InkCommand::Hide));
    let tip = "Show the document without what was drawn by hand";
    ctx.row_btn(x, 0, 72.0, label, hide, tip);
    ctx.group_footer(x, 72.0, "Ink", false);
}

fn draw_developer_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    use crate::control_edit::{ControlCommand as Command, NewControl as New};
    use crate::forms::FormKind;

    let control = |command| WidgetAction::Word(WordCommand::Control(command));
    let form = |kind| WidgetAction::Word(WordCommand::Form(kind));
    let mut x = ctx.card.x + 10.0;
    let start = x;
    let buttons: [[(&str, New, &'static str); 2]; 5] = [
        [
            (
                "Rich Text",
                New::RichText,
                "A place for text with formats, pictures and tables",
            ),
            (
                "Plain Text",
                New::Text,
                "A place for text that looks the same all over",
            ),
        ],
        [
            ("Picture", New::Picture, "A place for a picture"),
            (
                "Building Block",
                New::Blocks,
                "A choice of the building blocks of Quick Parts",
            ),
        ],
        [
            ("Check Box", New::CheckBox, "A box to check by a click"),
            (
                "Combo Box",
                New::ComboBox,
                "A list to choose from that also takes other text",
            ),
        ],
        [
            ("Drop-Down List", New::DropDown, "A list to choose from"),
            ("Date Picker", New::Date, "A date chosen in a calendar"),
        ],
        [
            (
                "Repeating Section",
                New::Repeating,
                "Paragraphs or rows that can be added again",
            ),
            (
                "Group",
                New::Group,
                "Lets others change only the controls in the selection",
            ),
        ],
    ];
    for column in buttons {
        let wide = column
            .iter()
            .map(|b| text_width_px(ctx.fonts, ctx.f_reg, 11.5, b.0))
            .fold(0.0, f32::max)
            + 18.0;
        for (row, (label, new, tip)) in column.into_iter().enumerate() {
            ctx.row_btn(x, row, wide, label, control(Command::Insert(new)), tip);
        }
        x += wide + 4.0;
    }
    ctx.large_btn(
        x,
        66.0,
        IconKind::Margins,
        "Design Mode",
        ctrl.design_mode,
        control(Command::Design),
        "Show where controls start and end, and change their hints",
    );
    ctx.large_btn(
        x + 70.0,
        66.0,
        IconKind::TextBox,
        "Properties",
        false,
        form(FormKind::Control),
        "Title, tag, list entries and locks of the control at the cursor",
    );
    x += 142.0;
    ctx.group_footer(start, x - start - 6.0, "Controls", true);
    x += 4.0;
    ctx.large_btn(
        x,
        66.0,
        IconKind::Reject,
        "Restrict",
        ctrl.doc.protection().is_some(),
        form(FormKind::RestrictEditing),
        "Restrict Editing: let others only fill in the form",
    );
    ctx.group_footer(x, 66.0, "Protect", true);
    x += 76.0;
    ctx.large_btn(
        x,
        66.0,
        IconKind::NewDoc,
        "Template",
        false,
        form(FormKind::Template),
        "Document Template: attach a template and update the styles",
    );
    ctx.group_footer(x, 66.0, "Templates", false);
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

/// A tab of the user: groups with three commands below each other.
fn draw_own_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController, number: u8) {
    let tabs = crate::forms::all_tabs(&ctrl.settings.ribbon);
    let Some(tab) = tabs.get(usize::from(number)) else {
        return;
    };
    let mut x = ctx.card.x + 10.0;
    for (n, group) in tab.groups.iter().enumerate() {
        let start = x;
        for column in group.commands.chunks(3) {
            let known: Vec<_> = column
                .iter()
                .filter_map(|c| crate::forms::entry_named(c))
                .collect();
            let wide = known
                .iter()
                .map(|e| text_width_px(ctx.fonts, ctx.f_reg, 12.0, e.title) + 18.0)
                .fold(40.0, f32::max)
                .min(230.0);
            for (row, entry) in known.into_iter().enumerate() {
                ctx.line_btn(x, row, wide, entry.title, None, entry.action, "");
            }
            x += wide + 4.0;
        }
        let title = text_width_px(ctx.fonts, ctx.f_reg, 10.0, &group.name) + 10.0;
        x = x.max(start + title);
        let last = n + 1 == tab.groups.len();
        ctx.group_footer(start, x - start, &group.name, !last);
        x += 10.0;
    }
}

fn draw_view_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    let mut x = ctx.card.x + 10.0;
    let word = |c| WidgetAction::Word(c);
    let look = |c| WidgetAction::Word(WordCommand::Look(c));
    let mode = ctrl.view_mode;
    let view = WidgetAction::SetViewMode;
    let g0 = x;
    ctx.large_btn(
        x,
        62.0,
        IconKind::Book,
        "Read Mode",
        mode == ViewMode::Read,
        view(ViewMode::Read),
        "Pages made for the screen, to read and not to change",
    );
    ctx.large_btn(
        x + 64.0,
        70.0,
        IconKind::NewDoc,
        "Print Layout",
        mode == ViewMode::PrintLayout,
        view(ViewMode::PrintLayout),
        "Pages as they are printed (Ctrl+Alt+P)",
    );
    ctx.large_btn(
        x + 136.0,
        68.0,
        IconKind::Window,
        "Web Layout",
        mode == ViewMode::WebLayout,
        view(ViewMode::WebLayout),
        "One long page as wide as the window",
    );
    for (row, (label, m, tip)) in [
        (
            "Outline",
            ViewMode::Outline,
            "Headings and text by level, to rearrange a document (Ctrl+Alt+O)",
        ),
        (
            "Draft",
            ViewMode::Draft,
            "Only the text, without margins and objects (Ctrl+Alt+N)",
        ),
        (
            "Focus",
            ViewMode::FocusMode,
            "Only the pages, without the ribbon",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        ctx.line_btn(x + 206.0, row, 54.0, label, Some(mode == m), view(m), tip);
    }
    ctx.large_btn(
        x + 262.0,
        66.0,
        IconKind::Lines,
        "Immersive",
        mode == ViewMode::Immersive,
        view(ViewMode::Immersive),
        "Text with more room, fewer lines, syllables or a voice, to read more easily",
    );
    ctx.group_footer(g0, 328.0, "Views", true);
    x += 334.0;

    let g1 = x;
    let paged = matches!(mode, ViewMode::PrintLayout | ViewMode::FocusMode);
    let side = paged && ctrl.page_flow == PageFlow::Side;
    ctx.line_btn(
        x,
        0,
        88.0,
        "Vertical",
        Some(paged && !side),
        look(ViewCommand::Flow(PageFlow::Column)),
        "Scroll through the pages from top to bottom",
    );
    ctx.line_btn(
        x,
        1,
        88.0,
        "Side to Side",
        Some(side),
        look(ViewCommand::Flow(PageFlow::Side)),
        "Whole pages in a row",
    );
    ctx.group_footer(g1, 88.0, "Page Movement", true);
    x += 94.0;

    let g2 = x;
    ctx.check_row(
        x,
        0,
        108.0,
        "Ruler",
        ctrl.show_ruler,
        WidgetAction::ToggleRuler,
    );
    ctx.check_row(
        x,
        1,
        108.0,
        "Gridlines",
        ctrl.show_grid,
        look(ViewCommand::Grid),
    );
    ctx.check_row(
        x,
        2,
        108.0,
        "Navigation Pane",
        ctrl.show_navigation_pane,
        WidgetAction::ToggleNavigationPane,
    );
    ctx.group_footer(g2, 118.0, "Show", true);
    x += 124.0;

    let g3 = x;
    let zoom_rows: [(&str, bool, WidgetAction, &'static str); 6] = [
        (
            "100%",
            ctrl.zoom_percent == 100,
            look(ViewCommand::FullSize),
            "The usual size",
        ),
        (
            "Zoom -",
            false,
            WidgetAction::ZoomDelta(-15),
            "Smaller (Ctrl+wheel)",
        ),
        (
            "Zoom +",
            false,
            WidgetAction::ZoomDelta(15),
            "Larger (Ctrl+wheel)",
        ),
        (
            "One Page",
            false,
            word(WordCommand::OnePage),
            "So that a whole page shows",
        ),
        (
            "Multiple Pages",
            paged && ctrl.page_flow == PageFlow::Many,
            look(ViewCommand::Flow(PageFlow::Many)),
            "Several pages beside each other",
        ),
        (
            "Page Width",
            false,
            WidgetAction::ZoomFitWidth,
            "As wide as the window",
        ),
    ];
    for (n, (label, on, action, tip)) in zoom_rows.into_iter().enumerate() {
        let (col, row) = (n / 3, n % 3);
        let left = x + col as f32 * 62.0;
        let wide = if col == 0 { 60.0 } else { 92.0 };
        ctx.line_btn(left, row, wide, label, Some(on), action, tip);
    }
    ctx.group_footer(g3, 154.0, "Zoom", true);
    x += 160.0;

    let g4 = x;
    let window = |c| WidgetAction::Word(WordCommand::Window(c));
    let beside = ctrl.windows.pair.is_some();
    for (row, (label, on, action, tip)) in [
        (
            "New Window",
            false,
            window(WindowCommand::New),
            "Another window with this document",
        ),
        (
            "Arrange All",
            false,
            window(WindowCommand::ArrangeAll),
            "All windows below each other",
        ),
        (
            "Split",
            ctrl.split.is_some(),
            look(ViewCommand::Split),
            "See two places of the document at once (Ctrl+Alt+S)",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        ctx.line_btn(x, row, 82.0, label, Some(on), action, tip);
    }
    let menu = |g| WidgetAction::TogglePopover(ActivePopover::Gallery(g));
    for (row, (label, on, action, tip)) in [
        (
            "Side by Side",
            beside,
            if ctrl.windows.names.len() > 2 && !beside {
                menu(Gallery::Beside)
            } else {
                window(WindowCommand::Beside(None))
            },
            "Two windows next to each other. Again to end it",
        ),
        (
            "Sync Scrolling",
            beside && ctrl.windows.together,
            window(WindowCommand::ScrollTogether),
            "Both windows scroll together",
        ),
        (
            "Reset Position",
            false,
            window(WindowCommand::ResetPlaces),
            "Give both windows the same room again",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        ctx.line_btn(x + 84.0, row, 98.0, label, Some(on), action, tip);
    }
    ctx.line_btn(
        x + 184.0,
        0,
        110.0,
        "Switch Windows v",
        None,
        menu(Gallery::Windows),
        "All open windows",
    );
    ctx.line_btn(
        x + 184.0,
        1,
        110.0,
        "Full Screen",
        Some(ctrl.full_screen),
        look(ViewCommand::FullScreen),
        "Only the pages on the whole screen. Esc leaves it",
    );
    ctx.group_footer(g4, 292.0, "Window", true);
    x += 298.0;

    let g5 = x;
    for (idx, (th, lbl)) in [
        (UiTheme::Light, "Light"),
        (UiTheme::Dark, "Dark"),
        (UiTheme::DarkPage, "Dark Page"),
        (UiTheme::HighContrast, "Contrast"),
    ]
    .iter()
    .enumerate()
    {
        let (col, row) = (idx / 2, idx % 2);
        let left = x + col as f32 * 50.0;
        let wide = if col == 0 { 48.0 } else { 74.0 };
        let on = Some(ctrl.theme == *th);
        ctx.line_btn(left, row, wide, lbl, on, WidgetAction::SetTheme(*th), lbl);
    }
    ctx.group_footer(g5, 126.0, "Appearance", false);
}

fn draw_table_design_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    use WordCommand as C;

    let mut x = ctx.card.x + 10.0;
    let table = ctrl.block_here().map(|(id, _)| &ctrl.doc.tables[&id]);
    let flags = table.map(kata_model::Table::style_flags);
    let on = |f: fn(kata_model::TableStyleFlags) -> bool| flags.is_some_and(f);
    let part = |p| WidgetAction::Word(C::ToggleTablePart(p));
    let top = ctx.card.y + 6.0;
    for (n, (label, on, action)) in [
        (
            "Header Row",
            on(|f| f.first_row),
            WidgetAction::TableToggleHeaderRow,
        ),
        ("Total Row", on(|f| f.last_row), part(TablePart::TotalRow)),
        (
            "Banded Rows",
            on(|f| f.band_rows),
            WidgetAction::TableToggleBandedRows,
        ),
        (
            "First Column",
            on(|f| f.first_col),
            part(TablePart::FirstColumn),
        ),
        (
            "Last Column",
            on(|f| f.last_col),
            part(TablePart::LastColumn),
        ),
        (
            "Banded Columns",
            on(|f| f.band_cols),
            part(TablePart::BandedColumns),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let r = UiRect::new(
            x + (n / 3) as f32 * 100.0,
            top + (n % 3) as f32 * 22.0,
            if n < 3 { 98.0 } else { 116.0 },
            21.0,
        );
        let mut paint = ctx.paint();
        if paint.over(r) {
            paint.fill(r, 4.0, paint.pal.hover_bg);
        }
        paint.check_box((r.x + 4.0, r.y + 2.5), label, on, Some(action.clone()));
        paint.hit(r, action, "Which parts of the style show");
    }
    ctx.group_footer(x, 216.0, "Table Style Options", true);
    x += 226.0;

    // Designs near the one in use, as many as there is room for
    let rest = 372.0;
    let room = (ctx.card.x + ctx.card.w - x - rest - 40.0).max(0.0);
    let shown = ((room / 74.0) as usize).clamp(2, 8);
    let names = ctrl.table_style_names();
    let all: Vec<&kata_model::TableStyleDef> = names.iter().flat_map(|(_, s)| s).collect();
    let used = table.and_then(|t| t.style_id.as_ref());
    let used = used.and_then(|id| all.iter().position(|s| s.id == *id));
    let first = used.unwrap_or(0) / shown * shown;
    let first = first.min(all.len().saturating_sub(shown));
    let mut sample = crate::table_draw::sample_table(5, 5);
    if let Some(t) = table {
        (sample.first_row, sample.last_row) = (t.first_row, t.last_row);
        (sample.first_col, sample.last_col) = (t.first_col, t.last_col);
        (sample.band_rows, sample.band_cols) = (t.band_rows, t.band_cols);
    }
    for (n, style) in all.iter().enumerate().skip(first).take(shown) {
        let r = UiRect::new(x + (n - first) as f32 * 74.0, top, 70.0, 64.0);
        let bars =
            crate::table_draw::thumbnail(&sample, Some(style), &ctrl.doc.theme, (58.0, 50.0));
        let mut paint = ctx.paint();
        paint.fill(r, 3.0, Color::WHITE);
        for (bar, color) in bars {
            let bar = UiRect::new(r.x + 6.0 + bar.x, r.y + 7.0 + bar.y, bar.w, bar.h);
            paint.fill(bar, 0.0, color);
        }
        let (width, color) = if used == Some(n) || paint.over(r) {
            (2.0, paint.pal.accent)
        } else {
            (1.0, paint.pal.border)
        };
        paint.outline(r, 3.0, width, color);
        paint.hit(
            r,
            WidgetAction::Word(C::TableStyle(n as u16)),
            "Use this table style",
        );
    }
    let wide = shown as f32 * 74.0;
    ctx.gallery_btn(
        x + wide,
        0,
        58.0,
        "More \u{25BE}",
        Gallery::TableStyles,
        "All table styles",
    );
    ctx.gallery_btn(
        x + wide,
        1,
        58.0,
        "Shading \u{25BE}",
        Gallery::CellShading,
        "Color the selected cells",
    );
    ctx.group_footer(x, wide + 60.0, "Table Styles", true);
    x += wide + 70.0;

    ctx.gallery_btn(
        x,
        0,
        76.0,
        "Borders \u{25BE}",
        Gallery::CellBorders,
        "Lines of the selected cells",
    );
    ctx.small_btn(
        x,
        ctx.card.y + 38.0,
        76.0,
        24.0,
        "Dialog...",
        ctx.f_reg,
        false,
        WidgetAction::OpenForm(FormKind::TableBorders),
        "Table Borders and Shading",
    );
    x += 82.0;
    ctx.gallery_btn(
        x,
        0,
        64.0,
        "Style \u{25BE}",
        Gallery::PenStyle,
        "How the pen draws lines",
    );
    ctx.gallery_btn(
        x + 66.0,
        0,
        64.0,
        "Weight \u{25BE}",
        Gallery::PenWidth,
        "How wide the lines of the pen are",
    );
    ctx.gallery_btn(
        x + 132.0,
        0,
        62.0,
        "Color \u{25BE}",
        Gallery::PenColor,
        "The color of the pen",
    );
    let pen = UiRect::new(x + 6.0, ctx.card.y + 40.0, 84.0, 20.0);
    crate::table_draw::draw_pen(&mut ctx.paint(), &ctrl.table_pen, pen, &ctrl.doc.theme);
    ctx.small_btn(
        x + 98.0,
        ctx.card.y + 38.0,
        96.0,
        24.0,
        "Border Painter",
        ctx.f_reg,
        ctrl.table_tool == Some(TableTool::Paint),
        WidgetAction::Word(C::TableTool(TableTool::Paint)),
        "Click borders to give them the look of the pen",
    );
    ctx.group_footer(x - 82.0, 276.0, "Borders", false);
}

fn draw_table_layout_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    use WordCommand as C;

    let mut x = ctx.card.x + 10.0;
    let rows = [ctx.card.y + 8.0, ctx.card.y + 38.0];
    let f_reg = ctx.f_reg;
    let mut group = |ctx: &mut RibbonDrawCtx<'_>,
                     title: &str,
                     last: bool,
                     columns: Vec<(f32, Vec<SmallButton>)>| {
        let start = x;
        for (wide, buttons) in columns {
            for ((label, on, action, tip), y) in buttons.into_iter().zip(rows) {
                ctx.small_btn(x, y, wide, 24.0, label, f_reg, on, action, tip);
            }
            x += wide + 2.0;
        }
        ctx.group_footer(start, x - start, title, !last);
        x += 10.0;
    };
    let word = |c| WidgetAction::Word(c);
    let menu = |g| WidgetAction::TogglePopover(ActivePopover::Gallery(g));
    let open = |g| ctrl.active_popover == Some(ActivePopover::Gallery(g));
    let tool = |t| ctrl.table_tool == Some(t);
    group(
        ctx,
        "Table",
        false,
        vec![
            (
                66.0,
                vec![
                    (
                        "Select \u{25BE}",
                        open(Gallery::SelectInTable),
                        menu(Gallery::SelectInTable),
                        "Select a cell, column, row or the table",
                    ),
                    (
                        "Gridlines",
                        ctrl.show_gridlines,
                        word(C::ViewGridlines),
                        "Show lines that have no border as dashes",
                    ),
                ],
            ),
            (
                76.0,
                vec![(
                    "Properties...",
                    false,
                    WidgetAction::OpenForm(FormKind::TableProperties),
                    "Size, alignment, margins and alt text",
                )],
            ),
        ],
    );
    group(
        ctx,
        "Draw",
        false,
        vec![(
            76.0,
            vec![
                (
                    "Draw Table",
                    tool(TableTool::Draw),
                    word(C::TableTool(TableTool::Draw)),
                    "Draw tables and lines in them with the mouse",
                ),
                (
                    "Eraser",
                    tool(TableTool::Erase),
                    word(C::TableTool(TableTool::Erase)),
                    "Remove lines between cells",
                ),
            ],
        )],
    );
    group(
        ctx,
        "Rows & Columns",
        false,
        vec![
            (
                72.0,
                vec![
                    (
                        "+ Row Above",
                        false,
                        WidgetAction::TableInsertRowAbove,
                        "Insert Row Above",
                    ),
                    (
                        "+ Row Below",
                        false,
                        WidgetAction::TableInsertRowBelow,
                        "Insert Row Below",
                    ),
                ],
            ),
            (
                70.0,
                vec![
                    (
                        "+ Col Left",
                        false,
                        WidgetAction::TableInsertColLeft,
                        "Insert Column Left",
                    ),
                    (
                        "+ Col Right",
                        false,
                        WidgetAction::TableInsertColRight,
                        "Insert Column Right",
                    ),
                ],
            ),
            (
                62.0,
                vec![(
                    "Delete \u{25BE}",
                    open(Gallery::DeleteInTable),
                    menu(Gallery::DeleteInTable),
                    "Delete cells, columns, rows or the table",
                )],
            ),
        ],
    );
    group(
        ctx,
        "Merge",
        false,
        vec![
            (
                76.0,
                vec![
                    (
                        "Merge Cells",
                        false,
                        word(C::MergeCells),
                        "Make one cell of the selected ones",
                    ),
                    (
                        "Split Cells...",
                        false,
                        WidgetAction::OpenForm(FormKind::SplitCells),
                        "Divide the selected cells",
                    ),
                ],
            ),
            (
                66.0,
                vec![(
                    "Split Table",
                    false,
                    word(C::SplitTable),
                    "This row starts a new table",
                )],
            ),
        ],
    );
    group(
        ctx,
        "Cell Size",
        false,
        vec![
            (
                62.0,
                vec![(
                    "AutoFit \u{25BE}",
                    open(Gallery::AutoFit),
                    menu(Gallery::AutoFit),
                    "Fit columns to their contents or the page",
                )],
            ),
            (
                94.0,
                vec![
                    (
                        "Distribute Rows",
                        false,
                        word(C::DistributeRows),
                        "Make rows equally high",
                    ),
                    (
                        "Distribute Cols",
                        false,
                        word(C::DistributeColumns),
                        "Make columns equally wide",
                    ),
                ],
            ),
        ],
    );
    let align = |a, label, tip| (label, false, WidgetAction::TableSetCellVAlign(a), tip);
    group(
        ctx,
        "Alignment",
        false,
        vec![
            (
                34.0,
                vec![
                    align(CellVerticalAlign::Top, "Top", "Text at the top of the cell"),
                    (
                        "Turn",
                        false,
                        word(C::TurnCellText),
                        "Turn the text of the cells",
                    ),
                ],
            ),
            (
                34.0,
                vec![align(
                    CellVerticalAlign::Center,
                    "Mid",
                    "Text in the middle of the cell",
                )],
            ),
            (
                34.0,
                vec![align(
                    CellVerticalAlign::Bottom,
                    "Bot",
                    "Text at the bottom of the cell",
                )],
            ),
        ],
    );
    group(
        ctx,
        "Data",
        true,
        vec![
            (
                50.0,
                vec![
                    (
                        "Sort...",
                        false,
                        WidgetAction::OpenForm(FormKind::Sort),
                        "Sort the rows",
                    ),
                    (
                        "fx SUM",
                        false,
                        WidgetAction::TableInsertSumFormula,
                        "Insert =SUM(ABOVE) Table Formula Field",
                    ),
                ],
            ),
            (
                96.0,
                vec![
                    (
                        "Repeat Header",
                        false,
                        word(C::RepeatHeaderRows),
                        "Header rows show on every page",
                    ),
                    (
                        "Convert to Text",
                        false,
                        word(C::TableToText),
                        "Turn the table into paragraphs",
                    ),
                ],
            ),
        ],
    );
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

fn draw_chart_design_ribbon(ctx: &mut RibbonDrawCtx<'_>) {
    use crate::chart_edit::ChartCommand;
    use crate::forms::FormKind;

    let form = |kind| WidgetAction::Word(WordCommand::Form(kind));
    let mut x = ctx.card.x + 10.0;
    let columns = [
        [
            (
                "Chart Title \u{25BE}",
                Gallery::ChartTitle,
                "The title above",
            ),
            (
                "Axis Titles \u{25BE}",
                Gallery::ChartAxisTitles,
                "What the axes stand for",
            ),
        ],
        [
            (
                "Legend \u{25BE}",
                Gallery::ChartLegend,
                "Which colour means what",
            ),
            (
                "Data Labels \u{25BE}",
                Gallery::ChartLabels,
                "The numbers next to the columns or slices",
            ),
        ],
        [
            (
                "Axes \u{25BE}",
                Gallery::ChartAxes,
                "Shows or hides the axes",
            ),
            (
                "Gridlines \u{25BE}",
                Gallery::ChartGridlines,
                "The lines behind the chart",
            ),
        ],
    ];
    let start = x;
    for column in columns {
        for (row, (label, gallery, tip)) in column.into_iter().enumerate() {
            ctx.gallery_btn(x, row, 100.0, label, gallery, tip);
        }
        x += 104.0;
    }
    let tip = "Title, legend and labels in one step";
    ctx.gallery_btn(
        x,
        0,
        106.0,
        "Quick Layout \u{25BE}",
        Gallery::ChartLayouts,
        tip,
    );
    let tip = "Texts, axes, labels and colours in one dialog";
    ctx.row_btn(
        x,
        1,
        106.0,
        "Format Chart...",
        form(FormKind::ChartOptions),
        tip,
    );
    x += 106.0;
    ctx.group_footer(start, x - start, "Chart Layouts", true);
    x += 10.0;

    let tip = "Backgrounds and widths that go together";
    ctx.gallery_btn(
        x,
        0,
        116.0,
        "Chart Styles \u{25BE}",
        Gallery::ChartStyles,
        tip,
    );
    let tip = "Colours for all series";
    ctx.gallery_btn(
        x,
        1,
        116.0,
        "Change Colors \u{25BE}",
        Gallery::ChartColors,
        tip,
    );
    ctx.group_footer(x, 116.0, "Chart Styles", true);
    x += 126.0;

    ctx.large_btn(
        x,
        66.0,
        IconKind::Table,
        "Edit Data",
        false,
        form(FormKind::ChartData),
        "Change the numbers in a table (or double-click the chart)",
    );
    let turn = WidgetAction::Word(WordCommand::Chart(ChartCommand::SwitchTable));
    let tip = "Series become labels and labels become series";
    ctx.row_btn(x + 70.0, 0, 130.0, "Switch Row/Column", turn, tip);
    ctx.group_footer(x, 200.0, "Data", true);
    x += 210.0;

    ctx.large_btn(
        x,
        84.0,
        IconKind::Chart,
        "Change Type",
        false,
        form(FormKind::ChartType),
        "Show the same numbers as another type of chart",
    );
    ctx.group_footer(x, 84.0, "Type", false);
}

fn draw_smart_art_ribbon(ctx: &mut RibbonDrawCtx<'_>) {
    use crate::diagram_edit::DiagramCommand as Command;
    use crate::forms::FormKind;
    use kata_model::graphic::AddPlace;

    let run = |command| WidgetAction::Word(WordCommand::Diagram(command));
    let mut x = ctx.card.x + 10.0;
    let start = x;
    ctx.large_btn(
        x,
        66.0,
        IconKind::Diagram,
        "Add Shape",
        false,
        run(Command::Add(AddPlace::After)),
        "Add a shape after the chosen one",
    );
    x += 70.0;
    let tip = "Add a shape before, above or below the chosen one";
    ctx.gallery_btn(x, 0, 92.0, "Add \u{25BE}", Gallery::DiagramAdd, tip);
    let text = WidgetAction::Word(WordCommand::Form(FormKind::DiagramText));
    let tip = "Write the text of all shapes (or double-click a shape)";
    ctx.row_btn(x, 1, 92.0, "Text Pane...", text, tip);
    x += 96.0;
    let tip = "Move the chosen shape one level out";
    ctx.row_btn(x, 0, 74.0, "Promote", run(Command::Promote), tip);
    let tip = "Move the chosen shape one level in";
    ctx.row_btn(x, 1, 74.0, "Demote", run(Command::Demote), tip);
    x += 78.0;
    let tip = "Change places with the shape before it";
    ctx.row_btn(x, 0, 86.0, "Move Up", run(Command::Up), tip);
    let tip = "Change places with the shape after it";
    ctx.row_btn(x, 1, 86.0, "Move Down", run(Command::Down), tip);
    x += 90.0;
    let tip = "Turn the order of the shapes around";
    ctx.row_btn(x, 0, 96.0, "Right to Left", run(Command::TurnAround), tip);
    x += 96.0;
    ctx.group_footer(start, x - start, "Create Graphic", true);
    x += 10.0;

    let tip = "Show the same text in another way";
    ctx.gallery_btn(x, 0, 90.0, "Layouts \u{25BE}", Gallery::DiagramLayouts, tip);
    ctx.group_footer(x, 90.0, "Layouts", true);
    x += 100.0;

    let tip = "Colours for all shapes";
    ctx.gallery_btn(
        x,
        0,
        120.0,
        "Change Colors \u{25BE}",
        Gallery::DiagramColors,
        tip,
    );
    let tip = "How shapes are filled and outlined";
    ctx.gallery_btn(x, 1, 120.0, "Styles \u{25BE}", Gallery::DiagramStyles, tip);
    ctx.group_footer(x, 120.0, "SmartArt Styles", true);
    x += 130.0;

    let tip = "Back to the usual colours and style";
    ctx.row_btn(x, 0, 106.0, "Reset Graphic", run(Command::Reset), tip);
    ctx.group_footer(x, 106.0, "Reset", false);
}

/// What can be done with an embedded file or a line to sign on.
fn draw_object_group(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController, x: f32) -> f32 {
    use crate::embed_edit::ObjectCommand as Command;
    let run = |command| WidgetAction::Word(WordCommand::Object(command));
    if let Some(object) = ctrl.selected_embedded() {
        let tip = "Open what is in it (or double-click it)";
        ctx.row_btn(x, 0, 70.0, "Open", run(Command::Open), tip);
        let tip = "Save it as a file of its own";
        ctx.row_btn(x, 1, 70.0, "Save As...", run(Command::SaveAs), tip);
        let tip = "Open it in the program your system uses for such files";
        let label = "Other Program...";
        ctx.row_btn(x + 74.0, 0, 104.0, label, run(Command::OpenElsewhere), tip);
        let label = if object.as_icon {
            "Show Content"
        } else {
            "Show as Icon"
        };
        let tip = "Show what is in it, or a symbol with its name";
        ctx.row_btn(x + 74.0, 1, 104.0, label, run(Command::Icon), tip);
        ctx.group_footer(x, 178.0, "Object", true);
        return x + 188.0;
    }
    if matches!(
        ctrl.selected_graphic(),
        Some(kata_model::Graphic::Signature(_))
    ) {
        let form = WidgetAction::Word(WordCommand::Form(FormKind::Signature));
        let tip = "Change who is to sign (or double-click the line)";
        ctx.row_btn(x, 0, 74.0, "Setup...", form, tip);
        ctx.group_footer(x, 74.0, "Signature", true);
        return x + 84.0;
    }
    x
}

fn draw_picture_format_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    let object = ctrl.selected_object();
    let state = object.and_then(|o| ctrl.object_state(o));
    // `Some(None)` is "in line with text"
    let wrap = object.map(|o| match o {
        ObjectRef::Float(id) => ctrl.doc.floats.get(&id).map(|f| f.wrap_mode),
        ObjectRef::Group(group) => {
            let first = ctrl.group_members(group).into_iter().next();
            first
                .and_then(|id| ctrl.doc.floats.get(&id))
                .map(|f| f.wrap_mode)
        }
        ObjectRef::Inline { .. } => None,
    });
    let (row1, row2) = (ctx.card.y + 8.0, ctx.card.y + 38.0);
    let btn = |ctx: &mut RibbonDrawCtx<'_>, x, y, w, label: &str, on, action, tip| {
        let font = ctx.f_reg;
        ctx.small_btn(x, y, w, 24.0, label, font, on, action, tip);
    };

    let mut x = ctx.card.x + 10.0;
    let graphic = ctrl.selected_graphic();
    if graphic.is_some() {
        if ctrl.selected_chart().is_some() {
            let tip = "The colour behind the chart";
            ctx.gallery_btn(x, 0, 74.0, "Fill \u{25BE}", Gallery::Fill, tip);
            let tip = "The line around the chart";
            ctx.gallery_btn(x, 1, 74.0, "Outline \u{25BE}", Gallery::Outline, tip);
            ctx.group_footer(x, 74.0, "Styles", true);
            x += 84.0;
        }
        x = draw_object_group(ctx, ctrl, x);
    } else {
        ctx.gallery_btn(
            x,
            0,
            86.0,
            "Corrections \u{25BE}",
            Gallery::Corrections,
            "Light and sharpness",
        );
        ctx.gallery_btn(
            x,
            1,
            86.0,
            "Color \u{25BE}",
            Gallery::PictureColor,
            "Recolour, saturation, tone",
        );
        let tip = "Make it look drawn, painted or blurred";
        ctx.gallery_btn(
            x + 90.0,
            0,
            80.0,
            "Artistic \u{25BE}",
            Gallery::Artistic,
            tip,
        );
        let tip = "Let what is behind shine through";
        ctx.gallery_btn(
            x + 90.0,
            1,
            80.0,
            "Transpar. \u{25BE}",
            Gallery::Transparency,
            tip,
        );
        ctx.group_footer(x, 170.0, "Adjust", true);
        x += 180.0;
        ctx.gallery_btn(
            x,
            0,
            62.0,
            "Styles \u{25BE}",
            Gallery::PictureStyles,
            "Frames and shapes",
        );
        ctx.gallery_btn(
            x,
            1,
            62.0,
            "Border \u{25BE}",
            Gallery::Outline,
            "The line around it",
        );
        ctx.gallery_btn(
            x + 66.0,
            0,
            68.0,
            "Effects \u{25BE}",
            Gallery::Effects,
            "Shadow, glow and more",
        );
        let crop = WidgetAction::Word(WordCommand::CropTool);
        ctx.row_btn(
            x + 66.0,
            1,
            68.0,
            "Crop",
            crop,
            "Drag the black marks, then press Enter",
        );
        ctx.group_footer(x, 134.0, "Picture Styles", true);
        x += 144.0;
    }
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

    if graphic.is_some() {
        // Word does not turn these either.
        let ask = |prompt| WidgetAction::Word(WordCommand::Ask(prompt));
        let position = WidgetAction::TogglePopover(ActivePopover::Gallery(Gallery::Position));
        for (dx, y, label, action, tip) in [
            (
                0.0,
                row1,
                "Alt Text...",
                ask(crate::commands::Prompt::AltText),
                "Describe it for people who cannot see it",
            ),
            (
                0.0,
                row2,
                "Position \u{25BE}",
                position,
                "Where it is on the page",
            ),
            (
                90.0,
                row1,
                "Arrange \u{25BE}",
                WidgetAction::TogglePopover(ActivePopover::Gallery(Gallery::Arrange)),
                "Before or behind others, groups and alignment",
            ),
            (
                90.0,
                row2,
                "Delete",
                WidgetAction::ObjectDelete,
                "Delete the object",
            ),
        ] {
            btn(ctx, x + dx, y, 84.0, label, false, action, tip);
        }
        ctx.group_footer(x, 174.0, "Arrange", false);
        return;
    }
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

fn draw_equation_ribbon(ctx: &mut RibbonDrawCtx<'_>, ctrl: &AppController) {
    use kata_model::LinearFormat as Format;

    use crate::equation::Structures;

    let mut x = ctx.card.x + 10.0;
    let typing = ctrl.math_typing.clone();
    let display = ctrl.equation_is_display();
    let g0 = x;
    ctx.large_btn(
        x,
        62.0,
        IconKind::Equation,
        "Equation",
        false,
        WidgetAction::TogglePopover(ActivePopover::Gallery(Gallery::Equations)),
        "Insert a common equation, or write your own (Alt+=)",
    );
    x += 66.0;
    for (row, (label, format, tip)) in [
        (
            "Unicode",
            Format::Unicode,
            "Type equations as (a+b)/c and \\sqrt(x)",
        ),
        (
            "LaTeX",
            Format::Latex,
            "Type equations as \\frac{a+b}{c} and \\sqrt{x}",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let y = ctx.card.y + 8.0 + 30.0 * row as f32;
        let on = typing.format == format;
        let action = WidgetAction::Word(WordCommand::MathFormat(format));
        ctx.small_btn(x, y, 62.0, 24.0, label, ctx.f_reg, on, action, tip);
    }
    x += 66.0;
    ctx.gallery_btn(
        x,
        0,
        78.0,
        "Convert \u{25BE}",
        Gallery::ConvertEquation,
        "Between the usual form and a line of text",
    );
    let y = ctx.card.y + 38.0;
    ctx.small_btn(
        x,
        y,
        78.0,
        24.0,
        "Normal Text",
        ctx.f_reg,
        typing.words,
        WidgetAction::Word(WordCommand::MathWords),
        "Words instead of letters of a formula",
    );
    x += 82.0;
    ctx.gallery_btn(
        x,
        0,
        76.0,
        if display {
            "Display \u{25BE}"
        } else {
            "Inline \u{25BE}"
        },
        Gallery::EquationPlace,
        "In a line of its own or in the text, and where it is",
    );
    ctx.row_btn(
        x,
        1,
        76.0,
        "Edit LaTeX",
        WidgetAction::OpenInlineModal(InlineModalKind::Equation),
        "Change the whole equation as a line of LaTeX",
    );
    x += 82.0;
    ctx.group_footer(g0, x - g0 - 4.0, "Tools", true);
    x += 6.0;

    let g1 = x;
    for (n, sym) in [
        "\u{b1}", "\u{221e}", "=", "\u{2260}", "\u{d7}", "\u{f7}", "\u{2264}", "\u{2265}",
        "\u{3b1}", "\u{3b2}", "\u{3c0}", "\u{3b8}",
    ]
    .into_iter()
    .enumerate()
    {
        let left = x + (n % 6) as f32 * 24.0;
        let y = ctx.card.y + 8.0 + (n / 6) as f32 * 30.0;
        let action = WidgetAction::InsertSymbol(sym.to_string());
        let tip = "Insert this symbol";
        ctx.small_btn(left, y, 22.0, 24.0, sym, ctx.f_reg, false, action, tip);
    }
    x += 148.0;
    ctx.gallery_btn(
        x,
        0,
        52.0,
        "More \u{25BE}",
        Gallery::MathSymbols,
        "All symbols: Greek, operators, arrows, scripts and more",
    );
    x += 58.0;
    ctx.group_footer(g1, x - g1 - 4.0, "Symbols", true);
    x += 6.0;

    let g2 = x;
    for (n, kind) in Structures::ALL.into_iter().enumerate() {
        let short = match kind {
            Structures::LargeOperators => "Large Op. \u{25BE}",
            Structures::Limits => "Limit/Log \u{25BE}",
            Structures::Fractions => "Fraction \u{25BE}",
            Structures::Scripts => "Script \u{25BE}",
            Structures::Radicals => "Radical \u{25BE}",
            Structures::Integrals => "Integral \u{25BE}",
            Structures::Brackets => "Bracket \u{25BE}",
            Structures::Functions => "Function \u{25BE}",
            Structures::Accents => "Accent \u{25BE}",
            Structures::Operators => "Operator \u{25BE}",
            Structures::Matrices => "Matrix \u{25BE}",
        };
        let left = x + (n / 2) as f32 * 82.0;
        ctx.gallery_btn(
            left,
            n % 2,
            80.0,
            short,
            Gallery::Structure(kind),
            kind.name(),
        );
    }
    x += 492.0;
    ctx.group_footer(g2, x - g2 - 4.0, "Structures", false);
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
            crate::gallery::draw(&mut paint, ctrl, gallery, ctrl.gallery_x, top_y);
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
                    ..Watermark::default()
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
                    WidgetAction::OpenForm(FormKind::Borders(Target::Selection)),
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
