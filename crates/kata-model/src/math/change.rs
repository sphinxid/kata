//! What can be done with the structure around the cursor.

use super::{FracKind, MathEditor, MathExpr, MathNode};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MathChange {
    Fraction(FracKind),
    /// Limits above and below, or at the side.
    LimitsAround(bool),
    /// Shows or takes away the lower limit, subscript or degree.
    Lower(bool),
    /// The same for the upper limit or superscript.
    Upper(bool),
    /// The mark or line to the other side.
    Turn,
    /// A new row, line or part next to that with the cursor.
    InsertRow {
        after: bool,
    },
    InsertColumn {
        after: bool,
    },
    DeleteRow,
    DeleteColumn,
    /// Leaves only what is in it.
    Unwrap,
}

impl MathEditor {
    /// What fits the structure the cursor is in, with the names to show.
    pub fn changes(&self) -> Vec<(&'static str, MathChange)> {
        use MathChange as C;
        let Some(node) = self.around() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        match node {
            MathNode::Frac { kind, .. } => {
                for (name, new) in [
                    ("Change to Stacked Fraction", FracKind::Bar),
                    ("Change to Skewed Fraction", FracKind::Skewed),
                    ("Change to Linear Fraction", FracKind::Linear),
                    ("Remove Fraction Bar", FracKind::NoBar),
                ] {
                    if new != *kind {
                        out.push((name, C::Fraction(new)));
                    }
                }
                out.push(("Remove Fraction", C::Unwrap));
            }
            MathNode::Radical { degree, .. } => {
                out.push(if degree.is_some() {
                    ("Hide Degree", C::Lower(false))
                } else {
                    ("Show Degree", C::Lower(true))
                });
                out.push(("Remove Radical", C::Unwrap));
            }
            MathNode::Script { sub, sup, .. } => {
                if sup.is_none() {
                    out.push(("Add Superscript", C::Upper(true)));
                }
                if sub.is_none() {
                    out.push(("Add Subscript", C::Lower(true)));
                }
                if sub.is_some() {
                    out.push(("Remove Subscript", C::Lower(false)));
                }
                if sup.is_some() {
                    out.push(("Remove Superscript", C::Upper(false)));
                }
            }
            MathNode::Nary {
                lower,
                upper,
                around,
                ..
            } => {
                out.push(if *around {
                    ("Limits at the Side", C::LimitsAround(false))
                } else {
                    ("Limits Above and Below", C::LimitsAround(true))
                });
                out.push(if upper.is_some() {
                    ("Hide Upper Limit", C::Upper(false))
                } else {
                    ("Show Upper Limit", C::Upper(true))
                });
                out.push(if lower.is_some() {
                    ("Hide Lower Limit", C::Lower(false))
                } else {
                    ("Show Lower Limit", C::Lower(true))
                });
            }
            MathNode::Matrix { rows } => {
                out.push(("Insert Row Before", C::InsertRow { after: false }));
                out.push(("Insert Row After", C::InsertRow { after: true }));
                out.push(("Insert Column Before", C::InsertColumn { after: false }));
                out.push(("Insert Column After", C::InsertColumn { after: true }));
                if rows.len() > 1 {
                    out.push(("Delete Row", C::DeleteRow));
                }
                if rows.iter().map(Vec::len).max() > Some(1) {
                    out.push(("Delete Column", C::DeleteColumn));
                }
            }
            MathNode::Lines(lines) => {
                out.push(("Insert Equation Before", C::InsertRow { after: false }));
                out.push(("Insert Equation After", C::InsertRow { after: true }));
                if lines.len() > 1 {
                    out.push(("Delete Equation", C::DeleteRow));
                }
            }
            MathNode::Delim { parts, .. } => {
                out.push(("Insert Argument Before", C::InsertRow { after: false }));
                out.push(("Insert Argument After", C::InsertRow { after: true }));
                if parts.len() > 1 {
                    out.push(("Delete Argument", C::DeleteRow));
                }
                out.push(("Delete Enclosing Characters", C::Unwrap));
            }
            MathNode::Bar { over, .. } => {
                out.push(if *over {
                    ("Bar Under Text", C::Turn)
                } else {
                    ("Bar Over Text", C::Turn)
                });
                out.push(("Remove Bar", C::Unwrap));
            }
            MathNode::Brace { over, .. } => {
                out.push(if *over {
                    ("Character Under Text", C::Turn)
                } else {
                    ("Character Over Text", C::Turn)
                });
                out.push(("Remove Character", C::Unwrap));
            }
            MathNode::Limit { over, .. } => {
                out.push(if *over {
                    ("Limit Under Text", C::Turn)
                } else {
                    ("Limit Over Text", C::Turn)
                });
                out.push(("Remove Limit", C::Unwrap));
            }
            MathNode::Accent { .. } => out.push(("Delete Accent Character", C::Unwrap)),
            MathNode::Boxed(_) => out.push(("Remove Box", C::Unwrap)),
            MathNode::Numbered { .. } => out.push(("Remove Equation Number", C::Unwrap)),
            MathNode::Func { .. } | MathNode::Prescript { .. } => {
                out.push(("Remove Structure", C::Unwrap));
            }
            MathNode::Run(_) | MathNode::Styled { .. } => {}
        }
        out
    }

    /// Does it. Returns `false` if it does not fit the structure.
    pub fn change(&mut self, change: MathChange) -> bool {
        let slot = self.cursor.path.last().map_or(0, |p| p.1);
        if change == MathChange::Unwrap {
            return self.unwrap();
        }
        let new_slot = self.with_around(|node| apply(node, change, slot));
        let Some(Some(slot)) = new_slot else {
            return false;
        };
        let count = self.around().map_or(0, |n| n.slots().len());
        if let Some(last) = self.cursor.path.last_mut() {
            last.1 = slot.min(count.saturating_sub(1));
        }
        self.cursor.at = 0;
        self.cursor.anchor = 0;
        self.repair();
        true
    }

    fn unwrap(&mut self) -> bool {
        let Some(node) = self.around() else {
            return false;
        };
        let keep: Vec<MathExpr> = match node {
            // The number or limit goes, the rest stays.
            MathNode::Limit { base, .. } => vec![base.clone()],
            MathNode::Numbered { body, .. } | MathNode::Radical { body, .. } => vec![body.clone()],
            other => other.slots().into_iter().cloned().collect(),
        };
        let nodes = keep.into_iter().flat_map(|e| e.nodes).collect();
        let Some((unit, _)) = self.cursor.path.pop() else {
            return false;
        };
        self.cursor.anchor = unit;
        self.cursor.at = unit + 1;
        self.remove_selection();
        self.insert(&MathExpr::new(nodes));
        true
    }
}

/// Changes a structure and says in which part the cursor is then.
fn apply(node: &mut MathNode, change: MathChange, slot: usize) -> Option<usize> {
    use MathChange as C;
    let toggle = |part: &mut Option<MathExpr>, show: bool| {
        *part = show.then(|| part.take().unwrap_or_default());
    };
    match (node, change) {
        (MathNode::Frac { kind, .. }, C::Fraction(new)) => {
            *kind = new;
            Some(slot)
        }
        (MathNode::Nary { around, .. }, C::LimitsAround(new)) => {
            *around = new;
            Some(slot)
        }
        (MathNode::Radical { degree, .. }, C::Lower(show)) => {
            toggle(degree, show);
            Some(0)
        }
        (MathNode::Script { sub, .. }, C::Lower(show)) => {
            toggle(sub, show);
            Some(usize::from(show))
        }
        (MathNode::Script { sub, sup, .. }, C::Upper(show)) => {
            toggle(sup, show);
            Some(if show {
                1 + usize::from(sub.is_some())
            } else {
                0
            })
        }
        (MathNode::Nary { lower, upper, .. }, C::Lower(show)) => {
            toggle(lower, show);
            Some(if show {
                0
            } else {
                usize::from(upper.is_some())
            })
        }
        (MathNode::Nary { lower, upper, .. }, C::Upper(show)) => {
            toggle(upper, show);
            Some(usize::from(lower.is_some()) + usize::from(!show && upper.is_some()))
        }
        (MathNode::Bar { over, .. } | MathNode::Limit { over, .. }, C::Turn) => {
            *over = !*over;
            Some(slot)
        }
        (MathNode::Brace { over, mark, .. }, C::Turn) => {
            *over = !*over;
            let pairs = [("⏞", "⏟"), ("⏜", "⏝"), ("⎴", "⎵")];
            if let Some((a, b)) = pairs.iter().find(|(a, b)| a == mark || b == mark) {
                *mark = (if *over { *a } else { *b }).to_string();
            }
            Some(slot)
        }
        (MathNode::Lines(parts) | MathNode::Delim { parts, .. }, C::InsertRow { after }) => {
            let at = slot + usize::from(after);
            parts.insert(at.min(parts.len()), MathExpr::default());
            Some(at)
        }
        (MathNode::Lines(parts) | MathNode::Delim { parts, .. }, C::DeleteRow)
            if parts.len() > 1 && slot < parts.len() =>
        {
            parts.remove(slot);
            Some(slot)
        }
        (MathNode::Matrix { rows }, change) => {
            // Rows may be of different length in files.
            let wide = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
            let (mut row, mut col) = (0, slot);
            while row + 1 < rows.len() && col >= rows[row].len() {
                col -= rows[row].len();
                row += 1;
            }
            for r in rows.iter_mut() {
                r.resize(wide, MathExpr::default());
            }
            match change {
                C::InsertRow { after } => {
                    row += usize::from(after);
                    rows.insert(row, vec![MathExpr::default(); wide]);
                    Some(row * wide + col)
                }
                C::InsertColumn { after } => {
                    col += usize::from(after);
                    for r in rows.iter_mut() {
                        r.insert(col, MathExpr::default());
                    }
                    Some(row * (wide + 1) + col)
                }
                C::DeleteRow if rows.len() > 1 => {
                    rows.remove(row);
                    Some(row.min(rows.len() - 1) * wide + col)
                }
                C::DeleteColumn if wide > 1 => {
                    for r in rows.iter_mut() {
                        r.remove(col);
                    }
                    Some(row * (wide - 1) + col.min(wide - 2))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::MathCursor;

    fn inside(latex: &str, path: &[(usize, usize)]) -> MathEditor {
        let cursor = MathCursor {
            path: path.to_vec(),
            ..MathCursor::default()
        };
        MathEditor::new(MathExpr::parse_linear(latex), cursor)
    }

    #[test]
    fn a_matrix_gets_and_loses_rows_and_columns() {
        let mut e = inside(r"\matrix{a & b \\ c & d}", &[(0, 2)]);
        assert!(e.change(MathChange::InsertRow { after: true }));
        assert_eq!(e.cursor.path, [(0, 4)]);
        assert!(e.change(MathChange::DeleteRow));
        assert!(e.change(MathChange::InsertColumn { after: false }));
        assert_eq!(e.cursor.path, [(0, 3)]);
        assert!(e.change(MathChange::DeleteColumn));
        assert_eq!(e.expr, MathExpr::parse_linear(r"\matrix{a & b \\ c & d}"));
        assert!(e.change(MathChange::DeleteRow));
        assert!(!e.change(MathChange::DeleteRow), "one row stays");
    }

    #[test]
    fn everything_offered_can_be_done() {
        for latex in [
            r"\frac{a}{b}",
            r"\sqrt{a}",
            r"\sqrt[3]{a}",
            r"x_a^b",
            r"x^b",
            r"\sum_a^b c",
            r"\int c",
            r"\matrix{a & b \\ c & d}",
            r"\begin{aligned} a \\ b \end{aligned}",
            r"\left( a \middle| b \right)",
            r"\overline{a}",
            r"\underbrace{a}",
            r"\underset{a}{b}",
            r"\hat{a}",
            r"\boxed{a}",
            r"a \tag{1}",
            r"\sin x",
        ] {
            let e = inside(latex, &[(0, 0)]);
            let changes = e.changes();
            assert!(!changes.is_empty(), "{latex}");
            for (name, change) in changes {
                let mut e = e.clone();
                assert!(e.change(change), "{latex}: {name}");
                assert!(e.expr.row_at(&e.cursor.path).is_some());
            }
        }
    }
}
