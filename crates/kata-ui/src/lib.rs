#![deny(unsafe_code)]

mod accessibility;
pub mod actions;
pub mod auto_correct;
pub mod background_tool;
mod button_icons;
pub mod chart_edit;
pub mod colors;
pub mod commands;
mod control_edit;
pub mod controller;
pub mod design;
pub mod desktop;
pub mod diagram_edit;
pub mod dialogs_extra;
pub mod embed_edit;
pub mod equation;
pub mod file_dialog;
pub mod file_panel;
pub mod files;
pub mod form;
pub mod forms;
pub mod freehand;
pub mod gallery;
pub mod graphics;
pub mod grid;
pub mod i18n;
mod icons;
mod info_page;
pub mod ink_edit;
pub mod mailing;
pub mod marked;
mod merge_steps;
pub mod nav_pane;
pub mod object_change;
pub mod object_edit;
pub mod object_geometry;
mod object_panels;
pub mod outline;
pub mod overlays;
pub mod page_view;
mod paint;
mod paste;
pub mod popups;
pub mod print_panel;
pub mod read_aloud;
pub mod reading;
mod review_panes;
mod ribbon;
pub mod screen;
pub mod settings;
pub mod shape_edit;
mod sheet_grid;
pub mod side_panes;
mod start_signal;
mod table_draw;
pub mod templates;
pub mod text_field;
pub mod theme;
mod themes;
pub mod versions;
mod view_draw;
pub mod widgets;
pub mod workspace;

pub use auto_correct::AutoCorrect;
pub use commands::{
    COMMANDS, CellLines, CommandInfo, DeleteCells, Motion, Prompt, TablePart, WordCommand,
};
pub use control_edit::{ControlAction, ControlCommand, NewControl};
pub use controller::{
    AppController, FormatPainterState, Modifiers, NavigationHeading, PendingConfirmAction,
    RibbonCommand, RibbonState, RibbonTab, UiEvent, UiKey, UiTheme, ViewMode,
};
pub use desktop::run_desktop_app;
pub use file_panel::{BrowserFocus, FileBrowserState, FilePanelMode, SortBy};
pub use files::LockedFile;
pub use form::{Form, FormAction, Input, Unit};
pub use forms::{
    FormData, FormKind, LabelSheet, LostRequest, LostWork, MergeDraft, MergeRule, Target,
};
pub use grid::Grid;
pub use i18n::{Locale, Translator};
pub use mailing::{Mail, MailCommand, Step};
pub use object_geometry::{ObjectRef, ResizeHandle};
pub use overlays::{ContextMenuState, ModalDialogKind, SpellMenuTarget};
pub use popups::PopupList;
pub use print_panel::{PrintAction, PrintList, PrintPages, PrintPanel, PrinterList};
pub use start_signal::StartSignal;
pub use table_draw::TableTool;
pub use templates::{StarterTemplate, build_template_document};
pub use text_field::{FieldId, TextField};
pub use widgets::{
    ActivePopover, BackstageSection, BorderPreset, CaseTransform, InlineModalKind, WidgetAction,
};
pub use workspace::{KeeperMaker, SessionKeeper};
