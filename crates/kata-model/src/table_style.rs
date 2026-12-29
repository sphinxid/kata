use std::collections::BTreeMap;
use std::ops::Range;

use kata_primitives::{Color, EighthPt};
use serde::{Deserialize, Serialize};

use crate::style::{
    BorderSpec, BorderStyle, ColorValue, RunProps, Theme, ThemeColorSlot, ToggleProp,
};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TableAutoFit {
    #[default]
    Fixed,
    Contents,
    Window,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CellVerticalAlign {
    #[default]
    Top,
    Center,
    Bottom,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CellBorders {
    pub top: Option<BorderSpec>,
    pub bottom: Option<BorderSpec>,
    pub left: Option<BorderSpec>,
    pub right: Option<BorderSpec>,
}

impl CellBorders {
    pub fn all(spec: BorderSpec) -> Self {
        Self {
            top: Some(spec.clone()),
            bottom: Some(spec.clone()),
            left: Some(spec.clone()),
            right: Some(spec),
        }
    }

    /// The sides that lie on the outline of a table with `size` rows and columns, for the cell
    /// covering the given ranges.
    #[must_use]
    pub fn on_outline(&self, row: usize, cols: Range<usize>, size: (usize, usize)) -> Self {
        Self {
            top: self.top.clone().filter(|_| row == 0),
            bottom: self.bottom.clone().filter(|_| row + 1 == size.0),
            left: self.left.clone().filter(|_| cols.start == 0),
            right: self.right.clone().filter(|_| cols.end == size.1),
        }
    }

    pub fn merge_from(&mut self, higher: &Self) {
        if higher.top.is_some() {
            self.top.clone_from(&higher.top);
        }
        if higher.bottom.is_some() {
            self.bottom.clone_from(&higher.bottom);
        }
        if higher.left.is_some() {
            self.left.clone_from(&higher.left);
        }
        if higher.right.is_some() {
            self.right.clone_from(&higher.right);
        }
    }
}

/// OOXML `tblStylePr` conditional regions ordered from lowest -> highest precedence (`TC-STY-005`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TableCondKind {
    WholeTable,
    Band1Vert,
    Band2Vert,
    Band1Horz,
    Band2Horz,
    FirstCol,
    LastCol,
    FirstRow,
    LastRow,
    NeCell,
    NwCell,
    SeCell,
    SwCell,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableCondStyle {
    pub shading: Option<ColorValue>,
    pub borders: CellBorders,
    pub rpr: RunProps,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableStyleDef {
    pub id: String,
    pub name: String,
    pub conditionals: BTreeMap<TableCondKind, TableCondStyle>,
    /// Overrides the whole-table borders along the outline of the table.
    #[serde(default)]
    pub outer_borders: CellBorders,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TableStyleFlags {
    pub first_row: bool,
    pub last_row: bool,
    pub first_col: bool,
    pub last_col: bool,
    pub band_rows: bool,
    pub band_cols: bool,
}

impl Default for TableStyleFlags {
    fn default() -> Self {
        Self {
            first_row: true,
            last_row: false,
            first_col: true,
            last_col: false,
            band_rows: true,
            band_cols: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolvedCellStyle {
    pub shading: Option<Color>,
    pub borders: CellBorders,
    pub rpr_override: RunProps,
}

impl TableStyleDef {
    /// Built-in default Word `TableGrid` style (single 0.5pt black borders).
    pub fn table_grid() -> Self {
        let mut conditionals = BTreeMap::new();
        let grid_border = BorderSpec {
            style: BorderStyle::Single,
            width: EighthPt(4),
            color: ColorValue::Rgb(Color::rgb(0xBF, 0xBF, 0xBF)),
            space_pt: 0,
        };
        conditionals.insert(
            TableCondKind::WholeTable,
            TableCondStyle {
                shading: None,
                borders: CellBorders::all(grid_border),
                rpr: RunProps::default(),
            },
        );
        Self {
            id: "TableGrid".to_string(),
            name: "Table Grid".to_string(),
            conditionals,
            outer_borders: CellBorders::default(),
        }
    }

    /// Built-in corporate banded table style with header & corner rules.
    pub fn grid_table_accent1() -> Self {
        let mut def = Self::table_grid();
        def.id = "GridTable4-Accent1".to_string();
        def.name = "Grid Table 4 - Accent 1".to_string();
        def.conditionals.insert(
            TableCondKind::Band1Horz,
            TableCondStyle {
                shading: Some(ColorValue::Theme {
                    slot: ThemeColorSlot::Accent1,
                    tint: Some(0x33),
                    shade: None,
                }),
                ..TableCondStyle::default()
            },
        );
        def.conditionals.insert(
            TableCondKind::FirstRow,
            TableCondStyle {
                shading: Some(ColorValue::Theme {
                    slot: ThemeColorSlot::Accent1,
                    tint: None,
                    shade: None,
                }),
                rpr: RunProps {
                    bold: ToggleProp::ToggleOn,
                    color: Some(ColorValue::Rgb(Color::WHITE)),
                    ..RunProps::default()
                },
                ..TableCondStyle::default()
            },
        );
        def
    }

    /// Resolves conditional cell formatting strictly per OOXML priority order (`TC-STY-005`):
    /// `WholeTable` -> `BandVert` -> `BandHorz` -> `FirstCol`/`LastCol` -> `FirstRow`/`LastRow` -> Corners.
    pub fn resolve_cell(
        &self,
        row_idx: usize,
        row_count: usize,
        col_idx: usize,
        col_count: usize,
        flags: TableStyleFlags,
        theme: &Theme,
    ) -> ResolvedCellStyle {
        let mut active = Vec::new();
        active.push(TableCondKind::WholeTable);

        if flags.band_cols {
            let eff_col = if flags.first_col {
                col_idx.saturating_sub(1)
            } else {
                col_idx
            };
            if (!flags.first_col || col_idx > 0) && (!flags.last_col || col_idx + 1 < col_count) {
                active.push(if eff_col.is_multiple_of(2) {
                    TableCondKind::Band1Vert
                } else {
                    TableCondKind::Band2Vert
                });
            }
        }

        if flags.band_rows {
            let eff_row = if flags.first_row {
                row_idx.saturating_sub(1)
            } else {
                row_idx
            };
            if (!flags.first_row || row_idx > 0) && (!flags.last_row || row_idx + 1 < row_count) {
                active.push(if eff_row.is_multiple_of(2) {
                    TableCondKind::Band1Horz
                } else {
                    TableCondKind::Band2Horz
                });
            }
        }

        let is_first_col = flags.first_col && col_idx == 0;
        let is_last_col = flags.last_col && col_idx + 1 == col_count;
        let is_first_row = flags.first_row && row_idx == 0;
        let is_last_row = flags.last_row && row_idx + 1 == row_count;

        if is_first_col {
            active.push(TableCondKind::FirstCol);
        }
        if is_last_col {
            active.push(TableCondKind::LastCol);
        }
        if is_first_row {
            active.push(TableCondKind::FirstRow);
        }
        if is_last_row {
            active.push(TableCondKind::LastRow);
        }
        // Corner overrides have the highest conditional priority!
        if is_first_row && is_first_col {
            active.push(TableCondKind::NwCell);
        }
        if is_first_row && is_last_col {
            active.push(TableCondKind::NeCell);
        }
        if is_last_row && is_first_col {
            active.push(TableCondKind::SwCell);
        }
        if is_last_row && is_last_col {
            active.push(TableCondKind::SeCell);
        }

        let mut resolved = ResolvedCellStyle::default();
        for cond in active {
            if let Some(layer) = self.conditionals.get(&cond) {
                if let Some(sh) = &layer.shading {
                    resolved.shading = Some(sh.resolve(theme, Color::TRANSPARENT));
                }
                resolved.borders.merge_from(&layer.borders);
                resolved.rpr_override.apply_delta(&layer.rpr);
            }
            if cond == TableCondKind::WholeTable {
                resolved.borders.merge_from(&self.outer_borders.on_outline(
                    row_idx,
                    col_idx..col_idx + 1,
                    (row_count, col_count),
                ));
            }
        }
        resolved
    }
}

/// Resolves conflicting borders on a shared edge strictly per OOXML §17.4.40 (`TC-TBL-006`):
/// 1. Non-`None` beats `None`
/// 2. Higher border style rank (`Double` > `Thick` > `Single` > `Dashed` > `Dotted`)
/// 3. Larger border width (`EighthPt`)
/// 4. Darker color (lower perceived luminance) wins tie-break
pub fn resolve_border_conflict(
    a: Option<&BorderSpec>,
    b: Option<&BorderSpec>,
    theme: &Theme,
) -> Option<BorderSpec> {
    let a = a.filter(|x| x.style != BorderStyle::None);
    let b = b.filter(|x| x.style != BorderStyle::None);
    match (a, b) {
        (None, None) => None,
        (Some(x), None) | (None, Some(x)) => Some(x.clone()),
        (Some(x), Some(y)) => {
            let key = |spec: &BorderSpec| {
                let style_rank: u8 = match spec.style {
                    BorderStyle::None => 0,
                    BorderStyle::Dotted => 1,
                    BorderStyle::Dashed => 2,
                    BorderStyle::Single => 3,
                    BorderStyle::Thick => 4,
                    BorderStyle::Double => 5,
                };
                let c = spec.color.resolve(theme, Color::BLACK);
                // Perceived brightness (lower = darker => invert so darker has higher score)
                let brightness = u32::from(c.r) * 299 + u32::from(c.g) * 587 + u32::from(c.b) * 114;
                let darkness = u32::MAX - brightness;
                (style_rank, spec.width.0, darkness)
            };
            if key(x) >= key(y) {
                Some(x.clone())
            } else {
                Some(y.clone())
            }
        }
    }
}
