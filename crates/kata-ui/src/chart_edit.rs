//! Charts: putting them in, their parts, styles and colours.

use kata_model::graphic::{
    Chart, ChartColors, ChartKind, ChartLabels, ChartPlace, ChartType, LabelPlace, Stacking,
};
use kata_model::shape::{Fill, Line, PictureFormat, Tone};
use kata_model::{
    ColorValue, DocOp, DocPos, Graphic, ImageCrop, InlineKind, ObjectTransform, RunProps,
    Selection, ThemeColorSlot, Transaction,
};
use kata_primitives::{Emu, Twip};

use crate::commands::WordCommand;
use crate::controller::AppController;
use crate::embed_edit::ObjectCommand;
use crate::forms::FormKind;
use crate::object_geometry::{ObjectRef, ObjectState};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ChartCommand {
    Title(bool),
    /// Titles, lines and numbers of the axis upwards, or of the one across.
    AxisTitle {
        up: bool,
    },
    Axis {
        up: bool,
    },
    Gridlines {
        up: bool,
    },
    Legend(Option<ChartPlace>),
    Labels(Option<LabelPlace>),
    Colors(ChartColors),
    Style(u8),
    Layout(u8),
    SwitchTable,
}

pub(crate) const STYLES: [&str; 8] = [
    "Style 1: Plain",
    "Style 2: Numbers on the Columns",
    "Style 3: Gray Background",
    "Style 4: Framed",
    "Style 5: Tinted Background",
    "Style 6: Dark Background",
    "Style 7: Dark Color Background",
    "Style 8: No Background",
];

pub(crate) const LAYOUTS: [&str; 6] = [
    "Layout 1: Title and Legend at the Right",
    "Layout 2: Title, Legend and Data Labels",
    "Layout 3: Title and Legend Below",
    "Layout 4: Legend and Data Labels, No Title",
    "Layout 5: Title and Axis Titles",
    "Layout 6: Only the Chart",
];

fn shade(slot: ThemeColorSlot, tint: Option<u8>, shade: Option<u8>) -> Tone {
    Tone::solid(ColorValue::Theme { slot, tint, shade })
}

/// Gives a chart one of the [`STYLES`]. Its numbers and texts stay.
pub(crate) fn apply_style(chart: &mut Chart, n: u8) {
    use ThemeColorSlot as S;
    let kind = chart.kind;
    let bars = matches!(kind.kind, ChartKind::Column | ChartKind::Bar);
    chart.background = Fill::Solid(Tone::theme(S::Light1));
    chart.border = None;
    chart.light_text = false;
    chart.up.gridlines = kind.kind != ChartKind::Funnel;
    chart.up.hidden = kind.kind == ChartKind::Funnel;
    // As wide as they are at first
    let mut usual = Chart {
        kind,
        ..Chart::default()
    };
    usual.set_type(kind);
    (chart.gap, chart.overlap) = (usual.gap, usual.overlap);
    match n {
        1 => {
            chart.up.gridlines = false;
            chart.up.hidden = !kind.is_xy() && kind.kind != ChartKind::Stock;
            chart.labels = Some(chart.labels.unwrap_or_default());
        }
        2 => {
            chart.background = Fill::Solid(shade(S::Light1, None, Some(0xF2)));
            if bars {
                chart.gap = 80;
            }
        }
        3 => chart.border = Some(Line::new(shade(S::Dark1, Some(0x40), None), 0.75)),
        4 => {
            chart.background = Fill::Solid(shade(S::Accent1, Some(0x33), None));
            if bars {
                chart.gap = 100;
            }
        }
        5 => {
            chart.background = Fill::Solid(shade(S::Dark1, Some(0xD9), None));
            chart.light_text = true;
        }
        6 => {
            chart.background = Fill::Solid(Tone::theme(S::Dark2));
            chart.light_text = true;
        }
        7 => chart.background = Fill::None,
        _ => {}
    }
}

/// Shows the parts of one of the [`LAYOUTS`].
pub(crate) fn apply_layout(chart: &mut Chart, n: u8) {
    let titled = n != 3 && n != 5;
    if titled {
        chart.title.get_or_insert_with(|| "Chart Title".to_string());
    } else {
        chart.title = None;
    }
    chart.legend = match n {
        0 => Some(ChartPlace::Right),
        1..=3 => Some(ChartPlace::Bottom),
        _ => None,
    };
    let labels = chart.labels.unwrap_or_default();
    chart.labels = (n == 1 || n == 3).then_some(labels);
    if chart.kind.has_axes() {
        for (axis, name) in [
            (&mut chart.across, "Axis Title"),
            (&mut chart.up, "Axis Title"),
        ] {
            if n == 4 {
                axis.title.get_or_insert_with(|| name.to_string());
            } else {
                axis.title = None;
            }
        }
    }
}

impl AppController {
    /// What Kata draws in the frame of the selected object, if that is no picture.
    pub fn selected_graphic(&self) -> Option<&Graphic> {
        match self.selected_object()? {
            ObjectRef::Float(id) => self.doc.floats.get(&id)?.graphic(),
            ObjectRef::Group(_) => None,
            ObjectRef::Inline { para, offset } => {
                let mut at = 0;
                for run in &self.doc.paragraph(para)?.runs {
                    if at == offset
                        && let InlineKind::InlineImage { format, .. } = &run.content
                    {
                        return format.graphic.as_deref();
                    }
                    at += run.content.logical_len();
                }
                None
            }
        }
    }

    pub fn selected_chart(&self) -> Option<&Chart> {
        self.selected_graphic()?.chart()
    }

    /// Puts something Kata draws at the cursor and selects it.
    pub(crate) fn insert_graphic(&mut self, label: &str, graphic: Graphic, size: (f64, f64)) {
        self.insert_graphic_with(label, graphic, size, None);
    }

    /// `media` is a picture of it for other programs. `size` is in inches.
    pub(crate) fn insert_graphic_with(
        &mut self,
        label: &str,
        graphic: Graphic,
        size: (f64, f64),
        media: Option<(String, Vec<u8>)>,
    ) {
        let side = |inches: f64| Twip((inches * 1440.0) as i32);
        let natural = ObjectState {
            x: Twip::ZERO,
            y: Twip::ZERO,
            width: side(size.0),
            height: side(size.1),
            transform: ObjectTransform::default(),
        };
        let state = natural.scaled(self.fit_factor(&natural));
        let (mut ops, para, offset) = self.delete_selection_ops(self.doc.selection);
        let mut media_id = String::new();
        if let Some((id, bytes)) = media {
            media_id.clone_from(&id);
            ops.push(DocOp::AddMedia {
                media_id: id,
                bytes,
            });
        }
        ops.push(DocOp::InsertInline {
            para,
            offset,
            item: InlineKind::InlineImage {
                media_id,
                width: Emu::from_twip(state.width),
                height: Emu::from_twip(state.height),
                crop: ImageCrop::default(),
                alt: String::new(),
                transform: state.transform,
                format: Box::new(PictureFormat {
                    graphic: Some(Box::new(graphic)),
                    ..PictureFormat::default()
                }),
            },
            props: RunProps::default(),
        });
        self.selected_float = None;
        let after = Selection {
            anchor: DocPos::body(para, offset),
            head: DocPos::body(para, offset + 1),
        };
        self.commit_tx(Transaction::new(label, ops).with_selections(self.doc.selection, after));
        if self.selected_object().is_some() {
            self.active_tab = self.object_tab();
        }
    }

    /// Changes the selected chart as one step.
    pub(crate) fn edit_chart(&mut self, label: &str, edit: impl FnOnce(&mut Chart)) {
        if self.selected_chart().is_none() {
            self.say("Select a chart first");
            return;
        }
        self.edit_picture(label, Vec::new(), None, |p| {
            if let Some(Graphic::Chart(chart)) = p.format.graphic.as_deref_mut() {
                edit(chart);
            }
        });
    }

    pub(crate) fn run_chart_command(&mut self, command: ChartCommand) {
        let label = match command {
            ChartCommand::Title(_) => "Chart Title",
            ChartCommand::AxisTitle { .. } => "Axis Title",
            ChartCommand::Axis { .. } => "Chart Axis",
            ChartCommand::Gridlines { .. } => "Chart Gridlines",
            ChartCommand::Legend(_) => "Chart Legend",
            ChartCommand::Labels(_) => "Data Labels",
            ChartCommand::Colors(_) => "Chart Colors",
            ChartCommand::Style(_) => "Chart Style",
            ChartCommand::Layout(_) => "Chart Layout",
            ChartCommand::SwitchTable => "Switch Row/Column",
        };
        let round = self.selected_chart().is_some_and(|c| !c.kind.has_axes());
        let of_axis = matches!(
            command,
            ChartCommand::AxisTitle { .. }
                | ChartCommand::Axis { .. }
                | ChartCommand::Gridlines { .. }
        );
        if round && of_axis {
            self.say("A chart of this type has no axes");
            return;
        }
        self.edit_chart(label, |chart| match command {
            ChartCommand::Title(on) => {
                let old = chart.title.take();
                chart.title = on.then(|| old.unwrap_or_else(|| "Chart Title".into()));
            }
            ChartCommand::AxisTitle { up } => {
                let axis = if up { &mut chart.up } else { &mut chart.across };
                axis.title = match axis.title {
                    Some(_) => None,
                    None => Some("Axis Title".into()),
                };
            }
            ChartCommand::Axis { up } => {
                let axis = if up { &mut chart.up } else { &mut chart.across };
                axis.hidden = !axis.hidden;
            }
            ChartCommand::Gridlines { up } => {
                let axis = if up { &mut chart.up } else { &mut chart.across };
                axis.gridlines = !axis.gridlines;
            }
            ChartCommand::Legend(place) => chart.legend = place,
            ChartCommand::Labels(place) => {
                let old = chart.labels.unwrap_or_else(|| ChartLabels {
                    // Shares say more about slices than sums.
                    percent: chart.kind.is_round(),
                    value: !chart.kind.is_round(),
                    ..ChartLabels::default()
                });
                chart.labels = place.map(|place| ChartLabels { place, ..old });
            }
            ChartCommand::Colors(colors) => {
                chart.colors = colors;
                chart.points.clear();
                for series in &mut chart.series {
                    series.fill = None;
                }
            }
            ChartCommand::Style(n) => apply_style(chart, n),
            ChartCommand::Layout(n) => apply_layout(chart, n),
            ChartCommand::SwitchTable => chart.turn_table(),
        });
        if matches!(command, ChartCommand::Title(true)) {
            self.open_form(FormKind::ChartOptions);
        }
    }

    /// Opens what a double click on an object leads to. Says whether there is something.
    pub(crate) fn open_object(&mut self, object: ObjectRef) -> bool {
        self.select_object(object);
        match self.selected_graphic() {
            Some(Graphic::Chart(_)) => {
                self.run_word_command(WordCommand::Form(FormKind::ChartData));
                true
            }
            Some(Graphic::Diagram(_)) => {
                self.run_word_command(WordCommand::Form(FormKind::DiagramText));
                true
            }
            Some(Graphic::Object(_)) => {
                self.run_object_command(ObjectCommand::Open);
                true
            }
            Some(Graphic::Signature(_)) => {
                self.run_word_command(WordCommand::Form(FormKind::Sign));
                true
            }
            Some(Graphic::Ink(_)) | None => false,
        }
    }
}

/// Whether labels of a type can be outside of the columns or slices.
pub(crate) fn label_places(kind: ChartType) -> &'static [(LabelPlace, &'static str)] {
    use LabelPlace as P;
    match kind.kind {
        _ if kind.is_solid() => &[(P::Usual, "Show")],
        ChartKind::Column | ChartKind::Bar if kind.stacking != Stacking::None => &[
            (P::Center, "Center"),
            (P::InsideEnd, "Inside End"),
            (P::InsideBase, "Inside Base"),
        ],
        ChartKind::Column | ChartKind::Bar | ChartKind::Histogram => &[
            (P::Center, "Center"),
            (P::InsideEnd, "Inside End"),
            (P::InsideBase, "Inside Base"),
            (P::OutsideEnd, "Outside End"),
        ],
        ChartKind::Waterfall | ChartKind::Pie => &[
            (P::Center, "Center"),
            (P::InsideEnd, "Inside End"),
            (P::OutsideEnd, "Outside End"),
        ],
        ChartKind::Line | ChartKind::Scatter | ChartKind::Bubble => {
            &[(P::Center, "Center"), (P::Usual, "Above")]
        }
        _ => &[(P::Usual, "Show")],
    }
}
