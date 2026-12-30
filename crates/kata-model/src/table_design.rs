//! The table designs that come with Word, by the names files use for them.

use kata_primitives::{EighthPt, HalfPt, Line240, Twip};

use crate::style::{
    Alignment, BorderSpec, BorderStyle, ColorValue, FontRef, LineSpacing, ParagraphProps, RunProps,
    ThemeColorSlot, ThemeFontSlot, ToggleProp,
};
use crate::table_style::{CellBorders, TableCondKind, TableCondStyle, TableStyleDef};

const ACCENTS: [ThemeColorSlot; 6] = [
    ThemeColorSlot::Accent1,
    ThemeColorSlot::Accent2,
    ThemeColorSlot::Accent3,
    ThemeColorSlot::Accent4,
    ThemeColorSlot::Accent5,
    ThemeColorSlot::Accent6,
];

/// Designs that do not come in several colors.
const PLAIN: [&str; 7] = [
    "Table Grid",
    "Table Grid Light",
    "Plain Table 1",
    "Plain Table 2",
    "Plain Table 3",
    "Plain Table 4",
    "Plain Table 5",
];

const COLORED: [&str; 14] = [
    "Grid Table 1 Light",
    "Grid Table 2",
    "Grid Table 3",
    "Grid Table 4",
    "Grid Table 5 Dark",
    "Grid Table 6 Colorful",
    "Grid Table 7 Colorful",
    "List Table 1 Light",
    "List Table 2",
    "List Table 3",
    "List Table 4",
    "List Table 5 Dark",
    "List Table 6 Colorful",
    "List Table 7 Colorful",
];

fn id_of(name: &str) -> String {
    let (base, accent) = name.split_once(" Accent ").unwrap_or((name, ""));
    let base: String = base.chars().filter(|c| *c != ' ').collect();
    if accent.is_empty() {
        base
    } else {
        format!("{base}-Accent{accent}")
    }
}

/// Names of all designs, in the three groups Word shows.
pub fn design_groups() -> [(&'static str, Vec<String>); 3] {
    let colored = |kind: &str| {
        let of_kind: Vec<&str> = COLORED
            .into_iter()
            .filter(|n| n.starts_with(kind))
            .collect();
        (0..=ACCENTS.len())
            .flat_map(|accent| {
                of_kind.iter().map(move |name| match accent {
                    0 => (*name).to_string(),
                    n => format!("{name} Accent {n}"),
                })
            })
            .collect()
    };
    [
        ("Plain Tables", PLAIN.map(str::to_string).to_vec()),
        ("Grid Tables", colored("Grid")),
        ("List Tables", colored("List")),
    ]
}

/// Whether a style of this id comes with Word.
pub fn is_design(id: &str) -> bool {
    design_groups()
        .iter()
        .any(|(_, names)| names.iter().any(|n| id_of(n) == id))
}

/// The colors a design is made of.
struct Palette {
    accent: Option<ThemeColorSlot>,
}

impl Palette {
    /// The color itself, or black.
    fn full(&self) -> ColorValue {
        self.tinted(None)
    }

    fn tinted(&self, tint: Option<u8>) -> ColorValue {
        ColorValue::Theme {
            slot: self.accent.unwrap_or(ThemeColorSlot::Dark1),
            tint,
            shade: None,
        }
    }

    /// For letters.
    fn dark(&self) -> ColorValue {
        ColorValue::Theme {
            slot: self.accent.unwrap_or(ThemeColorSlot::Dark1),
            tint: None,
            shade: self.accent.map(|_| 0xBF),
        }
    }
}

const LIGHT: u8 = 0x33;
const MEDIUM: u8 = 0x66;
const STRONG: u8 = 0x99;

fn white() -> ColorValue {
    ColorValue::Theme {
        slot: ThemeColorSlot::Light1,
        tint: None,
        shade: None,
    }
}

fn gray(shade: u8) -> ColorValue {
    ColorValue::Theme {
        slot: ThemeColorSlot::Light1,
        tint: None,
        shade: Some(shade),
    }
}

// Sides of cells are optional, and this is what they are set to.
#[allow(clippy::unnecessary_wraps)]
fn line(style: BorderStyle, eighths: u16, color: ColorValue) -> Option<BorderSpec> {
    Some(BorderSpec {
        style,
        width: EighthPt(eighths),
        color,
        space_pt: 0,
    })
}

fn thin(color: ColorValue) -> Option<BorderSpec> {
    line(BorderStyle::Single, 4, color)
}

fn no_line() -> BorderSpec {
    BorderSpec {
        style: BorderStyle::None,
        width: EighthPt(0),
        color: ColorValue::Auto,
        space_pt: 0,
    }
}

fn bold() -> RunProps {
    RunProps {
        bold: ToggleProp::ToggleOn,
        ..RunProps::default()
    }
}

fn bold_in(color: ColorValue) -> RunProps {
    RunProps {
        color: Some(color),
        ..bold()
    }
}

/// Italic letters of the heading font, for the first row and column.
fn heading() -> RunProps {
    RunProps {
        italic: ToggleProp::ToggleOn,
        size: Some(HalfPt(26)),
        font: Some(FontRef::Theme(ThemeFontSlot::MajorAscii)),
        ..RunProps::default()
    }
}

fn filled(shading: ColorValue) -> TableCondStyle {
    TableCondStyle {
        shading: Some(shading),
        ..TableCondStyle::default()
    }
}

fn letters(rpr: RunProps) -> TableCondStyle {
    TableCondStyle {
        rpr,
        ..TableCondStyle::default()
    }
}

struct Builder {
    def: TableStyleDef,
}

impl Builder {
    fn set(&mut self, kind: TableCondKind, look: TableCondStyle) {
        self.def.conditionals.insert(kind, look);
    }

    /// Lines between the cells, across and down, and those around the table.
    fn lines(
        &mut self,
        across: Option<BorderSpec>,
        down: Option<BorderSpec>,
        outline: CellBorders,
    ) {
        let whole = self
            .def
            .conditionals
            .entry(TableCondKind::WholeTable)
            .or_default();
        whole.borders = CellBorders {
            top: across.clone(),
            bottom: across,
            left: down.clone(),
            right: down,
        };
        if outline != whole.borders {
            self.def.outer_borders = outline;
        }
    }

    fn bands(&mut self, color: ColorValue) {
        self.set(TableCondKind::Band1Horz, filled(color.clone()));
        self.set(TableCondKind::Band1Vert, filled(color));
    }

    /// Bold first and last row and column, with lines next to the rows.
    fn ends(&mut self, below_first: Option<BorderSpec>, above_last: Option<BorderSpec>) {
        let mut first = letters(bold());
        first.borders.bottom = below_first;
        self.set(TableCondKind::FirstRow, first);
        let mut last = letters(bold());
        last.borders.top = above_last;
        self.set(TableCondKind::LastRow, last);
        self.set(TableCondKind::FirstCol, letters(bold()));
        self.set(TableCondKind::LastCol, letters(bold()));
    }

    /// White letters on the color for the first row.
    fn dark_head(&mut self, color: &ColorValue) {
        let mut first = filled(color.clone());
        first.rpr = bold_in(white());
        first.borders = CellBorders {
            top: thin(color.clone()),
            bottom: thin(color.clone()),
            left: Some(no_line()),
            right: Some(no_line()),
        };
        self.set(TableCondKind::FirstRow, first);
    }

    fn whole_letters(&mut self, color: ColorValue) {
        let whole = self
            .def
            .conditionals
            .entry(TableCondKind::WholeTable)
            .or_default();
        whole.rpr.color = Some(color);
    }

    /// Headings in italics outside of the grid.
    fn open_ends(&mut self, border: Option<BorderSpec>) {
        let right = ParagraphProps {
            alignment: Some(Alignment::Right),
            ..ParagraphProps::default()
        };
        let bare = |borders: CellBorders, ppr: ParagraphProps| TableCondStyle {
            shading: Some(white()),
            borders,
            rpr: RunProps {
                italic: ToggleProp::ToggleOn,
                ..RunProps::default()
            },
            ppr,
        };
        let mut row = CellBorders::all(no_line());
        row.bottom.clone_from(&border);
        let mut first = bare(row, ParagraphProps::default());
        first.rpr = bold();
        self.set(TableCondKind::FirstRow, first);
        let mut row = CellBorders::all(no_line());
        row.top.clone_from(&border);
        let mut last = bare(row, ParagraphProps::default());
        last.rpr = bold();
        self.set(TableCondKind::LastRow, last);
        let mut side = CellBorders::all(no_line());
        side.right.clone_from(&border);
        self.set(TableCondKind::FirstCol, bare(side, right));
        let mut side = CellBorders::all(no_line());
        side.left = border;
        self.set(
            TableCondKind::LastCol,
            bare(side, ParagraphProps::default()),
        );
    }

    /// Larger headings with a line next to them.
    fn heading_ends(&mut self, border: Option<&BorderSpec>) {
        for kind in [
            TableCondKind::FirstRow,
            TableCondKind::LastRow,
            TableCondKind::FirstCol,
            TableCondKind::LastCol,
        ] {
            let mut look = letters(heading());
            look.shading = Some(white());
            let side = match kind {
                TableCondKind::FirstRow => &mut look.borders.bottom,
                TableCondKind::LastRow => &mut look.borders.top,
                TableCondKind::FirstCol => &mut look.borders.right,
                _ => &mut look.borders.left,
            };
            *side = border.cloned();
            if kind == TableCondKind::FirstCol {
                look.ppr.alignment = Some(Alignment::Right);
            }
            self.set(kind, look);
        }
    }
}

fn top_and_bottom(line: Option<BorderSpec>) -> CellBorders {
    CellBorders {
        top: line.clone(),
        bottom: line,
        left: None,
        right: None,
    }
}

/// Makes the design with this name as files write it, such as `Grid Table 4 Accent 1`.
pub fn design(name: &str) -> Option<TableStyleDef> {
    let (base, accent) = name.split_once(" Accent ").unwrap_or((name, ""));
    let known = if accent.is_empty() {
        PLAIN.contains(&base) || COLORED.contains(&base)
    } else {
        COLORED.contains(&base)
    };
    if !known {
        return None;
    }
    let slot = accent
        .parse::<usize>()
        .ok()
        .and_then(|n| ACCENTS.get(n.wrapping_sub(1)).copied());
    if slot.is_none() && !accent.is_empty() {
        return None;
    }
    let p = Palette { accent: slot };
    let whole = TableCondStyle {
        ppr: ParagraphProps {
            space_after: Some(Twip::ZERO),
            line_spacing: Some(LineSpacing::Auto(Line240(240))),
            ..ParagraphProps::default()
        },
        ..TableCondStyle::default()
    };
    let mut b = Builder {
        def: TableStyleDef {
            id: id_of(name),
            name: name.to_string(),
            conditionals: [(TableCondKind::WholeTable, whole)].into(),
            outer_borders: CellBorders::default(),
        },
    };
    let strong = || p.tinted(Some(STRONG));
    let every = |b: &mut Builder, line: Option<BorderSpec>| {
        let outline = line.clone().map(CellBorders::all).unwrap_or_default();
        b.lines(line.clone(), line, outline);
    };
    let double = |color| line(BorderStyle::Double, 4, color);
    match base {
        "Table Grid" => every(&mut b, thin(ColorValue::Auto)),
        "Table Grid Light" => every(&mut b, thin(gray(0xBF))),
        "Plain Table 1" => {
            every(&mut b, thin(gray(0xBF)));
            b.ends(None, double(gray(0xBF)));
            b.bands(gray(0xF2));
        }
        "Plain Table 2" => {
            let edge = thin(p.tinted(Some(0x80)));
            b.lines(None, None, top_and_bottom(edge.clone()));
            b.ends(edge.clone(), edge.clone());
            for (kind, borders) in [
                (TableCondKind::Band1Horz, top_and_bottom(edge.clone())),
                (
                    TableCondKind::Band1Vert,
                    CellBorders {
                        left: edge.clone(),
                        right: edge,
                        ..CellBorders::default()
                    },
                ),
            ] {
                b.set(
                    kind,
                    TableCondStyle {
                        borders,
                        ..TableCondStyle::default()
                    },
                );
            }
        }
        "Plain Table 3" | "Plain Table 4" => {
            b.ends(None, None);
            if base.ends_with('3') {
                let edge = thin(p.tinted(Some(0x80)));
                for look in b.def.conditionals.values_mut().skip(1) {
                    look.rpr.all_caps = ToggleProp::ToggleOn;
                }
                if let Some(first) = b.def.conditionals.get_mut(&TableCondKind::FirstRow) {
                    first.borders.bottom.clone_from(&edge);
                }
                if let Some(first) = b.def.conditionals.get_mut(&TableCondKind::FirstCol) {
                    first.borders.right = edge;
                }
            }
            b.bands(gray(0xF2));
        }
        "Plain Table 5" => {
            b.heading_ends(thin(p.tinted(Some(0x80))).as_ref());
            b.bands(gray(0xF2));
        }
        "Grid Table 1 Light" => {
            every(&mut b, thin(p.tinted(Some(MEDIUM))));
            b.ends(line(BorderStyle::Single, 12, strong()), double(strong()));
        }
        "Grid Table 2" => {
            let edge = thin(strong());
            b.lines(edge.clone(), edge.clone(), top_and_bottom(edge));
            b.ends(line(BorderStyle::Single, 12, strong()), double(strong()));
            b.bands(p.tinted(Some(LIGHT)));
        }
        "Grid Table 3" | "Grid Table 7 Colorful" => {
            every(&mut b, thin(strong()));
            b.open_ends(thin(strong()));
            b.bands(p.tinted(Some(LIGHT)));
        }
        "Grid Table 4" => {
            every(&mut b, thin(strong()));
            b.ends(None, double(p.full()));
            b.dark_head(&p.full());
            b.bands(p.tinted(Some(LIGHT)));
        }
        "Grid Table 5 Dark" => {
            every(&mut b, thin(white()));
            if let Some(whole) = b.def.conditionals.get_mut(&TableCondKind::WholeTable) {
                whole.shading = Some(p.tinted(Some(LIGHT)));
            }
            for kind in [
                TableCondKind::FirstRow,
                TableCondKind::LastRow,
                TableCondKind::FirstCol,
                TableCondKind::LastCol,
            ] {
                let mut look = filled(p.full());
                look.rpr = bold_in(white());
                b.set(kind, look);
            }
            b.bands(p.tinted(Some(MEDIUM)));
        }
        "Grid Table 6 Colorful" => {
            every(&mut b, thin(strong()));
            b.ends(line(BorderStyle::Single, 12, strong()), double(strong()));
            b.bands(p.tinted(Some(LIGHT)));
        }
        "List Table 1 Light" => {
            b.ends(thin(strong()), thin(strong()));
            b.bands(p.tinted(Some(LIGHT)));
        }
        "List Table 2" => {
            let edge = thin(strong());
            b.lines(edge.clone(), None, top_and_bottom(edge));
            b.ends(None, None);
            b.bands(p.tinted(Some(LIGHT)));
        }
        "List Table 3" => {
            let edge = thin(p.full());
            b.lines(
                None,
                None,
                edge.clone().map(CellBorders::all).unwrap_or_default(),
            );
            b.ends(None, double(p.full()));
            b.dark_head(&p.full());
            b.set(
                TableCondKind::Band1Horz,
                TableCondStyle {
                    borders: top_and_bottom(edge),
                    ..TableCondStyle::default()
                },
            );
        }
        "List Table 4" => {
            let edge = thin(strong());
            let outline = edge.clone().map(CellBorders::all).unwrap_or_default();
            b.lines(edge, None, outline);
            b.ends(None, double(strong()));
            b.dark_head(&p.full());
            b.bands(p.tinted(Some(LIGHT)));
        }
        "List Table 5 Dark" => {
            b.whole_letters(white());
            if let Some(whole) = b.def.conditionals.get_mut(&TableCondKind::WholeTable) {
                whole.shading = Some(p.full());
            }
            b.ends(line(BorderStyle::Single, 18, white()), thin(white()));
            b.set(
                TableCondKind::Band1Horz,
                TableCondStyle {
                    borders: top_and_bottom(thin(white())),
                    ..TableCondStyle::default()
                },
            );
            if let Some(first) = b.def.conditionals.get_mut(&TableCondKind::FirstCol) {
                first.borders.right = thin(white());
            }
        }
        "List Table 6 Colorful" => {
            b.lines(None, None, top_and_bottom(thin(p.full())));
            b.ends(thin(p.full()), double(p.full()));
            b.bands(p.tinted(Some(LIGHT)));
        }
        "List Table 7 Colorful" => {
            b.heading_ends(thin(p.full()).as_ref());
            b.bands(p.tinted(Some(LIGHT)));
        }
        _ => {}
    }
    if base.ends_with("Colorful") {
        b.whole_letters(p.dark());
    }
    Some(b.def)
}

/// The design with this style id.
pub fn design_by_id(id: &str) -> Option<TableStyleDef> {
    design_groups()
        .iter()
        .flat_map(|(_, names)| names)
        .find(|n| id_of(n) == id)
        .and_then(|n| design(n))
}
