//! Galleries: menus whose entries show what they do, such as shapes, styles, colours and effects.

pub mod menus;

use kata_layout::objects::{picture_commands, shape_commands};
use kata_layout::word_art::WARPS;
use kata_layout::{DrawCommand, Paint as PagePaint, PathOp, PathStroke};
use kata_model::graphic::{Ink, InkPen, InkPoint, InkStroke, PenTip};
use kata_model::shape::{
    ArrowHead, ArtisticEffect, BevelKind, Dash, Effects, Fill, Geometry, Glow, Gradient,
    GradientKind, GradientStop, Line, PictureFormat, Recolor, Reflection, Shadow, Shape, Solid,
    Tone,
};
use kata_model::typography as names;
use kata_model::{ColorValue, ImageCrop, TextEffects, ThemeColorSlot};
use kata_primitives::{Color, Emu, RectTwip, Twip};
use kata_render::UiDrawCmd;

use crate::colors::ColorFor;
use crate::commands::WordCommand;
use crate::controller::AppController;
use crate::equation::{EQUATIONS, Structures, picture};
use crate::forms::FormKind;
use crate::ink_edit::{Eraser, InkCommand};
use crate::object_change::{Change, EffectChange, LineChange};
use crate::overlays::ModalDialogKind;
use crate::paint::Paint;
use crate::popups::{PopupList, draw_scroll_mark};
use crate::shape_edit::{Drawing, new_shape};
use crate::widgets::{UiRect, WidgetAction};
use crate::workspace::WindowCommand;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Gallery {
    /// A plain list of names
    Menu(menus::Menu),
    ShowMarkup,
    Accept,
    Reject,
    Compare,
    Protect,
    Shapes,
    Screenshot,
    ChangeShape,
    Icons,
    WordArt,
    ShapeStyles,
    Fill,
    Outline,
    Effects,
    TextFill,
    TextOutline,
    TextEffects,
    Transform,
    Position,
    Wrap,
    Arrange,
    Turn,
    TextDirection,
    AlignText,
    Align,
    PictureStyles,
    CropToShape,
    Corrections,
    PictureColor,
    Artistic,
    Transparency,
    Compress,
    Underlines,
    Bullets,
    Numbers,
    Multilevel,
    Styles,
    StyleSets,
    Themes,
    ThemeColors,
    ThemeFonts,
    Spacing,
    CoverPages,
    Papers,
    UndoList,
    TableStyles,
    CellBorders,
    CellShading,
    QuickTables,
    PenStyle,
    PenWidth,
    PenColor,
    SelectInTable,
    DeleteInTable,
    AutoFit,
    Equations,
    MathSymbols,
    Structure(Structures),
    ConvertEquation,
    EquationPlace,
    TablesOfContents,
    ContentsLevel,
    Citations,
    CitationStyles,
    Bibliographies,
    QuickParts,
    AutoText,
    Properties,
    OutlineLevel,
    OutlineShow,
    StartMerge,
    Recipients,
    MergeFields,
    MergeRules,
    FinishMerge,
    ChartTitle,
    ChartAxisTitles,
    ChartAxes,
    ChartGridlines,
    ChartLegend,
    ChartLabels,
    ChartStyles,
    ChartColors,
    ChartLayouts,
    DiagramAdd,
    /// Files of other programs
    Objects,
    /// Colour and width of the chosen pen
    PenOptions,
    AddPen,
    Eraser,
    Windows,
    MoreTabs,
    FontColor,
    HighlightColor,
    /// Behind words or paragraphs
    Shading,
    UnderlineColor,
    PageColor,
    /// The window to put this one next to
    Beside,
    DiagramLayouts,
    DiagramColors,
    DiagramStyles,
    /// Turns pictures into `SmartArt`.
    PictureLayouts,
}

/// A line of text in a look of its own.
struct Writing {
    at: (f32, f32),
    size: f32,
    font: kata_layout::FontId,
    color: Color,
    text: String,
}

enum Look {
    /// Text, bars of colour and lines, from the top left corner of the cell.
    Page(Vec<Writing>, Vec<(UiRect, Color)>),
    /// Drawn in a cell of the size of the gallery.
    Drawing(Vec<DrawCommand>),
    Color(Color),
    /// An icon and the name
    Icon(&'static str),
    /// Only its name.
    Text,
}

struct Item {
    label: String,
    look: Look,
    action: WidgetAction,
}

struct Section {
    title: &'static str,
    /// Size of a cell.
    cell: (f32, f32),
    per_row: usize,
    items: Vec<Item>,
}

struct Content {
    title: &'static str,
    width: f32,
    sections: Vec<Section>,
}

/// What the entries of the open menu are called: many of them only show a picture.
pub(crate) fn entry_names(ctrl: &AppController) -> Vec<(WidgetAction, String)> {
    let Some(crate::widgets::ActivePopover::Gallery(gallery)) = ctrl.active_popover else {
        return Vec::new();
    };
    let items = content(ctrl, gallery).sections.into_iter();
    let items = items.flat_map(|section| section.items);
    items.map(|item| (item.action, item.label)).collect()
}

/// What a row of the list on the screen holds.
enum Row<'a> {
    Title(&'static str),
    Cells(&'a Section, &'a [Item]),
}

impl Row<'_> {
    fn height(&self) -> f32 {
        match self {
            Self::Title(_) => 22.0,
            Self::Cells(section, _) => section.cell.1 + 2.0,
        }
    }
}

const LIST_HEIGHT: f32 = 420.0;
const PX: f32 = 15.0;

pub(crate) const SHAPE_GROUPS: [(&str, &[&str]); 7] = [
    (
        "Lines",
        &[
            "line",
            "arrow",
            "doubleArrow",
            "bentConnector3",
            "bentArrowConnector",
            "curvedConnector3",
            "curvedArrowConnector",
        ],
    ),
    (
        "Rectangles",
        &[
            "rect",
            "roundRect",
            "snip1Rect",
            "snip2SameRect",
            "snip2DiagRect",
            "snipRoundRect",
            "round1Rect",
            "round2SameRect",
            "round2DiagRect",
        ],
    ),
    (
        "Basic Shapes",
        &[
            "ellipse",
            "triangle",
            "rtTriangle",
            "parallelogram",
            "trapezoid",
            "diamond",
            "pentagon",
            "hexagon",
            "heptagon",
            "octagon",
            "decagon",
            "dodecagon",
            "pie",
            "chord",
            "teardrop",
            "frame",
            "halfFrame",
            "corner",
            "diagStripe",
            "plus",
            "plaque",
            "can",
            "cube",
            "bevel",
            "donut",
            "noSmoking",
            "blockArc",
            "foldedCorner",
            "smileyFace",
            "heart",
            "lightningBolt",
            "sun",
            "moon",
            "cloud",
            "arc",
            "bracketPair",
            "bracePair",
            "leftBracket",
            "rightBracket",
            "leftBrace",
            "rightBrace",
        ],
    ),
    (
        "Block Arrows",
        &[
            "rightArrow",
            "leftArrow",
            "upArrow",
            "downArrow",
            "leftRightArrow",
            "upDownArrow",
            "quadArrow",
            "leftRightUpArrow",
            "bentArrow",
            "uturnArrow",
            "leftUpArrow",
            "bentUpArrow",
            "curvedRightArrow",
            "curvedLeftArrow",
            "curvedUpArrow",
            "curvedDownArrow",
            "stripedRightArrow",
            "notchedRightArrow",
            "homePlate",
            "chevron",
            "rightArrowCallout",
            "downArrowCallout",
            "leftArrowCallout",
            "upArrowCallout",
            "leftRightArrowCallout",
            "quadArrowCallout",
            "circularArrow",
        ],
    ),
    (
        "Equation Shapes",
        &[
            "mathPlus",
            "mathMinus",
            "mathMultiply",
            "mathDivide",
            "mathEqual",
            "mathNotEqual",
        ],
    ),
    (
        "Flowchart",
        &[
            "flowChartProcess",
            "flowChartAlternateProcess",
            "flowChartDecision",
            "flowChartInputOutput",
            "flowChartPredefinedProcess",
            "flowChartInternalStorage",
            "flowChartDocument",
            "flowChartMultidocument",
            "flowChartTerminator",
            "flowChartPreparation",
            "flowChartManualInput",
            "flowChartManualOperation",
            "flowChartConnector",
            "flowChartOffpageConnector",
            "flowChartPunchedCard",
            "flowChartPunchedTape",
            "flowChartSummingJunction",
            "flowChartOr",
            "flowChartCollate",
            "flowChartSort",
            "flowChartExtract",
            "flowChartMerge",
            "flowChartOnlineStorage",
            "flowChartDelay",
            "flowChartMagneticTape",
            "flowChartMagneticDisk",
            "flowChartMagneticDrum",
            "flowChartDisplay",
        ],
    ),
    (
        "Stars, Banners and Callouts",
        &[
            "irregularSeal1",
            "irregularSeal2",
            "star4",
            "star5",
            "star6",
            "star7",
            "star8",
            "star10",
            "star12",
            "star16",
            "star24",
            "star32",
            "ribbon2",
            "ribbon",
            "ellipseRibbon2",
            "ellipseRibbon",
            "verticalScroll",
            "horizontalScroll",
            "wave",
            "doubleWave",
            "wedgeRectCallout",
            "wedgeRoundRectCallout",
            "wedgeEllipseCallout",
            "cloudCallout",
            "borderCallout1",
            "borderCallout2",
            "borderCallout3",
            "accentCallout1",
            "accentCallout2",
            "callout1",
            "callout2",
            "accentBorderCallout1",
            "accentBorderCallout2",
        ],
    ),
];

/// The name Word shows for a shape.
pub(crate) fn shape_title(name: &str) -> String {
    let known = match name {
        "line" => "Line",
        "arrow" => "Line Arrow",
        "doubleArrow" => "Line Arrow: Double",
        "bentConnector3" => "Connector: Elbow",
        "bentArrowConnector" => "Connector: Elbow Arrow",
        "curvedConnector3" => "Connector: Curved",
        "curvedArrowConnector" => "Connector: Curved Arrow",
        "rect" => "Rectangle",
        "roundRect" => "Rectangle: Rounded Corners",
        "snip1Rect" => "Rectangle: Single Corner Snipped",
        "snip2SameRect" => "Rectangle: Top Corners Snipped",
        "snip2DiagRect" => "Rectangle: Diagonal Corners Snipped",
        "snipRoundRect" => "Rectangle: Top Corners, One Rounded and One Snipped",
        "round1Rect" => "Rectangle: Single Corner Rounded",
        "round2SameRect" => "Rectangle: Top Corners Rounded",
        "round2DiagRect" => "Rectangle: Diagonal Corners Rounded",
        "ellipse" => "Oval",
        "triangle" => "Isosceles Triangle",
        "rtTriangle" => "Right Triangle",
        "plus" => "Cross",
        "can" => "Cylinder",
        "corner" => "L-Shape",
        "diagStripe" => "Diagonal Stripe",
        "pie" => "Partial Circle",
        "donut" => "Circle: Hollow",
        "noSmoking" => "\"Not Allowed\" Symbol",
        "foldedCorner" => "Rectangle: Folded Corner",
        "bracketPair" => "Double Bracket",
        "bracePair" => "Double Brace",
        "homePlate" => "Arrow: Pentagon",
        "irregularSeal1" => "Explosion: 8 Points",
        "irregularSeal2" => "Explosion: 14 Points",
        "wedgeRectCallout" => "Speech Bubble: Rectangle",
        "wedgeRoundRectCallout" => "Speech Bubble: Rectangle with Corners Rounded",
        "wedgeEllipseCallout" => "Speech Bubble: Oval",
        "cloudCallout" => "Thought Bubble: Cloud",
        "mathPlus" => "Plus Sign",
        "mathMinus" => "Minus Sign",
        "mathMultiply" => "Multiplication Sign",
        "mathDivide" => "Division Sign",
        "mathEqual" => "Equals",
        "mathNotEqual" => "Not Equal",
        "ribbon2" => "Ribbon: Tilted Up",
        "ribbon" => "Ribbon: Tilted Down",
        "ellipseRibbon2" => "Ribbon: Curved and Tilted Up",
        "ellipseRibbon" => "Ribbon: Curved and Tilted Down",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_string();
    }
    let (prefix, rest) = match name.strip_prefix("flowChart") {
        Some(rest) => ("Flowchart: ", rest),
        None => ("", name),
    };
    let mut out = String::from(prefix);
    let mut last = ' ';
    for (n, c) in rest.chars().enumerate() {
        let new_word = c.is_uppercase() || (c.is_ascii_digit() && !last.is_ascii_digit());
        if n > 0 && new_word {
            out.push(' ');
        }
        if n == 0 {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
        last = c;
    }
    out
}

/// Entries of the gallery that are a preset with arrow heads.
pub(crate) fn shape_by_name(name: &str) -> Shape {
    let (preset, start, end) = match name {
        "arrow" => ("line", false, true),
        "doubleArrow" => ("line", true, true),
        "bentArrowConnector" => ("bentConnector3", false, true),
        "curvedArrowConnector" => ("curvedConnector3", false, true),
        other => (other, false, false),
    };
    let mut shape = new_shape(preset);
    if let Some(line) = &mut shape.line {
        for (on, line_end) in [(start, &mut line.start), (end, &mut line.end)] {
            if on {
                line_end.head = ArrowHead::Triangle;
            }
        }
    }
    shape
}

fn frame(cell: (f32, f32), margin: f32) -> RectTwip {
    let t = |px: f32| Twip((px * PX) as i32);
    RectTwip::new(
        t(margin),
        t(margin),
        t(cell.0 - margin * 2.0),
        t(cell.1 - margin * 2.0),
    )
}

fn accents() -> [ThemeColorSlot; 7] {
    use ThemeColorSlot as S;
    [
        S::Dark1,
        S::Accent1,
        S::Accent2,
        S::Accent3,
        S::Accent4,
        S::Accent5,
        S::Accent6,
    ]
}

fn slot_name(slot: ThemeColorSlot) -> &'static str {
    use ThemeColorSlot as S;
    match slot {
        S::Dark1 => "Black",
        S::Light1 => "White",
        S::Dark2 => "Dark Gray",
        S::Light2 => "Light Gray",
        S::Accent1 => "Accent 1",
        S::Accent2 => "Accent 2",
        S::Accent3 => "Accent 3",
        S::Accent4 => "Accent 4",
        S::Accent5 => "Accent 5",
        S::Accent6 => "Accent 6",
        S::Hyperlink => "Hyperlink",
        S::FollowedHyperlink => "Followed Hyperlink",
    }
}

pub(crate) fn theme_color(slot: ThemeColorSlot, tint: Option<u8>, shade: Option<u8>) -> ColorValue {
    ColorValue::Theme { slot, tint, shade }
}

fn lighter(slot: ThemeColorSlot) -> Tone {
    Tone::solid(theme_color(slot, Some(0x40), None))
}

fn darker(slot: ThemeColorSlot) -> Tone {
    Tone::solid(theme_color(slot, None, Some(0x99)))
}

/// Two shades of a colour from top to bottom.
pub(crate) fn two_shades(from: Tone, to: Tone, kind: GradientKind) -> Fill {
    Fill::Gradient(Gradient {
        stops: vec![
            GradientStop { at: 0, tone: from },
            GradientStop { at: 1000, tone: to },
        ],
        kind,
    })
}

const DOWN: i32 = 90 * 60_000;

/// A fill, a line and effects that go together, and the colour of the text on it.
pub(crate) struct ShapeStyle {
    pub name: String,
    pub fill: Fill,
    pub line: Option<Line>,
    pub effects: Effects,
    pub text: ThemeColorSlot,
}

/// Seven colours in six ways, as in Word.
pub(crate) fn shape_styles() -> Vec<ShapeStyle> {
    let mut out = Vec::new();
    for (row, kind) in [
        "Colored Outline",
        "Colored Fill",
        "Light Fill, Colored Outline",
        "Subtle Effect",
        "Moderate Effect",
        "Intense Effect",
    ]
    .into_iter()
    .enumerate()
    {
        for slot in accents() {
            let tone = Tone::theme(slot);
            let down = GradientKind::Linear { angle: DOWN };
            let white = Tone::theme(ThemeColorSlot::Light1);
            let (dark, light) = (ThemeColorSlot::Dark1, ThemeColorSlot::Light1);
            let (fill, line, text) = match row {
                0 => (Fill::Solid(white), Some(Line::new(tone, 1.0)), dark),
                1 => (Fill::Solid(tone), Some(Line::new(darker(slot), 1.0)), light),
                2 => (Fill::Solid(lighter(slot)), Some(Line::new(tone, 1.0)), dark),
                3 => {
                    let to = Tone::solid(theme_color(slot, Some(0x66), None));
                    let fill = two_shades(lighter(slot), to, down);
                    (fill, Some(Line::new(tone, 0.5)), dark)
                }
                4 => {
                    let from = Tone::solid(theme_color(slot, Some(0xCC), None));
                    (two_shades(from, tone, down), None, light)
                }
                _ => (two_shades(tone, darker(slot), down), None, light),
            };
            let mut effects = Effects::default();
            if row == 5 {
                effects.shadow = Some(outer_shadow(3.0, 4.0, 90, 400));
            }
            out.push(ShapeStyle {
                name: format!("{kind} - {}", slot_name(slot)),
                fill,
                line,
                effects,
                text,
            });
        }
    }
    out
}

fn points(v: f64) -> Emu {
    Emu((v * Emu::PER_PT as f64) as i64)
}

pub(crate) fn outer_shadow(distance: f64, blur: f64, angle: i32, opacity: u16) -> Shadow {
    Shadow {
        tone: Tone {
            color: ColorValue::Rgb(Color::BLACK),
            opacity,
        },
        blur: points(blur),
        distance: points(distance),
        angle: angle * 60_000,
        scale: 1000,
        inner: false,
    }
}

const DIRECTIONS: [(&str, i32); 8] = [
    ("Bottom Right", 45),
    ("Bottom", 90),
    ("Bottom Left", 135),
    ("Right", 0),
    ("Left", 180),
    ("Top Right", 315),
    ("Top", 270),
    ("Top Left", 225),
];

fn shadows() -> Vec<(String, Shadow)> {
    let mut out = Vec::new();
    for (name, angle) in DIRECTIONS {
        out.push((
            format!("Outer: Offset {name}"),
            outer_shadow(3.0, 4.0, angle, 400),
        ));
    }
    out.push(("Outer: Center".to_string(), {
        let mut shadow = outer_shadow(0.0, 5.0, 0, 400);
        shadow.scale = 1020;
        shadow
    }));
    for (name, angle) in [("Top Left", 225), ("Bottom Right", 45), ("Center", 0)] {
        let distance = if name == "Center" { 0.0 } else { 4.0 };
        let mut shadow = outer_shadow(distance, 5.0, angle, 500);
        shadow.inner = true;
        out.push((format!("Inner: {name}"), shadow));
    }
    out
}

fn reflections() -> [(&'static str, Reflection); 6] {
    let new = |size, distance| Reflection {
        opacity: 500,
        size,
        distance: points(distance),
    };
    [
        ("Tight Reflection: Touching", new(350, 0.0)),
        ("Half Reflection: Touching", new(550, 0.0)),
        ("Full Reflection: Touching", new(900, 0.0)),
        ("Tight Reflection: 4 pt offset", new(350, 4.0)),
        ("Half Reflection: 4 pt offset", new(550, 4.0)),
        ("Full Reflection: 8 pt offset", new(900, 8.0)),
    ]
}

/// Ready-made `WordArt`: name, look and plain colour of the letters.
pub(crate) fn word_art_styles() -> Vec<(String, TextEffects, ColorValue)> {
    use ThemeColorSlot as S;
    let color = |slot| theme_color(slot, None, None);
    let mut out = Vec::new();
    for (name, slot) in [
        ("Black", S::Dark1),
        ("Blue", S::Accent1),
        ("Orange", S::Accent2),
    ] {
        let effects = Effects {
            shadow: Some(outer_shadow(3.0, 3.0, 45, 400)),
            ..Effects::default()
        };
        out.push((
            format!("Fill: {name}; Shadow"),
            TextEffects {
                effects,
                ..TextEffects::default()
            },
            color(slot),
        ));
    }
    for (name, slot) in [
        ("Gray", S::Accent3),
        ("Gold", S::Accent4),
        ("Blue", S::Accent1),
    ] {
        let fill = two_shades(
            Tone::solid(theme_color(slot, Some(0x99), None)),
            darker(slot),
            GradientKind::Linear { angle: DOWN },
        );
        out.push((
            format!("Gradient Fill: {name}; Reflection"),
            TextEffects {
                fill: Some(fill),
                effects: Effects {
                    reflection: Some(Reflection {
                        opacity: 400,
                        size: 550,
                        distance: Emu(0),
                    }),
                    ..Effects::default()
                },
                ..TextEffects::default()
            },
            color(slot),
        ));
    }
    for (name, slot) in [
        ("Blue", S::Accent1),
        ("Orange", S::Accent2),
        ("Green", S::Accent6),
    ] {
        let art = TextEffects {
            fill: Some(Fill::Solid(Tone::theme(S::Light1))),
            line: Some(Line::new(Tone::theme(slot), 1.0)),
            effects: Effects::default(),
        };
        out.push((format!("Fill: White; Outline: {name}"), art, color(slot)));
    }
    for (name, slot) in [
        ("Blue", S::Accent5),
        ("Orange", S::Accent2),
        ("Gold", S::Accent4),
    ] {
        let art = TextEffects {
            fill: Some(Fill::Solid(Tone::theme(slot))),
            line: Some(Line::new(Tone::theme(S::Light1), 0.75)),
            effects: Effects {
                glow: Some(Glow {
                    tone: Tone {
                        color: color(slot),
                        opacity: 400,
                    },
                    radius: points(5.0),
                }),
                ..Effects::default()
            },
        };
        out.push((
            format!("Fill: {name}; Outline: White; Glow"),
            art,
            color(slot),
        ));
    }
    for (name, slot) in [
        ("Black", S::Dark1),
        ("Blue", S::Accent1),
        ("Gray", S::Accent3),
    ] {
        let hard = Shadow {
            tone: lighter(slot),
            ..outer_shadow(3.0, 0.0, 45, 1000)
        };
        let art = TextEffects {
            fill: Some(Fill::Solid(Tone::theme(slot))),
            line: Some(Line::new(Tone::theme(S::Light1), 0.5)),
            effects: Effects {
                shadow: Some(hard),
                ..Effects::default()
            },
        };
        out.push((format!("Fill: {name}; Hard Shadow"), art, color(slot)));
    }
    out
}

/// Ready-made looks for pictures.
pub(crate) fn picture_styles() -> Vec<(&'static str, PictureFormat)> {
    let white = || Tone::theme(ThemeColorSlot::Light1);
    let black = || Tone::theme(ThemeColorSlot::Dark1);
    let shadow = |distance, blur, angle| Effects {
        shadow: Some(outer_shadow(distance, blur, angle, 400)),
        ..Effects::default()
    };
    let new = |geometry: &str, line: Option<Line>, effects: Effects| PictureFormat {
        geometry: Geometry::preset(geometry),
        line,
        effects,
        ..PictureFormat::default()
    };
    let none = Effects::default;
    vec![
        ("No Style", PictureFormat::default()),
        (
            "Simple Frame, White",
            new("rect", Some(Line::new(white(), 7.0)), shadow(1.0, 6.0, 90)),
        ),
        (
            "Drop Shadow Rectangle",
            new("rect", None, shadow(6.0, 8.0, 45)),
        ),
        (
            "Reflected Rounded Rectangle",
            new(
                "roundRect",
                None,
                Effects {
                    reflection: Some(Reflection {
                        opacity: 400,
                        size: 300,
                        distance: points(1.0),
                    }),
                    ..none()
                },
            ),
        ),
        (
            "Soft Edge Rectangle",
            new(
                "rect",
                None,
                Effects {
                    soft_edge: Some(points(8.0)),
                    ..none()
                },
            ),
        ),
        (
            "Thick Matte, Black",
            new("rect", Some(Line::new(black(), 12.0)), shadow(3.0, 6.0, 90)),
        ),
        (
            "Simple Frame, Black",
            new("rect", Some(Line::new(black(), 5.0)), none()),
        ),
        (
            "Thin Frame, Black",
            new("rect", Some(Line::new(black(), 1.5)), none()),
        ),
        (
            "Center Shadow Rectangle",
            new("rect", None, shadow(0.0, 14.0, 0)),
        ),
        ("Rounded Rectangle", new("roundRect", None, none())),
        (
            "Rounded Frame, White",
            new(
                "roundRect",
                Some(Line::new(white(), 5.0)),
                shadow(2.0, 6.0, 90),
            ),
        ),
        ("Oval", new("ellipse", None, none())),
        (
            "Black Oval Frame",
            new("ellipse", Some(Line::new(black(), 5.0)), none()),
        ),
        (
            "Soft Edge Oval",
            new(
                "ellipse",
                None,
                Effects {
                    soft_edge: Some(points(10.0)),
                    ..none()
                },
            ),
        ),
        (
            "Snip Diagonal Corner, White",
            new(
                "snip2DiagRect",
                Some(Line::new(white(), 5.0)),
                shadow(2.0, 6.0, 90),
            ),
        ),
        (
            "Glow Rectangle",
            new(
                "rect",
                None,
                Effects {
                    glow: Some(Glow {
                        tone: Tone {
                            color: theme_color(ThemeColorSlot::Accent1, None, None),
                            opacity: 500,
                        },
                        radius: points(8.0),
                    }),
                    ..none()
                },
            ),
        ),
    ]
}

/// What is on the page while something is being drawn.
/// A small picture of a line drawn by hand.
fn outline_look(ctrl: &AppController, what: Drawing) -> Look {
    let way: &[(f64, f64)] = match what {
        Drawing::Curve => &[(80., 320.), (150., 120.), (250., 300.), (360., 100.)],
        Drawing::Freeform => &[
            (80., 320.),
            (120., 110.),
            (240., 200.),
            (350., 90.),
            (350., 320.),
        ],
        _ => &[
            (70., 300.),
            (130., 100.),
            (170., 290.),
            (220., 110.),
            (260., 300.),
            (310., 130.),
            (370., 260.),
        ],
    };
    let (mut shape, rect) = crate::freehand::outline_shape(what, way, false);
    if let Some(line) = &mut shape.line {
        line.tone = Tone::solid(ColorValue::Rgb(Color::rgb(0x44, 0x60, 0x88)));
        line.width = points(0.75);
    }
    Look::Drawing(shape_commands(&ctrl.doc, &shape, rect))
}

pub(crate) fn drawn_preview(
    ctrl: &AppController,
    what: Drawing,
    rect: RectTwip,
    flip_h: bool,
    flip_v: bool,
) -> Vec<DrawCommand> {
    let mut shape = match what {
        Drawing::Shape(name) => shape_by_name(name),
        _ => Shape {
            fill: Fill::None,
            line: Some(Line::new(Tone::theme(ThemeColorSlot::Accent1), 1.0)),
            ..Shape::default()
        },
    };
    if shape.geometry.is_line() {
        shape.transform.flip_h = flip_h;
        shape.transform.flip_v = flip_v;
    }
    shape_commands(&ctrl.doc, &shape, rect)
}

/// Three letters with effects.
fn letters(ctrl: &AppController, art: &TextEffects, color: &ColorValue, cell: (f32, f32)) -> Look {
    let color = color.resolve(&ctrl.doc.theme, Color::BLACK);
    let rect = frame(cell, 4.0);
    Look::Drawing(kata_layout::word_art::sample(
        &ctrl.doc.theme,
        ctrl.fonts(),
        "A",
        art,
        color,
        rect,
    ))
}

fn item(label: impl Into<String>, look: Look, change: Change) -> Item {
    Item {
        label: label.into(),
        look,
        action: WidgetAction::Change(Box::new(change)),
    }
}

fn command(label: &str, command: WordCommand) -> Item {
    Item {
        label: label.to_string(),
        look: Look::Text,
        action: WidgetAction::Word(command),
    }
}

/// Widths and colours for the chosen pen.
fn pen_gallery(ctrl: &AppController) -> Content {
    let run = |command| WidgetAction::Word(WordCommand::Ink(command));
    let pen = ctrl.chosen_pen().unwrap_or(InkPen::usual()[0]);
    let cell = (38.0, 40.0);
    let widths = pen.tip.widths().iter().map(|points| {
        let own = InkPen::new(pen.tip, pen.color, *points);
        let point = |x: i32, y: i32| InkPoint {
            x,
            y,
            force: kata_model::graphic::USUAL_FORCE,
        };
        let points_of = [
            point(0, 500),
            point(150, 100),
            point(300, 450),
            point(450, 0),
        ];
        let ink = Ink::new(vec![InkStroke {
            pen: own,
            points: points_of.into(),
        }]);
        Item {
            label: format!("{points} pt"),
            look: Look::Drawing(kata_layout::graphic::ink_commands(
                &ink,
                frame(cell, 3.0),
                None,
            )),
            action: run(InkCommand::Width(own.width)),
        }
    });
    let bright = [
        ("Black", 0x0000_0000),
        ("Gray", 0x007F_7F7F),
        ("Dark Red", 0x00A6_1C3C),
        ("Red", 0x00E7_1224),
        ("Orange", 0x00F6_630D),
        ("Gold", 0x00FF_C114),
        ("Yellow", 0x00FF_F200),
        ("Light Green", 0x0066_CC00),
        ("Green", 0x0000_8C3A),
        ("Turquoise", 0x0000_A0D7),
        ("Blue", 0x0000_4F8B),
        ("Dark Blue", 0x0018_1C57),
        ("Purple", 0x005B_2D90),
        ("Pink", 0x00E3_008C),
        ("Brown", 0x0084_5332),
        ("White", 0x00FF_FFFF),
    ];
    let colors = bright.map(|(name, code): (&str, u32)| {
        let [_, r, g, b] = code.to_be_bytes();
        let color = Color::rgb(r, g, b);
        Item {
            label: name.into(),
            look: Look::Color(color),
            action: run(InkCommand::Color(color)),
        }
    });
    Content {
        title: pen.tip.name(),
        width: 252.0,
        sections: vec![
            Section {
                title: "Thickness",
                cell,
                per_row: 6,
                items: widths.collect(),
            },
            Section {
                title: "Colors",
                cell: (28.0, 24.0),
                per_row: 8,
                items: colors.into(),
            },
            list(
                "Pen",
                vec![word("Delete Pen", WordCommand::Ink(InkCommand::Remove))],
            ),
        ],
    }
}

/// The menu of a colour: none, the theme, ten that never change, the last ones and more.
fn color_sections(ctrl: &AppController, what: ColorFor, none: &'static str) -> Vec<Section> {
    let cell = |name: String, color: ColorValue| {
        let look = Look::Color(color.resolve(&ctrl.doc.theme, Color::BLACK));
        item(name, look, Change::Color(what, Some(Tone::solid(color))))
    };
    let cells = |title, items| Section {
        title,
        cell: (24.0, 22.0),
        per_row: 10,
        items,
    };
    let theme = crate::colors::theme_colors().into_iter();
    let standard = crate::colors::STANDARD.into_iter();
    let mut out = vec![
        list("", vec![item(none, Look::Text, Change::Color(what, None))]),
        cells("Theme Colors", theme.map(|(n, c)| cell(n, c)).collect()),
        cells(
            "Standard Colors",
            standard
                .map(|(n, c)| cell(n.to_string(), ColorValue::Rgb(c)))
                .collect(),
        ),
    ];
    let recent = &ctrl.settings.colors.recent;
    if !recent.is_empty() {
        let own = recent.iter();
        out.push(cells(
            "Recent Colors",
            own.map(|c| cell(crate::colors::hex(*c), ColorValue::Rgb(*c)))
                .collect(),
        ));
    }
    let more = WordCommand::Form(FormKind::Colors(what));
    out.push(list("", vec![command("More Colors...", more)]));
    out
}

fn color_menu(title: &'static str, sections: Vec<Section>) -> Content {
    Content {
        title,
        width: 262.0,
        sections,
    }
}

fn list(title: &'static str, items: Vec<Item>) -> Section {
    Section {
        title,
        cell: (240.0, 24.0),
        per_row: 1,
        items,
    }
}

fn line_sections(change: &dyn Fn(LineChange) -> Change, arrows: bool) -> Vec<Section> {
    let sample = |line: Line| {
        let theme = kata_model::Theme::default();
        let shape = Shape {
            geometry: Geometry::preset("line"),
            fill: Fill::None,
            line: Some(line),
            ..Shape::default()
        };
        let _ = theme;
        let rect = RectTwip::new(Twip(130), Twip(180), Twip(1450), Twip::ZERO);
        Look::Drawing(shape_commands(
            &kata_model::Document::new_empty(),
            &shape,
            rect,
        ))
    };
    let black = || Tone::solid(ColorValue::Rgb(Color::rgb(0x55, 0x55, 0x55)));
    let cell = (116.0, 24.0);
    let weights = [0.25, 0.5, 0.75, 1.0, 1.5, 2.25, 3.0, 4.5, 6.0];
    let weights = weights.into_iter().map(|w| {
        let width = points(w);
        item(
            format!("{w} pt"),
            sample(Line::new(black(), w)),
            change(LineChange::Width(width)),
        )
    });
    let dashes = Dash::ALL.into_iter().map(|dash| {
        let line = Line {
            dash,
            ..Line::new(black(), 1.5)
        };
        item(dash.name(), sample(line), change(LineChange::Dash(dash)))
    });
    let mut out = vec![
        Section {
            title: "Weight",
            cell,
            per_row: 2,
            items: weights.collect(),
        },
        Section {
            title: "Dashes",
            cell,
            per_row: 2,
            items: dashes.collect(),
        },
    ];
    if arrows {
        use ArrowHead as H;
        let ends = [
            ("No Arrow", H::None, H::None),
            ("Open Arrow", H::None, H::Open),
            ("Arrow to the End", H::None, H::Triangle),
            ("Arrow to the Start", H::Triangle, H::None),
            ("Arrow at Both Ends", H::Triangle, H::Triangle),
            ("Stealth Arrow", H::None, H::Stealth),
            ("Diamond Ends", H::Diamond, H::Diamond),
            ("Oval Ends", H::Oval, H::Oval),
        ];
        let ends = ends.into_iter().map(|(name, start, end)| {
            let mut line = Line::new(black(), 1.0);
            line.start.head = start;
            line.end.head = end;
            item(name, sample(line), change(LineChange::Ends(start, end)))
        });
        out.push(Section {
            title: "Arrows",
            cell,
            per_row: 2,
            items: ends.collect(),
        });
    }
    out
}

/// Shadows, reflections, glows and soft edges, each shown on a square or a letter.
/// Bevels, views and depths.
fn solid_sections(ctrl: &AppController, change: &dyn Fn(EffectChange) -> Change) -> Vec<Section> {
    let cell = (56.0, 50.0);
    let look = |effect: &EffectChange, edge: f32| {
        let mut effects = Effects::default();
        effect.apply(&mut effects);
        let shape = Shape {
            fill: Fill::Solid(Tone::theme(ThemeColorSlot::Accent1)),
            line: None,
            effects,
            ..Shape::default()
        };
        Look::Drawing(shape_commands(&ctrl.doc, &shape, frame(cell, edge)))
    };
    let section = |title, items: Vec<(String, EffectChange)>, edge: f32| Section {
        title,
        cell,
        per_row: 6,
        items: items
            .into_iter()
            .map(|(name, effect)| {
                let look = look(&effect, edge);
                item(name, look, change(effect))
            })
            .collect(),
    };
    let none = |name: &str, effect| (name.to_string(), effect);
    let mut bevels = vec![none("No Bevel", EffectChange::Bevel(None))];
    bevels.extend(BevelKind::ALL.iter().map(|(kind, name, ..)| {
        let effect = EffectChange::Bevel(Some(*kind));
        (format!("Bevel: {name}"), effect)
    }));
    let mut views = vec![none("No Rotation", EffectChange::Rotation(None))];
    views.extend(Solid::VIEWS.iter().map(|(name, camera, ..)| {
        let effect = EffectChange::Rotation(Some(camera));
        ((*name).to_string(), effect)
    }));
    let mut views = section("3-D Rotation", views, 12.0);
    let oblique = views
        .items
        .iter_mut()
        .zip(std::iter::once("").chain(Solid::VIEWS.map(|v| v.1)));
    for (item, camera) in oblique.filter(|(_, camera)| camera.starts_with("oblique")) {
        // It shows with depth only.
        let mut solid = Solid {
            depth: points(12.0),
            ..Solid::default()
        };
        solid.look_from(camera);
        item.look = look(&EffectChange::Solid(Some(Box::new(solid))), 12.0);
    }
    let mut depths = vec![none("No Depth", EffectChange::Depth(Emu(0)))];
    depths.extend([6.0_f64, 12.0, 24.0, 36.0, 72.0].into_iter().map(|depth| {
        let effect = EffectChange::Depth(points(depth));
        (format!("Depth: {depth} Point"), effect)
    }));
    let mut depths = section("Depth", depths, 14.0);
    // Depth cannot be seen from the front.
    for (item, depth) in depths
        .items
        .iter_mut()
        .zip([0.0, 2.0, 4.0, 8.0, 12.0, 18.0])
    {
        let mut solid = Solid {
            depth: points(depth),
            ..Solid::default()
        };
        solid.look_from("isometricOffAxis1Right");
        item.look = look(&EffectChange::Solid(Some(Box::new(solid))), 14.0);
    }
    vec![section("Bevel", bevels, 8.0), views, depths]
}

fn effect_sections(
    ctrl: &AppController,
    change: &dyn Fn(EffectChange) -> Change,
    on_text: bool,
) -> Vec<Section> {
    let cell = (56.0, 50.0);
    let look = |effects: Effects| {
        if on_text {
            let art = TextEffects {
                effects,
                ..TextEffects::default()
            };
            return letters(
                ctrl,
                &art,
                &theme_color(ThemeColorSlot::Accent1, None, None),
                cell,
            );
        }
        let shape = Shape {
            fill: Fill::Solid(Tone::theme(ThemeColorSlot::Accent1)),
            line: None,
            effects,
            ..Shape::default()
        };
        let mut rect = frame(cell, 14.0);
        rect.y -= Twip(60);
        Look::Drawing(shape_commands(&ctrl.doc, &shape, rect))
    };
    let section = |title, mut items: Vec<Item>, none: EffectChange| {
        items.insert(
            0,
            item(
                format!("No {title}"),
                look(Effects::default()),
                change(none),
            ),
        );
        Section {
            title,
            cell,
            per_row: 6,
            items,
        }
    };
    let shadow_items = shadows().into_iter().map(|(name, shadow)| {
        let effects = Effects {
            shadow: Some(shadow.clone()),
            ..Effects::default()
        };
        item(
            name,
            look(effects),
            change(EffectChange::Shadow(Some(shadow))),
        )
    });
    let mirror_items = reflections().into_iter().map(|(name, reflection)| {
        let effects = Effects {
            reflection: Some(reflection.clone()),
            ..Effects::default()
        };
        item(
            name,
            look(effects),
            change(EffectChange::Reflection(Some(reflection))),
        )
    });
    let mut glow_items = Vec::new();
    for radius in [5.0, 11.0, 18.0] {
        for slot in &accents()[1..] {
            let glow = Glow {
                tone: Tone {
                    color: theme_color(*slot, None, None),
                    opacity: 400,
                },
                radius: points(radius),
            };
            let effects = Effects {
                glow: Some(glow.clone()),
                ..Effects::default()
            };
            let name = format!("Glow: {radius} point; {}", slot_name(*slot));
            glow_items.push(item(
                name,
                look(effects),
                change(EffectChange::Glow(Some(glow))),
            ));
        }
    }
    let mut out = vec![
        section("Shadow", shadow_items.collect(), EffectChange::Shadow(None)),
        section(
            "Reflection",
            mirror_items.collect(),
            EffectChange::Reflection(None),
        ),
        section("Glow", glow_items, EffectChange::Glow(None)),
    ];
    if !on_text {
        let soft = [1.0_f64, 2.5, 5.0, 10.0, 25.0, 50.0]
            .into_iter()
            .map(|radius| {
                let effects = Effects {
                    soft_edge: Some(points(radius.min(8.0))),
                    ..Effects::default()
                };
                let change = change(EffectChange::SoftEdge(Some(points(radius))));
                item(format!("{radius} Point"), look(effects), change)
            });
        out.push(section(
            "Soft Edges",
            soft.collect(),
            EffectChange::SoftEdge(None),
        ));
        out.extend(solid_sections(ctrl, change));
    }
    out
}

/// The selected picture with another look.
fn picture_look(
    ctrl: &AppController,
    cell: (f32, f32),
    format: PictureFormat,
    margin: f32,
) -> Look {
    let picture = ctrl.selected_object().and_then(|o| ctrl.pixels_of(o));
    let state = ctrl.selected_state();
    let (Some(picture), Some(state)) = (picture, state) else {
        return Look::Text;
    };
    let room = frame(cell, margin);
    let ratio = f64::from(state.width.0.max(1)) / f64::from(state.height.0.max(1));
    let (mut w, mut h) = (f64::from(room.width.0), f64::from(room.height.0));
    if w / h > ratio {
        w = h * ratio;
    } else {
        h = w / ratio;
    }
    let rect = RectTwip::new(
        room.x + Twip((f64::from(room.width.0) - w) as i32 / 2),
        room.y + Twip((f64::from(room.height.0) - h) as i32 / 2),
        Twip(w as i32),
        Twip(h as i32),
    );
    let format = shrunk(format, w / f64::from(state.width.0.max(1)));
    let crop: ImageCrop = picture.crop;
    Look::Drawing(picture_commands(
        (&ctrl.doc.theme, ctrl.layout_engine.fonts()),
        &ctrl.doc.media,
        &picture.media_id,
        rect,
        crop,
        &format,
    ))
}

/// Frames and effects in the size of a preview.
fn shrunk(mut format: PictureFormat, scale: f64) -> PictureFormat {
    // Still to be seen
    let scale = scale.clamp(0.15, 1.0);
    let less = |v: &mut Emu| *v = Emu((v.0 as f64 * scale) as i64);
    if let Some(line) = &mut format.line {
        less(&mut line.width);
    }
    if let Some(shadow) = &mut format.effects.shadow {
        less(&mut shadow.blur);
        less(&mut shadow.distance);
    }
    if let Some(glow) = &mut format.effects.glow {
        less(&mut glow.radius);
    }
    if let Some(soft) = &mut format.effects.soft_edge {
        less(soft);
    }
    format
}

fn content(ctrl: &AppController, gallery: Gallery) -> Content {
    let shapes = |change: &dyn Fn(&'static str) -> WidgetAction, lines: bool| {
        let cell = (30.0, 28.0);
        let groups = SHAPE_GROUPS.iter().skip(usize::from(!lines));
        groups
            .map(|(title, names)| Section {
                title,
                cell,
                per_row: 12,
                items: names
                    .iter()
                    .map(|name| {
                        let mut shape = shape_by_name(name);
                        let ink = Tone::solid(ColorValue::Rgb(Color::rgb(0x44, 0x60, 0x88)));
                        if !shape.fill.is_none() {
                            shape.fill = Fill::color(Color::rgb(0xE4, 0xEC, 0xF7));
                        }
                        if let Some(line) = &mut shape.line {
                            line.tone = ink;
                            line.width = points(0.75);
                        }
                        Item {
                            label: shape_title(name),
                            look: Look::Drawing(shape_commands(
                                &ctrl.doc,
                                &shape,
                                frame(cell, 5.0),
                            )),
                            action: change(name),
                        }
                    })
                    .collect(),
            })
            .collect::<Vec<_>>()
    };
    let change = |c| WidgetAction::Change(Box::new(c));
    match gallery {
        Gallery::Menu(menu) => menus::content(ctrl, menu),
        Gallery::Shapes => {
            let mut sections = shapes(&|name| change(Change::Draw(Drawing::Shape(name))), true);
            // Lines of one's own come after the ready-made ones.
            let own = [
                ("Curve", Drawing::Curve),
                ("Freeform", Drawing::Freeform),
                ("Scribble", Drawing::Scribble),
            ];
            sections[0].items.extend(own.map(|(name, what)| Item {
                label: name.into(),
                look: outline_look(ctrl, what),
                action: change(Change::Draw(what)),
            }));
            sections.push(list(
                "More",
                vec![
                    item(
                        "Text Box",
                        Look::Text,
                        Change::Draw(Drawing::TextBox { vertical: false }),
                    ),
                    item(
                        "Vertical Text Box",
                        Look::Text,
                        Change::Draw(Drawing::TextBox { vertical: true }),
                    ),
                    item(
                        "New Drawing Canvas",
                        Look::Text,
                        Change::Draw(Drawing::Canvas),
                    ),
                ],
            ));
            Content {
                title: "Shapes",
                width: 388.0,
                sections,
            }
        }
        Gallery::Screenshot => {
            let entry = |label, part| command(label, WordCommand::Screenshot { part });
            let items = vec![entry("Whole Screen", false), entry("Screen Clipping", true)];
            menu_of("Screenshot", items)
        }
        Gallery::ChangeShape => Content {
            title: "Change Shape",
            width: 388.0,
            sections: shapes(&|name| change(Change::Geometry(name)), false),
        },
        Gallery::CropToShape => Content {
            title: "Crop to Shape",
            width: 388.0,
            sections: shapes(&|name| change(Change::Geometry(name)), false),
        },
        Gallery::Icons => {
            let cell = (44.0, 40.0);
            let sections = crate::icons::groups().iter().map(|(title, icons)| Section {
                title,
                cell,
                per_row: 8,
                items: icons
                    .iter()
                    .map(|icon| {
                        let shape = crate::icons::shape(icon);
                        let mut rect = frame(cell, 8.0);
                        rect.x += Twip((rect.width.0 - rect.height.0) / 2);
                        rect.width = rect.height;
                        let look = Look::Drawing(shape_commands(&ctrl.doc, &shape, rect));
                        item(icon.name, look, Change::Icon(icon.name))
                    })
                    .collect(),
            });
            let search = WordCommand::Form(crate::forms::FormKind::Icons);
            let mut all = vec![list("", vec![word("Search Icons...", search)])];
            all.extend(sections);
            Content {
                title: "Icons",
                width: 372.0,
                sections: all,
            }
        }
        Gallery::WordArt => {
            let cell = (64.0, 58.0);
            let styles = word_art_styles().into_iter();
            let items = styles.enumerate().map(|(n, (name, art, color))| {
                item(name, letters(ctrl, &art, &color, cell), Change::WordArt(n))
            });
            Content {
                title: "WordArt",
                width: 338.0,
                sections: vec![Section {
                    title: "Styles",
                    cell,
                    per_row: 5,
                    items: items.collect(),
                }],
            }
        }
        Gallery::ShapeStyles => {
            let cell = (52.0, 36.0);
            let items = shape_styles().into_iter().enumerate().map(|(n, style)| {
                let shape = Shape {
                    geometry: Geometry::preset("roundRect"),
                    fill: style.fill,
                    line: style.line,
                    effects: style.effects,
                    ..Shape::default()
                };
                let look = Look::Drawing(shape_commands(&ctrl.doc, &shape, frame(cell, 7.0)));
                item(style.name, look, Change::ShapeStyle(n))
            });
            Content {
                title: "Shape Styles",
                width: 382.0,
                sections: vec![Section {
                    title: "Theme Styles",
                    cell,
                    per_row: 7,
                    items: items.collect(),
                }],
            }
        }
        Gallery::Fill => {
            let mut sections = color_sections(ctrl, ColorFor::Fill, "No Fill");
            let base = ctrl
                .selected_shape()
                .and_then(|s| s.fill.main_tone().cloned());
            let base = base.unwrap_or_else(|| Tone::theme(ThemeColorSlot::Accent1));
            sections.push(gradient_section(ctrl, &base, &Change::Fill));
            sections.push(list(
                "More",
                vec![
                    command(
                        "More Gradients...",
                        WordCommand::Form(crate::forms::FormKind::GradientFill),
                    ),
                    command("Picture...", WordCommand::FillWithPicture),
                    dialog("Format Shape..."),
                ],
            ));
            Content {
                title: "Shape Fill",
                width: 262.0,
                sections,
            }
        }
        Gallery::Outline => {
            let mut sections = color_sections(ctrl, ColorFor::Outline, "No Outline");
            sections.extend(line_sections(&Change::Line, true));
            Content {
                title: "Outline",
                width: 262.0,
                sections,
            }
        }
        Gallery::Effects => {
            let mut sections = effect_sections(ctrl, &Change::Effect, false);
            let options = WordCommand::Form(crate::forms::FormKind::ThreeD);
            let more = vec![word("3-D Options...", options), dialog("Format Object...")];
            sections.push(list("More", more));
            Content {
                title: "Effects",
                width: 356.0,
                sections,
            }
        }
        Gallery::TextFill => {
            let mut sections = color_sections(ctrl, ColorFor::TextFill, "No Fill");
            let base = Tone::theme(ThemeColorSlot::Accent1);
            sections.push(gradient_section(ctrl, &base, &Change::TextFill));
            Content {
                title: "Text Fill",
                width: 262.0,
                sections,
            }
        }
        Gallery::TextOutline => {
            let mut sections = color_sections(ctrl, ColorFor::TextOutline, "No Outline");
            sections.extend(line_sections(&Change::TextLine, false));
            Content {
                title: "Text Outline",
                width: 262.0,
                sections,
            }
        }
        Gallery::TextEffects => {
            use crate::commands::WordCommand as C;
            use crate::design::TextEffect;
            let cell = (56.0, 50.0);
            let styles =
                word_art_styles()
                    .into_iter()
                    .enumerate()
                    .map(|(n, (name, art, color))| {
                        item(
                            name,
                            letters(ctrl, &art, &color, cell),
                            Change::TextStyle(n),
                        )
                    });
            let mut sections = vec![Section {
                title: "WordArt Styles",
                cell,
                per_row: 6,
                items: styles.collect(),
            }];
            sections.extend(effect_sections(ctrl, &Change::TextEffect, true));
            sections.push(list(
                "Letters",
                vec![
                    menus::run("textOutline", "Outline", C::Effect(TextEffect::Outline)),
                    menus::run("effects", "Shadow", C::Effect(TextEffect::Shadow)),
                    menus::run(
                        "charborder",
                        "Character Border",
                        C::Effect(TextEffect::Border),
                    ),
                    menus::run(
                        "phonetic",
                        "Phonetic Guide...",
                        C::Form(FormKind::PhoneticGuide),
                    ),
                    menus::run(
                        "enclose",
                        "Enclose Characters...",
                        C::Form(FormKind::EncloseCharacters),
                    ),
                    menus::run(
                        "fontdialog",
                        "More Text Settings...",
                        C::Form(FormKind::Font(crate::forms::Target::Selection)),
                    ),
                ],
            ));
            for (title, name, choices) in [
                ("Ligatures", names::LIGATURES, &names::LIGATURE_CHOICES[..]),
                (
                    "Number Forms",
                    names::NUMBER_FORM,
                    &names::NUMBER_FORM_CHOICES[..],
                ),
                (
                    "Number Spacing",
                    names::NUMBER_SPACING,
                    &names::NUMBER_SPACING_CHOICES[..],
                ),
            ] {
                let choice = |c: &(&'static str, &'static str)| {
                    item(c.1, Look::Text, Change::LetterForm(name, c.0))
                };
                sections.push(list(title, choices.iter().map(choice).collect()));
            }
            sections.push(list(
                "Clear",
                vec![item(
                    "Clear Text Effects",
                    Look::Text,
                    Change::ClearTextEffects,
                )],
            ));
            Content {
                title: "Text Effects",
                width: 356.0,
                sections,
            }
        }
        Gallery::Transform => {
            let cell = (76.0, 44.0);
            let items = WARPS.iter().map(|(name, title)| {
                let commands = kata_layout::word_art::warped_sample(
                    ctrl.fonts(),
                    name,
                    "abcde",
                    pal_ink(),
                    frame(cell, 6.0),
                );
                item(*title, Look::Drawing(commands), Change::Warp(Some(name)))
            });
            Content {
                title: "Transform",
                width: 324.0,
                sections: vec![
                    list(
                        "No Transform",
                        vec![item("No Transform", Look::Text, Change::Warp(None))],
                    ),
                    Section {
                        title: "Follow Path and Warp",
                        cell,
                        per_row: 4,
                        items: items.collect(),
                    },
                ],
            }
        }
        Gallery::Underlines
        | Gallery::Bullets
        | Gallery::Numbers
        | Gallery::Multilevel
        | Gallery::Styles
        | Gallery::StyleSets
        | Gallery::Themes
        | Gallery::ThemeColors
        | Gallery::ThemeFonts
        | Gallery::Spacing
        | Gallery::CoverPages
        | Gallery::Papers
        | Gallery::UndoList => text_gallery(ctrl, gallery),
        Gallery::TableStyles
        | Gallery::CellBorders
        | Gallery::CellShading
        | Gallery::QuickTables
        | Gallery::PenStyle
        | Gallery::PenWidth
        | Gallery::PenColor
        | Gallery::SelectInTable
        | Gallery::DeleteInTable
        | Gallery::AutoFit => table_gallery(ctrl, gallery),
        Gallery::Equations
        | Gallery::MathSymbols
        | Gallery::Structure(_)
        | Gallery::ConvertEquation
        | Gallery::EquationPlace => math_gallery(ctrl, gallery),
        Gallery::TablesOfContents
        | Gallery::ContentsLevel
        | Gallery::Citations
        | Gallery::CitationStyles
        | Gallery::Bibliographies
        | Gallery::QuickParts
        | Gallery::AutoText
        | Gallery::Properties
        | Gallery::OutlineLevel
        | Gallery::OutlineShow => reference_gallery(ctrl, gallery),
        Gallery::StartMerge
        | Gallery::Recipients
        | Gallery::MergeFields
        | Gallery::MergeRules
        | Gallery::FinishMerge => mail_gallery(ctrl, gallery),
        Gallery::ChartTitle
        | Gallery::ChartAxisTitles
        | Gallery::ChartAxes
        | Gallery::ChartGridlines
        | Gallery::ChartLegend
        | Gallery::ChartLabels
        | Gallery::ChartStyles
        | Gallery::ChartColors
        | Gallery::ChartLayouts => chart_gallery(ctrl, gallery),
        Gallery::PenOptions => pen_gallery(ctrl),
        Gallery::AddPen => menu_of(
            "Add Pen",
            PenTip::ALL
                .map(|tip| word(tip.name(), WordCommand::Ink(InkCommand::Add(tip))))
                .into(),
        ),
        Gallery::MoreTabs => menu_of(
            "Tabs",
            crate::widgets::ribbon_tabs(ctrl)
                .into_iter()
                .map(|(tab, name, _, _)| Item {
                    label: name,
                    look: Look::Text,
                    action: WidgetAction::SelectTab(tab),
                })
                .collect(),
        ),
        Gallery::FontColor => {
            let mut sections = color_sections(ctrl, ColorFor::Text, "Automatic");
            let base = Tone::theme(ThemeColorSlot::Accent1);
            sections.push(gradient_section(ctrl, &base, &Change::TextFill));
            color_menu("Font Color", sections)
        }
        Gallery::HighlightColor => {
            let colors = crate::colors::HIGHLIGHTS.map(|(name, color)| {
                item(name, Look::Color(color), Change::Highlight(Some(color)))
            });
            let sections = vec![
                Section {
                    title: "",
                    cell: (32.0, 28.0),
                    per_row: 5,
                    items: colors.into(),
                },
                list(
                    "",
                    vec![item("No Color", Look::Text, Change::Highlight(None))],
                ),
            ];
            Content {
                title: "Text Highlight Color",
                width: 182.0,
                sections,
            }
        }
        Gallery::Shading => color_menu(
            "Text Background (Shading)",
            color_sections(ctrl, ColorFor::Shading, "No Color"),
        ),
        Gallery::UnderlineColor => color_menu(
            "Underline Color",
            color_sections(ctrl, ColorFor::Underline, "Automatic"),
        ),
        Gallery::PageColor => color_menu(
            "Page Color",
            color_sections(ctrl, ColorFor::Page, "No Color"),
        ),
        Gallery::Windows => menu_of(
            "Switch Windows",
            window_items(ctrl, false, WindowCommand::Switch),
        ),
        Gallery::Beside => menu_of(
            "View Side by Side with",
            window_items(ctrl, true, |key| WindowCommand::Beside(Some(key))),
        ),
        Gallery::Eraser => menu_of(
            "Eraser",
            Eraser::ALL
                .map(|(kind, name)| word(name, WordCommand::Ink(InkCommand::Eraser(kind))))
                .into(),
        ),
        Gallery::Objects => menu_of(
            "Object",
            vec![
                word(
                    "Object from File...",
                    WordCommand::Object(crate::embed_edit::ObjectCommand::FromFile),
                ),
                word(
                    "Excel Spreadsheet...",
                    WordCommand::Form(crate::forms::FormKind::InsertSheet),
                ),
                word("Text from File...", WordCommand::TextFromFile),
            ],
        ),
        Gallery::DiagramAdd
        | Gallery::DiagramLayouts
        | Gallery::DiagramColors
        | Gallery::DiagramStyles
        | Gallery::PictureLayouts => diagram_gallery(ctrl, gallery),
        Gallery::ShowMarkup
        | Gallery::Accept
        | Gallery::Reject
        | Gallery::Compare
        | Gallery::Protect => review_gallery(ctrl, gallery),
        Gallery::Position => Content {
            title: "Position",
            width: 204.0,
            sections: vec![
                list(
                    "In Line with Text",
                    vec![Item {
                        label: "In Line with Text".to_string(),
                        look: Look::Text,
                        action: WidgetAction::ObjectSetWrap(None),
                    }],
                ),
                position_section(),
                list("More", vec![dialog("More Layout Options...")]),
            ],
        },
        Gallery::Wrap => {
            use kata_model::WrapMode as W;
            let entries = [
                ("In Line with Text", None),
                ("Square", Some(W::Square)),
                ("Tight", Some(W::Tight)),
                ("Top and Bottom", Some(W::TopAndBottom)),
                ("Behind Text", Some(W::BehindText)),
                ("In Front of Text", Some(W::InFrontOfText)),
            ];
            let items = entries.map(|(label, wrap)| Item {
                label: label.to_string(),
                look: Look::Text,
                action: WidgetAction::ObjectSetWrap(wrap),
            });
            menu_of("Wrap Text", items.into())
        }
        Gallery::Arrange => {
            use crate::shape_edit::Order as O;
            use WordCommand as C;
            let items = [
                ("Position...", C::Gallery(Gallery::Position)),
                ("Bring Forward", C::Arrange(O::Forward)),
                ("Bring to Front", C::Arrange(O::ToFront)),
                ("Bring in Front of Text", C::Arrange(O::InFrontOfText)),
                ("Send Backward", C::Arrange(O::Backward)),
                ("Send to Back", C::Arrange(O::ToBack)),
                ("Send Behind Text", C::Arrange(O::BehindText)),
                ("Align Objects...", C::Gallery(Gallery::Align)),
                ("Group", C::GroupObjects),
                ("Ungroup", C::UngroupObjects),
                ("Select All Objects", C::SelectAllObjects),
                (
                    "Select Objects",
                    C::Ink(InkCommand::Use(crate::ink_edit::InkTool::Frame)),
                ),
                ("Selection Pane", C::SelectionPane),
            ];
            menu_of("Arrange", items.map(|(label, c)| command(label, c)).into())
        }
        Gallery::Turn => {
            let item = |label: &str, action| Item {
                label: label.to_string(),
                look: Look::Text,
                action,
            };
            let items = vec![
                item("Rotate Right 90°", WidgetAction::ObjectRotateBy(90)),
                item("Rotate Left 90°", WidgetAction::ObjectRotateBy(-90)),
                item(
                    "Flip Vertical",
                    WidgetAction::ObjectFlip { horizontal: false },
                ),
                item(
                    "Flip Horizontal",
                    WidgetAction::ObjectFlip { horizontal: true },
                ),
                item(
                    "Rotation...",
                    WidgetAction::OpenInlineModal(crate::widgets::InlineModalKind::ObjectRotation),
                ),
            ];
            menu_of("Rotate", items)
        }
        Gallery::TextDirection => {
            use kata_model::shape::TextTurn as T;
            let items = [
                ("Horizontal", T::None),
                ("Rotate all text 90°", T::Right),
                ("Rotate all text 270°", T::Left),
            ];
            let items = items.map(|(label, turn)| command(label, WordCommand::TurnText(turn)));
            menu_of("Text Direction", items.into())
        }
        Gallery::AlignText => {
            use kata_model::shape::TextAnchor as T;
            let items = [
                ("Top", T::Top),
                ("Middle", T::Middle),
                ("Bottom", T::Bottom),
            ];
            let items = items.map(|(label, to)| command(label, WordCommand::AnchorText(to)));
            menu_of("Align Text", items.into())
        }
        Gallery::Compress => {
            let mut items = Vec::new();
            for (who, all) in [("Selected picture", false), ("All pictures", true)] {
                for (what, ppi) in [
                    ("Print, 220 ppi", 220),
                    ("Web, 150 ppi", 150),
                    ("E-mail, 96 ppi", 96),
                ] {
                    items.push(item(
                        format!("{who}: {what}"),
                        Look::Text,
                        Change::Compress { ppi, all },
                    ));
                }
            }
            menu_of("Compress Pictures", items)
        }
        Gallery::Align => {
            use crate::shape_edit::Align as A;
            let entries = [
                ("Align Left", A::Left),
                ("Align Center", A::Center),
                ("Align Right", A::Right),
                ("Align Top", A::Top),
                ("Align Middle", A::Middle),
                ("Align Bottom", A::Bottom),
                ("Distribute Horizontally", A::DistributeHorizontally),
                ("Distribute Vertically", A::DistributeVertically),
            ];
            let items =
                entries.map(|(name, align)| command(name, WordCommand::AlignObjects(align)));
            Content {
                title: "Align",
                width: 262.0,
                sections: vec![list(
                    "One: to the margins; several: to each other",
                    items.into(),
                )],
            }
        }
        Gallery::PictureStyles => {
            let cell = (84.0, 66.0);
            let styles = picture_styles()
                .into_iter()
                .enumerate()
                .map(|(n, (name, format))| {
                    let look = picture_look(ctrl, cell, format, 10.0);
                    item(name, look, Change::PictureStyle(n))
                });
            Content {
                title: "Picture Styles",
                width: 354.0,
                sections: vec![Section {
                    title: "Styles",
                    cell,
                    per_row: 4,
                    items: styles.collect(),
                }],
            }
        }
        Gallery::Corrections | Gallery::PictureColor | Gallery::Transparency => {
            picture_adjustments(ctrl, gallery)
        }
        Gallery::Artistic => {
            let mut items = vec![item("None", Look::Text, Change::Artistic(None))];
            for (effect, name) in ArtisticEffect::ALL {
                items.push(item(name, Look::Text, Change::Artistic(Some(effect))));
            }
            Content {
                title: "Artistic Effects",
                width: 262.0,
                sections: vec![list("Effects", items)],
            }
        }
    }
}

fn window_items(
    ctrl: &AppController,
    others: bool,
    command: fn(u64) -> WindowCommand,
) -> Vec<Item> {
    let list = &ctrl.windows;
    let shown = list.names.iter().filter(|w| !others || w.0 != list.here);
    let mut items: Vec<Item> = shown
        .map(|(key, name)| {
            let mark = if *key == list.here { "\u{2022} " } else { "" };
            word(format!("{mark}{name}"), WordCommand::Window(command(*key)))
        })
        .collect();
    if items.is_empty() {
        let new = WordCommand::Window(WindowCommand::New);
        items.push(word("New Window", new));
    }
    items
}

fn menu_of(title: &'static str, items: Vec<Item>) -> Content {
    Content {
        title,
        width: 262.0,
        sections: vec![list("", items)],
    }
}

fn pal_ink() -> Color {
    Color::rgb(0x33, 0x4E, 0x78)
}

fn dialog(label: &str) -> Item {
    Item {
        label: label.to_string(),
        look: Look::Text,
        action: WidgetAction::OpenModalDialog(ModalDialogKind::FormatObject),
    }
}

fn gradient_section(ctrl: &AppController, base: &Tone, change: &dyn Fn(Fill) -> Change) -> Section {
    let cell = (39.0, 34.0);
    let (tint, shade) = match &base.color {
        ColorValue::Theme { slot, .. } => (
            Tone::solid(theme_color(*slot, Some(0x55), None)),
            Tone::solid(theme_color(*slot, None, Some(0x80))),
        ),
        other => {
            let color = other.resolve(&ctrl.doc.theme, Color::BLACK);
            let mixed = |to: u8, share: u16| {
                let part =
                    |v: u8| ((u16::from(v) * (10 - share) + u16::from(to) * share) / 10) as u8;
                let color = Color::rgb(part(color.r), part(color.g), part(color.b));
                Tone::solid(ColorValue::Rgb(color))
            };
            (mixed(255, 6), mixed(0, 4))
        }
    };
    let mut items = Vec::new();
    for (from, to, shades) in [
        (tint.clone(), base.clone(), "Light"),
        (base.clone(), shade, "Dark"),
    ] {
        for (name, kind) in [
            ("Linear Down", GradientKind::Linear { angle: DOWN }),
            (
                "Linear Up",
                GradientKind::Linear {
                    angle: 270 * 60_000,
                },
            ),
            ("Linear Right", GradientKind::Linear { angle: 0 }),
            (
                "Linear Left",
                GradientKind::Linear {
                    angle: 180 * 60_000,
                },
            ),
            (
                "Linear Diagonal",
                GradientKind::Linear { angle: 45 * 60_000 },
            ),
            ("From Center", GradientKind::Radial),
        ] {
            let fill = two_shades(from.clone(), to.clone(), kind);
            let shape = Shape {
                fill: fill.clone(),
                // Light shades would vanish on the menu.
                line: Some(Line::new(Tone::theme(ThemeColorSlot::Accent3), 0.5)),
                ..Shape::default()
            };
            let look = Look::Drawing(shape_commands(&ctrl.doc, &shape, frame(cell, 3.0)));
            items.push(item(
                format!("{shades} Gradient: {name}"),
                look,
                change(fill),
            ));
        }
    }
    Section {
        title: "Gradient",
        cell,
        per_row: 6,
        items,
    }
}

/// Nine small pages with the object in different places.
fn position_section() -> Section {
    let cell = (58.0, 66.0);
    let mut items = Vec::new();
    for row in 0..3_u8 {
        for column in 0..3_u8 {
            let emu = |px: f32| (px * 9_525.0) as i32;
            let rect = |x: f32, y: f32, w: f32, h: f32, color, width| {
                let path = vec![
                    PathOp::Move([emu(x), emu(y)]),
                    PathOp::Line([emu(x + w), emu(y)]),
                    PathOp::Line([emu(x + w), emu(y + h)]),
                    PathOp::Line([emu(x), emu(y + h)]),
                    PathOp::Close,
                ];
                DrawCommand::DrawPath {
                    path,
                    paint: PagePaint::Solid(color),
                    stroke: (width > 0).then(|| PathStroke {
                        width,
                        ..PathStroke::default()
                    }),
                }
            };
            let grey = Color::rgb(0x9A, 0xA4, 0xB2);
            let mut commands = vec![
                rect(9.0, 5.0, 40.0, 54.0, Color::WHITE, 0),
                rect(9.0, 5.0, 40.0, 54.0, grey, 9_525),
            ];
            let (ox, oy) = (14.0 + f32::from(column) * 9.0, 10.0 + f32::from(row) * 16.0);
            for line in 0..12_u8 {
                let y = 10.0 + f32::from(line) * 4.0;
                let beside = y + 1.0 > oy && y < oy + 12.0;
                for (from, to) in if beside {
                    [(14.0, ox - 1.0), (ox + 13.0, 44.0)]
                } else {
                    [(14.0, 44.0), (0.0, 0.0)]
                } {
                    if to - from > 1.0 {
                        commands.push(rect(from, y, to - from, 1.2, grey, 0));
                    }
                }
            }
            commands.push(rect(ox, oy, 12.0, 11.0, Color::rgb(0x2B, 0x6C, 0xC4), 0));
            let name = format!(
                "{} {}",
                ["Top", "Middle", "Bottom"][usize::from(row)],
                ["Left", "Center", "Right"][usize::from(column)],
            );
            items.push(item(
                format!("Position in {name} with Square Text Wrapping"),
                Look::Drawing(commands),
                Change::Position { column, row },
            ));
        }
    }
    Section {
        title: "With Text Wrapping",
        cell,
        per_row: 3,
        items,
    }
}

fn picture_adjustments(ctrl: &AppController, gallery: Gallery) -> Content {
    let cell = (66.0, 54.0);
    let now = ctrl.selected_object().and_then(|o| ctrl.pixels_of(o));
    let now = now.map(|p| *p.format).unwrap_or_default();
    // Only the colours matter here.
    let plain = PictureFormat {
        look: now.look.clone(),
        ..PictureFormat::default()
    };
    let with = |edit: &dyn Fn(&mut PictureFormat)| {
        let mut format = plain.clone();
        edit(&mut format);
        picture_look(ctrl, cell, format, 3.0)
    };
    let cells = |title, items| Section {
        title,
        cell,
        per_row: 5,
        items,
    };
    match gallery {
        Gallery::Corrections => {
            let mut both = Vec::new();
            for contrast in [-400_i16, -200, 0, 200, 400] {
                for brightness in [-400_i16, -200, 0, 200, 400] {
                    let look = with(&|f| {
                        f.look.brightness = brightness;
                        f.look.contrast = contrast;
                    });
                    let name = format!(
                        "Brightness: {:+}%, Contrast: {:+}%",
                        brightness / 10,
                        contrast / 10
                    );
                    both.push(item(
                        name,
                        look,
                        Change::Light {
                            brightness,
                            contrast,
                        },
                    ));
                }
            }
            let sharp = [-500_i16, -250, 0, 250, 500].map(|v| {
                let name = match v {
                    0 => "Sharpness: 0%".to_string(),
                    v if v < 0 => format!("Soften: {}%", -v / 10),
                    v => format!("Sharpen: {}%", v / 10),
                };
                item(name, Look::Text, Change::Sharpness(v))
            });
            Content {
                title: "Corrections",
                width: 348.0,
                sections: vec![
                    list("Sharpen/Soften", sharp.into()),
                    cells("Brightness/Contrast", both),
                    list("More", vec![dialog("Picture Corrections Options...")]),
                ],
            }
        }
        Gallery::Transparency => {
            let items = [0_u16, 150, 300, 500, 650, 800, 950].map(|share| {
                let look = with(&|f| f.look.opacity = 1000 - share);
                let name = format!("Transparency: {}%", share / 10);
                item(name, look, Change::Opacity(1000 - share))
            });
            Content {
                title: "Transparency",
                width: 348.0,
                sections: vec![cells("Transparency", items.into())],
            }
        }
        _ => {
            use ThemeColorSlot as S;
            let color = theme_color;
            let mut recolors = vec![
                ("No Recolor".to_string(), Recolor::None),
                ("Grayscale".to_string(), Recolor::Grayscale),
                (
                    "Sepia".to_string(),
                    Recolor::Duotone(
                        ColorValue::Rgb(Color::rgb(0x2B, 0x1D, 0x0E)),
                        ColorValue::Rgb(Color::rgb(0xFF, 0xF1, 0xD6)),
                    ),
                ),
                (
                    "Washout".to_string(),
                    Recolor::Duotone(
                        ColorValue::Rgb(Color::rgb(0xB4, 0xB4, 0xB4)),
                        ColorValue::Rgb(Color::WHITE),
                    ),
                ),
                ("Black and White: 50%".to_string(), Recolor::BlackWhite(500)),
            ];
            for slot in &accents()[1..] {
                let dark = Recolor::Duotone(
                    ColorValue::Rgb(Color::BLACK),
                    color(*slot, Some(0x66), None),
                );
                recolors.push((format!("{}, Dark", slot_name(*slot)), dark));
            }
            for slot in &accents()[1..] {
                let light =
                    Recolor::Duotone(color(*slot, None, Some(0x99)), color(S::Light1, None, None));
                recolors.push((format!("{}, Light", slot_name(*slot)), light));
            }
            let recolors = recolors.into_iter().map(|(name, recolor)| {
                let look = with(&|f| f.look.recolor = recolor.clone());
                item(name, look, Change::Recolor(recolor))
            });
            let saturation = [0_u16, 330, 660, 1000, 2000, 3000, 4000].map(|v| {
                item(
                    format!("Saturation: {}%", v / 10),
                    Look::Text,
                    Change::Saturation(v),
                )
            });
            let warmth = [4700_u16, 5300, 5900, 6500, 7200, 8800, 11_200]
                .map(|v| item(format!("Temperature: {v} K"), Look::Text, Change::Warmth(v)));
            Content {
                title: "Color",
                width: 348.0,
                sections: vec![
                    cells("Recolor", recolors.collect()),
                    list("Color Saturation", saturation.into()),
                    list("Color Tone", warmth.into()),
                ],
            }
        }
    }
}

fn rows(content: &Content) -> Vec<Row<'_>> {
    let mut rows = Vec::new();
    for section in &content.sections {
        if !section.title.is_empty() {
            rows.push(Row::Title(section.title));
        }
        for cells in section.items.chunks(section.per_row) {
            rows.push(Row::Cells(section, cells));
        }
    }
    rows
}

fn list_height(ctrl: &AppController) -> f32 {
    LIST_HEIGHT
        .min(ctrl.viewport_height as f32 - 240.0)
        .max(120.0)
}

/// Rows in total and the number that always fit, so that the last one can be reached.
pub(crate) fn popup_list(ctrl: &AppController, gallery: Gallery) -> PopupList {
    let content = content(ctrl, gallery);
    list_of(ctrl, &rows(&content))
}

fn list_of(ctrl: &AppController, rows: &[Row<'_>]) -> PopupList {
    let mut left = list_height(ctrl);
    let fits = rows.iter().rev().take_while(|row| {
        left -= row.height();
        left >= 0.0
    });
    PopupList {
        total: rows.len(),
        shown: fits.count().max(1),
    }
}

/// Draws an open gallery at the right edge below its button.
pub(crate) fn draw(
    paint: &mut Paint<'_>,
    ctrl: &AppController,
    gallery: Gallery,
    left: f32,
    top: f32,
) {
    let content = content(ctrl, gallery);
    let rows = rows(&content);
    let list = list_of(ctrl, &rows);
    let start = ctrl.menu_scroll.min(list.last_start());
    let total: f32 = rows.iter().map(Row::height).sum();
    let height = total.min(list_height(ctrl));
    let vw = ctrl.viewport_width as f32;
    let left = left.min(vw - content.width - 10.0).max(4.0);
    let bottom = ctrl.viewport_height as f32 - height - 46.0;
    let top = top.min(bottom).max(4.0);
    let shell = UiRect::new(left, top, content.width, height + 40.0);
    let shadow = UiRect::new(shell.x + 2.0, shell.y + 4.0, shell.w, shell.h);
    paint.fill(shadow, 6.0, paint.pal.ribbon_card_shadow);
    paint.fill(shell, 6.0, paint.pal.ribbon_card_bg);
    paint.outline(shell, 6.0, 1.0, paint.pal.border);
    paint.hit(shell, WidgetAction::Noop, "");
    let text = paint.pal.text;
    paint.write(
        (shell.x + 12.0, shell.y + 20.0),
        12.5,
        true,
        text,
        content.title,
    );
    let track = UiRect::new(shell.x + shell.w - 8.0, shell.y + 32.0, 6.0, height);
    draw_scroll_mark(paint.cmds, track, list, start, paint.pal);
    let mut y = shell.y + 32.0;
    let end = y + height;
    let mut tip = None;
    for row in &rows[start..] {
        if y + row.height() > end + 0.5 {
            break;
        }
        match row {
            Row::Title(title) => {
                let color = paint.pal.text_muted;
                paint.write((shell.x + 12.0, y + 15.0), 11.0, true, color, title);
            }
            Row::Cells(section, items) => {
                for (n, item) in items.iter().enumerate() {
                    let (w, h) = section.cell;
                    let w = if section.per_row == 1 {
                        content.width - 22.0
                    } else {
                        w
                    };
                    let r = UiRect::new(shell.x + 9.0 + n as f32 * w, y, w - 2.0, h);
                    if paint.over(r) {
                        paint.fill(r, 4.0, paint.pal.hover_bg);
                        tip = Some((r, item.label.clone()));
                    }
                    draw_item(paint, item, r);
                    paint.hit(r, item.action.clone(), "");
                }
            }
        }
        y += row.height();
    }
    // The name of what the pointer is on
    if let Some((r, label)) = tip {
        let wide = paint.width(&label, 11.0, false) + 14.0;
        let x = r.x.min(vw - wide - 6.0).max(4.0);
        let below = UiRect::new(x, r.y + r.h + 4.0, wide, 21.0);
        paint.fill(below, 4.0, Color::rgb(0x2B, 0x2F, 0x36));
        paint.write(
            (below.x + 7.0, below.y + 14.5),
            11.0,
            false,
            Color::WHITE,
            &label,
        );
    }
}

fn draw_item(paint: &mut Paint<'_>, item: &Item, r: UiRect) {
    match &item.look {
        Look::Color(color) => {
            let inner = UiRect::new(r.x + 3.0, r.y + 3.0, r.w - 6.0, r.h - 6.0);
            paint.fill(inner, 2.0, *color);
            paint.outline(inner, 2.0, 1.0, paint.pal.border);
        }
        Look::Drawing(commands) => {
            paint.cmds.push(UiDrawCmd::PushClip {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
            });
            paint.cmds.push(UiDrawCmd::Drawing {
                x: r.x,
                y: r.y,
                dpi: 96.0,
                commands: commands.clone(),
            });
            paint.cmds.push(UiDrawCmd::PopClip);
        }
        Look::Page(writings, bars) => {
            let clip = UiRect::new(r.x + 2.0, r.y + 2.0, r.w - 4.0, r.h - 4.0);
            paint.fill(clip, 2.0, Color::WHITE);
            paint.outline(clip, 2.0, 1.0, paint.pal.border);
            paint.cmds.push(UiDrawCmd::PushClip {
                x: clip.x,
                y: clip.y,
                w: clip.w,
                h: clip.h,
            });
            for (bar, color) in bars {
                let bar = UiRect::new(r.x + bar.x, r.y + bar.y, bar.w, bar.h);
                paint.fill(bar, 0.0, *color);
            }
            for w in writings {
                paint.cmds.push(UiDrawCmd::Text {
                    font_id: w.font,
                    font_size_px: w.size,
                    x: r.x + w.at.0,
                    baseline_y: r.y + w.at.1,
                    color: w.color,
                    text: w.text.clone(),
                });
            }
            paint.cmds.push(UiDrawCmd::PopClip);
        }
        Look::Icon(icon) => {
            let colors = crate::button_icons::IconColors {
                text: paint.pal.text,
                accent: paint.pal.accent,
                own: None,
            };
            let y = r.y + r.h * 0.5;
            crate::button_icons::draw_svg_icon(paint.cmds, icon, (r.x + 15.0, y), 16.0, colors);
            let label = paint.fitted(&item.label, r.w - 38.0, 11.5, false);
            paint.write((r.x + 30.0, y + 4.0), 11.5, false, colors.text, &label);
        }
        Look::Text => {
            let color = paint.pal.text;
            let label = paint.fitted(&item.label, r.w - 16.0, 11.5, false);
            paint.write(
                (r.x + 8.0, r.y + r.h * 0.5 + 4.0),
                11.5,
                false,
                color,
                &label,
            );
        }
    }
}

fn word(label: impl Into<String>, command: WordCommand) -> Item {
    Item {
        label: label.into(),
        look: Look::Text,
        action: WidgetAction::Word(command),
    }
}

/// Menus of the `SmartArt` Design tab.
fn diagram_gallery(ctrl: &AppController, gallery: Gallery) -> Content {
    use crate::diagram_edit::DiagramCommand as Command;
    use kata_model::graphic::{AddPlace, DIAGRAM_STYLES, Diagram, DiagramColors, DiagramLayout};

    let own = ctrl.selected_diagram().cloned();
    let own = own.unwrap_or_else(|| Diagram::sample(DiagramLayout::BLOCK_LIST));
    let cell = (108.0, 78.0);
    let item = |name: &str, diagram: Diagram, command: Command| {
        let mut commands = kata_layout::graphic::graphic_commands(
            &kata_model::Graphic::Diagram(diagram),
            &ctrl.doc.theme,
            ctrl.fonts(),
            frame(cell, 6.0),
        );
        // Words this small say nothing.
        commands.retain(|c| !matches!(c, DrawCommand::DrawGlyphRun { .. }));
        Item {
            label: name.to_string(),
            look: Look::Drawing(commands),
            action: WidgetAction::Word(WordCommand::Diagram(command)),
        }
    };
    let section = |title: &'static str, items: Vec<Item>| Section {
        title,
        cell,
        per_row: 3,
        items,
    };
    let (title, sections) = match gallery {
        Gallery::DiagramAdd => {
            let entry = |name: &str, place| word(name, WordCommand::Diagram(Command::Add(place)));
            let mut items = vec![
                entry("Add Shape After", AddPlace::After),
                entry("Add Shape Before", AddPlace::Before),
                entry("Add Shape Above", AddPlace::Above),
                entry("Add Shape Below", AddPlace::Below),
            ];
            if own.layout == DiagramLayout::ORG_CHART {
                items.push(entry("Add Assistant", AddPlace::Assistant));
            }
            return menu_of("Add Shape", items);
        }
        Gallery::DiagramLayouts => {
            let groups = DiagramLayout::groups().iter().map(|(group, layouts)| {
                let items = layouts.iter().map(|layout| {
                    let sample = Diagram {
                        colors: own.colors,
                        style: own.style,
                        ..Diagram::sample(*layout)
                    };
                    item(layout.name(), sample, Command::Layout(*layout))
                });
                section(group, items.collect())
            });
            ("Layouts", groups.collect())
        }
        Gallery::PictureLayouts => {
            let nodes = ctrl.selected_picture_nodes();
            let several = nodes.len() > 1;
            let items = DiagramLayout::for_pictures().iter().map(|layout| {
                let mut shown = Diagram::of_pictures(*layout, nodes.clone());
                if !several {
                    // One picture does not show how a layout goes on.
                    shown.nodes = Diagram::sample(*layout).nodes;
                    for node in &mut shown.nodes {
                        node.picture = nodes.first().and_then(|n| n.picture.clone());
                    }
                }
                item(layout.name(), shown, Command::FromPictures(*layout))
            });
            ("Picture Layout", vec![section("", items.collect())])
        }
        Gallery::DiagramColors => {
            let look = |name: &str, colors: DiagramColors| {
                let mut diagram = own.clone();
                diagram.set_colors(colors);
                item(name, diagram, Command::Colors(colors))
            };
            let mut sections = vec![
                section(
                    "Primary Theme Colors",
                    (0..3)
                        .map(|n| look(DiagramColors::DARK[n], DiagramColors::Dark(n as u8)))
                        .collect(),
                ),
                section(
                    "Colorful",
                    (0..5)
                        .map(|n| look(DiagramColors::COLORFUL[n], DiagramColors::Colorful(n as u8)))
                        .collect(),
                ),
            ];
            let names = [
                "Accent 1", "Accent 2", "Accent 3", "Accent 4", "Accent 5", "Accent 6",
            ];
            for (accent, title) in (0..).zip(names) {
                let kinds = (0..).zip(DiagramColors::ACCENT);
                let items = kinds.map(|(n, name)| look(name, DiagramColors::Accent(accent, n)));
                sections.push(section(title, items.collect()));
            }
            ("Change Colors", sections)
        }
        _ => {
            let styles = (0..).zip(DIAGRAM_STYLES).map(|(n, name)| {
                let mut diagram = own.clone();
                diagram.set_style(n);
                item(name, diagram, Command::Style(n))
            });
            ("SmartArt Styles", vec![section("", styles.collect())])
        }
    };
    Content {
        title,
        width: 344.0,
        sections,
    }
}

/// Menus of the Chart Design tab.
fn chart_gallery(ctrl: &AppController, gallery: Gallery) -> Content {
    use crate::chart_edit::{ChartCommand as Chart, LAYOUTS, STYLES, label_places};
    use crate::forms::FormKind;
    use kata_model::graphic::{ChartColors, ChartPlace};

    let chart = ctrl.selected_chart().cloned().unwrap_or_else(|| {
        kata_model::graphic::Chart::sample(kata_model::graphic::ChartType::default())
    });
    let command = |on: bool, label: &str, command: Chart| {
        let sign = if on { "\u{2713} " } else { "" };
        word(format!("{sign}{label}"), WordCommand::Chart(command))
    };
    let more = || word("More Options...", WordCommand::Form(FormKind::ChartOptions));
    // The chart itself with something changed, as small as the cell
    let small = |cell: (f32, f32), edit: &dyn Fn(&mut kata_model::graphic::Chart)| {
        let mut chart = chart.clone();
        edit(&mut chart);
        chart.text_size = 7;
        Look::Drawing(kata_layout::graphic::graphic_commands(
            &kata_model::Graphic::Chart(chart),
            &ctrl.doc.theme,
            ctrl.fonts(),
            frame(cell, 4.0),
        ))
    };
    match gallery {
        Gallery::ChartTitle => menu_of(
            "Chart Title",
            vec![
                command(chart.title.is_none(), "None", Chart::Title(false)),
                command(chart.title.is_some(), "Above Chart...", Chart::Title(true)),
            ],
        ),
        Gallery::ChartAxisTitles => menu_of(
            "Axis Titles",
            vec![
                command(
                    chart.across.title.is_some(),
                    "Primary Horizontal",
                    Chart::AxisTitle { up: false },
                ),
                command(
                    chart.up.title.is_some(),
                    "Primary Vertical",
                    Chart::AxisTitle { up: true },
                ),
                more(),
            ],
        ),
        Gallery::ChartAxes => menu_of(
            "Axes",
            vec![
                command(
                    !chart.across.hidden,
                    "Primary Horizontal",
                    Chart::Axis { up: false },
                ),
                command(
                    !chart.up.hidden,
                    "Primary Vertical",
                    Chart::Axis { up: true },
                ),
                more(),
            ],
        ),
        Gallery::ChartGridlines => menu_of(
            "Gridlines",
            vec![
                command(
                    chart.up.gridlines,
                    "Major Horizontal",
                    Chart::Gridlines { up: true },
                ),
                command(
                    chart.across.gridlines,
                    "Major Vertical",
                    Chart::Gridlines { up: false },
                ),
            ],
        ),
        Gallery::ChartLegend => {
            let places = [
                ("None", None),
                ("Right", Some(ChartPlace::Right)),
                ("Top", Some(ChartPlace::Top)),
                ("Left", Some(ChartPlace::Left)),
                ("Bottom", Some(ChartPlace::Bottom)),
            ];
            let items = places
                .map(|(name, place)| command(chart.legend == place, name, Chart::Legend(place)));
            menu_of("Legend", items.into())
        }
        Gallery::ChartLabels => {
            let now = chart.labels.map(|l| l.place);
            let mut items = vec![command(now.is_none(), "None", Chart::Labels(None))];
            for (place, name) in label_places(chart.kind) {
                let on = now == Some(*place);
                items.push(command(on, name, Chart::Labels(Some(*place))));
            }
            items.push(more());
            menu_of("Data Labels", items)
        }
        Gallery::ChartColors => {
            let cell = (108.0, 74.0);
            let section = |title, wanted: fn(ChartColors) -> bool| Section {
                title,
                cell,
                per_row: 3,
                items: ChartColors::ALL
                    .iter()
                    .filter(|(colors, _)| wanted(*colors))
                    .map(|(colors, name)| Item {
                        label: (*name).to_string(),
                        look: small(cell, &|chart| {
                            chart.colors = *colors;
                            chart.points.clear();
                            chart.series.iter_mut().for_each(|s| s.fill = None);
                            (chart.title, chart.legend) = (None, None);
                            (chart.across.hidden, chart.up.hidden) = (true, true);
                        }),
                        action: WidgetAction::Word(WordCommand::Chart(Chart::Colors(*colors))),
                    })
                    .collect(),
            };
            Content {
                title: "Change Colors",
                width: 344.0,
                sections: vec![
                    section("Colorful", |c| matches!(c, ChartColors::Colorful(_))),
                    section("Monochromatic", |c| matches!(c, ChartColors::Shades(_))),
                ],
            }
        }
        _ => {
            let styles = gallery == Gallery::ChartStyles;
            let names: &[&str] = if styles { &STYLES } else { &LAYOUTS };
            let cell = (108.0, 84.0);
            let items = names.iter().enumerate().map(|(n, name)| {
                let n = n as u8;
                Item {
                    label: (*name).to_string(),
                    look: small(cell, &|chart| {
                        if styles {
                            crate::chart_edit::apply_style(chart, n);
                        } else {
                            crate::chart_edit::apply_layout(chart, n);
                        }
                    }),
                    action: WidgetAction::Word(WordCommand::Chart(if styles {
                        Chart::Style(n)
                    } else {
                        Chart::Layout(n)
                    })),
                }
            });
            Content {
                title: if styles {
                    "Chart Styles"
                } else {
                    "Quick Layout"
                },
                width: 344.0,
                sections: vec![Section {
                    title: "",
                    cell,
                    per_row: 3,
                    items: items.collect(),
                }],
            }
        }
    }
}

/// Menus of the Mailings tab.
fn mail_gallery(ctrl: &AppController, gallery: Gallery) -> Content {
    use crate::forms::{FormKind, MergeRule};
    use crate::mailing::MailCommand as Mail;
    use WordCommand as C;
    use kata_model::MergeKind;

    match gallery {
        Gallery::StartMerge => {
            let now = ctrl.doc.settings.merge.as_ref().map(|m| m.kind);
            let kinds = [
                (Some(MergeKind::Letters), "Letters"),
                (Some(MergeKind::Email), "E-mail Messages"),
                (Some(MergeKind::Envelopes), "Envelopes..."),
                (Some(MergeKind::Labels), "Labels..."),
                (Some(MergeKind::Directory), "Directory"),
                (None, "Normal Word Document"),
            ];
            let items = kinds.map(|(kind, name)| {
                let sign = if kind == now { "\u{2713} " } else { "" };
                word(format!("{sign}{name}"), C::Mail(Mail::Start(kind)))
            });
            let mut items = Vec::from(items);
            items.push(word(
                "Step-by-Step Mail Merge Wizard...",
                C::Mail(Mail::Steps),
            ));
            menu_of("Start Mail Merge", items)
        }
        Gallery::Recipients => menu_of(
            "Select Recipients",
            vec![
                word("Type a New List...", C::Form(FormKind::NewList)),
                word("Use an Existing List...", C::Mail(Mail::UseList)),
                word(
                    "Choose from Outlook Contacts...",
                    C::Form(FormKind::Contacts),
                ),
            ],
        ),
        Gallery::MergeFields => {
            let columns = ctrl.merge_columns().into_iter().map(|name| Item {
                label: name.clone(),
                look: Look::Text,
                action: WidgetAction::MailInsertField(name),
            });
            let mut items: Vec<Item> = columns.collect();
            items.push(word("More Fields...", C::Form(FormKind::MergeField)));
            menu_of("Insert Merge Field", items)
        }
        Gallery::MergeRules => {
            let rule = |rule: MergeRule| {
                word(
                    format!("{}...", rule.name()),
                    C::Form(FormKind::MergeRule(rule)),
                )
            };
            let plain = |name: &str, code| word(name, C::Mail(Mail::Insert(code)));
            menu_of(
                "Rules",
                vec![
                    rule(MergeRule::Ask),
                    rule(MergeRule::FillIn),
                    rule(MergeRule::If),
                    plain("Merge Record #", "MERGEREC"),
                    plain("Merge Sequence #", "MERGESEQ"),
                    plain("Next Record", "NEXT"),
                    rule(MergeRule::NextIf),
                    rule(MergeRule::Set),
                    rule(MergeRule::SkipIf),
                ],
            )
        }
        _ => menu_of(
            "Finish & Merge",
            vec![
                word(
                    "Edit Individual Documents...",
                    C::Form(FormKind::FinishMerge { print: false }),
                ),
                word(
                    "Print Documents...",
                    C::Form(FormKind::FinishMerge { print: true }),
                ),
                word("Send E-mail Messages...", C::Form(FormKind::MergeEmail)),
                word("Stop Sending", C::Mail(Mail::StopSending)),
            ],
        ),
    }
}

/// Menus of the Review tab.
fn review_gallery(ctrl: &AppController, gallery: Gallery) -> Content {
    use crate::commands::MarkupPart as M;
    use crate::forms::FormKind;
    use WordCommand as C;

    let checked = |on: bool, label: &str, command| {
        let sign = if on { "\u{2713} " } else { "" };
        word(format!("{sign}{label}"), command)
    };
    let settle = |accept: bool, name: &str| {
        let here = |go_on| C::ResolveChange { accept, go_on };
        let all = |only_shown| C::SettleAll { accept, only_shown };
        vec![
            word(format!("{name} and Move to Next"), here(true)),
            word(format!("{name} This Change"), here(false)),
            word(format!("{name} All Changes Shown"), all(true)),
            word(format!("{name} All Changes"), all(false)),
        ]
    };
    match gallery {
        Gallery::Accept => menu_of("Accept", settle(true, "Accept")),
        Gallery::Reject => menu_of("Reject", settle(false, "Reject")),
        Gallery::Compare => menu_of(
            "Compare",
            vec![
                word("Compare Two Versions...", C::Form(FormKind::Compare)),
                word(
                    "Combine Changes of Two People...",
                    C::Form(FormKind::Combine),
                ),
            ],
        ),
        Gallery::Protect => {
            let settings = &ctrl.doc.settings;
            let encrypted = ctrl.file_password.is_some();
            let restricted = ctrl.doc.protection().is_some();
            menu_of(
                "Protect Document",
                vec![
                    checked(
                        settings.read_only_recommended,
                        "Always Open Read-Only",
                        C::ReadOnlyAdvice,
                    ),
                    checked(
                        encrypted,
                        "Encrypt with Password...",
                        C::Form(FormKind::EncryptFile),
                    ),
                    checked(
                        restricted,
                        "Restrict Editing...",
                        C::Form(FormKind::RestrictEditing),
                    ),
                    checked(settings.is_final, "Mark as Final", C::MarkFinal),
                ],
            )
        }
        _ => {
            let view = &ctrl.doc.change_view;
            let kinds = [
                (view.show_comments, "Comments", M::Comments),
                (view.show_text, "Insertions and Deletions", M::Text),
                (view.show_formatting, "Formatting", M::Formatting),
            ];
            let kinds = kinds.map(|(on, label, part)| checked(on, label, C::ShowMarkup(part)));
            let mut sections = vec![list("Marks", kinds.into())];
            let people = view.people.iter().enumerate().take(12);
            let mut people: Vec<Item> = people
                .map(|(n, name)| {
                    let on = !view.hidden_people.contains(name);
                    checked(on, name, C::ShowPerson(n as u8))
                })
                .collect();
            if people.len() > 1 {
                people.insert(0, word("Everybody", C::ShowEverybody));
                sections.push(list("People", people));
            }
            let more = word("Track Changes Options...", C::Form(FormKind::TrackOptions));
            sections.push(list("More", vec![more]));
            Content {
                title: "Show Markup",
                width: 262.0,
                sections,
            }
        }
    }
}

/// Galleries for contents, sources and pieces of text.
fn reference_gallery(ctrl: &AppController, gallery: Gallery) -> Content {
    use crate::forms::FormKind;
    use crate::outline::OutlineCommand as O;
    use WordCommand as C;
    use kata_model::CitationStyle;

    let two = |title, first: Section, more: Vec<Item>| {
        let has_own = !first.items.is_empty();
        let all = [first, list(if has_own { "More" } else { "" }, more)];
        let sections = all.into_iter().filter(|s| !s.items.is_empty());
        let wide = |s| Section {
            cell: (278.0, 24.0),
            ..s
        };
        Content {
            title,
            width: 300.0,
            sections: sections.map(wide).collect(),
        }
    };
    let blocks = |gallery: &str| -> Vec<Item> {
        let all = ctrl.settings.blocks.iter().enumerate();
        all.filter(|(_, b)| b.gallery == gallery)
            .map(|(n, b)| word(b.name.clone(), C::InsertBlock(n as u16)))
            .collect()
    };
    match gallery {
        Gallery::OutlineLevel => {
            let levels = (1..=9).map(|n| word(format!("Level {n}"), C::Outline(O::Level(n))));
            let body = word("Body Text", C::Outline(O::Level(0)));
            menu_of("Outline Level", levels.chain([body]).collect())
        }
        Gallery::OutlineShow => {
            let levels = (1..=9).map(|n| word(format!("Level {n}"), C::Outline(O::Show(n))));
            let all = word("All Levels", C::Outline(O::Show(0)));
            menu_of("Show Level", levels.chain([all]).collect())
        }
        Gallery::TablesOfContents => menu_of(
            "Table of Contents",
            vec![
                word("Automatic Table", C::TableOfContents),
                word("Custom Table of Contents...", C::Form(FormKind::Contents)),
                word("Update Table", C::UpdateFields),
                word("Remove Table of Contents", C::RemoveToc),
            ],
        ),
        Gallery::ContentsLevel => menu_of(
            "Add Text",
            vec![
                word("Do Not Show in Table of Contents", C::ContentsLevel(0)),
                word("Level 1", C::ContentsLevel(1)),
                word("Level 2", C::ContentsLevel(2)),
                word("Level 3", C::ContentsLevel(3)),
            ],
        ),
        Gallery::Citations => {
            let sources = ctrl.doc.settings.sources.iter().enumerate();
            let items = sources.map(|(n, s)| {
                let name = if s.is_placeholder() {
                    s.tag.clone()
                } else {
                    s.summary()
                };
                word(name, C::Cite(n as u16))
            });
            let mut more = vec![
                word("Add New Source...", C::Form(FormKind::Source)),
                word("Add New Placeholder...", C::Form(FormKind::Placeholder)),
            ];
            if ctrl.citation_here().is_some() {
                more.push(word("Edit Citation...", C::Form(FormKind::EditCitation)));
            }
            more.push(word("Manage Sources...", C::Form(FormKind::ManageSources)));
            two("Insert Citation", list("Sources", items.collect()), more)
        }
        Gallery::CitationStyles => {
            let now = ctrl.doc.settings.citation_style;
            let styles = CitationStyle::ALL.into_iter().map(|s| s.0).enumerate();
            let items = styles.map(|(n, style)| {
                let sign = if style == now { "\u{2713} " } else { "" };
                word(format!("{sign}{}", style.name()), C::CitationStyle(n as u8))
            });
            menu_of("Citation Style", items.collect())
        }
        Gallery::Bibliographies => menu_of(
            "Bibliography",
            vec![
                word("Bibliography", C::Bibliography(1)),
                word("References", C::Bibliography(2)),
                word("Works Cited", C::Bibliography(3)),
                word("Insert Bibliography without a title", C::Bibliography(0)),
            ],
        ),
        Gallery::QuickParts => two(
            "Quick Parts",
            list("General", blocks("Quick Parts")),
            vec![
                word("AutoText...", C::Gallery(Gallery::AutoText)),
                word("Document Property...", C::Gallery(Gallery::Properties)),
                word("Field...", C::Form(FormKind::Field)),
                word("Building Blocks Organizer...", C::Form(FormKind::Organizer)),
                word(
                    "Save Selection to Quick Part Gallery...",
                    C::Form(FormKind::SaveBlock),
                ),
            ],
        ),
        Gallery::AutoText => two(
            "AutoText",
            list("General", blocks("AutoText")),
            vec![
                word("Building Blocks Organizer...", C::Form(FormKind::Organizer)),
                word("Save Selection...", C::Form(FormKind::SaveBlock)),
            ],
        ),
        _ => {
            let shown = ctrl.doc.settings.properties.shown();
            let items = shown.iter().enumerate();
            let items = items.map(|(n, (name, ..))| word(*name, C::InsertProperty(n as u8)));
            let more = word("Document Properties...", C::Form(FormKind::Properties));
            menu_of("Document Property", items.chain([more]).collect())
        }
    }
}

/// Galleries for equations.
fn math_gallery(ctrl: &AppController, gallery: Gallery) -> Content {
    use WordCommand as C;
    use kata_model::{MathAlign, MathExpr, MathLook, MathNode};

    match gallery {
        Gallery::Equations => {
            let cell = (400.0, 66.0);
            let items = EQUATIONS.iter().enumerate().map(|(n, (name, latex))| {
                let mut commands = picture(ctrl, &MathExpr::parse_linear(latex), 22, (cell, 16.0));
                let name_of = MathExpr::new(vec![MathNode::Styled {
                    text: (*name).to_string(),
                    look: MathLook::NORMAL,
                }]);
                let above = (cell.0, 18.0);
                commands.extend(picture(ctrl, &name_of, 15, (above, 0.0)));
                Item {
                    label: (*name).to_string(),
                    look: Look::Drawing(commands),
                    action: WidgetAction::Word(C::ReadyEquation(n as u8)),
                }
            });
            Content {
                title: "Equation",
                width: 424.0,
                sections: vec![
                    list("", vec![word("Insert New Equation", C::NewEquation)]),
                    Section {
                        title: "Built-In",
                        cell,
                        per_row: 1,
                        items: items.collect(),
                    },
                ],
            }
        }
        Gallery::MathSymbols => {
            let cell = (30.0, 28.0);
            let sections = kata_model::math::symbol_sets().map(|(title, symbols)| Section {
                title,
                cell,
                per_row: 12,
                items: symbols
                    .into_iter()
                    .map(|(name, symbol)| Item {
                        label: if name.is_empty() {
                            symbol.to_string()
                        } else {
                            format!("{symbol}   \\{name}")
                        },
                        look: Look::Drawing(picture(
                            ctrl,
                            &MathExpr::text(symbol),
                            24,
                            (cell, 0.0),
                        )),
                        action: WidgetAction::Word(C::MathSymbol(symbol)),
                    })
                    .collect(),
            });
            Content {
                title: "Math Symbols",
                width: 384.0,
                sections: sections.collect(),
            }
        }
        Gallery::Structure(kind) => {
            let wide = kind.templates().iter().flat_map(|(_, items)| *items);
            let wide = wide.map(|(_, latex)| latex.len()).max().unwrap_or(0) > 40;
            let (cell, per_row) = if wide {
                ((96.0, 72.0), 4)
            } else {
                ((76.0, 62.0), 5)
            };
            let mut n = 0;
            let mut sections = Vec::new();
            for (title, templates) in kind.templates() {
                let mut items = Vec::new();
                for (name, _) in *templates {
                    let expr = kind.template(n).unwrap_or_default();
                    items.push(Item {
                        label: (*name).to_string(),
                        look: Look::Drawing(picture(ctrl, &expr, 24, (cell, 0.0))),
                        action: WidgetAction::Word(C::Structure(kind, n as u8)),
                    });
                    n += 1;
                }
                sections.push(Section {
                    title,
                    cell,
                    per_row,
                    items,
                });
            }
            Content {
                title: kind.name(),
                width: cell.0 * per_row as f32 + 24.0,
                sections,
            }
        }
        Gallery::ConvertEquation => {
            let convert = |linear, all| C::MathConvert { linear, all };
            menu_of(
                "Convert",
                vec![
                    word("Current - Professional", convert(false, false)),
                    word("Current - Linear", convert(true, false)),
                    word("All - Professional", convert(false, true)),
                    word("All - Linear", convert(true, true)),
                ],
            )
        }
        _ => Content {
            title: "Equation Options",
            width: 262.0,
            sections: vec![
                list(
                    "",
                    vec![
                        if ctrl.equation_is_display() {
                            word("Change to Inline", C::MathDisplay(false))
                        } else {
                            word("Change to Display", C::MathDisplay(true))
                        },
                        word("Equation Number", C::MathNumber),
                    ],
                ),
                list(
                    "Justification",
                    vec![
                        word("Left", C::MathAlign(MathAlign::Left)),
                        word("Right", C::MathAlign(MathAlign::Right)),
                        word("Centered", C::MathAlign(MathAlign::Center)),
                        word("Centered as Group", C::MathAlign(MathAlign::CenterGroup)),
                    ],
                ),
            ],
        },
    }
}

/// Galleries for tables.
fn table_gallery(ctrl: &AppController, gallery: Gallery) -> Content {
    use WordCommand as C;
    use kata_model::{CellSide as Side, TableAutoFit};

    use crate::commands::{CellLines as Lines, DeleteCells, QUICK_TABLES};
    use crate::forms::{BORDER_STYLES, FormKind, line_width_names};
    use crate::table_draw::{sample_table, thumbnail};

    let theme = &ctrl.doc.theme;
    let moved = |bars: Vec<(UiRect, Color)>, (x, y): (f32, f32)| {
        let bars = bars.into_iter();
        bars.map(|(r, color)| (UiRect::new(r.x + x, r.y + y, r.w, r.h), color))
            .collect::<Vec<_>>()
    };
    match gallery {
        Gallery::TableStyles => {
            let mut sample = sample_table(5, 5);
            if let Some((id, _)) = ctrl.block_here() {
                let t = &ctrl.doc.tables[&id];
                (sample.first_row, sample.last_row) = (t.first_row, t.last_row);
                (sample.first_col, sample.last_col) = (t.first_col, t.last_col);
                (sample.band_rows, sample.band_cols) = (t.band_rows, t.band_cols);
            }
            let mut n = 0_u16;
            let mut sections = Vec::new();
            for (title, styles) in ctrl.table_style_names() {
                let mut items = Vec::new();
                for style in styles {
                    let bars = thumbnail(&sample, Some(&style), theme, (60.0, 40.0));
                    items.push(Item {
                        label: style.name.clone(),
                        look: Look::Page(Vec::new(), moved(bars, (5.0, 5.0))),
                        action: WidgetAction::Word(C::TableStyle(n)),
                    });
                    n += 1;
                }
                sections.push(Section {
                    title,
                    cell: (72.0, 50.0),
                    per_row: 7,
                    items,
                });
            }
            sections.push(list(
                "More",
                vec![
                    word("New Table Style...", C::Form(FormKind::NewTableStyle)),
                    word("Modify Table Style...", C::Form(FormKind::ModifyTableStyle)),
                    word("Delete Table Style", C::DeleteTableStyle),
                ],
            ));
            Content {
                title: "Table Styles",
                width: 530.0,
                sections,
            }
        }
        Gallery::CellBorders => {
            let one = |label: &str, side| word(label, C::CellLines(Lines::One(side)));
            Content {
                title: "Borders",
                width: 262.0,
                sections: vec![
                    list(
                        "",
                        vec![
                            one("Bottom Border", Side::Bottom),
                            one("Top Border", Side::Top),
                            one("Left Border", Side::Left),
                            one("Right Border", Side::Right),
                            word("No Border", C::CellLines(Lines::None)),
                            word("All Borders", C::CellLines(Lines::All)),
                            word("Outside Borders", C::CellLines(Lines::Outside)),
                            word("Inside Borders", C::CellLines(Lines::Inside)),
                            one("Inside Horizontal Border", Side::InsideAcross),
                            one("Inside Vertical Border", Side::InsideDown),
                            one("Diagonal Down Border", Side::DiagonalDown),
                            one("Diagonal Up Border", Side::DiagonalUp),
                        ],
                    ),
                    list(
                        "More",
                        vec![
                            word("Draw Table", C::TableTool(crate::TableTool::Draw)),
                            word("View Gridlines", C::ViewGridlines),
                            word("Borders and Shading...", C::Form(FormKind::TableBorders)),
                        ],
                    ),
                ],
            }
        }
        Gallery::CellShading => {
            color_menu("Shading", color_sections(ctrl, ColorFor::Cells, "No Color"))
        }
        Gallery::PenColor => color_menu(
            "Pen Color",
            color_sections(ctrl, ColorFor::TablePen, "Automatic"),
        ),
        Gallery::PenStyle => {
            let names = BORDER_STYLES.iter().enumerate();
            let items = names.map(|(n, (_, name))| word(*name, C::PenStyle(n as u8)));
            menu_of("Pen Style", items.collect())
        }
        Gallery::PenWidth => {
            let names = line_width_names().enumerate();
            let items = names.map(|(n, name)| word(name, C::PenWidth(n as u8)));
            menu_of("Pen Weight", items.collect())
        }
        Gallery::QuickTables => {
            let items = QUICK_TABLES.iter().enumerate().map(|(n, quick)| {
                let (rows, cols) = match quick.rows {
                    [] => (6, 7),
                    rows => (rows.len(), rows[0].len()),
                };
                let mut sample = sample_table(rows, cols);
                [
                    sample.first_row,
                    sample.last_row,
                    sample.first_col,
                    sample.last_col,
                    sample.band_rows,
                    sample.band_cols,
                ] = quick.parts;
                let style = kata_model::table_design::design(quick.design);
                let bars = thumbnail(&sample, style.as_ref(), theme, (132.0, 62.0));
                Item {
                    label: quick.name.to_string(),
                    look: Look::Page(
                        vec![Writing {
                            at: (8.0, 82.0),
                            size: 10.0,
                            font: ctrl.fonts().resolve_font("Liberation Sans", false, false),
                            color: Color::rgb(0x33, 0x33, 0x33),
                            text: quick.name.to_string(),
                        }],
                        moved(bars, (8.0, 7.0)),
                    ),
                    action: WidgetAction::Word(C::QuickTable(n as u8)),
                }
            });
            Content {
                title: "Quick Tables",
                width: 330.0,
                sections: vec![Section {
                    title: "",
                    cell: (152.0, 92.0),
                    per_row: 2,
                    items: items.collect(),
                }],
            }
        }
        Gallery::SelectInTable => menu_of(
            "Select",
            vec![
                word("Select Cell", C::SelectCell),
                word("Select Column", C::SelectColumn),
                word("Select Row", C::SelectRow),
                word("Select Table", C::SelectTable),
            ],
        ),
        Gallery::DeleteInTable => menu_of(
            "Delete",
            vec![
                word("Delete Cells...", C::Form(FormKind::DeleteCells)),
                word("Delete Columns", C::DeleteCells(DeleteCells::Columns)),
                word("Delete Rows", C::DeleteCells(DeleteCells::Rows)),
                word("Delete Table", C::DeleteTable),
            ],
        ),
        _ => menu_of(
            "AutoFit",
            vec![
                word("AutoFit Contents", C::AutoFit(TableAutoFit::Contents)),
                word("AutoFit Window", C::AutoFit(TableAutoFit::Window)),
                word("Fixed Column Width", C::AutoFit(TableAutoFit::Fixed)),
            ],
        ),
    }
}

/// Galleries for text, styles and pages.
fn text_gallery(ctrl: &AppController, gallery: Gallery) -> Content {
    use WordCommand as C;

    use crate::design::{COLOR_SCHEMES, COVER_PAGES, FONT_SCHEMES, SPACINGS, STYLE_SETS};
    use crate::forms::{BULLETS, FormKind, LIST_DESIGNS, NUMBER_FORMATS, PAPERS, Target};

    let fonts = ctrl.fonts();
    let ink = Color::rgb(0x26, 0x2B, 0x33);
    let accent = ctrl.doc.theme.colors.accent1;
    let writing = |x: f32, y: f32, size: f32, font: (&str, bool), color, text: &str| Writing {
        at: (x, y),
        size,
        font: fonts.resolve_font(font.0, font.1, false),
        color,
        text: text.to_string(),
    };
    let sans = "Liberation Sans";
    let grid = |title, cell, per_row, items| Section {
        title,
        cell,
        per_row,
        items,
    };
    let page = |label: String, writings, bars, command| Item {
        label,
        look: Look::Page(writings, bars),
        action: WidgetAction::Word(command),
    };
    let content = |title, width, sections| Content {
        title,
        width,
        sections,
    };
    match gallery {
        Gallery::Underlines => {
            let styles = kata_model::UnderlineStyle::ALL.into_iter().skip(1);
            let items = styles.map(|(style, _, name)| word(name, C::Underline(style)));
            let more = word(
                "More Underlines...",
                C::Form(FormKind::Font(Target::Selection)),
            );
            let color = word("Underline Color...", C::Gallery(Gallery::UnderlineColor));
            menu_of("Underline", items.chain([more, color]).collect())
        }
        Gallery::Bullets => {
            let items = BULLETS.iter().enumerate().map(|(n, bullet)| {
                let mark = writing(14.0, 31.0, 20.0, (sans, false), ink, bullet);
                let label = format!("Bullet {bullet}");
                page(label, vec![mark], Vec::new(), C::Bullet(n as u8))
            });
            let more = word("Define New Bullet...", C::Form(FormKind::DefineBullet));
            let sections = vec![
                grid("Bullet Library", (46.0, 46.0), 6, items.collect()),
                list("More", vec![more]),
            ];
            content("Bullets", 296.0, sections)
        }
        Gallery::Numbers => {
            let items = NUMBER_FORMATS.iter().enumerate().map(|(n, (.., shown))| {
                let lines = shown.iter().enumerate();
                let text = lines.map(|(k, text)| {
                    writing(9.0, 20.0 + 20.0 * k as f32, 13.0, (sans, false), ink, text)
                });
                let gray = Color::rgb(0xB8, 0xBE, 0xC7);
                let bars =
                    (0..3).map(|k| (UiRect::new(34.0, 14.0 + 20.0 * k as f32, 40.0, 2.0), gray));
                let label = shown.join(" ");
                page(
                    label,
                    text.collect(),
                    bars.collect(),
                    C::NumberFormat(n as u8),
                )
            });
            let more = vec![
                word(
                    "Define New Number Format...",
                    C::Form(FormKind::DefineNumber),
                ),
                word("Set Numbering Value...", C::Form(FormKind::NumberValue)),
            ];
            let sections = vec![
                grid("Numbering Library", (88.0, 74.0), 4, items.collect()),
                list("More", more),
            ];
            content("Numbering", 374.0, sections)
        }
        Gallery::Multilevel => {
            let designs = LIST_DESIGNS.iter().enumerate();
            let items = designs.map(|(n, (name, _))| word(*name, C::ListDesign(n as u8)));
            let more = word(
                "Define New Multilevel List...",
                C::Form(FormKind::DefineList),
            );
            let sections = vec![
                list("List Library", items.collect()),
                list("More", vec![more]),
            ];
            content("Multilevel List", 262.0, sections)
        }
        Gallery::Styles => {
            let styles = ctrl.style_list(false).into_iter();
            let quick = styles.filter(|(id, _)| ctrl.doc.styles.styles[id].quick);
            let items = quick.map(|(id, name)| {
                let is_text = ctrl.doc.styles.styles[&id].kind == kata_model::StyleKind::Character;
                let paragraph = kata_model::ParagraphProps {
                    style_id: (!is_text).then(|| id.clone()),
                    ..kata_model::ParagraphProps::default()
                };
                let run = kata_model::RunProps {
                    char_style: is_text.then(|| id.clone()),
                    ..kata_model::RunProps::default()
                };
                let theme = &ctrl.doc.theme;
                let look = ctrl
                    .doc
                    .styles
                    .resolve_run_props(&paragraph, &run, None, theme);
                let sample = Writing {
                    at: (8.0, 27.0),
                    size: (f32::from(look.size.0) * 0.6).clamp(11.0, 21.0),
                    font: fonts.resolve_font(&look.font_family, look.bold, look.italic),
                    color: look.color,
                    text: "AaBbCc".into(),
                };
                let below = writing(8.0, 49.0, 10.0, (sans, false), ink, &name);
                let apply = crate::side_panes::PaneAction::ApplyStyle(id);
                Item {
                    label: name,
                    look: Look::Page(vec![sample, below], Vec::new()),
                    action: WidgetAction::Pane(Box::new(apply)),
                }
            });
            let more = vec![
                word("Create a Style...", C::Form(FormKind::NewStyle)),
                word("Apply Styles...", C::Form(FormKind::ApplyStyles)),
                word("Styles Pane", C::Pane(crate::side_panes::SidePane::Styles)),
            ];
            let sections = vec![
                grid("", (96.0, 58.0), 4, items.collect()),
                list("More", more),
            ];
            content("Styles", 406.0, sections)
        }
        Gallery::StyleSets => {
            let items = STYLE_SETS.iter().enumerate().map(|(n, set)| {
                let major = &ctrl.doc.theme.fonts.major_latin;
                let minor = &ctrl.doc.theme.fonts.minor_latin;
                let color = if set.colored { accent } else { ink };
                let small = |size: u16| (f32::from(size) * 0.36).clamp(8.0, 19.0);
                let case = |text: &str| {
                    if set.caps {
                        text.to_uppercase()
                    } else {
                        text.to_string()
                    }
                };
                let left = if set.centered { 34.0 } else { 9.0 };
                let mut bars = Vec::new();
                let mut heading = color;
                if set.mark == 2 {
                    bars.push((UiRect::new(6.0, 28.0, 116.0, 14.0), accent));
                    heading = Color::WHITE;
                } else if set.mark == 1 {
                    bars.push((UiRect::new(8.0, 42.0, 112.0, 1.5), accent));
                }
                let gray = Color::rgb(0xB8, 0xBE, 0xC7);
                for k in 0..3 {
                    bars.push((UiRect::new(9.0, 51.0 + 7.0 * k as f32, 104.0, 2.0), gray));
                }
                let _ = minor;
                let text = vec![
                    writing(
                        left,
                        23.0,
                        small(set.sizes[0]),
                        (major, set.bold),
                        ink,
                        &case("Title"),
                    ),
                    writing(
                        left,
                        39.0,
                        small(set.sizes[1]),
                        (major, set.bold),
                        heading,
                        &case("Heading"),
                    ),
                ];
                page(set.name.into(), text, bars, C::StyleSet(n as u8))
            });
            let more = word("Set as Default for New Documents", C::KeepDesign);
            let sections = vec![
                grid("", (130.0, 76.0), 3, items.collect()),
                list("More", vec![more]),
            ];
            content("Style Sets", 412.0, sections)
        }
        Gallery::Themes => {
            let items = crate::themes::THEMES.iter().map(|ready| {
                let [dark, light, colors @ .., _, _] = crate::design::colors_in(ready.colors);
                let mut bars = vec![(UiRect::new(6.0, 6.0, 82.0, 34.0), light)];
                bars.extend(colors.into_iter().enumerate().map(|(k, color)| {
                    let x = 6.0 + 82.0 / 6.0 * k as f32;
                    (UiRect::new(x, 40.0, 82.0 / 6.0, 7.0), color)
                }));
                let text = vec![
                    writing(12.0, 32.0, 22.0, (ready.headings, false), dark, "A"),
                    writing(29.0, 32.0, 22.0, (ready.text, false), dark, "a"),
                    writing(6.0, 61.0, 9.5, (sans, false), ink, ready.name),
                ];
                Item {
                    label: ready.name.into(),
                    look: Look::Page(text, bars),
                    action: WidgetAction::ApplyDesignTheme(ready.name),
                }
            });
            let more = vec![
                word("Browse for Themes...", C::BrowseThemes),
                word("Save Current Theme...", C::SaveTheme),
            ];
            let sections = vec![
                grid("", (94.0, 70.0), 4, items.collect()),
                list("More", more),
            ];
            content("Themes", 412.0, sections)
        }
        Gallery::ThemeColors => {
            let items = COLOR_SCHEMES.iter().enumerate().map(|(n, (name, _))| {
                let shown = crate::design::scheme_colors(n).into_iter().take(8);
                let bars = shown
                    .enumerate()
                    .map(|(k, color)| (UiRect::new(8.0 + 14.0 * k as f32, 7.0, 14.0, 14.0), color));
                let text = writing(130.0, 18.0, 11.5, (sans, false), ink, name);
                page(
                    (*name).into(),
                    vec![text],
                    bars.collect(),
                    C::ThemeColors(n as u8),
                )
            });
            content(
                "Theme Colors",
                290.0,
                vec![grid("", (270.0, 28.0), 1, items.collect())],
            )
        }
        Gallery::ThemeFonts => {
            let items = FONT_SCHEMES
                .iter()
                .enumerate()
                .map(|(n, (name, major, minor))| {
                    let text = vec![
                        writing(
                            9.0,
                            16.0,
                            10.0,
                            (sans, false),
                            Color::rgb(0x6B, 0x74, 0x80),
                            name,
                        ),
                        writing(9.0, 34.0, 15.0, (major, false), ink, major),
                        writing(9.0, 50.0, 12.0, (minor, false), ink, minor),
                    ];
                    page((*name).into(), text, Vec::new(), C::ThemeFonts(n as u8))
                });
            content(
                "Theme Fonts",
                270.0,
                vec![grid("", (250.0, 58.0), 1, items.collect())],
            )
        }
        Gallery::Spacing => {
            let items = SPACINGS.iter().enumerate();
            let items = items.map(|(n, (name, ..))| word(*name, C::ParagraphSpacing(n as u8)));
            menu_of("Paragraph Spacing", items.collect())
        }
        Gallery::CoverPages => {
            let items = COVER_PAGES.iter().enumerate().map(|(n, name)| {
                let mut bars = Vec::new();
                let mut bar = |x, y, w, h| bars.push((UiRect::new(x, y, w, h), accent));
                let (mut x, mut y, mut color) = (22.0, 52.0, accent);
                match n {
                    1 => {
                        bar(12.0, 36.0, 76.0, 2.0);
                        bar(12.0, 71.0, 76.0, 2.0);
                    }
                    2 => {
                        bar(10.0, 34.0, 80.0, 38.0);
                        color = Color::WHITE;
                        x = 16.0;
                    }
                    3 => {
                        bar(12.0, 30.0, 3.0, 50.0);
                        x = 20.0;
                    }
                    4 => {
                        x = 40.0;
                        y = 84.0;
                    }
                    5 => {
                        for r in [
                            (12.0, 30.0, 76.0, 2.0),
                            (12.0, 72.0, 76.0, 2.0),
                            (12.0, 30.0, 2.0, 44.0),
                            (86.0, 30.0, 2.0, 44.0),
                        ] {
                            bar(r.0, r.1, r.2, r.3);
                        }
                    }
                    _ => {}
                }
                let text = vec![
                    writing(x, y, 14.0, (sans, true), color, "Title"),
                    writing(
                        x,
                        y + 12.0,
                        8.0,
                        (sans, false),
                        if n == 2 { color } else { ink },
                        "Subtitle",
                    ),
                ];
                page((*name).into(), text, bars, C::CoverDesign(n as u8))
            });
            let more = word("Remove Cover Page", C::RemoveCoverPage);
            let sections = vec![
                grid("Built-In", (100.0, 128.0), 3, items.collect()),
                list("More", vec![more]),
            ];
            content("Cover Page", 322.0, sections)
        }
        Gallery::Papers => {
            let items = PAPERS.iter().enumerate();
            let items = items.map(|(n, (name, ..))| word(*name, C::PaperSize(n as u8)));
            let more = word("More Paper Sizes...", C::Form(FormKind::PageSetup));
            menu_of("Size", items.chain([more]).collect())
        }
        _ => {
            let steps = ctrl.doc.undo_stack.undo.iter().rev().take(50).enumerate();
            let items = steps.map(|(n, step)| {
                let label = format!("{}  {}", n + 1, step.label);
                word(label, C::Undo(n as u8 + 1))
            });
            let mut items: Vec<Item> = items.collect();
            if items.is_empty() {
                items.push(Item {
                    label: "Nothing to undo".into(),
                    look: Look::Text,
                    action: WidgetAction::Noop,
                });
            }
            menu_of("Undo up to here", items)
        }
    }
}
