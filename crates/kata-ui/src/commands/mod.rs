//! Word commands beyond the ones with a button of their own: one list that the "More" menus, the
//! command search and the keyboard all use.

pub(crate) mod cells;
pub(crate) mod contents;
pub(crate) mod extra;
mod insert;
mod quick_tables;
mod references;
pub(crate) mod review;
mod table;
mod text;

use kata_model::graphic::PenTip;
use kata_model::{Alignment, CellDirection, CellSide, CellVerticalAlign, TableAlign, TableAutoFit};
use kata_model::{FracKind, LinearFormat, MathAlign, MathChange};
use kata_model::{
    LineNumberRestart, MergeKind, NumFmt, PageTextDirection, SectionBreakType, UnderlineStyle,
};
use kata_primitives::{Color, Twip};

use kata_model::shape::{Fill, TextAnchor, TextTurn};

use crate::background_tool::BackgroundCommand;
use crate::chart_edit::ChartCommand;
use crate::colors::ColorFor;
use crate::control_edit::{ControlCommand, NewControl};
use crate::controller::{AppController, Modifiers, RibbonTab, UiKey, ViewMode};
use crate::design::TextEffect;
use crate::diagram_edit::DiagramCommand;
use crate::embed_edit::ObjectCommand;
use crate::equation::Structures;
use crate::forms::{FormKind, MergeRule, Target};
use crate::gallery::Gallery;
use crate::ink_edit::{Eraser, InkCommand, InkTool};
use crate::mailing::{MailCommand as Mail, Step, mail as M};
use crate::object_change::{Change, LineChange, Setting};
use crate::outline::OutlineCommand;
use crate::overlays::ModalDialogKind;
use crate::page_view::{PageFlow, ViewCommand};
use crate::read_aloud::AloudCommand;
use crate::reading::{ColumnWidth, PaperColor, ReadCommand};
use crate::shape_edit::{Align, Drawing, Order};
use crate::side_panes::{CheckKind, SidePane};
use crate::table_draw::TableTool;
use crate::widgets::ActivePopover;
use crate::widgets::{InlineModalKind, WidgetAction};
use crate::workspace::WindowCommand;
use kata_model::graphic::AddPlace;

pub use cells::{CellLines, DeleteCells};
pub(crate) use cells::{CopiedCells, Seed};
pub(crate) use contents::{List, PageProbe, groups, marks, style as list_style};
pub(crate) use extra::{Issue, accessibility_issues, compatibility_issues, date_text, this_moment};
pub(crate) use insert::clear_margin_slots;
pub(crate) use quick_tables::QUICK_TABLES;
pub use references::{Caption, RefKind, RefShow, RefTarget};
pub(crate) use review::now;
pub use text::Motion;

/// Something typed into the small prompt under the ribbon.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Prompt {
    StyleName,
    PageNumberStart,
    PageColor,
    Columns,
    RowHeight,
    ColumnWidth,
    AltText,
    Crop,
    CommentReply,
    FieldCode,
    Language,
    CharacterSpacing,
    Formula,
    FillColor,
    OutlineColor,
    TextFillColor,
    ObjectName,
    /// An exact number for the Format Object dialog.
    Setting(Setting),
}

impl Prompt {
    pub fn title(self) -> &'static str {
        match self {
            Self::StyleName => "Name of the new style",
            Self::PageNumberStart => "First page number of this section",
            Self::PageColor => {
                "Page colour (a name or a code such as #FFF8E1; \"none\" removes it)"
            }
            Self::Columns => "Number of columns, 1 to 12",
            Self::RowHeight => "Row height, at least (e.g. 0.5 in, 12 mm)",
            Self::ColumnWidth => "Column width (e.g. 1.5 in, 40 mm)",
            Self::AltText => "Describe the picture for people who cannot see it",
            Self::Crop => "Crop in percent: left, top, right, bottom (e.g. 10, 0, 10, 0)",
            Self::CommentReply => "Reply to the comment",
            Self::FillColor | Self::OutlineColor | Self::TextFillColor => {
                "Colour (a name such as red, or a code such as #2B6CC4)"
            }
            Self::ObjectName => "Name in the selection pane",
            Self::Setting(setting) => setting.name(),
            Self::Formula => "Formula (e.g. SUM(ABOVE), A1*B1, AVERAGE(B2:B9))",
            Self::FieldCode => "Change the field code",
            Self::Language => "Proofing language (e.g. en-US, en-GB, de-DE)",
            Self::CharacterSpacing => "Room between characters in points (e.g. 1.5 or -0.5)",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WordCommand {
    Ask(Prompt),
    Form(FormKind),
    Effect(TextEffect),
    Bullet(u8),
    NumberFormat(u8),
    ListDesign(u8),
    StyleSet(u8),
    ThemeColors(u8),
    ThemeFonts(u8),
    ParagraphSpacing(u8),
    CoverDesign(u8),
    RemoveCoverPage,
    PaperSize(u8),
    KeepDesign,
    BrowseThemes,
    SaveTheme,
    Hyphenate(bool),
    PageText(PageTextDirection),
    FitOnePage,
    Undo(u8),
    CopyFormatting,
    PasteFormatting,
    SelectAllSimilar,
    Pane(SidePane),
    // Text
    Underline(UnderlineStyle),
    UnderlineColor(Option<Color>),
    DoubleStrikethrough,
    SmallCaps,
    HiddenText,
    CharacterSpacing(Twip),
    SetDefaultFont,
    NextCase,
    PasteTextOnly,
    PasteSource,
    PasteMerge,
    RepeatLast,
    // Paragraphs, lists and styles
    Distribute,
    Direction {
        right_to_left: bool,
    },
    HangingIndent(Twip),
    ToggleSpaceBefore,
    HorizontalLine,
    RestartNumbering,
    ContinueNumbering,
    Promote,
    Demote,
    BodyText,
    MoveParagraph {
        up: bool,
    },
    UpdateStyle,
    DeleteStyle,
    // Moving and selecting
    Move {
        motion: Motion,
        extend: bool,
    },
    DeleteWord {
        forward: bool,
    },
    SelectWord,
    SelectSentence,
    SelectParagraph,
    ExtendSelection,
    // Insert
    BlankPage,
    ColumnBreak,
    DateTime,
    TextFromFile,
    Character(char),
    RemoveLink,
    EditHeader,
    EditFooter,
    RemoveHeader,
    RemoveFooter,
    PageCount,
    PageNumberFormat(NumFmt),
    ContinuePageNumbers,
    LinkToPrevious,
    NextHeaderSection {
        back: bool,
    },
    // Layout
    SectionBreak(SectionBreakType),
    RemoveSectionBreak,
    LineBetweenColumns,
    /// Where text is in the selected cells.
    CellPlace(CellVerticalAlign, Alignment),
    LineNumbers(Option<LineNumberRestart>),
    PageColor(Option<Color>),
    // References
    Endnote,
    NextNote {
        back: bool,
    },
    GoToNote,
    RemoveToc,
    TableOfContents,
    TableOfFigures,
    MarkIndexEntry,
    InsertIndex,
    /// Level in the table of contents, 0 for none.
    ContentsLevel(u8),
    Cite(u16),
    CitationStyle(u8),
    Bibliography(u8),
    UpdateFields,
    FieldCodes,
    InsertProperty(u8),
    InsertBlock(u16),
    ExpandBlock,
    Outline(OutlineCommand),
    View(ViewMode),
    OpenLink,
    GoBack,
    ToggleUnicode,
    SelectSimilar,
    CheckAccessibility,
    CutToSpike,
    InsertSpike,
    UnlinkFields,
    NextField {
        back: bool,
    },
    // Review
    NextComment {
        back: bool,
    },
    ResolveComment,
    DeleteComment,
    DeleteAllComments {
        only_resolved: bool,
    },
    NextChange {
        back: bool,
    },
    /// Accepts or rejects what is at the cursor.
    ResolveChange {
        accept: bool,
        /// Goes to the next one afterwards.
        go_on: bool,
    },
    SettleAll {
        accept: bool,
        only_shown: bool,
    },
    ShowMarkup(MarkupPart),
    ShowPerson(u8),
    ShowEverybody,
    StopProtection,
    NextOpenPart,
    MarkFinal,
    ReadOnlyAdvice,
    EditAnyway,
    NextSpellingError,
    LockFields(bool),
    FieldCodesHere,
    // Files
    AutoSave,
    SaveTemplate,
    ExportImages,
    ResetDefaults,
    Numerals(kata_model::Numerals),
    // View and files
    OnePage,
    Print,
    Mail(crate::mailing::MailCommand),
    Control(ControlCommand),
    Chart(crate::chart_edit::ChartCommand),
    Diagram(crate::diagram_edit::DiagramCommand),
    Object(crate::embed_edit::ObjectCommand),
    Ink(InkCommand),
    Look(ViewCommand),
    Read(ReadCommand),
    Aloud(AloudCommand),
    Window(WindowCommand),
    // Tables
    TextToTable,
    TableToText,
    SelectCell,
    SelectColumn,
    SelectRow,
    SelectTable,
    InsertRows {
        below: bool,
    },
    InsertColumns {
        right: bool,
    },
    DeleteCells(DeleteCells),
    MergeCells,
    AutoFit(TableAutoFit),
    TurnCellText,
    CellText(CellDirection),
    TableDirection {
        right_to_left: bool,
    },
    AlignTable(TableAlign),
    ViewGridlines,
    TableTool(TableTool),
    CellLines(CellLines),
    NoCellColor,
    PenStyle(u8),
    PenWidth(u8),
    TableStyle(u16),
    DeleteTableStyle,
    QuickTable(u8),
    DeleteTable,
    SplitTable,
    DistributeRows,
    DistributeColumns,
    RepeatHeaderRows,
    KeepRowsWhole,
    SortTable {
        ascending: bool,
    },
    ToggleTablePart(TablePart),
    // Pictures and shapes
    ChangePicture,
    Gallery(Gallery),
    Draw(Drawing),
    AlignObjects(Align),
    Arrange(Order),
    GroupObjects,
    UngroupObjects,
    SelectAllObjects,
    SelectionPane,
    HideAll(bool),
    CropTool,
    ResetPictureLook,
    RemoveBackground,
    Background(BackgroundCommand),
    FillWithPicture,
    TurnText(TextTurn),
    AnchorText(TextAnchor),
    FitToText(bool),
    LinkTextBox,
    BreakLink,
    AddText,
    FormatObject,
    Screenshot {
        part: bool,
    },
    // Equations
    NewEquation,
    ReadyEquation(u8),
    Structure(Structures, u8),
    MathSymbol(&'static str),
    MathFormat(LinearFormat),
    MathWords,
    MathConvert {
        linear: bool,
        all: bool,
    },
    MathDisplay(bool),
    MathAlign(MathAlign),
    MathNumber,
    MathStructure(MathChange),
}

/// Kinds of markup that can be hidden.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MarkupPart {
    Text,
    Formatting,
    Comments,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TablePart {
    FirstColumn,
    LastColumn,
    TotalRow,
    BandedColumns,
}

/// One line of a "More" menu.
#[derive(Copy, Clone, Debug)]
pub struct CommandInfo {
    /// The tab whose menu shows it. `None`: only the keyboard and the search.
    pub menu: Option<RibbonTab>,
    pub group: &'static str,
    pub title: &'static str,
    pub shortcut: &'static str,
    pub command: WordCommand,
}

macro_rules! commands {
    ($($menu:expr, $group:literal: [$($title:literal, $shortcut:literal => $command:expr;)*])*) => {
        &[$($(CommandInfo {
            menu: $menu,
            group: $group,
            title: $title,
            shortcut: $shortcut,
            command: $command,
        },)*)*]
    };
}

const fn control(new: NewControl) -> WordCommand {
    WordCommand::Control(ControlCommand::Insert(new))
}

const fn go(motion: Motion) -> WordCommand {
    WordCommand::Move {
        motion,
        extend: false,
    }
}

const fn extend(motion: Motion) -> WordCommand {
    WordCommand::Move {
        motion,
        extend: true,
    }
}

const HOME: Option<RibbonTab> = Some(RibbonTab::Home);
const INSERT: Option<RibbonTab> = Some(RibbonTab::Insert);
const DESIGN: Option<RibbonTab> = Some(RibbonTab::Design);
const LAYOUT: Option<RibbonTab> = Some(RibbonTab::Layout);
const REFERENCES: Option<RibbonTab> = Some(RibbonTab::References);
const MAILINGS: Option<RibbonTab> = Some(RibbonTab::Mailings);
const REVIEW: Option<RibbonTab> = Some(RibbonTab::Review);
const DEVELOPER: Option<RibbonTab> = Some(RibbonTab::Developer);
const VIEW: Option<RibbonTab> = Some(RibbonTab::View);
const TABLE: Option<RibbonTab> = Some(RibbonTab::TableLayout);
const TABLE_DESIGN: Option<RibbonTab> = Some(RibbonTab::TableDesign);
const PICTURE: Option<RibbonTab> = Some(RibbonTab::PictureFormat);
const DIAGRAM: Option<RibbonTab> = Some(RibbonTab::SmartArtDesign);
const DRAW: Option<RibbonTab> = Some(RibbonTab::Draw);
const CHART: Option<RibbonTab> = Some(RibbonTab::ChartDesign);
const SHAPE: Option<RibbonTab> = Some(RibbonTab::ShapeFormat);
const HEADER: Option<RibbonTab> = Some(RibbonTab::HeaderFooter);
const OUTLINING: Option<RibbonTab> = Some(RibbonTab::Outlining);
const EQUATION: Option<RibbonTab> = Some(RibbonTab::Equation);

use WordCommand as C;

/// Every command, in menu order.
pub const COMMANDS: &[CommandInfo] = commands![
    HOME, "Font": [
        "Font Dialog...", "" => C::Form(FormKind::Font(Target::Selection));
        "Underline Styles...", "" => C::Gallery(Gallery::Underlines);
        "Font Color...", "" => C::Gallery(Gallery::FontColor);
        "Text Highlight Color...", "" => C::Gallery(Gallery::HighlightColor);
        "Text Background Color (Shading)...", "" => C::Gallery(Gallery::Shading);
        "Underline Color...", "" => C::Gallery(Gallery::UnderlineColor);
        "Double Underline", "Ctrl+Shift+D" => C::Underline(UnderlineStyle::Double);
        "Thick Underline", "" => C::Underline(UnderlineStyle::Thick);
        "Dotted Underline", "" => C::Underline(UnderlineStyle::Dotted);
        "Dashed Underline", "" => C::Underline(UnderlineStyle::Dashed);
        "Wavy Underline", "" => C::Underline(UnderlineStyle::Wave);
        "Underline Colour: Red", "" => C::UnderlineColor(Some(Color::rgb(0xC0, 0, 0)));
        "Underline Colour: Blue", "" => C::UnderlineColor(Some(Color::rgb(0, 0x70, 0xC0)));
        "Underline Colour: Same as Text", "" => C::UnderlineColor(None);
        "Double Strikethrough", "" => C::DoubleStrikethrough;
        "Small Caps", "Ctrl+Shift+K" => C::SmallCaps;
        "Hidden Text", "Ctrl+Shift+H" => C::HiddenText;
        "Text Outline", "" => C::Effect(TextEffect::Outline);
        "Text Shadow", "" => C::Effect(TextEffect::Shadow);
        "Emboss", "" => C::Effect(TextEffect::Emboss);
        "Engrave", "" => C::Effect(TextEffect::Engrave);
        "Character Shading", "" => C::Effect(TextEffect::Shading);
        "Character Border", "" => C::Effect(TextEffect::Border);
        "Emphasis Mark", "" => C::Effect(TextEffect::Emphasis);
        "Phonetic Guide...", "" => C::Form(FormKind::PhoneticGuide);
        "Enclose Characters...", "" => C::Form(FormKind::EncloseCharacters);
        "Change Case (next)", "Shift+F3" => C::NextCase;
        "Expand Character Spacing", "" => C::CharacterSpacing(Twip(20));
        "Condense Character Spacing", "" => C::CharacterSpacing(Twip(-10));
        "Normal Character Spacing", "" => C::CharacterSpacing(Twip(0));
        "Character Spacing...", "" => C::Ask(Prompt::CharacterSpacing);
        "Use This Font as Default", "" => C::SetDefaultFont;
    ]
    HOME, "Lists": [
        "Bullet Library...", "" => C::Gallery(Gallery::Bullets);
        "Numbering Library...", "" => C::Gallery(Gallery::Numbers);
        "Multilevel List...", "" => C::Gallery(Gallery::Multilevel);
        "Define New Bullet...", "" => C::Form(FormKind::DefineBullet);
        "Define New Number Format...", "" => C::Form(FormKind::DefineNumber);
        "Define New Multilevel List...", "" => C::Form(FormKind::DefineList);
        "Set Numbering Value...", "" => C::Form(FormKind::NumberValue);
    ]
    HOME, "Paragraph": [
        "Paragraph Dialog...", "" => C::Form(FormKind::Paragraph(Target::Selection));
        "Tabs...", "" => C::Form(FormKind::Tabs(Target::Selection));
        "Borders and Shading...", "" => C::Form(FormKind::Borders(Target::Selection));
        "Sort...", "" => C::Form(FormKind::Sort);
        "Distributed", "Ctrl+Shift+J" => C::Distribute;
        "Right-to-Left Text Direction", "" => C::Direction { right_to_left: true };
        "Left-to-Right Text Direction", "" => C::Direction { right_to_left: false };
        "Hanging Indent", "Ctrl+T" => C::HangingIndent(Twip(720));
        "Remove Hanging Indent", "Ctrl+Shift+T" => C::HangingIndent(Twip(-720));
        "Add or Remove Space Before", "Ctrl+0" => C::ToggleSpaceBefore;
        "Horizontal Line", "" => C::HorizontalLine;
        "Restart Numbering", "" => C::RestartNumbering;
        "Continue Numbering", "" => C::ContinueNumbering;
        "Promote", "Alt+Shift+Left" => C::Promote;
        "Demote", "Alt+Shift+Right" => C::Demote;
        "Demote to Body Text", "" => C::BodyText;
        "Move Paragraph Up", "Alt+Shift+Up" => C::MoveParagraph { up: true };
        "Move Paragraph Down", "Alt+Shift+Down" => C::MoveParagraph { up: false };
    ]
    HOME, "Styles": [
        "Styles Gallery...", "" => C::Gallery(Gallery::Styles);
        "Styles Pane", "Ctrl+Alt+Shift+S" => C::Pane(SidePane::Styles);
        "Apply Styles...", "Ctrl+Shift+S" => C::Form(FormKind::ApplyStyles);
        "New Style...", "" => C::Form(FormKind::NewStyle);
        "Modify Style...", "" => C::Form(FormKind::ModifyStyle);
        "Manage Styles...", "" => C::Form(FormKind::ManageStyles);
        "Style Inspector...", "" => C::Form(FormKind::StyleInspector);
    ]
    HOME, "Clipboard": [
        "Paste Special...", "" => C::Form(FormKind::PasteSpecial);
        "Copy Formatting", "Ctrl+Alt+C" => C::CopyFormatting;
        "Paste Formatting", "Ctrl+Alt+V" => C::PasteFormatting;
        "Clipboard Pane", "" => C::Pane(SidePane::Clipboard);
        "Undo List...", "" => C::Gallery(Gallery::UndoList);
    ]
    HOME, "Styles & Editing": [
        "Advanced Find...", "" => C::Form(FormKind::Find);
        "Select All Text with Similar Formatting", "" => C::SelectAllSimilar;
        "AutoCorrect Options...", "" => C::Form(FormKind::AutoCorrect);
        "Create a Style...", "" => C::Ask(Prompt::StyleName);
        "Update Style to Match Selection", "" => C::UpdateStyle;
        "Delete Style", "" => C::DeleteStyle;
        "Paste: Keep Text Only", "Ctrl+Shift+V" => C::PasteTextOnly;
        "Paste: Merge Formatting", "" => C::PasteMerge;
        "Repeat Last Action", "F4" => C::RepeatLast;
        "Select Word", "" => C::SelectWord;
        "Select Sentence", "" => C::SelectSentence;
        "Select Paragraph", "" => C::SelectParagraph;
        "Extend Selection", "F8" => C::ExtendSelection;
        "Select Next Similar Text", "" => C::SelectSimilar;
        "Go Back to Last Edit", "Shift+F5" => C::GoBack;
        "Cut to Spike", "Ctrl+F3" => C::CutToSpike;
        "Insert Spike", "Ctrl+Shift+F3" => C::InsertSpike;
    ]
    INSERT, "Pages & Tables": [
        "Cover Page...", "" => C::Gallery(Gallery::CoverPages);
        "Remove Cover Page", "" => C::RemoveCoverPage;
        "Blank Page", "" => C::BlankPage;
        "Column Break", "Ctrl+Shift+Enter" => C::ColumnBreak;
        "Insert Table...", "" => C::Form(FormKind::InsertTable);
        "Draw Table", "" => C::TableTool(TableTool::Draw);
        "Quick Tables...", "" => C::Gallery(Gallery::QuickTables);
        "Convert Text to Table", "" => C::TextToTable;
    ]
    INSERT, "Equations": [
        "Insert New Equation", "Alt+=" => C::NewEquation;
        "Equation Gallery...", "" => C::Gallery(Gallery::Equations);
    ]
    EQUATION, "Tools": [
        "Unicode Equations", "" => C::MathFormat(LinearFormat::Unicode);
        "LaTeX Equations", "" => C::MathFormat(LinearFormat::Latex);
        "Normal Text in Equation", "" => C::MathWords;
        "Equation to Professional", "" => C::MathConvert { linear: false, all: false };
        "Equation to Linear", "" => C::MathConvert { linear: true, all: false };
        "All Equations to Professional", "" => C::MathConvert { linear: false, all: true };
        "All Equations to Linear", "" => C::MathConvert { linear: true, all: true };
        "Change Equation to Inline", "" => C::MathDisplay(false);
        "Change Equation to Display", "" => C::MathDisplay(true);
        "Equation on the Left", "" => C::MathAlign(MathAlign::Left);
        "Equation on the Right", "" => C::MathAlign(MathAlign::Right);
        "Equation Centered", "" => C::MathAlign(MathAlign::Center);
        "Equation Centered as Group", "" => C::MathAlign(MathAlign::CenterGroup);
        "Equation Number", "" => C::MathNumber;
    ]
    EQUATION, "Symbols and Structures": [
        "Math Symbols...", "" => C::Gallery(Gallery::MathSymbols);
        "Fraction...", "" => C::Gallery(Gallery::Structure(Structures::Fractions));
        "Script...", "" => C::Gallery(Gallery::Structure(Structures::Scripts));
        "Radical...", "" => C::Gallery(Gallery::Structure(Structures::Radicals));
        "Integral...", "" => C::Gallery(Gallery::Structure(Structures::Integrals));
        "Large Operator...", "" => C::Gallery(Gallery::Structure(Structures::LargeOperators));
        "Bracket...", "" => C::Gallery(Gallery::Structure(Structures::Brackets));
        "Math Function...", "" => C::Gallery(Gallery::Structure(Structures::Functions));
        "Accent...", "" => C::Gallery(Gallery::Structure(Structures::Accents));
        "Limit and Log...", "" => C::Gallery(Gallery::Structure(Structures::Limits));
        "Operator...", "" => C::Gallery(Gallery::Structure(Structures::Operators));
        "Matrix...", "" => C::Gallery(Gallery::Structure(Structures::Matrices));
    ]
    EQUATION, "Change Structure": [
        "Change to Stacked Fraction", "" => C::MathStructure(MathChange::Fraction(FracKind::Bar));
        "Change to Skewed Fraction", "" => C::MathStructure(MathChange::Fraction(FracKind::Skewed));
        "Change to Linear Fraction", "" => C::MathStructure(MathChange::Fraction(FracKind::Linear));
        "Limits Above and Below", "" => C::MathStructure(MathChange::LimitsAround(true));
        "Limits at the Side", "" => C::MathStructure(MathChange::LimitsAround(false));
        "Insert Row in Matrix", "" => C::MathStructure(MathChange::InsertRow { after: true });
        "Insert Column in Matrix", "" => C::MathStructure(MathChange::InsertColumn { after: true });
        "Delete Row of Matrix", "" => C::MathStructure(MathChange::DeleteRow);
        "Delete Column of Matrix", "" => C::MathStructure(MathChange::DeleteColumn);
        "Remove Structure, Keep Contents", "" => C::MathStructure(MathChange::Unwrap);
    ]
    INSERT, "Text": [
        "Date & Time", "Alt+Shift+D" => C::DateTime;
        "Date and Time Formats...", "" => C::Form(FormKind::DateTime);
        "Drop Cap...", "" => C::Form(FormKind::DropCap);
        "Object...", "" => C::Object(ObjectCommand::FromFile);
        "Excel Spreadsheet...", "" => C::Form(FormKind::InsertSheet);
        "Signature Line...", "" => C::Form(FormKind::Signature);
        "Open Object", "" => C::Object(ObjectCommand::Open);
        "Open Object in Other Program...", "" => C::Object(ObjectCommand::OpenElsewhere);
        "Save Object As...", "" => C::Object(ObjectCommand::SaveAs);
        "Display Object as Icon", "" => C::Object(ObjectCommand::Icon);
        "Text from File...", "" => C::TextFromFile;
        "Field...", "Ctrl+F9" => C::Form(FormKind::Field);
        "Cross-reference...", "" => C::Form(FormKind::CrossReference);
        "Quick Parts...", "" => C::Gallery(Gallery::QuickParts);
        "AutoText...", "" => C::Gallery(Gallery::AutoText);
        "Document Property...", "" => C::Gallery(Gallery::Properties);
        "Document Properties...", "" => C::Form(FormKind::Properties);
        "Building Blocks Organizer...", "" => C::Form(FormKind::Organizer);
        "Save Selection to Quick Part Gallery...", "Alt+F3" => C::Form(FormKind::SaveBlock);
        "Insert Building Block by Name", "F3" => C::ExpandBlock;
        "Open Link", "" => C::OpenLink;
        "Remove Link", "" => C::RemoveLink;
        "Nonbreaking Space", "Ctrl+Shift+Space" => C::Character('\u{a0}');
        "Nonbreaking Hyphen", "Ctrl+Shift+_" => C::Character('\u{2011}');
        "Optional Hyphen", "" => C::Character('\u{ad}');
        "Character from Code", "Alt+X" => C::ToggleUnicode;
        "Em Dash", "" => C::Character('\u{2014}');
        "En Dash", "" => C::Character('\u{2013}');
        "Ellipsis", "" => C::Character('\u{2026}');
    ]
    INSERT, "Header & Footer": [
        "Edit Header", "" => C::EditHeader;
        "Edit Footer", "" => C::EditFooter;
        "Remove Header", "" => C::RemoveHeader;
        "Remove Footer", "" => C::RemoveFooter;
        "Number of Pages", "" => C::PageCount;
    ]
    HEADER, "Page Numbers": [
        "Format 1, 2, 3", "" => C::PageNumberFormat(NumFmt::Decimal);
        "Format i, ii, iii", "" => C::PageNumberFormat(NumFmt::LowerRoman);
        "Format I, II, III", "" => C::PageNumberFormat(NumFmt::UpperRoman);
        "Format a, b, c", "" => C::PageNumberFormat(NumFmt::LowerLetter);
        "Format A, B, C", "" => C::PageNumberFormat(NumFmt::UpperLetter);
        "Start Page Numbers at...", "" => C::Ask(Prompt::PageNumberStart);
        "Continue Page Numbers", "" => C::ContinuePageNumbers;
    ]
    HEADER, "Position": [
        "Header and Footer Position...", "" => C::Form(FormKind::HeaderPosition);
    ]
    HEADER, "Navigation": [
        "Go to Header", "" => C::EditHeader;
        "Go to Footer", "" => C::EditFooter;
        "Previous Section", "" => C::NextHeaderSection { back: true };
        "Next Section", "" => C::NextHeaderSection { back: false };
        "Link to Previous", "" => C::LinkToPrevious;
    ]
    DESIGN, "Document Formatting": [
        "Style Sets...", "" => C::Gallery(Gallery::StyleSets);
        "Theme Colors...", "" => C::Gallery(Gallery::ThemeColors);
        "Theme Fonts...", "" => C::Gallery(Gallery::ThemeFonts);
        "Paragraph Spacing...", "" => C::Gallery(Gallery::Spacing);
        "Set as Default for New Documents", "" => C::KeepDesign;
        "Themes...", "" => C::Gallery(Gallery::Themes);
        "Browse for Themes...", "" => C::BrowseThemes;
        "Save Current Theme...", "" => C::SaveTheme;
    ]
    DESIGN, "Page Background": [
        "Watermark...", "" => C::Form(FormKind::Watermark);
        "Page Borders...", "" => C::Form(FormKind::PageBorders);
    ]
    DESIGN, "Page Colour": [
        "No Page Colour", "" => C::PageColor(None);
        "Page Colour: Cream", "" => C::PageColor(Some(Color::rgb(0xFF, 0xF8, 0xE1)));
        "Page Colour: Light Blue", "" => C::PageColor(Some(Color::rgb(0xE3, 0xF2, 0xFD)));
        "Page Colour: Light Green", "" => C::PageColor(Some(Color::rgb(0xE8, 0xF5, 0xE9)));
        "Page Colour: Light Grey", "" => C::PageColor(Some(Color::rgb(0xF2, 0xF2, 0xF2)));
        "More Page Colours...", "" => C::Form(FormKind::Colors(ColorFor::Page));
        "Page Color...", "" => C::Gallery(Gallery::PageColor);
    ]
    LAYOUT, "Page Setup": [
        "Page Setup...", "" => C::Form(FormKind::PageSetup);
        "Paper Size...", "" => C::Gallery(Gallery::Papers);
        "Columns...", "" => C::Form(FormKind::Columns);
        "Fit One Page", "" => C::FitOnePage;
        "Text Direction: Horizontal", "" => C::PageText(PageTextDirection::Horizontal);
        "Text Direction: Vertical", "" => C::PageText(PageTextDirection::Vertical);
        "Text Direction: Rotate All Text 90°", "" => C::PageText(PageTextDirection::Turned);
        "Text Direction: Rotate All Text 270°", "" => C::PageText(PageTextDirection::Upwards);
        "Text Direction: Rotate Asian Characters 270°", "" => C::PageText(PageTextDirection::AsianTurned);
    ]
    LAYOUT, "Hyphenation": [
        "Hyphenation: None", "" => C::Hyphenate(false);
        "Hyphenation: Automatic", "" => C::Hyphenate(true);
        "Hyphenation Options...", "" => C::Form(FormKind::Hyphenation);
    ]
    LAYOUT, "Breaks": [
        "Section Break: Next Page", "" => C::SectionBreak(SectionBreakType::NextPage);
        "Section Break: Continuous", "" => C::SectionBreak(SectionBreakType::Continuous);
        "Section Break: Even Page", "" => C::SectionBreak(SectionBreakType::EvenPage);
        "Section Break: Odd Page", "" => C::SectionBreak(SectionBreakType::OddPage);
        "Remove Section Break", "" => C::RemoveSectionBreak;
    ]
    LAYOUT, "Columns & Lines": [
        "Number of Columns...", "" => C::Ask(Prompt::Columns);
        "Line Between Columns", "" => C::LineBetweenColumns;
        "Line Numbers: None", "" => C::LineNumbers(None);
        "Line Numbers: Continuous", "" => C::LineNumbers(Some(LineNumberRestart::Continuous));
        "Line Numbers: Restart Each Page", "" => C::LineNumbers(Some(LineNumberRestart::Page));
        "Line Numbers: Restart Each Section", "" => C::LineNumbers(Some(LineNumberRestart::Section));
    ]
    REFERENCES, "Notes": [
        "Insert Endnote", "Ctrl+Alt+D" => C::Endnote;
        "Next Note", "" => C::NextNote { back: false };
        "Previous Note", "" => C::NextNote { back: true };
        "Go Between Note and Text", "" => C::GoToNote;
        "Footnote and Endnote Options...", "" => C::Form(FormKind::Notes);
        "Convert Notes...", "" => C::Form(FormKind::ConvertNotes);
    ]
    REFERENCES, "Table of Contents": [
        "Custom Table of Contents...", "" => C::Form(FormKind::Contents);
        "Add Text...", "" => C::Gallery(Gallery::ContentsLevel);
        "Add Text: Do Not Show in Table of Contents", "" => C::ContentsLevel(0);
        "Add Text: Level 1", "" => C::ContentsLevel(1);
        "Add Text: Level 2", "" => C::ContentsLevel(2);
        "Add Text: Level 3", "" => C::ContentsLevel(3);
        "Remove Table of Contents", "" => C::RemoveToc;
    ]
    REFERENCES, "Citations & Bibliography": [
        "Insert Citation...", "" => C::Gallery(Gallery::Citations);
        "Add New Source...", "" => C::Form(FormKind::Source);
        "Add New Placeholder...", "" => C::Form(FormKind::Placeholder);
        "Edit Citation...", "" => C::Form(FormKind::EditCitation);
        "Manage Sources...", "" => C::Form(FormKind::ManageSources);
        "Citation Style...", "" => C::Gallery(Gallery::CitationStyles);
        "Bibliography...", "" => C::Gallery(Gallery::Bibliographies);
    ]
    REFERENCES, "Captions": [
        "Insert Caption...", "" => C::Form(FormKind::Caption);
        "Insert Table of Figures...", "" => C::Form(FormKind::Figures);
        "Update Table", "" => C::UpdateFields;
    ]
    REFERENCES, "Index": [
        "Mark Entry...", "Alt+Shift+X" => C::Form(FormKind::MarkIndex);
        "Insert Index...", "" => C::Form(FormKind::Index);
    ]
    REFERENCES, "Table of Authorities": [
        "Mark Citation...", "Alt+Shift+I" => C::Form(FormKind::MarkAuthority);
        "Insert Table of Authorities...", "" => C::Form(FormKind::Authorities);
    ]
    REFERENCES, "Lists & Fields": [
        "Table of Figures from Captions", "" => C::TableOfFigures;
        "Mark Word for Index", "" => C::MarkIndexEntry;
        "Index in One Column", "" => C::InsertIndex;
        "Show Field Codes", "Alt+F9" => C::FieldCodes;
        "Show or Hide Code of This Field", "Shift+F9" => C::FieldCodesHere;
        "Lock Field", "Ctrl+F11" => C::LockFields(true);
        "Unlock Field", "Ctrl+Shift+F11" => C::LockFields(false);
        "Edit Field Code...", "" => C::Ask(Prompt::FieldCode);
        "Turn Fields into Text", "Ctrl+Shift+F9" => C::UnlinkFields;
        "Next Field", "F11" => C::NextField { back: false };
        "Previous Field", "Shift+F11" => C::NextField { back: true };
    ]
    MAILINGS, "Create": [
        "Envelopes...", "" => C::Form(FormKind::Envelope);
        "Labels...", "" => C::Form(FormKind::Labels);
    ]
    MAILINGS, "Start Mail Merge": [
        "Start Mail Merge: Letters", "" => M(Mail::Start(Some(MergeKind::Letters)));
        "Start Mail Merge: E-mail Messages", "" => M(Mail::Start(Some(MergeKind::Email)));
        "Start Mail Merge: Envelopes...", "" => M(Mail::Start(Some(MergeKind::Envelopes)));
        "Start Mail Merge: Labels...", "" => M(Mail::Start(Some(MergeKind::Labels)));
        "Start Mail Merge: Directory", "" => M(Mail::Start(Some(MergeKind::Directory)));
        "Start Mail Merge: Normal Word Document", "" => M(Mail::Start(None));
        "Step-by-Step Mail Merge Wizard...", "" => M(Mail::Steps);
        "Select Recipients: Type a New List...", "" => C::Form(FormKind::NewList);
        "Select Recipients: Use an Existing List...", "" => M(Mail::UseList);
        "Select Recipients: Choose from Outlook Contacts...", "" => C::Form(FormKind::Contacts);
        "Edit Recipient List...", "Alt+Shift+E" => M(Mail::EditRecipients);
    ]
    MAILINGS, "Write & Insert Fields": [
        "Highlight Merge Fields", "" => M(Mail::Highlight);
        "Address Block...", "" => C::Form(FormKind::AddressBlock);
        "Greeting Line...", "" => C::Form(FormKind::Greeting);
        "Insert Merge Field...", "Alt+Shift+F" => C::Form(FormKind::MergeField);
        "Rule: Ask...", "" => C::Form(FormKind::MergeRule(MergeRule::Ask));
        "Rule: Fill-in...", "" => C::Form(FormKind::MergeRule(MergeRule::FillIn));
        "Rule: If...Then...Else...", "" => C::Form(FormKind::MergeRule(MergeRule::If));
        "Rule: Merge Record #", "" => M(Mail::Insert("MERGEREC"));
        "Rule: Merge Sequence #", "" => M(Mail::Insert("MERGESEQ"));
        "Rule: Next Record", "" => M(Mail::Insert("NEXT"));
        "Rule: Next Record If...", "" => C::Form(FormKind::MergeRule(MergeRule::NextIf));
        "Rule: Set Bookmark...", "" => C::Form(FormKind::MergeRule(MergeRule::Set));
        "Rule: Skip Record If...", "" => C::Form(FormKind::MergeRule(MergeRule::SkipIf));
        "Match Fields...", "" => C::Form(FormKind::MatchFields);
        "Update Labels", "" => M(Mail::UpdateLabels);
    ]
    MAILINGS, "Preview Results": [
        "Preview Results", "" => M(Mail::Preview);
        "First Record", "" => M(Mail::Go(Step::First));
        "Previous Record", "" => M(Mail::Go(Step::Back));
        "Next Record", "" => M(Mail::Go(Step::Next));
        "Last Record", "" => M(Mail::Go(Step::Last));
        "Go to Record...", "" => C::Form(FormKind::GoToRecipient);
        "Find Recipient...", "" => C::Form(FormKind::FindRecipient);
        "Check for Errors", "Alt+Shift+K" => C::Form(FormKind::CheckMerge);
    ]
    MAILINGS, "Finish": [
        "Edit Individual Documents...", "Alt+Shift+N"
            => C::Form(FormKind::FinishMerge { print: false });
        "Print Merged Documents...", "Alt+Shift+M"
            => C::Form(FormKind::FinishMerge { print: true });
        "Send E-mail Messages...", "" => C::Form(FormKind::MergeEmail);
        "Mail Account...", "" => C::Form(FormKind::MailAccount);
        "Stop Sending Messages", "" => M(Mail::StopSending);
    ]
    REVIEW, "Comments": [
        "Reply to Comment...", "" => C::Ask(Prompt::CommentReply);
        "Next Comment", "" => C::NextComment { back: false };
        "Previous Comment", "" => C::NextComment { back: true };
        "Resolve or Reopen Comment", "" => C::ResolveComment;
        "Delete Comment", "" => C::DeleteComment;
        "Delete All Resolved Comments", "" => C::DeleteAllComments { only_resolved: true };
        "Delete All Comments", "" => C::DeleteAllComments { only_resolved: false };
    ]
    REVIEW, "Changes & Proofing": [
        "Next Change", "" => C::NextChange { back: false };
        "Previous Change", "" => C::NextChange { back: true };
        "Accept This Change", "" => C::ResolveChange { accept: true, go_on: false };
        "Reject This Change", "" => C::ResolveChange { accept: false, go_on: false };
        "Accept and Move to Next", "" => C::ResolveChange { accept: true, go_on: true };
        "Reject and Move to Next", "" => C::ResolveChange { accept: false, go_on: true };
        "Accept All Changes Shown", "" => C::SettleAll { accept: true, only_shown: true };
        "Reject All Changes Shown", "" => C::SettleAll { accept: false, only_shown: true };
        "Accept All Changes", "" => C::SettleAll { accept: true, only_shown: false };
        "Reject All Changes", "" => C::SettleAll { accept: false, only_shown: false };
        "Reviewing Pane", "" => C::Pane(SidePane::Changes);
        "Show Markup...", "" => C::Gallery(Gallery::ShowMarkup);
        "Track Changes Options...", "" => C::Form(FormKind::TrackOptions);
        "Spelling and Grammar...", "F7" => C::Form(FormKind::Proofing);
        "Thesaurus...", "Shift+F7" => C::Form(FormKind::Thesaurus);
        "Next Spelling Error", "Alt+F7" => C::NextSpellingError;
        "Set Proofing Language...", "" => C::Ask(Prompt::Language);
        "Check Accessibility (next)", "" => C::CheckAccessibility;
        "Check Accessibility", "" => C::Pane(SidePane::Checks(CheckKind::Accessibility));
        "Check Compatibility", "" => C::Pane(SidePane::Checks(CheckKind::Compatibility));
    ]
    VIEW, "Zoom & Print": [
        "One Page", "" => C::OnePage;
        "Print...", "Ctrl+P" => C::Print;
    ]
    TABLE, "Select & Delete": [
        "Select Cell", "" => C::SelectCell;
        "Select Column", "" => C::SelectColumn;
        "Select Row", "" => C::SelectRow;
        "Select Table", "" => C::SelectTable;
        "Delete Cells...", "" => C::Form(FormKind::DeleteCells);
        "Delete Rows", "" => C::DeleteCells(DeleteCells::Rows);
        "Delete Columns", "" => C::DeleteCells(DeleteCells::Columns);
        "Delete Table", "" => C::DeleteTable;
        "Split Table", "" => C::SplitTable;
        "Convert to Text", "" => C::TableToText;
        "Table Properties...", "" => C::Form(FormKind::TableProperties);
        "View Gridlines", "" => C::ViewGridlines;
    ]
    TABLE, "Draw & Merge": [
        "Draw Table", "" => C::TableTool(TableTool::Draw);
        "Eraser", "" => C::TableTool(TableTool::Erase);
        "Merge Cells", "" => C::MergeCells;
        "Split Cells...", "" => C::Form(FormKind::SplitCells);
    ]
    TABLE, "Insert Rows & Columns": [
        "Insert Rows Above", "" => C::InsertRows { below: false };
        "Insert Rows Below", "" => C::InsertRows { below: true };
        "Insert Columns to the Left", "" => C::InsertColumns { right: false };
        "Insert Columns to the Right", "" => C::InsertColumns { right: true };
    ]
    TABLE, "Text & Alignment": [
        "Turn Text in Cells", "" => C::TurnCellText;
        "Horizontal Text in Cells", "" => C::CellText(CellDirection::Across);
        "Text Downwards in Cells", "" => C::CellText(CellDirection::Down);
        "Text Upwards in Cells", "" => C::CellText(CellDirection::Up);
        "Table on the Left", "" => C::AlignTable(TableAlign::Left);
        "Center Table on the Page", "" => C::AlignTable(TableAlign::Center);
        "Table on the Right", "" => C::AlignTable(TableAlign::Right);
        "Left-to-Right Table", "" => C::TableDirection { right_to_left: false };
        "Right-to-Left Table", "" => C::TableDirection { right_to_left: true };
    ]
    TABLE, "Size & Rows": [
        "Row Height...", "" => C::Ask(Prompt::RowHeight);
        "Column Width...", "" => C::Ask(Prompt::ColumnWidth);
        "AutoFit Contents", "" => C::AutoFit(TableAutoFit::Contents);
        "AutoFit Window", "" => C::AutoFit(TableAutoFit::Window);
        "Fixed Column Width", "" => C::AutoFit(TableAutoFit::Fixed);
        "Distribute Rows", "" => C::DistributeRows;
        "Distribute Columns", "" => C::DistributeColumns;
        "Repeat Header Rows", "" => C::RepeatHeaderRows;
        "Keep Rows on One Page", "" => C::KeepRowsWhole;
        "Formula...", "" => C::Ask(Prompt::Formula);
        "Sort Table A to Z", "" => C::SortTable { ascending: true };
        "Sort Table Z to A", "" => C::SortTable { ascending: false };
    ]
    TABLE_DESIGN, "Table Style Options": [
        "First Column", "" => C::ToggleTablePart(TablePart::FirstColumn);
        "Last Column", "" => C::ToggleTablePart(TablePart::LastColumn);
        "Total Row", "" => C::ToggleTablePart(TablePart::TotalRow);
        "Banded Columns", "" => C::ToggleTablePart(TablePart::BandedColumns);
    ]
    TABLE_DESIGN, "Table Styles": [
        "Table Styles...", "" => C::Gallery(Gallery::TableStyles);
        "New Table Style...", "" => C::Form(FormKind::NewTableStyle);
        "Modify Table Style...", "" => C::Form(FormKind::ModifyTableStyle);
        "Delete Table Style", "" => C::DeleteTableStyle;
        "Cell Shading...", "" => C::Gallery(Gallery::CellShading);
    ]
    TABLE_DESIGN, "Table Borders": [
        "Table Borders...", "" => C::Gallery(Gallery::CellBorders);
        "Table Borders and Shading...", "" => C::Form(FormKind::TableBorders);
        "Border Painter", "" => C::TableTool(TableTool::Paint);
        "No Table Borders", "" => C::CellLines(CellLines::None);
        "All Table Borders", "" => C::CellLines(CellLines::All);
        "Outside Table Borders", "" => C::CellLines(CellLines::Outside);
        "Inside Table Borders", "" => C::CellLines(CellLines::Inside);
        "Diagonal Down Border", "" => C::CellLines(CellLines::One(CellSide::DiagonalDown));
        "Diagonal Up Border", "" => C::CellLines(CellLines::One(CellSide::DiagonalUp));
    ]
    PICTURE, "Picture": [
        "Alt Text...", "" => C::Ask(Prompt::AltText);
        "Crop...", "" => C::Ask(Prompt::Crop);
        "Change Picture...", "" => C::ChangePicture;
        "Crop by Dragging", "" => C::CropTool;
        "Crop to Shape...", "" => C::Gallery(Gallery::CropToShape);
        "Remove Background", "" => C::RemoveBackground;
        "Restore Background", "" => C::Background(BackgroundCommand::Discard);
        "Compress Pictures...", "" => C::Gallery(Gallery::Compress);
        "Reset Picture Look", "" => C::ResetPictureLook;
        "Format Picture...", "" => C::FormatObject;
        "Arrange...", "" => C::Gallery(Gallery::Arrange);
    ]
    None, "Picture": [
        "Picture Corrections...", "" => C::Gallery(Gallery::Corrections);
        "Picture Color...", "" => C::Gallery(Gallery::PictureColor);
        "Artistic Effects...", "" => C::Gallery(Gallery::Artistic);
        "Picture Transparency...", "" => C::Gallery(Gallery::Transparency);
        "Picture Styles...", "" => C::Gallery(Gallery::PictureStyles);
        "Picture Layout...", "" => C::Gallery(Gallery::PictureLayouts);
        "Picture Border...", "" => C::Gallery(Gallery::Outline);
        "Picture Effects...", "" => C::Gallery(Gallery::Effects);
    ]
    None, "Insert": [
        "Shapes...", "" => C::Gallery(Gallery::Shapes);
        "Chart...", "" => C::Form(FormKind::InsertChart);
        "SmartArt...", "" => C::Form(FormKind::InsertDiagram);
        "Icons...", "" => C::Gallery(Gallery::Icons);
        "Search Icons...", "" => C::Form(FormKind::Icons);
        "WordArt...", "" => C::Gallery(Gallery::WordArt);
        "Screenshot", "" => C::Screenshot { part: false };
        "Screen Clipping", "" => C::Screenshot { part: true };
        "New Drawing Canvas", "" => C::Draw(Drawing::Canvas);
        "Draw Text Box", "" => C::Draw(Drawing::TextBox { vertical: false });
        "Draw Vertical Text Box", "" => C::Draw(Drawing::TextBox { vertical: true });
    ]
    SHAPE, "Shape": [
        "Add Text", "" => C::AddText;
        "Change Shape...", "" => C::Gallery(Gallery::ChangeShape);
        "Fit Shape to Text", "" => C::FitToText(true);
        "Fixed Shape Size", "" => C::FitToText(false);
        "Create Text Box Link", "" => C::LinkTextBox;
        "Break Text Box Link", "" => C::BreakLink;
        "Fill with Picture...", "" => C::FillWithPicture;
        "Rename Object...", "" => C::Ask(Prompt::ObjectName);
        "Describe Object (Alt Text)...", "" => C::Ask(Prompt::AltText);
        "Format Shape...", "" => C::FormatObject;
    ]
    None, "Shape": [
        "Shape Styles...", "" => C::Gallery(Gallery::ShapeStyles);
        "Shape Fill...", "" => C::Gallery(Gallery::Fill);
        "Shape Outline...", "" => C::Gallery(Gallery::Outline);
        "Shape Effects...", "" => C::Gallery(Gallery::Effects);
        "3-D Format and Rotation...", "" => C::Form(FormKind::ThreeD);
        "Gradient Fill...", "" => C::Form(FormKind::GradientFill);
        "Text Direction in Shape...", "" => C::Gallery(Gallery::TextDirection);
        "Align Text in Shape...", "" => C::Gallery(Gallery::AlignText);
        "Transform Text...", "" => C::Gallery(Gallery::Transform);
    ]
    None, "Font": [
        "Text Effects...", "" => C::Gallery(Gallery::TextEffects);
        "Text Fill...", "" => C::Gallery(Gallery::TextFill);
        "Text Outline...", "" => C::Gallery(Gallery::TextOutline);
    ]
    LAYOUT, "Arrange": [
        "Position on Page...", "" => C::Gallery(Gallery::Position);
        "Bring Forward", "" => C::Arrange(Order::Forward);
        "Bring to Front", "" => C::Arrange(Order::ToFront);
        "Bring in Front of Text", "" => C::Arrange(Order::InFrontOfText);
        "Send Backward", "" => C::Arrange(Order::Backward);
        "Send to Back", "" => C::Arrange(Order::ToBack);
        "Send Behind Text", "" => C::Arrange(Order::BehindText);
        "Group Objects", "" => C::GroupObjects;
        "Ungroup Objects", "" => C::UngroupObjects;
        "Select All Objects", "" => C::SelectAllObjects;
        "Selection Pane", "Alt+F10" => C::SelectionPane;
    ]
    LAYOUT, "Align Objects": [
        "Align Objects Left", "" => C::AlignObjects(Align::Left);
        "Align Objects Center", "" => C::AlignObjects(Align::Center);
        "Align Objects Right", "" => C::AlignObjects(Align::Right);
        "Align Objects Top", "" => C::AlignObjects(Align::Top);
        "Align Objects Middle", "" => C::AlignObjects(Align::Middle);
        "Align Objects Bottom", "" => C::AlignObjects(Align::Bottom);
        "Distribute Objects Horizontally", "" => C::AlignObjects(Align::DistributeHorizontally);
        "Distribute Objects Vertically", "" => C::AlignObjects(Align::DistributeVertically);
    ]
    DRAW, "Drawing Tools": [
        "Put Pens Away (Select)", "" => C::Ink(InkCommand::Select);
        "Lasso Select", "" => C::Ink(InkCommand::Use(InkTool::Lasso));
        "Pen", "" => C::Ink(InkCommand::Pick(PenTip::Pen));
        "Pencil", "" => C::Ink(InkCommand::Pick(PenTip::Pencil));
        "Highlighter Pen", "" => C::Ink(InkCommand::Pick(PenTip::Highlighter));
        "Add Pen", "" => C::Ink(InkCommand::Add(PenTip::Pen));
        "Add Pencil", "" => C::Ink(InkCommand::Add(PenTip::Pencil));
        "Add Highlighter", "" => C::Ink(InkCommand::Add(PenTip::Highlighter));
        "Delete Pen", "" => C::Ink(InkCommand::Remove);
        "Pen Color and Thickness...", "" => C::Gallery(Gallery::PenOptions);
        "Stroke Eraser", "" => C::Ink(InkCommand::Eraser(Eraser::Stroke));
        "Small Eraser", "" => C::Ink(InkCommand::Eraser(Eraser::Small));
        "Medium Eraser", "" => C::Ink(InkCommand::Eraser(Eraser::Medium));
        "Large Eraser", "" => C::Ink(InkCommand::Eraser(Eraser::Large));
        "Ink to Shape", "" => C::Ink(InkCommand::ToShape);
        "Ink Replay", "" => C::Ink(InkCommand::Replay);
        "Hide Ink", "" => C::Ink(InkCommand::Hide);
        "Select Objects", "" => C::Ink(InkCommand::Use(InkTool::Frame));
    ]
    INSERT, "Lines by Hand": [
        "Draw Curve", "" => C::Draw(Drawing::Curve);
        "Draw Freeform", "" => C::Draw(Drawing::Freeform);
        "Draw Scribble", "" => C::Draw(Drawing::Scribble);
    ]
    DIAGRAM, "SmartArt": [
        "SmartArt Text Pane...", "" => C::Form(FormKind::DiagramText);
        "Add Shape After", "" => C::Diagram(DiagramCommand::Add(AddPlace::After));
        "Add Shape Before", "" => C::Diagram(DiagramCommand::Add(AddPlace::Before));
        "Add Shape Above", "" => C::Diagram(DiagramCommand::Add(AddPlace::Above));
        "Add Shape Below", "" => C::Diagram(DiagramCommand::Add(AddPlace::Below));
        "Add Assistant", "" => C::Diagram(DiagramCommand::Add(AddPlace::Assistant));
        "Promote Shape", "" => C::Diagram(DiagramCommand::Promote);
        "Demote Shape", "" => C::Diagram(DiagramCommand::Demote);
        "Move Shape Up", "" => C::Diagram(DiagramCommand::Up);
        "Move Shape Down", "" => C::Diagram(DiagramCommand::Down);
        "SmartArt Right to Left", "" => C::Diagram(DiagramCommand::TurnAround);
        "SmartArt Layouts...", "" => C::Gallery(Gallery::DiagramLayouts);
        "Change SmartArt Colors...", "" => C::Gallery(Gallery::DiagramColors);
        "SmartArt Styles...", "" => C::Gallery(Gallery::DiagramStyles);
        "Shape Picture...", "" => C::Diagram(DiagramCommand::Picture);
        "Remove Shape Picture", "" => C::Diagram(DiagramCommand::NoPicture);
        "Reset Graphic", "" => C::Diagram(DiagramCommand::Reset);
    ]
    CHART, "Chart": [
        "Edit Chart Data...", "" => C::Form(FormKind::ChartData);
        "Change Chart Type...", "" => C::Form(FormKind::ChartType);
        "Format Chart...", "" => C::Form(FormKind::ChartOptions);
        "Switch Row/Column", "" => C::Chart(ChartCommand::SwitchTable);
        "Chart Styles...", "" => C::Gallery(Gallery::ChartStyles);
        "Change Chart Colors...", "" => C::Gallery(Gallery::ChartColors);
        "Quick Layout...", "" => C::Gallery(Gallery::ChartLayouts);
    ]
    CHART, "Chart Elements": [
        "Chart Title...", "" => C::Gallery(Gallery::ChartTitle);
        "Legend...", "" => C::Gallery(Gallery::ChartLegend);
        "Data Labels...", "" => C::Gallery(Gallery::ChartLabels);
        "Axis Titles...", "" => C::Gallery(Gallery::ChartAxisTitles);
        "Chart Axes...", "" => C::Gallery(Gallery::ChartAxes);
        "Chart Gridlines...", "" => C::Gallery(Gallery::ChartGridlines);
    ]
    OUTLINING, "Outline": [
        "Outline Level...", "" => C::Gallery(Gallery::OutlineLevel);
        "Promote to Heading 1", "" => C::Outline(OutlineCommand::Level(1));
        "Demote to Body Text", "" => C::Outline(OutlineCommand::Level(0));
        "Move Heading Up", "" => C::Outline(OutlineCommand::Move { up: true });
        "Move Heading Down", "" => C::Outline(OutlineCommand::Move { up: false });
        "Expand", "" => C::Outline(OutlineCommand::Expand);
        "Collapse", "" => C::Outline(OutlineCommand::Collapse);
        "Show Level...", "" => C::Gallery(Gallery::OutlineShow);
        "Show All Levels", "" => C::Outline(OutlineCommand::Show(0));
        "Show Text Formatting", "" => C::Outline(OutlineCommand::TextFormatting);
        "Show First Line Only", "" => C::Outline(OutlineCommand::FirstLineOnly);
        "Close Outline View", "" => C::View(ViewMode::PrintLayout);
    ]
    DEVELOPER, "Controls": [
        "Rich Text Content Control", "" => control(NewControl::RichText);
        "Plain Text Content Control", "" => control(NewControl::Text);
        "Picture Content Control", "" => control(NewControl::Picture);
        "Building Block Gallery Content Control", "" => control(NewControl::Blocks);
        "Check Box Content Control", "" => control(NewControl::CheckBox);
        "Combo Box Content Control", "" => control(NewControl::ComboBox);
        "Drop-Down List Content Control", "" => control(NewControl::DropDown);
        "Date Picker Content Control", "" => control(NewControl::Date);
        "Repeating Section Content Control", "" => control(NewControl::Repeating);
        "Group Selection", "" => control(NewControl::Group);
        "Ungroup Selection", "" => C::Control(ControlCommand::Ungroup);
        "Design Mode (on/off)", "" => C::Control(ControlCommand::Design);
        "Content Control Properties...", "" => C::Form(FormKind::Control);
        "Remove Content Control", "" => C::Control(ControlCommand::Remove);
    ]
    DEVELOPER, "Fill In": [
        "Choose for This Control...", "Alt+Down" => C::Control(ControlCommand::Open);
        "Next Content Control", "" => C::Control(ControlCommand::Next);
        "Previous Content Control", "" => C::Control(ControlCommand::Previous);
        "Add Item to Repeating Section", "" => C::Control(ControlCommand::AddItem);
        "Delete Item from Repeating Section", "" => C::Control(ControlCommand::RemoveItem);
    ]
    VIEW, "Views": [
        "Print Layout", "Ctrl+Alt+P" => C::View(ViewMode::PrintLayout);
        "Web Layout", "" => C::View(ViewMode::WebLayout);
        "Outline", "Ctrl+Alt+O" => C::View(ViewMode::Outline);
        "Focus", "" => C::View(ViewMode::FocusMode);
        "Read Mode", "" => C::View(ViewMode::Read);
        "Draft", "Ctrl+Alt+N" => C::View(ViewMode::Draft);
        "Immersive Reader", "" => C::View(ViewMode::Immersive);
        "Full Screen View (on/off)", "" => C::Look(ViewCommand::FullScreen);
    ]
    VIEW, "Show & Zoom": [
        "Vertical Page Movement", "" => C::Look(ViewCommand::Flow(PageFlow::Column));
        "Side to Side", "" => C::Look(ViewCommand::Flow(PageFlow::Side));
        "Multiple Pages", "" => C::Look(ViewCommand::Flow(PageFlow::Many));
        "Zoom to 100%", "" => C::Look(ViewCommand::FullSize);
        "Page Width", "" => C::Look(ViewCommand::Wide);
        "Gridlines (on/off)", "" => C::Look(ViewCommand::Grid);
        "Split Window (on/off)", "Ctrl+Alt+S" => C::Look(ViewCommand::Split);
    ]
    VIEW, "Windows": [
        "New Window", "" => C::Window(WindowCommand::New);
        "Arrange All Windows", "" => C::Window(WindowCommand::ArrangeAll);
        "View Side by Side (on/off)", "" => C::Window(WindowCommand::Beside(None));
        "Synchronous Scrolling (on/off)", "" => C::Window(WindowCommand::ScrollTogether);
        "Reset Window Position", "" => C::Window(WindowCommand::ResetPlaces);
        "Next Window", "Ctrl+F6" => C::Window(WindowCommand::Next);
        "Switch Windows...", "" => C::Gallery(Gallery::Windows);
        "Close Document", "Ctrl+W" => C::Window(WindowCommand::Close);
    ]
    None, "Options": [
        "Options...", "" => C::Form(FormKind::Options);
        "Customize Ribbon...", "" => C::Form(FormKind::CustomizeRibbon);
        "Customize Keyboard...", "" => C::Form(FormKind::CustomizeKeyboard);
    ]
    VIEW, "Reading": [
        "Column Width: Narrow", "" => C::Read(ReadCommand::Width(ColumnWidth::Narrow));
        "Column Width: Normal", "" => C::Read(ReadCommand::Width(ColumnWidth::Normal));
        "Column Width: Wide", "" => C::Read(ReadCommand::Width(ColumnWidth::Wide));
        "Reading Color: None", "" => C::Read(ReadCommand::Color(PaperColor::White));
        "Reading Color: Sepia", "" => C::Read(ReadCommand::Color(PaperColor::Sepia));
        "Reading Color: Inverse", "" => C::Read(ReadCommand::Color(PaperColor::Dark));
        "Reading Layout: Columns", "" => C::Read(ReadCommand::Pages(true));
        "Reading Layout: Paper", "" => C::Read(ReadCommand::Pages(false));
        "Text Spacing for Reading (on/off)", "" => C::Read(ReadCommand::Spacing);
        "Syllables (on/off)", "" => C::Read(ReadCommand::Syllables);
        "Line Focus: Off", "" => C::Read(ReadCommand::Lines(0));
        "Line Focus: One Line", "" => C::Read(ReadCommand::Lines(1));
        "Line Focus: Three Lines", "" => C::Read(ReadCommand::Lines(3));
        "Line Focus: Five Lines", "" => C::Read(ReadCommand::Lines(5));
    ]
    REVIEW, "Speech": [
        "Read Aloud (on/off)", "Ctrl+Alt+Space" => C::Aloud(AloudCommand::Toggle);
        "Read Aloud: Pause or Go On", "" => C::Aloud(AloudCommand::Pause);
        "Read Aloud: Next Sentence", "" => C::Aloud(AloudCommand::Next);
        "Read Aloud: Sentence Before", "" => C::Aloud(AloudCommand::Previous);
        "Read Aloud: Faster", "" => C::Aloud(AloudCommand::Speed(1));
        "Read Aloud: Slower", "" => C::Aloud(AloudCommand::Speed(-1));
    ]
    REVIEW, "Compare & Protect": [
        "Compare Documents...", "" => C::Form(FormKind::Compare);
        "Combine Documents...", "" => C::Form(FormKind::Combine);
        "Restrict Editing...", "" => C::Form(FormKind::RestrictEditing);
        "Stop Protection...", "" => C::StopProtection;
        "Find Next Part I Can Change", "" => C::NextOpenPart;
        "Mark as Final (on/off)", "" => C::MarkFinal;
        "Always Open Read-Only (on/off)", "" => C::ReadOnlyAdvice;
        "Encrypt with Password...", "" => C::Form(FormKind::EncryptFile);
        "Sign This Document...", "" => C::Form(FormKind::Sign);
        "View Signatures...", "" => C::Form(FormKind::Signatures);
    ]
    None, "File": [
        "AutoSave (on/off)", "" => C::AutoSave;
        "Inspect Document...", "" => C::Form(FormKind::Inspect);
        "Version History...", "" => C::Form(FormKind::Versions);
        "Recover Unsaved Documents...", "" => C::Form(FormKind::LostWork);
        "Save as Template...", "" => C::SaveTemplate;
        "Document Template...", "" => C::Form(FormKind::Template);
        "Export Pages as Pictures...", "" => C::ExportImages;
        "Reset Default Formatting", "" => C::ResetDefaults;
        "Numerals: 123", "" => C::Numerals(kata_model::Numerals::Arabic);
        "Numerals: Arabic-Indic", "" => C::Numerals(kata_model::Numerals::Hindi);
        "Numerals: As the Text Around", "" => C::Numerals(kata_model::Numerals::Context);
    ]
    None, "Navigation": [
        "Go to Previous Word", "Ctrl+Left" => go(Motion::WordLeft);
        "Go to Next Word", "Ctrl+Right" => go(Motion::WordRight);
        "Go to Line Start", "Home" => go(Motion::LineStart);
        "Go to Line End", "End" => go(Motion::LineEnd);
        "Go to Previous Paragraph", "Ctrl+Up" => go(Motion::ParagraphUp);
        "Go to Next Paragraph", "Ctrl+Down" => go(Motion::ParagraphDown);
        "Go to Document Start", "Ctrl+Home" => go(Motion::DocumentStart);
        "Go to Document End", "Ctrl+End" => go(Motion::DocumentEnd);
        "Page Up", "PgUp" => go(Motion::PageUp);
        "Page Down", "PgDn" => go(Motion::PageDown);
        "Select to Previous Word", "Ctrl+Shift+Left" => extend(Motion::WordLeft);
        "Select to Next Word", "Ctrl+Shift+Right" => extend(Motion::WordRight);
        "Select to Line Start", "Shift+Home" => extend(Motion::LineStart);
        "Select to Line End", "Shift+End" => extend(Motion::LineEnd);
        "Select to Previous Paragraph", "Ctrl+Shift+Up" => extend(Motion::ParagraphUp);
        "Select to Next Paragraph", "Ctrl+Shift+Down" => extend(Motion::ParagraphDown);
        "Select to Document Start", "Ctrl+Shift+Home" => extend(Motion::DocumentStart);
        "Select to Document End", "Ctrl+Shift+End" => extend(Motion::DocumentEnd);
        "Select Page Up", "Shift+PgUp" => extend(Motion::PageUp);
        "Select Page Down", "Shift+PgDn" => extend(Motion::PageDown);
        "Delete Previous Word", "Ctrl+Backspace" => C::DeleteWord { forward: false };
        "Delete Next Word", "Ctrl+Delete" => C::DeleteWord { forward: true };
    ]
];

/// The key as the shortcuts in [`COMMANDS`] write it.
pub(crate) fn key_name(key: UiKey, mods: Modifiers) -> Option<String> {
    let name = match key {
        UiKey::Char(c) if mods.primary() || mods.alt => match c {
            '-' if mods.shift => '_'.to_string(),
            c => c.to_uppercase().to_string(),
        },
        UiKey::F(n) => format!("F{n}"),
        UiKey::Left => "Left".into(),
        UiKey::Right => "Right".into(),
        UiKey::Up => "Up".into(),
        UiKey::Down => "Down".into(),
        UiKey::Home => "Home".into(),
        UiKey::End => "End".into(),
        UiKey::PageUp => "PgUp".into(),
        UiKey::PageDown => "PgDn".into(),
        UiKey::Enter => "Enter".into(),
        UiKey::Space => "Space".into(),
        UiKey::Backspace => "Backspace".into(),
        UiKey::Delete => "Delete".into(),
        _ => return None,
    };
    let mut out = String::new();
    for (held, label) in [
        (mods.primary(), "Ctrl+"),
        (mods.alt, "Alt+"),
        (mods.shift, "Shift+"),
    ] {
        if held {
            out.push_str(label);
        }
    }
    out.push_str(&name);
    Some(out)
}

pub fn command_for_key(key: UiKey, mods: Modifiers) -> Option<WordCommand> {
    let name = key_name(key, mods)?;
    COMMANDS
        .iter()
        .find(|c| c.shortcut == name)
        .map(|c| c.command)
}

pub fn menu(tab: RibbonTab) -> impl Iterator<Item = &'static CommandInfo> {
    COMMANDS.iter().filter(move |c| c.menu == Some(tab))
}

impl AppController {
    /// Says in the status bar why nothing happened, or what did.
    pub(crate) fn say(&mut self, message: impl Into<String>) {
        self.status_message = Some(message.into());
    }

    pub fn run_word_command(&mut self, command: WordCommand) {
        self.active_popover = None;
        self.before_command(&command);
        // What the buttons of the File page do shows above the document, except for a switch.
        if self.backstage_open && command != WordCommand::AutoSave {
            self.close_backstage();
        }
        match command {
            C::Ask(prompt) => self.ask(prompt),
            C::Form(kind) => self.open_form(kind),
            C::Effect(effect) => self.toggle_effect(effect),
            C::Bullet(n) => self.use_bullet(crate::forms::BULLETS[usize::from(n)]),
            C::NumberFormat(n) => {
                let (fmt, before, after, _) = crate::forms::NUMBER_FORMATS[usize::from(n)];
                self.use_number_format(fmt, before, after);
            }
            C::ListDesign(n) => self.use_list_design(n.into()),
            C::StyleSet(n) => self.use_style_set(n.into()),
            C::ThemeColors(n) => self.use_theme_colors(n.into()),
            C::ThemeFonts(n) => self.use_theme_fonts(n.into()),
            C::ParagraphSpacing(n) => self.use_paragraph_spacing(n.into()),
            C::CoverDesign(n) => self.insert_cover_design(n.into()),
            C::RemoveCoverPage => self.remove_cover_page(),
            C::PaperSize(n) => self.use_paper(n.into()),
            C::KeepDesign => self.keep_design(),
            C::BrowseThemes => {
                self.open_builtin_file_browser(crate::file_panel::FilePanelMode::LoadTheme, "");
            }
            C::SaveTheme => {
                let name = format!("{}.thmx", self.doc.theme.name);
                self.open_builtin_file_browser(crate::file_panel::FilePanelMode::SaveTheme, &name);
            }
            C::Hyphenate(on) => self.set_hyphenation(on),
            C::PageText(direction) => self.turn_page_text(direction),
            C::Look(command) => self.run_view_command(command),
            C::Read(command) => self.run_read_command(command),
            C::Window(command) => self.run_window_command(command),
            C::Aloud(command) => self.run_aloud_command(command),
            C::FitOnePage => self.fit_one_page_less(),
            C::Undo(steps) => self.undo_steps(steps.into()),
            C::CopyFormatting => self.copy_formatting(),
            C::PasteFormatting => self.paste_formatting(),
            C::SelectAllSimilar => self.select_all_similar(),
            C::Pane(pane) => self.toggle_side_pane(pane),
            C::Underline(style) => self.set_underline(style),
            C::UnderlineColor(color) => self.set_underline_color(color),
            C::DoubleStrikethrough => {
                self.toggle_text(|p| p.double_strike, |d| &mut d.double_strike);
            }
            C::SmallCaps => self.toggle_text(|p| p.small_caps, |d| &mut d.small_caps),
            C::HiddenText => self.toggle_text(|p| p.vanish, |d| &mut d.vanish),
            C::CharacterSpacing(change) => self.change_character_spacing(change),
            C::SetDefaultFont => self.set_default_font(),
            C::NextCase => self.next_case(),
            C::PasteTextOnly => self.paste_as(kata_io::PasteMode::KeepTextOnly),
            C::PasteSource => self.paste_as(kata_io::PasteMode::KeepSource),
            C::PasteMerge => self.paste_as(kata_io::PasteMode::MergeFormatting),
            C::RepeatLast => self.repeat_last(),
            C::Distribute => self.edit_paragraphs("Distribute", |p| {
                p.alignment = Some(kata_model::Alignment::Distributed);
            }),
            C::Direction { right_to_left } => {
                self.edit_paragraphs("Text Direction", |p| p.bidi = Some(right_to_left));
            }
            C::HangingIndent(change) => self.change_hanging_indent(change),
            C::ToggleSpaceBefore => self.toggle_space_before(),
            C::HorizontalLine => self.insert_horizontal_line(),
            C::RestartNumbering => self.restart_numbering(),
            C::ContinueNumbering => self.continue_numbering(),
            C::Promote if self.view_mode == ViewMode::Outline => {
                self.run_outline(OutlineCommand::Shift(-1));
            }
            C::Promote => self.change_level(-1),
            C::Demote if self.view_mode == ViewMode::Outline => {
                self.run_outline(OutlineCommand::Shift(1));
            }
            C::Demote => self.change_level(1),
            C::BodyText => self.make_body_text(),
            C::MoveParagraph { up } if self.view_mode == ViewMode::Outline => {
                self.run_outline(OutlineCommand::Move { up });
            }
            C::MoveParagraph { up } => self.move_paragraphs(up),
            C::UpdateStyle => self.update_style_to_match(),
            C::DeleteStyle => self.delete_style(),
            C::Move { motion, extend } => self.move_caret(motion, extend),
            C::DeleteWord { forward } => self.delete_word(forward),
            C::SelectWord => self.select_around(text::Unit::Word),
            C::SelectSentence => self.select_around(text::Unit::Sentence),
            C::SelectParagraph => self.select_around(text::Unit::Paragraph),
            C::ExtendSelection => self.extend_selection(),
            C::BlankPage => self.insert_blank_page(),
            C::ColumnBreak => {
                self.insert_inline("Column Break", kata_model::InlineKind::ColumnBreak);
            }
            C::DateTime => self.insert_date(),
            C::TextFromFile => {
                self.open_builtin_file_browser(crate::file_panel::FilePanelMode::InsertText, "");
            }
            C::Character(c) => self.insert_text(&c.to_string()),
            C::RemoveLink => self.remove_link(),
            C::EditHeader => self.edit_margin_text(true),
            C::EditFooter => self.edit_margin_text(false),
            C::RemoveHeader => self.remove_margin_text(true),
            C::RemoveFooter => self.remove_margin_text(false),
            C::PageCount => self.insert_field("NUMPAGES"),
            C::PageNumberFormat(format) => self.edit_section("Page Number Format", |p| {
                p.page_number_format = format;
            }),
            C::ContinuePageNumbers => {
                self.edit_section("Continue Page Numbers", |p| p.page_number_start = None);
            }
            C::LinkToPrevious => self.toggle_link_to_previous(),
            C::NextHeaderSection { back } => self.go_to_next_header(back),
            C::SectionBreak(kind) => self.insert_section_break(kind),
            C::RemoveSectionBreak => self.remove_section_break(),
            C::CellPlace(down, across) => self.place_in_cells(down, across),
            C::LineBetweenColumns => self.edit_section("Line Between Columns", |p| {
                p.column_separator = !p.column_separator;
            }),
            C::LineNumbers(restart) => self.edit_section("Line Numbers", |p| {
                p.line_numbers =
                    restart.map(|restart| kata_model::LineNumbers { every: 1, restart });
            }),
            C::PageColor(color) => self.set_page_color(color),
            C::Endnote => self.insert_note(true),
            C::NextNote { back } => self.go_to_next_note(back),
            C::GoToNote => self.go_between_note_and_text(),
            C::RemoveToc => self.remove_toc(),
            C::TableOfContents => {
                let list = contents::List::headings(3);
                self.insert_list(&list, Some("Contents"), 1);
            }
            C::TableOfFigures => self.insert_table_of_figures(),
            C::MarkIndexEntry => self.mark_index_entry(),
            C::ContentsLevel(level) => self.set_contents_level(level),
            C::Cite(n) => {
                let source = self.doc.settings.sources.get(usize::from(n));
                if let Some(tag) = source.map(|s| s.tag.clone()) {
                    self.insert_citation(&tag);
                }
            }
            C::CitationStyle(n) => {
                self.set_citation_style(kata_model::CitationStyle::ALL[usize::from(n)].0);
            }
            C::Bibliography(n) => {
                let titles = [
                    None,
                    Some("Bibliography"),
                    Some("References"),
                    Some("Works Cited"),
                ];
                self.insert_bibliography(titles[usize::from(n)]);
            }
            C::UpdateFields => {
                let n = self.refresh_fields();
                self.say(format!("Updated {n} field(s)"));
            }
            C::FieldCodes => self.toggle_field_codes(),
            C::InsertProperty(n) => self.insert_property(n.into()),
            C::InsertBlock(n) => self.insert_block(n.into()),
            C::ExpandBlock => self.expand_block(),
            C::Outline(command) => self.run_outline(command),
            C::View(mode) => self.set_view(mode),
            C::InsertIndex => {
                let list = contents::List::new(r#"INDEX \e ", " \c "1""#);
                self.insert_list(&list, None, 1);
            }
            C::GoBack => self.go_back(),
            C::ToggleUnicode => self.toggle_unicode(),
            C::SelectSimilar => self.select_similar(),
            C::CheckAccessibility => self.check_accessibility(),
            C::CutToSpike => self.cut_to_spike(),
            C::InsertSpike => self.insert_spike(),
            C::OpenLink => match self.link_at(self.doc.selection.head) {
                Some(target) => self.open_link(&target),
                None => self.say("There is no link at the cursor"),
            },
            C::UnlinkFields => self.unlink_fields(),
            C::NextField { back } => self.go_to_next_field(back),
            C::NextComment { back } => self.go_to_next_comment(back),
            C::ResolveComment => self.resolve_comment_here(),
            C::DeleteComment => self.delete_comment_here(),
            C::DeleteAllComments { only_resolved } => self.delete_comments(only_resolved),
            C::NextChange { back } => self.go_to_next_change(back),
            C::ResolveChange { accept, go_on } => self.resolve_change_here(accept, go_on),
            C::SettleAll { accept, only_shown } => self.settle_all_changes(accept, only_shown),
            C::ShowMarkup(part) => {
                let mut view = self.doc.change_view.clone();
                let on = match part {
                    MarkupPart::Text => &mut view.show_text,
                    MarkupPart::Formatting => &mut view.show_formatting,
                    MarkupPart::Comments => &mut view.show_comments,
                };
                *on = !*on;
                self.show_changes_as(view);
            }
            C::ShowPerson(n) => {
                let mut view = self.doc.change_view.clone();
                if let Some(name) = view.people.get(usize::from(n)).cloned()
                    && !view.hidden_people.remove(&name)
                {
                    view.hidden_people.insert(name);
                }
                self.show_changes_as(view);
            }
            C::ShowEverybody => {
                let mut view = self.doc.change_view.clone();
                view.hidden_people.clear();
                self.show_changes_as(view);
            }
            C::StopProtection => self.stop_protection(),
            C::NextOpenPart => self.go_to_open_part(),
            C::MarkFinal => self.toggle_final(),
            C::ReadOnlyAdvice => self.toggle_read_only_advice(),
            C::EditAnyway => {
                self.read_only_file = false;
                self.say("Changes can be saved in the file again");
            }
            C::NextSpellingError => self.go_to_next_spelling_error(),
            C::LockFields(lock) => self.lock_fields(lock),
            C::FieldCodesHere => self.toggle_codes_here(),
            C::AutoSave => self.toggle_auto_save(),
            C::SaveTemplate => self.save_as_template(),
            C::ExportImages => self.ask_for_image_file(),
            C::ResetDefaults => self.reset_default_formats(),
            C::Numerals(which) => {
                self.settings.numerals = which;
                self.save_settings();
                self.use_change_view();
                self.doc.mark_all_dirty();
                self.relayout();
            }
            C::OnePage => self.zoom_to_one_page(),
            C::Print => self.open_print_page(None),
            C::Mail(command) => self.run_mail_command(command),
            C::Control(command) => self.run_control_command(command),
            C::Chart(command) => self.run_chart_command(command),
            C::Diagram(command) => self.run_diagram_command(command),
            C::Object(command) => self.run_object_command(command),
            C::Ink(command) => self.run_ink_command(command),
            C::TextToTable => self.text_to_table(),
            C::TableToText => self.table_to_text(),
            C::SelectCell => self.select_in_table(table::Part::Cell),
            C::SelectRow => self.select_in_table(table::Part::Row),
            C::SelectColumn => self.select_in_table(table::Part::Column),
            C::InsertRows { below } => self.insert_table_rows(below),
            C::InsertColumns { right } => self.insert_table_columns(right),
            C::DeleteCells(how) => self.delete_cells(how),
            C::MergeCells => self.merge_cells(),
            C::AutoFit(how) => self.auto_fit(how),
            C::TurnCellText => self.turn_cell_text(),
            C::CellText(way) => self.edit_cells("Text Direction", |c| c.direction = way),
            C::TableDirection { right_to_left } => self.table_direction(right_to_left),
            C::AlignTable(align) => self.align_table(align),
            C::ViewGridlines => {
                self.show_gridlines = !self.show_gridlines;
                self.say(if self.show_gridlines {
                    "Lines without a border show as dashes. They are not printed"
                } else {
                    "Gridlines are hidden"
                });
            }
            C::TableTool(tool) => self.use_table_tool(tool),
            C::CellLines(lines) => self.set_cell_lines(lines),
            C::NoCellColor => self.shade_cells(None),
            C::PenStyle(n) => {
                if let Some((style, _)) = crate::forms::BORDER_STYLES.get(usize::from(n)) {
                    self.table_pen.style = *style;
                    self.pick_up_pen();
                }
            }
            C::PenWidth(n) => {
                if let Some(width) = crate::forms::LINE_WIDTHS.get(usize::from(n)) {
                    self.table_pen.width = kata_primitives::EighthPt(*width);
                    self.pick_up_pen();
                }
            }
            C::TableStyle(n) => self.apply_table_style(usize::from(n)),
            C::DeleteTableStyle => self.delete_table_style(),
            C::QuickTable(n) => self.insert_quick_table(usize::from(n)),
            C::SelectTable => self.select_in_table(table::Part::Table),
            C::DeleteTable => self.delete_table(),
            C::SplitTable => self.split_table(),
            C::DistributeRows => self.distribute_rows(),
            C::DistributeColumns => self.distribute_columns(),
            C::RepeatHeaderRows => self.toggle_header_rows(),
            C::KeepRowsWhole => self.toggle_keep_rows_whole(),
            C::SortTable { ascending } => self.sort_table(ascending),
            C::ToggleTablePart(part) => self.toggle_table_part(part),
            C::Gallery(gallery) => {
                self.menu_scroll = 0;
                self.active_popover = Some(ActivePopover::Gallery(gallery));
            }
            C::Draw(what) => self.start_drawing(what),
            C::AlignObjects(align) => self.align_selected(align),
            C::Arrange(order) => self.arrange_selected(order),
            C::GroupObjects => self.group_selected(),
            C::UngroupObjects => self.ungroup_selected(),
            C::SelectAllObjects => self.select_all_objects(),
            C::SelectionPane => self.toggle_side_pane(SidePane::Selection),
            C::HideAll(hidden) => self.hide_all(hidden),
            C::CropTool => self.toggle_crop_tool(),
            C::ResetPictureLook => self.reset_picture_look(),
            C::RemoveBackground if self.background.is_some() => {}
            C::RemoveBackground => self.begin_background(),
            C::Background(command) => self.run_background_command(command),
            C::FillWithPicture => {
                if self.selected_shape().is_some() {
                    self.open_builtin_file_browser(crate::file_panel::FilePanelMode::ShapeFill, "");
                } else {
                    self.say("Select a shape first");
                }
            }
            C::TurnText(turn) => {
                self.edit_shapes("Text Direction", |shape| shape.text.turn = turn);
            }
            C::AnchorText(anchor) => self.anchor_text(anchor),
            C::FitToText(on) => {
                self.edit_shapes("Resize Shape to Fit Text", |shape| shape.text.grows = on);
            }
            C::LinkTextBox => self.link_text_box(),
            C::BreakLink => self.break_text_link(),
            C::AddText => {
                if !self.write_in_selected() {
                    self.say("Select one shape first");
                }
            }
            C::FormatObject => self.modal_dialog = Some(ModalDialogKind::FormatObject),
            C::Screenshot { part } => self.insert_screenshot(part),
            C::NewEquation => self.new_equation(&kata_model::MathExpr::default()),
            C::ReadyEquation(n) => self.insert_ready_equation(n.into()),
            C::Structure(kind, n) => self.insert_structure(kind, n.into()),
            C::MathSymbol(symbol) => {
                self.insert_in_equation("Insert Symbol", &kata_model::MathExpr::text(symbol));
            }
            C::MathFormat(format) => self.math_format(format),
            C::MathWords => self.toggle_math_words(),
            C::MathConvert { linear, all } => self.convert_equations(linear, all),
            C::MathDisplay(on) => self.set_equation_display(on),
            C::MathAlign(align) => self.align_equation(align),
            C::MathNumber => self.number_equation(),
            C::MathStructure(change) => self.change_structure(change),
            C::ChangePicture if self.selected_diagram().is_some() => {
                self.run_diagram_command(DiagramCommand::Picture);
            }
            C::ChangePicture => {
                if self.selected_object().is_some() {
                    self.open_builtin_file_browser(
                        crate::file_panel::FilePanelMode::ChangePicture,
                        "",
                    );
                } else {
                    self.say("Select a picture first");
                }
            }
        }
    }

    fn ask(&mut self, prompt: Prompt) {
        let Some(text) = self.prompt_start(prompt) else {
            return;
        };
        self.modal_dialog = None;
        self.inline_modal = Some(InlineModalKind::Word(prompt));
        self.inline_modal_text = text;
    }

    /// What the prompt starts with, or `None` (and a message) when there is nothing to change.
    fn prompt_start(&mut self, prompt: Prompt) -> Option<String> {
        let nothing = |ctrl: &mut Self, message: &str| {
            ctrl.say(message);
            None
        };
        match prompt {
            Prompt::RowHeight | Prompt::ColumnWidth | Prompt::Formula => {
                let para = self.doc.selection.head.paragraph;
                if self.find_containing_table(para).is_none() {
                    return nothing(self, "Put the cursor in a table first");
                }
                if prompt == Prompt::Formula {
                    return Some("SUM(ABOVE)".into());
                }
            }
            Prompt::AltText | Prompt::Crop => {
                if self.selected_object().is_none() {
                    return nothing(self, "Select a picture first");
                }
                if prompt == Prompt::AltText {
                    return Some(self.selected_alt_text());
                }
            }
            Prompt::FillColor | Prompt::OutlineColor => {
                if self.selected_object().is_none() {
                    return nothing(self, "Select a shape or picture first");
                }
            }
            Prompt::ObjectName => {
                return match self.selected_float {
                    Some(id) => Some(self.object_name(id)),
                    None => nothing(self, "Select a floating object first"),
                };
            }
            Prompt::Setting(setting) => {
                let v = self.setting(setting).unwrap_or(0.0);
                return Some(format!("{}", (v * 100.0).round() / 100.0));
            }
            Prompt::CommentReply if self.comment_here().is_none() => {
                return nothing(self, "There is no comment at the cursor");
            }
            Prompt::FieldCode => {
                return match self.field_here() {
                    Some((_, _, code)) => Some(code),
                    None => nothing(self, "There is no field at the cursor"),
                };
            }
            Prompt::Language => return Some(self.active_resolved_run_props().lang),
            _ => {}
        }
        Some(String::new())
    }

    pub fn answer_word_prompt(&mut self, prompt: Prompt, text: &str) {
        let text = text.trim();
        let understood = match prompt {
            Prompt::StyleName => {
                self.create_style(text);
                true
            }
            Prompt::PageNumberStart => text.parse().is_ok_and(|start| {
                self.edit_section("Page Number Start", |p| p.page_number_start = Some(start));
                true
            }),
            Prompt::PageColor => self.answer_page_color(text),
            Prompt::Columns => text
                .parse()
                .ok()
                .filter(|n| (1..=12).contains(n))
                .is_some_and(|n| {
                    self.edit_section("Set Columns", |p| p.columns = n);
                    true
                }),
            Prompt::RowHeight => self.set_row_height(text),
            Prompt::ColumnWidth => self.set_column_width(text),
            Prompt::AltText => {
                self.set_selected_alt_text(text);
                true
            }
            Prompt::Crop => self.crop_selected_picture(text),
            Prompt::FillColor => {
                self.answer_object_color(text, |tone| Change::Fill(Fill::Solid(tone)))
            }
            Prompt::OutlineColor => {
                self.answer_object_color(text, |tone| Change::Line(LineChange::Color(Some(tone))))
            }
            Prompt::TextFillColor => {
                self.answer_object_color(text, |tone| Change::TextFill(Fill::Solid(tone)))
            }
            Prompt::ObjectName => {
                self.rename_object(text);
                true
            }
            Prompt::Setting(setting) => {
                self.modal_dialog = Some(ModalDialogKind::FormatObject);
                let number = text.trim_end_matches(|c: char| !c.is_ascii_digit());
                let number = number.replace(',', ".").parse::<f64>().ok();
                number.filter(|v| v.is_finite()).is_some_and(|v| {
                    self.set_setting(setting, v);
                    true
                })
            }
            Prompt::CommentReply => {
                self.reply_to_comment(text);
                true
            }
            Prompt::Formula => {
                self.insert_formula(text);
                true
            }
            Prompt::FieldCode => {
                self.change_field_code(text);
                true
            }
            Prompt::Language => {
                let lang = text.to_string();
                self.toggle_run_format(|_, delta| delta.lang = Some(lang));
                true
            }
            Prompt::CharacterSpacing => {
                let points = text.trim_end_matches("pt").trim().parse::<f32>().ok();
                points.filter(|p| p.abs() <= 100.0).is_some_and(|points| {
                    let spacing = Twip((points * 20.0).round() as i32);
                    self.toggle_run_format(|_, delta| delta.spacing = Some(spacing));
                    true
                })
            }
        };
        if !understood {
            self.say(format!("\"{text}\" does not fit: {}", prompt.title()));
        }
    }

    fn repeat_last(&mut self) {
        match self.last_edit.clone() {
            Some(action) => self.dispatch_widget_action(action, 0.0, 0.0),
            None => self.say("Nothing to repeat yet"),
        }
    }

    /// Remembers what F4 does again. Undo and moving around do not count.
    pub(crate) fn remember_edit(&mut self, action: WidgetAction, edits_before: u64) {
        let says_what = !matches!(
            action,
            WidgetAction::Word(C::RepeatLast)
                | WidgetAction::SubmitInlineModal
                | WidgetAction::FileBrowserConfirm
                | WidgetAction::ExecutePaletteCommand(_)
        );
        if says_what && self.edits_made != edits_before {
            self.last_edit = Some(action);
        }
    }
}
