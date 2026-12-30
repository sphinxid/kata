//! Dialogs for mail merge: recipients, address blocks, greetings, rules and finishing.

use std::path::{Path, PathBuf};

use kata_model::field::quoted;
use kata_model::{
    AddressPart, Comparison, Document, FieldCode, FieldFlags, FilterRule, InlineKind, MergeKind,
    MergeSettings, RecipientList, Run, RunProps, SortKey,
};

use super::{FormData, FormKind};
use crate::controller::AppController;
use crate::file_panel::FilePanelMode;
use crate::files::short_name;
use crate::form::{Form, Input, Key, Sample, Unit};
use crate::grid::Grid;
use crate::mailing::{field_name, nested_field};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MergeRule {
    Ask,
    FillIn,
    If,
    NextIf,
    SkipIf,
    Set,
}

impl MergeRule {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Ask => "Ask",
            Self::FillIn => "Fill-in",
            Self::If => "If...Then...Else",
            Self::NextIf => "Next Record If",
            Self::SkipIf => "Skip Record If",
            Self::Set => "Set Bookmark",
        }
    }
}

/// The recipients as the open dialog has them; only OK makes that count.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MergeDraft {
    pub how: MergeSettings,
    pub list: RecipientList,
    /// Which entry each row of the table on the screen shows
    pub rows: Vec<usize>,
}

const MATCH: [Key; 16] = [
    "m0", "m1", "m2", "m3", "m4", "m5", "m6", "m7", "m8", "m9", "m10", "m11", "m12", "m13", "m14",
    "m15",
];
/// Whether "or" joins a rule to the one before, its column, comparison and value
const RULES: [[Key; 4]; 5] = [
    ["", "c0", "w0", "v0"],
    ["o1", "c1", "w1", "v1"],
    ["o2", "c2", "w2", "v2"],
    ["o3", "c3", "w3", "v3"],
    ["o4", "c4", "w4", "v4"],
];
const SORTS: [[Key; 2]; 3] = [["s0", "d0"], ["s1", "d1"], ["s2", "d2"]];
const ANSWERS: [Key; 8] = ["q0", "q1", "q2", "q3", "q4", "q5", "q6", "q7"];

/// How names can be written, and the code for it.
const NAMES: [(&str, &str); 7] = [
    (
        "Joshua Randall Jr.",
        "<<_FIRST0_>><< _LAST0_>><< _SUFFIX0_>>",
    ),
    (
        "Joshua Q. Randall Jr.",
        "<<_FIRST0_>><< _MIDDLE0_>><< _LAST0_>><< _SUFFIX0_>>",
    ),
    (
        "Mr. Joshua Randall Jr.",
        "<<_TITLE0_ >><<_FIRST0_>><< _LAST0_>><< _SUFFIX0_>>",
    ),
    (
        "Mr. Joshua Q. Randall Jr.",
        "<<_TITLE0_ >><<_FIRST0_>><< _MIDDLE0_>><< _LAST0_>><< _SUFFIX0_>>",
    ),
    ("Mr. Randall", "<<_TITLE0_ >><<_LAST0_>>"),
    ("Josh (nickname)", "<<_NICK0_>>"),
    ("Joshua", "<<_FIRST0_>>"),
];
const POSTAL: &str = "<<\n_STREET1_>><<\n_STREET2_>><<\n_CITY_>><<, _STATE_>><< _POSTAL_>>";
const NONE: &str = "(none)";

/// Someone to show if there is no list yet.
fn example() -> RecipientList {
    let columns = [
        "Title",
        "First Name",
        "Middle Name",
        "Last Name",
        "Suffix",
        "Nickname",
        "Company",
        "Address 1",
        "City",
        "State",
        "Postal Code",
        "Country",
    ];
    let row = [
        "Mr.",
        "Joshua",
        "Q.",
        "Randall",
        "Jr.",
        "Josh",
        "Blue Sky Airlines",
        "1 Airport Way",
        "Kitty Hawk",
        "NC",
        "27700",
        "United States",
    ];
    let own = |list: &[&str]| list.iter().map(|s| (*s).to_string()).collect();
    RecipientList {
        columns: own(&columns),
        rows: vec![own(&row)],
    }
}

fn columns_and_none(list: &RecipientList) -> Vec<String> {
    let mut out = vec![NONE.to_string()];
    out.extend(list.columns.iter().cloned());
    out
}

impl AppController {
    // -------------------------------------------------------------------------------- the list

    pub(super) fn pick_list_form(&self) -> Form {
        let mut f = Form::new(FormKind::PickList, "Select Table", 420.0);
        f.note("The file has more than one list. Which one holds the recipients?");
        let names = self
            .mail
            .lists
            .iter()
            .map(|l| format!("{} ({} rows)", l.name, l.list.rows.len()));
        f.list("lists", "", 12, 8, names, Some(0));
        f
    }

    pub(super) fn apply_pick_list(&mut self, f: &Form) {
        let mut lists = std::mem::take(&mut self.mail.lists);
        let at = f.chosen("lists").unwrap_or(0);
        if at < lists.len() {
            let path = PathBuf::from(std::mem::take(&mut self.mail.source));
            self.use_recipients(&path, lists.swap_remove(at));
        }
    }

    /// A new list, or the entries of the one in use.
    pub(super) fn list_form(&self, edit: bool) -> Form {
        let title = if edit {
            "Edit Data Source"
        } else {
            "New Address List"
        };
        let mut f = Form::new(FormKind::NewList, title, 760.0);
        let (columns, rows) = if edit {
            let list = &self.mail.list;
            (list.columns.clone(), list.rows.clone())
        } else {
            let columns = RecipientList::USUAL_COLUMNS.map(str::to_string);
            (columns.to_vec(), Vec::new())
        };
        f.note(
            "Type the recipients into the table. Tab goes on to the next cell. The arrows at the \
             top left show more columns.",
        );
        f.grid("people", "", 12, Grid::editable(columns, rows, 10));
        f.button("add", "New Entry", 3);
        f.button("delete", "Delete Entry", 3);
        f.button("columns", "Customize Columns...", 4);
        if edit {
            f.data = FormData::Files(vec![PathBuf::from(&self.mail.source)]);
        } else {
            f.ok = "Save...";
        }
        f.focus_on("people");
        f
    }

    pub(super) fn press_in_list(&mut self, key: Key) {
        if key == "columns" {
            self.open_form(FormKind::ListColumns);
            return;
        }
        if let Some(form) = &mut self.form {
            if let Some(grid) = form.grid_mut("people") {
                match key {
                    "add" => grid.add_row(),
                    _ => grid.remove_row(),
                }
            }
            form.focus = Some("people");
        }
    }

    fn list_in(f: &Form) -> RecipientList {
        let Some(grid) = f.grid_of("people") else {
            return RecipientList::default();
        };
        let mut rows = grid.rows.clone();
        rows.retain(|r| r.iter().any(|v| !v.trim().is_empty()));
        for row in &mut rows {
            row.resize(grid.columns.len(), String::new());
        }
        RecipientList {
            columns: grid.columns.clone(),
            rows,
        }
    }

    pub(super) fn apply_list_form(&mut self, f: &Form) -> Result<(), String> {
        let list = Self::list_in(f);
        if list.is_empty() {
            return Err("Type at least one recipient".into());
        }
        let file = match &f.data {
            FormData::Files(files) => files.first().cloned(),
            _ => None,
        };
        let is_text = file
            .as_ref()
            .and_then(|f| f.extension())
            .is_some_and(|e| e.eq_ignore_ascii_case("csv"));
        if let Some(file) = file.filter(|_| is_text) {
            return self.save_recipient_list(&file, list);
        }
        self.mail.new_list = Some(list);
        self.open_builtin_file_browser(FilePanelMode::SaveMailData, "Recipients.csv");
        // Stays until the list is safe in a file.
        Err(String::new())
    }

    /// Writes the list and uses it from now on.
    pub(crate) fn save_recipient_list(
        &mut self,
        path: &Path,
        list: RecipientList,
    ) -> Result<(), String> {
        let text = kata_io::write_csv_list(&list);
        std::fs::write(path, text)
            .map_err(|e| format!("Could not save {}: {e}", short_name(path)))?;
        // Who was left out stays left out, even if there are other rows now.
        let mut how = self.merge_settings();
        if let Some(FormData::Merge(draft)) = self.draft().map(|f| &f.data) {
            how.left_out.clone_from(&draft.how.left_out);
        }
        let old: Vec<Vec<String>> = how
            .left_out
            .iter()
            .filter_map(|r| self.mail.list.rows.get(*r).cloned())
            .collect();
        let left_out = |list: &RecipientList| {
            let rows = list.rows.iter().enumerate();
            rows.filter(|(_, r)| old.contains(r))
                .map(|(n, _)| n)
                .collect()
        };
        let left_out: Vec<usize> = left_out(&list);
        let same = how.source == path.to_string_lossy();
        let named = kata_io::NamedList {
            name: String::new(),
            list,
        };
        self.use_recipients(path, named);
        if same {
            self.edit_merge("Edit Recipients", |how| how.left_out.clone_from(&left_out));
        }
        let (how, list) = (self.merge_settings(), self.mail.list.clone());
        if let Some(below) = self
            .forms_below
            .iter_mut()
            .find(|f| f.kind == FormKind::Recipients)
        {
            if let FormData::Merge(draft) = &mut below.data {
                draft.list = list;
                draft.how.left_out = how.left_out;
                (draft.how.source, draft.how.table) = (how.source, how.table);
            }
            show_people(below);
        }
        Ok(())
    }

    pub(super) fn list_columns_form(&self) -> Form {
        let mut f = Form::new(FormKind::ListColumns, "Customize Address List", 380.0);
        let grid = self.form.as_ref().and_then(|f| f.grid_of("people"));
        let columns = grid.map(|g| g.columns.clone()).unwrap_or_default();
        let at = grid.map_or(0, |g| g.at.1);
        f.list("columns", "Columns:", 12, 9, columns, Some(at));
        f.text("name", "Name:", 12, "");
        f.button("add", "Add", 4);
        f.button("rename", "Rename", 4);
        f.button("delete", "Delete", 4);
        f
    }

    pub(super) fn press_in_list_columns(&mut self, key: Key) {
        let Some(form) = &mut self.form else {
            return;
        };
        let name = form.text_of("name").trim().to_string();
        let grid = self
            .forms_below
            .iter_mut()
            .rev()
            .find_map(|f| f.grid_mut("people"));
        let (Some(grid), Some(at)) = (grid, form.chosen("columns")) else {
            return;
        };
        let is_taken = grid.columns.iter().any(|c| c.eq_ignore_ascii_case(&name));
        form.error = None;
        match key {
            "delete" if grid.columns.len() == 1 => {
                form.error = Some("A list needs a column".into());
            }
            "delete" => {
                let has_text = grid
                    .rows
                    .iter()
                    .any(|r| r.get(at).is_some_and(|v| !v.is_empty()));
                if has_text && form.error.is_none() && form.text_of("name") != "yes" {
                    form.error = Some("This column has data. Type yes and press Delete".into());
                } else {
                    grid.go_to(grid.at.0, at);
                    grid.remove_column();
                }
            }
            _ if name.is_empty() => form.error = Some("Type a name for the column".into()),
            _ if is_taken => form.error = Some("There is a column with this name".into()),
            "add" => {
                grid.go_to(grid.at.0, at);
                grid.add_column(&name);
            }
            _ => grid.columns[at] = name,
        }
        let (columns, chosen) = (grid.columns.clone(), grid.at.1);
        let at = if key == "rename" { at } else { chosen };
        form.set_options("columns", columns, Some(at));
        if form.error.is_none() {
            form.set_text("name", "");
        }
    }

    /// A name was chosen for a list that was typed in.
    pub(crate) fn write_new_list(&mut self, path: &Path) -> bool {
        let list = self.mail.new_list.clone().unwrap_or_default();
        match self.save_recipient_list(path, list) {
            Ok(()) => {
                self.mail.new_list = None;
                if self
                    .form
                    .as_ref()
                    .is_some_and(|f| f.kind == FormKind::NewList)
                {
                    self.close_form();
                }
                true
            }
            Err(e) => {
                self.report_problem(e);
                false
            }
        }
    }

    // ------------------------------------------------------------------------- who takes part

    pub(super) fn recipients_form(&self) -> Form {
        let mut f = Form::new(FormKind::Recipients, "Mail Merge Recipients", 760.0);
        f.note(
            "This is the list of recipients that will be used in the merge. Clear a box to leave \
             somebody out. Click the name of a column to sort.",
        );
        let list = self.mail.list.clone();
        f.grid(
            "people",
            "",
            12,
            Grid::new(list.columns.clone(), Vec::new(), 10),
        );
        f.button("sort", "Sort...", 2);
        f.button("filter", "Filter...", 2);
        f.button("twice", "Find Duplicates...", 3);
        f.button("find", "Find Recipient...", 3);
        f.button("edit", "Edit...", 2);
        f.note(format!("Data source: {}", self.mail.source));
        f.data = FormData::Merge(Box::new(MergeDraft {
            how: self.merge_settings(),
            list,
            rows: Vec::new(),
        }));
        show_people(&mut f);
        f.focus_on("people");
        f
    }

    pub(super) fn recipients_changed(f: &mut Form) {
        let ticks = f.grid_of("people").and_then(|g| g.ticks.clone());
        if let (Some(ticks), FormData::Merge(draft)) = (ticks, &mut f.data) {
            let shown = &draft.rows;
            draft.how.left_out.retain(|r| !shown.contains(r));
            let left = shown.iter().zip(ticks).filter(|(_, on)| !on);
            draft.how.left_out.extend(left.map(|(r, _)| *r));
            draft.how.left_out.sort_unstable();
        }
    }

    pub(crate) fn form_head_clicked(&mut self, _key: Key, column: usize) {
        let Some(form) = &mut self.form else {
            return;
        };
        if let FormData::Merge(draft) = &mut form.data
            && form.kind == FormKind::Recipients
            && let Some(name) = draft.list.columns.get(column)
        {
            let now = draft.how.sort.first().filter(|k| k.column == *name);
            let descending = now.is_some_and(|k| !k.descending);
            draft.how.sort = vec![SortKey {
                column: name.clone(),
                descending,
            }];
            show_people(form);
        }
    }

    pub(super) fn press_in_recipients(&mut self, key: Key) {
        match key {
            "sort" | "filter" => {
                self.open_form(FormKind::SortFilter);
                if let Some(form) = &mut self.form {
                    form.tab = usize::from(key == "sort");
                    form.focus_on(if key == "sort" { "s0" } else { "c0" });
                }
            }
            "twice" => self.open_form(FormKind::Duplicates),
            "find" => self.open_form(FormKind::FindRecipient),
            _ => {
                let form = self.list_form(true);
                self.show_form(form);
            }
        }
    }

    pub(super) fn apply_recipients(&mut self, f: &Form) {
        if let FormData::Merge(draft) = &f.data {
            let how = draft.how.clone();
            self.edit_merge("Edit Recipient List", |now| *now = how);
            let count = self.recipients().len();
            self.say(format!("{count} recipient(s) take part"));
        }
    }

    /// The choices of the dialog for recipients below.
    fn draft(&mut self) -> Option<&mut Form> {
        let mut below = self.forms_below.iter_mut().rev();
        below.find(|f| f.kind == FormKind::Recipients)
    }

    pub(super) fn sort_filter_form(&mut self) -> Form {
        let mut f = Form::new(FormKind::SortFilter, "Filter and Sort", 620.0);
        let form = match &self.form {
            Some(form) if form.kind == FormKind::Recipients => Some(form),
            _ => None,
        };
        let Some(FormData::Merge(draft)) = form.map(|f| &f.data) else {
            return f;
        };
        let names = columns_and_none(&draft.list);
        let at = |name: &str| Some(draft.list.column(name).map_or(0, |n| n + 1));
        f.tab("Filter Records");
        for (n, [or, column, comparison, value]) in RULES.into_iter().enumerate() {
            let rule = draft.how.filter.get(n).cloned().unwrap_or_default();
            if n == 0 {
                f.add("", "", 2, Input::Note);
            } else {
                f.pick(or, "", 2, ["And", "Or"], Some(usize::from(rule.or)));
            }
            let heads = if n == 0 {
                ["Field:", "Comparison:", "Compare to:"]
            } else {
                [""; 3]
            };
            f.pick(column, heads[0], 4, names.clone(), at(&rule.column));
            let signs = Comparison::ALL.map(|c| c.1);
            f.pick(
                comparison,
                heads[1],
                3,
                signs,
                Some(rule.comparison as usize),
            );
            f.text(value, heads[2], 3, rule.value);
        }
        f.button("clear", "Clear All", 3);
        f.tab("Sort Records");
        for (n, [column, order]) in SORTS.into_iter().enumerate() {
            let key = draft.how.sort.get(n).cloned().unwrap_or_default();
            let label = if n == 0 { "Sort by:" } else { "Then by:" };
            f.pick(column, label, 7, names.clone(), at(&key.column));
            let down = usize::from(key.descending);
            f.pick(order, "Order:", 5, ["Ascending", "Descending"], Some(down));
        }
        f.button("clear_sort", "Clear All", 3);
        f
    }

    pub(super) fn press_in_sort_filter(form: &mut Form, key: Key) {
        if key == "clear" {
            for [_, column, comparison, value] in RULES {
                form.choose(column, 0);
                form.choose(comparison, 0);
                form.set_text(value, "");
            }
        } else {
            for [column, _] in SORTS {
                form.choose(column, 0);
            }
        }
    }

    pub(super) fn apply_sort_filter(&mut self, f: &Form) {
        let name = |key: Key| {
            let text = f.chosen_text(key).unwrap_or(NONE);
            (text != NONE).then(|| text.to_string())
        };
        let filter: Vec<FilterRule> = RULES
            .iter()
            .filter_map(|[or, column, comparison, value]| {
                Some(FilterRule {
                    or: f.chosen(or) == Some(1),
                    column: name(column)?,
                    comparison: Comparison::ALL[f.chosen(comparison).unwrap_or(0)].0,
                    value: f.text_of(value).trim().to_string(),
                })
            })
            .collect();
        let sort: Vec<SortKey> = SORTS
            .iter()
            .filter_map(|[column, order]| {
                Some(SortKey {
                    column: name(column)?,
                    descending: f.chosen(order) == Some(1),
                })
            })
            .collect();
        if let Some(form) = self.draft() {
            if let FormData::Merge(draft) = &mut form.data {
                (draft.how.filter, draft.how.sort) = (filter, sort);
            }
            show_people(form);
        }
    }

    pub(super) fn duplicates_form(&self) -> Form {
        let mut f = Form::new(FormKind::Duplicates, "Find Duplicates", 700.0);
        let Some(FormData::Merge(draft)) = self.form.as_ref().map(|f| &f.data) else {
            return f;
        };
        let mut rows: Vec<usize> = Vec::new();
        for (first, other) in draft.list.duplicates(&draft.how) {
            for row in [first, other] {
                if !rows.contains(&row) {
                    rows.push(row);
                }
            }
        }
        if rows.is_empty() {
            f.note("There are no duplicate entries in the list.");
            return f;
        }
        f.note("Clear the box of each entry that is not to take part in the merge.");
        let cells = rows.iter().map(|r| draft.list.rows[*r].clone()).collect();
        let mut grid = Grid::new(draft.list.columns.clone(), cells, 9);
        let left_out = |r: &usize| draft.how.left_out.contains(r);
        grid.ticks = Some(rows.iter().map(|r| !left_out(r)).collect());
        f.grid("people", "", 12, grid);
        f.data = FormData::Merge(Box::new(MergeDraft {
            rows,
            ..(**draft).clone()
        }));
        f
    }

    pub(super) fn apply_duplicates(&mut self, f: &mut Form) {
        Self::recipients_changed(f);
        if let (FormData::Merge(new), Some(form)) = (&f.data, self.draft()) {
            if let FormData::Merge(draft) = &mut form.data {
                draft.how.left_out.clone_from(&new.how.left_out);
            }
            show_people(form);
        }
    }

    pub(super) fn find_recipient_form(&mut self) -> Form {
        let mut f = Form::new(FormKind::FindRecipient, "Find Entry", 420.0);
        f.text("find", "Find:", 12, "");
        let columns = &self.mail.list.columns;
        let names = std::iter::once("All fields".to_string()).chain(columns.iter().cloned());
        f.pick("column", "Look in:", 12, names, Some(0));
        f.ok = "Find Next";
        f
    }

    pub(super) fn apply_find_recipient(&mut self, f: &Form) -> Result<(), String> {
        let wanted = f.text_of("find").trim().to_lowercase();
        if wanted.is_empty() {
            return Err("Type what to look for".into());
        }
        let column = f.chosen("column").unwrap_or(0).checked_sub(1);
        let fits = |row: &Vec<String>| {
            let mut values = row.iter().enumerate();
            values.any(|(n, v)| column.is_none_or(|c| c == n) && v.to_lowercase().contains(&wanted))
        };
        // The next one after the one that shows, then from the start.
        let next = |count: usize, now: usize, row: &dyn Fn(usize) -> bool| {
            (now + 1..count)
                .chain(0..=now)
                .find(|n| *n < count && row(*n))
        };
        let missing = || "No entry of the list has this text".to_string();
        if let Some(form) = self.draft() {
            let grid = form.grid_mut("people").ok_or_else(missing)?;
            let at = next(grid.rows.len(), grid.at.0, &|n| fits(&grid.rows[n]));
            let at = at.ok_or_else(missing)?;
            grid.go_to(at, grid.at.1);
            return Ok(());
        }
        let rows = self.recipients();
        let list = &self.mail.list;
        let now = if self.mail.preview {
            self.mail.at
        } else {
            rows.len().saturating_sub(1)
        };
        let at = next(rows.len(), now, &|n| fits(&list.rows[rows[n]])).ok_or_else(missing)?;
        self.go_to_recipient(at);
        Ok(())
    }

    pub(super) fn go_to_recipient_form(&self) -> Form {
        let mut f = Form::new(FormKind::GoToRecipient, "Go to Record", 320.0);
        let last = self.recipients().len().max(1) as f64;
        let now = self.mail.at as f64 + 1.0;
        let label = format!("Record (1 to {last}):");
        f.number("at", &label, 12, Unit::Count, Some(now), 1.0, (1.0, last));
        f
    }

    // ---------------------------------------------------------------------------------- fields

    pub(super) fn match_form(&self) -> Form {
        let mut f = Form::new(FormKind::MatchFields, "Match Fields", 620.0);
        f.note(
            "Address blocks and greeting lines need to know which column holds what. Choose the \
             column for each part of an address.",
        );
        let list = &self.mail.list;
        let how = self.merge_settings();
        let matched = list.matched(&how.matches);
        let mut names = columns_and_none(list);
        names[0] = "(not matched)".into();
        for ((part, name, ..), key) in AddressPart::ALL.into_iter().zip(MATCH) {
            let at = matched.get(&part).map_or(0, |n| n + 1);
            f.pick(key, &format!("{name}:"), 6, names.clone(), Some(at));
        }
        f
    }

    pub(super) fn apply_match(&mut self, f: &Form) {
        let columns = self.mail.list.columns.clone();
        self.edit_merge("Match Fields", |how| {
            for ((part, ..), key) in AddressPart::ALL.into_iter().zip(MATCH) {
                if f.was_changed(key) {
                    let at = f.chosen(key).unwrap_or(0).checked_sub(1);
                    let name = at.and_then(|n| columns.get(n)).cloned();
                    how.matches.insert(part, name.unwrap_or_default());
                }
            }
        });
    }

    pub(super) fn address_form() -> Form {
        let mut f = Form::new(FormKind::AddressBlock, "Insert Address Block", 560.0);
        f.list(
            "names",
            "Insert the name of the recipient like this:",
            6,
            6,
            NAMES.map(|n| n.0),
            Some(2),
        );
        f.add("sample", "Preview:", 6, Input::Preview(138.0));
        f.check("name", "Insert the name", 6, Some(true));
        f.check("company", "Insert the company name", 6, Some(true));
        f.check("postal", "Insert the postal address", 12, Some(true));
        f.pick(
            "country",
            "Country or region:",
            6,
            [
                "Never include it",
                "Always include it",
                "Only if it is another than:",
            ],
            Some(1),
        );
        f.text("own", "Own country or region:", 6, "");
        f.button("match", "Match Fields...", 4);
        f
    }

    fn address_code(f: &Form) -> String {
        let mut format = String::new();
        let shown = f.chosen_text("names").unwrap_or_default();
        if f.is_on("name")
            && let Some((_, code)) = NAMES.iter().find(|n| n.0 == shown)
        {
            format.push_str(code);
        }
        if f.is_on("company") {
            format.push_str("<<\n_COMPANY_>>");
        }
        let country = f.chosen("country").unwrap_or(1);
        if f.is_on("postal") {
            format.push_str(POSTAL);
            if country > 0 {
                format.push_str("<<\n_COUNTRY_>>");
            }
        }
        let mut code = format!(
            "ADDRESSBLOCK \\f {} \\l 1033 \\c {country}",
            quoted(&format)
        );
        if country == 2 {
            let own = quoted(f.text_of("own").trim());
            code = format!("{code} \\e {own}");
        }
        code
    }

    pub(super) fn greeting_form() -> Form {
        let mut f = Form::new(FormKind::Greeting, "Insert Greeting Line", 560.0);
        f.pick(
            "before",
            "Greeting line format:",
            3,
            ["Dear", "To", NONE],
            Some(0),
        );
        f.pick("names", "", 6, NAMES.map(|n| n.0), Some(4));
        f.pick("after", "", 3, [",", ":", NONE], Some(0));
        for key in ["names", "after"] {
            if let Some(part) = f.part_mut(key) {
                // An empty label keeps the row even.
                part.label = " ".into();
            }
        }
        f.pick(
            "without",
            "Greeting line without a name:",
            12,
            ["Dear Sir or Madam,", "To Whom It May Concern:", NONE],
            Some(0),
        );
        f.add("sample", "Preview:", 12, Input::Preview(56.0));
        f.button("match", "Match Fields...", 4);
        f
    }

    fn greeting_code(f: &Form) -> String {
        let text = |key: Key| f.chosen_text(key).filter(|t| *t != NONE).unwrap_or("");
        let mut format = String::new();
        if !text("before").is_empty() {
            format = format!("<<_BEFORE_ {} >>", text("before"));
        }
        let names = text("names");
        let code = NAMES.iter().find(|n| n.0 == names).map_or("", |n| n.1);
        format.push_str(code);
        if !text("after").is_empty() {
            format = format!("{format}<<_AFTER_ {}>>", text("after"));
        }
        let (format, without) = (quoted(&format), quoted(text("without")));
        format!("GREETINGLINE \\f {format} \\l 1033 \\e {without}")
    }

    /// Shows an address or a greeting for the recipient on the screen.
    pub(super) fn merge_sample(&self, f: &Form, room: (f32, f32)) -> Option<Sample> {
        let code = if f.kind == FormKind::AddressBlock {
            Self::address_code(f)
        } else {
            Self::greeting_code(f)
        };
        let mut doc = self.sample_document();
        let id = doc.first_paragraph_id();
        let field = InlineKind::Field {
            code,
            cached_result: String::new(),
            flags: FieldFlags::default(),
        };
        let (mut list, how) = (self.mail.list.clone(), self.merge_settings());
        let mut rows = list.chosen(&how);
        if rows.is_empty() {
            (list, rows) = (example(), vec![0]);
        }
        let set = |doc: &mut Document, content| {
            if let Some(p) = doc.paragraphs.get_mut(&id) {
                p.runs = vec![Run {
                    content,
                    ..Run::text("", RunProps::default())
                }];
            }
        };
        set(&mut doc, field.clone());
        let at = self.mail.at.min(rows.len() - 1);
        doc.merge_preview = kata_review::preview_merge(&doc, &list, &how, rows, at);
        self.sample(doc, room, 0.85, |s| {
            s.margin_top = kata_primitives::Twip(80);
        })
    }

    /// Puts a field at the cursor, or changes the one of the same kind that is there.
    fn put_merge_field(&mut self, label: &str, code: &str) {
        let name = FieldCode::parse(code).name;
        match self.field_here() {
            Some((para, start, old)) if FieldCode::parse(&old).name == name => {
                self.set_field_code(para, start, code);
            }
            _ => self.insert_fresh_field(label, code, Vec::new(), None),
        }
        self.relayout();
    }

    pub(super) fn apply_address(&mut self, f: &Form) -> Result<(), String> {
        if !["name", "company", "postal"].iter().any(|k| f.is_on(k)) {
            return Err("Choose at least one part of the address".into());
        }
        self.put_merge_field("Address Block", &Self::address_code(f));
        Ok(())
    }

    pub(super) fn apply_greeting(&mut self, f: &Form) {
        self.put_merge_field("Greeting Line", &Self::greeting_code(f));
    }

    pub(super) fn rule_form(&self, rule: MergeRule) -> Form {
        let title = format!("Insert Word Field: {}", rule.name());
        let mut f = Form::new(FormKind::MergeRule(rule), title, 520.0);
        let columns = &self.mail.list.columns;
        match rule {
            MergeRule::Ask => {
                f.text("bookmark", "Bookmark:", 12, "");
                f.lines("prompt", "Prompt:", 12, 2, "");
                f.lines("usual", "Default bookmark text:", 12, 2, "");
            }
            MergeRule::FillIn => {
                f.lines("prompt", "Prompt:", 12, 2, "");
                f.lines("usual", "Default fill-in text:", 12, 2, "");
            }
            MergeRule::Set => {
                f.text("bookmark", "Bookmark:", 12, "");
                f.lines("usual", "Value:", 12, 2, "");
            }
            MergeRule::If | MergeRule::NextIf | MergeRule::SkipIf => {
                let first = (!columns.is_empty()).then_some(0);
                f.pick("column", "Field name:", 5, columns.clone(), first);
                let signs = Comparison::ALL.iter().take(8).map(|c| c.1);
                f.pick("comparison", "Comparison:", 4, signs, Some(0));
                f.text("value", "Compare to:", 3, "");
                if rule == MergeRule::If {
                    f.lines("then", "Insert this text:", 12, 3, "");
                    f.lines("else", "Otherwise insert this text:", 12, 3, "");
                }
            }
        }
        f
    }

    pub(super) fn apply_rule(&mut self, f: &Form, rule: MergeRule) -> Result<(), String> {
        let text = |key: Key| quoted(f.text_of(key).trim());
        let bookmark = f.text_of("bookmark").trim();
        if matches!(rule, MergeRule::Ask | MergeRule::Set) {
            let mut letters = bookmark.chars();
            let starts = letters.next().is_some_and(char::is_alphabetic);
            if !starts || !letters.all(|c| c.is_alphanumeric() || c == '_') {
                return Err("A bookmark starts with a letter and has no spaces".into());
            }
        }
        if matches!(rule, MergeRule::Ask | MergeRule::FillIn)
            && f.text_of("prompt").trim().is_empty()
        {
            return Err("Type the question to ask".into());
        }
        let condition = || -> Result<String, String> {
            let column = f
                .chosen_text("column")
                .ok_or("Select the recipients first; the rule needs one of their columns")?;
            let comparison = Comparison::ALL[f.chosen("comparison").unwrap_or(0)];
            let (sign, value) = match comparison.0 {
                Comparison::Blank => ("=", "\"\"".to_string()),
                Comparison::NotBlank => ("<>", "\"\"".to_string()),
                _ => (comparison.2, text("value")),
            };
            Ok(format!("{} {sign} {value}", nested_field(column)))
        };
        let usual = || match f.text_of("usual").trim() {
            "" => String::new(),
            usual => format!(" \\d {}", quoted(usual)),
        };
        let code = match rule {
            MergeRule::Ask => format!("ASK {bookmark} {}{}", text("prompt"), usual()),
            MergeRule::FillIn => format!("FILLIN {}{}", text("prompt"), usual()),
            MergeRule::Set => format!("SET {bookmark} {}", text("usual")),
            MergeRule::If => format!("IF {} {} {}", condition()?, text("then"), text("else")),
            MergeRule::NextIf => format!("NEXTIF {}", condition()?),
            MergeRule::SkipIf => format!("SKIPIF {}", condition()?),
        };
        self.insert_fresh_field("Insert Rule", &code, Vec::new(), None);
        self.relayout();
        Ok(())
    }

    /// The dialog for a field of the list, with the columns or the parts of an address.
    pub(super) fn merge_field_form(&self) -> Form {
        let mut f = Form::new(FormKind::MergeField, "Insert Merge Field", 380.0);
        let from = ["Database fields", "Address fields"];
        f.pick("from", "Insert:", 12, from, Some(0));
        let columns = self.mail.list.columns.clone();
        f.list("fields", "Fields:", 12, 10, columns, Some(0));
        f.text("name", "Or another name:", 12, "");
        f.button("match", "Match Fields...", 5);
        f.ok = "Insert";
        f
    }

    pub(super) fn merge_field_changed(&self, f: &mut Form, key: Key) {
        if key == "from" {
            let names = if f.chosen("from") == Some(1) {
                AddressPart::ALL.iter().map(|p| p.1.to_string()).collect()
            } else {
                self.mail.list.columns.clone()
            };
            f.set_options("fields", names, Some(0));
        }
    }

    pub(super) fn apply_merge_field(&mut self, f: &Form) -> Result<(), String> {
        let own = f.text_of("name").trim();
        let name = if own.is_empty() {
            f.chosen_text("fields").unwrap_or("")
        } else {
            own
        };
        if name.is_empty() {
            return Err("Choose a field or type its name".into());
        }
        let mapped = own.is_empty() && f.chosen("from") == Some(1);
        let mut code = format!("MERGEFIELD {}", field_name(name));
        if mapped {
            code.push_str(" \\m");
        }
        self.insert_fresh_field("Insert Merge Field", &code, Vec::new(), None);
        self.relayout();
        Ok(())
    }

    // ------------------------------------------------------------------------------- finishing

    pub(super) fn check_merge_form(&self) -> Form {
        let mut f = Form::new(FormKind::CheckMerge, "Checking and Reporting Errors", 560.0);
        let how = self.merge_settings();
        let problems = kata_review::check_merge(&self.doc, &self.mail.list, &how);
        if problems.is_empty() {
            let count = self.recipients().len();
            f.note(format!(
                "No mail merge errors were found. {count} recipient(s) take part."
            ));
        } else {
            f.note(format!("{} thing(s) need attention:", problems.len()));
            let rows = problems.len().clamp(3, 12);
            f.list("problems", "", 12, rows, problems, None);
        }
        f
    }

    pub(super) fn finish_form(&self, print: bool) -> Form {
        let title = if print {
            "Merge to Printer"
        } else {
            "Merge to New Document"
        };
        let mut f = Form::new(FormKind::FinishMerge { print }, title, 420.0);
        let last = self.recipients().len().max(1) as f64;
        let which = [
            format!("All ({last})"),
            "Current record".to_string(),
            "From ... to ...".to_string(),
        ];
        f.pick("which", "Merge records:", 6, which, Some(0));
        let range = (1.0, last);
        for (key, label, v) in [("from", "From:", 1.0), ("to", "To:", last)] {
            f.number(key, label, 3, Unit::Count, Some(v), 1.0, range);
        }
        let questions = kata_review::merge_questions(&self.doc);
        for (question, key) in questions.iter().zip(ANSWERS) {
            f.text(key, &question.prompt, 12, question.usual.clone());
        }
        f
    }

    pub(super) fn finish_changed(f: &mut Form, key: Key) {
        if matches!(key, "from" | "to") {
            f.choose("which", 2);
        }
    }

    pub(super) fn apply_finish(&mut self, f: &Form, print: bool) -> Result<(), String> {
        self.load_recipients()?;
        let count = self.recipients().len();
        let which = match f.chosen("which") {
            Some(1) => self.mail.at..(self.mail.at + 1).min(count),
            Some(2) => {
                let whole = |key| f.number_of(key).map_or(1, |v| v.round().max(1.0) as usize);
                let (from, to) = (whole("from"), whole("to"));
                if from > to {
                    return Err("The first record comes after the last one".into());
                }
                (from - 1).min(count)..to.min(count)
            }
            _ => 0..count,
        };
        let questions = kata_review::merge_questions(&self.doc);
        self.mail.answers = questions
            .into_iter()
            .zip(ANSWERS)
            .map(|(q, key)| (q.prompt, f.text_of(key).to_string()))
            .collect();
        let kind = self.merge_settings().kind;
        let merged = self.merged(which)?;
        if print {
            self.open_print_page(Some(merged.document));
            return Ok(());
        }
        let count = merged.count;
        self.show_beside(merged.document, kind.name())?;
        self.say(match kind {
            MergeKind::Letters => format!("Made {count} letter(s) in a new document"),
            MergeKind::Envelopes => format!("Made {count} envelope(s) in a new document"),
            MergeKind::Labels => format!("Made {count} sheet(s) of labels in a new document"),
            MergeKind::Directory => format!("Made a directory with {count} entries"),
        });
        Ok(())
    }
}

/// Fills the table with the recipients that pass the filter.
fn show_people(f: &mut Form) {
    let FormData::Merge(draft) = &mut f.data else {
        return;
    };
    let all = MergeSettings {
        left_out: Vec::new(),
        ..draft.how.clone()
    };
    draft.rows = draft.list.chosen(&all);
    let cells = draft.rows.iter().map(|r| draft.list.rows[*r].clone());
    let cells = cells.collect();
    let ticks = draft.rows.iter();
    let ticks = ticks.map(|r| !draft.how.left_out.contains(r)).collect();
    let sorted = draft.how.sort.first();
    let sorted = sorted.and_then(|k| Some((draft.list.column(&k.column)?, k.descending)));
    let columns = draft.list.columns.clone();
    if let Some(grid) = f.grid_mut("people") {
        (grid.columns, grid.rows, grid.ticks) = (columns, cells, Some(ticks));
        grid.sorted = sorted;
        grid.go_to(grid.at.0, grid.at.1);
    }
}
