//! Word commands beyond the ones with a button of their own: one list that the "More" menus, the
//! command search and the keyboard all use.

mod contents;
mod extra;
mod insert;
mod review;
mod table;
mod text;

use kata_model::{LineNumberRestart, NumFmt, SectionBreakType, UnderlineStyle};
use kata_primitives::{Color, Twip};

use crate::controller::{AppController, Modifiers, RibbonTab, UiKey};
use crate::widgets::{InlineModalKind, WidgetAction};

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
    Field,
    FieldCode,
    CrossReference,
    Language,
    CharacterSpacing,
    Formula,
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
            Self::Formula => "Formula (e.g. SUM(ABOVE), A1*B1, AVERAGE(B2:B9))",
            Self::Field => "Field code (e.g. NUMPAGES, SEQ Figure, REF name)",
            Self::FieldCode => "Change the field code",
            Self::CrossReference => "Name of the bookmark to refer to",
            Self::Language => "Proofing language (e.g. en-US, en-GB, de-DE)",
            Self::CharacterSpacing => "Room between characters in points (e.g. 1.5 or -0.5)",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WordCommand {
    Ask(Prompt),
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
    PasteMerge,
    RepeatLast,
    // Paragraphs, lists and styles
    Distribute,
    Direction { right_to_left: bool },
    HangingIndent(Twip),
    ToggleSpaceBefore,
    HorizontalLine,
    RestartNumbering,
    ContinueNumbering,
    Promote,
    Demote,
    BodyText,
    MoveParagraph { up: bool },
    UpdateStyle,
    DeleteStyle,
    // Moving and selecting
    Move { motion: Motion, extend: bool },
    DeleteWord { forward: bool },
    SelectWord,
    SelectSentence,
    SelectParagraph,
    ExtendSelection,
    // Insert
    CoverPage,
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
    NextHeaderSection { back: bool },
    // Layout
    SectionBreak(SectionBreakType),
    RemoveSectionBreak,
    LineBetweenColumns,
    LineNumbers(Option<LineNumberRestart>),
    PageColor(Option<Color>),
    // References
    Endnote,
    NextNote { back: bool },
    GoToNote,
    RemoveToc,
    TableOfContents,
    TableOfFigures,
    MarkIndexEntry,
    InsertIndex,
    OpenLink,
    GoBack,
    ToggleUnicode,
    SelectSimilar,
    CheckAccessibility,
    CutToSpike,
    InsertSpike,
    UnlinkFields,
    NextField { back: bool },
    // Review
    NextComment { back: bool },
    ResolveComment,
    DeleteComment,
    DeleteAllComments { only_resolved: bool },
    NextChange { back: bool },
    ResolveChange { accept: bool },
    Compare,
    NextSpellingError,
    // View and files
    OnePage,
    Print,
    PrintMerged,
    // Tables
    TextToTable,
    TableToText,
    SelectCell,
    SelectRow,
    SelectTable,
    DeleteTable,
    SplitTable,
    DistributeRows,
    DistributeColumns,
    RepeatHeaderRows,
    KeepRowsWhole,
    SortTable { ascending: bool },
    ToggleTablePart(TablePart),
    // Pictures
    ChangePicture,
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
const VIEW: Option<RibbonTab> = Some(RibbonTab::View);
const TABLE: Option<RibbonTab> = Some(RibbonTab::TableLayout);
const TABLE_DESIGN: Option<RibbonTab> = Some(RibbonTab::TableDesign);
const PICTURE: Option<RibbonTab> = Some(RibbonTab::PictureFormat);
const HEADER: Option<RibbonTab> = Some(RibbonTab::HeaderFooter);

use WordCommand as C;

/// Every command, in menu order.
pub const COMMANDS: &[CommandInfo] = commands![
    HOME, "Font": [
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
        "Change Case (next)", "Shift+F3" => C::NextCase;
        "Expand Character Spacing", "" => C::CharacterSpacing(Twip(20));
        "Condense Character Spacing", "" => C::CharacterSpacing(Twip(-10));
        "Normal Character Spacing", "" => C::CharacterSpacing(Twip(0));
        "Character Spacing...", "" => C::Ask(Prompt::CharacterSpacing);
        "Use This Font as Default", "" => C::SetDefaultFont;
    ]
    HOME, "Paragraph": [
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
    HOME, "Styles & Editing": [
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
        "Cover Page", "" => C::CoverPage;
        "Blank Page", "" => C::BlankPage;
        "Column Break", "Ctrl+Shift+Enter" => C::ColumnBreak;
        "Convert Text to Table", "" => C::TextToTable;
    ]
    INSERT, "Text": [
        "Date & Time", "Alt+Shift+D" => C::DateTime;
        "Text from File...", "" => C::TextFromFile;
        "Field...", "Ctrl+F9" => C::Ask(Prompt::Field);
        "Cross-reference...", "" => C::Ask(Prompt::CrossReference);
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
    HEADER, "Navigation": [
        "Go to Header", "" => C::EditHeader;
        "Go to Footer", "" => C::EditFooter;
        "Previous Section", "" => C::NextHeaderSection { back: true };
        "Next Section", "" => C::NextHeaderSection { back: false };
        "Link to Previous", "" => C::LinkToPrevious;
    ]
    DESIGN, "Page Colour": [
        "No Page Colour", "" => C::PageColor(None);
        "Page Colour: Cream", "" => C::PageColor(Some(Color::rgb(0xFF, 0xF8, 0xE1)));
        "Page Colour: Light Blue", "" => C::PageColor(Some(Color::rgb(0xE3, 0xF2, 0xFD)));
        "Page Colour: Light Green", "" => C::PageColor(Some(Color::rgb(0xE8, 0xF5, 0xE9)));
        "Page Colour: Light Grey", "" => C::PageColor(Some(Color::rgb(0xF2, 0xF2, 0xF2)));
        "More Page Colours...", "" => C::Ask(Prompt::PageColor);
    ]
    LAYOUT, "Breaks": [
        "Section Break: Next Page", "" => C::SectionBreak(SectionBreakType::NextPage);
        "Section Break: Continuous", "" => C::SectionBreak(SectionBreakType::Continuous);
        "Section Break: Even Page", "" => C::SectionBreak(SectionBreakType::EvenPage);
        "Section Break: Odd Page", "" => C::SectionBreak(SectionBreakType::OddPage);
        "Remove Section Break", "" => C::RemoveSectionBreak;
        "Column Break ", "" => C::ColumnBreak;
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
    ]
    REFERENCES, "Lists & Fields": [
        "Insert Table of Figures", "" => C::TableOfFigures;
        "Mark Index Entry", "Alt+Shift+X" => C::MarkIndexEntry;
        "Insert Index", "" => C::InsertIndex;
        "Remove Table of Contents", "" => C::RemoveToc;
        "Edit Field Code...", "" => C::Ask(Prompt::FieldCode);
        "Turn Fields into Text", "Ctrl+Shift+F9" => C::UnlinkFields;
        "Next Field", "F11" => C::NextField { back: false };
        "Previous Field", "Shift+F11" => C::NextField { back: true };
    ]
    MAILINGS, "Finish": [
        "Print Merged Documents...", "" => C::PrintMerged;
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
        "Accept This Change", "" => C::ResolveChange { accept: true };
        "Reject This Change", "" => C::ResolveChange { accept: false };
        "Compare with Another Version...", "" => C::Compare;
        "Next Spelling Error", "F7" => C::NextSpellingError;
        "Set Proofing Language...", "" => C::Ask(Prompt::Language);
        "Check Accessibility (next)", "" => C::CheckAccessibility;
    ]
    VIEW, "Zoom & Print": [
        "One Page", "" => C::OnePage;
        "Print...", "Ctrl+P" => C::Print;
    ]
    TABLE, "Select & Delete": [
        "Select Cell", "" => C::SelectCell;
        "Select Row", "" => C::SelectRow;
        "Select Table", "" => C::SelectTable;
        "Delete Table", "" => C::DeleteTable;
        "Split Table", "" => C::SplitTable;
        "Convert to Text", "" => C::TableToText;
    ]
    TABLE, "Size & Rows": [
        "Row Height...", "" => C::Ask(Prompt::RowHeight);
        "Column Width...", "" => C::Ask(Prompt::ColumnWidth);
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
    PICTURE, "Picture": [
        "Alt Text...", "" => C::Ask(Prompt::AltText);
        "Crop...", "" => C::Ask(Prompt::Crop);
        "Change Picture...", "" => C::ChangePicture;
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
fn key_name(key: UiKey, mods: Modifiers) -> Option<String> {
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
        match command {
            C::Ask(prompt) => self.ask(prompt),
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
            C::Promote => self.change_level(-1),
            C::Demote => self.change_level(1),
            C::BodyText => self.make_body_text(),
            C::MoveParagraph { up } => self.move_paragraphs(up),
            C::UpdateStyle => self.update_style_to_match(),
            C::DeleteStyle => self.delete_style(),
            C::Move { motion, extend } => self.move_caret(motion, extend),
            C::DeleteWord { forward } => self.delete_word(forward),
            C::SelectWord => self.select_around(text::Unit::Word),
            C::SelectSentence => self.select_around(text::Unit::Sentence),
            C::SelectParagraph => self.select_around(text::Unit::Paragraph),
            C::ExtendSelection => self.extend_selection(),
            C::CoverPage => self.insert_cover_page(),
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
                let list = contents::List::Headings { levels: 3 };
                self.insert_list(&list, Some("Contents"));
            }
            C::TableOfFigures => self.insert_table_of_figures(),
            C::MarkIndexEntry => self.mark_index_entry(),
            C::InsertIndex => self.insert_list(&contents::List::Index, None),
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
            C::ResolveChange { accept } => self.resolve_change_here(accept),
            C::Compare => {
                self.open_builtin_file_browser(crate::file_panel::FilePanelMode::Compare, "");
            }
            C::NextSpellingError => self.go_to_next_spelling_error(),
            C::OnePage => self.zoom_to_one_page(),
            C::Print => self.open_print_page(None),
            C::PrintMerged => self.print_merged(),
            C::TextToTable => self.text_to_table(),
            C::TableToText => self.table_to_text(),
            C::SelectCell => self.select_in_table(table::Part::Cell),
            C::SelectRow => self.select_in_table(table::Part::Row),
            C::SelectTable => self.select_in_table(table::Part::Table),
            C::DeleteTable => self.delete_table(),
            C::SplitTable => self.split_table(),
            C::DistributeRows => self.distribute_rows(),
            C::DistributeColumns => self.distribute_columns(),
            C::RepeatHeaderRows => self.toggle_header_rows(),
            C::KeepRowsWhole => self.toggle_keep_rows_whole(),
            C::SortTable { ascending } => self.sort_table(ascending),
            C::ToggleTablePart(part) => self.toggle_table_part(part),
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
            Prompt::CommentReply if self.comment_here().is_none() => {
                return nothing(self, "There is no comment at the cursor");
            }
            Prompt::FieldCode => {
                return match self.field_here() {
                    Some((_, _, code)) => Some(code),
                    None => nothing(self, "There is no field at the cursor"),
                };
            }
            Prompt::CrossReference => {
                let first = self.doc.bookmarks.values().next().map(|b| b.name.clone());
                return match first {
                    Some(name) => Some(name),
                    None => nothing(self, "Add a bookmark first, then refer to it"),
                };
            }
            Prompt::Language => return Some(self.active_resolved_run_props().lang),
            _ => {}
        }
        Some(String::new())
    }

    pub(crate) fn answer_prompt(&mut self, prompt: Prompt, text: &str) {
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
            Prompt::CommentReply => {
                self.reply_to_comment(text);
                true
            }
            Prompt::Formula => {
                self.insert_formula(text);
                true
            }
            Prompt::Field => {
                self.insert_field(text);
                true
            }
            Prompt::FieldCode => {
                self.change_field_code(text);
                true
            }
            Prompt::CrossReference => self.insert_cross_reference(text),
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
