//! The tabs that are always there.

use kata_layout::FontId;
use kata_model::{Alignment, MarkupDisplayMode, UnderlineStyle, VerticalAlign};
use kata_primitives::{Color, Twip};

use super::{Amount, Cell, Choice, Draw, Group, Part, button, group, menu};
use crate::colors::ColorFor;
use crate::commands::{Prompt, WordCommand as C};
use crate::controller::{AppController, FormatPainterState, RibbonCommand, UiTheme, ViewMode};
use crate::forms::{FormKind, Target};
use crate::gallery::Gallery;
use crate::gallery::menus::Menu;
use crate::mailing::{MailCommand as Mail, Step};
use crate::object_change::Change;
use crate::overlays::ModalDialogKind;
use crate::page_view::{PageFlow, ViewCommand};
use crate::paint::Paint;
use crate::side_panes::SidePane;
use crate::themes::THEMES;
use crate::widgets::{ActivePopover, BorderPreset, InlineModalKind, UiRect, WidgetAction};
use crate::workspace::WindowCommand;

pub(super) fn word(command: C) -> WidgetAction {
    WidgetAction::Word(command)
}

pub(super) fn form(kind: FormKind) -> WidgetAction {
    WidgetAction::OpenForm(kind)
}

fn ribbon(command: RibbonCommand) -> WidgetAction {
    WidgetAction::Ribbon(command)
}

fn change(change: Change) -> WidgetAction {
    WidgetAction::Change(Box::new(change))
}

/// The colour a button applies again.
fn again(what: ColorFor, color: Option<&kata_model::ColorValue>) -> WidgetAction {
    let tone = color.map(|c| kata_model::shape::Tone::solid(c.clone()));
    change(Change::Color(what, tone))
}

pub(super) fn home(ctrl: &AppController, slanted: FontId) -> Vec<Group<'_>> {
    use Cell::{Icon, Space};
    let rpr = ctrl.active_resolved_run_props();
    let state = ctrl.ribbon_state();
    let theme = &ctrl.doc.theme;
    let kept = &ctrl.settings.colors;
    let shown = |color: &Option<kata_model::ColorValue>, usual| {
        color.as_ref().map_or(usual, |c| c.resolve(theme, usual))
    };

    let painter = button(
        "painter",
        "Format Painter",
        WidgetAction::FormatPainterClick,
        "Copies the look of the selected text: click here, then select the text that should look the same. Click twice for several places, Esc ends it.",
    )
    .on(!matches!(ctrl.format_painter, FormatPainterState::Inactive));
    let paste = ribbon(RibbonCommand::Paste(kata_io::PasteMode::KeepSource));
    let clipboard = group(
        "Clipboard",
        vec![
            Part::Large(
                button("paste", "Paste", paste, "(Ctrl+V)").more(Gallery::Menu(Menu::Paste)),
            ),
            Part::Small(button("cut", "Cut", ribbon(RibbonCommand::Cut), "(Ctrl+X)")),
            Part::Small(button(
                "copy",
                "Copy",
                ribbon(RibbonCommand::Copy),
                "(Ctrl+C)",
            )),
            Part::Small(painter),
        ],
    )
    .launcher(
        word(C::Pane(SidePane::Clipboard)),
        "Clipboard Pane: what you copied before",
    );

    let family = Cell::Choice(Choice {
        text: if ctrl.active_popover == Some(ActivePopover::FontFamily)
            && !ctrl.font_typed.is_empty()
        {
            ctrl.font_typed.clone()
        } else {
            rpr.font_family.clone()
        },
        wide: 128.0,
        action: WidgetAction::TogglePopover(ActivePopover::FontFamily),
        tip: "Font",
    });
    let size = f32::from(rpr.size.0) / 2.0;
    let size = Cell::Choice(Choice {
        text: size.to_string(),
        wide: 50.0,
        action: WidgetAction::TogglePopover(ActivePopover::FontSize),
        tip: "Font Size",
    });
    let clear = ribbon(RibbonCommand::ClearDirectCharFormat);
    let highlight = match kept.highlight {
        Some(color) => button(
            "highlight",
            "Text Highlight Color",
            change(Change::Highlight(Some(color))),
            "",
        )
        .color(color),
        None => button(
            "highlightNoColor",
            "Text Highlight Color",
            change(Change::Highlight(None)),
            "",
        ),
    };
    let shade = shown(&kept.shading, Color::WHITE);
    let font = [
        vec![
            family,
            size,
            Icon(button(
                "grow",
                "Increase Font Size",
                WidgetAction::GrowFont,
                "(Ctrl+])",
            )),
            Icon(button(
                "shrink",
                "Decrease Font Size",
                WidgetAction::ShrinkFont,
                "(Ctrl+[)",
            )),
            Icon(menu(
                "case",
                "Change Case",
                Gallery::Menu(Menu::Case),
                "capital or small letters (Shift+F3)",
            )),
            Icon(button(
                "clear",
                "Clear All Formatting",
                clear,
                "(Ctrl+Space)",
            )),
        ],
        vec![
            Icon(
                button(
                    "bold",
                    "Bold",
                    ribbon(RibbonCommand::ToggleBold),
                    "(Ctrl+B)",
                )
                .on(rpr.bold),
            ),
            Icon(
                button(
                    "italic",
                    "Italic",
                    ribbon(RibbonCommand::ToggleItalic),
                    "(Ctrl+I)",
                )
                .on(rpr.italic),
            ),
            Icon(
                button(
                    "underline",
                    "Underline",
                    ribbon(RibbonCommand::ToggleUnderline),
                    "(Ctrl+U)",
                )
                .on(rpr.underline != UnderlineStyle::None)
                .more(Gallery::Underlines),
            ),
            Icon(
                button(
                    "strike",
                    "Strikethrough",
                    WidgetAction::ToggleStrikethrough,
                    "",
                )
                .on(rpr.strike),
            ),
            Icon(
                button(
                    "subscript",
                    "Subscript",
                    WidgetAction::ToggleSubscript,
                    "(Ctrl+=)",
                )
                .on(rpr.vertical_align == VerticalAlign::Subscript),
            ),
            Icon(
                button(
                    "superscript",
                    "Superscript",
                    WidgetAction::ToggleSuperscript,
                    "(Ctrl+Shift++)",
                )
                .on(rpr.vertical_align == VerticalAlign::Superscript),
            ),
            Icon(menu(
                "effects",
                "Text Effects and Typography",
                Gallery::TextEffects,
                "outline, shadow, glow and more",
            )),
            Icon(highlight.more(Gallery::HighlightColor)),
            Icon(
                button(
                    "fontcolor",
                    "Font Color",
                    again(ColorFor::Text, kept.text.as_ref()),
                    "",
                )
                .color(shown(&kept.text, Color::BLACK))
                .more(Gallery::FontColor),
            ),
        ],
    ];

    let here = ctrl.doc.paragraph(ctrl.doc.selection.head.paragraph);
    let list = here.and_then(|p| p.props.list_ref).map(|l| l.num_id);
    let right_to_left = here.is_some_and(|p| p.props.bidi == Some(true));
    let align = |icon, label, to: Alignment, tip| {
        let on = state.alignment == to;
        Icon(button(icon, label, ribbon(RibbonCommand::Align(to)), tip).on(on))
    };
    let paragraph = [
        vec![
            Icon(
                button("bullets", "Bullets", WidgetAction::ToggleList(1), "")
                    .on(list == Some(1))
                    .more(Gallery::Bullets),
            ),
            Icon(
                button("numbering", "Numbering", WidgetAction::ToggleList(2), "")
                    .on(list == Some(2))
                    .more(Gallery::Numbers),
            ),
            Icon(
                button(
                    "multilevel",
                    "Multilevel List",
                    WidgetAction::ToggleList(3),
                    "",
                )
                .on(list == Some(3))
                .more(Gallery::Multilevel),
            ),
            Icon(button(
                "outdent",
                "Decrease Indent",
                WidgetAction::IndentDelta(Twip(-720)),
                "",
            )),
            Icon(button(
                "indent",
                "Increase Indent",
                WidgetAction::IndentDelta(Twip(720)),
                "",
            )),
            Icon(button(
                "sort",
                "Sort",
                form(FormKind::Sort),
                "alphabetically or by number",
            )),
            Icon(
                button(
                    "pilcrow",
                    "Show/Hide Formatting Marks",
                    ribbon(RibbonCommand::ToggleFormattingMarks),
                    "(Ctrl+Shift+8)",
                )
                .on(ctrl.show_formatting_marks),
            ),
        ],
        vec![
            align("alignLeft", "Align Left", Alignment::Left, "(Ctrl+L)"),
            align("alignCenter", "Center", Alignment::Center, "(Ctrl+E)"),
            align("alignRight", "Align Right", Alignment::Right, "(Ctrl+R)"),
            align("justify", "Justify", Alignment::Justify, "(Ctrl+J)"),
            Icon(
                button(
                    "textLtr",
                    "Left-to-Right Text Direction",
                    word(C::Direction {
                        right_to_left: false,
                    }),
                    "",
                )
                .on(!right_to_left),
            ),
            Icon(
                button(
                    "textRtl",
                    "Right-to-Left Text Direction",
                    word(C::Direction {
                        right_to_left: true,
                    }),
                    "",
                )
                .on(right_to_left),
            ),
            Icon(menu(
                "lineSpacing",
                "Line and Paragraph Spacing",
                Gallery::Menu(Menu::LineSpacing),
                "",
            )),
            Icon(
                button(
                    "shading",
                    "Text Background Color (Shading)",
                    again(ColorFor::Shading, kept.shading.as_ref()),
                    "behind the selected words, or the whole paragraph",
                )
                .color(shade)
                .more(Gallery::Shading),
            ),
            Icon(
                button(
                    "borders",
                    "Borders",
                    WidgetAction::SetParagraphBorder(BorderPreset::Bottom),
                    "a line below the paragraph; the arrow has more",
                )
                .more(Gallery::Menu(Menu::Borders)),
            ),
            Space,
        ],
    ];

    let find = WidgetAction::OpenFind {
        with_replace: false,
    };
    let replace = WidgetAction::OpenFind { with_replace: true };
    vec![
        clipboard,
        group("Font", vec![Part::Rows(font)]).launcher(
            form(FormKind::Font(Target::Selection)),
            "Font dialog: all settings of letters",
        ),
        group("Paragraph", vec![Part::Rows(paragraph)]).launcher(
            form(FormKind::Paragraph(Target::Selection)),
            "Paragraph dialog: all settings of paragraphs",
        ),
        group(
            "Styles",
            vec![
                Part::Free([2.0 * CARD, 7.0 * CARD, CARD], style_cards(ctrl, slanted)),
                Part::Small(menu("styles", "All Styles", Gallery::Styles, "")),
                Part::Small(button("plus", "New Style...", form(FormKind::NewStyle), "")),
                Part::Small(
                    button(
                        "stylesPane",
                        "Styles Pane",
                        word(C::Pane(SidePane::Styles)),
                        "(Ctrl+Alt+Shift+S)",
                    )
                    .on(ctrl.side_pane == Some(SidePane::Styles)),
                ),
            ],
        )
        .launcher(form(FormKind::ManageStyles), "Manage Styles"),
        group(
            "Editing",
            vec![
                Part::Small(
                    button("find", "Find", find, "(Ctrl+F)")
                        .on(ctrl.find_open && !ctrl.find_replace_mode)
                        .more(Gallery::Menu(Menu::Find)),
                ),
                Part::Small(
                    button("replace", "Replace", replace, "(Ctrl+H)")
                        .on(ctrl.find_open && ctrl.find_replace_mode),
                ),
                Part::Small(menu("select", "Select", Gallery::Menu(Menu::Select), "")),
            ],
        ),
        group(
            "Editor",
            vec![Part::Large(button(
                "editor",
                "Editor",
                form(FormKind::Proofing),
                "spelling and grammar (F7)",
            ))],
        ),
    ]
}

const CARD: f32 = 76.0;

/// Styles with a sample of each, as many as there is room for.
fn style_cards(ctrl: &AppController, slanted: FontId) -> Draw<'_> {
    let now = ctrl.ribbon_state().active_style;
    Box::new(move |p: &mut Paint<'_>, place: UiRect| {
        let (text, accent, muted) = (p.pal.text, p.pal.accent, p.pal.text_muted);
        let (regular, bold) = (p.regular, p.bold);
        let cards = [
            ("Normal", "Normal", regular, 12.0, text),
            ("Heading1", "Heading 1", bold, 14.0, accent),
            ("Heading2", "Heading 2", bold, 12.5, accent),
            ("Title", "Title", bold, 15.0, text),
            ("Heading3", "Heading 3", bold, 11.5, accent),
            ("Subtitle", "Subtitle", regular, 13.0, muted),
            ("Quote", "Quote", slanted, 12.0, muted),
        ];
        let room = (place.w / CARD) as usize;
        for (n, (id, label, font, size, color)) in cards.into_iter().take(room).enumerate() {
            let r = UiRect::new(place.x + CARD * n as f32, place.y + 1.0, CARD - 4.0, 64.0);
            let on = now == id;
            let back = if on {
                p.pal.active_bg
            } else if p.over(r) {
                p.pal.hover_bg
            } else {
                p.pal.panel_bg
            };
            p.fill(r, 4.0, back);
            let (width, edge) = if on {
                (1.5, accent)
            } else {
                (1.0, p.pal.divider)
            };
            p.outline(r, 4.0, width, edge);
            let sample = "AaBbCc";
            let wide = crate::paint::width(p.fonts, font, size, sample);
            p.cmds.push(kata_render::UiDrawCmd::Text {
                font_id: font,
                font_size_px: size,
                x: r.x + (r.w - wide) * 0.5,
                baseline_y: r.y + 32.0,
                color,
                text: sample.to_string(),
            });
            let wide = p.width(label, 9.5, on);
            let at = (r.x + (r.w - wide) * 0.5, r.y + 53.0);
            p.write(at, 9.5, on, if on { accent } else { muted }, label);
            p.hit(r, ribbon(RibbonCommand::ApplyStyle(id.to_string())), label);
        }
    })
}

pub(super) fn insert<'a>() -> Vec<Group<'a>> {
    let modal = WidgetAction::OpenInlineModal;
    let table = WidgetAction::TogglePopover(ActivePopover::TableGrid);
    let page_break = ribbon(RibbonCommand::InsertPageBreak);
    vec![
        group(
            "Pages",
            vec![
                Part::Small(menu("coverPage", "Cover Page", Gallery::CoverPages, "")),
                Part::Small(button(
                    "blankPage",
                    "Blank Page",
                    word(C::BlankPage),
                    "a new page at the cursor",
                )),
                Part::Small(button(
                    "pageBreak",
                    "Page Break",
                    page_break,
                    "(Ctrl+Enter)",
                )),
            ],
        ),
        group(
            "Tables",
            vec![Part::Large(button(
                "table",
                "Table",
                table,
                "point at the number of columns and rows",
            ))],
        ),
        group(
            "Illustrations",
            vec![
                Part::Large(button(
                    "picture",
                    "Pictures",
                    WidgetAction::InsertPictureDialog,
                    "a picture from this computer",
                )),
                Part::Large(menu(
                    "shapes",
                    "Shapes",
                    Gallery::Shapes,
                    "lines, rectangles, arrows and others",
                )),
                Part::Small(menu("icons", "Icons", Gallery::Icons, "")),
                Part::Small(button(
                    "smartArt",
                    "SmartArt",
                    form(FormKind::InsertDiagram),
                    "lists, processes, cycles and organization charts",
                )),
                Part::Small(button(
                    "chart",
                    "Chart",
                    form(FormKind::InsertChart),
                    "numbers as columns, lines, slices and more",
                )),
                Part::Small(menu(
                    "screenshot",
                    "Screenshot",
                    Gallery::Screenshot,
                    "a picture of the screen",
                )),
                Part::Small(button(
                    "canvas",
                    "Drawing Canvas",
                    word(C::Draw(crate::shape_edit::Drawing::Canvas)),
                    "an area that keeps drawings together",
                )),
            ],
        ),
        group(
            "Links",
            vec![
                Part::Small(button(
                    "link",
                    "Link",
                    modal(InlineModalKind::Hyperlink),
                    "(Ctrl+K)",
                )),
                Part::Small(button(
                    "bookmark",
                    "Bookmark",
                    WidgetAction::OpenModalDialog(ModalDialogKind::Bookmark),
                    "a name for this place",
                )),
                Part::Small(button(
                    "crossRef",
                    "Cross-reference",
                    form(FormKind::CrossReference),
                    "refer to a heading, a caption, a note or a bookmark",
                )),
            ],
        ),
        group(
            "Comments",
            vec![Part::Large(button(
                "comment",
                "Comment",
                modal(InlineModalKind::NewComment),
                "",
            ))],
        ),
        group(
            "Header & Footer",
            vec![
                Part::Small(menu("header", "Header", Gallery::Menu(Menu::Header), "")),
                Part::Small(menu("footer", "Footer", Gallery::Menu(Menu::Footer), "")),
                Part::Small(menu(
                    "pageNumber",
                    "Page Number",
                    Gallery::Menu(Menu::PageNumber),
                    "",
                )),
            ],
        ),
        group(
            "Text",
            vec![
                Part::Large(menu(
                    "textBox",
                    "Text Box",
                    Gallery::Menu(Menu::TextBox),
                    "",
                )),
                Part::Small(menu(
                    "quickParts",
                    "Quick Parts",
                    Gallery::QuickParts,
                    "text you keep, a property of the document or a field",
                )),
                Part::Small(menu("wordArt", "WordArt", Gallery::WordArt, "")),
                Part::Small(button(
                    "dropCap",
                    "Drop Cap",
                    form(FormKind::DropCap),
                    "a large letter at the start of the paragraph",
                )),
                Part::Small(button(
                    "signature",
                    "Signature Line",
                    form(FormKind::Signature),
                    "who is to sign",
                )),
                Part::Small(button(
                    "dateTime",
                    "Date & Time",
                    form(FormKind::DateTime),
                    "(Alt+Shift+D for the date alone)",
                )),
                Part::Small(menu(
                    "object",
                    "Object",
                    Gallery::Objects,
                    "a file, a spreadsheet or text from a file",
                )),
            ],
        ),
        group(
            "Symbols",
            vec![
                Part::Large(
                    button("equation", "Equation", word(C::NewEquation), "(Alt+=)")
                        .more(Gallery::Equations),
                ),
                Part::Large(button(
                    "symbol",
                    "Symbol",
                    WidgetAction::OpenModalDialog(ModalDialogKind::Symbol),
                    "",
                )),
            ],
        ),
    ]
}

pub(super) fn design(ctrl: &AppController) -> Vec<Group<'_>> {
    let props = ctrl.doc.sections.first().map(|s| &s.props);
    let mark = props.is_some_and(|p| p.watermark.is_some());
    let edge = props.is_some_and(|p| p.page_borders.top.is_some());
    let color = ctrl.doc.settings.page_color;
    vec![
        group(
            "Document Formatting",
            vec![
                Part::Large(menu("themes", "Themes", Gallery::Themes, "")),
                Part::Free([0.0, 4.0 * THEME_CARD, THEME_CARD], theme_cards()),
                Part::Large(menu(
                    "styles",
                    "Style Sets",
                    Gallery::StyleSets,
                    "looks for headings and text",
                )),
                Part::Large(menu(
                    "colors",
                    "Colors",
                    Gallery::ThemeColors,
                    "of the theme",
                )),
                Part::Large(menu("fonts", "Fonts", Gallery::ThemeFonts, "of the theme")),
                Part::Small(menu(
                    "paraSpacing",
                    "Paragraph Spacing",
                    Gallery::Spacing,
                    "room between paragraphs",
                )),
                Part::Small(button(
                    "setDefault",
                    "Set as Default",
                    word(C::KeepDesign),
                    "use this look for new documents",
                )),
            ],
        ),
        group(
            "Page Background",
            vec![
                Part::Large(
                    button(
                        "watermark",
                        "Watermark",
                        form(FormKind::Watermark),
                        "pale text or a picture behind the pages",
                    )
                    .on(mark),
                ),
                Part::Large(
                    menu(
                        "pageColor",
                        "Page Color",
                        Gallery::PageColor,
                        "the colour of the paper",
                    )
                    .on(color.is_some()),
                ),
                Part::Large(
                    button(
                        "pageBorders",
                        "Page Borders",
                        form(FormKind::PageBorders),
                        "",
                    )
                    .on(edge),
                ),
            ],
        ),
    ]
}

const THEME_CARD: f32 = 102.0;

fn theme_cards<'a>() -> Draw<'a> {
    Box::new(|p: &mut Paint<'_>, place: UiRect| {
        let room = (place.w / THEME_CARD) as usize;
        for (n, ready) in THEMES.iter().take(room).enumerate() {
            let x = place.x + THEME_CARD * n as f32;
            let card = UiRect::new(x, place.y + 1.0, THEME_CARD - 6.0, 64.0);
            let back = if p.over(card) {
                p.pal.hover_bg
            } else {
                p.pal.panel_bg
            };
            p.fill(card, 4.0, back);
            p.outline(card, 4.0, 1.0, p.pal.divider);
            let [_, _, colors @ .., _, _] = crate::design::colors_in(ready.colors);
            let wide = (card.w - 16.0) / 6.0;
            for (k, color) in colors.into_iter().enumerate() {
                let bar = UiRect::new(card.x + 8.0 + wide * k as f32, card.y + 8.0, wide, 12.0);
                p.fill(bar, 0.0, color);
            }
            let (text, muted) = (p.pal.text, p.pal.text_muted);
            p.write((card.x + 8.0, card.y + 38.0), 11.0, true, text, ready.name);
            p.write((card.x + 8.0, card.y + 52.0), 9.5, false, muted, "Aa Bb Cc");
            p.hit(card, WidgetAction::ApplyDesignTheme(ready.name), ready.name);
        }
    })
}

pub(super) fn layout(ctrl: &AppController) -> Vec<Group<'_>> {
    let head = ctrl.doc.selection.head.paragraph;
    let now = ctrl.doc.resolve_paragraph_props(head);
    let inches = |v: Option<Twip>| crate::object_geometry::format_inches(v.unwrap_or(Twip::ZERO));
    let points = |v: Option<Twip>| format!("{} pt", v.map_or(0.0, |v| v.0 as f32 / 20.0));
    let open = || form(FormKind::Paragraph(Target::Selection));
    let (left, right) = (
        now.as_ref().map(|p| p.indent_left),
        now.as_ref().map(|p| p.indent_right),
    );
    let (before, after) = (
        now.as_ref().map(|p| p.space_before),
        now.as_ref().map(|p| p.space_after),
    );
    let step = |label, value, change: fn(Twip) -> WidgetAction, by| {
        Part::Amount(Amount {
            label,
            value,
            up: change(Twip(by)),
            down: change(Twip(-by)),
            open: open(),
        })
    };
    let mut groups = vec![
        group(
            "Page Setup",
            vec![
                Part::Large(menu(
                    "textDirection",
                    "Text Direction",
                    Gallery::Menu(Menu::PageText),
                    "of the pages: across, down or up",
                )),
                Part::Large(menu("margins", "Margins", Gallery::Menu(Menu::Margins), "")),
                Part::Large(menu(
                    "orientation",
                    "Orientation",
                    Gallery::Menu(Menu::Orientation),
                    "upright or wide pages",
                )),
                Part::Large(menu("size", "Size", Gallery::Papers, "of the paper")),
                Part::Large(menu("columns", "Columns", Gallery::Menu(Menu::Columns), "")),
                Part::Small(menu(
                    "breaks",
                    "Breaks",
                    Gallery::Menu(Menu::Breaks),
                    "page, column and section breaks",
                )),
                Part::Small(menu(
                    "lineNumbers",
                    "Line Numbers",
                    Gallery::Menu(Menu::LineNumbers),
                    "",
                )),
                Part::Small(menu(
                    "hyphenation",
                    "Hyphenation",
                    Gallery::Menu(Menu::Hyphenation),
                    "",
                )),
            ],
        )
        .launcher(
            form(FormKind::PageSetup),
            "Page Setup dialog: margins, paper and layout",
        ),
        group(
            "Paragraph",
            vec![
                step("Indent left:", inches(left), WidgetAction::IndentDelta, 144),
                step(
                    "Indent right:",
                    inches(right),
                    WidgetAction::RightIndentDelta,
                    144,
                ),
                Part::Column,
                step(
                    "Space before:",
                    points(before),
                    WidgetAction::SpaceBeforeDelta,
                    120,
                ),
                step(
                    "Space after:",
                    points(after),
                    WidgetAction::SpaceAfterDelta,
                    120,
                ),
            ],
        )
        .launcher(open(), "Paragraph dialog: all settings of paragraphs"),
    ];
    groups.push(super::objects::arrange(true));
    groups
}

pub(super) fn references<'a>() -> Vec<Group<'a>> {
    let update = || WidgetAction::UpdateAllFields;
    vec![
        group(
            "Table of Contents",
            vec![
                Part::Large(menu(
                    "toc",
                    "Table of Contents",
                    Gallery::TablesOfContents,
                    "insert, change or remove it",
                )),
                Part::Small(menu(
                    "addText",
                    "Add Text",
                    Gallery::ContentsLevel,
                    "the level of this paragraph in the table of contents",
                )),
                Part::Small(button(
                    "updateTable",
                    "Update Table",
                    update(),
                    "bring all tables, references and fields up to date (F9)",
                )),
            ],
        ),
        group(
            "Footnotes",
            vec![
                Part::Large(button(
                    "footnote",
                    "Insert Footnote",
                    WidgetAction::InsertFootnote,
                    "(Ctrl+Alt+F)",
                )),
                Part::Small(button(
                    "endnote",
                    "Insert Endnote",
                    word(C::Endnote),
                    "(Ctrl+Alt+D)",
                )),
                Part::Small(
                    button(
                        "nextFootnote",
                        "Next Footnote",
                        word(C::NextNote { back: false }),
                        "",
                    )
                    .more(Gallery::Menu(Menu::NextNote)),
                ),
                Part::Small(button(
                    "showNotes",
                    "Show Notes",
                    word(C::GoToNote),
                    "go between a note and its place in the text",
                )),
            ],
        )
        .launcher(
            form(FormKind::Notes),
            "Footnote and Endnote dialog: position, format and numbering",
        ),
        group(
            "Citations & Bibliography",
            vec![
                Part::Large(menu(
                    "citation",
                    "Insert Citation",
                    Gallery::Citations,
                    "cite a source in the text",
                )),
                Part::Small(button(
                    "sources",
                    "Manage Sources",
                    form(FormKind::ManageSources),
                    "all sources of this document and of the others",
                )),
                Part::Small(menu(
                    "styles",
                    "Style",
                    Gallery::CitationStyles,
                    "of citations and of the bibliography",
                )),
                Part::Small(menu(
                    "bibliography",
                    "Bibliography",
                    Gallery::Bibliographies,
                    "",
                )),
            ],
        ),
        group(
            "Captions",
            vec![
                Part::Large(button(
                    "caption",
                    "Insert Caption",
                    WidgetAction::InsertCaption,
                    "a name below a picture, a table or an equation",
                )),
                Part::Small(button(
                    "tableOfFigures",
                    "Insert Table of Figures",
                    form(FormKind::Figures),
                    "the captions with their pages",
                )),
                Part::Small(button(
                    "updateTable",
                    "Update Table",
                    word(C::UpdateFields),
                    "",
                )),
                Part::Small(button(
                    "crossRef",
                    "Cross-reference",
                    form(FormKind::CrossReference),
                    "refer to a heading, a caption, a note or a bookmark",
                )),
            ],
        ),
        group(
            "Index",
            vec![
                Part::Large(button(
                    "markEntry",
                    "Mark Entry",
                    form(FormKind::MarkIndex),
                    "put the selected words into the index (Alt+Shift+X)",
                )),
                Part::Small(button("index", "Insert Index", form(FormKind::Index), "")),
                Part::Small(button("updateTable", "Update Index", update(), "(F9)")),
            ],
        ),
        group(
            "Table of Authorities",
            vec![
                Part::Large(button(
                    "markCitation",
                    "Mark Citation",
                    form(FormKind::MarkAuthority),
                    "put the selected case or statute into the table (Alt+Shift+I)",
                )),
                Part::Small(button(
                    "tableOfAuthorities",
                    "Insert Table of Authorities",
                    form(FormKind::Authorities),
                    "",
                )),
                Part::Small(button("updateTable", "Update Table", update(), "(F9)")),
            ],
        ),
    ]
}

pub(super) fn mailings(ctrl: &AppController) -> Vec<Group<'_>> {
    let mail = |command| word(C::Mail(command));
    let go = |step| mail(Mail::Go(step));
    let count = ctrl.recipients().len();
    let number = if count == 0 {
        "-".to_string()
    } else {
        format!("{} of {count}", ctrl.mail.at.min(count - 1) + 1)
    };
    let record = Cell::Choice(Choice {
        text: number,
        wide: 74.0,
        action: form(FormKind::GoToRecipient),
        tip: "Go to Record",
    });
    let icon = |icon, label, action, tip| Cell::Icon(button(icon, label, action, tip));
    let records = [
        vec![
            icon("first", "First Record", go(Step::First), ""),
            icon("previous", "Previous Record", go(Step::Back), ""),
            record,
            icon("next", "Next Record", go(Step::Next), ""),
            icon("last", "Last Record", go(Step::Last), ""),
        ],
        Vec::new(),
    ];
    vec![
        group(
            "Create",
            vec![
                Part::Large(button(
                    "envelope",
                    "Envelopes",
                    form(FormKind::Envelope),
                    "",
                )),
                Part::Large(button("labels", "Labels", form(FormKind::Labels), "")),
            ],
        ),
        group(
            "Start Mail Merge",
            vec![
                Part::Large(menu(
                    "mailMerge",
                    "Start Mail Merge",
                    Gallery::StartMerge,
                    "what to make for each recipient",
                )),
                Part::Large(menu(
                    "recipients",
                    "Select Recipients",
                    Gallery::Recipients,
                    "the list of people to write to",
                )),
                Part::Large(button(
                    "editRecipients",
                    "Edit Recipient List",
                    mail(Mail::EditRecipients),
                    "who gets a letter; sort and filter the list",
                )),
            ],
        ),
        group(
            "Write & Insert Fields",
            vec![
                Part::Large(
                    button(
                        "highlightFields",
                        "Highlight Merge Fields",
                        mail(Mail::Highlight),
                        "",
                    )
                    .on(ctrl.doc.highlight_merge),
                ),
                Part::Large(button(
                    "addressBlock",
                    "Address Block",
                    form(FormKind::AddressBlock),
                    "the whole address of the recipient",
                )),
                Part::Large(button(
                    "greetingLine",
                    "Greeting Line",
                    form(FormKind::Greeting),
                    "such as Dear Mr. Randall,",
                )),
                Part::Large(menu(
                    "mergeField",
                    "Insert Merge Field",
                    Gallery::MergeFields,
                    "a column of the list",
                )),
                Part::Small(menu(
                    "rules",
                    "Rules",
                    Gallery::MergeRules,
                    "decide by the data of the recipient",
                )),
                Part::Small(button(
                    "matchFields",
                    "Match Fields",
                    form(FormKind::MatchFields),
                    "which column holds which part of the address",
                )),
                Part::Small(button(
                    "update",
                    "Update Labels",
                    mail(Mail::UpdateLabels),
                    "make all labels like the first one",
                )),
            ],
        ),
        group(
            "Preview Results",
            vec![
                Part::Large(
                    button(
                        "preview",
                        "Preview Results",
                        mail(Mail::Preview),
                        "the document with the data of a recipient",
                    )
                    .on(ctrl.mail.preview),
                ),
                Part::Rows(records),
                Part::Small(button(
                    "find",
                    "Find Recipient",
                    form(FormKind::FindRecipient),
                    "",
                )),
                Part::Small(button(
                    "checkErrors",
                    "Check for Errors",
                    form(FormKind::CheckMerge),
                    "look for what would go wrong",
                )),
            ],
        ),
        group(
            "Finish",
            vec![Part::Large(menu(
                "finish",
                "Finish & Merge",
                Gallery::FinishMerge,
                "make the letters or print them",
            ))],
        ),
    ]
}

pub(super) fn review(ctrl: &AppController) -> Vec<Group<'_>> {
    let mode = match ctrl.doc.markup_mode {
        MarkupDisplayMode::AllMarkup => "All Markup",
        MarkupDisplayMode::SimpleMarkup => "Simple Markup",
        MarkupDisplayMode::NoMarkup => "No Markup",
        MarkupDisplayMode::Original => "Original",
    };
    let shown = Choice {
        text: mode.to_string(),
        wide: 124.0,
        action: WidgetAction::TogglePopover(ActivePopover::Gallery(Gallery::Menu(Menu::Markup))),
        tip: "Display for Review: how the changes are shown",
    };
    let pane = |pane| word(C::Pane(pane));
    let count = WidgetAction::OpenModalDialog(ModalDialogKind::WordCount);
    let ink = if ctrl.doc.hide_ink {
        "Show Ink"
    } else {
        "Hide Ink"
    };
    vec![
        group(
            "Proofing",
            vec![
                Part::Large(button(
                    "spelling",
                    "Spelling & Grammar",
                    form(FormKind::Proofing),
                    "(F7)",
                )),
                Part::Small(button(
                    "thesaurus",
                    "Thesaurus",
                    form(FormKind::Thesaurus),
                    "words with a similar meaning (Shift+F7)",
                )),
                Part::Small(button("wordCount", "Word Count", count, "(Ctrl+Shift+G)")),
                Part::Check(
                    "Underline Errors",
                    ctrl.spellcheck_enabled,
                    WidgetAction::ToggleSpellcheck,
                ),
            ],
        ),
        group(
            "Speech",
            vec![Part::Large(
                button(
                    "readAloud",
                    "Read Aloud",
                    word(C::Aloud(crate::read_aloud::AloudCommand::Toggle)),
                    "from the cursor on (Ctrl+Alt+Space)",
                )
                .on(ctrl.aloud.is_some()),
            )],
        ),
        group(
            "Accessibility",
            vec![Part::Large(
                button(
                    "accessibility",
                    "Check Accessibility",
                    pane(SidePane::Checks(
                        crate::side_panes::CheckKind::Accessibility,
                    )),
                    "what makes the document hard to use for some people",
                )
                .more(Gallery::Menu(Menu::Accessibility)),
            )],
        ),
        group(
            "Language",
            vec![Part::Large(button(
                "language",
                "Language",
                word(C::Ask(Prompt::Language)),
                "for spelling and hyphenation of the selected text",
            ))],
        ),
        group(
            "Comments",
            vec![
                Part::Large(button(
                    "newComment",
                    "New Comment",
                    WidgetAction::OpenInlineModal(InlineModalKind::NewComment),
                    "",
                )),
                Part::Small(
                    button(
                        "deleteComment",
                        "Delete",
                        word(C::DeleteComment),
                        "this comment",
                    )
                    .more(Gallery::Menu(Menu::DeleteComment)),
                ),
                Part::Small(button(
                    "prevComment",
                    "Previous",
                    word(C::NextComment { back: true }),
                    "Previous Comment",
                )),
                Part::Small(button(
                    "nextComment",
                    "Next",
                    word(C::NextComment { back: false }),
                    "Next Comment",
                )),
                Part::Small(button(
                    "showComments",
                    "Show Comments",
                    WidgetAction::ToggleCommentsPane,
                    "",
                )),
                Part::Small(button(
                    "comment",
                    "Reply",
                    word(C::Ask(Prompt::CommentReply)),
                    "to this comment",
                )),
                Part::Small(button(
                    "resolve",
                    "Resolve",
                    word(C::ResolveComment),
                    "or open the comment again",
                )),
            ],
        ),
        group(
            "Tracking",
            vec![
                Part::Large(
                    button(
                        "trackChanges",
                        "Track Changes",
                        ribbon(RibbonCommand::ToggleTrackChanges),
                        "record who changes what (Ctrl+Shift+E)",
                    )
                    .on(ctrl.doc.track_changes),
                ),
                Part::Choice(shown),
                Part::Small(menu(
                    "markup",
                    "Show Markup",
                    Gallery::ShowMarkup,
                    "which kinds of changes, and whose, are marked",
                )),
                Part::Small(button(
                    "reviewingPane",
                    "Reviewing Pane",
                    pane(SidePane::Changes),
                    "a list of all changes",
                )),
            ],
        )
        .launcher(
            form(FormKind::TrackOptions),
            "Track Changes Options: colours, marks and your name",
        ),
        group(
            "Changes",
            vec![
                Part::Large(
                    button(
                        "accept",
                        "Accept",
                        word(C::ResolveChange {
                            accept: true,
                            go_on: true,
                        }),
                        "this change and go to the next",
                    )
                    .more(Gallery::Accept),
                ),
                Part::Large(
                    button(
                        "reject",
                        "Reject",
                        word(C::ResolveChange {
                            accept: false,
                            go_on: true,
                        }),
                        "this change and go to the next",
                    )
                    .more(Gallery::Reject),
                ),
                Part::Small(button(
                    "prevChange",
                    "Previous",
                    word(C::NextChange { back: true }),
                    "Previous Change",
                )),
                Part::Small(button(
                    "nextChange",
                    "Next",
                    word(C::NextChange { back: false }),
                    "Next Change",
                )),
            ],
        ),
        group(
            "Compare",
            vec![Part::Large(menu(
                "compare",
                "Compare",
                Gallery::Compare,
                "or combine two documents",
            ))],
        ),
        group(
            "Protect",
            vec![
                Part::Large(menu(
                    "protect",
                    "Protect",
                    Gallery::Protect,
                    "passwords, and who may change what",
                )),
                Part::Large(
                    button(
                        "restrict",
                        "Restrict Editing",
                        form(FormKind::RestrictEditing),
                        "",
                    )
                    .on(ctrl.doc.protection().is_some()),
                ),
            ],
        ),
        group(
            "Ink",
            vec![Part::Large(
                button(
                    "hideInk",
                    ink,
                    word(C::Ink(crate::ink_edit::InkCommand::Hide)),
                    "what was drawn by hand",
                )
                .on(ctrl.doc.hide_ink),
            )],
        ),
    ]
}

pub(super) fn view(ctrl: &AppController) -> Vec<Group<'_>> {
    let look = |command| word(C::Look(command));
    let window = |command| word(C::Window(command));
    let mode = ctrl.view_mode;
    let view = |icon, label, to: ViewMode, tip| {
        button(icon, label, WidgetAction::SetViewMode(to), tip).on(mode == to)
    };
    let paged = matches!(mode, ViewMode::PrintLayout | ViewMode::FocusMode);
    let flow = |to| paged && ctrl.page_flow == to;
    let beside = ctrl.windows.pair.is_some();
    let side = if ctrl.windows.names.len() > 2 && !beside {
        menu("sideBySide", "View Side by Side", Gallery::Beside, "")
    } else {
        button(
            "sideBySide",
            "View Side by Side",
            window(WindowCommand::Beside(None)),
            "two windows next to each other; again to end it",
        )
        .on(beside)
    };
    let theme = |icon, label, to| {
        Part::Small(button(icon, label, WidgetAction::SetTheme(to), "").on(ctrl.theme == to))
    };
    vec![
        group(
            "Views",
            vec![
                Part::Large(view(
                    "readMode",
                    "Read Mode",
                    ViewMode::Read,
                    "pages made for the screen, to read and not to change",
                )),
                Part::Large(view(
                    "printLayout",
                    "Print Layout",
                    ViewMode::PrintLayout,
                    "pages as they are printed (Ctrl+Alt+P)",
                )),
                Part::Large(view(
                    "webLayout",
                    "Web Layout",
                    ViewMode::WebLayout,
                    "one long page as wide as the window",
                )),
                Part::Small(view(
                    "outline",
                    "Outline",
                    ViewMode::Outline,
                    "headings and text by level (Ctrl+Alt+O)",
                )),
                Part::Small(view(
                    "draft",
                    "Draft",
                    ViewMode::Draft,
                    "only the text, without margins and objects (Ctrl+Alt+N)",
                )),
            ],
        ),
        group(
            "Immersive",
            vec![
                Part::Large(view(
                    "focus",
                    "Focus",
                    ViewMode::FocusMode,
                    "only the pages, without the ribbon",
                )),
                Part::Large(view(
                    "immersive",
                    "Immersive Reader",
                    ViewMode::Immersive,
                    "more room, fewer lines, syllables or a voice, to read more easily",
                )),
            ],
        ),
        group(
            "Page Movement",
            vec![
                Part::Large(
                    button(
                        "vertical",
                        "Vertical",
                        look(ViewCommand::Flow(PageFlow::Column)),
                        "scroll through the pages from top to bottom",
                    )
                    .on(paged && ctrl.page_flow != PageFlow::Side),
                ),
                Part::Large(
                    button(
                        "sideToSide",
                        "Side to Side",
                        look(ViewCommand::Flow(PageFlow::Side)),
                        "whole pages in a row",
                    )
                    .on(flow(PageFlow::Side)),
                ),
            ],
        ),
        group(
            "Show",
            vec![
                Part::Check("Ruler", ctrl.show_ruler, WidgetAction::ToggleRuler),
                Part::Check("Gridlines", ctrl.show_grid, look(ViewCommand::Grid)),
                Part::Check(
                    "Navigation Pane",
                    ctrl.show_navigation_pane,
                    WidgetAction::ToggleNavigationPane,
                ),
            ],
        ),
        group(
            "Zoom",
            vec![
                Part::Large(menu("zoom", "Zoom", Gallery::Menu(Menu::Zoom), "")),
                Part::Large(
                    button(
                        "zoom100",
                        "100%",
                        look(ViewCommand::FullSize),
                        "the usual size",
                    )
                    .on(ctrl.zoom_percent == 100),
                ),
                Part::Small(button("onePage", "One Page", word(C::OnePage), "")),
                Part::Small(
                    button(
                        "multiplePages",
                        "Multiple Pages",
                        look(ViewCommand::Flow(PageFlow::Many)),
                        "",
                    )
                    .on(flow(PageFlow::Many)),
                ),
                Part::Small(button(
                    "pageWidth",
                    "Page Width",
                    WidgetAction::ZoomFitWidth,
                    "as wide as the window",
                )),
                Part::Small(button(
                    "zoomIn",
                    "Zoom In",
                    WidgetAction::ZoomDelta(15),
                    "(Ctrl+wheel)",
                )),
                Part::Small(button(
                    "zoomOut",
                    "Zoom Out",
                    WidgetAction::ZoomDelta(-15),
                    "(Ctrl+wheel)",
                )),
            ],
        ),
        group(
            "Window",
            vec![
                Part::Small(button(
                    "newWindow",
                    "New Window",
                    window(WindowCommand::New),
                    "another window with this document",
                )),
                Part::Small(button(
                    "arrangeAll",
                    "Arrange All",
                    window(WindowCommand::ArrangeAll),
                    "all windows below each other",
                )),
                Part::Small(
                    button(
                        "split",
                        "Split",
                        look(ViewCommand::Split),
                        "two places of the document at once (Ctrl+Alt+S)",
                    )
                    .on(ctrl.split.is_some()),
                ),
                Part::Small(side),
                Part::Small(
                    button(
                        "syncScroll",
                        "Synchronous Scrolling",
                        window(WindowCommand::ScrollTogether),
                        "",
                    )
                    .on(beside && ctrl.windows.together),
                ),
                Part::Small(button(
                    "position",
                    "Reset Window Position",
                    window(WindowCommand::ResetPlaces),
                    "",
                )),
                Part::Large(menu(
                    "switchWindows",
                    "Switch Windows",
                    Gallery::Windows,
                    "",
                )),
                Part::Small(
                    button(
                        "fullScreen",
                        "Full Screen",
                        look(ViewCommand::FullScreen),
                        "only the pages on the whole screen; Esc leaves it",
                    )
                    .on(ctrl.full_screen),
                ),
                Part::Small(button(
                    "properties",
                    "Properties",
                    form(FormKind::Properties),
                    "of the document",
                )),
            ],
        ),
        group(
            "Dark Mode",
            vec![
                theme("interfaceTheme", "Light", UiTheme::Light),
                theme("darkMode", "Dark", UiTheme::Dark),
                theme("darkMode", "Dark Page", UiTheme::DarkPage),
                theme("accessibility", "High Contrast", UiTheme::HighContrast),
            ],
        ),
    ]
}
