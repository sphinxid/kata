use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use kata_io::{ClipboardBundle, PasteMode};
use kata_layout::{FontDatabase, LayoutEngine, LayoutSnapshot};
use kata_model::{
    Alignment, Block, CoalesceKey, Comment, DocOp, DocPos, Document, InlineKind, LineSpacing,
    MarkupDisplayMode, ResolvedRunProps, RunProps, Selection, TabAlignment, TabLeader, TabStop,
    Table, ToggleProp, Transaction, UnderlineStyle,
};
use kata_primitives::{Line240, NodeId, PointTwip, Twip};
use kata_render::{CpuPageRenderer, Frame, PagePlace, RgbaImage};
use kata_review::{DocumentStats, KnownText, SearchMatch, SpellChecker, SpellIssue};
use taffy::prelude::*;

use crate::file_panel::{BrowserRequest, FileBrowserState};
use crate::form::Form;
use crate::forms::{FormKind, Target};
use crate::object_geometry::{ObjectDrag, ObjectRef, ObjectState};
use crate::outline::OutlineCommand;
use crate::overlays::{
    ContextMenuState, ModalDialogKind, SpellMenuTarget, filtered_palette_commands,
};
use crate::page_view::{MarginSide, PageFlow, Split};
use crate::shape_edit::{DrawDrag, HandleDrag};
use crate::text_field::FieldId;
use crate::theme::WordPalette;
use crate::widgets::{
    ActivePopover, BackstageSection, InlineModalKind, RIBBON_TOTAL_H, RULER_H, STATUS_BAR_H,
    WidgetAction, build_word_ui_frame,
};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
    Draw,
    Design,
    Layout,
    References,
    Mailings,
    Review,
    View,
    Developer,
    // Contextual Tabs (`TC-UI-005`)
    TableDesign,
    TableLayout,
    ChartDesign,
    SmartArtDesign,
    PictureFormat,
    BackgroundRemoval,
    ShapeFormat,
    HeaderFooter,
    Equation,
    Outlining,
    /// A tab that the user made, by its place in the settings.
    Own(u8),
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
    Outline,
    /// Pages made for the screen, to be read
    Read,
    /// The same with help for reading
    Immersive,
}

#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum DragMode {
    /// Selecting in an equation
    Equation,
    /// Choosing cells of a sheet in a dialog
    Cells,
    #[default]
    None,
    /// In the "Colors" dialog
    Spectrum {
        light: bool,
    },
    SelectText,
    /// Selecting a block with Alt held.
    SelectBlock(crate::marked::BlockStart),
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
    /// Drawing something new on the page.
    Draw(DrawDrag),
    /// Drawing or erasing lines of tables.
    TableTool,
    /// Moving a yellow handle of a shape.
    ShapeHandle,
    /// Marking what belongs to the background of a picture.
    Background,
    /// Using a pen, the eraser or the lasso.
    Ink,
    /// Drawing the outline of a new shape.
    Outline,
    SideScroll,
    SplitBar,
    Margin(MarginSide),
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
    /// Leaves an empty document.
    CloseDocument,
    NewTemplate(crate::templates::StarterTemplate),
    Open(PathBuf),
    UseTemplate(PathBuf),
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
    pub scroll_x_px: f32,
    pub page_flow: PageFlow,
    pub split: Option<Split>,
    /// Lines on the page to place objects by.
    pub show_grid: bool,
    /// Nothing but pages shows.
    pub full_screen: bool,
    pub stats: DocumentStats,
    /// Counts and misspelled words of the paragraphs that did not change.
    pub(crate) known_text: KnownText,
    pub dirty_since_save: bool,
    /// Table as it was before the running border drag.
    pub(crate) table_before_drag: Option<Table>,
    /// Counts how often a different document was opened, so that recovery starts over with it.
    pub document_generation: u64,
    pub active_tab: RibbonTab,
    pub selected_float: Option<u32>,
    /// Further selected objects.
    pub also_selected: Vec<u32>,
    /// The shape that was clicked in a diagram.
    pub(crate) diagram_entry: Option<(ObjectRef, usize)>,
    /// Whether one object of a group is selected, and not the group.
    pub(crate) inside_group: bool,
    /// The objects of a running drag as they were before.
    pub(crate) drag_members: Vec<(u32, ObjectState)>,
    /// First object that shows in the selection pane.
    pub(crate) pane_scroll: usize,
    /// Where a gallery opens.
    /// Left and upper edge of the open menu.
    pub(crate) menu_place: (f32, f32),
    /// The control that the cursor at an edge is in, as long as it stays there.
    pub(crate) control_side: Option<(Option<u32>, Selection)>,
    /// A control that is selected with everything in it.
    pub(crate) chosen_control: Option<(u32, Selection)>,
    pub(crate) control_menu: Option<crate::control_edit::ControlMenu>,
    /// The control that the chosen picture is for.
    pub(crate) control_target: Option<u32>,
    /// Shows where controls start and end, and changes their hints.
    pub design_mode: bool,
    pub(crate) handle_drag: Option<HandleDrag>,
    /// The object of a group that a click without moving selects.
    pub(crate) click_into: Option<u32>,
    /// Whether the handles of the selected picture move the edges of its visible part.
    pub cropping: bool,
    /// Choosing what belongs to the background of a picture.
    pub background: Option<crate::background_tool::BackgroundTool>,
    pub(crate) crop_before: Option<kata_model::ImageCrop>,
    /// What the next drag on the page draws.
    pub drawing: Option<crate::shape_edit::Drawing>,
    /// The outline that is being drawn point by point.
    pub(crate) by_hand: Option<crate::freehand::HandOutline>,
    pub ink: crate::ink_edit::InkState,
    pub(crate) copied_objects: Vec<crate::shape_edit::PackedObject>,
    pub(crate) copied_cells: Option<crate::commands::CopiedCells>,
    /// What the next drags on tables do.
    pub table_tool: Option<crate::table_draw::TableTool>,
    /// The line that they and the Borders menu use.
    pub table_pen: kata_model::BorderSpec,
    pub(crate) table_stroke: Option<crate::table_draw::Stroke>,
    /// Shows lines between cells without a border.
    pub show_gridlines: bool,
    /// The list of all objects at the right.
    pub side_pane: Option<crate::side_panes::SidePane>,
    pub(crate) all_styles_in_pane: bool,
    /// What was copied, the newest first.
    pub clips: Vec<ClipboardBundle>,
    /// Formatting taken with "Copy Formatting".
    pub(crate) copied_format: Option<RunProps>,
    pub held_modifiers: Modifiers,
    /// Off for headless controllers so that tests neither read nor overwrite the user's clipboard.
    /// Whether copying and screenshots use the desktop. Tests keep to themselves.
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
    /// Embedded files that other programs have open.
    pub(crate) lent: Vec<crate::embed_edit::Lent>,
    pub(crate) edits_made: u64,
    /// Where the document was edited last, the latest at the end.
    pub(crate) edit_places: Vec<DocPos>,
    /// Pieces cut one after another, to be inserted together.
    pub(crate) spike: Vec<ClipboardBundle>,
    /// First entry shown in the open menu, command list or dialog, see [`Self::popup_list`].
    pub menu_scroll: usize,
    /// What was typed in the open font menu, and the entry that Enter chooses.
    pub(crate) font_typed: String,
    pub(crate) font_choice: Option<usize>,
    pub show_navigation_pane: bool,
    pub nav_tab: crate::nav_pane::NavTab,
    pub(crate) nav_scroll: f32,
    /// The first comment in the pane, once the wheel moved the list.
    pub(crate) comments_scroll: Option<usize>,
    /// How far from a margin its mark was pressed.
    pub(crate) margin_grab: f32,
    /// How far the ribbon of a tab is turned in a narrow window.
    pub(crate) ribbon_turn: (RibbonTab, f32),
    /// The zoom of the pages while another view is on.
    pub(crate) paper_zoom: Option<u16>,
    /// Documents open in windows of their own.
    pub many_windows: bool,
    pub(crate) window_request: Option<crate::workspace::WindowRequest>,
    pub windows: crate::workspace::WindowList,
    /// How often the pages were made anew.
    pub(crate) layouts_made: u64,
    /// How often the settings were changed.
    pub(crate) settings_saved: u32,
    /// What the pages of the view were made for.
    pub(crate) shown_key: crate::reading::ViewKey,
    /// Lays out views that are not made of the printed pages.
    pub(crate) view_engine: Option<LayoutEngine>,
    /// What is being read aloud.
    pub(crate) aloud: Option<crate::read_aloud::Aloud>,
    /// The program that speaks; `None` looks for one.
    pub speech: Option<crate::read_aloud::Speech>,
    pub show_ruler: bool,
    pub show_comments_pane: bool,
    pub autocorrect_enabled: bool,
    /// What is remembered between documents.
    pub settings: crate::settings::UserSettings,
    pub(crate) last_caption: Option<crate::commands::Caption>,
    pub(crate) last_ref_kind: Option<usize>,
    pub(crate) page_probe: std::cell::RefCell<crate::commands::PageProbe>,
    /// The pages, while the screen shows the text in another way.
    pub(crate) print_layout: Option<LayoutSnapshot>,
    pub(crate) outline: crate::outline::Outline,
    /// Text selected besides `doc.selection`, see [`Self::marked_ranges`].
    pub(crate) marked: crate::marked::Marked,
    pub(crate) mark_base: Vec<crate::marked::TextRange>,
    /// The style that the Modify Style dialog is to open with.
    pub(crate) style_target: Option<String>,
    /// Where `settings` is kept. `None`: nowhere.
    pub settings_path: Option<std::path::PathBuf>,
    /// Work of crashed sessions that can be brought back.
    pub lost_work: Vec<crate::forms::LostWork>,
    /// What the user wants to do with some of it. The app that keeps it does that.
    pub lost_request: Option<crate::forms::LostRequest>,
    pub(crate) proof: crate::forms::ProofState,
    /// How many edits there were when the user last changed something, and when that was noticed.
    pub(crate) resting: Option<(u64, std::time::Instant)>,
    pub locale: crate::i18n::Locale,
    /// What became of the wish to draw with the graphics card
    pub graphics: crate::graphics::CardState,
    /// The scaling that the system asks for, and the one that is used
    pub scales: (f64, f64),
    pub current_file: Option<PathBuf>,
    /// Where a document that was converted from another format would be saved.
    pub suggested_file: Option<PathBuf>,
    /// A protected file whose password is asked for.
    pub locked_file: Option<crate::files::LockedFile>,
    /// The file is encrypted with it.
    pub file_password: Option<String>,
    /// The author asked to open it for reading only. It is not overwritten.
    pub read_only_file: bool,
    /// What the dialog for the password starts.
    pub(crate) pending_protection: Option<kata_model::Protection>,
    /// The field of the open dialog that a file is chosen for.
    pub(crate) browse_for: Option<crate::form::Key>,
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
    /// The dialog with fields that is open.
    pub form: Option<Form>,
    /// Dialogs that go on when it closes.
    pub(crate) forms_below: Vec<Form>,
    /// Recipients and the one that shows
    pub mail: crate::mailing::Mail,
    pub file_browser: Option<FileBrowserState>,
    pub format_painter: FormatPainterState,
    pub dialog_text_input: String,
    pub border_dialog_style: kata_model::BorderStyle,
    pub border_dialog_color: kata_primitives::Color,
    pub pending_confirm: Option<PendingConfirmAction>,
    pub should_exit: bool,
    /// The equation with the cursor.
    pub equation: Option<crate::equation::EquationEdit>,
    pub math_typing: crate::equation::EquationTyping,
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
        doc.refresh_cell_text();
        let mut engine = layout_engine;
        kata_io::use_embedded_fonts(&doc, &mut engine);
        let layout = engine
            .layout_incremental(&doc)
            .expect("initial layout must succeed");
        let mut known_text = KnownText::default();
        let stats = known_text.stats(&doc);
        let spell_checker = SpellChecker::default();
        let spell_issues = known_text.check(&spell_checker, &doc, None);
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
            scroll_x_px: 0.0,
            page_flow: PageFlow::Column,
            split: None,
            show_grid: false,
            full_screen: false,
            stats,
            known_text,
            dirty_since_save: false,
            table_before_drag: None,
            document_generation: 0,
            active_tab: RibbonTab::Home,
            selected_float: None,
            also_selected: Vec::new(),
            diagram_entry: None,
            inside_group: false,
            drag_members: Vec::new(),
            pane_scroll: 0,
            menu_place: (240.0, crate::popups::USUAL_MENU_TOP),
            control_side: None,
            chosen_control: None,
            control_menu: None,
            control_target: None,
            design_mode: false,
            handle_drag: None,
            click_into: None,
            cropping: false,
            background: None,
            crop_before: None,
            drawing: None,
            by_hand: None,
            ink: crate::ink_edit::InkState::default(),
            copied_objects: Vec::new(),
            copied_cells: None,
            table_tool: None,
            table_pen: kata_model::BorderSpec::default(),
            table_stroke: None,
            show_gridlines: true,
            side_pane: None,
            all_styles_in_pane: false,
            clips: Vec::new(),
            copied_format: None,
            held_modifiers: Modifiers::default(),
            use_system_clipboard: true,
            editing_header_footer: false,
            margin_page: None,
            extending: false,
            last_edit: None,
            may_start_programs: false,
            lent: Vec::new(),
            edits_made: 0,
            edit_places: Vec::new(),
            spike: Vec::new(),
            menu_scroll: 0,
            font_typed: String::new(),
            font_choice: None,
            show_navigation_pane: false,
            nav_tab: crate::nav_pane::NavTab::default(),
            nav_scroll: 0.0,
            comments_scroll: None,
            margin_grab: 0.0,
            ribbon_turn: (RibbonTab::Home, 0.0),
            paper_zoom: None,
            many_windows: false,
            window_request: None,
            windows: crate::workspace::WindowList::default(),
            layouts_made: 0,
            settings_saved: 0,
            shown_key: crate::reading::ViewKey::default(),
            view_engine: None,
            aloud: None,
            speech: None,
            show_ruler: true,
            show_comments_pane: false,
            autocorrect_enabled: true,
            settings: crate::settings::UserSettings {
                auto_correct: crate::auto_correct::AutoCorrect::only_words(),
                ..Default::default()
            },
            settings_path: None,
            lost_work: Vec::new(),
            lost_request: None,
            proof: crate::forms::ProofState::default(),
            resting: None,
            last_caption: None,
            last_ref_kind: None,
            page_probe: std::cell::RefCell::default(),
            print_layout: None,
            outline: crate::outline::Outline::default(),
            marked: crate::marked::Marked::default(),
            mark_base: Vec::new(),
            style_target: None,
            locale: crate::i18n::Locale::EnUs,
            graphics: crate::graphics::CardState::Off,
            scales: (1.0, 1.0),
            current_file: None,
            suggested_file: None,
            locked_file: None,
            file_password: None,
            read_only_file: false,
            pending_protection: None,
            browse_for: None,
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
            form: None,
            forms_below: Vec::new(),
            mail: crate::mailing::Mail::default(),
            file_browser: None,
            format_painter: FormatPainterState::Inactive,
            dialog_text_input: String::new(),
            border_dialog_style: kata_model::BorderStyle::Single,
            border_dialog_color: kata_primitives::Color::rgb(0x20, 0x20, 0x20),
            pending_confirm: None,
            should_exit: false,
            equation: None,
            math_typing: crate::equation::EquationTyping::default(),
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

    /// The title with the number of the window if the document has several.
    pub(crate) fn numbered_title(&self) -> String {
        let here = self.windows.names.iter().find(|w| w.0 == self.windows.here);
        let own = self.document_name();
        let number = here
            .and_then(|(_, name)| name.strip_prefix(&own)?.strip_prefix(':'))
            .and_then(|rest| rest.split(' ').next());
        let state = if self.dirty_since_save {
            " \u{2022} Modified"
        } else {
            ""
        };
        match number {
            Some(number) => format!("{own}:{number}{state}"),
            None => format!("{own}{state}"),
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
        let mut rpr = self.typing_props(head.paragraph, head.byte_offset);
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
            contextual_tabs.push(self.object_tab());
            if self
                .selected_graphic()
                .is_some_and(|g| !g.is_old() && !g.turns())
            {
                contextual_tabs.push(RibbonTab::PictureFormat);
            }
        }
        if self.editing_header_footer {
            contextual_tabs.push(RibbonTab::HeaderFooter);
        }
        if self.in_equation() {
            contextual_tabs.push(RibbonTab::Equation);
        }
        if self.view_mode == ViewMode::Outline {
            contextual_tabs.push(RibbonTab::Outlining);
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
        96.0 * self.page_scale()
    }

    /// Units of the window for 1/96 inch of the page. Text scaling makes only the rest larger.
    pub(crate) fn page_scale(&self) -> f32 {
        let zoom = f32::from(self.zoom_percent.clamp(10, 500)) / 100.0;
        zoom / self.settings.look.scaling.text_factor() as f32
    }

    /// Shows the page so that 1/96 inch takes up so many units of the window.
    pub(crate) fn set_page_scale(&mut self, scale: f32) {
        let zoom = scale * self.settings.look.scaling.text_factor() as f32 * 100.0;
        self.zoom_percent = zoom.floor().clamp(10.0, 500.0) as u16;
    }

    pub fn relayout(&mut self) {
        self.layouts_made += 1;
        self.doc.list_people();
        self.update_merge_preview();
        if let Ok(snap) = self.layout_engine.layout_incremental(&self.doc) {
            self.layout = snap;
            self.doc.clear_dirty_paragraphs();
            self.lay_out_view();
            self.tint_pages();
        }
        self.stats = self.known_text.stats(&self.doc);
        if self.spellcheck_enabled {
            let caret = self.doc.selection.is_collapsed().then_some((
                self.doc.selection.head.paragraph,
                self.doc.selection.head.byte_offset,
            ));
            self.spell_issues = self.known_text.check(&self.spell_checker, &self.doc, caret);
        }
        self.clamp_scroll();
    }

    /// Whether an object and not the text in it takes the commands.
    fn whole_float_selected(&self) -> bool {
        self.selected_float.is_some() && self.text_object().is_none()
    }

    pub(crate) fn store_clipboard(&mut self, bundle: ClipboardBundle) {
        self.keep_clip(&bundle);
        self.copied_objects.clear();
        self.copied_cells = None;
        if self.use_system_clipboard {
            let _ = kata_io::write_system_clipboard(&bundle);
        }
        self.clipboard = Some(bundle);
    }

    /// Chooses between Kata's own rich copy and whatever another application copied since.
    pub(crate) fn clipboard_has_picture(&self) -> bool {
        matches!(self.paste_source(), PasteSource::Picture(_))
    }

    fn paste_source(&self) -> PasteSource {
        let own = self.clipboard.clone();
        if self.use_system_clipboard {
            let external = kata_io::read_system_clipboard()
                .ok()
                .filter(|b| !b.plain_text.is_empty() || !b.media.is_empty());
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

    pub(crate) fn commit_tx(&mut self, mut tx: Transaction) {
        tx.date = crate::commands::now();
        self.sort_into_controls(&mut tx);
        let side = self.control_here();
        match self.doc.apply(tx) {
            Ok(_) => {
                self.keep_side(side);
                self.edited();
                self.remember_place();
                self.ensure_caret_visible();
            }
            // Nothing was changed, and that must not go unnoticed.
            Err(why) => self.say(format!("This change is not possible here ({why})")),
        }
    }

    /// To be called after every change to the document other than undo.
    pub(crate) fn edited(&mut self) {
        // Whatever got here changed the document, so it is not what was signed any more.
        if !self.doc.signatures().is_empty() {
            self.doc.remove_signatures();
            self.say("The document was changed, which removed its signatures");
        }
        self.edits_made += 1;
        self.extending = false;
        self.dirty_since_save = true;
        self.relayout();
    }

    pub(crate) fn update_zoom_from_slider_x(&mut self, px: f32, slider_x: f32) {
        let frac = ((px - slider_x) / 96.0).clamp(0.0, 1.0);
        self.zoom_percent = (50.0 + frac * 200.0).round() as u16;
        self.clamp_scroll();
    }

    pub fn drain_wal_records(&mut self) -> Vec<(Vec<DocOp>, Selection)> {
        self.doc.journal.drain()
    }

    /// Takes over what was remembered for the user. Later changes are kept at `path`.
    pub fn use_settings(
        &mut self,
        settings: crate::settings::UserSettings,
        path: Option<std::path::PathBuf>,
    ) {
        for word in &settings.own_words {
            self.spell_checker.add_custom_word(word);
        }
        (self.settings, self.settings_path) = (settings, path);
        self.use_change_view();
        self.use_look();
        if let Some(folder) = self.settings.look.folder.clone().filter(|f| f.is_dir()) {
            self.last_folder = Some(folder);
        }
        self.refresh_spellcheck();
    }

    /// Switches to another document.
    pub fn replace_document(&mut self, doc: Document) {
        self.doc = doc;
        kata_io::use_embedded_fonts(&self.doc, &mut self.layout_engine);
        self.mail = crate::mailing::Mail::default();
        self.control_side = None;
        self.chosen_control = None;
        self.control_menu = None;
        self.control_target = None;
        self.use_change_view();
        self.file_password = None;
        self.read_only_file = false;
        self.doc.journal.drain();
        self.document_generation += 1;
        self.selected_float = None;
        self.also_selected.clear();
        self.drawing = None;
        self.by_hand = None;
        self.ink = crate::ink_edit::InkState {
            eraser: self.ink.eraser,
            ..Default::default()
        };
        self.table_tool = None;
        self.table_stroke = None;
        self.cropping = false;
        self.background = None;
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
        if !keep
            || !self.edit_table("Resize Table", id, |t| {
                *t = std::sync::Arc::unwrap_or_clone(after);
            })
        {
            self.relayout();
        }
    }

    fn remember_table_before_drag(&mut self, table_id: NodeId) {
        if self.table_before_drag.is_none() {
            self.table_before_drag = self.doc.tables.get(&table_id).cloned();
        }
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
        self.route_event(event);
        self.refit_view();
    }

    fn route_event(&mut self, event: UiEvent) {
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
                self.auto_save();
                self.take_back_objects();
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
                if self.drag_mode == DragMode::TableTool {
                    self.continue_table_stroke(x, y);
                    self.finish_table_stroke();
                }
                if let DragMode::Draw(_) = self.drag_mode {
                    self.handle_pointer_move(x, y);
                }
                if self.drag_mode == DragMode::Ink {
                    self.continue_ink(x, y);
                    self.finish_ink();
                }
                if self.drag_mode == DragMode::Background {
                    self.continue_background_line(x, y);
                    self.finish_background_line();
                }
                if self.drag_mode == DragMode::Outline {
                    self.release_outline();
                }
                if self.drag_mode == DragMode::SplitBar {
                    self.finish_split_bar();
                }
                if let DragMode::Margin(side) = self.drag_mode {
                    self.finish_margin(side, x, y);
                }
                if let DragMode::Draw(drag) = self.drag_mode {
                    self.finish_drawing(drag);
                }
                if let Some(drag) = self.handle_drag.take() {
                    self.finish_shape_handle(&drag);
                }
                self.finish_object_drag(x, y);
                self.finish_table_drag(true);
                let was_selecting = matches!(
                    self.drag_mode,
                    DragMode::SelectText | DragMode::SelectBlock(_)
                );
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
        if self.form.is_some() {
            for letter in text.chars() {
                let key = if letter == ' ' {
                    UiKey::Space
                } else {
                    UiKey::Char(letter)
                };
                self.press_in_form(key, Modifiers::default());
            }
            return;
        }
        if self.active_popover == Some(ActivePopover::FontFamily) {
            self.font_typed.push_str(text);
            self.find_typed_font();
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
                ModalDialogKind::GoTo | ModalDialogKind::Bookmark | ModalDialogKind::FilePassword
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
        if self.is_reading() {
            if text == " " {
                self.press_while_reading(UiKey::Space, Modifiers::default());
            }
            return;
        }
        if self.type_in_equation(text, timestamp_ms) {
            return;
        }
        self.insert_text_at_selection(text, timestamp_ms, coalesce);
        if !text.is_ascii() {
            self.maybe_auto_download_missing_scripts();
        }
    }

    fn handle_key_down(&mut self, key: UiKey, mods: Modifiers, timestamp_ms: u64) {
        if self.by_hand.is_some() && matches!(key, UiKey::Escape | UiKey::Enter) {
            self.finish_outline();
            return;
        }
        if key == UiKey::Escape && self.ink.replay.is_some() {
            self.stop_replay();
            return;
        }
        if key == UiKey::Escape && self.ink.tool.is_some() && !self.popup_open() {
            self.put_pen_away();
            return;
        }
        if matches!(self.drag_mode, DragMode::Ink | DragMode::Background) {
            return;
        }
        if !self.popup_open() && self.background_key(key, mods.primary()) {
            return;
        }
        if key == UiKey::Escape && (self.drawing.is_some() || self.table_tool.is_some()) {
            self.drawing = None;
            self.table_tool = None;
            self.table_stroke = None;
            self.drag_mode = DragMode::None;
            self.status_message = None;
            return;
        }
        if matches!(self.drag_mode, DragMode::Draw(_) | DragMode::ShapeHandle) {
            if key == UiKey::Escape
                && let Some(drag) = self.handle_drag.take()
            {
                self.cancel_shape_handle(&drag);
                self.drag_mode = DragMode::None;
                self.relayout();
            }
            return;
        }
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

        if self.form.is_some() {
            self.press_in_form(key, mods);
            return;
        }

        // Alt-only toggles Microsoft Word Ribbon Keytips overlay
        if key == UiKey::AltOnly {
            if !self.backstage_open && self.modal_dialog.is_none() && !self.command_palette_open {
                self.keytips_active = !self.keytips_active;
            }
            return;
        }

        if key == UiKey::Escape && (self.active_popover.is_some() || self.context_menu.is_some()) {
            self.active_popover = None;
            self.context_menu = None;
            return;
        }

        if self.active_popover == Some(ActivePopover::FontFamily)
            && !mods.primary()
            && !mods.alt
            && self.press_in_font_menu(key)
        {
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
                UiKey::Char('d' | 'D') => {
                    self.active_tab = RibbonTab::Draw;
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
                UiKey::Char('l' | 'L') => {
                    self.active_tab = RibbonTab::Developer;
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
                    _ => {}
                },
                UiKey::Backspace
                    if matches!(
                        dlg,
                        ModalDialogKind::GoTo
                            | ModalDialogKind::Bookmark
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
                                | ModalDialogKind::FilePassword
                        ) =>
                {
                    self.dialog_text_input.push(ch);
                }
                _ => {}
            }
            return;
        }

        if key == UiKey::Escape && self.aloud.is_some() && !self.find_open {
            self.aloud = None;
            return;
        }
        if key == UiKey::Escape && self.full_screen {
            self.set_full_screen(false);
            return;
        }
        if self.is_reading()
            && !self.find_open
            && !self.backstage_open
            && self.press_while_reading(key, mods)
        {
            return;
        }

        // Dismiss transient context menu & mini-toolbar on keyboard navigation/editing
        self.context_menu = None;
        self.show_mini_toolbar = false;

        if !self.backstage_open
            && let Some(own) = self.own_key(key, mods)
        {
            self.dispatch_widget_action(own, 0.0, 0.0);
            return;
        }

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

        if self.press_in_control_menu(key) {
            return;
        }
        if self.handle_object_key(key, mods) || self.press_in_equation(key, mods) {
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
                        WidgetAction::OpenForm(FormKind::Font(Target::Selection)),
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
                    self.handle_ribbon_command(RibbonCommand::SelectAll);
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

        if self.press_in_control(key, mods) {
            self.preferred_caret_x = None;
            return;
        }
        match key {
            UiKey::Enter => {
                self.preferred_caret_x = None;
                let caret = self.doc.selection;
                if caret.is_collapsed() && !mods.shift {
                    let para = caret.head.paragraph;
                    self.correct_typing(para, caret.head.byte_offset, '\n');
                    if self.line_from_signs(para) {
                        return;
                    }
                }
                let sel_before = self.doc.selection;
                let (mut ops, target_para, offset) = self.delete_selection_ops(sel_before);
                let in_table = self.find_containing_table(target_para).is_some();
                if mods.shift {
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
            UiKey::Tab
                if self.view_mode == ViewMode::Outline
                    && !mods.ctrl
                    && self
                        .find_containing_table(self.doc.selection.head.paragraph)
                        .is_none() =>
            {
                let shift = if mods.shift { -1 } else { 1 };
                self.run_outline(OutlineCommand::Shift(shift));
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
                if !self.delete_selected_cells() {
                    self.handle_backspace(timestamp_ms);
                }
            }
            UiKey::Delete => {
                self.preferred_caret_x = None;
                self.handle_delete();
            }
            UiKey::Left | UiKey::Right | UiKey::Up | UiKey::Down
                if self.step_in_vertical_text(key, mods.shift) => {}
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
        if sel == self.doc.selection
            && let Some(all) = self.delete_marked_ops()
        {
            return all;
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

        let ids = self.doc.story_paragraph_ids(sel.head.paragraph);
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
        // 4. Join the paragraphs that follow each other, from the end. Each of these steps is about
        //    another paragraph, so they also work when they are only recorded as changes.
        if let Some((holder, first_blk)) = self.doc.holder_of(Block::Paragraph(first_para)) {
            let sec_blocks = self.doc.blocks_of(holder);
            let mut next_blk = first_blk + 1;
            let mut joins = Vec::new();
            for pair in ids[s_idx..=e_idx].windows(2) {
                if sec_blocks.get(next_blk) == Some(&Block::Paragraph(pair[1])) {
                    joins.push(DocOp::MergeParagraphWithNext { para: pair[0] });
                    next_blk += 1;
                } else {
                    break;
                }
            }
            ops.extend(joins.into_iter().rev());
        }

        (ops, first_para, s_off)
    }

    pub(crate) fn insert_text_at_selection(
        &mut self,
        text: &str,
        timestamp_ms: u64,
        coalesce: bool,
    ) {
        if self.selected_float.is_some() && self.text_object().is_none() {
            // Text goes into a selected shape.
            if !self.write_in_selected() {
                self.deselect_object();
            }
        }
        self.preferred_caret_x = None;
        if let Some(id) = self.types_hint() {
            self.write_hint(id, text);
            return;
        }
        let sel_before = self.doc.selection;
        let (mut ops, target_para, insert_offset) = self.delete_selection_ops(sel_before);

        let mut rpr = self.typing_props(target_para, insert_offset);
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

        // A transaction of its own, so that undo first takes back only the correction (`TC-DOM-007`)
        let mut letters = text.chars();
        if let (Some(typed), None) = (letters.next(), letters.next()) {
            self.correct_typing(target_para, insert_offset, typed);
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
            return;
        }
        // At the start of a paragraph: join the one before it, but never across the edge of a cell.
        let end_of = |id: NodeId| {
            let p = self.doc.paragraph(id);
            DocPos::body(id, p.map_or(0, kata_model::Paragraph::logical_len))
        };
        let before = self.doc.holder_of(Block::Paragraph(head.paragraph));
        let before = before
            .and_then(|(holder, at)| self.doc.blocks_of(holder).get(at.checked_sub(1)?).copied());
        if let Some(Block::Paragraph(previous)) = before {
            let tx = Transaction::new(
                "Merge Paragraph",
                vec![DocOp::MergeParagraphWithNext { para: previous }],
            )
            .with_selections(sel, Selection::caret(end_of(previous)));
            self.commit_tx(tx);
            return;
        }
        let ids = self.doc.story_paragraph_ids(head.paragraph);
        let at = ids.iter().position(|id| *id == head.paragraph);
        if let Some(previous) = at.and_then(|at| ids.get(at.checked_sub(1)?)) {
            self.doc.selection = Selection::caret(end_of(*previous));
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
        } else if let Some((holder, at)) = self.doc.holder_of(Block::Paragraph(head.paragraph))
            && let Some(Block::Paragraph(_)) = self.doc.blocks_of(holder).get(at + 1)
        {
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

    pub(crate) fn move_caret_horizontal(&mut self, dir: i32, extend: bool) {
        let head = self.doc.selection.head;
        let ids = self.doc.story_paragraph_ids(head.paragraph);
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

    /// Follows an arrow key in text that runs from the top to the bottom of the page, or up.
    /// Returns whether the cursor is in such text.
    fn step_in_vertical_text(&mut self, key: UiKey, extend: bool) -> bool {
        let head = self.doc.selection.head;
        let mut texts = self.layout.pages.iter().filter_map(|p| p.vertical_text());
        let up = texts.find_map(|text| {
            let mut lines = text.lines.iter();
            lines.find(|l| l.line.para_id == head.paragraph)?;
            Some(text.transform.degrees() > 180.0)
        });
        let Some(up) = up else {
            return false;
        };
        let on = match key {
            UiKey::Down => !up,
            UiKey::Up => up,
            _ => {
                // The next line is on the left, or on the right if the text runs up.
                let next = (key == UiKey::Right) == up;
                let x = self.preferred_caret_x;
                if let Some((pos, x)) = self.layout.step_in_vertical_text(head, next, x) {
                    self.update_selection_head(pos, extend);
                    self.preferred_caret_x = Some(x);
                }
                return true;
            }
        };
        self.preferred_caret_x = None;
        self.move_caret_horizontal(if on { 1 } else { -1 }, extend);
        true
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

        if self.text_object().is_some() {
            let step = self
                .layout
                .step_in_object(head, dir > 0, self.preferred_caret_x);
            if let Some((pos, x)) = step {
                self.preferred_caret_x = Some(x);
                self.update_selection_head(pos, extend);
            }
            return;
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
            let story = self.doc.story_paragraph_ids(head.paragraph);
            if let Some(pos) = pos.filter(|p| story.contains(&p.paragraph)) {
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
        if !self.popup_open() && !self.backstage_open {
            self.enter_part_at(x, y);
        }

        let frame = build_word_ui_frame(self);
        if frame.canvas_rect.contains(x, y)
            && !self.popup_open()
            && (self.begin_background_line(x, y)
                || self.begin_drawing(x, y, clicks)
                || self.begin_table_stroke(x, y)
                || self.begin_ink(x, y))
        {
            self.pending_run_props = None;
            return;
        }
        // Check topmost hit target first (Popovers > Backstage > Modals > Find Bar > Ribbon > Ruler > Panes > Status Bar)
        let hit = frame.hits.iter().rev().find(|h| {
            // Shift+click extends the text selection across a picture instead of selecting it.
            let extends_text = mods.shift
                && self.selected_float.is_none()
                && matches!(&h.action, WidgetAction::ObjectSelect(f)
                    if matches!(f.object, ObjectRef::Inline { .. }));
            !extends_text && self.hit_covers(h, x, y)
        });
        if let Some(hit) = hit {
            let action = hit.action.clone();
            self.clicks = clicks;
            // A format chosen for the next letters stays while other buttons are clicked.
            let before = self.doc.selection;
            self.dispatch_widget_action(action, x, y);
            if self.doc.selection != before {
                self.pending_run_props = None;
            }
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
        self.pending_run_props = None;
        if clicks > 0
            && !mods.primary()
            && !mods.alt
            && let Some((page, at)) = self.page_point(x, y)
            && self.press_on_equation(page, at, clicks, mods.shift)
        {
            self.drag_mode = DragMode::Equation;
            return;
        }
        // Clicking text canvas clears object selection
        self.deselect_object();

        if let Some((page, at)) = self.page_point(x, y) {
            self.press_on_page(page, at, (x, y), clicks, mods);
        }
    }

    /// A click on a page, beside objects and equations.
    fn press_on_page(
        &mut self,
        index: usize,
        point: PointTwip,
        (x, y): (f32, f32),
        clicks: u8,
        mods: Modifiers,
    ) {
        let page = &self.layout.pages[index];
        let (local_x, local_y) = (point.x, point.y);
        let in_left_margin = local_x < page.body_rect.x;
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
                return;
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
                return;
            } else if in_margin && clicks == 2 {
                self.edit_margin_text_on(index, above);
                return;
            }
            // The text is out of reach until the header is closed, as in Word.
            return;
        } else if in_margin && clicks == 2 {
            self.edit_margin_text_on(index, above);
            return;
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
            return;
        }

        if mods.alt && clicks <= 1 {
            let start = crate::marked::BlockStart {
                page: index,
                at: point,
            };
            if let Some(pos) = self.layout.hit_test(index, point) {
                self.update_selection_head(pos, false);
            }
            self.drag_mode = DragMode::SelectBlock(start);
            return;
        }
        // Ctrl keeps what is selected and adds to it.
        self.mark_base = if mods.primary() && !self.doc.selection.is_collapsed() {
            self.selected_ranges()
        } else {
            Vec::new()
        };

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
                return;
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
                        if !mods.shift {
                            self.step_out_beside(index, local_x);
                        }
                        self.drag_mode = DragMode::SelectText;
                    }
                }
            }
        }
    }

    fn handle_context_menu(&mut self, x: f32, y: f32) {
        self.active_popover = None;
        self.show_mini_toolbar = false;
        self.keytips_active = false;
        if self.backstage_open || self.modal_dialog.is_some() || self.form.is_some() {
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
            let selected = match object {
                ObjectRef::Float(id) => self.selected_floats().contains(&id),
                other => self.selected_object() == Some(other),
            };
            if !selected {
                match object {
                    ObjectRef::Float(id) => self.pick_object(id),
                    other => self.select_object(other),
                }
            }
            self.context_menu = Some(ContextMenuState {
                x,
                y,
                spell_target: None,
                in_table: false,
                several_cells: false,
                object: Some(object),
            });
            return;
        }
        self.deselect_object();
        let hit_pos = self.page_point(x, y).and_then(|(page, at)| {
            if self.editing_header_footer {
                self.margin_text_at(page, at)
            } else {
                self.layout.hit_test(page, at)
            }
        });

        let mut spell_target = None;
        let at = self.page_point(x, y);
        let in_selection = self
            .equation()
            .is_some_and(|(e, _)| !e.cursor.range().is_empty());
        if let Some((page, at)) = at
            && (in_selection && self.equation_covers(page, at)
                || self.press_on_equation(page, at, 1, false))
        {
        } else if let Some(pos) = hit_pos {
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
            several_cells: self.cell_block().is_some(),
            object: None,
        });
    }

    fn handle_pointer_move(&mut self, x: f32, y: f32) {
        match self.drag_mode {
            DragMode::None | DragMode::Margin(_) => {}
            DragMode::Field(id) => self.drag_in_field(id, x),
            DragMode::Spectrum { light } => self.drag_spectrum(light, x, y),
            DragMode::Equation => self.drag_in_equation(x, y),
            DragMode::Cells => self.drag_in_sheet(x, y),
            DragMode::FileList { top, height } => self.drag_file_list(y, top, height),
            DragMode::SelectBlock(start) => {
                let dpi = self.effective_dpi();
                let pages = self.page_rects();
                let page = pages.iter().find(|(index, _)| *index == start.page);
                if let Some((_, [left, top, ..])) = page.copied() {
                    let to = PointTwip {
                        x: Twip::from_px_f32(x - left, dpi),
                        y: Twip::from_px_f32(y - top, dpi),
                    };
                    self.select_block(start, to);
                }
            }
            DragMode::SelectText => {
                if let Some((index, point)) = self.page_point(x, y) {
                    let anchor = self.doc.selection.anchor.paragraph;
                    let hit = if let Some(id) = self.text_object() {
                        self.layout.hit_test_object(index, id, point)
                    } else if self.editing_header_footer {
                        let hit = self.layout.hit_test_margins(index, point);
                        let story = self.doc.story_paragraph_ids(anchor);
                        hit.filter(|p| story.contains(&p.paragraph))
                    } else {
                        self.layout.hit_test(index, point)
                    };
                    if let Some(hit) = hit {
                        self.doc.selection.head = hit;
                    }
                }
                self.add_to_marked();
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
            DragMode::SideScroll => self.update_scroll_from_pointer_x(x),
            DragMode::SplitBar => self.drag_split_bar(y),
            // The line at the pointer shows where it goes.
            DragMode::ZoomSlider { slider_x } => {
                self.update_zoom_from_slider_x(x, slider_x);
            }
            DragMode::Object(_) => self.update_object_drag(x, y),
            DragMode::Draw(drag) => self.continue_drawing(drag, x, y),
            DragMode::TableTool => self.continue_table_stroke(x, y),
            DragMode::Ink => self.continue_ink(x, y),
            DragMode::Background => self.continue_background_line(x, y),
            DragMode::Outline => self.drag_outline(x, y),
            DragMode::ShapeHandle => {
                if let Some(drag) = self.handle_drag.clone() {
                    self.drag_shape_handle(&drag, x, y);
                }
            }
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

    pub(crate) fn select_word_at(&mut self, pos: DocPos) {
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

    pub(crate) fn select_paragraph(&mut self, para: kata_primitives::NodeId) {
        let len = self
            .doc
            .paragraph(para)
            .map_or(0, kata_model::Paragraph::logical_len);
        self.doc.selection = Selection {
            anchor: DocPos::body(para, 0),
            head: DocPos::body(para, len),
        };
    }

    /// The tab of the ribbon to show. One for tables, pictures or equations goes away with them.
    pub fn shown_tab(&self) -> RibbonTab {
        let here = match self.active_tab {
            RibbonTab::TableDesign | RibbonTab::TableLayout => {
                let para = self.doc.selection.head.paragraph;
                self.find_containing_table(para).is_some()
            }
            RibbonTab::Equation => self.in_equation(),
            RibbonTab::Outlining => self.view_mode == ViewMode::Outline,
            tab => !self.is_hidden_tab(tab),
        };
        if here {
            self.active_tab
        } else {
            self.first_tab()
        }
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
                if self.step_in_history(|doc| matches!(doc.undo(), Ok(true))) {
                    self.status_message = None;
                }
            }
            RibbonCommand::Redo => {
                if self.step_in_history(|doc| matches!(doc.redo(), Ok(true))) {
                    self.status_message = None;
                }
            }
            RibbonCommand::ToggleBold if self.toggle_math_look(true) => {}
            RibbonCommand::ToggleItalic if self.toggle_math_look(false) => {}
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
                if self.doc.selection.is_collapsed() {
                    let para = self.doc.selection.head.paragraph;
                    let end = self
                        .doc
                        .paragraph(para)
                        .map_or(0, kata_model::Paragraph::logical_len);
                    if end > 0 {
                        let op = DocOp::ClearDirectRunFormat {
                            para,
                            start: 0,
                            end,
                        };
                        self.commit_tx(Transaction::new("Clear Direct Formatting", vec![op]));
                    }
                    return;
                }
                self.edit_ranges("Clear Direct Formatting", |(para, start, end)| {
                    DocOp::ClearDirectRunFormat { para, start, end }
                });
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
            RibbonCommand::Cut if self.whole_float_selected() => self.copy_selected_float(true),
            RibbonCommand::Copy if self.whole_float_selected() => self.copy_selected_float(false),
            // Without a selection there is nothing to cut or copy.
            RibbonCommand::Cut if self.copy_from_equation(true) => {}
            RibbonCommand::Copy if self.copy_from_equation(false) => {}
            RibbonCommand::Cut | RibbonCommand::Copy if self.doc.selection.is_collapsed() => {}
            RibbonCommand::Cut if self.chosen_control().is_some() => {
                let id = self.chosen_control();
                self.handle_ribbon_command(RibbonCommand::Copy);
                self.delete_control(id.unwrap_or_default());
            }
            RibbonCommand::Cut => {
                self.handle_ribbon_command(RibbonCommand::Copy);
                let whole = self
                    .cell_block()
                    .is_some_and(|(id, b)| b == self.doc.tables[&id].whole());
                if whole {
                    self.delete_table();
                } else {
                    self.handle_delete();
                }
            }
            RibbonCommand::SelectAll => {
                let here = self.doc.selection.head.paragraph;
                let ids = self.doc.story_paragraph_ids(here);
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
                let marked = self.marked_ranges();
                let bundle = if marked.is_empty() {
                    self.copied_selection()
                } else {
                    Some(ClipboardBundle::from_ranges(&self.doc, &marked))
                };
                let cells = self.packed_cells();
                let bundle = cells.as_ref().map_or(bundle, |c| {
                    let table = self.doc.excerpt_of_table(c.table.clone());
                    Some(ClipboardBundle::from_excerpt(table))
                });
                if let Some(bundle) = bundle {
                    self.store_clipboard(bundle);
                    self.copied_cells = cells;
                }
            }
            RibbonCommand::Paste(mode) => {
                let source = self.paste_source();
                if let PasteSource::Bundle(b) = &source
                    && self.paste_in_equation(&b.plain_text)
                {
                    return;
                }
                let own = match &source {
                    PasteSource::Bundle(b) => self.clipboard.as_ref() == Some(b),
                    PasteSource::Nothing => true,
                    PasteSource::Picture(_) => false,
                };
                if own && !self.copied_objects.is_empty() && mode != PasteMode::KeepTextOnly {
                    self.paste_objects();
                    return;
                }
                if own && self.copied_cells.is_some() && mode != PasteMode::KeepTextOnly {
                    self.paste_cells();
                    return;
                }
                if self.whole_float_selected() {
                    self.deselect_object();
                }
                let bundle = match source {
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
            RibbonCommand::SetViewMode(m) => self.set_view(m),
            RibbonCommand::SelectTab(tab) => self.active_tab = tab,
            RibbonCommand::InsertTable { rows, cols } => {
                let texts = vec![vec![String::new(); cols]; rows];
                let made = self.make_table(&texts, self.room_for_table());
                self.insert_table("Insert Table", made.table, made.paragraphs, None);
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
                self.settle_all_changes(true, false);
            }
            RibbonCommand::RejectAllChanges => {
                self.settle_all_changes(false, false);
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
                self.also_selected.clear();
                self.inside_group = false;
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

        self.edit_ranges("Format Run", |(para, start, end)| DocOp::FormatRange {
            para,
            start,
            end,
            delta: delta.clone(),
        });
    }

    /// Renders the full Microsoft Word–grade Kata desktop window (Title/QAT Bar, Fluent Multi-Tab
    /// Ribbon, Horizontal Ruler, Navigation/Comments Panes, Paginated WYSIWYG Canvas with media,
    /// Selection Highlights, Spellcheck Squiggles, Caret, Scrollbar, Find Bar, Popovers, Backstage,
    /// and Status Bar) into an RGBA8 image via `vello_cpu`.
    pub fn render_frame_rgba(&self, renderer: &mut CpuPageRenderer) -> RgbaImage {
        let pal = WordPalette::for_theme(self.theme);
        let frame = build_word_ui_frame(self);
        let page_draws = self.visible_page_draws();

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

    /// Gives all that the window shows to `draw`. Returns also what can be clicked and where the
    /// document is.
    pub fn draw_frame<T>(
        &self,
        draw: impl FnOnce(&Frame<'_>) -> T,
    ) -> (T, Vec<crate::widgets::HitTarget>, crate::widgets::UiRect) {
        let ui = build_word_ui_frame(self);
        let pages = self.visible_page_draws();
        let drawn = draw(&Frame {
            width: self.viewport_width,
            height: self.viewport_height,
            scale: 1.0,
            bg: WordPalette::for_theme(self.theme).canvas_bg,
            ui_behind: &ui.behind,
            pages: &pages,
            page_overlays: &ui.page_overlays,
            ui_front: &ui.front,
            fonts: self.layout_engine.fonts(),
            media: self.shown_media(),
        });
        (drawn, ui.hits, ui.canvas_rect)
    }

    fn shown_media(&self) -> &kata_model::Files {
        match self.print.as_ref().filter(|_| self.backstage_open) {
            Some(panel) => &panel.doc.media,
            None => &self.doc.media,
        }
    }

    pub fn visible_page_draws(&self) -> Vec<PagePlace<'_>> {
        let mut out = Vec::new();
        if let Some(panel) = self.print.as_ref().filter(|_| self.backstage_open) {
            let (vw, vh) = (self.viewport_width as f32, self.viewport_height as f32);
            for (n, x, y, dpi) in panel.preview(vw, vh).map_or_else(Vec::new, |p| p.pages) {
                out.push(PagePlace {
                    page: &panel.layout.pages[n].display_list,
                    x,
                    y,
                    dpi,
                    clip: None,
                });
            }
        }
        if self.backstage_open {
            return out;
        }
        out.extend(self.thumb_draws());
        let dpi = self.effective_dpi();
        for part in self.page_parts() {
            let c = part.canvas;
            for (page, rect) in self.layout.pages.iter().zip(self.rects_in(&part)) {
                let [x, y, w, h] = rect;
                if c.shows(rect) {
                    let inside = x >= c.x && y >= c.y && x + w <= c.x + c.w && y + h <= c.y + c.h;
                    out.push(PagePlace {
                        page: &page.display_list,
                        x,
                        y,
                        dpi,
                        clip: (!inside).then_some([c.x, c.y, c.w, c.h]),
                    });
                }
            }
        }
        out
    }
}
