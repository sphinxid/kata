//! Font, Paragraph, Tabs, and Borders and Shading.

use kata_model::typography as names;
use kata_model::{
    Alignment, BorderSpec, BorderStyle, CellBorders, ColorValue, DocOp, EmphasisMark, FontRef,
    LineSpacing, PageVerticalAlign, Paragraph, ParagraphProps, ResolvedParagraphProps,
    ResolvedRunProps, Run, RunProps, TabAlignment, TabLeader, TabStop, ToggleProp, Transaction,
    UnderlineStyle, VerticalAlign,
};
use kata_primitives::{Color, EighthPt, HalfPt, Line240, Twip};

use super::{
    BORDER_STYLES, FormData, FormKind, LINE_WIDTHS, Target, line_width_names, place, plain_color,
    same, to_twips, twips,
};
use crate::controller::AppController;
use crate::form::{Form, Key, Sample, Unit};
use crate::paint::Paint;
use crate::widgets::UiRect;

const FACES: [&str; 4] = ["Regular", "Italic", "Bold", "Bold Italic"];
const SIZES: [&str; 21] = [
    "8", "9", "10", "10.5", "11", "12", "14", "16", "18", "20", "22", "24", "26", "28", "32", "36",
    "40", "48", "56", "64", "72",
];
/// The boxes of the Font dialog.
type Switch = (
    Key,
    &'static str,
    fn(&ResolvedRunProps) -> bool,
    fn(&mut RunProps) -> &mut ToggleProp,
);
const SWITCHES: [Switch; 9] = [
    ("strike", "Strikethrough", |p| p.strike, |d| &mut d.strike),
    (
        "double_strike",
        "Double strikethrough",
        |p| p.double_strike,
        |d| &mut d.double_strike,
    ),
    (
        "small_caps",
        "Small caps",
        |p| p.small_caps,
        |d| &mut d.small_caps,
    ),
    ("all_caps", "All caps", |p| p.all_caps, |d| &mut d.all_caps),
    ("hidden", "Hidden", |p| p.vanish, |d| &mut d.vanish),
    ("shadow", "Shadow", |p| p.shadow, |d| &mut d.shadow),
    ("outline", "Outline", |p| p.outline, |d| &mut d.outline),
    ("emboss", "Emboss", |p| p.emboss, |d| &mut d.emboss),
    ("engrave", "Engrave", |p| p.engrave, |d| &mut d.engrave),
];
/// Boxes of which only one can be on.
const EITHER: [[Key; 2]; 5] = [
    ["strike", "double_strike"],
    ["superscript", "subscript"],
    ["small_caps", "all_caps"],
    ["emboss", "engrave"],
    ["outline", "emboss"],
];

const ALIGNMENTS: [(Alignment, &str); 5] = [
    (Alignment::Left, "Left"),
    (Alignment::Center, "Centered"),
    (Alignment::Right, "Right"),
    (Alignment::Justify, "Justified"),
    (Alignment::Distributed, "Distributed"),
];
const PARAGRAPH_SWITCHES: [(Key, &str); 6] = [
    ("widow", "Widow/Orphan control"),
    ("keep_next", "Keep with next"),
    ("keep_lines", "Keep lines together"),
    ("break_before", "Page break before"),
    ("no_numbers", "Suppress line numbers"),
    ("no_hyphens", "Don't hyphenate"),
];
const ASIAN: [(Key, &str, bool); 6] = [
    (
        "w:kinsoku",
        "Use Asian rules for controlling first and last character",
        true,
    ),
    ("w:wordWrap", "Keep Latin words whole", true),
    ("w:overflowPunct", "Allow hanging punctuation", true),
    (
        "w:topLinePunct",
        "Compress punctuation at the start of a line",
        false,
    ),
    (
        "w:autoSpaceDE",
        "Adjust space between Asian and Latin text",
        true,
    ),
    (
        "w:autoSpaceDN",
        "Adjust space between Asian text and numbers",
        true,
    ),
];
const TEXT_ALIGNMENTS: [(&str, &str); 5] = [
    ("auto", "Automatic"),
    ("top", "Top"),
    ("center", "Centered"),
    ("baseline", "Baseline"),
    ("bottom", "Bottom"),
];

const TAB_ALIGNMENTS: [(TabAlignment, &str); 5] = [
    (TabAlignment::Left, "Left"),
    (TabAlignment::Center, "Center"),
    (TabAlignment::Right, "Right"),
    (TabAlignment::Decimal, "Decimal"),
    (TabAlignment::Bar, "Bar"),
];
const LEADERS: [(TabLeader, &str); 5] = [
    (TabLeader::None, "None"),
    (TabLeader::Dot, "Dots ....."),
    (TabLeader::Hyphen, "Dashes -----"),
    (TabLeader::Underscore, "Line _____"),
    (TabLeader::MiddleDot, "Middle dots"),
];

const FAR: f64 = 31_680.0;

pub(crate) fn on_off(on: bool) -> ToggleProp {
    if on {
        ToggleProp::ToggleOn
    } else {
        ToggleProp::ForceOff
    }
}

pub(crate) fn size_text(size: HalfPt) -> String {
    let whole = size.0 / 2;
    if size.0.is_multiple_of(2) {
        whole.to_string()
    } else {
        format!("{whole}.5")
    }
}

fn is_off(attributes: &str) -> bool {
    ["\"0\"", "\"false\"", "\"off\""]
        .iter()
        .any(|v| attributes.contains(v))
}

/// Forms of letters and numbers to choose from: key, label, setting and choices.
type LetterForm = (
    Key,
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);
const LETTER_FORMS: [LetterForm; 3] = [
    (
        "ligatures",
        "Ligatures:",
        names::LIGATURES,
        &names::LIGATURE_CHOICES,
    ),
    (
        "number_form",
        "Number forms:",
        names::NUMBER_FORM,
        &names::NUMBER_FORM_CHOICES,
    ),
    (
        "number_spacing",
        "Number spacing:",
        names::NUMBER_SPACING,
        &names::NUMBER_SPACING_CHOICES,
    ),
];

impl AppController {
    /// The formats of the text a dialog is about, without repeats.
    pub(crate) fn run_props_of(&mut self, target: Target) -> Vec<ResolvedRunProps> {
        if target == Target::Find {
            let mut props = self.find_format().cloned().unwrap_or_default();
            props.char_style = None;
            let normal = ParagraphProps::default();
            let theme = &self.doc.theme;
            return vec![
                self.doc
                    .styles
                    .resolve_run_props(&normal, &props, None, theme),
            ];
        }
        if target == Target::Style {
            let Some(style) = self.style_in_form().cloned() else {
                return Vec::new();
            };
            let mut styles = self.doc.styles.clone();
            let props = if style.kind == kata_model::StyleKind::Character {
                (ParagraphProps::default(), Some(style.id.clone()))
            } else {
                let id = Some(style.id.clone());
                let ppr = ParagraphProps {
                    style_id: id,
                    ..ParagraphProps::default()
                };
                (ppr, None)
            };
            styles.styles.insert(style.id.clone(), style);
            let run = RunProps {
                char_style: props.1,
                ..RunProps::default()
            };
            return vec![styles.resolve_run_props(&props.0, &run, None, &self.doc.theme)];
        }
        let mut found: Vec<ResolvedRunProps> = Vec::new();
        if !self.doc.selection.is_collapsed() {
            for (para, from, to) in self.selected_ranges() {
                let Some(p) = self.doc.paragraph(para) else {
                    continue;
                };
                let mut at = 0;
                for run in &p.runs {
                    let end = at + run.logical_len();
                    if end > from
                        && at < to
                        && let Some(props) = self.doc.resolve_run_props(para, &run.props)
                        && !found.contains(&props)
                    {
                        found.push(props);
                    }
                    at = end;
                }
            }
        }
        if found.is_empty() {
            found.push(self.active_resolved_run_props());
        }
        found
    }

    /// The selected part of each paragraph.
    pub(crate) fn selected_ranges(&self) -> Vec<(kata_primitives::NodeId, usize, usize)> {
        if !self.marked_ranges().is_empty() {
            return self.marked_ranges().to_vec();
        }
        let sel = self.doc.selection;
        let ids = self.doc.story_paragraph_ids(sel.head.paragraph);
        let place = |id| ids.iter().position(|&other| other == id);
        let (Some(a), Some(b)) = (place(sel.anchor.paragraph), place(sel.head.paragraph)) else {
            return Vec::new();
        };
        let (a, b) = ((a, sel.anchor.byte_offset), (b, sel.head.byte_offset));
        let (first, last) = (a.min(b), a.max(b));
        let part = |n: usize| {
            let len = self.doc.paragraph(ids[n]).map_or(0, Paragraph::logical_len);
            let from = if n == first.0 { first.1 } else { 0 };
            let to = if n == last.0 { last.1 } else { len };
            (ids[n], from, to)
        };
        (first.0..=last.0).map(part).collect()
    }

    pub(crate) fn font_form(&mut self, target: Target) -> Form {
        let props = self.run_props_of(target);
        let props = &props[..];
        let mut f = Form::new(FormKind::Font(target), "Font", 520.0);
        f.tab("Font");
        let fonts = self.font_menu();
        let font = same(props, |p| p.font_family.clone());
        let at = font.as_ref().and_then(|font| {
            fonts
                .iter()
                .position(|name| name.eq_ignore_ascii_case(font))
        });
        let face = same(props, |p| usize::from(p.italic) + 2 * usize::from(p.bold));
        let size = same(props, |p| p.size).map(size_text);
        f.text("font", "Font:", 6, font.unwrap_or_default());
        f.pick("face", "Font style:", 3, FACES, face);
        f.text("size", "Size:", 3, size.clone().unwrap_or_default());
        f.list("fonts", "", 9, 5, &fonts, at);
        let at = size.and_then(|s| place(SIZES.map(String::from), &s));
        f.list("sizes", "", 3, 5, SIZES, at);
        let color = same(props, |p| p.color).and_then(plain_color);
        f.color("color", "Font color:", 4, "Automatic", color);
        let line = same(props, |p| p.underline);
        let line = line.and_then(|u| UnderlineStyle::ALL.iter().position(|(s, ..)| *s == u));
        let names = UnderlineStyle::ALL.map(|(_, _, name)| name);
        f.pick("underline", "Underline style:", 4, names, line);
        let color = same(props, |p| (p.underline_color, p.color));
        let color = color.filter(|(line, text)| line != text);
        let color = color.map(|(line, _)| ColorValue::Rgb(line));
        f.color("line_color", "Underline color:", 4, "Same as text", color);
        f.title("Effects");
        for (n, (key, label, is_on, _)) in SWITCHES.iter().enumerate() {
            if n == 2 {
                for (key, label, align) in [
                    ("superscript", "Superscript", VerticalAlign::Superscript),
                    ("subscript", "Subscript", VerticalAlign::Subscript),
                ] {
                    f.check(key, label, 4, same(props, |p| p.vertical_align == align));
                }
            }
            f.check(key, label, 4, same(props, is_on));
        }
        f.title("Preview");
        f.add("sample", "", 12, crate::form::Input::Preview(56.0));

        f.tab("Advanced");
        f.title("Character spacing");
        let scale = same(props, |p| f64::from(p.scale));
        f.number(
            "scale",
            "Scale:",
            4,
            Unit::Percent,
            scale,
            10.0,
            (1.0, 600.0),
        );
        let spacing = same(props, |p| p.spacing.0);
        let kind = spacing.map(|s| usize::from(s != 0) + usize::from(s < 0));
        f.pick(
            "spacing",
            "Spacing:",
            4,
            ["Normal", "Expanded", "Condensed"],
            kind,
        );
        let by = spacing.map(|s| f64::from(s.abs()));
        f.number("spacing_by", "By:", 4, Unit::Points, by, 2.0, (0.0, FAR));
        let raise = same(props, |p| p.raise.0);
        let kind = raise.map(|s| usize::from(s != 0) + usize::from(s < 0));
        f.pick(
            "position",
            "Position:",
            4,
            ["Normal", "Raised", "Lowered"],
            kind,
        );
        let by = raise.map(|s| f64::from(s.abs()));
        f.number("position_by", "By:", 4, Unit::Points, by, 10.0, (0.0, FAR));
        let mark = same(props, |p| p.emphasis);
        let mark = mark.and_then(|m| EmphasisMark::ALL.iter().position(|(own, ..)| *own == m));
        let names = EmphasisMark::ALL.map(|(_, _, name)| name);
        f.pick("emphasis", "Emphasis mark:", 4, names, mark);
        f.title("Kerning and letter forms");
        let kern = same(props, |p| p.typography.kerning);
        f.check(
            "kern",
            "Kerning for fonts of",
            4,
            kern.map(|smallest| smallest.is_some()),
        );
        let from = kern.map(|smallest| f64::from(smallest.map_or(16, |s| s.0)) * 10.0);
        let range = (20.0, 32_000.0);
        f.number("kern_from", "at least:", 4, Unit::Points, from, 20.0, range);
        for (key, label, name, choices) in LETTER_FORMS {
            let at = same(props, |p| names::chosen(&p.typography, name, choices)).flatten();
            f.pick(key, label, 6, choices.iter().map(|c| c.1), at);
        }
        let set = same(props, |p| p.typography.stylistic_sets).and_then(|sets| {
            let one = sets.count_ones() < 2;
            one.then(|| sets.bit_width() as usize)
        });
        let sets = (0..=20).map(|n| match n {
            0 => "Default".to_string(),
            n => format!("Set {n}"),
        });
        f.pick("sets", "Stylistic set:", 6, sets, set);
        let other = same(props, |p| p.typography.contextual_alternates);
        f.check("alternates", "Use contextual alternates", 6, other);
        f.title("Fonts for other scripts");
        for (key, label, font) in [
            (
                "asian",
                "Asian text font:",
                same(props, |p| p.asian_font.clone()),
            ),
            (
                "complex",
                "Arabic and Hebrew font:",
                same(props, |p| p.complex_font.clone()),
            ),
        ] {
            let names = std::iter::once("(as other text)").chain(fonts.iter().map(String::as_str));
            let names: Vec<String> = names.map(String::from).collect();
            let at = font.map(|f| {
                let known = names.iter().position(|n| n.eq_ignore_ascii_case(&f));
                known.unwrap_or(0)
            });
            f.pick(key, label, 6, names, at);
        }
        f.tab = 0;
        if target == Target::Selection {
            f.button("default", "Set As Default...", 4);
        }
        f.focus_on("font");
        f
    }

    pub(super) fn font_form_changed(&self, f: &mut Form, key: Key) {
        match key {
            "fonts" | "sizes" => {
                let to = if key == "fonts" { "font" } else { "size" };
                if let Some(text) = f.chosen_text(key).map(String::from) {
                    f.set_text(to, text);
                }
            }
            "font" | "size" => {
                let list = if key == "font" { "fonts" } else { "sizes" };
                let typed = f.text_of(key).trim().to_lowercase();
                let names: Vec<String> = if key == "font" {
                    self.font_menu()
                } else {
                    SIZES.map(String::from).into()
                };
                let exact = names.iter().position(|n| n.to_lowercase() == typed);
                let start = names
                    .iter()
                    .position(|n| n.to_lowercase().starts_with(&typed));
                f.set_options(list, names, exact.or(start.filter(|_| !typed.is_empty())));
            }
            "spacing" | "position" => {
                let by = if key == "spacing" {
                    "spacing_by"
                } else {
                    "position_by"
                };
                let start = if key == "spacing" { 20.0 } else { 60.0 };
                if f.chosen(key) == Some(0) {
                    f.set_number(by, 0.0);
                } else if f.number_of(by).unwrap_or(0.0) == 0.0 {
                    f.set_number(by, start);
                }
            }
            "spacing_by" | "position_by" => {
                let kind = if key == "spacing_by" {
                    "spacing"
                } else {
                    "position"
                };
                if f.number_of(key).unwrap_or(0.0) > 0.0 && f.chosen(kind).unwrap_or(0) == 0 {
                    f.choose(kind, 1);
                }
            }
            _ => {
                for pair in EITHER {
                    if f.is_on(key)
                        && let Some(at) = pair.iter().position(|k| *k == key)
                        && !matches!(
                            f.part(pair[1 - at]).map(|p| &p.input),
                            Some(crate::form::Input::Check(Some(false)))
                        )
                    {
                        f.set_check(pair[1 - at], false);
                    }
                }
            }
        }
    }

    /// The changes that were made in a Font dialog.
    pub(crate) fn font_delta(f: &Form) -> Result<RunProps, String> {
        let mut d = RunProps::default();
        let named = |name: &str| FontRef::Direct(name.trim().to_string());
        if f.was_changed("font") && !f.text_of("font").trim().is_empty() {
            d.font = Some(named(f.text_of("font")));
        }
        if let Some(face) = f.chosen("face").filter(|_| f.was_changed("face")) {
            d.italic = on_off(face % 2 == 1);
            d.bold = on_off(face >= 2);
        }
        if f.was_changed("size") && !f.text_of("size").trim().is_empty() {
            let size = f.text_of("size").trim().replace(',', ".").parse::<f64>();
            let size = size.ok().filter(|s| (1.0..=1638.0).contains(s));
            let size = size.ok_or("Size: use a number between 1 and 1638")?;
            d.size = Some(HalfPt((size * 2.0).round() as u16));
        }
        if f.was_changed("color") {
            d.color = Some(f.color_of("color").unwrap_or(ColorValue::Auto));
        }
        if let Some(at) = f.chosen("underline").filter(|_| f.was_changed("underline")) {
            d.underline = Some(UnderlineStyle::ALL[at].0);
        }
        if f.was_changed("line_color") {
            d.underline_color = Some(f.color_of("line_color").unwrap_or(ColorValue::Auto));
        }
        for (key, _, _, prop) in SWITCHES {
            if f.was_changed(key) {
                *prop(&mut d) = on_off(f.is_on(key));
            }
        }
        if f.any_changed(&["superscript", "subscript"]) {
            d.vertical_align = Some(if f.is_on("superscript") {
                VerticalAlign::Superscript
            } else if f.is_on("subscript") {
                VerticalAlign::Subscript
            } else {
                VerticalAlign::Baseline
            });
        }
        if let Some(scale) = f.number_of("scale").filter(|_| f.was_changed("scale")) {
            d.scale = Some(scale.round() as u16);
        }
        let signed = |kind: Key, by: Key| {
            let value = f.number_of(by).filter(|_| f.any_changed(&[kind, by]))?;
            let sign = if f.chosen(kind) == Some(2) { -1.0 } else { 1.0 };
            Some(to_twips(value * sign))
        };
        d.spacing = signed("spacing", "spacing_by");
        d.raise = signed("position", "position_by");
        if let Some(at) = f.chosen("emphasis").filter(|_| f.was_changed("emphasis")) {
            d.emphasis = Some(EmphasisMark::ALL[at].0);
        }
        let other = |key: Key| {
            let name = f.chosen_text(key).filter(|_| f.was_changed(key))?;
            let own = f.chosen(key) != Some(0);
            Some(named(if own { name } else { "" }))
        };
        let mut keep = |name: &str, value: &str| {
            d.extras.insert(name.into(), names::setting(name, value));
        };
        if f.any_changed(&["kern", "kern_from"]) {
            // Typing a size is meant to turn it on.
            let on = f.is_on("kern") || !f.was_changed("kern");
            let from = f.number_of("kern_from").unwrap_or(160.0) / 10.0;
            let from = if on { from.round() } else { 0.0 };
            keep(names::KERNING, &from.to_string());
        }
        for (key, _, name, choices) in LETTER_FORMS {
            if let Some(at) = f.chosen(key).filter(|_| f.was_changed(key)) {
                keep(name, choices[at].0);
            }
        }
        if let Some(set) = f.chosen("sets").filter(|_| f.was_changed("sets")) {
            let set = Some(set).filter(|n| *n > 0);
            let set = set.map(|n| n.to_string()).unwrap_or_default();
            keep(names::STYLISTIC_SETS, &set);
        }
        if f.was_changed("alternates") {
            let on = f.is_on("alternates");
            keep(names::CONTEXTUAL_ALTERNATES, if on { "1" } else { "0" });
        }
        d.asian_font = other("asian");
        d.complex_font = other("complex");
        Ok(d)
    }

    pub(super) fn apply_font_form(&mut self, f: &Form, target: Target) -> Result<(), String> {
        let delta = Self::font_delta(f)?;
        self.apply_run_delta(target, &delta);
        Ok(())
    }

    pub(crate) fn apply_run_delta(&mut self, target: Target, delta: &RunProps) {
        if *delta == RunProps::default() {
            return;
        }
        match target {
            Target::Selection => self.toggle_run_format(|_, d| *d = delta.clone()),
            Target::Style => {
                if let Some(style) = self.style_in_form() {
                    style.rpr.apply_delta(delta);
                }
            }
            Target::Find => {
                if let Some(format) = self.find_format() {
                    format.apply_delta(delta);
                }
            }
        }
    }

    pub(super) fn font_sample(
        &mut self,
        f: &Form,
        target: Target,
        room: (f32, f32),
    ) -> Option<Sample> {
        // The form is not in its place while it is drawn, so the style is looked up below it.
        let base = self.run_props_of(target).into_iter().next()?;
        let mut props = plain_props(&base);
        props.apply_delta(&Self::font_delta(f).unwrap_or_default());
        props.vanish = ToggleProp::ForceOff;
        let selected = (target == Target::Selection && !self.doc.selection.is_collapsed())
            .then(|| kata_io::selected_text(&self.doc, self.doc.selection))
            .map(|text| text.lines().next().unwrap_or_default().trim().to_string())
            .filter(|t| !t.is_empty());
        let text = selected.unwrap_or_else(|| f.text_of("font").to_string());
        let text: String = text.chars().take(60).collect();
        let mut doc = self.sample_document();
        let id = doc.first_paragraph_id();
        let para = doc.paragraphs.get_mut(&id)?;
        para.props = ParagraphProps {
            alignment: Some(Alignment::Center),
            space_after: Some(Twip::ZERO),
            ..ParagraphProps::default()
        };
        para.runs = vec![Run::text(text, props.clone())];
        // Light letters need a dark ground to be seen.
        let color = doc.resolve_run_props(id, &props).map(|p| p.color);
        if color.is_some_and(|c| c.r.min(c.g).min(c.b) > 0xD0) {
            doc.settings.page_color = Some(Color::rgb(0x80, 0x80, 0x80));
        }
        self.sample(doc, room, 1.0, |s| {
            s.vertical_align = PageVerticalAlign::Center;
        })
    }

    // --------------------------------------------------------------------------------- paragraph

    pub(crate) fn paragraph_props_of(&mut self, target: Target) -> Vec<ResolvedParagraphProps> {
        if target == Target::Style {
            let Some(style) = self.style_in_form().cloned() else {
                return Vec::new();
            };
            let mut styles = self.doc.styles.clone();
            let props = ParagraphProps {
                style_id: Some(style.id.clone()),
                ..ParagraphProps::default()
            };
            styles.styles.insert(style.id.clone(), style);
            return vec![styles.resolve_paragraph_props(&props, None, &self.doc.theme)];
        }
        let ids = self.selected_paragraphs();
        let resolve = |id| {
            let mut props = self.doc.resolve_paragraph_props(id)?;
            let own = &self.doc.paragraph(id)?.props;
            if let Some(level) = props.list_ref.and_then(|l| self.doc.numbering.get_level(l)) {
                if own.indent_left.is_none() {
                    props.indent_left = level.indent_left;
                }
                if own.first_line_indent.is_none() {
                    props.first_line_indent = -level.hanging;
                }
            }
            Some(props)
        };
        ids.into_iter().filter_map(resolve).collect()
    }

    pub(crate) fn paragraph_form(&mut self, target: Target) -> Form {
        let props = self.paragraph_props_of(target);
        let props = &props[..];
        let mut f = Form::new(FormKind::Paragraph(target), "Paragraph", 500.0);
        f.tab("Indents and Spacing");
        f.title("General");
        let align = same(props, |p| p.alignment);
        let align = align.and_then(|a| ALIGNMENTS.iter().position(|(own, _)| *own == a));
        f.pick("align", "Alignment:", 4, ALIGNMENTS.map(|(_, n)| n), align);
        let level = same(props, |p| p.outline_level.map_or(0, |l| usize::from(l) + 1));
        let levels = std::iter::once("Body text".to_string());
        let levels = levels.chain((1..=9).map(|n| format!("Level {n}")));
        f.pick("level", "Outline level:", 4, levels, level);
        let direction = same(props, |p| usize::from(p.bidi));
        f.pick(
            "bidi",
            "Direction:",
            4,
            ["Left to right", "Right to left"],
            direction,
        );
        f.title("Indentation");
        // Word shows the place of the first line as the left indent of a hanging one.
        let left = same(props, |p| {
            twips(p.indent_left + p.first_line_indent.min(Twip::ZERO))
        });
        let reach = (-FAR, FAR);
        f.number("left", "Left:", 3, Unit::Inches, left, 144.0, reach);
        let right = same(props, |p| twips(p.indent_right));
        f.number("right", "Right:", 3, Unit::Inches, right, 144.0, reach);
        let first = same(props, |p| p.first_line_indent.0);
        let special = first.map(|v| usize::from(v != 0) + usize::from(v < 0));
        f.pick(
            "special",
            "Special:",
            3,
            ["(none)", "First line", "Hanging"],
            special,
        );
        let by = first.map(|v| f64::from(v.abs()));
        f.number("by", "By:", 3, Unit::Inches, by, 144.0, (0.0, FAR));
        f.title("Spacing");
        let before = same(props, |p| twips(p.space_before));
        f.number(
            "before",
            "Before:",
            3,
            Unit::Points,
            before,
            120.0,
            (0.0, FAR),
        );
        let after = same(props, |p| twips(p.space_after));
        f.number("after", "After:", 3, Unit::Points, after, 120.0, (0.0, FAR));
        let line = same(props, |p| p.line_spacing);
        let rules = [
            "Single",
            "1.5 lines",
            "Double",
            "At least",
            "Exactly",
            "Multiple",
        ];
        let (rule, unit, at) = match line {
            None => (None, Unit::Count, None),
            Some(LineSpacing::Auto(Line240(240))) => (Some(0), Unit::Count, None),
            Some(LineSpacing::Auto(Line240(360))) => (Some(1), Unit::Count, None),
            Some(LineSpacing::Auto(Line240(480))) => (Some(2), Unit::Count, None),
            Some(LineSpacing::AtLeast(t)) => (Some(3), Unit::Points, Some(twips(t))),
            Some(LineSpacing::Exact(t)) => (Some(4), Unit::Points, Some(twips(t))),
            Some(LineSpacing::Auto(l)) => (Some(5), Unit::Count, Some(f64::from(l.0) / 240.0)),
        };
        f.pick("rule", "Line spacing:", 3, rules, rule);
        let (step, range) = if unit == Unit::Points {
            (20.0, (14.0, FAR))
        } else {
            (0.5, (0.06, 132.0))
        };
        f.number("at", "At:", 3, unit, at, step, range);
        let same_style = same(props, |p| p.contextual_spacing);
        f.check(
            "same_style",
            "Don't add space between paragraphs of the same style",
            12,
            same_style,
        );
        f.title("Preview");
        f.add("sample", "", 12, crate::form::Input::Preview(110.0));

        f.tab("Line and Page Breaks");
        f.title("Pagination");
        for (n, (key, label)) in PARAGRAPH_SWITCHES.into_iter().enumerate() {
            if n == 4 {
                f.title("Formatting exceptions");
            }
            let on = same(props, |p| match key {
                "widow" => p.widow_control,
                "keep_next" => p.keep_next,
                "keep_lines" => p.keep_lines,
                "break_before" => p.page_break_before,
                "no_numbers" => p.no_line_numbers,
                _ => p.no_hyphenation,
            });
            f.check(key, label, 12, on);
        }
        if target == Target::Selection {
            f.title("Tab stops");
            f.button("tabs", "Tabs...", 3);
        }

        f.tab("Asian Typography");
        let kept = self.kept_paragraph_settings(target);
        f.title("Line breaks and spacing");
        for (key, label, usual) in ASIAN {
            let on = same(&kept, |k| k.get(key).map_or(usual, |v| !is_off(v)));
            f.check(key, label, 12, on);
        }
        let align = same(&kept, |k| {
            let own = k.get("w:textAlignment");
            let find = |v: &String| {
                let named = |(name, _): &(&str, &str)| v.contains(&format!("\"{name}\""));
                TEXT_ALIGNMENTS.iter().position(named)
            };
            own.and_then(find).unwrap_or(0)
        });
        f.pick(
            "text_align",
            "Text alignment:",
            5,
            TEXT_ALIGNMENTS.map(|(_, n)| n),
            align,
        );
        f.note("These settings are kept in the file for Word. Kata lays Asian text out by the usual rules.");
        f.tab = 0;
        if target == Target::Selection {
            f.button("default", "Set As Default...", 4);
        }
        f
    }

    fn kept_paragraph_settings(
        &mut self,
        target: Target,
    ) -> Vec<std::collections::BTreeMap<String, String>> {
        if target == Target::Style {
            let style = self.style_in_form();
            return style.map(|s| s.ppr.extras.clone()).into_iter().collect();
        }
        let ids = self.selected_paragraphs();
        let props = ids.into_iter().filter_map(|id| self.doc.paragraph(id));
        props.map(|p| p.props.extras.clone()).collect()
    }

    pub(super) fn paragraph_form_changed(f: &mut Form, key: Key) {
        match key {
            "special" => {
                if f.chosen(key) == Some(0) {
                    f.set_number("by", 0.0);
                } else if f.number_of("by").unwrap_or(0.0) == 0.0 {
                    f.set_number("by", 720.0);
                }
            }
            "by" if f.number_of(key).unwrap_or(0.0) > 0.0 && f.chosen("special") == Some(0) => {
                f.choose("special", 1);
            }
            "rule" => {
                let in_points = matches!(f.chosen(key), Some(3 | 4));
                if in_points {
                    f.set_unit("at", Unit::Points, 20.0, (14.0, FAR));
                } else {
                    f.set_unit("at", Unit::Count, 0.5, (0.06, 132.0));
                }
                match f.chosen(key) {
                    Some(3 | 4) => f.set_number("at", 240.0),
                    Some(5) => f.set_number("at", 3.0),
                    _ => f.set_text("at", ""),
                }
            }
            "at" if matches!(f.chosen("rule"), None | Some(0..=2)) => {
                f.set_unit("at", Unit::Count, 0.5, (0.06, 132.0));
                f.choose("rule", 5);
            }
            _ => {}
        }
    }

    fn change_paragraph(f: &Form, p: &mut ParagraphProps, shown: &ResolvedParagraphProps) {
        let changed = |key| f.was_changed(key);
        let length = |key| f.number_of(key).map(to_twips);
        if let Some(at) = f.chosen("align").filter(|_| changed("align")) {
            p.alignment = Some(ALIGNMENTS[at].0);
        }
        if let Some(at) = f.chosen("level").filter(|_| changed("level")) {
            // Nine says "body text" where a style has a level.
            p.outline_level = Some(if at == 0 { 9 } else { at as u8 - 1 });
        }
        if let Some(at) = f.chosen("bidi").filter(|_| changed("bidi")) {
            p.bidi = Some(at == 1);
        }
        if f.any_changed(&["left", "special", "by"]) {
            let mut first = shown.first_line_indent;
            let mut left = shown.indent_left + first.min(Twip::ZERO);
            if f.any_changed(&["special", "by"])
                && let Some(by) = length("by")
            {
                first = match f.chosen("special") {
                    Some(0) => Twip::ZERO,
                    Some(2) => -by,
                    _ => by,
                };
                p.first_line_indent = Some(first);
            }
            if let Some(typed) = length("left").filter(|_| changed("left")) {
                left = typed;
            }
            p.indent_left = Some(left - first.min(Twip::ZERO));
        }
        if let Some(right) = length("right").filter(|_| changed("right")) {
            p.indent_right = Some(right);
        }
        if let Some(before) = length("before").filter(|_| changed("before")) {
            p.space_before = Some(before);
        }
        if let Some(after) = length("after").filter(|_| changed("after")) {
            p.space_after = Some(after);
        }
        if f.any_changed(&["rule", "at"]) {
            let at = f.number_of("at");
            p.line_spacing = match f.chosen("rule") {
                Some(0) => Some(LineSpacing::Auto(Line240(240))),
                Some(1) => Some(LineSpacing::Auto(Line240(360))),
                Some(2) => Some(LineSpacing::Auto(Line240(480))),
                Some(3) => at.map(|v| LineSpacing::AtLeast(to_twips(v))),
                Some(4) => at.map(|v| LineSpacing::Exact(to_twips(v))),
                Some(5) => at.map(|v| LineSpacing::Auto(Line240((v * 240.0).round() as i32))),
                _ => None,
            }
            .or(p.line_spacing);
        }
        for (key, slot) in [
            ("same_style", &mut p.contextual_spacing),
            ("widow", &mut p.widow_control),
            ("keep_next", &mut p.keep_next),
            ("keep_lines", &mut p.keep_lines),
            ("break_before", &mut p.page_break_before),
            ("no_numbers", &mut p.no_line_numbers),
            ("no_hyphens", &mut p.no_hyphenation),
        ] {
            if changed(key) {
                *slot = Some(f.is_on(key));
            }
        }
        for (key, ..) in ASIAN {
            if changed(key) {
                let value = u8::from(f.is_on(key));
                p.extras.insert(key.into(), format!("w:val=\"{value}\""));
            }
        }
        if let Some(at) = f.chosen("text_align").filter(|_| changed("text_align")) {
            let value = format!("w:val=\"{}\"", TEXT_ALIGNMENTS[at].0);
            p.extras.insert("w:textAlignment".into(), value);
        }
    }

    /// What the dialog shows, as a format for the style Normal.
    pub(crate) fn paragraph_defaults(&mut self, f: &Form) -> ParagraphProps {
        let shown = self
            .paragraph_props_of(Target::Selection)
            .into_iter()
            .next();
        let shown = shown.unwrap_or_default();
        let mut own = ParagraphProps {
            alignment: Some(shown.alignment),
            indent_left: Some(shown.indent_left),
            indent_right: Some(shown.indent_right),
            first_line_indent: Some(shown.first_line_indent),
            space_before: Some(shown.space_before),
            space_after: Some(shown.space_after),
            line_spacing: Some(shown.line_spacing),
            ..ParagraphProps::default()
        };
        Self::change_paragraph(f, &mut own, &shown);
        own
    }

    pub(super) fn apply_paragraph_form(&mut self, f: &Form, target: Target) {
        let shown = self.paragraph_props_of(target);
        if target == Target::Style {
            if let (Some(style), Some(shown)) = (self.style_in_form(), shown.first()) {
                Self::change_paragraph(f, &mut style.ppr, shown);
            }
            return;
        }
        let mut shown = shown.iter();
        self.edit_paragraphs("Format Paragraph", |props| {
            if let Some(shown) = shown.next() {
                Self::change_paragraph(f, props, shown);
            }
        });
    }

    pub(super) fn paragraph_sample(
        &mut self,
        f: &Form,
        target: Target,
        room: (f32, f32),
    ) -> Option<Sample> {
        let shown = self.paragraph_props_of(target).into_iter().next()?;
        let mut own = ParagraphProps {
            alignment: Some(shown.alignment),
            indent_left: Some(shown.indent_left),
            indent_right: Some(shown.indent_right),
            first_line_indent: Some(shown.first_line_indent),
            space_before: Some(shown.space_before),
            space_after: Some(shown.space_after),
            line_spacing: Some(shown.line_spacing),
            bidi: Some(shown.bidi),
            ..ParagraphProps::default()
        };
        Self::change_paragraph(f, &mut own, &shown);
        (own.page_break_before, own.keep_next, own.outline_level) = (None, None, None);
        let gray = |text: &str| {
            let props = RunProps {
                color: Some(ColorValue::Rgb(Color::rgb(0xB0, 0xB0, 0xB0))),
                size: Some(HalfPt(20)),
                ..RunProps::default()
            };
            vec![Run::text(text.trim_end().to_string(), props)]
        };
        let black = RunProps {
            size: Some(HalfPt(20)),
            color: Some(ColorValue::Rgb(Color::BLACK)),
            ..RunProps::default()
        };
        let here = self.doc.paragraph(self.doc.selection.head.paragraph);
        let mut text = here.map(Paragraph::plain_text).unwrap_or_default();
        text.retain(|c| !c.is_control() && c != '\u{FFFC}');
        if text.trim().is_empty() || target == Target::Style {
            text = "Sample text ".repeat(18);
        }
        let text: String = text.chars().take(320).collect();
        let mut doc = self.sample_document();
        let first = doc.first_paragraph_id();
        let tight = ParagraphProps {
            space_after: Some(Twip::ZERO),
            line_spacing: Some(LineSpacing::Auto(Line240::SINGLE)),
            ..ParagraphProps::default()
        };
        let (middle, last) = (doc.alloc_node_id(), doc.alloc_node_id());
        for (id, props, runs) in [
            (first, tight.clone(), gray(&"Previous paragraph ".repeat(9))),
            (middle, own, vec![Run::text(text, black)]),
            (last, tight, gray(&"Following paragraph ".repeat(14))),
        ] {
            let mut para = Paragraph::new(id, props);
            para.runs = runs;
            doc.paragraphs.insert(id, para);
        }
        doc.sections[0].blocks = [first, middle, last]
            .map(kata_model::Block::Paragraph)
            .into();
        let section = &self.doc.sections[self.current_section()].props;
        let wide = section.content_width().0.max(2_880) as f32 / 15.0;
        self.sample(doc, room, (room.0 / wide).min(1.0), |s| {
            (s.margin_top, s.margin_left, s.margin_right) = (Twip(100), Twip(200), Twip(200));
        })
    }

    // -------------------------------------------------------------------------------------- tabs

    pub(crate) fn tabs_form(&mut self, target: Target) -> Form {
        let props = self.paragraph_props_of(target);
        let tabs = props.into_iter().next().map(|p| p.tabs).unwrap_or_default();
        let mut f = Form::new(FormKind::Tabs(target), "Tabs", 420.0);
        f.text("at", "Tab stop position:", 6, "");
        let usual = Some(twips(self.doc.settings.default_tab_stop));
        f.number(
            "usual",
            "Default tab stops:",
            6,
            Unit::Inches,
            usual,
            144.0,
            (20.0, FAR),
        );
        f.list("stops", "", 6, 6, Vec::<String>::new(), None);
        f.note("Type a position and press Set. A tab in the text goes to the next stop.");
        if let Some(note) = f.parts.last_mut() {
            note.span = 6;
        }
        f.pick(
            "align",
            "Alignment:",
            6,
            TAB_ALIGNMENTS.map(|(_, n)| n),
            Some(0),
        );
        f.pick("leader", "Leader:", 6, LEADERS.map(|(_, n)| n), Some(0));
        f.button("set", "Set", 4);
        f.button("clear", "Clear", 4);
        f.button("clear_all", "Clear All", 4);
        f.data = FormData::Tabs(tabs);
        Self::list_tabs(&mut f, None);
        f
    }

    fn list_tabs(f: &mut Form, at: Option<Twip>) {
        let FormData::Tabs(tabs) = &f.data else {
            return;
        };
        let names = tabs.iter().map(|t| Unit::Inches.show(twips(t.position)));
        let names: Vec<String> = names.collect();
        let at = at.and_then(|at| tabs.iter().position(|t| t.position == at));
        f.set_options("stops", names, at);
    }

    pub(super) fn tabs_form_changed(f: &mut Form, key: Key) {
        let chosen = f.chosen("stops");
        let FormData::Tabs(tabs) = &mut f.data else {
            return;
        };
        let Some(tab) = chosen.and_then(|n| tabs.get_mut(n)) else {
            return;
        };
        match key {
            "stops" => {
                let tab = *tab;
                f.set_text("at", Unit::Inches.show(twips(tab.position)));
                if let Some(n) = place(TAB_ALIGNMENTS.map(|(a, _)| a), &tab.alignment) {
                    f.choose("align", n);
                }
                if let Some(n) = place(LEADERS.map(|(l, _)| l), &tab.leader) {
                    f.choose("leader", n);
                }
            }
            "align" | "leader" => Self::press_in_tabs(f, "set"),
            _ => {}
        }
    }

    pub(super) fn press_in_tabs(f: &mut Form, key: Key) {
        let typed = f.text_of("at").trim().to_string();
        let at = Unit::Inches.read(&typed).map(to_twips);
        let stop = TabStop {
            position: at.unwrap_or(Twip::ZERO),
            alignment: TAB_ALIGNMENTS[f.chosen("align").unwrap_or(0)].0,
            leader: LEADERS[f.chosen("leader").unwrap_or(0)].0,
        };
        let FormData::Tabs(tabs) = &mut f.data else {
            return;
        };
        match key {
            "clear_all" => tabs.clear(),
            _ if at.is_none() => {
                f.error = Some("Type a position first, such as 2.5\" or 6 cm".into());
                return;
            }
            "clear" => tabs.retain(|t| Some(t.position) != at),
            _ => {
                tabs.retain(|t| Some(t.position) != at);
                tabs.push(stop);
                tabs.sort_by_key(|t| t.position);
            }
        }
        if key != "set" {
            f.set_text("at", "");
        }
        Self::list_tabs(f, at);
    }

    pub(super) fn apply_tabs_form(&mut self, f: &mut Form, target: Target) -> Result<(), String> {
        // A position that was typed but not set counts too, as in Word.
        if !f.text_of("at").trim().is_empty() && f.was_changed("at") {
            Self::press_in_tabs(f, "set");
            if let Some(error) = f.error.take() {
                return Err(error);
            }
        }
        let usual = f.number_of("usual").filter(|_| f.was_changed("usual"));
        let FormData::Tabs(tabs) = &f.data else {
            return Ok(());
        };
        if let Some(usual) = usual.map(to_twips) {
            let mut settings = self.doc.settings.clone();
            settings.default_tab_stop = usual;
            let op = DocOp::SetSettings {
                settings: Box::new(settings),
            };
            self.commit_tx(Transaction::new("Default Tab Stops", vec![op]));
        }
        let change = |own: &mut ParagraphProps, inherited: &[TabStop]| {
            let mut all = tabs.clone();
            // Stops of the style that are gone have to be cleared by name.
            for tab in inherited {
                if !tabs.iter().any(|t| t.position == tab.position) {
                    all.push(TabStop {
                        alignment: TabAlignment::Clear,
                        ..*tab
                    });
                }
            }
            all.retain(|t| !inherited.contains(t));
            all.sort_by_key(|t| t.position);
            own.tabs = all;
        };
        if target == Target::Style {
            if let Some(style) = self.style_in_form() {
                change(&mut style.ppr, &[]);
            }
            return Ok(());
        }
        let styles = self.doc.styles.clone();
        let theme = self.doc.theme.clone();
        self.edit_paragraphs("Set Tab Stops", |props| {
            let bare = ParagraphProps {
                tabs: Vec::new(),
                ..props.clone()
            };
            let inherited = styles.resolve_paragraph_props(&bare, None, &theme).tabs;
            change(props, &inherited);
        });
        Ok(())
    }

    // ----------------------------------------------------------------------- borders and shading

    pub(crate) fn borders_form(&mut self, target: Target) -> Form {
        let props = self.paragraph_props_of(target);
        let runs = self.run_props_of(target);
        let borders = same(&props, |p| p.borders.clone())
            .flatten()
            .unwrap_or_default();
        let sides = [&borders.top, &borders.bottom, &borders.left, &borders.right];
        let own = sides
            .into_iter()
            .flatten()
            .find(|b| b.style != BorderStyle::None);
        let text_box = same(&runs, |p| p.border).flatten();
        let in_text = target == Target::Selection
            && !self.doc.selection.is_collapsed()
            && self.selected_ranges().len() == 1
            && own.is_none();
        let mut f = Form::new(FormKind::Borders(target), "Borders and Shading", 500.0);
        f.tab("Borders");
        let setting = match (own, sides.iter().filter(|s| s.is_some()).count()) {
            (None, _) if in_text && text_box.is_some() => 1,
            (None, _) => 0,
            (Some(_), 4) => 1,
            _ => 2,
        };
        f.pick(
            "setting",
            "Setting:",
            4,
            ["None", "Box", "Custom"],
            Some(setting),
        );
        add_line_fields(&mut f, own, text_box);
        f.title("Sides");
        for (key, label, side) in [
            ("top", "Top", &borders.top),
            ("bottom", "Bottom", &borders.bottom),
            ("left", "Left", &borders.left),
            ("right", "Right", &borders.right),
        ] {
            let on = side.as_ref().is_some_and(|s| s.style != BorderStyle::None);
            f.check(key, label, 3, Some(on || (in_text && text_box.is_some())));
        }
        let space = own.map_or(1, |b| b.space_pt);
        let space = Some(f64::from(space) * 20.0);
        f.number(
            "space",
            "From text:",
            4,
            Unit::Points,
            space,
            20.0,
            (0.0, 620.0),
        );
        f.add("sample", "", 12, crate::form::Input::Preview(90.0));
        f.tab("Shading");
        let fill = if in_text {
            same(&runs, |p| p.shading).flatten()
        } else {
            same(&props, |p| p.shading).flatten()
        };
        let fill = fill.filter(|c| c.a > 0).map(ColorValue::Rgb);
        f.color("fill", "Fill:", 6, "No color", fill);
        f.add("sample2", "", 12, crate::form::Input::Preview(90.0));
        if target == Target::Selection {
            for tab in 0..2 {
                f.tab = tab;
                let key = if tab == 0 { "to" } else { "to2" };
                f.pick(
                    key,
                    "Apply to:",
                    6,
                    ["Paragraph", "Text"],
                    Some(usize::from(in_text)),
                );
                if let Some(part) = f.parts.last_mut() {
                    part.tab = tab;
                }
            }
            f.tab = 0;
        }
        f
    }

    pub(super) fn borders_form_changed(f: &mut Form, key: Key) {
        let all = |f: &mut Form, on: bool| {
            for side in ["top", "bottom", "left", "right"] {
                f.set_check(side, on);
            }
        };
        match key {
            "setting" => match f.chosen(key) {
                Some(0) => all(f, false),
                Some(1) => all(f, true),
                _ => {}
            },
            "to" | "to2" => {
                let other = if key == "to" { "to2" } else { "to" };
                if let Some(at) = f.chosen(key).filter(|at| f.chosen(other) != Some(*at)) {
                    f.choose(other, at);
                }
                if f.chosen(key) == Some(1) && f.chosen("setting") == Some(2) {
                    // Text has a line on all sides or none.
                    f.choose("setting", 1);
                    all(f, true);
                }
            }
            "top" | "bottom" | "left" | "right" => {
                let on = ["top", "bottom", "left", "right"].map(|s| f.is_on(s));
                let setting = match on {
                    [false, false, false, false] => 0,
                    [true, true, true, true] => 1,
                    _ => 2,
                };
                f.choose("setting", setting);
            }
            "style" | "line_color" | "width" if f.chosen("setting") == Some(0) => {
                f.choose("setting", 1);
                all(f, true);
            }
            _ => {}
        }
    }

    pub(super) fn apply_borders_form(&mut self, f: &Form, target: Target) {
        let line = f.any_changed(&[
            "setting",
            "style",
            "line_color",
            "width",
            "top",
            "bottom",
            "left",
            "right",
            "space",
        ]);
        let to_text = f.chosen("to") == Some(1);
        let spec = line_of(f, f.number_of("space").unwrap_or(0.0));
        let none = BorderSpec {
            style: BorderStyle::None,
            width: EighthPt(0),
            color: ColorValue::Auto,
            space_pt: 0,
        };
        let fill = f.color_of("fill");
        if to_text {
            let mut delta = RunProps::default();
            if line {
                let on = f.chosen("setting") != Some(0);
                delta.border = Some(if on {
                    BorderSpec {
                        space_pt: 0,
                        ..spec
                    }
                } else {
                    none
                });
            }
            if f.was_changed("fill") {
                delta.shading = Some(fill.unwrap_or(ColorValue::Auto));
            }
            self.apply_run_delta(target, &delta);
            return;
        }
        let side = |key| f.is_on(key).then(|| spec.clone());
        let borders = CellBorders {
            top: side("top"),
            bottom: side("bottom"),
            left: side("left"),
            right: side("right"),
        };
        let change = |props: &mut ParagraphProps| {
            if line {
                props.borders = Some(borders.clone());
            }
            if f.was_changed("fill") {
                props.shading.clone_from(&fill);
            }
        };
        if target == Target::Style {
            if let Some(style) = self.style_in_form() {
                change(&mut style.ppr);
            }
        } else {
            self.edit_paragraphs("Borders and Shading", change);
        }
    }

    pub(super) fn draw_border_preview(&self, p: &mut Paint<'_>, f: &Form, r: UiRect) {
        let theme = &self.doc.theme;
        let page = UiRect::new(r.x + r.w * 0.2, r.y + 16.0, r.w * 0.6, r.h - 32.0);
        if let Some(fill) = f.color_of("fill") {
            p.fill(page, 0.0, fill.resolve(theme, Color::WHITE));
        }
        for n in 0..4 {
            let y = page.y + page.h * (n as f32 + 0.8) / 4.6;
            let right = page.x + page.w * if n == 3 { 0.6 } else { 0.94 };
            let from = (page.x + page.w * 0.06, y);
            p.line(from, (right, y), 4.0, Color::rgb(0xC8, 0xC8, 0xC8));
        }
        let line = line_of(f, 0.0);
        let color = line.color.resolve(theme, Color::BLACK);
        let wide = (f32::from(line.width.0) / 6.0).max(1.0);
        let (x0, y0, x1, y1) = (page.x, page.y, page.x + page.w, page.y + page.h);
        for (key, from, to) in [
            ("top", (x0, y0), (x1, y0)),
            ("bottom", (x0, y1), (x1, y1)),
            ("left", (x0, y0), (x0, y1)),
            ("right", (x1, y0), (x1, y1)),
        ] {
            if f.is_on(key) {
                draw_line_style(p, from, to, wide, line.style, color);
            }
        }
    }
}

/// Style, colour and width of a line.
pub(super) fn add_line_fields(
    f: &mut Form,
    own: Option<&BorderSpec>,
    text: Option<kata_model::ResolvedBorder>,
) {
    let style = own.map(|b| b.style).or(text.map(|t| t.style));
    let style = place(
        BORDER_STYLES.map(|(s, _)| s),
        &style.unwrap_or(BorderStyle::Single),
    );
    f.pick(
        "style",
        "Style:",
        4,
        BORDER_STYLES.map(|(_, n)| n),
        style.or(Some(0)),
    );
    let width = own
        .map(|b| b.width.0)
        .or(text.map(|t| t.width.0))
        .unwrap_or(4);
    let near = LINE_WIDTHS.iter().enumerate();
    let near = near.min_by_key(|(_, w)| w.abs_diff(width)).map(|(n, _)| n);
    f.pick("width", "Width:", 4, line_width_names(), near);
    let color = match (own, text) {
        (Some(own), _) => Some(own.color.clone()).filter(|c| *c != ColorValue::Auto),
        (None, Some(text)) => plain_color(text.color),
        _ => None,
    };
    f.color("line_color", "Color:", 4, "Automatic", color);
}

/// The line described by the fields of [`add_line_fields`].
pub(super) fn line_of(f: &Form, space: f64) -> BorderSpec {
    BorderSpec {
        style: BORDER_STYLES[f.chosen("style").unwrap_or(0)].0,
        width: EighthPt(LINE_WIDTHS[f.chosen("width").unwrap_or(1)]),
        color: f.color_of("line_color").unwrap_or(ColorValue::Auto),
        space_pt: (space / 20.0).round().clamp(0.0, 31.0) as u16,
    }
}

pub(crate) fn draw_line_style(
    p: &mut Paint<'_>,
    from: (f32, f32),
    to: (f32, f32),
    wide: f32,
    style: BorderStyle,
    color: Color,
) {
    let across = (from.1 - to.1).abs() < f32::EPSILON;
    let shift = |by: f32| {
        let (dx, dy) = if across { (0.0, by) } else { (by, 0.0) };
        ((from.0 + dx, from.1 + dy), (to.0 + dx, to.1 + dy))
    };
    let dash = match style {
        BorderStyle::Dashed => 7.0,
        BorderStyle::Dotted => 2.5,
        _ => 0.0,
    };
    match style {
        BorderStyle::None => {}
        BorderStyle::Double => {
            for by in [-1.5, 1.5] {
                let (from, to) = shift(by);
                p.line(from, to, 1.0, color);
            }
        }
        _ if dash > 0.0 => {
            let long = (to.0 - from.0) + (to.1 - from.1);
            let mut at = 0.0;
            while at < long {
                let end = (at + dash).min(long);
                let point = |at: f32| {
                    if across {
                        (from.0 + at, from.1)
                    } else {
                        (from.0, from.1 + at)
                    }
                };
                p.line(point(at), point(end), wide, color);
                at += dash * 1.8;
            }
        }
        _ => p.line(from, to, wide, color),
    }
}

/// Direct formatting that looks like a resolved format, for previews.
pub(crate) fn plain_props(p: &ResolvedRunProps) -> RunProps {
    RunProps {
        font: Some(FontRef::Direct(p.font_family.clone())),
        size: Some(p.size),
        bold: on_off(p.bold),
        italic: on_off(p.italic),
        underline: Some(p.underline),
        underline_color: Some(ColorValue::Rgb(p.underline_color)),
        strike: on_off(p.strike),
        double_strike: on_off(p.double_strike),
        all_caps: on_off(p.all_caps),
        small_caps: on_off(p.small_caps),
        color: Some(ColorValue::Rgb(p.color)),
        highlight: p.highlight,
        vertical_align: Some(p.vertical_align),
        spacing: Some(p.spacing),
        effects: p.effects.clone(),
        scale: Some(p.scale),
        raise: Some(p.raise),
        border: p.border.map(|b| BorderSpec {
            style: b.style,
            width: b.width,
            color: ColorValue::Rgb(b.color),
            space_pt: 0,
        }),
        shading: p.shading.map(ColorValue::Rgb),
        emphasis: Some(p.emphasis),
        emboss: on_off(p.emboss),
        engrave: on_off(p.engrave),
        outline: on_off(p.outline),
        shadow: on_off(p.shadow),
        extras: p.typography.settings(),
        ..RunProps::default()
    }
}
