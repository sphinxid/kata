//! The dialogs for charts: their type, their data and their parts.

use kata_layout::graphic::graphic_commands;
use kata_model::graphic::{Chart, ChartLabels, ChartType, LabelPlace};
use kata_model::shape::Tone;
use kata_model::{ColorValue, Graphic};
use kata_primitives::{RectTwip, Twip};

use super::{FormData, FormKind};
use crate::chart_edit::label_places;
use crate::controller::AppController;
use crate::form::{Form, Input, Key, Sample, Unit};
use crate::grid::Grid;

/// Rows of the data sheet that show at once.
const ROWS: usize = 11;

fn type_names(group: usize) -> Vec<&'static str> {
    let types = ChartType::ALL.get(group).map_or(&[][..], |g| g.1);
    types.iter().map(|t| t.0).collect()
}

fn chosen_type(f: &Form) -> ChartType {
    let group = f.chosen("group").unwrap_or(0);
    let types = ChartType::ALL[group.min(ChartType::ALL.len() - 1)].1;
    let n = f.chosen("type").unwrap_or(0).min(types.len() - 1);
    types[n].1
}

/// The data as a sheet: names in the first row, as in the workbook that is saved with it.
fn sheet(chart: &Chart) -> Grid {
    let (head, rows) = chart.table();
    let all = std::iter::once(head).chain(rows).collect();
    Grid::sheet(all, ROWS)
}

fn take_sheet(f: &Form, chart: &mut Chart) {
    let Some(grid) = f.grid_of("data") else {
        return;
    };
    let mut rows = grid.rows.clone();
    if rows.is_empty() {
        return;
    }
    let mut head = rows.remove(0);
    head.resize(grid.columns.len(), String::new());
    chart.set_table(&head, &rows);
}

fn chart_of(f: &Form) -> Option<&Chart> {
    match &f.data {
        FormData::Chart(chart) => Some(chart),
        _ => None,
    }
}

const AXES: [(Key, Key, Key, Key, Key); 2] = [
    (
        "across_title",
        "across_min",
        "across_max",
        "across_format",
        "across_back",
    ),
    ("up_title", "up_min", "up_max", "up_format", "up_back"),
];

impl AppController {
    /// Inserts a chart, or changes the type of the selected one.
    pub(super) fn chart_type_form(&mut self, new: bool) -> Option<Form> {
        let chart = self.selected_chart().cloned();
        if !new && chart.is_none() {
            self.say("Select a chart first");
            return None;
        }
        let title = if new {
            "Insert Chart"
        } else {
            "Change Chart Type"
        };
        let kind = if new {
            FormKind::InsertChart
        } else {
            FormKind::ChartType
        };
        let mut f = Form::new(kind, title, 640.0);
        let now = chart.as_ref().filter(|_| !new).map(|c| c.kind);
        let (group, n) = now.unwrap_or_default().place();
        let groups = ChartType::ALL.map(|g| g.0);
        f.list("group", "All Charts:", 3, 9, groups, Some(group));
        f.list("type", "Type:", 4, 9, type_names(group), Some(n));
        f.add("sample", "Preview:", 5, Input::Preview(212.0));
        if new {
            f.note("The table with the numbers opens next.");
        } else if let Some(chart) = chart {
            f.data = FormData::Chart(Box::new(chart));
        }
        Some(f)
    }

    pub(super) fn chart_type_changed(f: &mut Form, key: Key) {
        if key == "group" {
            let group = f.chosen("group").unwrap_or(0);
            let names = type_names(group);
            let names = names.into_iter().map(str::to_string).collect();
            f.set_options("type", names, Some(0));
        }
    }

    pub(super) fn apply_chart_type(&mut self, f: &Form) {
        let kind = chosen_type(f);
        if f.kind == FormKind::InsertChart {
            let chart = Graphic::Chart(Chart::sample(kind));
            self.insert_graphic("Insert Chart", chart, (5.5, 3.2));
            self.open_form(FormKind::ChartData);
        } else {
            self.edit_chart("Change Chart Type", |chart| chart.set_type(kind));
        }
    }

    pub(super) fn chart_data_form(&mut self) -> Option<Form> {
        let Some(chart) = self.selected_chart().cloned() else {
            self.say("Select a chart first");
            return None;
        };
        let mut f = Form::new(FormKind::ChartData, "Chart Data", 860.0);
        f.note(if chart.kind.is_xy() {
            "The first row has the names, the first column the places to the right."
        } else {
            "The first row has the names of the series, the first column the labels."
        });
        f.grid("data", "", 7, sheet(&chart));
        f.add("sample", "", 5, Input::Preview(290.0));
        f.button("add_row", "Add Row", 2);
        f.button("remove_row", "Delete Row", 2);
        f.button("add_column", "Add Column", 2);
        f.button("remove_column", "Delete Column", 3);
        if !chart.kind.is_xy() {
            f.button("switch", "Switch Row/Column", 3);
        }
        f.data = FormData::Chart(Box::new(chart));
        Some(f)
    }

    pub(super) fn press_in_chart_data(f: &mut Form, key: Key) {
        if key == "switch" {
            let Some(mut chart) = chart_of(f).cloned() else {
                return;
            };
            take_sheet(f, &mut chart);
            chart.turn_table();
            if let Some(grid) = f.grid_mut("data") {
                *grid = sheet(&chart);
            }
            f.data = FormData::Chart(Box::new(chart));
            return;
        }
        let Some(grid) = f.grid_mut("data") else {
            return;
        };
        match key {
            "add_row" => grid.insert_row(),
            "remove_row" => grid.remove_row(),
            "add_column" => grid.add_column(""),
            _ => grid.remove_column(),
        }
    }

    pub(super) fn apply_chart_data(&mut self, f: &Form) -> Result<(), String> {
        let Some(mut chart) = chart_of(f).cloned() else {
            return Ok(());
        };
        take_sheet(f, &mut chart);
        let numbers = chart.series.iter().flat_map(|s| &s.values);
        let mut numbers = numbers.filter_map(|v| kata_model::graphic::chart::number(v));
        if numbers.next().is_none() {
            return Err("There are no numbers in the table to show.".into());
        }
        if self.selected_chart() != Some(&chart) {
            self.edit_chart("Edit Chart Data", |old| *old = chart);
        }
        Ok(())
    }

    pub(super) fn chart_options_form(&mut self) -> Option<Form> {
        let Some(chart) = self.selected_chart().cloned() else {
            self.say("Select a chart first");
            return None;
        };
        let mut f = Form::new(FormKind::ChartOptions, "Format Chart", 700.0);
        f.tab("Titles");
        let title = chart.title.as_deref().unwrap_or("");
        f.lines("title", "Chart title:", 6, 2, title);
        f.add("sample", "", 6, Input::Preview(190.0));
        if !chart.kind.is_round() {
            for (keys, axis, name) in [
                (AXES[0], &chart.across, "Title of the horizontal axis:"),
                (AXES[1], &chart.up, "Title of the vertical axis:"),
            ] {
                let title = axis.title.as_deref().unwrap_or("");
                f.text(keys.0, name, 6, title);
            }
        }
        f.number(
            "size",
            "Size of the text (pt):",
            3,
            Unit::Count,
            Some(f64::from(chart.text_size) / 2.0),
            0.5,
            (4.0, 72.0),
        );
        if !chart.kind.is_round() {
            f.tab("Axes");
            for (keys, axis, name) in [
                (AXES[1], &chart.up, "Values"),
                (AXES[0], &chart.across, "Labels"),
            ] {
                f.title(name);
                if name == "Values" || chart.kind.is_xy() {
                    f.text(keys.1, "Minimum:", 3, axis.min.as_str());
                    f.text(keys.2, "Maximum:", 3, axis.max.as_str());
                    f.text(keys.3, "Number format:", 6, axis.format.as_str());
                }
                f.check(keys.4, "In reverse order", 12, Some(axis.reversed));
            }
            f.note("Empty ends follow the numbers. Formats are such as 0.00, #,##0 or 0%.");
        }
        f.tab("Data Labels");
        let labels = chart.labels;
        f.check("labels", "Show data labels", 12, Some(labels.is_some()));
        let is = |get: fn(&ChartLabels) -> bool| Some(labels.as_ref().is_some_and(get));
        f.check("value", "Value", 6, Some(labels.is_none_or(|l| l.value)));
        f.check("series_name", "Series name", 6, is(|l| l.series));
        f.check("category", "Category name", 6, is(|l| l.category));
        if chart.kind.is_round() {
            f.check("percent", "Percentage", 6, is(|l| l.percent));
        }
        let places = label_places(chart.kind);
        let now = labels.map_or(LabelPlace::Usual, |l| l.place);
        let at = places.iter().position(|p| p.0 == now);
        f.pick("place", "Position:", 6, places.iter().map(|p| p.1), at);
        f.tab("Colors");
        let names: Vec<String> = if chart.kind.is_round() {
            let count = chart.color_count();
            let name = |n| chart.categories.get(n).cloned().unwrap_or_default();
            (0..count).map(name).collect()
        } else {
            chart.series.iter().map(|s| s.name.clone()).collect()
        };
        let what = if chart.kind.is_round() {
            "Slice:"
        } else {
            "Series:"
        };
        let first = (!names.is_empty()).then_some(0);
        f.list("which", what, 6, 6, names, first);
        let tone = Some(chart.tone(0, 0).color);
        f.color("tone", "Color:", 6, "Automatic", tone);
        let combines = chart.kind.kind == kata_model::graphic::ChartKind::Column;
        if combines {
            let series = chart.series.first();
            let is =
                |get: fn(&kata_model::graphic::ChartSeries) -> bool| Some(series.is_some_and(get));
            f.check(
                "as_line",
                "Show this series as a line",
                6,
                is(|s| s.as_line),
            );
            f.check("second", "On an axis of its own", 6, is(|s| s.second_axis));
        }
        if matches!(
            chart.kind.kind,
            kata_model::graphic::ChartKind::Column | kata_model::graphic::ChartKind::Bar
        ) {
            f.number(
                "gap",
                "Gap between the columns (%):",
                6,
                Unit::Count,
                Some(f64::from(chart.gap)),
                10.0,
                (0.0, 500.0),
            );
        }
        f.data = FormData::Chart(Box::new(chart));
        Some(f)
    }

    /// What the dialog says about the chart, apart from the colours that are in the chart already.
    fn chart_as_set(f: &Form) -> Option<Chart> {
        let mut chart = chart_of(f)?.clone();
        let text = |key: Key| Some(f.text_of(key).to_string()).filter(|t| !t.trim().is_empty());
        chart.title = text("title");
        if let Some(size) = f.number_of("size") {
            chart.text_size = (size * 2.0).round() as u16;
        }
        for (keys, axis) in AXES.iter().zip([&mut chart.across, &mut chart.up]) {
            if f.part(keys.0).is_some() {
                axis.title = text(keys.0);
            }
            if f.part(keys.1).is_some() {
                axis.min = f.text_of(keys.1).trim().to_string();
                axis.max = f.text_of(keys.2).trim().to_string();
                axis.format = f.text_of(keys.3).trim().to_string();
            }
            if f.part(keys.4).is_some() {
                axis.reversed = f.is_on(keys.4);
            }
        }
        let places = label_places(chart.kind);
        let place = f.chosen("place").and_then(|n| places.get(n));
        chart.labels = f.is_on("labels").then(|| ChartLabels {
            value: f.is_on("value"),
            percent: f.is_on("percent"),
            category: f.is_on("category"),
            series: f.is_on("series_name"),
            place: place.map_or(LabelPlace::Usual, |p| p.0),
        });
        if let Some(gap) = f.number_of("gap") {
            chart.gap = gap.round() as u16;
        }
        Some(chart)
    }

    pub(super) fn chart_options_changed(f: &mut Form, key: Key) {
        let n = f.chosen("which").unwrap_or(0);
        let Some(mut chart) = chart_of(f).cloned() else {
            return;
        };
        let round = chart.kind.is_round();
        match key {
            "which" => {
                f.set_color("tone", Some(chart.tone(n, n).color));
                if let Some(series) = chart.series.get(n).filter(|_| !round) {
                    f.set_check("as_line", series.as_line);
                    f.set_check("second", series.second_axis);
                }
            }
            "tone" => {
                let color = f.color_of("tone");
                let tone = color.filter(|c| *c != ColorValue::Auto).map(Tone::solid);
                if round {
                    chart.points.retain(|(at, _)| *at as usize != n);
                    chart.points.extend(tone.map(|t| (n as u32, t)));
                } else if let Some(series) = chart.series.get_mut(n) {
                    series.fill = tone;
                    chart.points.clear();
                }
            }
            "as_line" | "second" => {
                if let Some(series) = chart.series.get_mut(n) {
                    series.as_line = f.is_on("as_line");
                    series.second_axis = f.is_on("second");
                }
                // Something has to be left for the first axis.
                if chart.series.iter().all(|s| s.second_axis) {
                    chart.series[n].second_axis = false;
                    f.set_check("second", false);
                }
            }
            "value" | "percent" | "category" | "series_name" | "place" => {
                f.set_check("labels", true);
            }
            _ => {}
        }
        f.data = FormData::Chart(Box::new(chart));
    }

    pub(super) fn apply_chart_options(&mut self, f: &Form) -> Result<(), String> {
        let Some(chart) = Self::chart_as_set(f) else {
            return Ok(());
        };
        for axis in [&chart.across, &chart.up] {
            for end in [&axis.min, &axis.max] {
                if !end.is_empty() && kata_model::graphic::chart::number(end).is_none() {
                    return Err(format!("\u{201C}{end}\u{201D} is not a number."));
                }
            }
        }
        if self.selected_chart() != Some(&chart) {
            self.edit_chart("Format Chart", |old| *old = chart);
        }
        Ok(())
    }

    /// The chart as it will be, in the size of the preview.
    pub(super) fn chart_sample(&self, f: &Form, room: (f32, f32)) -> Option<Sample> {
        let mut chart = match f.kind {
            FormKind::InsertChart => Chart::sample(chosen_type(f)),
            FormKind::ChartType => {
                let mut chart = chart_of(f)?.clone();
                chart.set_type(chosen_type(f));
                chart
            }
            FormKind::ChartData => {
                let mut chart = chart_of(f)?.clone();
                take_sheet(f, &mut chart);
                chart
            }
            _ => Self::chart_as_set(f)?,
        };
        chart.text_size = chart.text_size.min(16);
        let side = |px: f32| Twip((px * 15.0) as i32);
        let rect = RectTwip::new(Twip::ZERO, Twip::ZERO, side(room.0), side(room.1));
        let graphic = Graphic::Chart(chart);
        Some(Sample {
            commands: graphic_commands(&graphic, &self.doc.theme, self.fonts(), rect),
            dpi: 96.0,
        })
    }
}
