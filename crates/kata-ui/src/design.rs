//! The look of a whole document: style sets, theme colours and fonts, paragraph spacing, cover
//! pages, and making the text fit on one page less.

use kata_model::{
    Alignment, BorderSpec, BorderStyle, CellBorders, ColorValue, DocOp, DocPos, Document,
    EmphasisMark, FontRef, InlineKind, LineSpacing, PageTextDirection, Paragraph, ParagraphProps,
    Run, RunProps, Selection, StyleDef, Theme, ThemeColorScheme, ThemeColorSlot, ThemeFontSlot,
    ToggleProp, Transaction,
};
use kata_primitives::{Color, EighthPt, HalfPt, Line240, Twip};

use crate::controller::{AppController, FormatPainterState};

/// Name, dark 2, light 2, six accents, link and visited link.
pub(crate) const COLOR_SCHEMES: [(&str, &str); 12] = [
    (
        "Office",
        "0E2841 E8E8E8 156082 E97132 196B24 0F9ED5 A02B93 4EA72E 467886 96607D",
    ),
    (
        "Office 2013 - 2022",
        "44546A E7E6E6 4472C4 ED7D31 A5A5A5 FFC000 5B9BD5 70AD47 0563C1 954F72",
    ),
    (
        "Office 2007 - 2010",
        "1F497D EEECE1 4F81BD C0504D 9BBB59 8064A2 4BACC6 F79646 0000FF 800080",
    ),
    (
        "Grayscale",
        "000000 F8F8F8 DDDDDD B2B2B2 969696 808080 5F5F5F 4D4D4D 5F5F5F 919191",
    ),
    (
        "Blue Warm",
        "242852 ACCBF9 4A66AC 629DD1 297FD5 7F8FA9 5AA2AE 9D90A0 9454C3 3EBBF0",
    ),
    (
        "Blue",
        "17406D DBEFF9 0F6FC6 009DD9 0BD0D9 10CF9B 7CCA62 A5C249 F49100 85DFD0",
    ),
    (
        "Green",
        "455F51 E3DED1 549E39 8AB833 C0CF3A 029676 4AB5C4 0989B1 6B9F25 BA6906",
    ),
    (
        "Yellow",
        "39302A E5DEDB FFCA08 F8931D CE8D3E EC7016 E64823 9C6A6A 2998E3 7F723D",
    ),
    (
        "Orange",
        "637052 CCDDEA E48312 BD582C 865640 9B8357 C2BC80 94A088 2998E3 8C8C8C",
    ),
    (
        "Red",
        "323232 E5C243 A5300F D55816 E19825 B19C7D 7F5F52 B27D49 6B9F25 B26B02",
    ),
    (
        "Violet",
        "373545 DCD8DC AD84C6 8784C7 5D739A 6997AF 84ACB6 6F8183 69A020 8C8C8C",
    ),
    (
        "Slate",
        "243B53 F0F4F8 334E68 627D98 829AB1 BCCCDC 486581 9FB3C8 2680C2 65589C",
    ),
];

/// Name, headings and body text.
pub(crate) const FONT_SCHEMES: [(&str, &str, &str); 12] = [
    ("Office", "Aptos Display", "Aptos"),
    ("Office 2013 - 2022", "Calibri Light", "Calibri"),
    ("Office 2007 - 2010", "Cambria", "Calibri"),
    ("Office Classic", "Arial", "Times New Roman"),
    ("Liberation", "Liberation Sans", "Liberation Sans"),
    ("Arial", "Arial", "Arial"),
    ("Times New Roman - Arial", "Times New Roman", "Arial"),
    ("Times New Roman", "Times New Roman", "Times New Roman"),
    ("Cambria", "Cambria", "Cambria"),
    ("Georgia", "Georgia", "Georgia"),
    ("Garamond", "Garamond", "Garamond"),
    ("Verdana", "Verdana", "Verdana"),
];

/// Name, space before and after in points, and line spacing in 240ths.
pub(crate) const SPACINGS: [(&str, i32, i32, i32); 6] = [
    ("No Paragraph Space", 0, 0, 240),
    ("Compact", 0, 4, 240),
    ("Tight", 0, 6, 276),
    ("Open", 0, 10, 276),
    ("Relaxed", 0, 6, 360),
    ("Double", 0, 8, 480),
];

pub(crate) const HEADINGS: [&str; 4] = ["Heading1", "Heading2", "Heading3", "Heading4"];

/// What sets of styles differ in.
#[derive(Copy, Clone, Debug)]
pub(crate) struct StyleSet {
    pub name: &'static str,
    /// Sizes of the title, the three upper headings and the text in half points.
    pub sizes: [u16; 5],
    pub bold: bool,
    pub caps: bool,
    pub centered: bool,
    /// Whether headings have the main colour of the theme.
    pub colored: bool,
    /// A line below (1) or a band of colour behind (2) the upper headings.
    pub mark: u8,
    /// Space after the text in points.
    pub after: i32,
    pub line: i32,
}

const fn set(
    name: &'static str,
    sizes: [u16; 5],
    [bold, caps, centered, colored]: [bool; 4],
    mark: u8,
    (after, line): (i32, i32),
) -> StyleSet {
    StyleSet {
        name,
        sizes,
        bold,
        caps,
        centered,
        colored,
        mark,
        after,
        line,
    }
}

pub(crate) const STYLE_SETS: [StyleSet; 10] = [
    set(
        "Default",
        [56, 40, 32, 28, 22],
        [false, false, false, true],
        0,
        (8, 278),
    ),
    set(
        "Word 2010",
        [52, 28, 26, 22, 22],
        [true, false, false, true],
        0,
        (10, 276),
    ),
    set(
        "Word 2003",
        [32, 32, 28, 26, 24],
        [true, false, false, false],
        0,
        (0, 240),
    ),
    set(
        "Basic",
        [44, 32, 28, 24, 22],
        [true, false, false, false],
        0,
        (6, 259),
    ),
    set(
        "Black & White",
        [48, 32, 26, 22, 21],
        [true, true, false, false],
        0,
        (8, 264),
    ),
    set(
        "Centered",
        [50, 32, 26, 24, 22],
        [false, true, true, false],
        1,
        (8, 276),
    ),
    set(
        "Lines",
        [56, 32, 28, 24, 22],
        [false, false, false, true],
        1,
        (8, 264),
    ),
    set(
        "Minimalist",
        [40, 26, 22, 20, 20],
        [false, true, false, true],
        0,
        (6, 259),
    ),
    set(
        "Shaded",
        [44, 28, 24, 22, 20],
        [true, true, false, true],
        2,
        (8, 264),
    ),
    set(
        "Casual",
        [64, 36, 30, 26, 24],
        [false, false, false, true],
        0,
        (10, 288),
    ),
];

pub(crate) const COVER_PAGES: [&str; 6] = [
    "Simple",
    "Lines",
    "Banded",
    "Sideline",
    "Date First",
    "Framed",
];
/// The bookmark at the end of a cover page.
const COVER_MARK: &str = "_KataCoverPage";

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TextEffect {
    Outline,
    Shadow,
    Emboss,
    Engrave,
    Shading,
    Border,
    Emphasis,
}

pub(crate) fn scheme_colors(scheme: usize) -> [Color; 10] {
    colors_in(COLOR_SCHEMES[scheme].1)
}

/// Reads a row of colours as the lists of schemes and themes have them.
pub(crate) fn colors_in(row: &str) -> [Color; 10] {
    let mut names = row.split(' ');
    std::array::from_fn(|_| {
        names
            .next()
            .and_then(Color::from_hex)
            .unwrap_or(Color::BLACK)
    })
}

pub(crate) fn colors_of(scheme: usize) -> ThemeColorScheme {
    colors_from(COLOR_SCHEMES[scheme].1)
}

pub(crate) fn colors_from(row: &str) -> ThemeColorScheme {
    let [dark2, light2, a1, a2, a3, a4, a5, a6, link, visited] = colors_in(row);
    ThemeColorScheme {
        dark1: Color::BLACK,
        light1: Color::WHITE,
        dark2,
        light2,
        accent1: a1,
        accent2: a2,
        accent3: a3,
        accent4: a4,
        accent5: a5,
        accent6: a6,
        hyperlink: link,
        followed_hyperlink: visited,
    }
}

fn theme_color(slot: ThemeColorSlot) -> ColorValue {
    ColorValue::Theme {
        slot,
        tint: None,
        shade: None,
    }
}

fn line(slot: ThemeColorSlot, eighths: u8, space_pt: u16) -> BorderSpec {
    BorderSpec {
        style: BorderStyle::Single,
        width: EighthPt(eighths.into()),
        color: theme_color(slot),
        space_pt,
    }
}

const fn toggle(on: bool) -> ToggleProp {
    if on {
        ToggleProp::ToggleOn
    } else {
        ToggleProp::Inherit
    }
}

impl StyleSet {
    /// The styles of a document as this set wants them.
    fn restyled(&self, doc: &Document) -> Vec<StyleDef> {
        let ink = if self.colored {
            theme_color(ThemeColorSlot::Accent1)
        } else {
            ColorValue::Auto
        };
        let mut out = Vec::new();
        let mut change = |id: &str, edit: &mut dyn FnMut(&mut StyleDef)| {
            if let Some(mut style) = doc.styles.styles.get(id).cloned() {
                edit(&mut style);
                out.push(style);
            }
        };
        change("Normal", &mut |s| {
            s.rpr.size = Some(HalfPt(self.sizes[4]));
            s.ppr.space_after = Some(Twip(self.after * 20));
            s.ppr.line_spacing = Some(LineSpacing::Auto(Line240(self.line)));
        });
        let align = self.centered.then_some(Alignment::Center);
        for (n, id) in std::iter::once("Title").chain(HEADINGS).enumerate() {
            change(id, &mut |s| {
                let title = n == 0;
                s.rpr.size = Some(HalfPt(self.sizes[n.min(3)]));
                s.rpr.font = Some(FontRef::Theme(ThemeFontSlot::MajorAscii));
                s.rpr.bold = toggle(self.bold && n < 4);
                s.rpr.italic = toggle(n == 4);
                s.rpr.all_caps = toggle(self.caps && n < 3);
                let band = self.mark == 2 && n == 1;
                s.rpr.color = Some(match n {
                    _ if band => theme_color(ThemeColorSlot::Light1),
                    0 => theme_color(ThemeColorSlot::Dark1),
                    _ => ink.clone(),
                });
                s.ppr.alignment = align;
                s.ppr.shading = band.then(|| theme_color(ThemeColorSlot::Accent1));
                let marked = self.mark == 1 && n < 3;
                s.ppr.borders = marked.then(|| CellBorders {
                    bottom: Some(line(ThemeColorSlot::Accent1, if title { 12 } else { 6 }, 2)),
                    ..CellBorders::default()
                });
                let before = [0, 18, 12, 8, 8][n];
                s.ppr.space_before = Some(Twip(before * 20));
                s.ppr.space_after = Some(Twip(if title { 160 } else { 80 }));
                s.ppr.line_spacing = Some(LineSpacing::Auto(Line240(259)));
                s.ppr.contextual_spacing = None;
            });
        }
        out
    }
}

impl AppController {
    pub(crate) fn toggle_effect(&mut self, effect: TextEffect) {
        let on = |on: bool| {
            if on {
                ToggleProp::ForceOff
            } else {
                ToggleProp::ToggleOn
            }
        };
        self.toggle_run_format(|cur, d| match effect {
            TextEffect::Outline => d.outline = on(cur.outline),
            TextEffect::Shadow => d.shadow = on(cur.shadow),
            // Letters are either raised or pressed in.
            TextEffect::Emboss => {
                d.emboss = on(cur.emboss);
                d.engrave = ToggleProp::ForceOff;
            }
            TextEffect::Engrave => {
                d.engrave = on(cur.engrave);
                d.emboss = ToggleProp::ForceOff;
            }
            TextEffect::Shading => {
                d.shading = Some(if cur.shading.is_some() {
                    ColorValue::Auto
                } else {
                    ColorValue::Rgb(Color::rgb(0xD8, 0xD8, 0xD8))
                });
            }
            TextEffect::Border => {
                d.border = Some(BorderSpec {
                    style: if cur.border.is_some() {
                        BorderStyle::None
                    } else {
                        BorderStyle::Single
                    },
                    width: EighthPt(4),
                    color: ColorValue::Auto,
                    space_pt: 0,
                });
            }
            TextEffect::Emphasis => {
                d.emphasis = Some(if cur.emphasis == EmphasisMark::None {
                    EmphasisMark::Dot
                } else {
                    EmphasisMark::None
                });
            }
        });
    }

    // ------------------------------------------------------------------------------- the document

    fn upsert_styles(&mut self, label: &str, styles: Vec<StyleDef>) {
        let ops: Vec<DocOp> = styles
            .into_iter()
            .filter(|s| self.doc.styles.styles.get(&s.id) != Some(s))
            .map(|style| DocOp::UpsertStyle {
                style: Box::new(style),
            })
            .collect();
        if !ops.is_empty() {
            self.commit_tx(Transaction::new(label, ops));
        }
    }

    pub(crate) fn use_style_set(&mut self, n: usize) {
        let set = STYLE_SETS[n];
        self.upsert_styles("Style Set", set.restyled(&self.doc));
        self.say(format!("Style set: {}", set.name));
    }

    pub(crate) fn use_paragraph_spacing(&mut self, n: usize) {
        let (name, before, after, line) = SPACINGS[n];
        if let Some(mut normal) = self.doc.styles.styles.get("Normal").cloned() {
            normal.ppr.space_before = Some(Twip(before * 20));
            normal.ppr.space_after = Some(Twip(after * 20));
            normal.ppr.line_spacing = Some(LineSpacing::Auto(Line240(line)));
            self.upsert_styles("Paragraph Spacing", vec![normal]);
        }
        self.say(format!("Paragraph spacing: {name}"));
    }

    fn change_theme(&mut self, label: &str, edit: impl FnOnce(&mut Theme)) {
        let mut theme = self.doc.theme.clone();
        edit(&mut theme);
        if theme != self.doc.theme {
            self.commit_tx(Transaction::new(label, vec![DocOp::SetTheme { theme }]));
        }
    }

    pub(crate) fn use_theme_colors(&mut self, n: usize) {
        self.change_theme("Theme Colors", |t| t.colors = colors_of(n));
    }

    pub(crate) fn use_theme_fonts(&mut self, n: usize) {
        let (_, major, minor) = FONT_SCHEMES[n];
        self.change_theme("Theme Fonts", |t| {
            t.fonts.major_latin = major.into();
            t.fonts.minor_latin = minor.into();
        });
        // Text that has no font of its own follows the theme only if the styles say so.
        let mut styles = Vec::new();
        for id in ["Normal", "Title"].into_iter().chain(HEADINGS) {
            if let Some(mut style) = self.doc.styles.styles.get(id).cloned() {
                let slot = if id == "Normal" {
                    ThemeFontSlot::MinorAscii
                } else {
                    ThemeFontSlot::MajorAscii
                };
                style.rpr.font = Some(FontRef::Theme(slot));
                styles.push(style);
            }
        }
        self.upsert_styles("Theme Fonts", styles);
    }

    /// New documents start with the styles and the theme of this one.
    pub(crate) fn keep_design(&mut self) {
        for style in self.doc.styles.styles.values() {
            self.settings.keep_style(style.clone());
        }
        self.settings.theme = Some(self.doc.theme.clone());
        self.save_settings();
        self.say("New documents will look like this one");
    }

    pub(crate) fn set_hyphenation(&mut self, automatic: bool) {
        let mut settings = self.doc.settings.clone();
        settings.hyphenation.automatic = automatic;
        if settings != self.doc.settings {
            let settings = Box::new(settings);
            let op = DocOp::SetSettings { settings };
            self.commit_tx(Transaction::new("Hyphenation", vec![op]));
        }
    }

    pub(crate) fn turn_page_text(&mut self, direction: PageTextDirection) {
        self.set_page_text_direction(direction);
    }

    /// Makes all text a little smaller until the document needs one page less.
    pub(crate) fn fit_one_page_less(&mut self) {
        let pages = self.layout.pages.len();
        if pages < 2 {
            self.say("The document already fits on one page");
            return;
        }
        for step in 1..=12 {
            let ops = self.shrink_ops(1.0 - 0.03 * f64::from(step));
            let mut trial = self.doc.clone();
            if trial.apply(Transaction::new("", ops.clone())).is_err() {
                break;
            }
            let Ok(layout) = self.layout_engine.layout_full(&trial) else {
                break;
            };
            if layout.pages.len() < pages {
                self.commit_tx(Transaction::new("Fit One Page", ops));
                let left = self.layout.pages.len();
                self.say(format!("The document now has {left} page(s)"));
                return;
            }
        }
        self.say("The text would get too small to fit on one page less");
    }

    fn shrink_ops(&self, by: f64) -> Vec<DocOp> {
        let size = |s: HalfPt| HalfPt((f64::from(s.0) * by).floor().max(8.0) as u16);
        let room = |t: Twip| Twip((f64::from(t.0) * by).round() as i32);
        let ppr = |p: &mut ParagraphProps| {
            p.space_before = p.space_before.map(room);
            p.space_after = p.space_after.map(room);
            p.line_spacing = p.line_spacing.map(|l| match l {
                LineSpacing::Auto(line) => LineSpacing::Auto(line),
                LineSpacing::AtLeast(t) => LineSpacing::AtLeast(room(t)),
                LineSpacing::Exact(t) => LineSpacing::Exact(room(t)),
            });
        };
        let mut ops = Vec::new();
        for style in self.doc.styles.styles.values() {
            let mut new = style.clone();
            // Text without a size of its own takes that of Normal, and spacing likewise.
            if new.id == "Normal" {
                let theme = &self.doc.theme;
                let none = RunProps::default();
                let paragraph = ParagraphProps::default();
                let shown = self
                    .doc
                    .styles
                    .resolve_run_props(&paragraph, &none, None, theme);
                new.rpr.size = new.rpr.size.or(Some(shown.size));
                let own = self
                    .doc
                    .styles
                    .resolve_paragraph_props(&paragraph, None, theme);
                new.ppr.space_before = new.ppr.space_before.or(Some(own.space_before));
                new.ppr.space_after = new.ppr.space_after.or(Some(own.space_after));
            }
            new.rpr.size = new.rpr.size.map(size);
            ppr(&mut new.ppr);
            if new != *style {
                ops.push(DocOp::UpsertStyle {
                    style: Box::new(new),
                });
            }
        }
        for (&para, p) in &self.doc.paragraphs {
            let mut props = p.props.clone();
            ppr(&mut props);
            if props != p.props {
                ops.push(DocOp::SetParagraphProps { para, props });
            }
            let mut start = 0;
            for run in &p.runs {
                let end = start + run.logical_len();
                if let Some(old) = run.props.size.filter(|_| end > start) {
                    ops.push(DocOp::FormatRange {
                        para,
                        start,
                        end,
                        delta: RunProps {
                            size: Some(size(old)),
                            ..RunProps::default()
                        },
                    });
                }
                start = end;
            }
        }
        ops
    }

    // ------------------------------------------------------------------------------- cover pages

    pub(crate) fn insert_cover_design(&mut self, design: usize) {
        let mut doc_id = || self.doc.alloc_node_id();
        let accent = || theme_color(ThemeColorSlot::Accent1);
        let white = || theme_color(ThemeColorSlot::Light1);
        let mut paragraph = |text: &str, size: u16, bold: bool, before: i32, align: Alignment| {
            let props = ParagraphProps {
                alignment: Some(align),
                space_before: Some(Twip(before * 20)),
                space_after: Some(Twip(120)),
                ..ParagraphProps::default()
            };
            let mut p = Paragraph::with_text(doc_id(), text, props);
            for run in &mut p.runs {
                run.props.size = Some(HalfPt(size));
                run.props.bold = toggle(bold);
                run.props.font = Some(FontRef::Theme(ThemeFontSlot::MajorAscii));
            }
            p
        };
        let title = "Document title";
        let subtitle = "Subtitle";
        let author = "Author";
        let date = crate::commands::date_text("MMMM d, yyyy");
        let mut all = match design {
            // Lines
            1 => {
                let mut top = paragraph(title, 72, false, 190, Alignment::Center);
                top.props.borders = Some(CellBorders {
                    top: Some(line(ThemeColorSlot::Accent1, 18, 12)),
                    bottom: Some(line(ThemeColorSlot::Accent1, 18, 12)),
                    ..CellBorders::default()
                });
                let rest = paragraph(subtitle, 32, false, 24, Alignment::Center);
                let by = paragraph(author, 24, false, 220, Alignment::Center);
                vec![
                    top,
                    rest,
                    by,
                    paragraph(&date, 24, false, 0, Alignment::Center),
                ]
            }
            // Banded
            2 => {
                let mut band = |text: &str, size, before| {
                    let mut p = paragraph(text, size, true, before, Alignment::Left);
                    p.props.shading = Some(accent());
                    p.props.space_after = Some(Twip::ZERO);
                    for run in &mut p.runs {
                        run.props.color = Some(white());
                    }
                    p
                };
                let (a, b) = (band(title, 80, 150), band(subtitle, 36, 0));
                let by = paragraph(author, 26, false, 240, Alignment::Left);
                vec![a, b, by, paragraph(&date, 24, false, 0, Alignment::Left)]
            }
            // Sideline
            3 => {
                let mut all = vec![
                    paragraph(author, 26, false, 160, Alignment::Left),
                    paragraph(title, 88, false, 6, Alignment::Left),
                    paragraph(subtitle, 32, false, 6, Alignment::Left),
                    paragraph(&date, 24, false, 6, Alignment::Left),
                ];
                for p in &mut all {
                    p.props.borders = Some(CellBorders {
                        left: Some(line(ThemeColorSlot::Accent1, 48, 14)),
                        ..CellBorders::default()
                    });
                    p.props.indent_left = Some(Twip(360));
                }
                all
            }
            // Date first
            4 => vec![
                paragraph(&date, 60, true, 0, Alignment::Right),
                paragraph(title, 80, false, 260, Alignment::Right),
                paragraph(subtitle, 32, false, 6, Alignment::Right),
                paragraph(author, 26, true, 120, Alignment::Right),
            ],
            // Framed
            5 => {
                let mut all = vec![
                    paragraph(title, 72, true, 170, Alignment::Center),
                    paragraph(subtitle, 32, false, 12, Alignment::Center),
                    paragraph(&date, 24, false, 12, Alignment::Center),
                ];
                let edge = Some(line(ThemeColorSlot::Accent1, 24, 20));
                for p in &mut all {
                    p.props.borders = Some(CellBorders {
                        top: edge.clone(),
                        bottom: edge.clone(),
                        left: edge.clone(),
                        right: edge.clone(),
                    });
                    (p.props.indent_left, p.props.indent_right) =
                        (Some(Twip(720)), Some(Twip(720)));
                }
                all.push(paragraph(author, 26, false, 160, Alignment::Center));
                all
            }
            _ => vec![
                paragraph(title, 72, true, 200, Alignment::Center),
                paragraph(subtitle, 32, false, 12, Alignment::Center),
                paragraph(&date, 24, false, 12, Alignment::Center),
            ],
        };
        for p in &mut all {
            let accented = design != 2 && p.plain_text() == title;
            if accented {
                for run in &mut p.runs {
                    run.props.color = Some(accent());
                }
            }
        }
        let Some(last) = all.last_mut() else {
            return;
        };
        let end = last.logical_len();
        last.runs.push(Run {
            content: InlineKind::PageBreak,
            ..Run::text("", RunProps::default())
        });
        let mark = kata_model::BookmarkSpan {
            editors: None,
            control: None,
            id: self.doc.bookmarks.keys().next_back().map_or(1, |id| id + 1),
            name: COVER_MARK.into(),
            start_para: last.id,
            start_offset: end,
            end_para: last.id,
            end_offset: end,
        };
        let first = all.iter().find(|p| p.plain_text() == title);
        let (first, length) = first.map_or((all[0].id, 0), |p| (p.id, p.logical_len()));
        // A document has one cover page.
        let mut ops = self.remove_cover_ops();
        ops.extend(all.into_iter().enumerate().map(|(block_idx, paragraph)| {
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx,
                paragraph,
            }
        }));
        ops.push(DocOp::UpsertBookmark { bookmark: mark });
        let after = Selection {
            anchor: DocPos::body(first, 0),
            head: DocPos::body(first, length),
        };
        let sel = self.doc.selection;
        self.commit_tx(Transaction::new("Cover Page", ops).with_selections(sel, after));
    }

    fn remove_cover_ops(&self) -> Vec<DocOp> {
        let marks = &self.doc.bookmarks;
        let Some((&id, mark)) = marks.iter().find(|(_, b)| b.name == COVER_MARK) else {
            return Vec::new();
        };
        let blocks = &self.doc.sections[0].blocks;
        let is_end = |b: &kata_model::Block| matches!(b, kata_model::Block::Paragraph(p) if *p == mark.end_para);
        let Some(last) = blocks.iter().position(is_end) else {
            return Vec::new();
        };
        let mut ops = vec![DocOp::RemoveBookmark { id }];
        let remove = |block_idx| DocOp::DeleteParagraph {
            section_idx: 0,
            block_idx,
        };
        ops.extend((0..=last).rev().map(remove));
        ops
    }

    pub(crate) fn remove_cover_page(&mut self) {
        let ops = self.remove_cover_ops();
        if ops.is_empty() {
            self.say("There is no cover page");
            return;
        }
        let blocks = &self.doc.sections[0].blocks;
        let next = blocks.iter().skip(ops.len() - 1).find_map(|b| match b {
            kata_model::Block::Paragraph(id) => Some(*id),
            kata_model::Block::Table(_) => None,
        });
        let sel = self.doc.selection;
        let after = next.map_or(sel, |id| Selection::caret(DocPos::body(id, 0)));
        self.commit_tx(Transaction::new("Remove Cover Page", ops).with_selections(sel, after));
    }

    // ------------------------------------------------------------------------------- the painter

    pub(crate) fn copy_formatting(&mut self) {
        self.copied_format = Some(self.capture_current_run_props());
        self.format_painter = FormatPainterState::Inactive;
        self.say("Formatting copied");
    }

    pub(crate) fn paste_formatting(&mut self) {
        match self.copied_format.clone() {
            Some(props) => self.toggle_run_format(|_, delta| *delta = props),
            None => self.say("Copy some formatting first (Ctrl+Alt+C)"),
        }
    }

    /// Goes back over several steps at once.
    pub(crate) fn undo_steps(&mut self, count: usize) {
        for _ in 0..count {
            if !self.step_in_history(|doc| matches!(doc.undo(), Ok(true))) {
                break;
            }
        }
    }
}
