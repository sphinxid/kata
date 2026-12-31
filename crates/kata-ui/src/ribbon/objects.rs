//! Tabs for pictures, shapes, charts and `SmartArt`.

use kata_model::graphic::AddPlace;
use kata_primitives::Twip;

use super::tabs::{form, word};
use super::{Amount, Group, Part, button, group, menu};
use crate::background_tool::BackgroundCommand;
use crate::chart_edit::ChartCommand;
use crate::commands::{Prompt, WordCommand as C};
use crate::controller::AppController;
use crate::diagram_edit::DiagramCommand;
use crate::embed_edit::ObjectCommand;
use crate::forms::FormKind;
use crate::gallery::Gallery;
use crate::gallery::menus::Menu;
use crate::object_geometry::format_inches;
use crate::overlays::ModalDialogKind;
use crate::shape_edit::Order;
use crate::widgets::{InlineModalKind, WidgetAction};

/// The place of objects on the page, on several tabs.
pub(super) fn arrange<'a>(turn: bool) -> Group<'a> {
    let mut parts = vec![
        Part::Large(menu(
            "position",
            "Position",
            Gallery::Position,
            "on the page",
        )),
        Part::Large(menu(
            "wrapText",
            "Wrap Text",
            Gallery::Wrap,
            "how text flows around the object",
        )),
        Part::Small(
            button(
                "bringForward",
                "Bring Forward",
                word(C::Arrange(Order::Forward)),
                "one layer up",
            )
            .more(Gallery::Menu(Menu::Forward)),
        ),
        Part::Small(
            button(
                "sendBackward",
                "Send Backward",
                word(C::Arrange(Order::Backward)),
                "one layer down",
            )
            .more(Gallery::Menu(Menu::Backward)),
        ),
        Part::Small(button(
            "selectionPane",
            "Selection Pane",
            word(C::SelectionPane),
            "a list of all objects (Alt+F10)",
        )),
        Part::Small(menu("align", "Align", Gallery::Align, "line objects up")),
        Part::Small(menu(
            "group",
            "Group",
            Gallery::Menu(Menu::Group),
            "make one object of several, or take it apart",
        )),
    ];
    if turn {
        parts.push(Part::Small(menu(
            "rotate",
            "Rotate",
            Gallery::Turn,
            "or flip",
        )));
    }
    group("Arrange", parts)
}

/// Height, width and angle, with arrows.
fn size(ctrl: &AppController, turn: bool) -> Vec<Part<'_>> {
    let state = ctrl.selected_object().and_then(|o| ctrl.object_state(o));
    let inches = |side: Option<Twip>| side.map_or_else(|| "-".to_string(), format_inches);
    let modal = WidgetAction::OpenInlineModal;
    let amount = |label, value, kind| {
        Part::Amount(Amount {
            label,
            value,
            up: WidgetAction::ObjectScale(105),
            down: WidgetAction::ObjectScale(95),
            open: modal(kind),
        })
    };
    let height = inches(state.map(|s| s.height));
    let width = inches(state.map(|s| s.width));
    let mut parts = vec![
        Part::Column,
        amount("Height:", height, InlineModalKind::ObjectHeight),
        amount("Width:", width, InlineModalKind::ObjectWidth),
    ];
    if turn {
        let angle = state.map(|s| format!("{:.0}°", s.transform.degrees()));
        parts.push(Part::Amount(Amount {
            label: "Rotation:",
            value: angle.unwrap_or_else(|| "-".to_string()),
            up: WidgetAction::ObjectRotateBy(5),
            down: WidgetAction::ObjectRotateBy(-5),
            open: modal(InlineModalKind::ObjectRotation),
        }));
    }
    parts
}

fn format_object() -> WidgetAction {
    WidgetAction::OpenModalDialog(ModalDialogKind::FormatObject)
}

const EXACT: &str = "Format dialog: exact numbers for all settings";

fn alt_text<'a>() -> Group<'a> {
    let tip = "describe it for people who cannot see it";
    let ask = word(C::Ask(Prompt::AltText));
    group(
        "Accessibility",
        vec![Part::Large(button("altText", "Alt Text", ask, tip))],
    )
}

pub(super) fn picture(ctrl: &AppController) -> Vec<Group<'_>> {
    let delete = || {
        button(
            "deleteComment",
            "Delete",
            WidgetAction::ObjectDelete,
            "the object",
        )
    };
    if ctrl.selected_graphic().is_some() {
        let mut groups = Vec::new();
        if ctrl.selected_chart().is_some() {
            let parts = vec![
                Part::Large(menu(
                    "textFill",
                    "Shape Fill",
                    Gallery::Fill,
                    "the colour behind the chart",
                )),
                Part::Large(menu(
                    "borders",
                    "Shape Outline",
                    Gallery::Outline,
                    "the line around the chart",
                )),
            ];
            groups.push(group("Shape Styles", parts));
        }
        groups.extend(embedded(ctrl));
        groups.push(alt_text());
        groups.push(arrange(false));
        let mut parts = size(ctrl, false);
        parts.push(Part::Small(button(
            "resetGraphic",
            "Reset Size",
            WidgetAction::ObjectReset,
            "",
        )));
        parts.push(Part::Small(delete()));
        groups.push(group("Size", parts).launcher(format_object(), EXACT));
        return groups;
    }
    let mut sizes = vec![Part::Large(
        button(
            "crop",
            "Crop",
            word(C::CropTool),
            "drag the black marks, then press Enter",
        )
        .more(Gallery::CropToShape),
    )];
    sizes.extend(size(ctrl, true));
    sizes.push(Part::Small(delete()));
    vec![
        group(
            "Adjust",
            vec![
                Part::Large(button(
                    "pictureTransparency",
                    "Remove Background",
                    word(C::RemoveBackground),
                    "with lines you draw to say what stays",
                )),
                Part::Large(menu(
                    "pictureCorrections",
                    "Corrections",
                    Gallery::Corrections,
                    "light and sharpness",
                )),
                Part::Large(menu(
                    "pictureColor",
                    "Color",
                    Gallery::PictureColor,
                    "recolour, saturation, tone",
                )),
                Part::Large(menu(
                    "effects",
                    "Artistic Effects",
                    Gallery::Artistic,
                    "make it look drawn, painted or blurred",
                )),
                Part::Large(menu(
                    "pictureTransparency",
                    "Transparency",
                    Gallery::Transparency,
                    "let what is behind shine through",
                )),
                Part::Small(menu(
                    "fitOnePage",
                    "Compress Pictures",
                    Gallery::Compress,
                    "",
                )),
                Part::Small(button(
                    "picture",
                    "Change Picture",
                    word(C::ChangePicture),
                    "keep place and size",
                )),
                Part::Small(
                    button(
                        "resetGraphic",
                        "Reset Picture",
                        word(C::ResetPictureLook),
                        "back to the usual colours",
                    )
                    .more(Gallery::Menu(Menu::ResetPicture)),
                ),
            ],
        ),
        group(
            "Picture Styles",
            vec![
                Part::Large(menu(
                    "pictureStyles",
                    "Picture Styles",
                    Gallery::PictureStyles,
                    "frames and shapes",
                )),
                Part::Small(menu(
                    "borders",
                    "Picture Border",
                    Gallery::Outline,
                    "the line around it",
                )),
                Part::Small(menu(
                    "shapeEffects",
                    "Picture Effects",
                    Gallery::Effects,
                    "shadow, glow and more",
                )),
                Part::Small(menu(
                    "smartArtLayouts",
                    "Picture Layout",
                    Gallery::PictureLayouts,
                    "turn the pictures into a SmartArt graphic",
                )),
            ],
        ),
        alt_text(),
        arrange(true),
        group("Size", sizes).launcher(format_object(), EXACT),
    ]
}

/// What can be done with an embedded file or a line to sign on.
fn embedded(ctrl: &AppController) -> Option<Group<'_>> {
    let run = |command| word(C::Object(command));
    if let Some(object) = ctrl.selected_embedded() {
        let icon = if object.as_icon {
            "Show Content"
        } else {
            "Display as Icon"
        };
        return Some(group(
            "Object",
            vec![
                Part::Large(button(
                    "open",
                    "Open",
                    run(ObjectCommand::Open),
                    "what is in it (or double-click it)",
                )),
                Part::Small(button(
                    "saveAs",
                    "Save As...",
                    run(ObjectCommand::SaveAs),
                    "a file of its own",
                )),
                Part::Small(button(
                    "newWindow",
                    "Other Program...",
                    run(ObjectCommand::OpenElsewhere),
                    "the one your system uses for such files",
                )),
                Part::Small(button("object", icon, run(ObjectCommand::Icon), "")),
            ],
        ));
    }
    let signature = matches!(
        ctrl.selected_graphic(),
        Some(kata_model::Graphic::Signature(_))
    );
    signature.then(|| {
        let sign = button(
            "signature",
            "Sign",
            form(FormKind::Sign),
            "with a certificate (or double-click the line)",
        );
        let tip = "who is to sign";
        let setup = button(
            "properties",
            "Signature Setup",
            form(FormKind::Signature),
            tip,
        );
        group("Signature", vec![Part::Large(sign), Part::Large(setup)])
    })
}

pub(super) fn shape(ctrl: &AppController) -> Vec<Group<'_>> {
    let link = if ctrl.selected_shape().is_some_and(|s| s.next.is_some()) {
        button("textBoxUnlink", "Break Link", word(C::BreakLink), "")
    } else {
        button(
            "textBoxLink",
            "Create Link",
            word(C::LinkTextBox),
            "text that does not fit goes on in another text box",
        )
    };
    let tip = "for the selected text, or all text of the shape";
    let mut sizes = size(ctrl, true);
    sizes.push(Part::Small(button(
        "deleteComment",
        "Delete",
        WidgetAction::ObjectDelete,
        "the shape",
    )));
    vec![
        group(
            "Insert Shapes",
            vec![
                Part::Large(menu("shapes", "Shapes", Gallery::Shapes, "draw another")),
                Part::Small(menu(
                    "transform",
                    "Edit Shape",
                    Gallery::ChangeShape,
                    "another outline",
                )),
                Part::Small(menu(
                    "textBox",
                    "Text Box",
                    Gallery::Menu(Menu::TextBox),
                    "",
                )),
                Part::Small(button(
                    "addText",
                    "Add Text",
                    word(C::AddText),
                    "in the shape",
                )),
            ],
        ),
        group(
            "Shape Styles",
            vec![
                Part::Large(menu(
                    "pictureStyles",
                    "Shape Styles",
                    Gallery::ShapeStyles,
                    "ready-made looks",
                )),
                Part::Small(menu(
                    "shading",
                    "Shape Fill",
                    Gallery::Fill,
                    "colour, gradient or picture",
                )),
                Part::Small(menu(
                    "borders",
                    "Shape Outline",
                    Gallery::Outline,
                    "the line around it",
                )),
                Part::Small(menu(
                    "shapeEffects",
                    "Shape Effects",
                    Gallery::Effects,
                    "shadow, glow and more",
                )),
            ],
        )
        .launcher(format_object(), EXACT),
        group(
            "WordArt Styles",
            vec![
                Part::Large(menu("wordArt", "Quick Styles", Gallery::WordArt, "")),
                Part::Small(menu("textFill", "Text Fill", Gallery::TextFill, tip)),
                Part::Small(menu(
                    "textOutline",
                    "Text Outline",
                    Gallery::TextOutline,
                    tip,
                )),
                Part::Small(menu("effects", "Text Effects", Gallery::TextEffects, tip)),
                Part::Small(menu(
                    "transform",
                    "Transform",
                    Gallery::Transform,
                    "bend the text along a path",
                )),
            ],
        ),
        group(
            "Text",
            vec![
                Part::Small(menu(
                    "textDirection",
                    "Text Direction",
                    Gallery::TextDirection,
                    "",
                )),
                Part::Small(menu(
                    "alignText",
                    "Align Text",
                    Gallery::AlignText,
                    "at the top, in the middle or at the bottom",
                )),
                Part::Small(link),
            ],
        ),
        alt_text(),
        arrange(true),
        group("Size", sizes).launcher(format_object(), EXACT),
    ]
}

pub(super) fn chart<'a>() -> Vec<Group<'a>> {
    vec![
        group(
            "Chart Layouts",
            vec![
                Part::Large(menu(
                    "smartArtLayouts",
                    "Quick Layout",
                    Gallery::ChartLayouts,
                    "title, legend and labels in one step",
                )),
                Part::Small(menu("chartTitle", "Chart Title", Gallery::ChartTitle, "")),
                Part::Small(menu(
                    "textOutline",
                    "Axis Titles",
                    Gallery::ChartAxisTitles,
                    "what the axes stand for",
                )),
                Part::Small(menu(
                    "legend",
                    "Legend",
                    Gallery::ChartLegend,
                    "which colour means what",
                )),
                Part::Small(menu(
                    "dataLabels",
                    "Data Labels",
                    Gallery::ChartLabels,
                    "the numbers next to the columns or slices",
                )),
                Part::Small(menu("ruler", "Axes", Gallery::ChartAxes, "")),
                Part::Small(menu("gridlines", "Gridlines", Gallery::ChartGridlines, "")),
            ],
        )
        .launcher(
            form(FormKind::ChartOptions),
            "Format Chart: texts, axes, labels and colours in one dialog",
        ),
        group(
            "Chart Styles",
            vec![
                Part::Large(menu("colors", "Change Colors", Gallery::ChartColors, "")),
                Part::Large(menu(
                    "pictureStyles",
                    "Chart Styles",
                    Gallery::ChartStyles,
                    "backgrounds and widths that go together",
                )),
            ],
        ),
        group(
            "Data",
            vec![
                Part::Large(button(
                    "replay",
                    "Switch Row/Column",
                    word(C::Chart(ChartCommand::SwitchTable)),
                    "series become labels and labels become series",
                )),
                Part::Large(button(
                    "chartData",
                    "Edit Data",
                    form(FormKind::ChartData),
                    "the numbers in a table (or double-click the chart)",
                )),
            ],
        ),
        group(
            "Type",
            vec![Part::Large(button(
                "changeChartType",
                "Change Chart Type",
                form(FormKind::ChartType),
                "",
            ))],
        ),
    ]
}

/// Shown while the background of a picture is chosen.
pub(super) fn background<'a>(ctrl: &AppController) -> Vec<Group<'a>> {
    let run = |command| word(C::Background(command));
    let keep = ctrl.background.as_ref().is_none_or(|t| t.keep);
    vec![
        group(
            "Refine",
            vec![
                Part::Large(
                    button(
                        "markKeep",
                        "Mark Areas to Keep",
                        run(BackgroundCommand::MarkKeep),
                        "draw lines over what should stay",
                    )
                    .on(keep),
                ),
                Part::Large(
                    button(
                        "markRemove",
                        "Mark Areas to Remove",
                        run(BackgroundCommand::MarkRemove),
                        "draw lines over what should go",
                    )
                    .on(!keep),
                ),
                Part::Large(button(
                    "clear",
                    "Delete Marks",
                    run(BackgroundCommand::DeleteMarks),
                    "Ctrl+Z takes back the last one only",
                )),
            ],
        ),
        group(
            "Close",
            vec![
                Part::Large(button(
                    "close",
                    "Discard All Changes",
                    run(BackgroundCommand::Discard),
                    "the whole picture is shown again",
                )),
                Part::Large(button(
                    "accept",
                    "Keep Changes",
                    run(BackgroundCommand::Keep),
                    "or press Enter",
                )),
            ],
        ),
    ]
}

pub(super) fn smart_art<'a>() -> Vec<Group<'a>> {
    let run = |command| word(C::Diagram(command));
    vec![
        group(
            "Create Graphic",
            vec![
                Part::Large(
                    button(
                        "addShape",
                        "Add Shape",
                        run(DiagramCommand::Add(AddPlace::After)),
                        "after the chosen one",
                    )
                    .more(Gallery::DiagramAdd),
                ),
                Part::Small(button(
                    "textPane",
                    "Text Pane",
                    form(FormKind::DiagramText),
                    "the text of all shapes (or double-click a shape)",
                )),
                Part::Small(button(
                    "promote",
                    "Promote",
                    run(DiagramCommand::Promote),
                    "one level out",
                )),
                Part::Small(button(
                    "demote",
                    "Demote",
                    run(DiagramCommand::Demote),
                    "one level in",
                )),
                Part::Small(button(
                    "outlineUp",
                    "Move Up",
                    run(DiagramCommand::Up),
                    "before the shape in front of it",
                )),
                Part::Small(button(
                    "outlineDown",
                    "Move Down",
                    run(DiagramCommand::Down),
                    "after the shape behind it",
                )),
                Part::Small(button(
                    "textRtl",
                    "Right to Left",
                    run(DiagramCommand::TurnAround),
                    "turn the order of the shapes around",
                )),
                Part::Small(button(
                    "picture",
                    "Shape Picture",
                    run(DiagramCommand::Picture),
                    "for the chosen shape, in layouts with pictures",
                )),
            ],
        ),
        group(
            "Layouts",
            vec![Part::Large(menu(
                "smartArtLayouts",
                "Layouts",
                Gallery::DiagramLayouts,
                "the same text in another way",
            ))],
        ),
        group(
            "SmartArt Styles",
            vec![
                Part::Large(menu(
                    "smartArtColors",
                    "Change Colors",
                    Gallery::DiagramColors,
                    "",
                )),
                Part::Large(menu(
                    "pictureStyles",
                    "SmartArt Styles",
                    Gallery::DiagramStyles,
                    "how shapes are filled and outlined",
                )),
            ],
        ),
        group(
            "Reset",
            vec![Part::Large(button(
                "resetGraphic",
                "Reset Graphic",
                run(DiagramCommand::Reset),
                "back to the usual colours and style",
            ))],
        ),
    ]
}
