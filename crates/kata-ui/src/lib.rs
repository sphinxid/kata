#![deny(unsafe_code)]

pub mod actions;
pub mod commands;
pub mod controller;
pub mod desktop;
pub mod dialogs_extra;
pub mod file_dialog;
pub mod file_panel;
pub mod files;
pub mod i18n;
pub mod object_edit;
pub mod object_geometry;
pub mod overlays;
mod paint;
pub mod popups;
pub mod print_panel;
pub mod templates;
pub mod text_field;
pub mod theme;
pub mod widgets;

pub use commands::{COMMANDS, CommandInfo, Motion, Prompt, TablePart, WordCommand};
pub use controller::{
    AppController, FormatPainterState, Modifiers, NavigationHeading, PendingConfirmAction,
    RibbonCommand, RibbonState, RibbonTab, UiEvent, UiKey, UiTheme, ViewMode,
};
pub use desktop::{SessionKeeper, run_desktop_app};
pub use file_panel::{BrowserFocus, FileBrowserState, FilePanelMode, SortBy};
pub use files::LockedFile;
pub use i18n::{Locale, Translator};
pub use object_geometry::{ObjectRef, ResizeHandle};
pub use overlays::{ContextMenuState, ModalDialogKind, SpellMenuTarget};
pub use popups::PopupList;
pub use print_panel::{PrintAction, PrintList, PrintPages, PrintPanel, PrinterList};
pub use templates::{StarterTemplate, build_template_document};
pub use text_field::{FieldId, TextField};
pub use widgets::{
    ActivePopover, BackstageSection, BorderPreset, CaseTransform, InlineModalKind, WidgetAction,
};
