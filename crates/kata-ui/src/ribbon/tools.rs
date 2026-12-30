//! Tabs of tools: drawing, tables, headers, equations, the outline and forms.

use kata_model::LinearFormat;
use kata_model::graphic::{InkPen, PenTip};
use kata_primitives::Color;

use super::tabs::{form, word};
use super::{Button, Cell, Draw, Group, Part, button, group, menu};
use crate::commands::{Prompt, TablePart, WordCommand as C};
use crate::control_edit::{ControlCommand, NewControl as New};
use crate::controller::{AppController, ViewMode};
use crate::equation::Structures;
use crate::forms::FormKind;
use crate::gallery::Gallery;
use crate::gallery::menus::Menu;
use crate::ink_edit::{Eraser, InkCommand, InkTool};
use crate::outline::OutlineCommand;
use crate::paint::Paint;
use crate::table_draw::TableTool;
use crate::widgets::{ActivePopover, InlineModalKind, UiRect, WidgetAction};

const PEN: f32 = 40.0;

/// One pen, standing on its tip above a line of its width.
fn draw_pen(p: &mut Paint<'_>, x: f32, y: f32, pen: &InkPen, active: bool, action: WidgetAction) {
    let r = UiRect::new(x, y, PEN - 2.0, 66.0);
    if active {
        p.fill(r, 4.0, p.pal.accent_soft);
        p.outline(r, 4.0, 1.2, p.pal.accent);
    } else if p.over(r) {
        p.fill(r, 4.0, p.pal.hover_bg);
    }
    let (middle, top) = (r.x + r.w / 2.0, r.y + 5.0);
    let barrel = match pen.tip {
        PenTip::Pencil => Color::rgb(0xE8, 0xB4, 0x4C),
        _ => Color::rgb(0x5A, 0x5F, 0x68),
    };
    p.fill(UiRect::new(middle - 7.0, top, 14.0, 26.0), 2.0, barrel);
    let band = UiRect::new(middle - 7.0, top + 20.0, 14.0, 6.0);
    p.fill(band, 0.0, pen.color);
    // The highlighter has a slanted end, the others a point.
    let points = match pen.tip {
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
    p.cmds.push(kata_render::UiDrawCmd::FillPolygon {
        points,
        color: pen.color,
    });
    let thick = (pen.width as f32 / 9_525.0).clamp(1.0, 9.0);
    let line = UiRect::new(r.x + 6.0, r.y + 56.0 - thick / 2.0, r.w - 12.0, thick);
    p.fill(line, thick / 2.0, pen.color);
    let tip = match (pen.tip, active) {
        (_, true) => "Click again for color and thickness",
        (PenTip::Pen, _) => "Pen",
        (PenTip::Pencil, _) => "Pencil",
        (PenTip::Highlighter, _) => "Highlighter",
    };
    p.hit(r, action, tip);
}

pub(super) fn draw(ctrl: &AppController) -> Vec<Group<'_>> {
    let run = |command| word(C::Ink(command));
    let tool = ctrl.ink.tool;
    let eraser = match ctrl.ink.eraser {
        Eraser::Stroke => "whole strokes",
        Eraser::Small => "small",
        Eraser::Medium => "medium",
        Eraser::Large => "large",
    };
    let pens = ctrl.pens();
    let wide = PEN * pens.len() as f32;
    let pens: Draw<'_> = Box::new(move |p: &mut Paint<'_>, place: UiRect| {
        for (n, pen) in pens.iter().enumerate() {
            let active = tool == Some(InkTool::Pen(n));
            let action = if active {
                WidgetAction::TogglePopover(ActivePopover::Gallery(Gallery::PenOptions))
            } else {
                word(C::Ink(InkCommand::Use(InkTool::Pen(n))))
            };
            draw_pen(p, place.x + PEN * n as f32, place.y, pen, active, action);
        }
    });
    let ink = if ctrl.doc.hide_ink {
        "Show Ink"
    } else {
        "Hide Ink"
    };
    vec![
        group(
            "Drawing Tools",
            vec![
                Part::Large(
                    button(
                        "select",
                        "Select",
                        run(InkCommand::Select),
                        "put the pen away to select text and objects (Esc)",
                    )
                    .on(tool.is_none() && ctrl.drawing.is_none()),
                ),
                Part::Large(
                    button(
                        "lasso",
                        "Lasso Select",
                        run(InkCommand::Use(InkTool::Lasso)),
                        "ink you draw around",
                    )
                    .on(tool == Some(InkTool::Lasso)),
                ),
                Part::Large(
                    button(
                        "eraser",
                        "Eraser",
                        run(InkCommand::Use(InkTool::Eraser)),
                        eraser,
                    )
                    .on(tool == Some(InkTool::Eraser))
                    .more(Gallery::Eraser),
                ),
            ],
        ),
        group(
            "Pens",
            vec![
                Part::Free([wide, wide, 0.0], pens),
                Part::Large(menu(
                    "addPen",
                    "Add Pen",
                    Gallery::AddPen,
                    "another pen, pencil or highlighter",
                )),
                Part::Large(menu(
                    "thickness",
                    "Color & Thickness",
                    Gallery::PenOptions,
                    "of the chosen pen",
                )),
            ],
        ),
        group(
            "Convert",
            vec![Part::Large(
                button(
                    "inkToShape",
                    "Ink to Shape",
                    run(InkCommand::ToShape),
                    "rectangles, circles, triangles, lines and arrows you draw become shapes",
                )
                .on(ctrl.ink.to_shape),
            )],
        ),
        group(
            "Insert",
            vec![Part::Large(button(
                "canvas",
                "Drawing Canvas",
                word(C::Draw(crate::shape_edit::Drawing::Canvas)),
                "an area that keeps drawings together",
            ))],
        ),
        group(
            "Replay",
            vec![
                Part::Large(
                    button(
                        "replay",
                        "Ink Replay",
                        run(InkCommand::Replay),
                        "watch the ink being drawn again",
                    )
                    .on(ctrl.replays_ink()),
                ),
                Part::Large(
                    button(
                        "hideInk",
                        ink,
                        run(InkCommand::Hide),
                        "what was drawn by hand",
                    )
                    .on(ctrl.doc.hide_ink),
                ),
            ],
        ),
    ]
}

pub(super) fn developer(ctrl: &AppController) -> Vec<Group<'_>> {
    let control = |command| word(C::Control(command));
    let new = |icon, label, kind, tip| {
        Part::Small(button(
            icon,
            label,
            control(ControlCommand::Insert(kind)),
            tip,
        ))
    };
    vec![
        group(
            "Controls",
            vec![
                new(
                    "ccRichText",
                    "Rich Text",
                    New::RichText,
                    "a place for text with formats, pictures and tables",
                ),
                new(
                    "ccPlainText",
                    "Plain Text",
                    New::Text,
                    "a place for text that looks the same all over",
                ),
                new(
                    "ccPicture",
                    "Picture",
                    New::Picture,
                    "a place for a picture",
                ),
                new(
                    "ccGallery",
                    "Building Block Gallery",
                    New::Blocks,
                    "a choice of the building blocks of Quick Parts",
                ),
                new(
                    "ccCheckBox",
                    "Check Box",
                    New::CheckBox,
                    "to check by a click",
                ),
                new(
                    "ccComboBox",
                    "Combo Box",
                    New::ComboBox,
                    "a list to choose from that also takes other text",
                ),
                new(
                    "ccDropDown",
                    "Drop-Down List",
                    New::DropDown,
                    "a list to choose from",
                ),
                new(
                    "ccDate",
                    "Date Picker",
                    New::Date,
                    "a date chosen in a calendar",
                ),
                new(
                    "ccRepeat",
                    "Repeating Section",
                    New::Repeating,
                    "paragraphs or rows that can be added again",
                ),
                Part::Large(
                    button(
                        "designMode",
                        "Design Mode",
                        control(ControlCommand::Design),
                        "show where controls start and end, and change their hints",
                    )
                    .on(ctrl.design_mode),
                ),
                Part::Small(button(
                    "properties",
                    "Properties",
                    form(FormKind::Control),
                    "title, tag, list entries and locks of the control at the cursor",
                )),
                new(
                    "group",
                    "Group",
                    New::Group,
                    "lets others change only the controls in the selection",
                ),
                Part::Small(button(
                    "deleteComment",
                    "Remove Control",
                    control(ControlCommand::Remove),
                    "and keep its text",
                )),
            ],
        ),
        group(
            "Protect",
            vec![Part::Large(
                button(
                    "restrict",
                    "Restrict Editing",
                    form(FormKind::RestrictEditing),
                    "let others only fill in the form",
                )
                .on(ctrl.doc.protection().is_some()),
            )],
        ),
        group(
            "Templates",
            vec![Part::Large(button(
                "documentTemplate",
                "Document Template",
                form(FormKind::Template),
                "attach a template and update the styles",
            ))],
        ),
    ]
}

const STYLE: f32 = 74.0;

/// Table styles near the one in use, as many as there is room for.
fn table_styles(ctrl: &AppController) -> Draw<'_> {
    Box::new(|p: &mut Paint<'_>, place: UiRect| {
        let table = ctrl.block_here().map(|(id, _)| &ctrl.doc.tables[&id]);
        let shown = ((place.w / STYLE) as usize).max(1);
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
            let x = place.x + (n - first) as f32 * STYLE;
            let r = UiRect::new(x, place.y, STYLE - 4.0, 64.0);
            let theme = &ctrl.doc.theme;
            let bars = crate::table_draw::thumbnail(&sample, Some(style), theme, (58.0, 50.0));
            p.fill(r, 3.0, Color::WHITE);
            for (bar, color) in bars {
                let bar = UiRect::new(r.x + 6.0 + bar.x, r.y + 7.0 + bar.y, bar.w, bar.h);
                p.fill(bar, 0.0, color);
            }
            let (width, color) = if used == Some(n) || p.over(r) {
                (2.0, p.pal.accent)
            } else {
                (1.0, p.pal.border)
            };
            p.outline(r, 3.0, width, color);
            p.hit(r, word(C::TableStyle(n as u16)), "Use this table style");
        }
    })
}

pub(super) fn table_design(ctrl: &AppController) -> Vec<Group<'_>> {
    let table = ctrl.block_here().map(|(id, _)| &ctrl.doc.tables[&id]);
    let flags = table.map(kata_model::Table::style_flags);
    let on = |f: fn(kata_model::TableStyleFlags) -> bool| flags.is_some_and(f);
    let part = |p| word(C::ToggleTablePart(p));
    let pen: Draw<'_> = Box::new(|p: &mut Paint<'_>, place: UiRect| {
        let line = UiRect::new(place.x + 4.0, place.y + 24.0, place.w - 8.0, 20.0);
        crate::table_draw::draw_pen(p, &ctrl.table_pen, line, &ctrl.doc.theme);
    });
    vec![
        group(
            "Table Style Options",
            vec![
                Part::Check(
                    "Header Row",
                    on(|f| f.first_row),
                    WidgetAction::TableToggleHeaderRow,
                ),
                Part::Check("Total Row", on(|f| f.last_row), part(TablePart::TotalRow)),
                Part::Check(
                    "Banded Rows",
                    on(|f| f.band_rows),
                    WidgetAction::TableToggleBandedRows,
                ),
                Part::Check(
                    "First Column",
                    on(|f| f.first_col),
                    part(TablePart::FirstColumn),
                ),
                Part::Check(
                    "Last Column",
                    on(|f| f.last_col),
                    part(TablePart::LastColumn),
                ),
                Part::Check(
                    "Banded Columns",
                    on(|f| f.band_cols),
                    part(TablePart::BandedColumns),
                ),
            ],
        ),
        group(
            "Table Styles",
            vec![
                Part::Free([2.0 * STYLE, 8.0 * STYLE, STYLE], table_styles(ctrl)),
                Part::Large(menu(
                    "tableStyles",
                    "All Styles",
                    Gallery::TableStyles,
                    "of tables; make your own",
                )),
                Part::Large(menu(
                    "shading",
                    "Shading",
                    Gallery::CellShading,
                    "color the selected cells",
                )),
            ],
        ),
        group(
            "Borders",
            vec![
                Part::Small(menu(
                    "borders",
                    "Line Style",
                    Gallery::PenStyle,
                    "how the pen draws lines",
                )),
                Part::Small(menu(
                    "thickness",
                    "Line Weight",
                    Gallery::PenWidth,
                    "how wide the lines of the pen are",
                )),
                Part::Small(menu("pen", "Pen Color", Gallery::PenColor, "")),
                Part::Free([60.0, 60.0, 0.0], pen),
                Part::Large(menu(
                    "borders",
                    "Borders",
                    Gallery::CellBorders,
                    "lines of the selected cells",
                )),
                Part::Large(
                    button(
                        "borderPainter",
                        "Border Painter",
                        word(C::TableTool(TableTool::Paint)),
                        "click borders to give them the look of the pen",
                    )
                    .on(ctrl.table_tool == Some(TableTool::Paint)),
                ),
            ],
        )
        .launcher(
            form(FormKind::TableBorders),
            "Borders and Shading dialog of the table",
        ),
    ]
}

/// Nine places for text in a cell.
fn places<'a>() -> Draw<'a> {
    use kata_model::Alignment as A;
    use kata_model::CellVerticalAlign as V;
    const PLACES: [(&str, &str, V, A); 9] = [
        ("cellTopLeft", "Align Top Left", V::Top, A::Left),
        ("cellTopCenter", "Align Top Center", V::Top, A::Center),
        ("cellTopRight", "Align Top Right", V::Top, A::Right),
        ("cellMiddleLeft", "Align Center Left", V::Center, A::Left),
        ("cellMiddleCenter", "Align Center", V::Center, A::Center),
        ("cellMiddleRight", "Align Center Right", V::Center, A::Right),
        ("cellBottomLeft", "Align Bottom Left", V::Bottom, A::Left),
        (
            "cellBottomCenter",
            "Align Bottom Center",
            V::Bottom,
            A::Center,
        ),
        ("cellBottomRight", "Align Bottom Right", V::Bottom, A::Right),
    ];
    Box::new(|p: &mut Paint<'_>, place: UiRect| {
        for (n, (icon, tip, down, across)) in PLACES.into_iter().enumerate() {
            let (x, y) = ((n % 3) as f32 * 27.0, (n / 3) as f32 * 23.0);
            let r = UiRect::new(place.x + x, place.y + y, 26.0, 22.0);
            if p.over(r) {
                p.fill(r, 4.0, p.pal.hover_bg);
            }
            let colors = crate::button_icons::IconColors {
                text: p.pal.text,
                accent: p.pal.accent,
                own: None,
            };
            let middle = (r.x + r.w * 0.5, r.y + r.h * 0.5);
            crate::button_icons::draw_svg_icon(p.cmds, icon, middle, 17.0, colors);
            p.hit(r, word(C::CellPlace(down, across)), tip);
        }
    })
}

pub(super) fn table_layout(ctrl: &AppController) -> Vec<Group<'_>> {
    let tool = |t| ctrl.table_tool == Some(t);
    let ask = |prompt| word(C::Ask(prompt));
    vec![
        group(
            "Table",
            vec![
                Part::Small(menu(
                    "selectTable",
                    "Select",
                    Gallery::SelectInTable,
                    "a cell, column, row or the table",
                )),
                Part::Small(
                    button(
                        "gridlines",
                        "View Gridlines",
                        word(C::ViewGridlines),
                        "lines that have no border show as dashes",
                    )
                    .on(ctrl.show_gridlines),
                ),
                Part::Small(button(
                    "properties",
                    "Properties",
                    form(FormKind::TableProperties),
                    "size, alignment, margins and alt text of the table",
                )),
            ],
        ),
        group(
            "Draw",
            vec![
                Part::Large(
                    button(
                        "drawTable",
                        "Draw Table",
                        word(C::TableTool(TableTool::Draw)),
                        "tables and lines in them with the mouse",
                    )
                    .on(tool(TableTool::Draw)),
                ),
                Part::Large(
                    button(
                        "eraser",
                        "Eraser",
                        word(C::TableTool(TableTool::Erase)),
                        "removes lines between cells",
                    )
                    .on(tool(TableTool::Erase)),
                ),
            ],
        ),
        group(
            "Rows & Columns",
            vec![
                Part::Large(menu(
                    "deleteTable",
                    "Delete",
                    Gallery::DeleteInTable,
                    "cells, columns, rows or the table",
                )),
                Part::Large(button(
                    "insertAbove",
                    "Insert Above",
                    WidgetAction::TableInsertRowAbove,
                    "a row",
                )),
                Part::Small(button(
                    "insertBelow",
                    "Insert Below",
                    WidgetAction::TableInsertRowBelow,
                    "a row",
                )),
                Part::Small(button(
                    "insertLeft",
                    "Insert Left",
                    WidgetAction::TableInsertColLeft,
                    "a column",
                )),
                Part::Small(button(
                    "insertRight",
                    "Insert Right",
                    WidgetAction::TableInsertColRight,
                    "a column",
                )),
            ],
        ),
        group(
            "Merge",
            vec![
                Part::Small(button(
                    "merge",
                    "Merge Cells",
                    word(C::MergeCells),
                    "one cell of the selected ones",
                )),
                Part::Small(button(
                    "splitCells",
                    "Split Cells",
                    form(FormKind::SplitCells),
                    "divide the selected cells",
                )),
                Part::Small(button(
                    "splitTable",
                    "Split Table",
                    word(C::SplitTable),
                    "this row starts a new table",
                )),
            ],
        ),
        group(
            "Cell Size",
            vec![
                Part::Large(menu(
                    "autofit",
                    "AutoFit",
                    Gallery::AutoFit,
                    "columns to their contents or the page",
                )),
                Part::Small(button(
                    "rowHeight",
                    "Row Height",
                    ask(Prompt::RowHeight),
                    "",
                )),
                Part::Small(button(
                    "colWidth",
                    "Column Width",
                    ask(Prompt::ColumnWidth),
                    "",
                )),
                Part::Column,
                Part::Small(button(
                    "distributeRows",
                    "Distribute Rows",
                    word(C::DistributeRows),
                    "make them equally high",
                )),
                Part::Small(button(
                    "distributeCols",
                    "Distribute Columns",
                    word(C::DistributeColumns),
                    "make them equally wide",
                )),
            ],
        )
        .launcher(form(FormKind::TableProperties), "Table Properties"),
        group(
            "Alignment",
            vec![
                Part::Free([81.0, 81.0, 0.0], places()),
                Part::Large(button(
                    "textDirection",
                    "Text Direction",
                    word(C::TurnCellText),
                    "turn the text of the cells",
                )),
                Part::Large(button(
                    "cellMargins",
                    "Cell Margins",
                    form(FormKind::TableProperties),
                    "room around the text in the cells",
                )),
            ],
        ),
        group(
            "Data",
            vec![
                Part::Large(button("sort", "Sort", form(FormKind::Sort), "the rows")),
                Part::Small(button(
                    "repeatHeader",
                    "Repeat Header Rows",
                    word(C::RepeatHeaderRows),
                    "on every page",
                )),
                Part::Small(button(
                    "toText",
                    "Convert to Text",
                    word(C::TableToText),
                    "turn the table into paragraphs",
                )),
                Part::Small(button(
                    "formula",
                    "Formula",
                    ask(Prompt::Formula),
                    "a sum, an average or another result",
                )),
                Part::Small(button(
                    "plus",
                    "Sum Above",
                    WidgetAction::TableInsertSumFormula,
                    "=SUM(ABOVE)",
                )),
            ],
        ),
    ]
}

pub(super) fn header_footer(ctrl: &AppController) -> Vec<Group<'_>> {
    let props = ctrl.doc.sections.get(ctrl.current_section());
    let props = props.map(|s| &s.props);
    let first = props.is_some_and(|p| p.different_first_page);
    let odd = props.is_some_and(|p| p.different_odd_even);
    vec![
        group(
            "Header & Footer",
            vec![
                Part::Large(menu("header", "Header", Gallery::Menu(Menu::Header), "")),
                Part::Large(menu("footer", "Footer", Gallery::Menu(Menu::Footer), "")),
                Part::Large(menu(
                    "pageNumber",
                    "Page Number",
                    Gallery::Menu(Menu::PageNumber),
                    "",
                )),
            ],
        ),
        group(
            "Insert",
            vec![
                Part::Large(button(
                    "dateTime",
                    "Date & Time",
                    WidgetAction::HeaderFooterInsertDate,
                    "that stay up to date",
                )),
                Part::Small(menu(
                    "info",
                    "Document Info",
                    Gallery::Properties,
                    "title, author and other properties",
                )),
                Part::Small(menu("quickParts", "Quick Parts", Gallery::QuickParts, "")),
                Part::Small(button(
                    "picture",
                    "Pictures",
                    WidgetAction::InsertPictureDialog,
                    "from this computer",
                )),
            ],
        ),
        group(
            "Navigation",
            vec![
                Part::Large(button("header", "Go to Header", word(C::EditHeader), "")),
                Part::Large(button("footer", "Go to Footer", word(C::EditFooter), "")),
                Part::Small(button(
                    "previous",
                    "Previous",
                    word(C::NextHeaderSection { back: true }),
                    "Previous Section",
                )),
                Part::Small(button(
                    "next",
                    "Next",
                    word(C::NextHeaderSection { back: false }),
                    "Next Section",
                )),
                Part::Small(button(
                    "link",
                    "Link to Previous",
                    word(C::LinkToPrevious),
                    "use the header and footer of the section before",
                )),
            ],
        ),
        group(
            "Options",
            vec![
                Part::Check(
                    "Different First Page",
                    first,
                    WidgetAction::HeaderFooterToggleDiffFirst,
                ),
                Part::Check(
                    "Different Odd & Even Pages",
                    odd,
                    WidgetAction::HeaderFooterToggleDiffOddEven,
                ),
            ],
        ),
        group(
            "Position",
            vec![Part::Large(button(
                "position",
                "Header & Footer Position",
                form(FormKind::HeaderPosition),
                "their distance from the edges of the page",
            ))],
        ),
        group(
            "Close",
            vec![Part::Large(button(
                "close",
                "Close Header & Footer",
                WidgetAction::HeaderFooterClose,
                "(Esc)",
            ))],
        ),
    ]
}

const SYMBOL: f32 = 24.0;

pub(super) fn equation(ctrl: &AppController) -> Vec<Group<'_>> {
    let typing = &ctrl.math_typing;
    let format = |icon, label, to: LinearFormat, tip| {
        Part::Small(button(icon, label, word(C::MathFormat(to)), tip).on(typing.format == to))
    };
    let place = if ctrl.equation_is_display() {
        "Display"
    } else {
        "Inline"
    };
    let symbols: Draw<'_> = Box::new(|p: &mut Paint<'_>, place: UiRect| {
        let shown =
            "\u{b1}\u{221e}=\u{2260}\u{d7}\u{f7}\u{2264}\u{2265}\u{3b1}\u{3b2}\u{3c0}\u{3b8}";
        for (n, symbol) in shown.chars().enumerate() {
            let x = place.x + (n % 6) as f32 * SYMBOL;
            let y = place.y + 3.0 + (n / 6) as f32 * 33.0;
            let r = UiRect::new(x, y, SYMBOL - 2.0, 27.0);
            if p.over(r) {
                p.fill(r, 4.0, p.pal.hover_bg);
            }
            let text = symbol.to_string();
            let wide = p.width(&text, 14.0, false);
            let at = (r.x + (r.w - wide) * 0.5, r.y + 19.0);
            p.write(at, 14.0, false, p.pal.text, &text);
            p.hit(r, WidgetAction::InsertSymbol(text), "Insert this symbol");
        }
    });
    let structures = Structures::ALL.into_iter().map(|kind| {
        let (icon, label) = match kind {
            Structures::Fractions => ("mathFraction", "Fraction"),
            Structures::Scripts => ("mathScript", "Script"),
            Structures::Radicals => ("mathRadical", "Radical"),
            Structures::Integrals => ("mathIntegral", "Integral"),
            Structures::LargeOperators => ("mathSum", "Large Operator"),
            Structures::Brackets => ("mathBracket", "Bracket"),
            Structures::Functions => ("mathFunction", "Function"),
            Structures::Accents => ("mathAccent", "Accent"),
            Structures::Limits => ("mathLimit", "Limit and Log"),
            Structures::Operators => ("mathOperator", "Operator"),
            Structures::Matrices => ("mathMatrix", "Matrix"),
        };
        Part::Small(menu(icon, label, Gallery::Structure(kind), ""))
    });
    vec![
        group(
            "Tools",
            vec![Part::Large(menu(
                "equation",
                "Equation",
                Gallery::Equations,
                "insert a common equation, or write your own (Alt+=)",
            ))],
        ),
        group(
            "Conversions",
            vec![
                format(
                    "symbol",
                    "Unicode",
                    LinearFormat::Unicode,
                    "type equations as (a+b)/c and \\sqrt(x)",
                ),
                format(
                    "markdownSource",
                    "LaTeX",
                    LinearFormat::Latex,
                    "type equations as \\frac{a+b}{c} and \\sqrt{x}",
                ),
                Part::Small(
                    button(
                        "fonts",
                        "Normal Text",
                        word(C::MathWords),
                        "words instead of letters of a formula",
                    )
                    .on(typing.words),
                ),
                Part::Small(menu(
                    "update",
                    "Convert",
                    Gallery::ConvertEquation,
                    "between the usual form and a line of text",
                )),
                Part::Small(menu(
                    "position",
                    place,
                    Gallery::EquationPlace,
                    "in a line of its own or in the text, and where it is",
                )),
                Part::Small(button(
                    "pen",
                    "Edit LaTeX",
                    WidgetAction::OpenInlineModal(InlineModalKind::Equation),
                    "the whole equation as a line of LaTeX",
                )),
            ],
        ),
        group(
            "Symbols",
            vec![
                Part::Free([6.0 * SYMBOL, 6.0 * SYMBOL, 0.0], symbols),
                Part::Large(menu(
                    "symbol",
                    "All Symbols",
                    Gallery::MathSymbols,
                    "Greek, operators, arrows, scripts and more",
                )),
            ],
        ),
        group("Structures", structures.collect()),
    ]
}

pub(super) fn outlining(ctrl: &AppController) -> Vec<Group<'_>> {
    use OutlineCommand as O;
    let act = |command| word(C::Outline(command));
    let here = ctrl.doc.paragraph(ctrl.doc.selection.head.paragraph);
    let level = here.and_then(|p| ctrl.doc.heading_level(p));
    let level = level.map_or("Body Text".to_string(), |l| format!("Level {l}"));
    let shown = match ctrl.outline.level {
        0 => "All Levels".to_string(),
        n => format!("Level {n}"),
    };
    let list = |text, gallery, tip| {
        Cell::Choice(super::Choice {
            text,
            wide: 104.0,
            action: WidgetAction::TogglePopover(ActivePopover::Gallery(gallery)),
            tip,
        })
    };
    let icon = |b: Button| Cell::Icon(b);
    let tools = [
        vec![
            icon(button(
                "outlineTop",
                "Promote to Heading 1",
                act(O::Level(1)),
                "",
            )),
            icon(button(
                "outlinePromote",
                "Promote",
                act(O::Shift(-1)),
                "by one level (Shift+Tab)",
            )),
            list(
                level,
                Gallery::OutlineLevel,
                "Outline Level of this paragraph",
            ),
            icon(button(
                "outlineDemote",
                "Demote",
                act(O::Shift(1)),
                "by one level (Tab)",
            )),
            icon(button(
                "outlineBody",
                "Demote to Body Text",
                act(O::Level(0)),
                "",
            )),
        ],
        vec![
            icon(button(
                "outlineUp",
                "Move Up",
                act(O::Move { up: true }),
                "this heading with its text (Alt+Shift+Up)",
            )),
            icon(button(
                "outlineDown",
                "Move Down",
                act(O::Move { up: false }),
                "this heading with its text (Alt+Shift+Down)",
            )),
            icon(button(
                "outlineExpand",
                "Expand",
                act(O::Expand),
                "show the next level below this heading",
            )),
            icon(button(
                "outlineCollapse",
                "Collapse",
                act(O::Collapse),
                "hide the deepest level below this heading",
            )),
        ],
    ];
    let level = [
        vec![list(
            shown,
            Gallery::OutlineShow,
            "Show Level: headings down to a level",
        )],
        Vec::new(),
    ];
    vec![
        group(
            "Outline Tools",
            vec![
                Part::Rows(tools),
                Part::Rows(level),
                Part::Check(
                    "Show Text Formatting",
                    !ctrl.outline.plain,
                    act(O::TextFormatting),
                ),
                Part::Check(
                    "Show First Line Only",
                    ctrl.outline.first_line,
                    act(O::FirstLineOnly),
                ),
            ],
        ),
        group(
            "Close",
            vec![Part::Large(button(
                "closeOutline",
                "Close Outline View",
                WidgetAction::SetViewMode(ViewMode::PrintLayout),
                "back to the pages",
            ))],
        ),
    ]
}
