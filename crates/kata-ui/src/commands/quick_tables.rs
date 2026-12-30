//! Ready-made tables: a calendar and tables with something to start from.

use chrono::Datelike;
use kata_model::table_design::design;
use kata_model::{Alignment, Paragraph, RunProps, ToggleProp};

use crate::controller::AppController;

/// Name, design, and the text row by row.
pub(crate) struct QuickTable {
    pub name: &'static str,
    pub design: &'static str,
    pub rows: &'static [&'static [&'static str]],
    /// Header row, total row, first column, last column, banded rows, banded columns
    pub parts: [bool; 6],
}

pub(crate) const QUICK_TABLES: [QuickTable; 5] = [
    QuickTable {
        name: "Calendar of this month",
        design: "Grid Table 1 Light Accent 1",
        rows: &[],
        parts: [true, false, false, false, false, false],
    },
    QuickTable {
        name: "Matrix",
        design: "Table Grid",
        rows: &[
            &["City or Town", "Point A", "Point B", "Point C", "Point D"],
            &["Point A", "\u{2014}", "", "", ""],
            &["Point B", "87", "\u{2014}", "", ""],
            &["Point C", "64", "56", "\u{2014}", ""],
            &["Point D", "37", "32", "91", "\u{2014}"],
        ],
        parts: [true, false, true, false, false, false],
    },
    QuickTable {
        name: "Tabular list",
        design: "Plain Table 2",
        rows: &[
            &["Item", "Needed"],
            &["Books", "1"],
            &["Magazines", "3"],
            &["Notebooks", "1"],
            &["Paper pads", "1"],
            &["Pens", "3"],
            &["Pencils", "2"],
        ],
        parts: [true, false, false, false, true, false],
    },
    QuickTable {
        name: "Table with totals",
        design: "Grid Table 4 Accent 1",
        rows: &[
            &["", "Quarter 1", "Quarter 2", "Quarter 3", "Quarter 4"],
            &["Product A", "", "", "", ""],
            &["Product B", "", "", "", ""],
            &["Product C", "", "", "", ""],
            &["Total", "", "", "", ""],
        ],
        parts: [true, true, true, false, true, false],
    },
    QuickTable {
        name: "Table with subheads",
        design: "List Table 3 Accent 1",
        rows: &[
            &["Course", "New students", "Graduating students", "Change"],
            &["Undergraduate", "", "", ""],
            &["Course 1", "110", "103", "+7"],
            &["Course 2", "223", "214", "+9"],
            &["Graduate", "", "", ""],
            &["Course 3", "24", "20", "+4"],
            &["Total", "357", "337", "20"],
        ],
        parts: [true, true, true, false, true, false],
    },
];

/// The weeks of a month, from Sunday on, below the names of the days.
fn calendar(year: i32, month: u32) -> Vec<Vec<String>> {
    let day = |d| chrono::NaiveDate::from_ymd_opt(year, month, d);
    let names = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let mut rows = vec![names.map(String::from).to_vec()];
    let start = day(1).map_or(0, |d| d.weekday().num_days_from_sunday() as usize);
    let count = (28..=31).rev().find(|d| day(*d).is_some()).unwrap_or(28) as usize;
    let mut n = 0;
    while n < start + count {
        let week = (n..n + 7).map(|n| match n.checked_sub(start) {
            Some(d) if d < count => (d + 1).to_string(),
            _ => String::new(),
        });
        rows.push(week.collect());
        n += 7;
    }
    rows
}

impl AppController {
    pub(crate) fn insert_quick_table(&mut self, n: usize) {
        let Some(quick) = QUICK_TABLES.get(n) else {
            return;
        };
        let texts: Vec<Vec<String>> = if quick.rows.is_empty() {
            let today = chrono::Local::now().date_naive();
            calendar(today.year(), today.month())
        } else {
            let rows = quick.rows.iter();
            rows.map(|r| r.iter().map(|t| (*t).to_string()).collect())
                .collect()
        };
        let mut made = self.make_table(&texts, self.room_for_table());
        let style = design(quick.design);
        let t = &mut made.table;
        t.style_id = style.as_ref().map(|s| s.id.clone());
        [
            t.first_row,
            t.last_row,
            t.first_col,
            t.last_col,
            t.band_rows,
            t.band_cols,
        ] = quick.parts;
        let columns = t.column_count();
        // Numbers stand at the right.
        for (n, p) in made.paragraphs.iter_mut().enumerate() {
            let number = |p: &Paragraph| {
                p.plain_text()
                    .starts_with(|c: char| "+0123456789".contains(c))
            };
            if n % columns > 0 && (number(p) || n < columns) || quick.rows.is_empty() {
                p.props.alignment = Some(Alignment::Right);
            }
            let sub = matches!(p.plain_text().as_str(), "Undergraduate" | "Graduate");
            if sub && let Some(run) = p.runs.first_mut() {
                run.props = RunProps {
                    italic: ToggleProp::ToggleOn,
                    ..RunProps::default()
                };
            }
        }
        self.insert_table("Quick Table", made.table, made.paragraphs, style);
    }
}

#[cfg(test)]
mod tests {
    use super::calendar;

    #[test]
    fn a_calendar_starts_on_the_right_day() {
        // The first of February 2026 is a Sunday, and that month has 28 days.
        let rows = calendar(2026, 2);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[1][0], "1");
        assert_eq!(rows[4][6], "28");
        // The first of August 2026 is a Saturday.
        let rows = calendar(2026, 8);
        assert_eq!(rows.len(), 7);
        assert_eq!((rows[1][5].as_str(), rows[1][6].as_str()), ("", "1"));
        assert_eq!(rows[6][1], "31");
    }
}
