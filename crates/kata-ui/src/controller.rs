use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use accesskit::{
    Node as A11yNode, NodeId as A11yNodeId, Role, Toggled, TreeId, TreeInfo, TreeUpdate,
};
use kata_io::{ClipboardBundle, PasteMode};
use kata_layout::{FontDatabase, LayoutEngine, LayoutSnapshot};
use kata_model::{
    Alignment, Block, CoalesceKey, Comment, DocOp, DocPos, Document, InlineKind, LineSpacing,
    MarkupDisplayMode, ResolvedRunProps, RunProps, Selection, TabAlignment, TabLeader, TabStop,
    Table, ToggleProp, Transaction, UnderlineStyle,
};
use kata_primitives::{Line240, NodeId, PointTwip, Twip};
use kata_render::{CpuPageRenderer, RgbaImage};
use kata_review::{DocumentStats, SearchMatch, SpellChecker, SpellIssue, compute_stats};
use taffy::prelude::*;

use crate::file_panel::{BrowserRequest, FileBrowserState};
use crate::object_geometry::{ObjectDrag, ObjectRef};
use crate::overlays::{
    ContextMenuState, ModalDialogKind, SpellMenuTarget, filtered_palette_commands,
};
use crate::text_field::FieldId;
use crate::theme::WordPalette;
use crate::widgets::{
    ActivePopover, BackstageSection, InlineModalKind, RIBBON_TOTAL_H, RULER_H, STATUS_BAR_H,
    WidgetAction, build_word_ui_frame,
};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum UiTheme {
    #[default]
    Light,
    Dark,
    DarkPage,
    HighContrast,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum RibbonTab {
    File,
    #[default]
    Home,
    Insert,
    Design,
    Layout,
    References,
    Mailings,
    Review,
    View,
    // Contextual Tabs (`TC-UI-005`)
    TableDesign,
    TableLayout,
    PictureFormat,
    HeaderFooter,
    Equation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RibbonState {
    pub active_tab: RibbonTab,
    pub contextual_tabs: Vec<RibbonTab>,
    pub is_bold: bool,
    pub is_italic: bool,
    pub is_underline: bool,
    pub active_style: String,
    pub alignment: Alignment,
    pub track_changes: bool,
    pub markup_mode: MarkupDisplayMode,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavigationHeading {
    pub paragraph: NodeId,
    pub level: u8,
    pub title: String,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ViewMode {
    #[default]
    PrintLayout,
    Draft,
    WebLayout,
    FocusMode,
}

#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum DragMode {
    #[default]
    None,
    SelectText,
    RulerFirstLine {
        last_x: f32,
    },
    RulerLeftIndent {
        last_x: f32,
    },
    Scrollbar {
        canvas_top: f32,
    },
    ZoomSlider {
        slider_x: f32,
    },
    /// Selecting text in a field.
    Field(FieldId),
    /// The scroll bar of the file browser.
    FileList {
        top: f32,
        height: f32,
    },
    /// Moving, resizing or turning a picture or text box.
    Object(ObjectDrag),
    TableResizeCol {
        table_id: NodeId,
        col_idx: usize,
        last_x: f32,
    },
    TableResizeRow {
        table_id: NodeId,
        row_idx: usize,
        last_y: f32,
    },
    TableResizeCorner {
        table_id: NodeId,
        last_x: f32,
        last_y: f32,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FormatPainterState {
    #[default]
    Inactive,
    Single(RunProps),
    Sticky(RunProps),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingConfirmAction {
    CloseWindow,
    NewTemplate(crate::templates::StarterTemplate),
    Open(PathBuf),
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}

impl Modifiers {
    pub fn primary(self) -> bool {
        self.ctrl || self.meta
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum UiKey {
    Char(char),
    Enter,
    Backspace,
    Delete,
    Tab,
    Space,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Escape,
    /// F1 to F11.
    F(u8),
    F12,
    AltOnly,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RibbonCommand {
    ToggleBold,
    ToggleItalic,
    ToggleUnderline,
    Align(Alignment),
    LineSpacing(LineSpacing),
    ApplyStyle(String),
    ClearDirectCharFormat,
    ClearDirectParaFormat,
    InsertPageBreak,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste(PasteMode),
    SelectAll,
    ToggleFormattingMarks,
    SetZoom(u16),
    SetTheme(UiTheme),
    SetViewMode(ViewMode),
    SelectTab(RibbonTab),
    InsertTable { rows: usize, cols: usize },
    ToggleBullets,
    ToggleNumbering,
    ToggleTrackChanges,
    SetMarkupMode(MarkupDisplayMode),
    AcceptAllChanges,
    RejectAllChanges,
    AddComment { author: String, text: String },
    SelectFloat(Option<u32>),
    EditHeaderFooter(bool),
    ToggleNavigationPane,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UiEvent {
    TextInput {
        text: String,
        timestamp_ms: u64,
    },
    KeyDown {
        key: UiKey,
        mods: Modifiers,
        timestamp_ms: u64,
    },
    ImePreedit(String),
    ImeCommit {
        text: String,
        timestamp_ms: u64,
    },
    PointerDown {
        x: f32,
        y: f32,
        clicks: u8,
        mods: Modifiers,
    },
    PointerMove {
        x: f32,
        y: f32,
    },
    /// Shift/Ctrl pressed or released, possibly in the middle of a drag.
    ModifiersChanged(Modifiers),
    PointerUp {
        x: f32,
        y: f32,
    },
    ContextMenu {
        x: f32,
        y: f32,
    },
    ZoomWheel {
        delta: f32,
    },
    TickBlink,
    RulerDragFirstLineIndent {
        delta: Twip,
        timestamp_ms: u64,
    },
    RulerAddTabStop {
        position: Twip,
        alignment: TabAlignment,
    },
    RibbonAction(RibbonCommand),
    Scroll {
        delta_y: f32,
    },
    Resize {
        width: u32,
        height: u32,
    },
}

enum PasteSource {
    Bundle(ClipboardBundle),
    Picture(Vec<u8>),
    Nothing,
}

#[derive(Clone, Debug)]
pub(crate) struct FontDownloadResult {
    pub id: String,
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    pub result: Result<Vec<u8>, String>,
}

/// Pure-Rust Word-grade application controller (100% headlessly drivable for E2E UI tests).
pub struct AppController {
    pub doc: Document,
    pub layout_engine: LayoutEngine,
    pub layout: LayoutSnapshot,
    pub theme: UiTheme,
    pub view_mode: ViewMode,
    pub zoom_percent: u16,
    pub show_formatting_marks: bool,
    pub ime_preedit: Option<String>,
    pub preferred_caret_x: Option<Twip>,
    pub clipboard: Option<ClipboardBundle>,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub scroll_y_px: f32,
    pub stats: DocumentStats,
    pub dirty_since_save: bool,
    /// Table as it was before the running border drag.
    pub(crate) table_before_drag: Option<Table>,
    /// Counts how often a different document was opened, so that recovery starts over with it.
    pub document_generation: u64,
    pub active_tab: RibbonTab,
    pub selected_float: Option<u32>,
    pub held_modifiers: Modifiers,
    /// Off for headless controllers so that tests neither read nor overwrite the user's clipboard.
    pub use_system_clipboard: bool,
    pub editing_header_footer: bool,
    /// The page on which a header or footer is being edited.
    pub margin_page: Option<usize>,
    /// F8: moving the cursor extends the selection.
    pub extending: bool,
    /// What F4 does again.
    pub(crate) last_edit: Option<WidgetAction>,
    /// Only the real window opens links in the browser.
    pub may_start_programs: bool,
    pub(crate) edits_made: u64,
    /// Where the document was edited last, the latest at the end.
    pub(crate) edit_places: Vec<DocPos>,
    /// Pieces cut one after another, to be inserted together.
    pub(crate) spike: Vec<ClipboardBundle>,
    /// First entry shown in the open menu, command list or dialog, see [`Self::popup_list`].
    pub menu_scroll: usize,
    pub show_navigation_pane: bool,
    pub show_ruler: bool,
    pub show_comments_pane: bool,
    pub autocorrect_enabled: bool,
    pub locale: crate::i18n::Locale,
    pub current_file: Option<PathBuf>,
    /// Where a document that was converted from another format would be saved.
    pub suggested_file: Option<PathBuf>,
    /// A protected file whose password is asked for.
    pub locked_file: Option<crate::files::LockedFile>,
    /// The folder that was used last, where the next file is looked for.
    pub last_folder: Option<PathBuf>,
    /// Why something did not work, for [`ModalDialogKind::Problem`].
    pub problem: String,
    /// The Print page, while it is open.
    pub print: Option<Box<crate::print_panel::PrintPanel>>,
    pub(crate) print_tx: Sender<crate::print_panel::PrintNews>,
    pub(crate) print_rx: Receiver<crate::print_panel::PrintNews>,
    /// Clicks in quick succession at one place, for double clicks.
    pub(crate) clicks: u8,
    /// Turning of the mouse wheel that did not move a list by a whole row yet.
    pub(crate) wheel_rest: f32,
    /// The printer that was used last.
    pub(crate) last_printer: Option<String>,
    pub backstage_open: bool,
    pub backstage_section: BackstageSection,
    pub active_popover: Option<ActivePopover>,
    pub inline_modal: Option<InlineModalKind>,
    pub inline_modal_text: String,
    pub find_open: bool,
    pub find_replace_mode: bool,
    pub find_focus_replace: bool,
    pub find_query: String,
    pub replace_query: String,
    pub find_match_case: bool,
    pub find_wildcards: bool,
    pub find_matches: Vec<SearchMatch>,
    pub find_active_idx: usize,
    pub spellcheck_enabled: bool,
    pub spell_checker: SpellChecker,
    pub spell_issues: Vec<SpellIssue>,
    pub pending_run_props: Option<RunProps>,
    pub hover_pos: (f32, f32),
    pub drag_mode: DragMode,
    pub caret_visible: bool,
    pub status_message: Option<String>,
    pub context_menu: Option<ContextMenuState>,
    pub show_mini_toolbar: bool,
    pub mini_toolbar_pos: (f32, f32),
    pub command_palette_open: bool,
    pub command_palette_query: String,
    pub command_palette_idx: usize,
    pub keytips_active: bool,
    pub modal_dialog: Option<ModalDialogKind>,
    pub mail_merge_records: Vec<kata_io::MergeRecord>,
    pub mail_merge_index: usize,
    pub mail_merge_preview: bool,
    pub file_browser: Option<FileBrowserState>,
    pub format_painter: FormatPainterState,
    pub dialog_text_input: String,
    pub tabs_pos_twips: i32,
    pub tabs_align: TabAlignment,
    pub tabs_leader: TabLeader,
    pub border_dialog_style: kata_model::BorderStyle,
    pub border_dialog_color: kata_primitives::Color,
    pub style_editor_target: String,
    pub watermark_diagonal: bool,
    pub pending_confirm: Option<PendingConfirmAction>,
    pub should_exit: bool,
    pub editing_equation: bool,
    pub(crate) font_tx: Sender<FontDownloadResult>,
    pub(crate) font_rx: Receiver<FontDownloadResult>,
    pub fonts_downloading: BTreeSet<String>,
    pub font_manager_filter: u8,
}

impl AppController {
    pub const RIBBON_H: f32 = RIBBON_TOTAL_H;
    pub const RULER_H: f32 = RULER_H;
    pub const STATUS_H: f32 = STATUS_BAR_H;
    pub const PAGE_GAP_PX: f32 = 24.0;

    pub fn new(mut doc: Document, layout_engine: LayoutEngine) -> Self {
        doc.journal.drain();
        let mut engine = layout_engine;
        let layout = engine
            .layout_incremental(&doc)
            .expect("initial layout must succeed");
        let stats = compute_stats(&doc);
        let spell_checker = SpellChecker::default();
        let spell_issues = spell_checker.check_document_fast(&doc, None);
        let (font_tx, font_rx) = mpsc::channel();
        let (print_tx, print_rx) = mpsc::channel();
        Self {
            doc,
            layout_engine: engine,
            layout,
            theme: UiTheme::Light,
            view_mode: ViewMode::PrintLayout,
            zoom_percent: 100,
            show_formatting_marks: false,
            ime_preedit: None,
            preferred_caret_x: None,
            clipboard: None,
            viewport_width: 1200,
            viewport_height: 800,
            scroll_y_px: 0.0,
            stats,
            dirty_since_save: false,
            table_before_drag: None,
            document_generation: 0,
            active_tab: RibbonTab::Home,
            selected_float: None,
            held_modifiers: Modifiers::default(),
            use_system_clipboard: true,
            editing_header_footer: false,
            margin_page: None,
            extending: false,
            last_edit: None,
            may_start_programs: false,
            edits_made: 0,
            edit_places: Vec::new(),
            spike: Vec::new(),
            menu_scroll: 0,
            show_navigation_pane: false,
            show_ruler: true,
            show_comments_pane: false,
            autocorrect_enabled: true,
            locale: crate::i18n::Locale::EnUs,
            current_file: None,
            suggested_file: None,
            locked_file: None,
            last_folder: None,
            problem: String::new(),
            print: None,
            print_tx,
            print_rx,
            clicks: 0,
            wheel_rest: 0.0,
            last_printer: None,
            backstage_open: false,
            backstage_section: BackstageSection::New,
            active_popover: None,
            inline_modal: None,
            inline_modal_text: String::new(),
            find_open: false,
            find_replace_mode: false,
            find_focus_replace: false,
            find_query: String::new(),
            replace_query: String::new(),
            find_match_case: false,
            find_wildcards: false,
            find_matches: Vec::new(),
            find_active_idx: 0,
            spellcheck_enabled: true,
            spell_checker,
            spell_issues,
            pending_run_props: None,
            hover_pos: (-1.0, -1.0),
            drag_mode: DragMode::None,
            caret_visible: true,
            status_message: None,
            context_menu: None,
            show_mini_toolbar: false,
            mini_toolbar_pos: (0.0, 0.0),
            command_palette_open: false,
            command_palette_query: String::new(),
            command_palette_idx: 0,
            keytips_active: false,
            modal_dialog: None,
            mail_merge_records: Vec::new(),
            mail_merge_index: 0,
            mail_merge_preview: false,
            file_browser: None,
            format_painter: FormatPainterState::Inactive,
            dialog_text_input: String::new(),
            tabs_pos_twips: 1440,
            tabs_align: TabAlignment::Left,
            tabs_leader: TabLeader::None,
            border_dialog_style: kata_model::BorderStyle::Single,
            border_dialog_color: kata_primitives::Color::rgb(0x20, 0x20, 0x20),
            style_editor_target: "Heading1".to_string(),
            watermark_diagonal: true,
            pending_confirm: None,
            should_exit: false,
            editing_equation: false,
            font_tx,
            font_rx,
            fonts_downloading: BTreeSet::new(),
            font_manager_filter: 0,
        }
    }

    pub fn display_document_title(&self) -> String {
        let name = self.document_name();
        if self.dirty_since_save {
            format!("{name} • Modified")
        } else {
            name
        }
    }

    pub(crate) fn document_name(&self) -> String {
        let path = self.document_path();
        let name = path.and_then(|p| p.file_name()).and_then(|s| s.to_str());
        name.unwrap_or("Document1.docx").to_string()
    }

    /// Returns the effective resolved run formatting at the current caret (including pending typing toggles).
    pub fn active_resolved_run_props(&self) -> ResolvedRunProps {
        let head = self.doc.selection.head;
        let mut rpr = self
            .doc
            .paragraph(head.paragraph)
            .map(|p| p.run_props_at(head.byte_offset))
            .unwrap_or_default();
        if let Some(pending) = &self.pending_run_props {
            rpr.apply_delta(pending);
        }
        self.doc
            .resolve_run_props(head.paragraph, &rpr)
            .unwrap_or_else(|| {
                self.doc
                    .resolve_run_props(self.doc.first_paragraph_id(), &RunProps::default())
                    .expect("default paragraph must resolve")
            })
    }

    /// Computes live Ribbon state & contextual tabs synchronized to caret/selection context (`TC-UI-005`).
    pub fn ribbon_state(&self) -> RibbonState {
        let head = self.doc.selection.head;
        let mut contextual_tabs = Vec::new();
        if self.find_containing_table(head.paragraph).is_some() {
            contextual_tabs.push(RibbonTab::TableDesign);
            contextual_tabs.push(RibbonTab::TableLayout);
        }
        if self.selected_object().is_some() {
            contextual_tabs.push(RibbonTab::PictureFormat);
        }
        if self.editing_header_footer {
            contextual_tabs.push(RibbonTab::HeaderFooter);
        }
        if self.editing_equation {
            contextual_tabs.push(RibbonTab::Equation);
        }

        let resolved_rpr = self.active_resolved_run_props();
        let resolved_ppr = self.doc.resolve_paragraph_props(head.paragraph);

        RibbonState {
            active_tab: self.active_tab,
            contextual_tabs,
            is_bold: resolved_rpr.bold,
            is_italic: resolved_rpr.italic,
            is_underline: resolved_rpr.underline != UnderlineStyle::None,
            active_style: resolved_ppr
                .as_ref()
                .map_or_else(|| "Normal".to_string(), |p| p.style_id.clone()),
            alignment: resolved_ppr.map_or(Alignment::Left, |p| p.alignment),
            track_changes: self.doc.track_changes,
            markup_mode: self.doc.markup_mode,
        }
    }

    /// Returns headings outline for the Navigation Pane.
    pub fn navigation_headings(&self) -> Vec<NavigationHeading> {
        let mut out = Vec::new();
        for pid in self.doc.ordered_paragraph_ids() {
            if let Some(rp) = self.doc.resolve_paragraph_props(pid)
                && let Some(level) = rp.outline_level
                && let Some(p) = self.doc.paragraph(pid)
            {
                out.push(NavigationHeading {
                    paragraph: pid,
                    level,
                    title: p.plain_text(),
                });
            }
        }
        out
    }

    /// Finds `(table_id, row_idx, cell_idx)` if `para_id` resides inside a table cell.
    pub fn find_containing_table(&self, para_id: NodeId) -> Option<(NodeId, usize, usize)> {
        for (&tid, tbl) in &self.doc.tables {
            for (ri, row) in tbl.rows.iter().enumerate() {
                for (ci, cell) in row.cells.iter().enumerate() {
                    if cell.blocks.contains(&Block::Paragraph(para_id)) {
                        return Some((tid, ri, ci));
                    }
                }
            }
        }
        None
    }

    pub fn new_blank_deterministic() -> Self {
        Self {
            use_system_clipboard: false,
            ..Self::new(Document::new_empty(), LayoutEngine::deterministic())
        }
    }

    pub fn fonts(&self) -> &FontDatabase {
        self.layout_engine.fonts()
    }

    pub fn effective_dpi(&self) -> f32 {
        96.0 * (f32::from(self.zoom_percent.clamp(10, 500)) / 100.0)
    }

    pub fn relayout(&mut self) {
        if let Ok(snap) = self.layout_engine.layout_incremental(&self.doc) {
            self.layout = snap;
            self.doc.clear_dirty_paragraphs();
        }
        self.stats = compute_stats(&self.doc);
        if self.spellcheck_enabled {
            let caret = self.doc.selection.is_collapsed().then_some((
                self.doc.selection.head.paragraph,
                self.doc.selection.head.byte_offset,
            ));
            self.spell_issues = self.spell_checker.check_document_fast(&self.doc, caret);
        }
        self.clamp_scroll();
    }

    pub(crate) fn store_clipboard(&mut self, bundle: ClipboardBundle) {
        if self.use_system_clipboard {
            let _ = kata_io::write_system_clipboard(&bundle);
        }
        self.clipboard = Some(bundle);
    }

    /// Chooses between Kata's own rich copy and whatever another application copied since.
    fn paste_source(&self) -> PasteSource {
        let own = self.clipboard.clone();
        if self.use_system_clipboard {
            let external = kata_io::read_system_clipboard()
                .ok()
                .filter(|b| !b.plain_text.is_empty());
            if let Some(external) = external {
                let same = own
                    .as_ref()
                    .is_some_and(|o| o.plain_text.replace("\r\n", "\n") == external.plain_text);
                if !same {
                    return PasteSource::Bundle(external);
                }
            } else if let Some(png) = kata_io::clipboard::read_system_clipboard_picture() {
                // Kata itself only ever writes text, so a picture there comes from elsewhere.
                return PasteSource::Picture(png);
            }
        }
        own.map_or(PasteSource::Nothing, PasteSource::Bundle)
    }

    pub(crate) fn paste_bundle(&mut self, bundle: &ClipboardBundle, mode: PasteMode) {
        let sel_before = self.doc.selection;
        let (mut ops, target_para, insert_off) = self.delete_selection_ops(sel_before);
        let paste_ops = bundle.to_paste_ops(&self.doc, target_para, insert_off, mode);
        if paste_ops.is_empty() {
            return;
        }
        let added = ClipboardBundle::pasted_len(&paste_ops);
        ops.extend(paste_ops);
        let next_sel = Selection::caret(DocPos::body(target_para, insert_off + added));
        self.commit_tx(Transaction::new("Paste", ops).with_selections(sel_before, next_sel));
    }

    pub(crate) fn commit_tx(&mut self, mut tx: Transaction) {
        tx.date = crate::commands::now();
        if self.doc.apply(tx).is_ok() {
            self.edited();
            self.remember_place();
            self.ensure_caret_visible();
        }
    }

    /// To be called after every change to the document other than undo.
    pub(crate) fn edited(&mut self) {
        self.edits_made += 1;
        self.extending = false;
        self.dirty_since_save = true;
        self.relayout();
    }

    pub fn clamp_scroll(&mut self) {
        let dpi = self.effective_dpi();
        let mut total = Self::PAGE_GAP_PX;
        for p in &self.layout.pages {
            total += p.height.to_px_f32(dpi) + Self::PAGE_GAP_PX;
        }
        let ribbon_h = if self.view_mode == ViewMode::FocusMode {
            crate::widgets::TITLE_BAR_H
        } else {
            Self::RIBBON_H
        };
        let ruler_h = if self.show_ruler && self.view_mode != ViewMode::FocusMode {
            Self::RULER_H
        } else {
            0.0
        };
        let canvas_h =
            ((self.viewport_height as f32) - ribbon_h - ruler_h - Self::STATUS_H).max(80.0);
        let max_scroll = (total - canvas_h).max(0.0);
        self.scroll_y_px = self.scroll_y_px.clamp(0.0, max_scroll);
    }

    pub fn ensure_caret_visible(&mut self) {
        let Some((c_page, c_rect)) = self.caret_place(self.doc.selection.head) else {
            return;
        };
        let dpi = self.effective_dpi();
        let mut y_acc = Self::PAGE_GAP_PX;
        for page in &self.layout.pages {
            if page.page_index == c_page {
                let caret_top = y_acc + c_rect.y.to_px_f32(dpi);
                let caret_bot = caret_top + c_rect.height.to_px_f32(dpi);
                let ribbon_h = if self.view_mode == ViewMode::FocusMode {
                    crate::widgets::TITLE_BAR_H
                } else {
                    Self::RIBBON_H
                };
                let ruler_h = if self.show_ruler && self.view_mode != ViewMode::FocusMode {
                    Self::RULER_H
                } else {
                    0.0
                };
                let canvas_h =
                    ((self.viewport_height as f32) - ribbon_h - ruler_h - Self::STATUS_H).max(80.0);
                if caret_top < self.scroll_y_px + 24.0 {
                    self.scroll_y_px = (caret_top - 48.0).max(0.0);
                } else if caret_bot > self.scroll_y_px + canvas_h - 24.0 {
                    self.scroll_y_px = (caret_bot - canvas_h + 48.0).max(0.0);
                }
                self.clamp_scroll();
                break;
            }
            y_acc += page.height.to_px_f32(dpi) + Self::PAGE_GAP_PX;
        }
    }

    pub(crate) fn update_scroll_from_pointer_y(&mut self, py: f32, canvas_top: f32) {
        let canvas_h = ((self.viewport_height as f32) - canvas_top - Self::STATUS_H).max(40.0);
        let dpi = self.effective_dpi();
        let mut total = Self::PAGE_GAP_PX;
        for p in &self.layout.pages {
            total += p.height.to_px_f32(dpi) + Self::PAGE_GAP_PX;
        }
        let max_scroll = (total - canvas_h).max(0.0);
        let frac = ((py - canvas_top) / canvas_h).clamp(0.0, 1.0);
        self.scroll_y_px = frac * max_scroll;
    }

    pub(crate) fn update_zoom_from_slider_x(&mut self, px: f32, slider_x: f32) {
        let frac = ((px - slider_x) / 96.0).clamp(0.0, 1.0);
        self.zoom_percent = (50.0 + frac * 200.0).round() as u16;
        self.clamp_scroll();
    }

    pub fn drain_wal_records(&mut self) -> Vec<(Vec<DocOp>, Selection)> {
        self.doc.journal.drain()
    }

    /// Switches to another document.
    pub(crate) fn replace_document(&mut self, doc: Document) {
        self.doc = doc;
        self.doc.journal.drain();
        self.document_generation += 1;
        self.selected_float = None;
        self.drag_mode = DragMode::None;
        self.table_before_drag = None;
        self.editing_header_footer = false;
        self.margin_page = None;
        self.extending = false;
        self.last_edit = None;
    }

    /// Shows unsaved work that was rescued after a crash.
    pub fn restore_recovered(&mut self, doc: Document, original: Option<std::path::PathBuf>) {
        let name = original.as_ref().and_then(|p| p.file_name()).map_or_else(
            || "a new document".into(),
            |n| n.to_string_lossy().into_owned(),
        );
        self.replace_document(doc);
        self.current_file = original;
        self.suggested_file = None;
        self.dirty_since_save = true;
        self.relayout();
        self.status_message = Some(format!(
            "Recovered unsaved changes to {name}. Save to keep them."
        ));
    }

    /// Changes a table's settings as one undoable step.
    pub(crate) fn edit_table(
        &mut self,
        label: &str,
        table_id: NodeId,
        edit: impl FnOnce(&mut Table),
    ) -> bool {
        let Some(before) = self.doc.tables.get(&table_id) else {
            return false;
        };
        let mut table = before.clone();
        edit(&mut table);
        if table == *before {
            return false;
        }
        // The change may be far away from the caret; do not scroll to it.
        let scroll = self.scroll_y_px;
        self.commit_tx(Transaction::new(
            label,
            vec![DocOp::ReplaceTable {
                table_id,
                table,
                upsert_paragraphs: Vec::new(),
                remove_paragraphs: Vec::new(),
            }],
        ));
        self.scroll_y_px = scroll;
        self.clamp_scroll();
        true
    }

    fn is_table_drag(&self) -> bool {
        matches!(
            self.drag_mode,
            DragMode::TableResizeCol { .. }
                | DragMode::TableResizeRow { .. }
                | DragMode::TableResizeCorner { .. }
        )
    }

    /// Ends a border drag. The live preview changed the table directly; it is put back and then
    /// changed again as a single undoable step, unless the drag was cancelled.
    fn finish_table_drag(&mut self, keep: bool) {
        let Some(before) = self.table_before_drag.take() else {
            return;
        };
        let id = before.id;
        let Some(after) = self.doc.tables.insert(id, before) else {
            self.doc.tables.remove(&id);
            return;
        };
        self.doc.mark_all_dirty();
        if !keep || !self.edit_table("Resize Table", id, |t| *t = after) {
            self.relayout();
        }
    }

    fn remember_table_before_drag(&mut self, table_id: NodeId) {
        if self.table_before_drag.is_none() {
            self.table_before_drag = self.doc.tables.get(&table_id).cloned();
        }
    }

    /// Recomputes fields as one undoable step and returns how many there are.
    pub(crate) fn refresh_fields(&mut self) -> usize {
        let mut updated = self.doc.clone();
        let count = kata_review::update_document_fields(&mut updated);
        let count = count + self.update_outside_fields(&mut updated);
        let newer = updated.clone();
        let mut ops: Vec<DocOp> = updated
            .paragraphs
            .into_iter()
            .filter(|(id, p)| {
                self.doc
                    .paragraph(*id)
                    .is_some_and(|old| old.runs != p.runs)
            })
            .map(|(para, p)| DocOp::ReplaceRuns { para, runs: p.runs })
            .collect();
        let (lists, contents) = self.contents_ops(&newer);
        ops.extend(contents);
        if ops.is_empty() {
            self.relayout();
        } else {
            let sel = self.doc.selection;
            self.commit_with_pages("Update Fields", ops);
            self.keep_selection_valid(sel);
        }
        count + lists
    }

    /// Computes chrome layout rects via `taffy` Flexbox so UI chrome adapts cleanly to any window size.
    pub fn compute_chrome_rects(
        &self,
    ) -> (taffy::Layout, taffy::Layout, taffy::Layout, taffy::Layout) {
        let mut tree: TaffyTree<()> = TaffyTree::new();
        let ribbon = tree
            .new_leaf(Style {
                size: Size {
                    width: percent(1.0),
                    height: length(Self::RIBBON_H),
                },
                flex_shrink: 0.0,
                ..Style::DEFAULT
            })
            .unwrap();
        let ruler = tree
            .new_leaf(Style {
                size: Size {
                    width: percent(1.0),
                    height: length(Self::RULER_H),
                },
                flex_shrink: 0.0,
                ..Style::DEFAULT
            })
            .unwrap();
        let canvas = tree
            .new_leaf(Style {
                flex_grow: 1.0,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                ..Style::DEFAULT
            })
            .unwrap();
        let status = tree
            .new_leaf(Style {
                size: Size {
                    width: percent(1.0),
                    height: length(Self::STATUS_H),
                },
                flex_shrink: 0.0,
                ..Style::DEFAULT
            })
            .unwrap();
        let root = tree
            .new_with_children(
                Style {
                    display: Display::Flex,
                    flex_direction: FlexDirection::Column,
                    size: Size {
                        width: length(self.viewport_width as f32),
                        height: length(self.viewport_height as f32),
                    },
                    ..Style::DEFAULT
                },
                &[ribbon, ruler, canvas, status],
            )
            .unwrap();
        tree.compute_layout(
            root,
            Size {
                width: AvailableSpace::Definite(self.viewport_width as f32),
                height: AvailableSpace::Definite(self.viewport_height as f32),
            },
        )
        .unwrap();
        (
            *tree.layout(ribbon).unwrap(),
            *tree.layout(ruler).unwrap(),
            *tree.layout(canvas).unwrap(),
            *tree.layout(status).unwrap(),
        )
    }

    pub fn handle_event(&mut self, event: UiEvent) {
        match event {
            UiEvent::Resize { width, height } => {
                self.viewport_width = width.max(320);
                self.viewport_height = height.max(240);
                self.clamp_scroll();
            }
            UiEvent::Scroll { delta_y } => self.scroll(delta_y),
            UiEvent::ZoomWheel { delta } if self.popup_open() => self.scroll(delta),
            UiEvent::ZoomWheel { delta } => {
                let step = if delta > 0.0 { 10 } else { -10 };
                let next = (i32::from(self.zoom_percent) + step).clamp(50, 250) as u16;
                self.zoom_percent = next;
                self.clamp_scroll();
            }
            UiEvent::TickBlink => {
                self.caret_visible = !self.caret_visible;
            }
            UiEvent::ImePreedit(s) => {
                // TC-UI-002: Preedit NEVER mutates Document or UndoStack!
                if s.is_empty() {
                    self.ime_preedit = None;
                } else {
                    self.ime_preedit = Some(s);
                }
            }
            UiEvent::ImeCommit { text, timestamp_ms } => {
                self.ime_preedit = None;
                if !text.is_empty() {
                    self.route_text_input(&text, timestamp_ms, false);
                }
            }
            UiEvent::TextInput { text, timestamp_ms } => {
                self.caret_visible = true;
                if !text.is_empty() {
                    let coalesce = text.chars().all(|c| !c.is_whitespace());
                    self.route_text_input(&text, timestamp_ms, coalesce);
                }
            }
            UiEvent::KeyDown {
                key,
                mods,
                timestamp_ms,
            } => {
                self.caret_visible = true;
                self.handle_key_down(key, mods, timestamp_ms);
            }
            UiEvent::PointerDown { x, y, clicks, mods } => {
                self.caret_visible = true;
                self.hover_pos = (x, y);
                self.held_modifiers = mods;
                self.handle_pointer_down(x, y, clicks, mods);
            }
            UiEvent::ModifiersChanged(mods) => {
                self.held_modifiers = mods;
                let (x, y) = self.hover_pos;
                self.update_object_drag(x, y);
            }
            UiEvent::PointerMove { x, y } => {
                self.hover_pos = (x, y);
                self.handle_pointer_move(x, y);
            }
            UiEvent::PointerUp { x, y } => {
                self.finish_object_drag(x, y);
                self.finish_table_drag(true);
                let was_selecting = self.drag_mode == DragMode::SelectText;
                self.drag_mode = DragMode::None;
                if was_selecting && !self.doc.selection.is_collapsed() {
                    if self.apply_format_painter_if_active() {
                        return;
                    }
                    self.show_mini_toolbar = true;
                    self.mini_toolbar_pos = (x, y);
                }
            }
            UiEvent::ContextMenu { x, y } => {
                self.handle_context_menu(x, y);
            }
            UiEvent::RulerDragFirstLineIndent {
                delta,
                timestamp_ms,
            } => {
                let para = self.doc.selection.head.paragraph;
                if let Some(p) = self.doc.paragraph(para) {
                    let mut props = p.props.clone();
                    let cur = props.first_line_indent.unwrap_or(Twip::ZERO);
                    props.first_line_indent = Some(cur + delta);
                    let tx = Transaction::new(
                        "Ruler First-Line Indent",
                        vec![DocOp::SetParagraphProps { para, props }],
                    )
                    .with_coalesce(CoalesceKey::RulerDrag { para }, timestamp_ms);
                    self.commit_tx(tx);
                }
            }
            UiEvent::RulerAddTabStop {
                position,
                alignment,
            } => {
                let para = self.doc.selection.head.paragraph;
                if let Some(p) = self.doc.paragraph(para) {
                    let mut props = p.props.clone();
                    props.tabs.push(TabStop {
                        position,
                        alignment,
                        leader: TabLeader::None,
                    });
                    let tx = Transaction::new(
                        "Add Tab Stop",
                        vec![DocOp::SetParagraphProps { para, props }],
                    );
                    self.commit_tx(tx);
                }
            }
            UiEvent::RibbonAction(cmd) => self.handle_ribbon_command(cmd),
        }
    }

    pub(crate) fn route_text_input(&mut self, text: &str, timestamp_ms: u64, coalesce: bool) {
        self.context_menu = None;
        self.show_mini_toolbar = false;
        self.keytips_active = false;
        let rows = self.browser_rows();
        if let Some(browser) = &mut self.file_browser {
            browser.type_text(text, timestamp_ms, rows);
            return;
        }
        if self.command_palette_open {
            self.command_palette_query.push_str(text);
            self.command_palette_idx = 0;
            self.menu_scroll = 0;
            return;
        }
        if let Some(dlg) = self.modal_dialog {
            if matches!(
                dlg,
                ModalDialogKind::GoTo
                    | ModalDialogKind::Bookmark
                    | ModalDialogKind::CustomWatermark
                    | ModalDialogKind::FilePassword
            ) {
                self.dialog_text_input.push_str(text);
            }
            return;
        }
        if self.backstage_open {
            if let Some(panel) = &mut self.print {
                panel.message = None;
                if let Some((_, field)) = panel.active_field() {
                    field.insert(text);
                }
                panel.turn(0);
            } else {
                self.press_file_menu_letter(text);
            }
            return;
        }
        if self.inline_modal.is_some() {
            self.inline_modal_text.push_str(text);
            return;
        }
        if self.find_open {
            if self.find_focus_replace {
                self.replace_query.push_str(text);
            } else {
                self.find_query.push_str(text);
                self.refresh_find_matches();
            }
            return;
        }
        self.insert_text_at_selection(text, timestamp_ms, coalesce);
        if !text.is_ascii() {
            self.maybe_auto_download_missing_scripts();
        }
    }

    fn handle_key_down(&mut self, key: UiKey, mods: Modifiers, timestamp_ms: u64) {
        if matches!(self.drag_mode, DragMode::Object(_)) {
            // Editing underneath a running drag would pull the object away from it.
            if key == UiKey::Escape {
                self.cancel_object_drag();
            }
            return;
        }
        if self.is_table_drag() {
            if key == UiKey::Escape {
                self.finish_table_drag(false);
                self.drag_mode = DragMode::None;
            }
            return;
        }
        if mods.primary() && self.edit_field_with_clipboard(key) {
            return;
        }
        let rows = self.browser_rows();
        if let Some(browser) = &mut self.file_browser {
            let request = browser.press(key, mods, timestamp_ms, rows);
            let action = request.map(|request| match request {
                BrowserRequest::Cancel => WidgetAction::FileBrowserCancel,
                BrowserRequest::Confirm => WidgetAction::FileBrowserConfirm,
                BrowserRequest::Replace(yes) => WidgetAction::FileBrowserReplace(yes),
            });
            if let Some(action) = action {
                self.dispatch_widget_action(action, 0.0, 0.0);
            }
            return;
        }

        // Alt-only toggles Microsoft Word Ribbon Keytips overlay
        if key == UiKey::AltOnly {
            if !self.backstage_open && self.modal_dialog.is_none() && !self.command_palette_open {
                self.keytips_active = !self.keytips_active;
            }
            return;
        }

        // Alt+Q opens "Tell Me" Command Palette from anywhere
        if mods.alt && !mods.primary() && matches!(key, UiKey::Char('q' | 'Q')) {
            self.keytips_active = false;
            self.context_menu = None;
            self.command_palette_open = !self.command_palette_open;
            self.command_palette_query.clear();
            self.command_palette_idx = 0;
            self.menu_scroll = 0;
            return;
        }

        // Active Ribbon Keytips mode (`F`, `H`, `N`, `G`, `P`, `S`, `M`, `R`, `W`, `Q`)
        if self.keytips_active {
            self.keytips_active = false;
            match key {
                UiKey::Char('f' | 'F') => {
                    self.dispatch_widget_action(
                        WidgetAction::OpenBackstage(BackstageSection::New),
                        0.0,
                        0.0,
                    );
                    return;
                }
                UiKey::Char('h' | 'H') => {
                    self.active_tab = RibbonTab::Home;
                    return;
                }
                UiKey::Char('n' | 'N') => {
                    self.active_tab = RibbonTab::Insert;
                    return;
                }
                UiKey::Char('g' | 'G') => {
                    self.active_tab = RibbonTab::Design;
                    return;
                }
                UiKey::Char('p' | 'P') => {
                    self.active_tab = RibbonTab::Layout;
                    return;
                }
                UiKey::Char('s' | 'S') => {
                    self.active_tab = RibbonTab::References;
                    return;
                }
                UiKey::Char('m' | 'M') => {
                    self.active_tab = RibbonTab::Mailings;
                    return;
                }
                UiKey::Char('r' | 'R') => {
                    self.active_tab = RibbonTab::Review;
                    return;
                }
                UiKey::Char('w' | 'W') => {
                    self.active_tab = RibbonTab::View;
                    return;
                }
                UiKey::Char('q' | 'Q') => {
                    self.command_palette_open = true;
                    self.command_palette_query.clear();
                    self.command_palette_idx = 0;
                    self.menu_scroll = 0;
                    return;
                }
                UiKey::Escape => return,
                _ => {}
            }
        }

        // Command Palette keyboard routing
        if self.command_palette_open {
            let items = filtered_palette_commands(&self.command_palette_query);
            match key {
                UiKey::Escape => {
                    self.command_palette_open = false;
                    self.command_palette_query.clear();
                }
                UiKey::Down => {
                    if !items.is_empty() {
                        self.command_palette_idx = (self.command_palette_idx + 1) % items.len();
                        self.show_palette_entry();
                    }
                }
                UiKey::Up => {
                    if !items.is_empty() {
                        self.command_palette_idx = if self.command_palette_idx == 0 {
                            items.len() - 1
                        } else {
                            self.command_palette_idx - 1
                        };
                        self.show_palette_entry();
                    }
                }
                UiKey::Enter => {
                    let idx = self.command_palette_idx;
                    self.dispatch_widget_action(WidgetAction::ExecutePaletteCommand(idx), 0.0, 0.0);
                }
                UiKey::Backspace => {
                    self.command_palette_query.pop();
                    self.command_palette_idx = 0;
                    self.menu_scroll = 0;
                }
                UiKey::Space => {
                    self.command_palette_query.push(' ');
                    self.command_palette_idx = 0;
                    self.menu_scroll = 0;
                }
                UiKey::Char(ch) if !mods.primary() && !mods.alt => {
                    self.command_palette_query.push(ch);
                    self.command_palette_idx = 0;
                    self.menu_scroll = 0;
                }
                _ => {}
            }
            return;
        }

        // Modal dialog keyboard routing
        if let Some(dlg) = self.modal_dialog {
            match key {
                UiKey::Escape => {
                    self.close_modal_dialog();
                }
                UiKey::Enter => match dlg {
                    ModalDialogKind::FilePassword => self.unlock_file(),
                    ModalDialogKind::Problem => self.close_modal_dialog(),
                    ModalDialogKind::SaveChanges => {
                        self.dispatch_widget_action(WidgetAction::SaveChangesConfirmSave, 0.0, 0.0);
                    }
                    ModalDialogKind::GoTo => {
                        self.dispatch_widget_action(WidgetAction::GoToSubmitPage, 0.0, 0.0);
                    }
                    ModalDialogKind::Bookmark => {
                        self.dispatch_widget_action(WidgetAction::BookmarkAdd, 0.0, 0.0);
                    }
                    ModalDialogKind::CustomWatermark => {
                        self.dispatch_widget_action(WidgetAction::WatermarkApplyCustom, 0.0, 0.0);
                    }
                    _ => {}
                },
                UiKey::Backspace
                    if matches!(
                        dlg,
                        ModalDialogKind::GoTo
                            | ModalDialogKind::Bookmark
                            | ModalDialogKind::CustomWatermark
                            | ModalDialogKind::FilePassword
                    ) =>
                {
                    self.dialog_text_input.pop();
                }
                UiKey::Space
                    if matches!(
                        dlg,
                        ModalDialogKind::GoTo
                            | ModalDialogKind::Bookmark
                            | ModalDialogKind::CustomWatermark
                            | ModalDialogKind::FilePassword
                    ) =>
                {
                    self.dialog_text_input.push(' ');
                }
                UiKey::Char(ch)
                    if !mods.primary()
                        && !mods.alt
                        && matches!(
                            dlg,
                            ModalDialogKind::GoTo
                                | ModalDialogKind::Bookmark
                                | ModalDialogKind::CustomWatermark
                                | ModalDialogKind::FilePassword
                        ) =>
                {
                    self.dialog_text_input.push(ch);
                }
                _ => {}
            }
            return;
        }

        // Dismiss transient context menu & mini-toolbar on keyboard navigation/editing
        self.context_menu = None;
        self.show_mini_toolbar = false;

        // F12 -> Save As (classic Microsoft Word shortcut!)
        if key == UiKey::F12 {
            self.dispatch_widget_action(WidgetAction::FileSaveAsDialog, 0.0, 0.0);
            return;
        }

        if self.backstage_open && !mods.primary() {
            if self.print.is_some() {
                self.press_on_print_page(key, mods);
            } else if key == UiKey::Escape {
                self.close_backstage();
            } else if let UiKey::Char(letter) = key {
                self.press_file_menu_letter(&letter.to_string());
            }
            return;
        }
        // With Ctrl, only the shortcuts of the File menu work there.
        if self.backstage_open
            && !matches!(
                key,
                UiKey::Char('s' | 'S' | 'o' | 'O' | 'n' | 'N' | 'p' | 'P')
            )
        {
            return;
        }
        if self.inline_modal.is_some() {
            match key {
                UiKey::Escape => {
                    self.dispatch_widget_action(WidgetAction::CancelInlineModal, 0.0, 0.0);
                }
                UiKey::Enter => {
                    self.dispatch_widget_action(WidgetAction::SubmitInlineModal, 0.0, 0.0);
                }
                UiKey::Backspace => {
                    self.inline_modal_text.pop();
                }
                UiKey::Space => self.inline_modal_text.push(' '),
                UiKey::Char(ch) if !mods.primary() && !mods.alt => {
                    self.inline_modal_text.push(ch);
                }
                _ => {}
            }
            return;
        }
        if self.find_open {
            match key {
                UiKey::Escape => {
                    self.dispatch_widget_action(WidgetAction::CloseFind, 0.0, 0.0);
                    return;
                }
                UiKey::Tab if self.find_replace_mode => {
                    self.find_focus_replace = !self.find_focus_replace;
                    return;
                }
                UiKey::Enter => {
                    if self.find_focus_replace {
                        self.dispatch_widget_action(WidgetAction::FindReplaceOne, 0.0, 0.0);
                    } else if mods.shift {
                        self.dispatch_widget_action(WidgetAction::FindPrev, 0.0, 0.0);
                    } else {
                        self.dispatch_widget_action(WidgetAction::FindNext, 0.0, 0.0);
                    }
                    return;
                }
                UiKey::Backspace => {
                    if self.find_focus_replace {
                        self.replace_query.pop();
                    } else {
                        self.find_query.pop();
                        self.refresh_find_matches();
                    }
                    return;
                }
                UiKey::Space => {
                    if self.find_focus_replace {
                        self.replace_query.push(' ');
                    } else {
                        self.find_query.push(' ');
                        self.refresh_find_matches();
                    }
                    return;
                }
                UiKey::Char(ch) if !mods.primary() && !mods.alt => {
                    if self.find_focus_replace {
                        self.replace_query.push(ch);
                    } else {
                        self.find_query.push(ch);
                        self.refresh_find_matches();
                    }
                    return;
                }
                _ => {}
            }
        }

        if self.handle_object_key(key, mods) {
            return;
        }

        if let Some(command) = crate::commands::command_for_key(key, mods) {
            self.dispatch_widget_action(WidgetAction::Word(command), 0.0, 0.0);
            return;
        }
        let action = match key {
            UiKey::F(1) => Some(WidgetAction::OpenModalDialog(ModalDialogKind::Shortcuts)),
            UiKey::F(5) => Some(WidgetAction::OpenModalDialog(ModalDialogKind::GoTo)),
            UiKey::F(9) => Some(WidgetAction::UpdateAllFields),
            _ => None,
        };
        if let Some(action) = action {
            self.dispatch_widget_action(action, 0.0, 0.0);
            return;
        }

        // Word Keyboard Shortcut Parity (TC-UI-001)
        if mods.primary() {
            let action = match key {
                UiKey::Char('=') if !mods.shift => Some(WidgetAction::ToggleSubscript),
                UiKey::Char('=' | '+') => Some(WidgetAction::ToggleSuperscript),
                UiKey::Char('>') => Some(WidgetAction::GrowFont),
                UiKey::Char('<') => Some(WidgetAction::ShrinkFont),
                UiKey::Char('a' | 'A') if mods.shift => Some(WidgetAction::ToggleAllCaps),
                UiKey::Char('f' | 'F') if mods.alt => Some(WidgetAction::InsertFootnote),
                UiKey::Char('m' | 'M') if mods.alt => {
                    Some(WidgetAction::OpenInlineModal(InlineModalKind::NewComment))
                }
                UiKey::Char('m' | 'M') if mods.shift => Some(WidgetAction::IndentDelta(Twip(-720))),
                UiKey::Char('m' | 'M') => Some(WidgetAction::IndentDelta(Twip(720))),
                UiKey::Char('y' | 'Y') if !self.doc.undo_stack.can_redo() => {
                    Some(WidgetAction::Word(crate::commands::WordCommand::RepeatLast))
                }
                _ => None,
            };
            if let Some(action) = action {
                self.dispatch_widget_action(action, 0.0, 0.0);
                return;
            }
            match key {
                UiKey::Char('s' | 'S') => {
                    if mods.shift {
                        self.dispatch_widget_action(WidgetAction::FileSaveAsDialog, 0.0, 0.0);
                    } else {
                        self.dispatch_widget_action(WidgetAction::FileSave, 0.0, 0.0);
                    }
                    return;
                }
                UiKey::Char('o' | 'O') => {
                    self.dispatch_widget_action(WidgetAction::FileOpenDialog, 0.0, 0.0);
                    return;
                }
                UiKey::Char('n' | 'N') => {
                    if mods.shift {
                        self.handle_ribbon_command(RibbonCommand::ApplyStyle("Normal".into()));
                    } else {
                        self.dispatch_widget_action(
                            WidgetAction::BackstageNewTemplate(
                                crate::templates::StarterTemplate::Blank,
                            ),
                            0.0,
                            0.0,
                        );
                    }
                    return;
                }
                UiKey::Char('p' | 'P') => {
                    self.open_print_page(None);
                    return;
                }
                UiKey::Char('d' | 'D') => {
                    self.dispatch_widget_action(
                        WidgetAction::OpenModalDialog(ModalDialogKind::Font),
                        0.0,
                        0.0,
                    );
                    return;
                }
                UiKey::Char('g' | 'G') => {
                    if mods.shift {
                        self.dispatch_widget_action(
                            WidgetAction::OpenModalDialog(ModalDialogKind::WordCount),
                            0.0,
                            0.0,
                        );
                    } else {
                        self.dispatch_widget_action(
                            WidgetAction::OpenModalDialog(ModalDialogKind::GoTo),
                            0.0,
                            0.0,
                        );
                    }
                    return;
                }
                UiKey::Char('k' | 'K') => {
                    self.dispatch_widget_action(
                        WidgetAction::OpenInlineModal(InlineModalKind::Hyperlink),
                        0.0,
                        0.0,
                    );
                    return;
                }
                UiKey::Char(']') => {
                    self.dispatch_widget_action(WidgetAction::GrowFont, 0.0, 0.0);
                    return;
                }
                UiKey::Char('[') => {
                    self.dispatch_widget_action(WidgetAction::ShrinkFont, 0.0, 0.0);
                    return;
                }
                UiKey::Char('/' | '?') => {
                    self.dispatch_widget_action(
                        WidgetAction::OpenModalDialog(ModalDialogKind::Shortcuts),
                        0.0,
                        0.0,
                    );
                    return;
                }
                UiKey::Char('f' | 'F') => {
                    self.dispatch_widget_action(
                        WidgetAction::OpenFind {
                            with_replace: false,
                        },
                        0.0,
                        0.0,
                    );
                    return;
                }
                UiKey::Char('h' | 'H') => {
                    self.dispatch_widget_action(
                        WidgetAction::OpenFind { with_replace: true },
                        0.0,
                        0.0,
                    );
                    return;
                }
                UiKey::Char('x' | 'X') => {
                    self.handle_ribbon_command(RibbonCommand::Cut);
                    return;
                }
                UiKey::Char('z' | 'Z') => {
                    if mods.shift {
                        self.handle_ribbon_command(RibbonCommand::Redo);
                    } else {
                        self.handle_ribbon_command(RibbonCommand::Undo);
                    }
                    return;
                }
                UiKey::Char('y' | 'Y') => {
                    self.handle_ribbon_command(RibbonCommand::Redo);
                    return;
                }
                UiKey::Char('b' | 'B') => {
                    self.handle_ribbon_command(RibbonCommand::ToggleBold);
                    return;
                }
                UiKey::Char('i' | 'I') => {
                    self.handle_ribbon_command(RibbonCommand::ToggleItalic);
                    return;
                }
                UiKey::Char('u' | 'U') => {
                    self.handle_ribbon_command(RibbonCommand::ToggleUnderline);
                    return;
                }
                UiKey::Char('l' | 'L') => {
                    if mods.shift {
                        self.handle_ribbon_command(RibbonCommand::ToggleBullets);
                    } else {
                        self.handle_ribbon_command(RibbonCommand::Align(Alignment::Left));
                    }
                    return;
                }
                UiKey::Char('e' | 'E') => {
                    if mods.shift {
                        self.handle_ribbon_command(RibbonCommand::ToggleTrackChanges);
                    } else {
                        self.handle_ribbon_command(RibbonCommand::Align(Alignment::Center));
                    }
                    return;
                }
                UiKey::Char('r' | 'R') => {
                    self.handle_ribbon_command(RibbonCommand::Align(Alignment::Right));
                    return;
                }
                UiKey::Char('j' | 'J') => {
                    self.handle_ribbon_command(RibbonCommand::Align(Alignment::Justify));
                    return;
                }
                UiKey::Char('1') => {
                    if mods.alt {
                        self.handle_ribbon_command(RibbonCommand::ApplyStyle("Heading1".into()));
                    } else {
                        self.handle_ribbon_command(RibbonCommand::LineSpacing(LineSpacing::Auto(
                            Line240::SINGLE,
                        )));
                    }
                    return;
                }
                UiKey::Char('2') => {
                    if mods.alt {
                        self.handle_ribbon_command(RibbonCommand::ApplyStyle("Heading2".into()));
                    } else {
                        self.handle_ribbon_command(RibbonCommand::LineSpacing(LineSpacing::Auto(
                            Line240::DOUBLE,
                        )));
                    }
                    return;
                }
                UiKey::Char('3') if mods.alt => {
                    self.handle_ribbon_command(RibbonCommand::ApplyStyle("Heading3".into()));
                    return;
                }
                UiKey::Char('5') => {
                    self.handle_ribbon_command(RibbonCommand::LineSpacing(LineSpacing::Auto(
                        Line240::ONE_HALF,
                    )));
                    return;
                }
                UiKey::Char('q' | 'Q') => {
                    self.handle_ribbon_command(RibbonCommand::ClearDirectParaFormat);
                    return;
                }
                UiKey::Space => {
                    self.handle_ribbon_command(RibbonCommand::ClearDirectCharFormat);
                    return;
                }
                UiKey::Char('a' | 'A') => {
                    let ids = self.doc.ordered_paragraph_ids();
                    if let (Some(&first), Some(&last)) = (ids.first(), ids.last()) {
                        let end_len = self
                            .doc
                            .paragraph(last)
                            .map_or(0, kata_model::Paragraph::logical_len);
                        self.doc.selection = Selection {
                            anchor: DocPos::body(first, 0),
                            head: DocPos::body(last, end_len),
                        };
                    }
                    return;
                }
                UiKey::Char('c' | 'C') => {
                    self.handle_ribbon_command(RibbonCommand::Copy);
                    return;
                }
                UiKey::Char('v' | 'V') => {
                    let mode = if mods.shift {
                        PasteMode::KeepTextOnly
                    } else {
                        PasteMode::KeepSource
                    };
                    self.handle_ribbon_command(RibbonCommand::Paste(mode));
                    return;
                }
                UiKey::Char('8' | '*') if mods.shift => {
                    self.handle_ribbon_command(RibbonCommand::ToggleFormattingMarks);
                    return;
                }
                UiKey::Enter => {
                    self.handle_ribbon_command(RibbonCommand::InsertPageBreak);
                    return;
                }
                _ => {}
            }
        }

        match key {
            UiKey::Enter => {
                self.preferred_caret_x = None;
                let sel_before = self.doc.selection;
                let (mut ops, target_para, offset) = self.delete_selection_ops(sel_before);
                let in_table = self.find_containing_table(target_para).is_some();
                // Notes, headers and text boxes hold one paragraph each.
                let single = self.doc.find_paragraph_location(target_para).is_none();
                if mods.shift || single {
                    let rpr = self
                        .doc
                        .paragraph(target_para)
                        .map(|p| p.run_props_at(offset))
                        .unwrap_or_default();
                    let next_sel = Selection::caret(DocPos::body(target_para, offset + 1));
                    ops.push(DocOp::InsertInline {
                        para: target_para,
                        offset,
                        item: InlineKind::SoftBreak,
                        props: rpr,
                    });
                    let tx = Transaction::new(
                        if in_table {
                            "New Line in Table Cell"
                        } else {
                            "Soft Line Break"
                        },
                        ops,
                    )
                    .with_selections(sel_before, next_sel);
                    self.commit_tx(tx);
                } else {
                    let new_id = self.doc.alloc_node_id();
                    let next_sel = Selection::caret(DocPos::body(new_id, 0));
                    ops.push(DocOp::SplitParagraph {
                        para: target_para,
                        offset,
                        new_id,
                        apply_next_style: true,
                    });
                    let tx = Transaction::new("Split Paragraph", ops)
                        .with_selections(sel_before, next_sel);
                    self.commit_tx(tx);
                }
            }
            UiKey::Tab => {
                self.preferred_caret_x = None;
                let head = self.doc.selection.head;

                // 1. Inside a Table: Tab moves to next cell (or appends row in last cell — `TC-TBL-007`)!
                if !mods.ctrl
                    && let Some((tid, ri, ci)) = self.find_containing_table(head.paragraph)
                {
                    let nav_target = self.doc.tables.get(&tid).and_then(|tbl| {
                        if mods.shift {
                            if ci > 0 {
                                tbl.rows[ri].cells[ci - 1].blocks.first().copied()
                            } else if ri > 0 {
                                tbl.rows[ri - 1]
                                    .cells
                                    .last()
                                    .and_then(|c| c.blocks.first().copied())
                            } else {
                                None
                            }
                        } else if ci + 1 < tbl.rows[ri].cells.len() {
                            tbl.rows[ri].cells[ci + 1].blocks.first().copied()
                        } else if ri + 1 < tbl.rows.len() {
                            tbl.rows[ri + 1]
                                .cells
                                .first()
                                .and_then(|c| c.blocks.first().copied())
                        } else {
                            None
                        }
                    });

                    if let Some(Block::Paragraph(target_pid)) = nav_target {
                        self.doc.selection = Selection::caret(DocPos::body(target_pid, 0));
                        return;
                    }
                    if !mods.shift {
                        let row_count = self.doc.tables.get(&tid).map_or(0, |t| t.rows.len());
                        if let Ok(new_pids) = self.doc.table_insert_row(tid, row_count) {
                            if let Some(&first_pid) = new_pids.first() {
                                self.doc.selection = Selection::caret(DocPos::body(first_pid, 0));
                            }
                            self.edited();
                        }
                        return;
                    }
                }

                // 2. Inside a List item at offset 0: Tab demotes ilvl, Shift+Tab promotes ilvl (`TC-STY-006`)
                if head.byte_offset == 0
                    && let Some(p) = self.doc.paragraph(head.paragraph)
                    && let Some(mut lr) = p.props.list_ref
                {
                    let new_ilvl = if mods.shift {
                        lr.ilvl.saturating_sub(1)
                    } else {
                        (lr.ilvl + 1).min(8)
                    };
                    if new_ilvl != lr.ilvl {
                        lr.ilvl = new_ilvl;
                        let mut props = p.props.clone();
                        props.list_ref = Some(lr);
                        self.commit_tx(Transaction::new(
                            "Change List Level",
                            vec![DocOp::SetParagraphProps {
                                para: head.paragraph,
                                props,
                            }],
                        ));
                        return;
                    }
                }

                let rpr = self
                    .doc
                    .paragraph(head.paragraph)
                    .map(|p| p.run_props_at(head.byte_offset))
                    .unwrap_or_default();
                let next_sel = Selection::caret(DocPos::body(head.paragraph, head.byte_offset + 1));
                let tx = Transaction::new(
                    "Insert Tab",
                    vec![DocOp::InsertInline {
                        para: head.paragraph,
                        offset: head.byte_offset,
                        item: InlineKind::Tab,
                        props: rpr,
                    }],
                )
                .with_selections(self.doc.selection, next_sel);
                self.commit_tx(tx);
            }
            UiKey::Backspace => {
                self.preferred_caret_x = None;
                self.handle_backspace(timestamp_ms);
            }
            UiKey::Delete => {
                self.preferred_caret_x = None;
                self.handle_delete();
            }
            UiKey::Left => {
                self.preferred_caret_x = None;
                self.move_caret_horizontal(-1, mods.shift);
            }
            UiKey::Right => {
                self.preferred_caret_x = None;
                self.move_caret_horizontal(1, mods.shift);
            }
            UiKey::Up => self.move_caret_vertical(-1, mods.shift),
            UiKey::Down => self.move_caret_vertical(1, mods.shift),
            UiKey::Space => self.insert_text_at_selection(" ", timestamp_ms, false),
            UiKey::Char(ch) if !mods.alt => {
                self.insert_text_at_selection(&ch.to_string(), timestamp_ms, true);
            }
            UiKey::Escape => {
                self.ime_preedit = None;
                self.extending = false;
                if self.editing_header_footer {
                    self.close_margin_text();
                }
                self.active_popover = None;
                self.context_menu = None;
                self.show_mini_toolbar = false;
                self.command_palette_open = false;
                self.keytips_active = false;
                self.modal_dialog = None;
                self.format_painter = FormatPainterState::Inactive;
                self.find_open = false;
                self.inline_modal = None;
            }
            UiKey::Char(_)
            | UiKey::Home
            | UiKey::End
            | UiKey::PageUp
            | UiKey::PageDown
            | UiKey::F(_)
            | UiKey::F12
            | UiKey::AltOnly => {}
        }
    }

    /// Builds atomic `DocOp`s to delete any non-collapsed single- or multi-paragraph selection,
    /// returning `(ops, target_para, target_offset)`.
    pub(crate) fn delete_selection_ops(&self, sel: Selection) -> (Vec<DocOp>, NodeId, usize) {
        if sel.is_collapsed() {
            return (Vec::new(), sel.head.paragraph, sel.head.byte_offset);
        }
        if sel.anchor.paragraph == sel.head.paragraph {
            let lo = sel.anchor.byte_offset.min(sel.head.byte_offset);
            let hi = sel.anchor.byte_offset.max(sel.head.byte_offset);
            return (
                vec![DocOp::DeleteRange {
                    para: sel.head.paragraph,
                    start: lo,
                    end: hi,
                }],
                sel.head.paragraph,
                lo,
            );
        }

        let ids = self.doc.all_editable_paragraph_ids();
        let (Some(ia), Some(ih)) = (
            ids.iter().position(|&id| id == sel.anchor.paragraph),
            ids.iter().position(|&id| id == sel.head.paragraph),
        ) else {
            return (Vec::new(), sel.head.paragraph, sel.head.byte_offset);
        };
        let (s_idx, s_off, e_idx, e_off) = if ia <= ih {
            (ia, sel.anchor.byte_offset, ih, sel.head.byte_offset)
        } else {
            (ih, sel.head.byte_offset, ia, sel.anchor.byte_offset)
        };

        let first_para = ids[s_idx];
        let last_para = ids[e_idx];
        let mut ops = Vec::new();

        // 1. Trim tail of first paragraph
        if let Some(p) = self.doc.paragraph(first_para) {
            let len = p.logical_len();
            if s_off < len {
                ops.push(DocOp::DeleteRange {
                    para: first_para,
                    start: s_off,
                    end: len,
                });
            }
        }
        // 2. Empty intermediate paragraphs
        for &mid in &ids[(s_idx + 1)..e_idx] {
            if let Some(p) = self.doc.paragraph(mid) {
                let len = p.logical_len();
                if len > 0 {
                    ops.push(DocOp::DeleteRange {
                        para: mid,
                        start: 0,
                        end: len,
                    });
                }
            }
        }
        // 3. Trim head of last paragraph
        if let Some(p) = self.doc.paragraph(last_para) {
            let hi = e_off.min(p.logical_len());
            if hi > 0 {
                ops.push(DocOp::DeleteRange {
                    para: last_para,
                    start: 0,
                    end: hi,
                });
            }
        }
        // 4. Merge consecutive top-level paragraphs in the same section directly into `first_para`.
        //    Tracked deletions stay visible in the paragraphs where they are.
        if !self.doc.track_changes
            && let Some((sec_idx, first_blk)) = self.doc.find_paragraph_location(first_para)
        {
            let sec_blocks = &self.doc.sections[sec_idx].blocks;
            let mut next_blk = first_blk + 1;
            for &next_pid in &ids[(s_idx + 1)..=e_idx] {
                if sec_blocks.get(next_blk) == Some(&Block::Paragraph(next_pid)) {
                    ops.push(DocOp::MergeParagraphWithNext { para: first_para });
                    next_blk += 1;
                } else {
                    break;
                }
            }
        }

        (ops, first_para, s_off)
    }

    pub(crate) fn insert_text_at_selection(
        &mut self,
        text: &str,
        timestamp_ms: u64,
        coalesce: bool,
    ) {
        self.selected_float = None;
        self.leave_picture_tab();
        self.preferred_caret_x = None;
        let sel_before = self.doc.selection;
        let (mut ops, target_para, insert_offset) = self.delete_selection_ops(sel_before);

        let mut rpr = self
            .doc
            .paragraph(target_para)
            .map(|p| p.run_props_at(insert_offset))
            .unwrap_or_default();
        if let Some(pending) = &self.pending_run_props {
            rpr.apply_delta(pending);
        }

        ops.push(DocOp::InsertText {
            para: target_para,
            offset: insert_offset,
            text: text.to_string(),
            props: rpr,
        });

        let sel_after = Selection::caret(DocPos::body(target_para, insert_offset + text.len()));
        let mut tx = Transaction::new("Type Text", ops).with_selections(sel_before, sel_after);
        if coalesce && sel_before.is_collapsed() {
            tx = tx.with_coalesce(CoalesceKey::Typing { para: target_para }, timestamp_ms);
        }
        self.commit_tx(tx);

        // Word AutoCorrect with 2-step Undo (`TC-DOM-007`)
        if self.autocorrect_enabled && text == " " {
            self.try_autocorrect_before_space(target_para, insert_offset);
        }
    }

    fn try_autocorrect_before_space(&mut self, para: NodeId, space_offset: usize) {
        let Some(p) = self.doc.paragraph(para) else {
            return;
        };
        let plain = p.plain_text();
        if space_offset > plain.len() {
            return;
        }
        let prefix = &plain[..space_offset];
        let word_start = prefix.rfind(char::is_whitespace).map_or(0, |i| i + 1);
        let word = &prefix[word_start..];
        let replacement = match word {
            "teh" => Some("the"),
            "recieve" => Some("receive"),
            "adn" => Some("and"),
            "--" => Some("—"),
            _ => None,
        };
        if let Some(rep) = replacement {
            let props = p.run_props_at(word_start);
            let new_caret = word_start + rep.len() + 1;
            let tx = Transaction::new(
                "AutoCorrect",
                vec![
                    DocOp::DeleteRange {
                        para,
                        start: word_start,
                        end: space_offset,
                    },
                    DocOp::InsertText {
                        para,
                        offset: word_start,
                        text: rep.to_string(),
                        props,
                    },
                ],
            )
            .with_selections(
                self.doc.selection,
                Selection::caret(DocPos::body(para, new_caret)),
            );
            self.commit_tx(tx);
        }
    }

    pub(crate) fn handle_backspace(&mut self, timestamp_ms: u64) {
        let sel = self.doc.selection;
        if !sel.is_collapsed() {
            let (ops, para, off) = self.delete_selection_ops(sel);
            if !ops.is_empty() {
                let tx = Transaction::new("Delete Selection", ops)
                    .with_selections(sel, Selection::caret(DocPos::body(para, off)));
                self.commit_tx(tx);
            }
            return;
        }

        let head = sel.head;
        if head.byte_offset > 0 {
            let Some(p) = self.doc.paragraph(head.paragraph) else {
                return;
            };
            let mut prev = p.prev_grapheme_boundary(head.byte_offset);
            while prev > 0 && p.is_deleted_at(prev) {
                prev = p.prev_grapheme_boundary(prev);
            }
            if p.is_deleted_at(prev) {
                self.update_selection_head(DocPos::body(head.paragraph, prev), false);
                return;
            }
            let tx = Transaction::new(
                "Backspace",
                vec![DocOp::DeleteRange {
                    para: head.paragraph,
                    start: prev,
                    end: head.byte_offset,
                }],
            )
            .with_selections(sel, Selection::caret(DocPos::body(head.paragraph, prev)))
            .with_coalesce(
                CoalesceKey::Backspace {
                    para: head.paragraph,
                },
                timestamp_ms,
            );
            self.commit_tx(tx);
        } else if self.find_containing_table(head.paragraph).is_some() {
            // Inside a table cell at offset 0: move cleanly to previous editable cell/paragraph
            // without corrupting table cell structure.
            let ids = self.doc.all_editable_paragraph_ids();
            if let Some(pos) = ids.iter().position(|id| *id == head.paragraph)
                && pos > 0
            {
                let prev_id = ids[pos - 1];
                let prev_len = self
                    .doc
                    .paragraph(prev_id)
                    .map_or(0, kata_model::Paragraph::logical_len);
                self.doc.selection = Selection::caret(DocPos::body(prev_id, prev_len));
            }
        } else {
            // Merge with previous top-level paragraph
            let ids = self.doc.ordered_paragraph_ids();
            if let Some(pos) = ids.iter().position(|id| *id == head.paragraph)
                && pos > 0
            {
                let prev_id = ids[pos - 1];
                let prev_len = self
                    .doc
                    .paragraph(prev_id)
                    .map_or(0, kata_model::Paragraph::logical_len);
                let tx = Transaction::new(
                    "Merge Paragraph",
                    vec![DocOp::MergeParagraphWithNext { para: prev_id }],
                )
                .with_selections(sel, Selection::caret(DocPos::body(prev_id, prev_len)));
                self.commit_tx(tx);
            }
        }
    }

    pub(crate) fn handle_delete(&mut self) {
        let sel = self.doc.selection;
        if !sel.is_collapsed() {
            let (ops, para, off) = self.delete_selection_ops(sel);
            if !ops.is_empty() {
                let tx = Transaction::new("Delete Selection", ops)
                    .with_selections(sel, Selection::caret(DocPos::body(para, off)));
                self.commit_tx(tx);
            }
            return;
        }
        let head = sel.head;
        let len = self
            .doc
            .paragraph(head.paragraph)
            .map_or(0, kata_model::Paragraph::logical_len);
        if head.byte_offset < len {
            let Some(p) = self.doc.paragraph(head.paragraph) else {
                return;
            };
            let mut start = head.byte_offset;
            // Tracked deletions are still there; the next character to go is behind them.
            while start < len && p.is_deleted_at(start) {
                start = p.next_grapheme_boundary(start);
            }
            let next = p.next_grapheme_boundary(start).min(len);
            if start == len {
                self.update_selection_head(DocPos::body(head.paragraph, len), false);
                return;
            }
            let tx = Transaction::new(
                "Delete",
                vec![DocOp::DeleteRange {
                    para: head.paragraph,
                    start,
                    end: next,
                }],
            )
            .with_selections(sel, Selection::caret(DocPos::body(head.paragraph, start)));
            self.commit_tx(tx);
            let kept = self.doc.paragraph(head.paragraph);
            if kept.is_some_and(|p| start < p.logical_len() && p.is_deleted_at(start)) {
                self.update_selection_head(DocPos::body(head.paragraph, next), false);
            }
        } else if self.find_containing_table(head.paragraph).is_none() {
            let tx = Transaction::new(
                "Merge Next Paragraph",
                vec![DocOp::MergeParagraphWithNext {
                    para: head.paragraph,
                }],
            )
            .with_selections(sel, Selection::caret(head));
            self.commit_tx(tx);
        }
    }

    fn move_caret_horizontal(&mut self, dir: i32, extend: bool) {
        let head = self.doc.selection.head;
        let ids = self.doc.all_editable_paragraph_ids();
        let Some(p) = self.doc.paragraph(head.paragraph) else {
            return;
        };
        if !extend && !self.extending && !self.doc.selection.is_collapsed() {
            let place = |p: DocPos| {
                let i = ids.iter().position(|id| *id == p.paragraph);
                (i, p.byte_offset)
            };
            let anchor = self.doc.selection.anchor;
            let head_is_edge = (place(head) < place(anchor)) == (dir < 0);
            self.update_selection_head(if head_is_edge { head } else { anchor }, false);
            return;
        }
        let new_pos = if dir < 0 {
            if head.byte_offset > 0 {
                DocPos::body(head.paragraph, p.prev_grapheme_boundary(head.byte_offset))
            } else if let Some(idx) = ids.iter().position(|id| *id == head.paragraph)
                && idx > 0
            {
                let prev = ids[idx - 1];
                let len = self
                    .doc
                    .paragraph(prev)
                    .map_or(0, kata_model::Paragraph::logical_len);
                DocPos::body(prev, len)
            } else {
                head
            }
        } else if head.byte_offset < p.logical_len() {
            DocPos::body(head.paragraph, p.next_grapheme_boundary(head.byte_offset))
        } else if let Some(idx) = ids.iter().position(|id| *id == head.paragraph)
            && idx + 1 < ids.len()
        {
            DocPos::body(ids[idx + 1], 0)
        } else {
            head
        };
        self.update_selection_head(new_pos, extend);
    }

    /// Vertical Up/Down movement across BOTH body paragraphs AND table rows,
    /// cleanly entering tables from above/below and exiting below/above tables (`TC-UI-003`).
    fn move_caret_vertical(&mut self, dir: i32, extend: bool) {
        let head = self.doc.selection.head;

        // 1. Inside a table cell: move cleanly between rows in the same column,
        //    and exit into the paragraph above (on Up from row 0) or below (on Down from last row)!
        if let Some((tid, ri, ci)) = self.find_containing_table(head.paragraph) {
            if dir > 0 {
                let next_cell_pid = self.doc.tables.get(&tid).and_then(|tbl| {
                    let next_row = tbl.rows.get(ri + 1)?;
                    let cell = next_row.cells.get(ci).or_else(|| next_row.cells.last())?;
                    match cell.blocks.first().copied()? {
                        Block::Paragraph(pid) => Some(pid),
                        Block::Table(_) => None,
                    }
                });
                if let Some(pid) = next_cell_pid {
                    self.update_selection_head(DocPos::body(pid, 0), extend);
                    return;
                }
                // Bottom row of table: move cleanly to paragraph BELOW the table (creating one if needed!)
                if let Some(below_pid) = self.ensure_paragraph_after_table(tid) {
                    self.update_selection_head(DocPos::body(below_pid, 0), extend);
                }
                return;
            }
            if ri > 0 {
                let prev_cell_pid = self.doc.tables.get(&tid).and_then(|tbl| {
                    let prev_row = tbl.rows.get(ri - 1)?;
                    let cell = prev_row.cells.get(ci).or_else(|| prev_row.cells.last())?;
                    match cell.blocks.first().copied()? {
                        Block::Paragraph(pid) => Some(pid),
                        Block::Table(_) => None,
                    }
                });
                if let Some(pid) = prev_cell_pid {
                    self.update_selection_head(DocPos::body(pid, 0), extend);
                    return;
                }
            }
            // Top row of table: move cleanly to paragraph ABOVE the table if one exists
            if let Some(above_pid) = self.find_paragraph_before_table(tid) {
                let len = self
                    .doc
                    .paragraph(above_pid)
                    .map_or(0, kata_model::Paragraph::logical_len);
                self.update_selection_head(DocPos::body(above_pid, len), extend);
                return;
            }
        }

        let Some((cur_page, cur_rect)) = self.caret_place(head) else {
            return;
        };
        let target_x = *self.preferred_caret_x.get_or_insert(cur_rect.x);
        if self.is_margin_text(head.paragraph) {
            let step = if dir < 0 {
                Twip(-cur_rect.height.0 / 2)
            } else {
                Twip(cur_rect.height.0 * 3 / 2)
            };
            let point = PointTwip {
                x: target_x,
                y: cur_rect.y + step,
            };
            let pos = self.layout.hit_test_margins(cur_page, point);
            if let Some(pos) = pos.filter(|p| p.paragraph == head.paragraph) {
                self.update_selection_head(pos, extend);
            }
            return;
        }

        // Build visually sorted list of ALL editable lines (body lines + table cell lines)
        let mut flat: Vec<(usize, Twip, Twip, kata_primitives::NodeId)> = Vec::new();
        for page in &self.layout.pages {
            let mut page_rows: Vec<(Twip, Twip, kata_primitives::NodeId)> = Vec::new();
            for pl in page.editable_lines() {
                page_rows.push((pl.y, pl.line.height, pl.line.para_id));
            }
            page_rows.sort_by_key(|(y, _, _)| y.0);
            // Deduplicate lines on the same visual y row (e.g. sibling columns in the same table row)
            for (y, h, pid) in page_rows {
                let same_visual_row = flat.last().is_some_and(|&(lp, ly, _, _)| {
                    lp == page.page_index && (ly.0 - y.0).abs() <= 40
                });
                if !same_visual_row {
                    flat.push((page.page_index, y, h, pid));
                }
            }
        }
        if flat.is_empty() {
            return;
        }
        let current_flat_idx = flat
            .iter()
            .enumerate()
            .min_by_key(|(_, (pi, y, _, _))| {
                let dp = i32::from(*pi != cur_page);
                (dp, (y.0 - cur_rect.y.0).abs())
            })
            .map_or(0, |(idx, _)| idx);

        let target_idx = if dir < 0 {
            current_flat_idx.saturating_sub(1)
        } else {
            (current_flat_idx + 1).min(flat.len() - 1)
        };
        let (p_idx, y, h, _) = flat[target_idx];
        if let Some(pos) = self.layout.hit_test(
            p_idx,
            PointTwip {
                x: target_x,
                y: y + Twip(h.0 / 2),
            },
        ) {
            self.update_selection_head(pos, extend);
        }
    }

    /// Ensures there is an editable body paragraph immediately below `table_id` (creating one if
    /// the table is at the end of its section or followed directly by another table).
    pub(crate) fn ensure_paragraph_after_table(&mut self, table_id: NodeId) -> Option<NodeId> {
        let (sec_idx, blk_idx) = self.doc.find_table_location(table_id)?;
        if let Some(Block::Paragraph(existing_pid)) =
            self.doc.sections[sec_idx].blocks.get(blk_idx + 1).copied()
        {
            return Some(existing_pid);
        }
        let new_pid = self.doc.alloc_node_id();
        let para = kata_model::Paragraph::new(new_pid, kata_model::ParagraphProps::default());
        self.commit_tx(Transaction::new(
            "Insert Paragraph Below Table",
            vec![DocOp::InsertParagraph {
                section_idx: sec_idx,
                block_idx: blk_idx + 1,
                paragraph: para,
            }],
        ));
        self.doc.paragraph(new_pid).is_some().then_some(new_pid)
    }

    fn find_paragraph_before_table(&self, table_id: NodeId) -> Option<NodeId> {
        let (sec_idx, blk_idx) = self.doc.find_table_location(table_id)?;
        if blk_idx == 0 {
            return None;
        }
        match self.doc.sections[sec_idx]
            .blocks
            .get(blk_idx - 1)
            .copied()?
        {
            Block::Paragraph(pid) => Some(pid),
            Block::Table(prev_tid) => self.doc.tables.get(&prev_tid).and_then(|t| {
                t.rows
                    .last()?
                    .cells
                    .first()?
                    .blocks
                    .first()
                    .and_then(|b| match b {
                        Block::Paragraph(p) => Some(*p),
                        Block::Table(_) => None,
                    })
            }),
        }
    }

    fn handle_pointer_down(&mut self, x: f32, y: f32, clicks: u8, mods: Modifiers) {
        self.preferred_caret_x = None;
        self.pending_run_props = None;

        let frame = build_word_ui_frame(self);
        // Check topmost hit target first (Popovers > Backstage > Modals > Find Bar > Ribbon > Ruler > Panes > Status Bar)
        let hit = frame.hits.iter().rev().find(|h| {
            // Shift+click extends the text selection across a picture instead of selecting it.
            let extends_text = mods.shift
                && matches!(&h.action, WidgetAction::ObjectSelect(f)
                    if matches!(f.object, ObjectRef::Inline { .. }));
            !extends_text && self.hit_covers(h, x, y)
        });
        if let Some(hit) = hit {
            let action = hit.action.clone();
            self.clicks = clicks;
            self.dispatch_widget_action(action, x, y);
            self.clicks = 0;
            return;
        }

        // Clicking outside open context menu, command palette, or popover closes them
        if self.context_menu.is_some() {
            self.context_menu = None;
            return;
        }
        if self.command_palette_open {
            self.command_palette_open = false;
            return;
        }
        self.keytips_active = false;
        self.show_mini_toolbar = false;
        if self.active_popover.is_some() {
            self.active_popover = None;
            return;
        }

        if self.backstage_open || !frame.canvas_rect.contains(x, y) {
            return;
        }
        // Clicking text canvas clears object selection
        self.deselect_object();

        let dpi = self.effective_dpi();
        let canvas_top = frame.canvas_rect.y;
        let canvas_left = frame.canvas_rect.x;
        let canvas_w = frame.canvas_rect.w;

        let mut page_top_px = canvas_top + Self::PAGE_GAP_PX - self.scroll_y_px;
        for page in &self.layout.pages {
            let pw = page.width.to_px_f32(dpi);
            let ph = page.height.to_px_f32(dpi);
            let page_left_px = canvas_left + ((canvas_w - pw) * 0.5).max(20.0);

            if y >= page_top_px && y <= page_top_px + ph {
                let local_x = Twip::from_px_f32(x - page_left_px, dpi);
                let local_y = Twip::from_px_f32(y - page_top_px, dpi);
                let in_left_margin = local_x < page.body_rect.x;
                let index = page.page_index;
                let point = PointTwip {
                    x: local_x,
                    y: local_y,
                };
                let body = page.body_rect;
                let above = local_y < body.y;
                let in_margin = above || local_y > body.y + body.height;
                if self.editing_header_footer {
                    if clicks == 2 && !in_margin {
                        let pos = self.layout.hit_test(index, point);
                        self.close_margin_text();
                        if let Some(pos) = pos {
                            self.update_selection_head(pos, false);
                        }
                        break;
                    } else if in_margin && let Some(pos) = self.margin_text_at(index, point) {
                        self.margin_page = Some(index);
                        match clicks {
                            2 => self.select_word_at(pos),
                            3 => self.select_paragraph(pos.paragraph),
                            _ => {
                                self.update_selection_head(pos, mods.shift);
                                self.drag_mode = DragMode::SelectText;
                            }
                        }
                        break;
                    } else if in_margin && clicks == 2 {
                        self.edit_margin_text_on(index, above);
                        break;
                    }
                    // The text is out of reach until the header is closed, as in Word.
                    break;
                } else if in_margin && clicks == 2 {
                    self.edit_margin_text_on(index, above);
                    break;
                }

                // If user clicks in whitespace BELOW the last table on this page and no body
                // paragraph exists below that table yet, create one and place caret there!
                let clicked_below_trailing_table = page
                    .tables
                    .last()
                    .filter(|ts| {
                        let tbl_bot = ts.y + ts.height;
                        let no_body_below = !page.lines.iter().any(|l| l.y >= tbl_bot);
                        no_body_below && local_y > tbl_bot + Twip(40)
                    })
                    .map(|ts| ts.table_id);
                if let Some(tid) = clicked_below_trailing_table {
                    if let Some(below_pid) = self.ensure_paragraph_after_table(tid) {
                        self.update_selection_head(DocPos::body(below_pid, 0), mods.shift);
                    }
                    break;
                }

                if let Some(hit) = self.layout.hit_test(
                    page.page_index,
                    PointTwip {
                        x: if in_left_margin {
                            page.body_rect.x
                        } else {
                            local_x
                        },
                        y: local_y,
                    },
                ) {
                    // Links open with Ctrl held, as in Word.
                    if mods.primary()
                        && !in_left_margin
                        && let Some(target) = self.link_at(hit)
                    {
                        self.open_link(&target);
                        break;
                    }
                    if in_left_margin {
                        // Left margin click: 1x line, 2x paragraph, 3x whole doc (TC-UI-003)
                        match clicks {
                            1 => {
                                if let Some(pl) = page.lines.iter().find(|l| {
                                    l.line.para_id == hit.paragraph
                                        && local_y >= l.y
                                        && local_y <= l.y + l.line.height
                                }) {
                                    self.doc.selection = Selection {
                                        anchor: DocPos::body(hit.paragraph, pl.line.byte_start),
                                        head: DocPos::body(hit.paragraph, pl.line.byte_end),
                                    };
                                }
                            }
                            2 => self.select_paragraph(hit.paragraph),
                            _ => self.handle_ribbon_command(RibbonCommand::SelectAll),
                        }
                    } else {
                        match clicks {
                            2 => {
                                self.select_word_at(hit);
                                if !self.doc.selection.is_collapsed() {
                                    self.show_mini_toolbar = true;
                                    self.mini_toolbar_pos = (x, y);
                                }
                            }
                            3 => {
                                self.select_paragraph(hit.paragraph);
                                if !self.doc.selection.is_collapsed() {
                                    self.show_mini_toolbar = true;
                                    self.mini_toolbar_pos = (x, y);
                                }
                            }
                            _ => {
                                self.update_selection_head(hit, mods.shift);
                                self.drag_mode = DragMode::SelectText;
                            }
                        }
                    }
                }
                break;
            }
            page_top_px += ph + Self::PAGE_GAP_PX;
        }
    }

    fn handle_context_menu(&mut self, x: f32, y: f32) {
        self.active_popover = None;
        self.show_mini_toolbar = false;
        self.keytips_active = false;
        if self.backstage_open || self.modal_dialog.is_some() {
            return;
        }
        let frame = build_word_ui_frame(self);
        if !frame.canvas_rect.contains(x, y) {
            self.context_menu = None;
            return;
        }
        let object = frame.hits.iter().rev().find_map(|h| match &h.action {
            WidgetAction::ObjectSelect(f) if self.hit_covers(h, x, y) => Some(f.object),
            _ => None,
        });
        if let Some(object) = object {
            self.select_object(object);
            self.context_menu = Some(ContextMenuState {
                x,
                y,
                spell_target: None,
                in_table: false,
                object: Some(object),
            });
            return;
        }
        self.deselect_object();
        let dpi = self.effective_dpi();
        let mut page_top_px = frame.canvas_rect.y + Self::PAGE_GAP_PX - self.scroll_y_px;
        let mut hit_pos: Option<DocPos> = None;
        for page in &self.layout.pages {
            let pw = page.width.to_px_f32(dpi);
            let ph = page.height.to_px_f32(dpi);
            let page_left_px = frame.canvas_rect.x + ((frame.canvas_rect.w - pw) * 0.5).max(20.0);
            if y >= page_top_px && y <= page_top_px + ph {
                let local_x = Twip::from_px_f32((x - page_left_px).max(0.0), dpi);
                let local_y = Twip::from_px_f32((y - page_top_px).max(0.0), dpi);
                let point = PointTwip {
                    x: local_x,
                    y: local_y,
                };
                hit_pos = if self.editing_header_footer {
                    self.margin_text_at(page.page_index, point)
                } else {
                    self.layout.hit_test(page.page_index, point)
                };
                break;
            }
            page_top_px += ph + Self::PAGE_GAP_PX;
        }

        let mut spell_target = None;
        if let Some(pos) = hit_pos {
            // If user didn't already select text, move caret to right-click location
            if self.doc.selection.is_collapsed() {
                self.doc.selection = Selection::caret(pos);
            }
            // Check if right-clicked word is misspelled (and lazily compute suggestions ONLY now!)
            let matching_issue = self
                .spell_issues
                .iter()
                .find(|iss| {
                    iss.paragraph == pos.paragraph
                        && pos.byte_offset >= iss.start
                        && pos.byte_offset <= iss.end
                })
                .cloned();
            if let Some(iss) = matching_issue {
                let suggestions = self.spell_checker.suggest(&iss.word, &iss.lang, 5);
                spell_target = Some(SpellMenuTarget {
                    para: iss.paragraph,
                    start: iss.start,
                    end: iss.end,
                    word: iss.word,
                    suggestions,
                });
            }
        }
        let in_table = self
            .find_containing_table(self.doc.selection.head.paragraph)
            .is_some();
        self.context_menu = Some(ContextMenuState {
            x,
            y,
            spell_target,
            in_table,
            object: None,
        });
    }

    fn handle_pointer_move(&mut self, x: f32, y: f32) {
        match self.drag_mode {
            DragMode::None => {}
            DragMode::Field(id) => self.drag_in_field(id, x),
            DragMode::FileList { top, height } => self.drag_file_list(y, top, height),
            DragMode::SelectText => {
                let frame = build_word_ui_frame(self);
                let dpi = self.effective_dpi();
                let mut page_top_px = frame.canvas_rect.y + Self::PAGE_GAP_PX - self.scroll_y_px;
                for page in &self.layout.pages {
                    let pw = page.width.to_px_f32(dpi);
                    let ph = page.height.to_px_f32(dpi);
                    let page_left_px =
                        frame.canvas_rect.x + ((frame.canvas_rect.w - pw) * 0.5).max(20.0);
                    if y >= page_top_px && y <= page_top_px + ph {
                        let local_x = Twip::from_px_f32((x - page_left_px).max(0.0), dpi);
                        let local_y = Twip::from_px_f32((y - page_top_px).max(0.0), dpi);
                        let point = PointTwip {
                            x: local_x,
                            y: local_y,
                        };
                        let index = page.page_index;
                        let hit = if self.editing_header_footer {
                            let anchor = self.doc.selection.anchor.paragraph;
                            let hit = self.layout.hit_test_margins(index, point);
                            hit.filter(|p| p.paragraph == anchor)
                        } else {
                            self.layout.hit_test(index, point)
                        };
                        if let Some(hit) = hit {
                            self.doc.selection.head = hit;
                        }
                        break;
                    }
                    page_top_px += ph + Self::PAGE_GAP_PX;
                }
            }
            DragMode::RulerFirstLine { last_x } => {
                let dx_px = x - last_x;
                if dx_px.abs() >= 2.0 {
                    let delta = Twip::from_px_f32(dx_px, self.effective_dpi());
                    self.drag_mode = DragMode::RulerFirstLine { last_x: x };
                    self.handle_event(UiEvent::RulerDragFirstLineIndent {
                        delta,
                        timestamp_ms: 1000,
                    });
                }
            }
            DragMode::RulerLeftIndent { last_x } => {
                let dx_px = x - last_x;
                if dx_px.abs() >= 2.0 {
                    let delta = Twip::from_px_f32(dx_px, self.effective_dpi());
                    self.drag_mode = DragMode::RulerLeftIndent { last_x: x };
                    let para = self.doc.selection.head.paragraph;
                    if let Some(p) = self.doc.paragraph(para) {
                        let mut props = p.props.clone();
                        let cur = props.indent_left.unwrap_or(Twip::ZERO);
                        props.indent_left = Some((cur + delta).max_zero());
                        let tx = Transaction::new(
                            "Ruler Left Indent",
                            vec![DocOp::SetParagraphProps { para, props }],
                        )
                        .with_coalesce(CoalesceKey::RulerDrag { para }, 1000);
                        self.commit_tx(tx);
                    }
                }
            }
            DragMode::Scrollbar { canvas_top } => {
                self.update_scroll_from_pointer_y(y, canvas_top);
            }
            DragMode::ZoomSlider { slider_x } => {
                self.update_zoom_from_slider_x(x, slider_x);
            }
            DragMode::Object(_) => self.update_object_drag(x, y),
            DragMode::TableResizeCol {
                table_id,
                col_idx,
                last_x,
            } => {
                let dx = x - last_x;
                if dx.abs() >= 2.0 {
                    let delta = Twip::from_px_f32(dx, self.effective_dpi());
                    self.drag_mode = DragMode::TableResizeCol {
                        table_id,
                        col_idx,
                        last_x: x,
                    };
                    self.resize_table_column(table_id, col_idx, delta);
                }
            }
            DragMode::TableResizeRow {
                table_id,
                row_idx,
                last_y,
            } => {
                let dy = y - last_y;
                if dy.abs() >= 2.0 {
                    let delta = Twip::from_px_f32(dy, self.effective_dpi());
                    self.drag_mode = DragMode::TableResizeRow {
                        table_id,
                        row_idx,
                        last_y: y,
                    };
                    self.resize_table_row(table_id, row_idx, delta);
                }
            }
            DragMode::TableResizeCorner {
                table_id,
                last_x,
                last_y,
            } => {
                let dx = x - last_x;
                let dy = y - last_y;
                if dx.abs() >= 2.0 || dy.abs() >= 2.0 {
                    let dpi = self.effective_dpi();
                    let dx_tw = Twip::from_px_f32(dx, dpi);
                    let dy_tw = Twip::from_px_f32(dy, dpi);
                    self.drag_mode = DragMode::TableResizeCorner {
                        table_id,
                        last_x: x,
                        last_y: y,
                    };
                    self.resize_table_corner(table_id, dx_tw, dy_tw);
                }
            }
        }
    }

    pub(crate) fn resize_table_column(&mut self, table_id: NodeId, col_idx: usize, delta: Twip) {
        // Seed `grid_cols` from laid-out widths if empty so resizing works smoothly on AutoFit tables
        let laid_widths = self
            .layout
            .pages
            .iter()
            .flat_map(|p| p.tables.iter())
            .find(|t| t.table_id == table_id)
            .map(|t| t.col_widths.clone());
        self.remember_table_before_drag(table_id);
        if let Some(tbl) = self.doc.tables.get_mut(&table_id) {
            if tbl.grid_cols.is_empty()
                && let Some(lw) = laid_widths
            {
                tbl.grid_cols = lw;
            }
            if col_idx < tbl.grid_cols.len() {
                tbl.auto_fit = kata_model::TableAutoFit::Fixed;
                let min_w = Twip(480);
                let old_w = tbl.grid_cols[col_idx];
                let new_w = Twip((old_w.0 + delta.0).max(min_w.0));
                let applied = new_w.0 - old_w.0;
                tbl.grid_cols[col_idx] = new_w;
                // Balance adjacent right column when dragging an internal divider (classic Word behavior)
                if col_idx + 1 < tbl.grid_cols.len() {
                    let next_w = Twip((tbl.grid_cols[col_idx + 1].0 - applied).max(min_w.0));
                    tbl.grid_cols[col_idx + 1] = next_w;
                }
                self.relayout();
            }
        }
    }

    pub(crate) fn resize_table_row(&mut self, table_id: NodeId, row_idx: usize, delta: Twip) {
        let laid_h = self
            .layout
            .pages
            .iter()
            .flat_map(|p| p.tables.iter())
            .find(|t| t.table_id == table_id)
            .and_then(|t| {
                t.row_indices
                    .iter()
                    .position(|&ri| ri == row_idx)
                    .and_then(|pos| t.row_heights.get(pos).copied())
            });
        self.remember_table_before_drag(table_id);
        if let Some(tbl) = self.doc.tables.get_mut(&table_id)
            && let Some(row) = tbl.rows.get_mut(row_idx)
        {
            let base_h = row.height.or(laid_h).unwrap_or(Twip(320));
            row.height = Some(Twip((base_h.0 + delta.0).clamp(240, 7200)));
            self.relayout();
        }
    }

    pub(crate) fn resize_table_corner(&mut self, table_id: NodeId, dx: Twip, dy: Twip) {
        let laid_info = self
            .layout
            .pages
            .iter()
            .flat_map(|p| p.tables.iter())
            .find(|t| t.table_id == table_id)
            .map(|t| (t.col_widths.clone(), t.row_heights.clone()));
        self.remember_table_before_drag(table_id);
        if let Some(tbl) = self.doc.tables.get_mut(&table_id) {
            if tbl.grid_cols.is_empty()
                && let Some((lw, _)) = &laid_info
            {
                tbl.grid_cols.clone_from(lw);
            }
            tbl.auto_fit = kata_model::TableAutoFit::Fixed;
            let n_cols = tbl.grid_cols.len().max(1) as i32;
            let per_col = dx.0 / n_cols;
            for cw in &mut tbl.grid_cols {
                *cw = Twip((cw.0 + per_col).clamp(480, 9360));
            }
            let n_rows = tbl.rows.len().max(1) as i32;
            let per_row = dy.0 / n_rows;
            for (ri, row) in tbl.rows.iter_mut().enumerate() {
                let base_h = row
                    .height
                    .or_else(|| laid_info.as_ref().and_then(|(_, rhs)| rhs.get(ri).copied()))
                    .unwrap_or(Twip(320));
                row.height = Some(Twip((base_h.0 + per_row).clamp(240, 7200)));
            }
            self.relayout();
        }
    }

    pub(crate) fn apply_format_painter_if_active(&mut self) -> bool {
        let captured = match &self.format_painter {
            FormatPainterState::Inactive => return false,
            FormatPainterState::Single(rp) | FormatPainterState::Sticky(rp) => rp.clone(),
        };
        let is_single = matches!(self.format_painter, FormatPainterState::Single(_));
        self.toggle_run_format(|_, delta| {
            *delta = captured;
        });
        if is_single {
            self.format_painter = FormatPainterState::Inactive;
        }
        self.status_message = Some("Applied Format Painter styling".into());
        true
    }

    fn select_word_at(&mut self, pos: DocPos) {
        let Some(p) = self.doc.paragraph(pos.paragraph) else {
            return;
        };
        let text = p.plain_text();
        let bytes = text.as_bytes();
        let off = pos.byte_offset.min(text.len());
        let mut start = off;
        while start > 0 && !bytes[start - 1].is_ascii_whitespace() {
            start = p.prev_grapheme_boundary(start);
        }
        let mut end = off;
        while end < text.len() && !bytes[end].is_ascii_whitespace() {
            end = p.next_grapheme_boundary(end);
        }
        self.doc.selection = Selection {
            anchor: DocPos::body(pos.paragraph, start),
            head: DocPos::body(pos.paragraph, end),
        };
    }

    fn select_paragraph(&mut self, para: kata_primitives::NodeId) {
        let len = self
            .doc
            .paragraph(para)
            .map_or(0, kata_model::Paragraph::logical_len);
        self.doc.selection = Selection {
            anchor: DocPos::body(para, 0),
            head: DocPos::body(para, len),
        };
    }

    pub(crate) fn update_selection_head(&mut self, pos: DocPos, extend: bool) {
        self.pending_run_props = None;
        if extend || self.extending {
            self.doc.selection.head = pos;
        } else {
            self.doc.selection = Selection::caret(pos);
        }
        self.ensure_caret_visible();
    }

    pub(crate) fn handle_ribbon_command(&mut self, cmd: RibbonCommand) {
        let edits = self.edits_made;
        let action = WidgetAction::Ribbon(cmd.clone());
        self.run_ribbon_command(cmd);
        self.remember_edit(action, edits);
    }

    fn run_ribbon_command(&mut self, cmd: RibbonCommand) {
        match cmd {
            RibbonCommand::Undo => {
                if let Ok(true) = self.doc.undo() {
                    self.dirty_since_save = true;
                    self.status_message = None;
                    self.relayout();
                }
            }
            RibbonCommand::Redo => {
                if let Ok(true) = self.doc.redo() {
                    self.dirty_since_save = true;
                    self.status_message = None;
                    self.relayout();
                }
            }
            RibbonCommand::ToggleBold => self.toggle_run_format(|cur, delta| {
                delta.bold = if cur.bold {
                    ToggleProp::ForceOff
                } else {
                    ToggleProp::ToggleOn
                };
            }),
            RibbonCommand::ToggleItalic => self.toggle_run_format(|cur, delta| {
                delta.italic = if cur.italic {
                    ToggleProp::ForceOff
                } else {
                    ToggleProp::ToggleOn
                };
            }),
            RibbonCommand::ToggleUnderline => self.toggle_run_format(|cur, delta| {
                delta.underline = Some(if cur.underline == UnderlineStyle::None {
                    UnderlineStyle::Single
                } else {
                    UnderlineStyle::None
                });
            }),
            RibbonCommand::Align(alignment) => {
                self.edit_paragraphs("Align Paragraph", |props| {
                    props.alignment = Some(alignment);
                });
            }
            RibbonCommand::LineSpacing(ls) => {
                self.edit_paragraphs("Line Spacing", |props| {
                    props.line_spacing = Some(ls);
                });
            }
            RibbonCommand::ApplyStyle(style_id) => {
                let sel = self.doc.selection;
                // Linked Style Word Rule (TC-STY-007): partial selection applies linked char style!
                if !sel.is_collapsed()
                    && sel.anchor.paragraph == sel.head.paragraph
                    && let Some(p) = self.doc.paragraph(sel.head.paragraph)
                {
                    let lo = sel.anchor.byte_offset.min(sel.head.byte_offset);
                    let hi = sel.anchor.byte_offset.max(sel.head.byte_offset);
                    if (lo > 0 || hi < p.logical_len())
                        && let Some(char_id) = self.doc.styles.linked_char_style(&style_id)
                    {
                        self.commit_tx(Transaction::new(
                            "Apply Linked Character Style",
                            vec![DocOp::FormatRange {
                                para: sel.head.paragraph,
                                start: lo,
                                end: hi,
                                delta: RunProps {
                                    char_style: Some(char_id),
                                    ..RunProps::default()
                                },
                            }],
                        ));
                        return;
                    }
                }
                self.edit_paragraphs("Apply Paragraph Style", |props| {
                    props.style_id = Some(style_id.clone());
                });
            }
            RibbonCommand::ClearDirectCharFormat => {
                let sel = self.doc.selection;
                let one_paragraph = sel.anchor.paragraph == sel.head.paragraph;
                let paras = self.selected_paragraphs();
                let head_first = paras.first() == Some(&sel.head.paragraph);
                let (first, last) = if head_first {
                    (sel.head, sel.anchor)
                } else {
                    (sel.anchor, sel.head)
                };
                let ops = paras
                    .into_iter()
                    .filter_map(|para| {
                        let len = self.doc.paragraph(para)?.logical_len();
                        let (start, end) = if sel.is_collapsed() {
                            (0, len)
                        } else if one_paragraph {
                            let (a, b) = (first.byte_offset, last.byte_offset);
                            (a.min(b), a.max(b))
                        } else if para == first.paragraph {
                            (first.byte_offset, len)
                        } else if para == last.paragraph {
                            (0, last.byte_offset)
                        } else {
                            (0, len)
                        };
                        (start < end).then_some(DocOp::ClearDirectRunFormat { para, start, end })
                    })
                    .collect::<Vec<_>>();
                if !ops.is_empty() {
                    self.commit_tx(Transaction::new("Clear Direct Character Formatting", ops));
                }
            }
            RibbonCommand::ClearDirectParaFormat => {
                let paras = self.selected_paragraphs().into_iter();
                let ops = paras.map(|para| DocOp::ClearDirectParagraphFormat { para });
                self.commit_tx(Transaction::new(
                    "Clear Direct Paragraph Formatting",
                    ops.collect(),
                ));
            }
            RibbonCommand::InsertPageBreak => self.insert_page_break(),
            RibbonCommand::Cut if self.selected_float.is_some() => self.copy_selected_float(true),
            RibbonCommand::Copy if self.selected_float.is_some() => self.copy_selected_float(false),
            RibbonCommand::Cut => {
                self.handle_ribbon_command(RibbonCommand::Copy);
                self.handle_backspace(0);
            }
            RibbonCommand::SelectAll => {
                let ids = self.doc.all_editable_paragraph_ids();
                if let (Some(&first), Some(&last)) = (ids.first(), ids.last()) {
                    let end_len = self
                        .doc
                        .paragraph(last)
                        .map_or(0, kata_model::Paragraph::logical_len);
                    self.doc.selection = Selection {
                        anchor: DocPos::body(first, 0),
                        head: DocPos::body(last, end_len),
                    };
                }
            }
            RibbonCommand::Copy => {
                if let Some(bundle) = ClipboardBundle::from_selection(&self.doc, self.doc.selection)
                {
                    self.store_clipboard(bundle);
                }
            }
            RibbonCommand::Paste(mode) => {
                self.selected_float = None;
                let bundle = match self.paste_source() {
                    PasteSource::Bundle(b) => Some(b),
                    PasteSource::Picture(png) => {
                        self.insert_picture_bytes(png, "Pasted picture");
                        None
                    }
                    PasteSource::Nothing => None,
                };
                if let Some(b) = bundle {
                    self.paste_bundle(&b, mode);
                }
            }
            RibbonCommand::ToggleFormattingMarks => {
                self.show_formatting_marks = !self.show_formatting_marks;
            }
            RibbonCommand::SetZoom(z) => {
                self.zoom_percent = z.clamp(10, 500);
            }
            RibbonCommand::SetTheme(t) => self.theme = t,
            RibbonCommand::SetViewMode(m) => self.view_mode = m,
            RibbonCommand::SelectTab(tab) => self.active_tab = tab,
            RibbonCommand::InsertTable { rows, cols } => {
                let para = self.doc.selection.head.paragraph;
                let (sec_idx, blk_idx) = self
                    .doc
                    .find_paragraph_location(para)
                    .map_or((0, self.doc.sections[0].blocks.len()), |(s, b)| (s, b + 1));
                if let Ok(tid) =
                    self.doc
                        .insert_table_grid(sec_idx, blk_idx, rows, cols, Vec::new())
                {
                    // Always guarantee an editable paragraph directly below the table (just like Word!)
                    let _ = self.ensure_paragraph_after_table(tid);
                    if let Some(Block::Paragraph(first_cell_p)) = self
                        .doc
                        .tables
                        .get(&tid)
                        .and_then(|t| t.rows.first())
                        .and_then(|r| r.cells.first())
                        .and_then(|c| c.blocks.first())
                        .copied()
                    {
                        self.doc.selection = Selection::caret(DocPos::body(first_cell_p, 0));
                    }
                    self.edited();
                }
            }
            RibbonCommand::ToggleBullets => self.toggle_list_by_id(1),
            RibbonCommand::ToggleNumbering => self.toggle_list_by_id(2),
            RibbonCommand::ToggleTrackChanges => {
                let next = !self.doc.track_changes;
                let author = self.doc.track_author.clone();
                self.commit_tx(Transaction::new(
                    "Toggle Track Changes",
                    vec![DocOp::SetTrackChanges {
                        enabled: next,
                        author,
                    }],
                ));
            }
            RibbonCommand::SetMarkupMode(mode) => {
                self.commit_tx(Transaction::new(
                    "Set Markup Mode",
                    vec![DocOp::SetMarkupMode { mode }],
                ));
            }
            RibbonCommand::AcceptAllChanges => {
                if self.doc.accept_revisions(None).is_ok() {
                    self.edited();
                }
            }
            RibbonCommand::RejectAllChanges => {
                if self.doc.reject_revisions(None).is_ok() {
                    self.edited();
                }
            }
            RibbonCommand::AddComment { author, text } => {
                let sel = self.doc.selection;
                let next_id = self.doc.comments.keys().next_back().copied().unwrap_or(0) + 1;
                let (s_para, s_off, e_para, e_off) = if sel.anchor.paragraph == sel.head.paragraph {
                    (
                        sel.anchor.paragraph,
                        sel.anchor.byte_offset.min(sel.head.byte_offset),
                        sel.head.paragraph,
                        sel.anchor.byte_offset.max(sel.head.byte_offset),
                    )
                } else {
                    (
                        sel.anchor.paragraph,
                        sel.anchor.byte_offset,
                        sel.head.paragraph,
                        sel.head.byte_offset,
                    )
                };
                self.commit_tx(Transaction::new(
                    "Add Comment",
                    vec![DocOp::UpsertComment {
                        comment: Comment {
                            id: next_id,
                            parent_id: None,
                            author,
                            timestamp: crate::commands::now(),
                            text,
                            resolved: false,
                            start_para: s_para,
                            start_offset: s_off,
                            end_para: e_para,
                            end_offset: e_off,
                        },
                    }],
                ));
            }
            RibbonCommand::SelectFloat(fid) => {
                self.selected_float = fid;
                self.leave_picture_tab();
            }
            RibbonCommand::EditHeaderFooter(true) => self.editing_header_footer = true,
            RibbonCommand::EditHeaderFooter(false) => self.close_margin_text(),
            RibbonCommand::ToggleNavigationPane => {
                self.show_navigation_pane = !self.show_navigation_pane;
            }
        }
    }

    pub(crate) fn toggle_run_format<F>(&mut self, build_delta: F)
    where
        F: FnOnce(&ResolvedRunProps, &mut RunProps),
    {
        let sel = self.doc.selection;
        let resolved = self.active_resolved_run_props();
        let mut delta = RunProps::default();
        build_delta(&resolved, &mut delta);

        // Collapsed caret: update pending typing properties immediately (just like Microsoft Word!)
        if sel.is_collapsed() {
            let entry = self.pending_run_props.get_or_insert_with(RunProps::default);
            entry.apply_delta(&delta);
            return;
        }

        if sel.anchor.paragraph == sel.head.paragraph {
            let para = sel.head.paragraph;
            let lo = sel.anchor.byte_offset.min(sel.head.byte_offset);
            let hi = sel.anchor.byte_offset.max(sel.head.byte_offset);
            self.commit_tx(Transaction::new(
                "Format Run",
                vec![DocOp::FormatRange {
                    para,
                    start: lo,
                    end: hi,
                    delta,
                }],
            ));
            return;
        }

        // Multi-paragraph / multi-cell selection: format every spanned paragraph atomically!
        let ids = self.doc.all_editable_paragraph_ids();
        let Some(ia) = ids.iter().position(|&id| id == sel.anchor.paragraph) else {
            return;
        };
        let Some(ih) = ids.iter().position(|&id| id == sel.head.paragraph) else {
            return;
        };
        let (s_idx, s_off, e_idx, e_off) = if ia <= ih {
            (ia, sel.anchor.byte_offset, ih, sel.head.byte_offset)
        } else {
            (ih, sel.head.byte_offset, ia, sel.anchor.byte_offset)
        };
        let mut ops = Vec::new();
        for (k, &pid) in ids[s_idx..=e_idx].iter().enumerate() {
            let abs = s_idx + k;
            let plen = self
                .doc
                .paragraph(pid)
                .map_or(0, kata_model::Paragraph::logical_len);
            let lo = if abs == s_idx { s_off } else { 0 };
            let hi = if abs == e_idx { e_off } else { plen };
            if lo < hi {
                ops.push(DocOp::FormatRange {
                    para: pid,
                    start: lo,
                    end: hi,
                    delta: delta.clone(),
                });
            }
        }
        if !ops.is_empty() {
            self.commit_tx(Transaction::new("Format Multi-Paragraph Selection", ops));
        }
    }

    /// Exports a localized `accesskit::TreeUpdate` describing Ribbon controls and active paragraph (`TC-UI-006`).
    pub fn build_accesskit_tree(&self) -> TreeUpdate {
        use crate::i18n::Translator;

        let root_id = A11yNodeId(1);
        let ribbon_id = A11yNodeId(2);
        let bold_btn_id = A11yNodeId(3);
        let doc_id = A11yNodeId(4);
        let italic_btn_id = A11yNodeId(5);
        let underline_btn_id = A11yNodeId(6);

        let rstate = self.ribbon_state();
        let loc = self.locale;

        let mut root = A11yNode::new(Role::Window);
        root.set_label(Translator::t(loc, "app.title"));
        root.set_children(vec![ribbon_id, doc_id]);

        let mut ribbon = A11yNode::new(Role::Toolbar);
        ribbon.set_label(Translator::t(loc, "ribbon.home"));
        ribbon.set_children(vec![bold_btn_id, italic_btn_id, underline_btn_id]);

        let mut bold_btn = A11yNode::new(Role::Button);
        bold_btn.set_label(Translator::t(loc, "ribbon.bold"));
        bold_btn.set_toggled(if rstate.is_bold {
            Toggled::True
        } else {
            Toggled::False
        });

        let mut italic_btn = A11yNode::new(Role::Button);
        italic_btn.set_label(Translator::t(loc, "ribbon.italic"));
        italic_btn.set_toggled(if rstate.is_italic {
            Toggled::True
        } else {
            Toggled::False
        });

        let mut underline_btn = A11yNode::new(Role::Button);
        underline_btn.set_label(Translator::t(loc, "ribbon.underline"));
        underline_btn.set_toggled(if rstate.is_underline {
            Toggled::True
        } else {
            Toggled::False
        });

        let active_para_id = self.doc.selection.head.paragraph;
        let active_text = self
            .doc
            .paragraph(active_para_id)
            .map(kata_model::Paragraph::plain_text)
            .unwrap_or_default();
        let mut doc_node = A11yNode::new(Role::Document);
        doc_node.set_label(Translator::t(loc, "canvas.label"));
        doc_node.set_value(active_text);

        TreeUpdate {
            nodes: vec![
                (root_id, root),
                (ribbon_id, ribbon),
                (bold_btn_id, bold_btn),
                (doc_id, doc_node),
                (italic_btn_id, italic_btn),
                (underline_btn_id, underline_btn),
            ],
            tree: Some(TreeInfo::new(root_id)),
            tree_id: TreeId::ROOT,
            focus: doc_id,
        }
    }

    /// Renders the full Microsoft Word–grade Kata desktop window (Title/QAT Bar, Fluent Multi-Tab
    /// Ribbon, Horizontal Ruler, Navigation/Comments Panes, Paginated WYSIWYG Canvas with media,
    /// Selection Highlights, Spellcheck Squiggles, Caret, Scrollbar, Find Bar, Popovers, Backstage,
    /// and Status Bar) into an RGBA8 image via `vello_cpu`.
    pub fn render_frame_rgba(&self, renderer: &mut CpuPageRenderer) -> RgbaImage {
        let pal = WordPalette::for_theme(self.theme);
        let frame = build_word_ui_frame(self);
        let page_draws = self.visible_page_draws(&frame.canvas_rect);

        renderer.render_viewport_with_media_to_rgba(
            self.viewport_width,
            self.viewport_height,
            pal.canvas_bg,
            &frame.behind,
            &page_draws,
            &frame.page_overlays,
            &frame.front,
            self.layout_engine.fonts(),
            self.shown_media(),
        )
    }

    /// Zero-allocation desktop render directly into `softbuffer`'s XRGB slice; returns the built
    /// hit-target registry & canvas rect so `desktop.rs` can hit-test cursor icons without rebuilding UI.
    pub fn render_frame_into_xrgb(
        &self,
        renderer: &mut CpuPageRenderer,
        dst_xrgb: &mut [u32],
    ) -> (Vec<crate::widgets::HitTarget>, crate::widgets::UiRect) {
        let pal = WordPalette::for_theme(self.theme);
        let frame = build_word_ui_frame(self);
        let page_draws = self.visible_page_draws(&frame.canvas_rect);

        renderer.render_viewport_with_media_into_xrgb(
            self.viewport_width,
            self.viewport_height,
            pal.canvas_bg,
            &frame.behind,
            &page_draws,
            &frame.page_overlays,
            &frame.front,
            self.layout_engine.fonts(),
            self.shown_media(),
            dst_xrgb,
        );
        (frame.hits, frame.canvas_rect)
    }

    fn shown_media(&self) -> &std::collections::BTreeMap<String, Vec<u8>> {
        match self.print.as_ref().filter(|_| self.backstage_open) {
            Some(panel) => &panel.doc.media,
            None => &self.doc.media,
        }
    }

    fn visible_page_draws(
        &self,
        canvas_rect: &crate::widgets::UiRect,
    ) -> Vec<(&kata_layout::PageDisplayList, f32, f32, f32)> {
        let dpi = self.effective_dpi();
        let mut page_draws: Vec<(&kata_layout::PageDisplayList, f32, f32, f32)> = Vec::new();
        if let Some(panel) = self.print.as_ref().filter(|_| self.backstage_open) {
            let (vw, vh) = (self.viewport_width as f32, self.viewport_height as f32);
            for (n, x, y, dpi) in panel.preview(vw, vh).map_or_else(Vec::new, |p| p.pages) {
                page_draws.push((&panel.layout.pages[n].display_list, x, y, dpi));
            }
        }
        if !self.backstage_open {
            let canvas_top = canvas_rect.y;
            let canvas_bottom = canvas_rect.y + canvas_rect.h;
            let mut page_y = canvas_top + Self::PAGE_GAP_PX - self.scroll_y_px;
            for page in &self.layout.pages {
                let pw = page.width.to_px_f32(dpi);
                let ph = page.height.to_px_f32(dpi);
                let px = canvas_rect.x + ((canvas_rect.w - pw) * 0.5).max(20.0);
                if page_y + ph >= canvas_top && page_y <= canvas_bottom {
                    page_draws.push((&page.display_list, px, page_y, dpi));
                }
                page_y += ph + Self::PAGE_GAP_PX;
            }
        }
        page_draws
    }
}
