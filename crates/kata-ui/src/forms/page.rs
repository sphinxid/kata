//! Page Setup, columns, page borders, hyphenation and watermarks.

use kata_model::{
    BorderPages, BorderSpec, BorderStyle, CellBorders, ColorValue, DocGrid, DocOp,
    LineNumberRestart, LineNumbers, Orientation, PageTextDirection, PageVerticalAlign,
    SectionBreakType, SectionProps, Transaction, Watermark,
};
use kata_primitives::{Color, HalfPt, Twip};

use super::text::{add_line_fields, draw_line_style, line_of};
use super::{FormData, FormKind, NewPicture, place, to_twips, twips};
use crate::controller::AppController;
use crate::form::{Form, Input, Key, Unit};
use crate::paint::Paint;
use crate::widgets::UiRect;

/// Names of papers with their width and height.
pub const PAPERS: [(&str, i32, i32); 22] = [
    ("Letter 8.5\" x 11\"", 12_240, 15_840),
    ("Legal 8.5\" x 14\"", 12_240, 20_160),
    ("Executive 7.25\" x 10.5\"", 10_440, 15_120),
    ("Statement 5.5\" x 8.5\"", 7_920, 12_240),
    ("Tabloid 11\" x 17\"", 15_840, 24_480),
    ("Folio 8.5\" x 13\"", 12_240, 18_720),
    ("A3 29.7 x 42 cm", 16_838, 23_811),
    ("A4 21 x 29.7 cm", 11_906, 16_838),
    ("A5 14.8 x 21 cm", 8_391, 11_906),
    ("A6 10.5 x 14.8 cm", 5_953, 8_391),
    ("B4 (JIS) 25.7 x 36.4 cm", 14_570, 20_636),
    ("B5 (JIS) 18.2 x 25.7 cm", 10_318, 14_570),
    ("B5 (ISO) 17.6 x 25 cm", 9_979, 14_175),
    ("F4 21.5 x 33 cm", 12_189, 18_709),
    ("16K 18.4 x 26 cm", 10_433, 14_742),
    ("Envelope #10 4.13\" x 9.5\"", 5_940, 13_680),
    ("Envelope DL 11 x 22 cm", 6_237, 12_474),
    ("Envelope C5 16.2 x 22.9 cm", 9_185, 12_984),
    ("Envelope C6 11.4 x 16.2 cm", 6_463, 9_185),
    ("Envelope Monarch 3.88\" x 7.5\"", 5_580, 10_800),
    ("Index Card 4\" x 6\"", 5_760, 8_640),
    ("Postcard 10 x 14.8 cm", 5_670, 8_391),
];
/// 22 inches, as in Word.
const LARGEST: f64 = 31_680.0;
const STARTS: [(SectionBreakType, &str); 4] = [
    (SectionBreakType::Continuous, "Continuous"),
    (SectionBreakType::NextPage, "New page"),
    (SectionBreakType::EvenPage, "Even page"),
    (SectionBreakType::OddPage, "Odd page"),
];
const VERTICAL: [(PageVerticalAlign, &str); 4] = [
    (PageVerticalAlign::Top, "Top"),
    (PageVerticalAlign::Center, "Center"),
    (PageVerticalAlign::Justified, "Justified"),
    (PageVerticalAlign::Bottom, "Bottom"),
];
const NUMBERS: [(Option<LineNumberRestart>, &str); 4] = [
    (None, "None"),
    (Some(LineNumberRestart::Page), "Restart each page"),
    (Some(LineNumberRestart::Section), "Restart each section"),
    (Some(LineNumberRestart::Continuous), "Continuous"),
];
const BORDER_PAGES: [(BorderPages, &str); 3] = [
    (BorderPages::All, "All pages"),
    (BorderPages::First, "First page only"),
    (BorderPages::NotFirst, "All except first page"),
];
const PRESET_MARKS: [&str; 7] = [
    "CONFIDENTIAL",
    "DO NOT COPY",
    "DRAFT",
    "SAMPLE",
    "ASAP",
    "URGENT",
    "ORIGINAL",
];

/// What the last pick of the page dialogs offers.
const APPLY_TO: [&str; 3] = ["This section", "This point forward", "Whole document"];

fn paper_at(width: Twip, height: Twip) -> usize {
    let (short, long) = (width.0.min(height.0), width.0.max(height.0));
    let near = |a: i32, b: i32| (a - b).abs() <= 12;
    let found = PAPERS
        .iter()
        .position(|(_, w, h)| near(*w, short) && near(*h, long));
    found.unwrap_or(PAPERS.len())
}

impl AppController {
    fn section_here(&self) -> SectionProps {
        self.doc.sections[self.current_section()].props.clone()
    }

    pub(crate) fn page_form(&self) -> Form {
        let s = self.section_here();
        let mut f = Form::new(FormKind::PageSetup, "Page Setup", 480.0);
        let inch = |f: &mut Form, key: Key, label: &str, span: u8, v: Twip, low: f64| {
            f.number(
                key,
                label,
                span,
                Unit::Inches,
                Some(twips(v)),
                144.0,
                (low, LARGEST),
            );
        };
        f.tab("Margins");
        f.title("Margins");
        inch(&mut f, "top", "Top:", 6, s.margin_top, 0.0);
        inch(&mut f, "bottom", "Bottom:", 6, s.margin_bottom, 0.0);
        inch(&mut f, "left", "Left:", 6, s.margin_left, 0.0);
        inch(&mut f, "right", "Right:", 6, s.margin_right, 0.0);
        inch(&mut f, "gutter", "Gutter:", 6, s.gutter, 0.0);
        f.title("Orientation");
        let landscape = usize::from(s.orientation == Orientation::Landscape);
        f.pick(
            "turn",
            "Orientation:",
            6,
            ["Portrait", "Landscape"],
            Some(landscape),
        );
        f.title("Preview");
        f.add("sample", "", 12, Input::Preview(116.0));

        f.tab("Paper");
        let names = PAPERS.iter().map(|(name, ..)| *name).chain(["Custom size"]);
        let at = paper_at(s.page_width, s.page_height);
        f.list("paper", "Paper size:", 12, 9, names, Some(at));
        inch(&mut f, "width", "Width:", 6, s.page_width, 720.0);
        inch(&mut f, "height", "Height:", 6, s.page_height, 720.0);

        f.tab("Layout");
        f.title("Section");
        let start = place(STARTS.map(|(t, _)| t), &s.break_type);
        f.pick("start", "Section start:", 6, STARTS.map(|(_, n)| n), start);
        let align = place(VERTICAL.map(|(a, _)| a), &s.vertical_align);
        f.pick(
            "vertical",
            "Vertical alignment:",
            6,
            VERTICAL.map(|(_, n)| n),
            align,
        );
        f.check(
            "rtl",
            "Right-to-left section (columns start on the right)",
            12,
            Some(s.right_to_left),
        );
        f.title("Headers and footers");
        let odd_even = Some(s.different_odd_even);
        f.check("odd_even", "Different odd and even", 6, odd_even);
        f.check(
            "first",
            "Different first page",
            6,
            Some(s.different_first_page),
        );
        inch(
            &mut f,
            "header",
            "Header from top:",
            6,
            s.header_distance,
            0.0,
        );
        inch(
            &mut f,
            "footer",
            "Footer from bottom:",
            6,
            s.footer_distance,
            0.0,
        );
        f.title("Line numbers");
        let numbers = place(NUMBERS.map(|(r, _)| r), &s.line_numbers.map(|l| l.restart));
        f.pick("numbers", "Numbering:", 6, NUMBERS.map(|(_, n)| n), numbers);
        let every = s.line_numbers.map_or(1.0, |l| f64::from(l.every));
        f.number(
            "every",
            "Count by:",
            6,
            Unit::Count,
            Some(every),
            1.0,
            (1.0, 100.0),
        );

        f.tab("Document Grid");
        let grid = usize::from(s.grid.is_some());
        f.pick("grid", "Grid:", 6, ["No grid", "Lines"], Some(grid));
        let room = twips(s.content_height());
        let lines = s
            .grid
            .map_or(44.0, |g| (room / twips(g.line_pitch)).floor());
        f.number(
            "lines",
            "Lines per page:",
            6,
            Unit::Count,
            Some(lines),
            1.0,
            (1.0, 200.0),
        );
        let pitch = s.grid.map_or(room / 44.0, |g| twips(g.line_pitch));
        f.number(
            "pitch",
            "Line pitch:",
            6,
            Unit::Points,
            Some(pitch),
            10.0,
            (20.0, LARGEST),
        );
        f.note("With a grid, every line of text takes a whole number of grid lines, as is usual for Chinese and Japanese.");

        for (tab, key) in APPLY_KEYS.into_iter().enumerate() {
            f.tab = tab;
            f.pick(key, "Apply to:", 6, APPLY_TO, Some(0));
            f.button("default", "Set As Default...", 6);
            for part in f.parts.iter_mut().rev().take(2) {
                part.tab = tab;
            }
        }
        f.tab = 0;
        f
    }

    pub(super) fn page_form_changed(f: &mut Form, key: Key) {
        match key {
            "paper" => {
                let paper = f.chosen(key).and_then(|n| PAPERS.get(n));
                if let Some((_, w, h)) = paper.copied() {
                    let turned = f.chosen("turn") == Some(1);
                    let (w, h) = if turned { (h, w) } else { (w, h) };
                    f.set_number("width", f64::from(w));
                    f.set_number("height", f64::from(h));
                }
            }
            "width" | "height" => {
                let size = f.number_of("width").zip(f.number_of("height"));
                if let Some((w, h)) = size {
                    f.choose("paper", paper_at(to_twips(w), to_twips(h)));
                }
            }
            "turn" => {
                let size = f.number_of("width").zip(f.number_of("height"));
                let landscape = f.chosen(key) == Some(1);
                if let Some((w, h)) = size.filter(|(w, h)| (w > h) != landscape) {
                    f.set_number("width", h);
                    f.set_number("height", w);
                    // The margins turn with the paper.
                    let now = ["top", "bottom", "left", "right"].map(|k| f.number_of(k));
                    let from = if landscape {
                        [2, 3, 1, 0]
                    } else {
                        [3, 2, 0, 1]
                    };
                    for (key, from) in ["top", "bottom", "left", "right"].into_iter().zip(from) {
                        if let Some(value) = now[from] {
                            f.set_number(key, value);
                        }
                    }
                }
            }
            "lines" | "pitch" => {
                let room = Self::grid_room(f);
                let other = f.number_of(key).filter(|v| *v > 0.0).map(|v| room / v);
                if let Some(other) = other {
                    let (to, value) = if key == "lines" {
                        ("pitch", other)
                    } else {
                        ("lines", other.floor())
                    };
                    f.set_number(to, value);
                }
                if f.chosen("grid") == Some(0) {
                    f.choose("grid", 1);
                }
            }
            _ => {}
        }
        if let Some(at) = APPLY_KEYS.contains(&key).then(|| f.chosen(key)).flatten() {
            for other in APPLY_KEYS {
                if f.chosen(other) != Some(at) {
                    f.choose(other, at);
                }
            }
        }
    }

    fn grid_room(f: &Form) -> f64 {
        let of = |key| f.number_of(key).unwrap_or(1_440.0);
        (of("height") - of("top") - of("bottom")).max(240.0)
    }

    fn change_page(f: &Form, s: &mut SectionProps) {
        for (key, slot) in [
            ("top", &mut s.margin_top),
            ("bottom", &mut s.margin_bottom),
            ("left", &mut s.margin_left),
            ("right", &mut s.margin_right),
            ("gutter", &mut s.gutter),
            ("width", &mut s.page_width),
            ("height", &mut s.page_height),
            ("header", &mut s.header_distance),
            ("footer", &mut s.footer_distance),
        ] {
            if let Some(value) = f.number_of(key).filter(|_| f.was_changed(key)) {
                *slot = to_twips(value);
            }
        }
        if f.any_changed(&["turn", "width", "height"]) {
            s.orientation = if s.page_width > s.page_height {
                Orientation::Landscape
            } else {
                Orientation::Portrait
            };
        }
        if let Some(at) = f.chosen("start").filter(|_| f.was_changed("start")) {
            s.break_type = STARTS[at].0;
        }
        if let Some(at) = f.chosen("vertical").filter(|_| f.was_changed("vertical")) {
            s.vertical_align = VERTICAL[at].0;
        }
        for (key, slot) in [
            ("rtl", &mut s.right_to_left),
            ("odd_even", &mut s.different_odd_even),
            ("first", &mut s.different_first_page),
        ] {
            if f.was_changed(key) {
                *slot = f.is_on(key);
            }
        }
        if f.any_changed(&["numbers", "every"]) {
            let restart = NUMBERS[f.chosen("numbers").unwrap_or(0)].0;
            s.line_numbers = restart.map(|restart| LineNumbers {
                every: f.number_of("every").unwrap_or(1.0) as u16,
                restart,
            });
        }
        if f.any_changed(&["grid", "lines", "pitch"]) {
            let pitch = f.number_of("pitch").map(to_twips);
            s.grid = pitch
                .filter(|_| f.chosen("grid") == Some(1))
                .map(|line_pitch| DocGrid {
                    line_pitch,
                    char_space: s.grid.map_or(0, |g| g.char_space),
                    characters: s.grid.is_some_and(|g| g.characters),
                });
        }
    }

    /// Whether text still has room between the margins.
    fn check_page(s: &SectionProps) -> Result<(), String> {
        let least = Twip(720);
        if s.page_width - s.margin_left - s.margin_right - s.gutter < least {
            return Err("The left and right margins leave no room for text".into());
        }
        if s.page_height - s.margin_top - s.margin_bottom < least {
            return Err("The top and bottom margins leave no room for text".into());
        }
        Ok(())
    }

    pub(super) fn page_of_form(&self, f: &Form) -> SectionProps {
        let mut props = self.section_here();
        Self::change_page(f, &mut props);
        props
    }

    pub(super) fn apply_page_form(&mut self, f: &Form) -> Result<(), String> {
        Self::check_page(&self.page_of_form(f))?;
        // The document has one setting for odd and even pages.
        if f.was_changed("odd_even") {
            let on = f.is_on("odd_even");
            self.edit_all_sections("Page Setup", |s| s.different_odd_even = on);
        }
        self.edit_pages("Page Setup", f.chosen(APPLY_KEYS[0]), |s| {
            Self::change_page(f, s);
        });
        Ok(())
    }

    /// Changes the pages chosen under "Apply to".
    fn edit_pages(&mut self, label: &str, to: Option<usize>, edit: impl Fn(&mut SectionProps)) {
        match to {
            Some(2) => self.edit_all_sections(label, edit),
            Some(1) => {
                let sections = self.doc.sections.len();
                self.insert_section_break(SectionBreakType::NextPage);
                if self.doc.sections.len() > sections {
                    self.edit_section(label, edit);
                }
            }
            _ => self.edit_section(label, edit),
        }
    }

    pub(super) fn draw_page_preview(&self, p: &mut Paint<'_>, f: &Form, r: UiRect) {
        let s = self.page_of_form(f);
        let (w, h) = (s.page_width.0 as f32, s.page_height.0 as f32);
        let scale = ((r.h - 16.0) / h).min((r.w - 16.0) / w);
        let (w, h) = (w * scale, h * scale);
        let sheet = UiRect::new(r.x + (r.w - w) * 0.5, r.y + (r.h - h) * 0.5, w, h);
        p.fill(sheet, 0.0, Color::WHITE);
        p.outline(sheet, 0.0, 1.0, Color::rgb(0x60, 0x60, 0x60));
        let px = |v: Twip| v.0 as f32 * scale;
        let left = sheet.x + px(s.margin_left + s.gutter);
        let right = sheet.x + sheet.w - px(s.margin_right);
        let bottom = sheet.y + sheet.h - px(s.margin_bottom);
        let mut y = sheet.y + px(s.margin_top) + 2.0;
        while y < bottom && right > left {
            p.line((left, y), (right, y), 1.5, Color::rgb(0xB8, 0xB8, 0xB8));
            y += 5.0;
        }
        if s.gutter > Twip::ZERO {
            let gutter = UiRect::new(sheet.x, sheet.y, px(s.gutter), sheet.h);
            p.fill(gutter, 0.0, Color::rgb(0xDD, 0xDD, 0xDD));
        }
    }

    // ----------------------------------------------------------------------------------- columns

    pub(crate) fn columns_form(&self) -> Form {
        let s = self.section_here();
        let mut f = Form::new(FormKind::Columns, "Columns", 400.0);
        let count = f64::from(s.columns.max(1));
        f.number(
            "count",
            "Number of columns:",
            6,
            Unit::Count,
            Some(count),
            1.0,
            (1.0, 12.0),
        );
        let space = Some(twips(s.column_spacing));
        f.number(
            "space",
            "Spacing:",
            6,
            Unit::Inches,
            space,
            144.0,
            (0.0, LARGEST),
        );
        f.check("line", "Line between", 6, Some(s.column_separator));
        f.check("rtl", "Right-to-left", 6, Some(s.right_to_left));
        f.pick("to", "Apply to:", 12, APPLY_TO, Some(0));
        f
    }

    pub(super) fn apply_columns_form(&mut self, f: &Form) -> Result<(), String> {
        let count = f
            .number_of("count")
            .ok_or("Type how many columns you want")?;
        let space = to_twips(f.number_of("space").unwrap_or(720.0));
        let count = count.round().max(1.0) as u16;
        let room = self.section_here().content_width();
        if i32::from(count) * 720 + space.0 * i32::from(count - 1) > room.0 {
            return Err("The page is too narrow for these columns".into());
        }
        let to = f.chosen("to");
        self.edit_pages("Columns", to, |s| {
            (s.columns, s.column_spacing) = (count, space);
            (s.column_separator, s.right_to_left) = (f.is_on("line"), f.is_on("rtl"));
        });
        Ok(())
    }

    // ------------------------------------------------------------------------------ page borders

    pub(crate) fn page_borders_form(&self) -> Form {
        let s = self.section_here();
        let b = &s.page_borders;
        let sides = [&b.top, &b.bottom, &b.left, &b.right];
        let own = sides.into_iter().flatten().next();
        let mut f = Form::new(FormKind::PageBorders, "Page Borders", 480.0);
        let setting = match sides.iter().filter(|s| s.is_some()).count() {
            0 => 0,
            4 => 1,
            _ => 2,
        };
        f.pick(
            "setting",
            "Setting:",
            4,
            ["None", "Box", "Custom"],
            Some(setting),
        );
        add_line_fields(&mut f, own, None);
        f.title("Sides");
        for (key, label, side) in [
            ("top", "Top", &b.top),
            ("bottom", "Bottom", &b.bottom),
            ("left", "Left", &b.left),
            ("right", "Right", &b.right),
        ] {
            f.check(key, label, 3, Some(side.is_some()));
        }
        f.title("Position");
        let space = Some(own.map_or(24.0, |b| f64::from(b.space_pt)) * 20.0);
        f.number(
            "space",
            "Distance:",
            4,
            Unit::Points,
            space,
            20.0,
            (0.0, 620.0),
        );
        let from = ["Edge of page", "Text"];
        let at = Some(usize::from(s.border_from_text && own.is_some()));
        f.pick("from", "Measure from:", 4, from, at);
        let pages = place(BORDER_PAGES.map(|(p, _)| p), &s.border_pages);
        f.pick("pages", "Show on:", 4, BORDER_PAGES.map(|(_, n)| n), pages);
        f.add("sample", "", 12, Input::Preview(130.0));
        f.pick(
            "to",
            "Apply to:",
            6,
            ["This section", "Whole document"],
            Some(1),
        );
        f
    }

    pub(super) fn apply_page_borders_form(&mut self, f: &Form) {
        let line = line_of(f, f.number_of("space").unwrap_or(480.0));
        let side = |key| f.is_on(key).then(|| line.clone());
        let borders = CellBorders {
            top: side("top"),
            bottom: side("bottom"),
            left: side("left"),
            right: side("right"),
        };
        let from_text = f.chosen("from") == Some(1);
        let pages = BORDER_PAGES[f.chosen("pages").unwrap_or(0)].0;
        let edit = |s: &mut SectionProps| {
            s.page_borders.clone_from(&borders);
            (s.border_from_text, s.border_pages) = (from_text, pages);
        };
        if f.chosen("to") == Some(0) {
            self.edit_section("Page Borders", edit);
        } else {
            self.edit_all_sections("Page Borders", edit);
        }
    }

    pub(super) fn draw_page_border_preview(&self, p: &mut Paint<'_>, f: &Form, r: UiRect) {
        let s = self.section_here();
        let (w, h) = (s.page_width.0 as f32, s.page_height.0 as f32);
        let scale = (r.h - 16.0) / h;
        let (w, h) = (w * scale, h * scale);
        let sheet = UiRect::new(r.x + (r.w - w) * 0.5, r.y + 8.0, w, h);
        p.fill(sheet, 0.0, Color::WHITE);
        p.outline(sheet, 0.0, 1.0, Color::rgb(0xB0, 0xB0, 0xB0));
        let line: BorderSpec = line_of(f, 0.0);
        let color = line.color.resolve(&self.doc.theme, Color::BLACK);
        let wide = (f32::from(line.width.0) / 8.0).max(1.0);
        let inset = if f.chosen("from") == Some(1) {
            12.0
        } else {
            5.0
        };
        let (x0, y0) = (sheet.x + inset, sheet.y + inset);
        let (x1, y1) = (sheet.x + w - inset, sheet.y + h - inset);
        for (key, from, to) in [
            ("top", (x0, y0), (x1, y0)),
            ("bottom", (x0, y1), (x1, y1)),
            ("left", (x0, y0), (x0, y1)),
            ("right", (x1, y0), (x1, y1)),
        ] {
            if f.is_on(key) && line.style != BorderStyle::None {
                draw_line_style(p, from, to, wide, line.style, color);
            }
        }
    }

    // ------------------------------------------------------------------------------- hyphenation

    pub(crate) fn hyphenation_form(&self) -> Form {
        let h = self.doc.settings.hyphenation;
        let mut f = Form::new(FormKind::Hyphenation, "Hyphenation", 420.0);
        f.check(
            "auto",
            "Automatically hyphenate document",
            12,
            Some(h.automatic),
        );
        f.check("capitals", "Hyphenate words in CAPS", 12, Some(h.capitals));
        let zone = Some(twips(h.zone));
        f.number(
            "zone",
            "Hyphenation zone:",
            6,
            Unit::Inches,
            zone,
            72.0,
            (0.0, 2_880.0),
        );
        let limit = Some(f64::from(h.limit));
        f.number(
            "limit",
            "Consecutive hyphens (0 = any):",
            6,
            Unit::Count,
            limit,
            1.0,
            (0.0, 99.0),
        );
        let lang = self.active_resolved_run_props().lang;
        if !kata_layout::hyphenation::has_language(&lang) {
            f.note(format!(
                "No hyphenation rules for this language ({lang}) are installed. Words in it stay whole."
            ));
        }
        f
    }

    pub(super) fn apply_hyphenation_form(&mut self, f: &Form) {
        let mut settings = self.doc.settings.clone();
        settings.hyphenation = kata_model::Hyphenation {
            automatic: f.is_on("auto"),
            capitals: f.is_on("capitals"),
            zone: to_twips(f.number_of("zone").unwrap_or(360.0)),
            limit: f.number_of("limit").unwrap_or(0.0) as u16,
        };
        if settings != self.doc.settings {
            let settings = Box::new(settings);
            let op = DocOp::SetSettings { settings };
            self.commit_tx(Transaction::new("Hyphenation", vec![op]));
        }
    }

    // --------------------------------------------------------------------------------- watermark

    pub(crate) fn watermark_form(&self) -> Form {
        let own = self.section_here().watermark;
        let mark = own.clone().unwrap_or(Watermark {
            text: PRESET_MARKS[0].into(),
            see_through: true,
            ..Watermark::default()
        });
        let mut f = Form::new(FormKind::Watermark, "Printed Watermark", 460.0);
        let kind = match &own {
            Some(mark) if mark.media_id.is_some() => 1,
            _ => 2,
        };
        let kinds = ["No watermark", "Picture watermark", "Text watermark"];
        f.pick("kind", "Watermark:", 12, kinds, Some(kind));
        f.title("Picture");
        f.button("picture", "Select Picture...", 4);
        let scales = ["Auto", "200%", "150%", "100%", "50%"];
        f.pick("scale", "Scale:", 4, scales, Some(0));
        f.check("washout", "Washout", 4, Some(mark.washout));
        f.title("Text");
        f.text("text", "Text:", 6, mark.text.clone());
        let at = place(PRESET_MARKS.map(String::from), &mark.text);
        f.pick("preset", "Ready-made:", 6, PRESET_MARKS, at);
        let fonts = self.font_menu();
        let at = fonts
            .iter()
            .position(|n| n.eq_ignore_ascii_case(&mark.font_family));
        f.pick("font", "Font:", 6, &fonts, at.or(Some(0)));
        let sizes = [
            "Auto", "36", "40", "44", "48", "54", "60", "66", "72", "80", "90", "96", "144",
        ];
        let size = mark.frame.map(|(_, h)| (h.0 / 20).to_string());
        let size = size.and_then(|s| place(sizes, &s.as_str()));
        let size = size.or(if own.is_some() && mark.frame.is_none() {
            Some(4)
        } else {
            Some(0)
        });
        f.pick("size", "Size:", 6, sizes, size);
        f.color(
            "color",
            "Color:",
            4,
            "Automatic",
            Some(ColorValue::Rgb(mark.color)),
        );
        f.pick(
            "layout",
            "Layout:",
            4,
            ["Diagonal", "Horizontal"],
            Some(usize::from(!mark.diagonal)),
        );
        f.check("see_through", "Semitransparent", 4, Some(mark.see_through));
        f.ok = "OK";
        if let Some(media) = mark.media_id {
            f.data = FormData::Picture(media);
        }
        f
    }

    pub(super) fn watermark_form_changed(f: &mut Form, key: Key) {
        match key {
            "preset" => {
                if let Some(text) = f.chosen_text(key).map(String::from) {
                    f.set_text("text", text);
                    f.choose("kind", 2);
                }
            }
            "text" | "font" | "size" | "color" | "layout" | "see_through" => f.choose("kind", 2),
            "picture" | "scale" | "washout" => f.choose("kind", 1),
            _ => {}
        }
    }

    pub(super) fn apply_watermark_form(&mut self, f: &Form) -> Result<(), String> {
        let s = self.section_here();
        let room = (s.content_width().0, s.content_height().0);
        let mut ops = Vec::new();
        let mark = match f.chosen("kind") {
            Some(1) => {
                let (media_id, size) = match &f.data {
                    FormData::Picture(media_id) => {
                        let bytes = self.doc.media.get(media_id).cloned();
                        let picture =
                            bytes.and_then(|b| kata_render::picture::import_picture(b).ok());
                        let size = picture.map(|p| (p.width, p.height));
                        (media_id.clone(), size.unwrap_or((Twip(6000), Twip(6000))))
                    }
                    FormData::NewPicture(new) => {
                        let media_id = self.unused_media_id(new.extension);
                        ops.push(DocOp::AddMedia {
                            media_id: media_id.clone(),
                            bytes: new.bytes.clone(),
                        });
                        (media_id, new.size)
                    }
                    _ => return Err("Choose a picture first".into()),
                };
                let (w, h) = (twips(size.0).max(1.0), twips(size.1).max(1.0));
                let fit = (f64::from(room.0) / w).min(f64::from(room.1) / h);
                let scale = [fit, 2.0, 1.5, 1.0, 0.5][f.chosen("scale").unwrap_or(0)];
                Some(Watermark {
                    media_id: Some(media_id),
                    frame: Some((to_twips(w * scale), to_twips(h * scale))),
                    washout: f.is_on("washout"),
                    diagonal: false,
                    ..Watermark::default()
                })
            }
            Some(2) => {
                let text = f.text_of("text").trim().to_string();
                if text.is_empty() {
                    return Err("Type the text of the watermark".into());
                }
                let font_family = f.chosen_text("font").unwrap_or("Calibri").to_string();
                let diagonal = f.chosen("layout") != Some(1);
                // Width over height of the text.
                let font = self.fonts().resolve_font(&font_family, true, false);
                let size = HalfPt(96);
                let wide = text
                    .chars()
                    .map(|c| self.fonts().measure_char(font, size, c).1.0)
                    .sum::<i32>();
                let high = self.fonts().line_metrics_twips(font, size).2.0.max(1);
                let shape = f64::from(wide.max(1)) / f64::from(high);
                let chosen = f.chosen_text("size").and_then(|s| s.parse::<f64>().ok());
                let height = match chosen {
                    Some(points) => points * 20.0,
                    None if diagonal => {
                        // The corners of the turned text touch the margins.
                        let side = f64::from(room.0.min(room.1));
                        side * std::f64::consts::SQRT_2 / (shape + 1.0)
                    }
                    None => (f64::from(room.0) / shape).min(f64::from(room.1)),
                };
                let color = f
                    .color_of("color")
                    .map(|c| c.resolve(&self.doc.theme, Color::BLACK));
                Some(Watermark {
                    text,
                    color: color.unwrap_or(Color::rgb(0xC0, 0xC0, 0xC0)),
                    font_family,
                    diagonal,
                    see_through: f.is_on("see_through"),
                    frame: Some((to_twips(height * shape), to_twips(height))),
                    ..Watermark::default()
                })
            }
            _ => None,
        };
        for (section_idx, section) in self.doc.sections.iter().enumerate() {
            let props = SectionProps {
                watermark: mark.clone(),
                ..section.props.clone()
            };
            ops.push(DocOp::SetSectionProps { section_idx, props });
        }
        self.commit_tx(Transaction::new("Watermark", ops));
        Ok(())
    }

    /// Takes the picture that was chosen in the file dialog.
    pub(crate) fn use_watermark_picture(&mut self, bytes: Vec<u8>, name: &str) {
        let picture = kata_render::picture::import_picture(bytes);
        let Some(form) = &mut self.form else {
            return;
        };
        match picture {
            Ok(picture) => {
                form.data = FormData::NewPicture(Box::new(NewPicture {
                    bytes: picture.bytes,
                    extension: picture.extension,
                    size: (picture.width, picture.height),
                }));
                form.choose("kind", 1);
                if let Some(part) = form.part_mut("picture") {
                    part.label = name.to_string();
                }
            }
            Err(err) => form.error = Some(format!("Could not use {name}: {err}")),
        }
    }

    // -------------------------------------------------------------------------- header positions

    pub(crate) fn header_position_form(&self) -> Form {
        let s = self.section_here();
        let mut f = Form::new(
            FormKind::HeaderPosition,
            "Header and Footer Position",
            380.0,
        );
        let range = (0.0, LARGEST);
        let top = Some(twips(s.header_distance));
        f.number(
            "header",
            "Header from top:",
            6,
            Unit::Inches,
            top,
            144.0,
            range,
        );
        let bottom = Some(twips(s.footer_distance));
        f.number(
            "footer",
            "Footer from bottom:",
            6,
            Unit::Inches,
            bottom,
            144.0,
            range,
        );
        f
    }

    pub(super) fn apply_header_position_form(&mut self, f: &Form) {
        self.edit_section("Header and Footer Position", |s| Self::change_page(f, s));
    }

    pub(crate) fn use_paper(&mut self, n: usize) {
        let (_, short, long) = PAPERS[n];
        self.edit_section("Paper Size", |s| {
            let wide = s.orientation == Orientation::Landscape;
            let (w, h) = if wide { (long, short) } else { (short, long) };
            (s.page_width, s.page_height) = (Twip(w), Twip(h));
        });
    }

    pub(crate) fn set_page_text_direction(&mut self, direction: PageTextDirection) {
        self.edit_section("Text Direction", |s| s.text_direction = direction);
    }
}

const APPLY_KEYS: [Key; 4] = ["to", "to2", "to3", "to4"];
