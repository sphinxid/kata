//! Short menus of buttons on the ribbon: a list of names, some with an icon.

use kata_model::{LineSpacing, MarkupDisplayMode, Orientation, SectionBreakType};
use kata_primitives::{Line240, Twip};

use super::{Content, Gallery, Item, Look, list};
use crate::commands::{Prompt, WordCommand as C};
use crate::controller::{AppController, RibbonCommand};
use crate::forms::{FormKind, Target};
use crate::ink_edit::{InkCommand, InkTool};
use crate::overlays::ModalDialogKind;
use crate::page_view::{PageFlow, ViewCommand};
use crate::shape_edit::Drawing;
use crate::side_panes::{CheckKind, SidePane};
use crate::table_draw::TableTool;
use crate::widgets::{BorderPreset, CaseTransform, WidgetAction};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Menu {
    Paste,
    Case,
    LineSpacing,
    Borders,
    Find,
    Select,
    Header,
    Footer,
    PageNumber,
    TextBox,
    Margins,
    Orientation,
    PageText,
    Columns,
    Breaks,
    LineNumbers,
    Hyphenation,
    NextNote,
    DeleteComment,
    Markup,
    Accessibility,
    Zoom,
    Forward,
    Backward,
    Group,
    ResetPicture,
}

fn entry(icon: &'static str, label: &str, action: WidgetAction) -> Item {
    Item {
        label: label.to_string(),
        look: Look::Icon(icon),
        action,
    }
}

/// An entry that shows whether it is the choice there is.
fn choice(now: bool, label: &str, action: WidgetAction) -> Item {
    entry(if now { "check" } else { "" }, label, action)
}

pub(super) fn run(icon: &'static str, label: &str, command: C) -> Item {
    entry(icon, label, WidgetAction::Word(command))
}

fn form(icon: &'static str, label: &str, kind: FormKind) -> Item {
    entry(icon, label, WidgetAction::OpenForm(kind))
}

pub(super) fn content(ctrl: &AppController, menu: Menu) -> Content {
    let props = ctrl.doc.sections.get(ctrl.current_section());
    let props = props.map(|s| &s.props);
    let (title, items) = match menu {
        Menu::Paste => {
            use kata_io::PasteMode as P;
            let paste = |mode| WidgetAction::Ribbon(RibbonCommand::Paste(mode));
            let items = vec![
                entry("paste", "Keep Source Formatting", paste(P::KeepSource)),
                entry("effects", "Merge Formatting", paste(P::MergeFormatting)),
                entry("clear", "Keep Text Only", paste(P::KeepTextOnly)),
                form("options", "Paste Special...", FormKind::PasteSpecial),
            ];
            ("Paste Options", items)
        }
        Menu::Case => {
            use CaseTransform as T;
            let items = [
                ("Sentence case.", T::Sentence),
                ("lowercase", T::Lower),
                ("UPPERCASE", T::Upper),
                ("Capitalize Each Word", T::CapitalizeWords),
                ("tOGGLE cASE", T::Toggle),
            ];
            let items = items.map(|(label, how)| entry("", label, WidgetAction::ChangeCase(how)));
            ("Change Case", items.into())
        }
        Menu::LineSpacing => {
            let head = ctrl.doc.selection.head.paragraph;
            let now = ctrl.doc.resolve_paragraph_props(head);
            let now = now.map(|p| p.line_spacing);
            let steps = [
                ("1.0", 240),
                ("1.15", 276),
                ("1.5", 360),
                ("2.0", 480),
                ("2.5", 600),
                ("3.0", 720),
            ];
            let mut items: Vec<Item> = steps
                .into_iter()
                .map(|(label, lines)| {
                    let to = LineSpacing::Auto(Line240(lines));
                    let action = WidgetAction::Ribbon(RibbonCommand::LineSpacing(to));
                    choice(now == Some(to), label, action)
                })
                .collect();
            let options = FormKind::Paragraph(Target::Selection);
            items.extend([
                form("lineSpacing", "Line Spacing Options...", options),
                run(
                    "spaceBefore",
                    "Add or Remove Space Before",
                    C::ToggleSpaceBefore,
                ),
                entry(
                    "spaceAfter",
                    "Add Space After Paragraph",
                    WidgetAction::SpaceAfterDelta(Twip(120)),
                ),
                entry(
                    "",
                    "Less Space After Paragraph",
                    WidgetAction::SpaceAfterDelta(Twip(-120)),
                ),
            ]);
            ("Line and Paragraph Spacing", items)
        }
        Menu::Borders => {
            use BorderPreset as B;
            let presets = [
                ("Bottom Border", B::Bottom),
                ("Top Border", B::Top),
                ("Left Border", B::Left),
                ("Right Border", B::Right),
                ("No Border", B::None),
                ("Outside Borders", B::Box),
            ];
            let presets = presets.map(|(label, preset)| {
                let icon = if preset == B::Box { "borders" } else { "" };
                entry(icon, label, WidgetAction::SetParagraphBorder(preset))
            });
            let mut items = Vec::from(presets);
            items.extend([
                run("", "Horizontal Line", C::HorizontalLine),
                run("drawTable", "Draw Table", C::TableTool(TableTool::Draw)),
                run("gridlines", "View Gridlines", C::ViewGridlines),
                form(
                    "borders",
                    "Borders and Shading...",
                    FormKind::Borders(Target::Selection),
                ),
            ]);
            ("Borders", items)
        }
        Menu::Find => {
            let find = WidgetAction::OpenFind {
                with_replace: false,
            };
            let go = WidgetAction::OpenModalDialog(ModalDialogKind::GoTo);
            let items = vec![
                entry("find", "Find...", find),
                form("find", "Advanced Find...", FormKind::Find),
                entry("last", "Go To...", go),
            ];
            ("Find", items)
        }
        Menu::Select => {
            let all = WidgetAction::Ribbon(RibbonCommand::SelectAll);
            let items = vec![
                entry("select", "Select All", all),
                run(
                    "lasso",
                    "Select Objects",
                    C::Ink(InkCommand::Use(InkTool::Frame)),
                ),
                run(
                    "",
                    "Select All Text with Similar Formatting",
                    C::SelectAllSimilar,
                ),
                run("selectionPane", "Selection Pane...", C::SelectionPane),
            ];
            ("Select", items)
        }
        Menu::Header | Menu::Footer => {
            let is_header = menu == Menu::Header;
            let insert = WidgetAction::InsertHeaderFooter { is_header };
            if is_header {
                let items = vec![
                    entry("header", "Blank Header", insert),
                    run("header", "Edit Header", C::EditHeader),
                    run("deleteComment", "Remove Header", C::RemoveHeader),
                ];
                ("Header", items)
            } else {
                let items = vec![
                    entry("footer", "Blank Footer", insert),
                    run("footer", "Edit Footer", C::EditFooter),
                    run("deleteComment", "Remove Footer", C::RemoveFooter),
                ];
                ("Footer", items)
            }
        }
        Menu::PageNumber => {
            use kata_model::NumFmt as N;
            let formats = [
                ("Format 1, 2, 3", N::Decimal),
                ("Format i, ii, iii", N::LowerRoman),
                ("Format I, II, III", N::UpperRoman),
                ("Format a, b, c", N::LowerLetter),
                ("Format A, B, C", N::UpperLetter),
            ];
            let mut items = vec![
                entry("pageNumber", "Page Number", WidgetAction::InsertPageNumber),
                run("pageNumber", "Number of Pages", C::PageCount),
            ];
            let formats = formats.map(|(label, f)| run("", label, C::PageNumberFormat(f)));
            items.extend(formats);
            items.extend([
                run("", "Start at...", C::Ask(Prompt::PageNumberStart)),
                run(
                    "",
                    "Continue from the Section Before",
                    C::ContinuePageNumbers,
                ),
            ]);
            ("Page Number", items)
        }
        Menu::TextBox => {
            let draw = |vertical| C::Draw(Drawing::TextBox { vertical });
            let items = vec![
                entry("textBox", "Simple Text Box", WidgetAction::InsertTextBox),
                run("textBox", "Draw Text Box", draw(false)),
                run("textDirection", "Draw Vertical Text Box", draw(true)),
            ];
            ("Text Box", items)
        }
        Menu::Margins => {
            let now = props.map(|p| [p.margin_top, p.margin_bottom, p.margin_left, p.margin_right]);
            let sizes = [
                ("Normal (1 inch)", 1440),
                ("Narrow (0.5 inch)", 720),
                ("Moderate (0.75 inch)", 1080),
                ("Wide (1.5 inch)", 2160),
            ];
            let mut items: Vec<Item> = sizes
                .into_iter()
                .map(|(label, size)| {
                    let size = Twip(size);
                    choice(
                        now == Some([size; 4]),
                        label,
                        WidgetAction::SetMargins(size),
                    )
                })
                .collect();
            items.push(form("margins", "Custom Margins...", FormKind::PageSetup));
            ("Margins", items)
        }
        Menu::Orientation => {
            let wide = props.is_some_and(|p| p.orientation == Orientation::Landscape);
            let action = |on: bool| {
                if on {
                    WidgetAction::Noop
                } else {
                    WidgetAction::ToggleOrientation
                }
            };
            let items = vec![
                choice(!wide, "Portrait", action(!wide)),
                choice(wide, "Landscape", action(wide)),
            ];
            ("Orientation", items)
        }
        Menu::PageText => {
            use kata_model::PageTextDirection as D;
            let now = props.map(|p| p.text_direction);
            let ways = [
                ("Horizontal", D::Horizontal),
                ("Vertical", D::Vertical),
                ("Rotate all text 90°", D::Turned),
                ("Rotate all text 270°", D::Upwards),
                ("Rotate Asian characters 270°", D::AsianTurned),
            ];
            let items = ways.map(|(label, way)| {
                let action = WidgetAction::Word(C::PageText(way));
                choice(now == Some(way), label, action)
            });
            ("Text Direction", items.into())
        }
        Menu::Columns => {
            let now = props.map_or(1, |p| p.columns.max(1));
            let mut items: Vec<Item> = [("One", 1), ("Two", 2), ("Three", 3)]
                .into_iter()
                .map(|(label, n)| {
                    let action = WidgetAction::SetColumns(n);
                    choice(now == u16::from(n), label, action)
                })
                .collect();
            items.extend([
                run("", "Line Between Columns", C::LineBetweenColumns),
                form("columns", "More Columns...", FormKind::Columns),
            ]);
            ("Columns", items)
        }
        Menu::Breaks => {
            use SectionBreakType as S;
            let page = WidgetAction::Ribbon(RibbonCommand::InsertPageBreak);
            let items = vec![
                entry("pageBreak", "Page", page),
                run("columns", "Column", C::ColumnBreak),
                run("breaks", "Section: Next Page", C::SectionBreak(S::NextPage)),
                run(
                    "breaks",
                    "Section: Continuous",
                    C::SectionBreak(S::Continuous),
                ),
                run("breaks", "Section: Even Page", C::SectionBreak(S::EvenPage)),
                run("breaks", "Section: Odd Page", C::SectionBreak(S::OddPage)),
                run(
                    "deleteComment",
                    "Remove Section Break",
                    C::RemoveSectionBreak,
                ),
            ];
            ("Breaks", items)
        }
        Menu::LineNumbers => {
            use kata_model::LineNumberRestart as R;
            let items = [
                ("None", None),
                ("Continuous", Some(R::Continuous)),
                ("Restart Each Page", Some(R::Page)),
                ("Restart Each Section", Some(R::Section)),
            ];
            let items = items.map(|(label, how)| run("", label, C::LineNumbers(how)));
            ("Line Numbers", items.into())
        }
        Menu::Hyphenation => {
            let items = vec![
                run("", "None", C::Hyphenate(false)),
                run("", "Automatic", C::Hyphenate(true)),
                form(
                    "hyphenation",
                    "Hyphenation Options...",
                    FormKind::Hyphenation,
                ),
            ];
            ("Hyphenation", items)
        }
        Menu::NextNote => {
            let items = vec![
                run("nextFootnote", "Next Note", C::NextNote { back: false }),
                run("previous", "Previous Note", C::NextNote { back: true }),
                run("showNotes", "Go Between Note and Text", C::GoToNote),
            ];
            ("Next Footnote", items)
        }
        Menu::DeleteComment => {
            let all = |only_resolved| C::DeleteAllComments { only_resolved };
            let items = vec![
                run("deleteComment", "Delete", C::DeleteComment),
                run("", "Delete All Resolved Comments", all(true)),
                run("", "Delete All Comments in Document", all(false)),
            ];
            ("Delete", items)
        }
        Menu::Markup => {
            use MarkupDisplayMode as M;
            let modes = [
                ("Simple Markup", M::SimpleMarkup),
                ("All Markup", M::AllMarkup),
                ("No Markup", M::NoMarkup),
                ("Original", M::Original),
            ];
            let items = modes.map(|(label, mode)| {
                let action = WidgetAction::Ribbon(RibbonCommand::SetMarkupMode(mode));
                choice(ctrl.doc.markup_mode == mode, label, action)
            });
            ("Display for Review", items.into())
        }
        Menu::Accessibility => {
            let pane = |kind| C::Pane(SidePane::Checks(kind));
            let items = vec![
                run(
                    "accessibility",
                    "Check Accessibility",
                    pane(CheckKind::Accessibility),
                ),
                run("altText", "Alt Text...", C::Ask(Prompt::AltText)),
                run(
                    "options",
                    "Check Compatibility",
                    pane(CheckKind::Compatibility),
                ),
            ];
            ("Check Accessibility", items)
        }
        Menu::Zoom => {
            let mut items: Vec<Item> = [200, 150, 125, 100, 75, 50]
                .into_iter()
                .map(|z| {
                    let now = ctrl.zoom_percent == z;
                    choice(now, &format!("{z}%"), WidgetAction::SetZoom(z))
                })
                .collect();
            items.extend([
                entry("pageWidth", "Page Width", WidgetAction::ZoomFitWidth),
                run("onePage", "Whole Page", C::OnePage),
                run(
                    "multiplePages",
                    "Many Pages",
                    C::Look(ViewCommand::Flow(PageFlow::Many)),
                ),
            ]);
            ("Zoom", items)
        }
        Menu::Forward | Menu::Backward => {
            use crate::shape_edit::Order as O;
            if menu == Menu::Forward {
                let items = vec![
                    run("bringForward", "Bring Forward", C::Arrange(O::Forward)),
                    run("bringForward", "Bring to Front", C::Arrange(O::ToFront)),
                    run(
                        "wrapText",
                        "Bring in Front of Text",
                        C::Arrange(O::InFrontOfText),
                    ),
                ];
                ("Bring Forward", items)
            } else {
                let items = vec![
                    run("sendBackward", "Send Backward", C::Arrange(O::Backward)),
                    run("sendBackward", "Send to Back", C::Arrange(O::ToBack)),
                    run("wrapText", "Send Behind Text", C::Arrange(O::BehindText)),
                ];
                ("Send Backward", items)
            }
        }
        Menu::ResetPicture => {
            let items = vec![
                run("resetGraphic", "Reset Picture", C::ResetPictureLook),
                entry("size", "Reset Size", WidgetAction::ObjectReset),
            ];
            ("Reset Picture", items)
        }
        Menu::Group => {
            let items = vec![
                run("group", "Group", C::GroupObjects),
                run("", "Ungroup", C::UngroupObjects),
            ];
            ("Group", items)
        }
    };
    let wide = |i: &Item| i.label.len() as f32 * 6.4 + 70.0;
    Content {
        title,
        width: items.iter().map(wide).fold(180.0, f32::max),
        sections: vec![list("", items)],
    }
}

/// What stands below the squares for a new table.
pub(crate) fn table_entries() -> [(&'static str, &'static str, WidgetAction); 5] {
    [
        (
            "table",
            "Insert Table...",
            WidgetAction::OpenForm(FormKind::InsertTable),
        ),
        (
            "drawTable",
            "Draw Table",
            WidgetAction::Word(C::TableTool(TableTool::Draw)),
        ),
        (
            "toText",
            "Convert Text to Table",
            WidgetAction::Word(C::TextToTable),
        ),
        (
            "chartData",
            "Excel Spreadsheet...",
            WidgetAction::OpenForm(FormKind::InsertSheet),
        ),
        (
            "tableStyles",
            "Quick Tables...",
            WidgetAction::Word(C::Gallery(Gallery::QuickTables)),
        ),
    ]
}
