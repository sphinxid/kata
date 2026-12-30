//! Own bullets, number formats and multilevel lists, and the value of a number.

use kata_model::{
    ColorValue, DocOp, FontRef, ListRef, NumAlign, NumFmt, NumFollow, NumLevel, NumberingRegistry,
    Paragraph, ParagraphProps, Run, RunProps, ToggleProp, Transaction, format_number,
};
use kata_primitives::{HalfPt, NodeId, Twip};

use super::text::size_text;
use super::{FormData, FormKind, to_twips, twips};
use crate::controller::AppController;
use crate::form::{Form, Input, Key, Sample, Unit};

pub(crate) const BULLETS: [&str; 16] = [
    "•", "○", "▪", "□", "◆", "◇", "➢", "✓", "✗", "★", "☐", "→", "–", "*", "»", "♦",
];
const FORMATS: [(NumFmt, &str); 12] = [
    (NumFmt::Decimal, "1, 2, 3"),
    (NumFmt::UpperRoman, "I, II, III"),
    (NumFmt::LowerRoman, "i, ii, iii"),
    (NumFmt::UpperLetter, "A, B, C"),
    (NumFmt::LowerLetter, "a, b, c"),
    (NumFmt::DecimalZero, "01, 02, 03"),
    (NumFmt::Ordinal, "1st, 2nd, 3rd"),
    (NumFmt::CardinalText, "One, Two, Three"),
    (NumFmt::OrdinalText, "First, Second, Third"),
    (NumFmt::Bullet, "Bullet"),
    (NumFmt::None, "(none)"),
    (NumFmt::Decimal, "Other (kept)"),
];
const ALIGNS: [(NumAlign, &str); 3] = [
    (NumAlign::Left, "Left"),
    (NumAlign::Center, "Centered"),
    (NumAlign::Right, "Right"),
];
const FOLLOWS: [(NumFollow, &str); 3] = [
    (NumFollow::Tab, "Tab character"),
    (NumFollow::Space, "Space"),
    (NumFollow::Nothing, "Nothing"),
];

/// Ready-made numbering: number format, text before and after, and how it looks.
pub(crate) const NUMBER_FORMATS: [(NumFmt, &str, &str, [&str; 3]); 8] = [
    (NumFmt::Decimal, "", ".", ["1.", "2.", "3."]),
    (NumFmt::Decimal, "", ")", ["1)", "2)", "3)"]),
    (NumFmt::UpperRoman, "", ".", ["I.", "II.", "III."]),
    (NumFmt::UpperLetter, "", ".", ["A.", "B.", "C."]),
    (NumFmt::LowerLetter, "", ")", ["a)", "b)", "c)"]),
    (NumFmt::LowerLetter, "", ".", ["a.", "b.", "c."]),
    (NumFmt::LowerRoman, "", ".", ["i.", "ii.", "iii."]),
    (NumFmt::Decimal, "(", ")", ["(1)", "(2)", "(3)"]),
];

/// Ready-made multilevel lists: name, and number format and text of the levels.
pub(crate) type ListDesign = (&'static str, fn(&mut NumLevel));

fn upto(level: u8) -> String {
    let marks: Vec<String> = (1..=level + 1).map(|n| format!("%{n}.")).collect();
    marks.concat()
}

pub(crate) const LIST_DESIGNS: [ListDesign; 6] = [
    ("1) a) i)", |l| {
        let fmt = [NumFmt::Decimal, NumFmt::LowerLetter, NumFmt::LowerRoman];
        l.fmt = fmt[usize::from(l.ilvl % 3)];
        l.lvl_text = match l.ilvl / 3 {
            0 => format!("%{})", l.ilvl + 1),
            1 => format!("(%{})", l.ilvl + 1),
            _ => format!("%{}.", l.ilvl + 1),
        };
    }),
    ("1. 1.1. 1.1.1.", |l| {
        l.fmt = NumFmt::Decimal;
        l.lvl_text = upto(l.ilvl);
        l.hanging = Twip(360 + 144 * i32::from(l.ilvl));
        l.indent_left = Twip(360 * i32::from(l.ilvl)) + l.hanging;
    }),
    ("❖ ➢ ▪", |l| {
        l.fmt = NumFmt::Bullet;
        l.lvl_text = ["◆", "➢", "▪"][usize::from(l.ilvl % 3)].into();
    }),
    ("Article I. Section 1.01", |l| {
        (l.fmt, l.lvl_text) = match l.ilvl {
            0 => (NumFmt::UpperRoman, "Article %1.".into()),
            1 => (NumFmt::DecimalZero, "Section %1.%2".into()),
            n if n % 2 == 0 => (NumFmt::LowerLetter, format!("(%{})", n + 1)),
            n => (NumFmt::LowerRoman, format!("(%{})", n + 1)),
        };
        if l.ilvl < 2 {
            (l.indent_left, l.hanging, l.follow) = (Twip::ZERO, Twip::ZERO, NumFollow::Space);
        }
        l.style = Some(format!("Heading{}", l.ilvl + 1));
    }),
    ("1 1.1 1.1.1 (headings)", |l| {
        l.fmt = NumFmt::Decimal;
        l.lvl_text = upto(l.ilvl).trim_end_matches('.').to_string();
        l.hanging = Twip(432 + 144 * i32::from(l.ilvl));
        l.indent_left = l.hanging;
        l.style = Some(format!("Heading{}", l.ilvl + 1));
    }),
    ("Chapter 1 (headings)", |l| {
        l.fmt = if l.ilvl == 0 {
            NumFmt::Decimal
        } else {
            NumFmt::None
        };
        l.lvl_text = if l.ilvl == 0 {
            "Chapter %1".into()
        } else {
            String::new()
        };
        (l.indent_left, l.hanging, l.follow) = (Twip::ZERO, Twip::ZERO, NumFollow::Space);
        l.style = Some(format!("Heading{}", l.ilvl + 1));
    }),
];

fn at_of<T: PartialEq>(list: &[(T, &str)], wanted: &T) -> Option<usize> {
    list.iter().position(|(v, _)| v == wanted)
}

impl AppController {
    /// The list at the cursor and its level.
    pub(crate) fn list_here(&self) -> Option<ListRef> {
        let para = *self.selected_paragraphs().first()?;
        let list = self.doc.resolve_paragraph_props(para)?.list_ref;
        list.filter(|l| l.num_id != 0)
    }

    fn level_here(&self) -> Option<NumLevel> {
        self.doc.numbering.get_level(self.list_here()?).cloned()
    }

    /// Puts the selected paragraphs in a list. Their own indents would hide those of the list.
    pub(crate) fn use_list(&mut self, label: &str, numbering: NumberingRegistry, num_id: u32) {
        let level = |id: NodeId| {
            let list = self
                .doc
                .resolve_paragraph_props(id)
                .and_then(|p| p.list_ref);
            list.map_or(0, |l| l.ilvl)
        };
        let mut ops: Vec<DocOp> = Vec::new();
        for para in self.selected_paragraphs() {
            let Some(p) = self.doc.paragraph(para) else {
                continue;
            };
            let props = ParagraphProps {
                list_ref: Some(ListRef {
                    num_id,
                    ilvl: level(para),
                }),
                indent_left: None,
                first_line_indent: None,
                ..p.props.clone()
            };
            ops.push(DocOp::SetParagraphProps { para, props });
        }
        ops.insert(0, DocOp::SetNumberingRegistry { numbering });
        self.commit_tx(Transaction::new(label, ops));
    }

    /// One of the ready-made lists.
    pub(crate) fn use_bullet(&mut self, bullet: &str) {
        let mut numbering = self.doc.numbering.clone();
        let level = self.list_here().map_or(0, |l| l.ilvl);
        let num_id = numbering.add_list(1, |l| {
            if l.ilvl == level {
                l.lvl_text = bullet.to_string();
            }
        });
        self.use_list("Bullets", numbering, num_id);
    }

    pub(crate) fn use_number_format(&mut self, fmt: NumFmt, before: &str, after: &str) {
        let mut numbering = self.doc.numbering.clone();
        let level = self.list_here().map_or(0, |l| l.ilvl);
        let num_id = numbering.add_list(2, |l| {
            if l.ilvl == level {
                l.fmt = fmt;
                l.lvl_text = format!("{before}%{}{after}", l.ilvl + 1);
            }
        });
        self.use_list("Numbering", numbering, num_id);
    }

    pub(crate) fn use_list_design(&mut self, design: usize) {
        let mut numbering = self.doc.numbering.clone();
        let edit = LIST_DESIGNS[design].1;
        let num_id = numbering.add_list(2, edit);
        let ops = self.heading_list_ops(&numbering, num_id);
        if ops.is_empty() {
            self.use_list("Multilevel List", numbering, num_id);
        } else {
            let list = std::iter::once(DocOp::SetNumberingRegistry { numbering });
            let ops = list.chain(ops).collect();
            self.commit_tx(Transaction::new("Multilevel List", ops));
            self.say("The headings of the document are numbered now");
        }
    }

    /// Connects the styles that the levels name with the list.
    fn heading_list_ops(&self, numbering: &NumberingRegistry, num_id: u32) -> Vec<DocOp> {
        let abs = numbering.nums.get(&num_id).map(|n| n.abstract_num_id);
        let Some(list) = abs.and_then(|id| numbering.abstract_nums.get(&id)) else {
            return Vec::new();
        };
        let mut ops = Vec::new();
        for (ilvl, level) in &list.levels {
            let style = level.style.as_ref();
            let Some(mut style) = style.and_then(|id| self.doc.styles.styles.get(id)).cloned()
            else {
                continue;
            };
            let list_ref = Some(ListRef {
                num_id,
                ilvl: *ilvl,
            });
            if style.ppr.list_ref != list_ref {
                style.ppr.list_ref = list_ref;
                ops.push(DocOp::UpsertStyle {
                    style: Box::new(style),
                });
            }
        }
        ops
    }

    // -------------------------------------------------------------------------- bullets, numbers

    pub(crate) fn bullet_form(&self) -> Form {
        let own = self.level_here().filter(|l| l.fmt == NumFmt::Bullet);
        let level = own.unwrap_or_else(|| NumLevel {
            fmt: NumFmt::Bullet,
            lvl_text: "•".into(),
            ..NumLevel::default()
        });
        let mut f = Form::new(FormKind::DefineBullet, "Define New Bullet", 380.0);
        let at = BULLETS.iter().position(|b| *b == level.lvl_text);
        f.pick("ready", "Bullet:", 6, BULLETS, at);
        f.text("char", "Or any character:", 6, level.lvl_text.clone());
        self.add_look_fields(&mut f, &level);
        f.pick(
            "align",
            "Alignment:",
            6,
            ALIGNS.map(|(_, n)| n),
            at_of(&ALIGNS, &level.align),
        );
        f.title("Preview");
        f.add("sample", "", 12, Input::Preview(100.0));
        f.data = FormData::Levels(vec![level], 0);
        f
    }

    /// Font, size and colour of a number.
    fn add_look_fields(&self, f: &mut Form, level: &NumLevel) {
        let fonts = self.font_menu();
        let own = match &level.props.font {
            Some(FontRef::Direct(name)) => Some(name.clone()),
            _ => None,
        };
        let same = std::iter::once("(as the text)".to_string());
        let names: Vec<String> = same.chain(fonts).collect();
        let at = own.and_then(|n| names.iter().position(|f| f.eq_ignore_ascii_case(&n)));
        f.pick("font", "Font:", 6, names, at.or(Some(0)));
        let size = level.props.size.map(size_text).unwrap_or_default();
        f.text("size", "Size (empty: as the text):", 6, size);
        let color = level.props.color.clone().filter(|c| *c != ColorValue::Auto);
        f.color("color", "Color:", 6, "As the text", color);
    }

    fn read_look(f: &Form, level: &mut NumLevel) {
        if f.was_changed("font") {
            let own = f
                .chosen_text("font")
                .filter(|_| f.chosen("font") != Some(0));
            level.props.font = own.map(|n| FontRef::Direct(n.to_string()));
        }
        if f.was_changed("size") {
            let size = f
                .text_of("size")
                .trim()
                .replace(',', ".")
                .parse::<f64>()
                .ok();
            let size = size.filter(|s| (1.0..=1638.0).contains(s));
            level.props.size = size.map(|s| HalfPt((s * 2.0).round() as u16));
        }
        if f.was_changed("color") {
            level.props.color = f.color_of("color");
        }
    }

    pub(crate) fn number_form(&self) -> Form {
        let own = self.level_here().filter(|l| l.fmt != NumFmt::Bullet);
        let level = own.unwrap_or_default();
        let mut f = Form::new(FormKind::DefineNumber, "Define New Number Format", 420.0);
        let styles = FORMATS[..9].iter().map(|(_, n)| *n);
        f.pick(
            "style",
            "Number style:",
            6,
            styles,
            at_of(&FORMATS, &level.fmt),
        );
        let shown = level.lvl_text.replace(&format!("%{}", level.ilvl + 1), "#");
        f.text("format", "Number format (# is the number):", 6, shown);
        self.add_look_fields(&mut f, &level);
        f.pick(
            "align",
            "Alignment:",
            6,
            ALIGNS.map(|(_, n)| n),
            at_of(&ALIGNS, &level.align),
        );
        f.check(
            "bold",
            "Bold",
            6,
            Some(level.props.bold == ToggleProp::ToggleOn),
        );
        f.title("Preview");
        f.add("sample", "", 12, Input::Preview(100.0));
        f.data = FormData::Levels(vec![level], 0);
        f
    }

    fn single_level(f: &Form) -> Option<NumLevel> {
        let FormData::Levels(levels, _) = &f.data else {
            return None;
        };
        let mut level = levels.first()?.clone();
        Self::read_look(f, &mut level);
        if let Some(at) = f.chosen("align") {
            level.align = ALIGNS[at].0;
        }
        if f.kind == FormKind::DefineBullet {
            level.lvl_text = f.text_of("char").trim().to_string();
        } else {
            if let Some(at) = f.chosen("style") {
                level.fmt = FORMATS[at].0;
            }
            let number = format!("%{}", level.ilvl + 1);
            level.lvl_text = f.text_of("format").replacen('#', &number, 1);
            if f.was_changed("bold") {
                let on = f.is_on("bold");
                level.props.bold = if on {
                    ToggleProp::ToggleOn
                } else {
                    ToggleProp::Inherit
                };
            }
        }
        Some(level)
    }

    pub(super) fn bullet_form_changed(f: &mut Form, key: Key) {
        match key {
            "ready" => {
                if let Some(text) = f.chosen_text(key).map(String::from) {
                    f.set_text("char", text);
                }
            }
            "char" => {
                let text = f.text_of(key).trim().to_string();
                let at = BULLETS.iter().position(|b| *b == text);
                f.set_options("ready", BULLETS.map(String::from).into(), at);
            }
            _ => {}
        }
    }

    pub(super) fn apply_single_level(&mut self, f: &Form) -> Result<(), String> {
        let bullet = f.kind == FormKind::DefineBullet;
        let Some(level) = Self::single_level(f) else {
            return Ok(());
        };
        if level.lvl_text.is_empty() {
            return Err("Choose or type a character".into());
        }
        if !bullet && !level.lvl_text.contains('%') {
            return Err("Keep the # in the format: it stands for the number".into());
        }
        let mut numbering = self.doc.numbering.clone();
        let here = self.list_here();
        let ilvl = here.map_or(0, |l| l.ilvl);
        let same_kind = self
            .level_here()
            .is_some_and(|l| (l.fmt == NumFmt::Bullet) == bullet);
        // The other levels stay as they are in the list at the cursor.
        let base = here.filter(|_| same_kind).map(|l| l.num_id);
        let num_id = numbering.add_list(base.unwrap_or(if bullet { 1 } else { 2 }), |l| {
            if l.ilvl == ilvl {
                let place = (l.indent_left, l.hanging);
                *l = NumLevel {
                    ilvl,
                    lvl_text: level.lvl_text.replace("%1", &format!("%{}", ilvl + 1)),
                    ..level.clone()
                };
                (l.indent_left, l.hanging) = place;
            }
        });
        let label = if bullet {
            "Define Bullet"
        } else {
            "Define Number Format"
        };
        self.use_list(label, numbering, num_id);
        Ok(())
    }

    // ------------------------------------------------------------------------------- multilevel

    pub(crate) fn multilevel_form(&self) -> Form {
        let here = self.list_here();
        let numbering = &self.doc.numbering;
        let of = |id: u32| {
            let list = numbering.nums.get(&id)?.abstract_num_id;
            let levels = &numbering.abstract_nums.get(&list)?.levels;
            (levels.len() == 9).then(|| levels.values().cloned().collect::<Vec<_>>())
        };
        let own = here.and_then(|l| of(l.num_id));
        let in_list = own.is_some();
        let levels = own.or_else(|| of(3)).or_else(|| of(2)).unwrap_or_else(|| {
            let level = |ilvl| NumLevel {
                ilvl,
                lvl_text: format!("%{}.", ilvl + 1),
                indent_left: Twip(720 * (i32::from(ilvl) + 1)),
                ..NumLevel::default()
            };
            (0..9).map(level).collect()
        });
        let at = usize::from(here.map_or(0, |l| l.ilvl));
        let title = "Define New Multilevel List";
        let mut f = Form::new(FormKind::DefineList, title, 600.0);
        f.pick(
            "level",
            "Level to change:",
            3,
            (1..=9).map(|n| n.to_string()),
            Some(at),
        );
        let to = ["Whole list", "Selected paragraphs, as a new list"];
        f.pick("to", "Apply to:", 9, to, Some(usize::from(!in_list)));
        f.enable("to", in_list);
        f.add("sample", "", 12, Input::Preview(190.0));
        f.title("Number of this level");
        f.pick(
            "style",
            "Number style:",
            4,
            FORMATS[..11].iter().map(|(_, n)| *n),
            None,
        );
        f.text("format", "Format (%1 is level 1, %2 level 2 ...):", 5, "");
        f.number(
            "start",
            "Start at:",
            3,
            Unit::Count,
            None,
            1.0,
            (0.0, 32_767.0),
        );
        f.pick("restart", "Restart after:", 4, Vec::<String>::new(), None);
        let mut styles = vec!["(no style)".to_string()];
        styles.extend(self.style_list(true).into_iter().map(|(_, name)| name));
        f.pick("link", "Link level to style:", 5, styles, None);
        f.check("bold", "Bold number", 3, Some(false));
        self.add_look_fields(&mut f, &levels[at]);
        f.title("Position");
        f.pick("align", "Alignment:", 4, ALIGNS.map(|(_, n)| n), None);
        let range = (0.0, 31_680.0);
        f.number(
            "number_at",
            "Number at:",
            4,
            Unit::Inches,
            None,
            72.0,
            range,
        );
        f.number("text_at", "Text at:", 4, Unit::Inches, None, 72.0, range);
        f.pick(
            "follow",
            "Follow number with:",
            6,
            FOLLOWS.map(|(_, n)| n),
            None,
        );
        f.button("all", "Set These Positions Step by Step for All Levels", 6);
        f.data = FormData::Levels(levels, at);
        self.show_level(&mut f);
        f
    }

    fn show_level(&self, f: &mut Form) {
        let FormData::Levels(levels, at) = &f.data else {
            return;
        };
        let (level, at) = (levels[*at].clone(), *at);
        f.choose("style", at_of(&FORMATS, &level.fmt).unwrap_or(0));
        f.set_text("format", level.lvl_text.clone());
        f.set_number("start", f64::from(level.start));
        let names = std::iter::once("(never)".to_string());
        let names = names
            .chain((1..=at).map(|n| format!("Level {n}")))
            .collect();
        let restart = level
            .lvl_restart
            .map_or(at, |n| usize::from(n.wrapping_add(1)).min(at));
        f.set_options("restart", names, Some(restart));
        f.enable("restart", at > 0);
        let all = self.style_list(true);
        let style = level.style.as_ref();
        let style = style.and_then(|id| all.iter().position(|(own, _)| own == id));
        f.choose("link", style.map_or(0, |n| n + 1));
        f.set_check("bold", level.props.bold == ToggleProp::ToggleOn);
        let font = match &level.props.font {
            Some(FontRef::Direct(name)) => {
                let mut fonts = self.font_menu().into_iter();
                fonts
                    .position(|n| n.eq_ignore_ascii_case(name))
                    .map(|n| n + 1)
            }
            _ => None,
        };
        f.choose("font", font.unwrap_or(0));
        f.set_text("size", level.props.size.map(size_text).unwrap_or_default());
        f.set_color(
            "color",
            level.props.color.clone().filter(|c| *c != ColorValue::Auto),
        );
        f.choose("align", at_of(&ALIGNS, &level.align).unwrap_or(0));
        f.set_number("number_at", twips(level.indent_left - level.hanging));
        f.set_number("text_at", twips(level.indent_left));
        f.choose("follow", at_of(&FOLLOWS, &level.follow).unwrap_or(0));
        for key in ["style", "font", "size", "color", "restart", "link"] {
            if let Some(part) = f.part_mut(key) {
                part.changed = false;
            }
        }
    }

    pub(super) fn multilevel_changed(&self, f: &mut Form, key: Key) {
        if key == "level" {
            let to = f.chosen(key).unwrap_or(0);
            if let FormData::Levels(_, at) = &mut f.data {
                *at = to;
            }
            self.show_level(f);
            return;
        }
        let FormData::Levels(levels, at) = &f.data else {
            return;
        };
        let (at, mut level) = (*at, levels[*at].clone());
        let number = f.number_of(key);
        match key {
            "style" => {
                level.fmt = FORMATS[f.chosen(key).unwrap_or(0)].0;
                let own = format!("%{}", at + 1);
                if level.fmt == NumFmt::Bullet {
                    level.lvl_text = "•".into();
                } else if level.fmt != NumFmt::None && !level.lvl_text.contains('%') {
                    level.lvl_text = format!("{own}.");
                }
                f.set_text("format", level.lvl_text.clone());
            }
            "format" => level.lvl_text = f.text_of(key).to_string(),
            "start" => level.start = number.map_or(level.start, |n| n as u32),
            "restart" => {
                // The usual rule needs no setting: every higher level restarts this one.
                let after = f.chosen(key).filter(|n| *n < at);
                level.lvl_restart = after.map(|n| (n as u8).wrapping_sub(1));
            }
            "link" => {
                let style = f.chosen(key).and_then(|n| n.checked_sub(1));
                let style = style.and_then(|n| self.style_list(true).into_iter().nth(n));
                level.style = style.map(|(id, _)| id);
            }
            "bold" => {
                let on = f.is_on(key);
                level.props.bold = if on {
                    ToggleProp::ToggleOn
                } else {
                    ToggleProp::Inherit
                };
            }
            "align" => level.align = ALIGNS[f.chosen(key).unwrap_or(0)].0,
            "follow" => level.follow = FOLLOWS[f.chosen(key).unwrap_or(0)].0,
            "number_at" => {
                level.hanging = number.map_or(level.hanging, |n| level.indent_left - to_twips(n));
            }
            "text_at" => {
                if let Some(text) = number.map(to_twips) {
                    let number = level.indent_left - level.hanging;
                    (level.indent_left, level.hanging) = (text, text - number);
                }
            }
            _ => Self::read_look(f, &mut level),
        }
        if let FormData::Levels(levels, _) = &mut f.data {
            // A style belongs to one level only.
            if key == "link" && level.style.is_some() {
                for other in levels.iter_mut().filter(|l| l.style == level.style) {
                    other.style = None;
                }
            }
            levels[at] = level;
        }
    }

    pub(super) fn press_in_multilevel(&self, f: &mut Form) {
        if let FormData::Levels(levels, at) = &mut f.data {
            let own = levels[*at].clone();
            let step = own.indent_left.0 / (*at as i32 + 1);
            for level in levels.iter_mut() {
                level.hanging = own.hanging;
                level.indent_left = Twip(step.max(180) * (i32::from(level.ilvl) + 1));
                level.follow = own.follow;
            }
        }
        self.show_level(f);
    }

    pub(super) fn apply_multilevel(&mut self, f: &Form) -> Result<(), String> {
        let FormData::Levels(levels, _) = &f.data else {
            return Ok(());
        };
        for level in levels {
            let too_deep = (level.ilvl + 2..=9).any(|n| level.lvl_text.contains(&format!("%{n}")));
            if too_deep {
                let n = level.ilvl + 1;
                return Err(format!(
                    "Level {n} can only show numbers of levels 1 to {n}"
                ));
            }
        }
        let mut numbering = self.doc.numbering.clone();
        let whole = f.chosen("to") == Some(0);
        let list = self.list_here().filter(|_| whole).map(|l| l.num_id);
        let own = list.and_then(|id| Some((id, numbering.nums.get(&id)?.abstract_num_id)));
        let num_id = if let Some((id, abs)) = own {
            if let Some(list) = numbering.abstract_nums.get_mut(&abs) {
                list.levels = levels.iter().map(|l| (l.ilvl, l.clone())).collect();
            }
            id
        } else {
            numbering.add_list(2, |l| *l = levels[usize::from(l.ilvl)].clone())
        };
        let mut ops = vec![DocOp::SetNumberingRegistry {
            numbering: numbering.clone(),
        }];
        ops.extend(self.heading_list_ops(&numbering, num_id));
        if own.is_some() || ops.len() > 1 {
            self.commit_tx(Transaction::new("Define Multilevel List", ops));
        } else {
            self.use_list("Define Multilevel List", numbering, num_id);
        }
        Ok(())
    }

    /// The list of the dialog, with grey lines for the text.
    pub(super) fn list_sample(&self, f: &Form, room: (f32, f32)) -> Option<Sample> {
        let mut doc = self.sample_document();
        let (levels, rows): (Vec<NumLevel>, Vec<u8>) = match &f.data {
            FormData::Levels(levels, _) if f.kind == FormKind::DefineList => {
                (levels.clone(), (0..9).collect())
            }
            _ => {
                let level = NumLevel {
                    ilvl: 0,
                    ..Self::single_level(f)?
                };
                let text = (2..=9).fold(level.lvl_text.clone(), |t, n| {
                    t.replace(&format!("%{n}"), "%1")
                });
                let level = NumLevel {
                    lvl_text: text,
                    indent_left: Twip(720),
                    hanging: Twip(360),
                    ..level
                };
                (vec![level], vec![0, 0, 0])
            }
        };
        let zoom = if rows.len() > 3 { 0.68 } else { 1.0 };
        let num_id = doc.numbering.add_list(2, |l| {
            if let Some(own) = levels.get(usize::from(l.ilvl)) {
                *l = NumLevel {
                    style: None,
                    ..own.clone()
                };
            }
        });
        let first = doc.first_paragraph_id();
        let mut blocks = Vec::new();
        for (n, ilvl) in rows.into_iter().enumerate() {
            let id = if n == 0 { first } else { doc.alloc_node_id() };
            let props = ParagraphProps {
                list_ref: Some(ListRef { num_id, ilvl }),
                space_after: Some(Twip::ZERO),
                space_before: Some(Twip(40)),
                ..ParagraphProps::default()
            };
            let mut para = Paragraph::new(id, props);
            let linked = levels.get(usize::from(ilvl)).and_then(|l| l.style.clone());
            let name = linked.and_then(|id| Some(self.doc.styles.styles.get(&id)?.name.clone()));
            let text = name.unwrap_or_else(|| "Text of the list".into());
            let props = RunProps {
                size: Some(HalfPt(22)),
                ..RunProps::default()
            };
            para.runs = vec![Run::text(text, props)];
            doc.paragraphs.insert(id, para);
            blocks.push(kata_model::Block::Paragraph(id));
        }
        doc.sections[0].blocks = blocks;
        self.sample(doc, room, zoom, |s| s.margin_top = Twip(80))
    }

    // --------------------------------------------------------------------------------- the value

    /// The number that the first selected paragraph shows.
    fn number_here(&self) -> Option<u32> {
        let para = *self.selected_paragraphs().first()?;
        let list = self.list_here()?;
        let ids = self.doc.story_paragraph_ids(para);
        let level = self.doc.numbering.get_level(list)?;
        let given = self.doc.numbering.nums.get(&list.num_id)?;
        let start = given
            .start_overrides
            .get(&list.ilvl)
            .copied()
            .unwrap_or(level.start);
        let mut count = start;
        for id in ids.iter().take_while(|id| **id != para) {
            let other = self
                .doc
                .resolve_paragraph_props(*id)
                .and_then(|p| p.list_ref);
            match other {
                Some(l) if l.num_id == list.num_id && l.ilvl == list.ilvl => count += 1,
                Some(l) if l.num_id == list.num_id && l.ilvl < list.ilvl => count = start,
                _ => {}
            }
        }
        Some(count)
    }

    pub(crate) fn number_value_form(&self) -> Form {
        let mut f = Form::new(FormKind::NumberValue, "Set Numbering Value", 380.0);
        let ways = ["Start new list", "Continue from previous list"];
        f.pick("way", "", 12, ways, Some(0));
        let now = f64::from(self.number_here().unwrap_or(1));
        f.number(
            "value",
            "Set value to:",
            6,
            Unit::Count,
            Some(now),
            1.0,
            (0.0, 32_767.0),
        );
        f.note(self.value_note(now));
        if self.level_here().is_none_or(|l| l.fmt == NumFmt::Bullet) {
            f.error = Some("Put the cursor in a numbered list first".into());
            f.enable("value", false);
            f.enable("way", false);
        }
        f
    }

    fn value_note(&self, value: f64) -> String {
        let fmt = self.level_here().map_or(NumFmt::Decimal, |l| l.fmt);
        format!("Preview: {}", format_number(value as u32, fmt))
    }

    pub(super) fn number_value_changed(&self, f: &mut Form) {
        let on = f.chosen("way") == Some(0);
        f.enable("value", on);
        let note = self.value_note(f.number_of("value").unwrap_or(1.0));
        if let Some(part) = f.parts.iter_mut().find(|p| matches!(p.input, Input::Note)) {
            part.label = if on { note } else { String::new() };
        }
    }

    pub(super) fn apply_number_value(&mut self, f: &Form) -> Result<(), String> {
        if self.level_here().is_none_or(|l| l.fmt == NumFmt::Bullet) {
            return Err("Put the cursor in a numbered list first".into());
        }
        if f.chosen("way") == Some(1) {
            self.run_word_command(crate::commands::WordCommand::ContinueNumbering);
        } else {
            let value = f.number_of("value").ok_or("Type a number")?;
            self.restart_numbering_at(value as u32);
        }
        Ok(())
    }
}
