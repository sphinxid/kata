//! Envelopes and sheets of labels, alone or for mail merge.

use kata_model::{
    Block, CellMargins, CellVerticalAlign, DocOp, DocPos, Document, FieldFlags, InlineKind,
    LineSpacing, MergeKind, Orientation, Paragraph, ParagraphProps, Run, RunProps,
    SectionBreakType, SectionProps, Selection, StyleDef, Table, TableAutoFit, TableCell, TableRow,
    Transaction,
};
use kata_primitives::{HalfPt, NodeId, Twip};

use super::{FormData, FormKind, to_twips};
use crate::controller::AppController;
use crate::form::{Form, Input, Key, Unit};
use crate::paint::Paint;
use crate::widgets::UiRect;

/// Names of envelopes with their long and short side.
const ENVELOPES: [(&str, i32, i32); 12] = [
    ("Size 10 (4 1/8 x 9 1/2 in)", 13_680, 5_940),
    ("Size 6 3/4 (3 5/8 x 6 1/2 in)", 9_360, 5_220),
    ("Monarch (3 7/8 x 7 1/2 in)", 10_800, 5_580),
    ("Size 9 (3 7/8 x 8 7/8 in)", 12_780, 5_580),
    ("Size 11 (4 1/2 x 10 3/8 in)", 14_940, 6_480),
    ("Size 12 (4 3/4 x 11 in)", 15_840, 6_840),
    ("DL (110 x 220 mm)", 12_472, 6_236),
    ("C4 (229 x 324 mm)", 18_369, 12_983),
    ("C5 (162 x 229 mm)", 12_983, 9_184),
    ("C6 (114 x 162 mm)", 9_184, 6_463),
    ("C65 (114 x 229 mm)", 12_983, 6_463),
    ("Invitation (110 x 156 mm)", 8_844, 6_236),
];
const EDGE: Twip = Twip(360);

/// A sheet of labels. Lengths are in twips.
#[derive(Clone, Debug, PartialEq)]
pub struct LabelSheet {
    pub name: String,
    pub page: (i32, i32),
    pub top: i32,
    pub side: i32,
    /// From one label to the next
    pub pitch: (i32, i32),
    pub size: (i32, i32),
    pub across: usize,
    pub down: usize,
}

const LETTER: (i32, i32) = (12_240, 15_840);
const A4: (i32, i32) = (11_906, 16_838);
pub(crate) const VENDORS: [&str; 3] = ["Avery US Letter", "Avery A4/A5", "Own sizes"];

fn sheet(
    name: &str,
    page: (i32, i32),
    (top, side): (i32, i32),
    pitch: (i32, i32),
    size: (i32, i32),
    (across, down): (usize, usize),
) -> LabelSheet {
    LabelSheet {
        name: name.to_string(),
        page,
        top,
        side,
        pitch,
        size,
        across,
        down,
    }
}

/// Labels in tenths of a millimetre in the middle of an A4 page.
fn metric(name: &str, size: (i32, i32), pitch: (i32, i32), count: (usize, usize)) -> LabelSheet {
    let twips = |tenths: i32| (f64::from(tenths) * 144.0 / 25.4).round() as i32;
    let taken = |pitch: i32, size: i32, count: usize| pitch * (count as i32 - 1) + size;
    let place = (
        twips((2970 - taken(pitch.1, size.1, count.1)) / 2),
        twips((2100 - taken(pitch.0, size.0, count.0)) / 2),
    );
    let both = |v: (i32, i32)| (twips(v.0), twips(v.1));
    sheet(name, A4, place, both(pitch), both(size), count)
}

/// The usual sheets of a vendor.
pub(crate) fn label_sheets(vendor: usize) -> Vec<LabelSheet> {
    let letter = |name, place, pitch, size, count| sheet(name, LETTER, place, pitch, size, count);
    match vendor {
        0 => vec![
            letter(
                "5160 Address Labels",
                (720, 270),
                (3960, 1440),
                (3780, 1440),
                (3, 10),
            ),
            letter(
                "5161 Address Labels",
                (720, 225),
                (6030, 1440),
                (5760, 1440),
                (2, 10),
            ),
            letter(
                "5162 Address Labels",
                (1210, 225),
                (6030, 1920),
                (5760, 1920),
                (2, 7),
            ),
            letter(
                "5163 Shipping Labels",
                (720, 225),
                (6030, 2880),
                (5760, 2880),
                (2, 5),
            ),
            letter(
                "5164 Shipping Labels",
                (720, 225),
                (6030, 4800),
                (5760, 4800),
                (2, 3),
            ),
            letter(
                "5167 Return Address Labels",
                (720, 405),
                (2970, 720),
                (2520, 720),
                (4, 20),
            ),
            letter(
                "5366 Filing Labels",
                (720, 765),
                (5760, 960),
                (4950, 960),
                (2, 15),
            ),
            letter(
                "5371 Business Cards",
                (720, 1080),
                (5040, 2880),
                (5040, 2880),
                (2, 5),
            ),
            letter(
                "5395 Name Badges",
                (840, 990),
                (5400, 3600),
                (4860, 3360),
                (2, 4),
            ),
            letter(
                "8160 Address Labels",
                (720, 270),
                (3960, 1440),
                (3780, 1440),
                (3, 10),
            ),
        ],
        1 => vec![
            metric("L7159 Address Labels", (635, 339), (660, 339), (3, 8)),
            metric("L7160 Address Labels", (635, 381), (660, 381), (3, 7)),
            metric("L7161 Address Labels", (635, 466), (660, 466), (3, 6)),
            metric("L7162 Address Labels", (991, 339), (1016, 339), (2, 8)),
            metric("L7163 Address Labels", (991, 381), (1016, 381), (2, 7)),
            metric("L7164 Address Labels", (635, 720), (660, 720), (3, 4)),
            metric("L7165 Parcel Labels", (991, 677), (1016, 677), (2, 4)),
            metric("L7166 Parcel Labels", (991, 931), (1016, 931), (2, 3)),
            metric("L7168 Parcel Labels", (1996, 1435), (1996, 1435), (1, 2)),
            metric("L7169 Parcel Labels", (991, 1390), (1016, 1390), (2, 2)),
            metric("L7173 Parcel Labels", (991, 570), (1016, 570), (2, 5)),
            metric("L7651 Mini Labels", (381, 212), (406, 212), (5, 13)),
        ],
        _ => Vec::new(),
    }
}

/// Vendor and product of a sheet by its name.
fn known_sheet(name: &str) -> Option<(usize, usize)> {
    (0..VENDORS.len()).find_map(|v| {
        let at = label_sheets(v).iter().position(|s| s.name == name)?;
        Some((v, at))
    })
}

impl LabelSheet {
    /// Why such a sheet is not possible.
    fn problem(&self) -> Option<&'static str> {
        let wide = self.side + self.pitch.0 * (self.across as i32 - 1) + self.size.0;
        let high = self.top + self.pitch.1 * (self.down as i32 - 1) + self.size.1;
        if self.size.0 > self.pitch.0 && self.across > 1 {
            Some("The labels are wider than the distance between them")
        } else if self.size.1 > self.pitch.1 && self.down > 1 {
            Some("The labels are higher than the distance between them")
        } else if wide > self.page.0 + 20 {
            Some("The labels are too wide for the page")
        } else if high > self.page.1 + 20 {
            Some("The labels are too high for the page")
        } else {
            None
        }
    }

    fn page_props(&self) -> SectionProps {
        SectionProps {
            page_width: Twip(self.page.0),
            page_height: Twip(self.page.1),
            margin_top: Twip(self.top),
            margin_bottom: Twip::ZERO,
            margin_left: Twip(self.side),
            margin_right: Twip::ZERO,
            header_distance: Twip::ZERO,
            footer_distance: Twip::ZERO,
            ..SectionProps::default()
        }
    }

    /// The table with the labels, their text, and the paragraph after it.
    fn table(
        &self,
        doc: &mut Document,
        mut text: impl FnMut(usize) -> Vec<Run>,
    ) -> (Table, Vec<Paragraph>, Paragraph) {
        let gap = if self.across > 1 {
            self.pitch.0 - self.size.0
        } else {
            0
        };
        let mut grid = Vec::new();
        for n in 0..self.across {
            if n > 0 && gap > 0 {
                grid.push(Twip(gap));
            }
            grid.push(Twip(self.size.0));
        }
        let mut paragraphs = Vec::new();
        let mut rows = Vec::new();
        let mut label = 0;
        for _ in 0..self.down {
            let mut cells = Vec::new();
            for (n, width) in grid.iter().enumerate() {
                let is_gap = gap > 0 && n % 2 == 1;
                let mut p = Paragraph::new(doc.alloc_node_id(), tight());
                if !is_gap {
                    p.runs = text(label);
                    label += 1;
                }
                cells.push(TableCell {
                    grid_span: 1,
                    width: Some(*width),
                    v_align: CellVerticalAlign::Center,
                    blocks: vec![Block::Paragraph(p.id)],
                    ..TableCell::default()
                });
                paragraphs.push(p);
            }
            rows.push(TableRow {
                cant_split: true,
                height: Some(Twip(self.pitch.1)),
                exact: true,
                cells,
                ..TableRow::default()
            });
        }
        let table = Table {
            id: doc.alloc_node_id(),
            auto_fit: TableAutoFit::Fixed,
            indent: Some(Twip::ZERO),
            cell_margins: CellMargins {
                top: Some(Twip::ZERO),
                bottom: Some(Twip::ZERO),
                left: Some(Twip(144)),
                right: Some(Twip(72)),
            },
            grid_cols: grid,
            rows,
            ..Table::default()
        };
        // Small enough to stay below the last label.
        let end = ParagraphProps {
            line_spacing: Some(LineSpacing::Exact(Twip(20))),
            rpr_mark: Some(RunProps {
                size: Some(HalfPt(2)),
                ..RunProps::default()
            }),
            ..tight()
        };
        let end = Paragraph::new(doc.alloc_node_id(), end);
        (table, paragraphs, end)
    }
}

fn tight() -> ParagraphProps {
    ParagraphProps {
        space_before: Some(Twip::ZERO),
        space_after: Some(Twip::ZERO),
        line_spacing: Some(LineSpacing::default()),
        ..ParagraphProps::default()
    }
}

fn run(content: InlineKind) -> Run {
    Run {
        content,
        ..Run::text("", RunProps::default())
    }
}

/// Lines of an address with breaks between them.
fn address_runs(text: &str) -> Vec<Run> {
    let mut out = Vec::new();
    for (n, line) in text.trim().lines().enumerate() {
        if n > 0 {
            out.push(run(InlineKind::SoftBreak));
        }
        if !line.trim().is_empty() {
            out.push(run(InlineKind::Text(line.trim().to_string())));
        }
    }
    out
}

fn next_record() -> Run {
    run(InlineKind::Field {
        code: "NEXT".into(),
        cached_result: "«Next Record»".into(),
        flags: FieldFlags::default(),
    })
}

/// What goes on an envelope and where.
struct Envelope {
    delivery: String,
    sender: String,
    size: usize,
    /// Place of the delivery address; `None` in the usual place.
    left: Option<Twip>,
    top: Option<Twip>,
    letters: HalfPt,
    small: HalfPt,
}

impl Envelope {
    fn of(f: &Form) -> Self {
        let points = |key: Key, usual: u16| {
            let size = f.number_of(key).map(|v| (v / 10.0).round() as u16);
            HalfPt(size.unwrap_or(usual))
        };
        Self {
            delivery: f.text_of("delivery").trim().to_string(),
            sender: if f.is_on("omit") {
                String::new()
            } else {
                f.text_of("sender").trim().to_string()
            },
            size: f.chosen("size").unwrap_or(0).min(ENVELOPES.len() - 1),
            left: f.number_of("left").map(to_twips),
            top: f.number_of("top").map(to_twips),
            letters: points("letters", 24),
            small: points("small", 20),
        }
    }

    fn props(&self) -> SectionProps {
        let (_, long, short) = ENVELOPES[self.size];
        SectionProps {
            page_width: Twip(long),
            page_height: Twip(short),
            orientation: Orientation::Landscape,
            margin_top: EDGE,
            margin_bottom: EDGE,
            margin_left: EDGE,
            margin_right: EDGE,
            header_distance: Twip::ZERO,
            footer_distance: Twip::ZERO,
            ..SectionProps::default()
        }
    }

    fn styles(&self) -> [StyleDef; 2] {
        let style = |id: &str, name: &str, size: HalfPt| StyleDef {
            id: id.into(),
            name: name.into(),
            based_on: Some("Normal".into()),
            priority: Some(99),
            ppr: tight(),
            rpr: RunProps {
                size: Some(size),
                ..RunProps::default()
            },
            ..StyleDef::default()
        };
        [
            style("EnvelopeAddress", "envelope address", self.letters),
            style("EnvelopeReturn", "envelope return", self.small),
        ]
    }

    /// The address of the sender, then that of the receiver.
    fn paragraphs(&self, doc: &mut Document) -> [Paragraph; 2] {
        let (_, long, short) = ENVELOPES[self.size];
        let line = i32::from(self.small.0) * 12;
        let count = self.sender.lines().count().max(1) as i32;
        let top = self.top.unwrap_or(Twip(short * 48 / 100)).0;
        let left = self.left.unwrap_or(Twip(long * 42 / 100)).0;
        let style = |id: &str| Some(id.to_string());
        let mut sender = Paragraph::new(
            doc.alloc_node_id(),
            ParagraphProps {
                style_id: style("EnvelopeReturn"),
                line_spacing: Some(LineSpacing::Exact(Twip(line))),
                ..ParagraphProps::default()
            },
        );
        sender.runs = address_runs(&self.sender);
        let mut delivery = Paragraph::new(
            doc.alloc_node_id(),
            ParagraphProps {
                style_id: style("EnvelopeAddress"),
                indent_left: Some(Twip((left - EDGE.0).max(0))),
                space_before: Some(Twip((top - EDGE.0 - line * count).max(0))),
                ..ParagraphProps::default()
            },
        );
        delivery.runs = address_runs(&self.delivery);
        [sender, delivery]
    }
}

fn add_envelope_fields(f: &mut Form, size: usize) {
    f.pick(
        "size",
        "Envelope size:",
        6,
        ENVELOPES.map(|(name, ..)| name),
        Some(size.min(ENVELOPES.len() - 1)),
    );
    let points = (Unit::Points, 20.0, (80.0, 1440.0));
    let (unit, step, range) = points;
    f.number(
        "letters",
        "Delivery text:",
        3,
        unit,
        Some(240.0),
        step,
        range,
    );
    f.number("small", "Return text:", 3, unit, Some(200.0), step, range);
    let range = (0.0, 20_000.0);
    f.number(
        "left",
        "Address from left:",
        3,
        Unit::Inches,
        None,
        144.0,
        range,
    );
    f.number(
        "top",
        "Address from top:",
        3,
        Unit::Inches,
        None,
        144.0,
        range,
    );
    f.add("sample", "", 6, Input::Preview(92.0));
}

fn add_label_fields(f: &mut Form, now: &LabelSheet) {
    let known = known_sheet(&now.name);
    let vendor = known.map_or(VENDORS.len() - 1, |k| k.0);
    f.pick("vendor", "Label vendors:", 5, VENDORS, Some(vendor));
    f.pick(
        "page",
        "Page:",
        4,
        ["Letter", "A4"],
        Some(usize::from(now.page == A4)),
    );
    f.add("sample", "", 3, Input::Preview(110.0));
    let names = label_sheets(vendor).into_iter().map(|s| s.name);
    f.list(
        "product",
        "Product number:",
        12,
        6,
        names,
        known.map(|k| k.1),
    );
    let range = (0.0, 20_000.0);
    let mut inch = |key: Key, label: &str, v: i32| {
        f.number(
            key,
            label,
            3,
            Unit::Inches,
            Some(f64::from(v)),
            144.0,
            range,
        );
    };
    inch("label_w", "Label width:", now.size.0);
    inch("label_h", "Label height:", now.size.1);
    inch("pitch_w", "Distance across:", now.pitch.0);
    inch("pitch_h", "Distance down:", now.pitch.1);
    inch("top", "Top margin:", now.top);
    inch("side", "Side margin:", now.side);
    let count = |f: &mut Form, key: Key, label: &str, n: usize| {
        f.number(key, label, 3, Unit::Count, Some(n as f64), 1.0, (1.0, 40.0));
    };
    count(f, "across", "Number across:", now.across);
    count(f, "down", "Number down:", now.down);
}

fn sheet_of(f: &Form) -> LabelSheet {
    let v = |key: Key| f.number_of(key).unwrap_or(0.0).round() as i32;
    let count = |key: Key| f.number_of(key).unwrap_or(1.0).round().max(1.0) as usize;
    let name = f.chosen_text("product").unwrap_or("Own size");
    LabelSheet {
        name: name.to_string(),
        page: if f.chosen("page") == Some(1) {
            A4
        } else {
            LETTER
        },
        top: v("top"),
        side: v("side"),
        pitch: (v("pitch_w"), v("pitch_h")),
        size: (v("label_w"), v("label_h")),
        across: count("across"),
        down: count("down"),
    }
}

impl AppController {
    fn last_sheet(&self) -> LabelSheet {
        let known = known_sheet(&self.settings.labels);
        let (vendor, at) = known.unwrap_or((0, 0));
        label_sheets(vendor).swap_remove(at)
    }

    /// Lines at the start of the document that look like an address, or the selected ones.
    fn address_in_document(&self) -> String {
        if !self.doc.selection.is_collapsed() {
            let text = self.selected_text();
            if text.lines().count() <= 8 {
                return text.trim().to_string();
            }
        }
        let sender = self.settings.address.trim();
        let mut group: Vec<String> = Vec::new();
        for id in self.doc.reading_order().into_iter().take(30) {
            let text = self.doc.paragraph(id).map(Paragraph::plain_text);
            let text = text.unwrap_or_default();
            for line in text.split('\n').chain((text.is_empty()).then_some("")) {
                let line = line.trim();
                if !line.is_empty() && line.chars().count() <= 60 {
                    group.push(line.to_string());
                    continue;
                }
                if let Some(found) = address(&group, sender) {
                    return found;
                }
                group.clear();
            }
        }
        address(&group, sender).unwrap_or_default()
    }

    pub(super) fn envelope_form(&self) -> Form {
        let mut f = Form::new(FormKind::Envelope, "Envelope", 560.0);
        f.lines(
            "delivery",
            "Delivery address:",
            7,
            5,
            &self.address_in_document(),
        );
        f.lines("sender", "Return address:", 5, 5, &self.settings.address);
        f.check("omit", "Omit the return address", 6, Some(false));
        f.check("keep", "Remember the return address", 6, Some(true));
        add_envelope_fields(&mut f, self.settings.envelope);
        f.button("print", "Print...", 4);
        f.note("Kata adds the envelope as the first page of the document.");
        f.ok = "Add to Document";
        f.focus_on("delivery");
        f
    }

    pub(super) fn envelope_options_form(&self) -> Form {
        let mut f = Form::new(FormKind::EnvelopeOptions, "Envelope Options", 520.0);
        add_envelope_fields(&mut f, self.settings.envelope);
        f.note("Then put the address block where the letters are to go.");
        f
    }

    fn keep_envelope_choices(&mut self, f: &Form) {
        self.settings.envelope = f.chosen("size").unwrap_or(0);
        if f.is_on("keep") {
            f.text_of("sender")
                .trim()
                .clone_into(&mut self.settings.address);
        }
        self.save_settings();
    }

    pub(super) fn print_envelope(&mut self) {
        let Some(form) = self.form.take() else {
            return;
        };
        self.keep_envelope_choices(&form);
        let envelope = Envelope::of(&form);
        self.forms_below.clear();
        let doc = self.envelope_document(&envelope);
        self.open_print_page(Some(doc));
    }

    fn envelope_document(&self, envelope: &Envelope) -> Document {
        let mut doc = self.sample_document();
        for style in envelope.styles() {
            doc.styles.styles.insert(style.id.clone(), style);
        }
        let paragraphs = envelope.paragraphs(&mut doc);
        doc.sections[0].props = envelope.props();
        set_blocks(&mut doc, paragraphs.into());
        doc
    }

    pub(super) fn apply_envelope(&mut self, f: &Form) -> Result<(), String> {
        let envelope = Envelope::of(f);
        if envelope.delivery.is_empty() && envelope.sender.is_empty() {
            return Err("Type an address for the envelope".into());
        }
        self.keep_envelope_choices(f);
        let mut ops: Vec<DocOp> = Vec::new();
        for style in envelope.styles() {
            let style = Box::new(style);
            ops.push(DocOp::UpsertStyle { style });
        }
        // An envelope that is there already is changed.
        let first = &self.doc.sections[0];
        let is_envelope = |id: NodeId| {
            let style = self
                .doc
                .paragraph(id)
                .and_then(|p| p.props.style_id.as_deref());
            matches!(style, Some("EnvelopeReturn" | "EnvelopeAddress"))
        };
        let has_one = self.doc.sections.len() > 1
            && first
                .blocks
                .iter()
                .all(|b| matches!(b, Block::Paragraph(id) if is_envelope(*id)));
        let (old_count, main_props) = (first.blocks.len(), first.props.clone());
        let paragraphs = envelope.paragraphs(&mut self.doc);
        let after = Selection::caret(DocPos::body(paragraphs[1].id, 0));
        let count = paragraphs.len();
        for (block_idx, paragraph) in paragraphs.into_iter().enumerate() {
            ops.push(DocOp::InsertParagraph {
                section_idx: 0,
                block_idx,
                paragraph,
            });
        }
        if has_one {
            for _ in 0..old_count {
                ops.push(DocOp::DeleteParagraph {
                    section_idx: 0,
                    block_idx: count,
                });
            }
        } else {
            ops.push(DocOp::InsertSectionBreak {
                section_idx: 0,
                block_idx: count,
                new_section_props: SectionProps {
                    break_type: SectionBreakType::NextPage,
                    page_number_start: Some(main_props.page_number_start.unwrap_or(1)),
                    ..main_props
                },
                fallback_para_id: self.doc.alloc_node_id(),
            });
        }
        ops.push(DocOp::SetSectionProps {
            section_idx: 0,
            props: envelope.props(),
        });
        let sel = self.doc.selection;
        let tx = Transaction::new("Envelope", ops).with_selections(sel, after);
        self.commit_tx(tx);
        self.scroll_y_px = 0.0;
        self.say("The envelope is the first page of the document");
        Ok(())
    }

    /// Makes the open document into envelopes for a mail merge, if it is empty, or a new one.
    pub(super) fn apply_envelope_options(&mut self, f: &Form) -> Result<(), String> {
        self.keep_envelope_choices(f);
        let envelope = Envelope {
            sender: self.settings.address.clone(),
            ..Envelope::of(f)
        };
        self.start_with(MergeKind::Envelopes, "Envelopes", |ctrl| {
            ctrl.envelope_document(&envelope)
        })?;
        // The address goes where the address block is wanted.
        let last = self.doc.sections[0].blocks.last();
        if let Some(Block::Paragraph(id)) = last {
            self.doc.selection = Selection::caret(DocPos::body(*id, 0));
        }
        Ok(())
    }

    /// Starts a merge that needs pages of its own. An empty document is used for it.
    fn start_with(
        &mut self,
        kind: MergeKind,
        name: &str,
        make: impl FnOnce(&Self) -> Document,
    ) -> Result<(), String> {
        let mut how = self.merge_settings();
        how.kind = kind;
        let mut doc = make(self);
        doc.settings.merge = Some(how);
        let is_empty = self.doc.paragraphs.len() <= 1
            && self.doc.floats.is_empty()
            && self.doc.reading_order().iter().all(|id| {
                let p = self.doc.paragraph(*id);
                p.is_none_or(|p| p.logical_len() == 0)
            });
        let was_same = self
            .doc
            .settings
            .merge
            .as_ref()
            .is_some_and(|m| m.kind == kind);
        if is_empty || (was_same && !self.dirty_since_save) {
            self.show_as_new_document(doc, name);
        } else {
            self.show_beside(doc, name)?;
        }
        self.say("Choose the recipients next, then insert the fields");
        Ok(())
    }

    // ---------------------------------------------------------------------------------- labels

    pub(super) fn labels_form(&self) -> Form {
        let mut f = Form::new(FormKind::Labels, "Labels", 500.0);
        let sheet = self.last_sheet();
        let address = self.address_in_document();
        f.lines("delivery", "Address:", 8, 5, &address);
        f.add("sample", "", 4, Input::Preview(98.0));
        f.check("own", "Use the return address", 12, Some(false));
        f.pick(
            "which",
            "Print:",
            6,
            ["Full page of the same label", "Single label"],
            Some(0),
        );
        for (key, label) in [("row", "Row:"), ("column", "Column:")] {
            f.number(key, label, 3, Unit::Count, Some(1.0), 1.0, (1.0, 40.0));
            f.enable(key, false);
        }
        f.note(sheet.name.clone());
        if let Some(part) = f.parts.last_mut() {
            part.key = "sheet";
        }
        f.button("options", "Options...", 4);
        f.button("print", "Print...", 4);
        f.ok = "New Document";
        f.data = FormData::Labels(Box::new(sheet));
        f.focus_on("delivery");
        f
    }

    pub(super) fn labels_changed(&self, f: &mut Form, key: Key) {
        match key {
            "own" => {
                let text = if f.is_on("own") {
                    self.settings.address.clone()
                } else {
                    self.address_in_document()
                };
                f.set_text("delivery", text);
            }
            "which" => {
                let single = f.chosen("which") == Some(1);
                f.enable("row", single);
                f.enable("column", single);
            }
            _ => {}
        }
    }

    fn label_document(&self, f: &Form) -> Document {
        let mut doc = self.sample_document();
        let FormData::Labels(sheet) = &f.data else {
            return doc;
        };
        let text = f.text_of("delivery").to_string();
        let whole = |key| f.number_of(key).map_or(1, |v| v.round().max(1.0) as usize);
        let only = (f.chosen("which") == Some(1))
            .then(|| (whole("row") - 1) * sheet.across + whole("column").min(sheet.across) - 1);
        let (table, mut paragraphs, end) = sheet.table(&mut doc, |n| {
            if only.is_none_or(|o| o == n) {
                address_runs(&text)
            } else {
                Vec::new()
            }
        });
        doc.sections[0].props = sheet.page_props();
        paragraphs.push(end);
        put_table(&mut doc, table, paragraphs);
        doc
    }

    pub(super) fn apply_labels(&mut self, f: &Form) -> Result<(), String> {
        if f.text_of("delivery").trim().is_empty() {
            return Err("Type an address for the labels".into());
        }
        let doc = self.label_document(f);
        self.show_beside(doc, "Labels")
    }

    pub(super) fn print_labels(&mut self) {
        if let Some(form) = self.form.take() {
            self.forms_below.clear();
            let doc = self.label_document(&form);
            self.open_print_page(Some(doc));
        }
    }

    pub(super) fn label_options_form(&self) -> Form {
        let below = self.form.as_ref().map(|f| &f.data);
        let now = match below {
            Some(FormData::Labels(sheet)) => (**sheet).clone(),
            _ => self.last_sheet(),
        };
        let mut f = Form::new(FormKind::LabelOptions, "Label Options", 560.0);
        add_label_fields(&mut f, &now);
        f
    }

    pub(super) fn label_options_changed(f: &mut Form, key: Key) {
        let vendor = f.chosen("vendor").unwrap_or(0);
        let sheets = label_sheets(vendor);
        match key {
            "vendor" => {
                let names = sheets.iter().map(|s| s.name.clone()).collect();
                f.set_options("product", names, Some(0));
            }
            "product" => {}
            _ => {
                // Changed lengths make a sheet of one's own.
                f.choose("vendor", VENDORS.len() - 1);
                f.set_options("product", Vec::new(), None);
                return;
            }
        }
        if let Some(s) = f.chosen("product").and_then(|n| sheets.get(n)) {
            f.choose("page", usize::from(s.page == A4));
            for (key, v) in [
                ("label_w", s.size.0),
                ("label_h", s.size.1),
                ("pitch_w", s.pitch.0),
                ("pitch_h", s.pitch.1),
                ("top", s.top),
                ("side", s.side),
            ] {
                f.set_number(key, f64::from(v));
            }
            f.set_number("across", s.across as f64);
            f.set_number("down", s.down as f64);
        }
    }

    pub(super) fn apply_label_options(&mut self, f: &Form) -> Result<(), String> {
        let sheet = sheet_of(f);
        if let Some(problem) = sheet.problem() {
            return Err(problem.into());
        }
        if known_sheet(&sheet.name).is_some() {
            self.settings.labels.clone_from(&sheet.name);
            self.save_settings();
        }
        if let Some(below) = self.forms_below.last_mut()
            && below.kind == FormKind::Labels
        {
            if let Some(part) = below.part_mut("sheet") {
                part.label.clone_from(&sheet.name);
            }
            below.data = FormData::Labels(Box::new(sheet));
            return Ok(());
        }
        self.start_with(MergeKind::Labels, "Labels", |ctrl| {
            let mut doc = ctrl.sample_document();
            let (table, mut paragraphs, end) = sheet.table(&mut doc, |n| {
                if n == 0 {
                    Vec::new()
                } else {
                    vec![next_record()]
                }
            });
            doc.sections[0].props = sheet.page_props();
            paragraphs.push(end);
            put_table(&mut doc, table, paragraphs);
            doc
        })?;
        self.show_gridlines = true;
        Ok(())
    }

    /// Copies the first label to all others.
    pub(crate) fn update_labels(&mut self) {
        let is_labels = self.merge_settings().kind == MergeKind::Labels;
        let blocks = self.doc.sections.iter().flat_map(|s| &s.blocks);
        let tables: Vec<NodeId> = blocks
            .filter_map(|b| match b {
                Block::Table(id) => Some(*id),
                Block::Paragraph(_) => None,
            })
            .collect();
        let first = tables.first().and_then(|id| {
            let cell = self.doc.tables.get(id)?.rows.first()?.cells.first()?;
            Some(cell.blocks.clone())
        });
        let Some(first) = first.filter(|_| is_labels) else {
            self.say("This is for labels: choose Start Mail Merge > Labels first");
            return;
        };
        let source: Vec<Paragraph> = first
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph(id) => self.doc.paragraph(*id).cloned(),
                Block::Table(_) => None,
            })
            .collect();
        let mut ops = Vec::new();
        for (n, id) in tables.iter().enumerate() {
            let Some(mut table) = self.doc.tables.get(id).cloned() else {
                continue;
            };
            // Narrow columns are the room between the labels.
            let widest = table.grid_cols.iter().map(|w| w.0).max().unwrap_or(0);
            let (mut upsert_paragraphs, mut remove_paragraphs) = (Vec::new(), Vec::new());
            for (r, row) in table.rows.iter_mut().enumerate() {
                for (c, cell) in row.cells.iter_mut().enumerate() {
                    let is_first = (n, r, c) == (0, 0, 0);
                    if is_first || cell.width.is_some_and(|w| w.0 * 2 < widest) {
                        continue;
                    }
                    for block in std::mem::take(&mut cell.blocks) {
                        if let Block::Paragraph(id) = block {
                            remove_paragraphs.push(id);
                        }
                    }
                    for (n, p) in source.iter().enumerate() {
                        let mut copy = p.clone();
                        copy.id = self.doc.alloc_node_id();
                        if n == 0 {
                            copy.runs.insert(0, next_record());
                        }
                        cell.blocks.push(Block::Paragraph(copy.id));
                        upsert_paragraphs.push(copy);
                    }
                }
            }
            ops.push(DocOp::ReplaceTable {
                table_id: *id,
                table,
                upsert_paragraphs,
                remove_paragraphs,
            });
        }
        let sel = Selection::caret(DocPos::body(source[0].id, 0));
        self.commit_tx(Transaction::new("Update Labels", ops).with_selections(sel, sel));
        self.say("All labels are like the first one");
    }

    // --------------------------------------------------------------------------------- pictures

    pub(super) fn draw_mail_piece(p: &mut Paint<'_>, f: &Form, r: UiRect) {
        let ink = kata_primitives::Color::rgb(0x40, 0x40, 0x40);
        let faint = kata_primitives::Color::rgb(0x90, 0x90, 0x90);
        let fit = |size: (i32, i32)| {
            let zoom = ((r.w - 16.0) / size.0 as f32).min((r.h - 12.0) / size.1 as f32);
            let (w, h) = (size.0 as f32 * zoom, size.1 as f32 * zoom);
            let page = UiRect::new(r.x + (r.w - w) * 0.5, r.y + (r.h - h) * 0.5, w, h);
            (page, zoom)
        };
        if matches!(f.kind, FormKind::Envelope | FormKind::EnvelopeOptions) {
            let envelope = Envelope::of(f);
            let (_, long, short) = ENVELOPES[envelope.size];
            let (page, zoom) = fit((long, short));
            p.outline(page, 1.0, 1.0, ink);
            let stamp = UiRect::new(page.x + page.w - 14.0, page.y + 4.0, 10.0, 12.0);
            p.outline(stamp, 0.0, 1.0, faint);
            let left = envelope.left.map_or(long * 42 / 100, |v| v.0).min(long);
            let top = envelope.top.map_or(short * 48 / 100, |v| v.0).min(short);
            let mut lines = |x: f32, y: f32, w: f32| {
                for n in 0..3 {
                    let y = y + 4.0 * n as f32;
                    p.line((x, y), (x + w - 6.0 * n as f32, y), 1.5, faint);
                }
            };
            if !f.is_on("omit") {
                lines(page.x + 5.0, page.y + 6.0, 26.0);
            }
            lines(
                page.x + left as f32 * zoom,
                page.y + top as f32 * zoom,
                40.0,
            );
            return;
        }
        let sheet = match &f.data {
            FormData::Labels(sheet) => (**sheet).clone(),
            _ => sheet_of(f),
        };
        let (page, zoom) = fit(sheet.page);
        p.outline(page, 1.0, 1.0, ink);
        for row in 0..sheet.down {
            for column in 0..sheet.across {
                let x = sheet.side + sheet.pitch.0 * column as i32;
                let y = sheet.top + sheet.pitch.1 * row as i32;
                let label = UiRect::new(
                    page.x + x as f32 * zoom,
                    page.y + y as f32 * zoom,
                    (sheet.size.0 as f32 * zoom - 1.0).max(1.0),
                    (sheet.size.1 as f32 * zoom - 1.0).max(1.0),
                );
                p.outline(label, 1.0, 0.8, faint);
            }
        }
    }
}

/// The lines, if they look like an address of somebody else.
fn address(lines: &[String], sender: &str) -> Option<String> {
    let numbers = lines.iter().any(|l| l.chars().any(|c| c.is_ascii_digit()));
    let other = lines
        .iter()
        .any(|l| l.contains(['@', ':']) || l.ends_with(','));
    let text = lines.join("\n");
    let fits = (3..=6).contains(&lines.len()) && numbers && !other && text != sender;
    fits.then_some(text)
}

/// Fills an empty document.
fn set_blocks(doc: &mut Document, paragraphs: Vec<Paragraph>) {
    doc.paragraphs.clear();
    let blocks = &mut doc.sections[0].blocks;
    blocks.clear();
    for p in paragraphs {
        blocks.push(Block::Paragraph(p.id));
        doc.paragraphs.insert(p.id, p);
    }
    let first = doc.first_paragraph_id();
    doc.selection = Selection::caret(DocPos::body(first, 0));
    doc.mark_all_dirty();
}

fn put_table(doc: &mut Document, table: Table, mut paragraphs: Vec<Paragraph>) {
    let end = paragraphs.pop().into_iter().collect();
    set_blocks(doc, end);
    doc.sections[0].blocks.insert(0, Block::Table(table.id));
    for p in paragraphs {
        doc.paragraphs.insert(p.id, p);
    }
    let first = table.rows.first().and_then(|r| r.cells.first());
    if let Some(Block::Paragraph(id)) = first.and_then(|c| c.blocks.first()) {
        doc.selection = Selection::caret(DocPos::body(*id, 0));
    }
    doc.tables.insert(table.id, table);
    doc.refresh_cell_text();
    doc.mark_all_dirty();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_sheets_fit_their_page() {
        for sheet in (0..2).flat_map(label_sheets) {
            assert_eq!(sheet.problem(), None, "{}", sheet.name);
        }
        let mut own = label_sheets(0).remove(0);
        own.size.0 = 9000;
        assert!(own.problem().is_some());
    }

    #[test]
    fn addresses_are_found() {
        let lines = |text: &str| text.lines().map(str::to_string).collect::<Vec<_>>();
        let ann = "Ann Lee\n12 Main St\nSpringfield, IL 62701";
        assert_eq!(address(&lines(ann), "").as_deref(), Some(ann));
        assert_eq!(address(&lines(ann), ann), None);
        assert_eq!(address(&lines("Dear Ann,\nthis\nis 1"), ""), None);
    }
}
