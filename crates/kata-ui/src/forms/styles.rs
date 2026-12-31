//! Making, changing, applying and inspecting styles.

use kata_model::{
    Alignment, ColorValue, DocOp, Document, FontRef, Paragraph, ParagraphProps, ResolvedRunProps,
    Run, RunProps, StyleDef, StyleKind, Transaction, UnderlineStyle,
};
use kata_primitives::{HalfPt, Twip};

use super::text::{on_off, size_text};
use super::{FormData, FormKind, Target, plain_color};
use crate::controller::{AppController, RibbonCommand};
use crate::form::{Form, Input, Key, Sample, Unit};

const ALIGNMENTS: [(Alignment, &str); 4] = [
    (Alignment::Left, "Left"),
    (Alignment::Center, "Centered"),
    (Alignment::Right, "Right"),
    (Alignment::Justify, "Justified"),
];
const KINDS: [&str; 3] = ["Paragraph", "Character", "Linked (paragraph and character)"];

/// The name of a style as Word shows it: files write those of its own in small letters.
pub(crate) fn shown_name(name: &str) -> String {
    const OWN: [&str; 14] = [
        "heading ",
        "index ",
        "caption",
        "header",
        "footer",
        "footnote ",
        "endnote ",
        "annotation ",
        "page number",
        "line number",
        "macro",
        "table of ",
        "envelope ",
        "index heading",
    ];
    if let Some((short @ ("toc" | "toa"), rest)) = name.split_once(' ') {
        return format!("{} {rest}", short.to_uppercase());
    }
    if !OWN.iter().any(|own| name.starts_with(own)) {
        return name.to_string();
    }
    let mut letters = name.chars();
    let first = letters.next().map(|c| c.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}

/// Names what a run format sets.
pub(crate) fn describe_run(p: &RunProps) -> String {
    let mut out: Vec<String> = Vec::new();
    match &p.font {
        Some(FontRef::Direct(name)) => out.push(name.clone()),
        Some(FontRef::Theme(kata_model::ThemeFontSlot::MajorAscii)) => {
            out.push("Heading font".into());
        }
        Some(_) => out.push("Body font".into()),
        None => {}
    }
    out.extend(p.size.map(|s| format!("{} pt", size_text(s))));
    for (prop, name) in [
        (p.bold, "Bold"),
        (p.italic, "Italic"),
        (p.strike, "Strikethrough"),
        (p.double_strike, "Double strikethrough"),
        (p.small_caps, "Small caps"),
        (p.all_caps, "All caps"),
        (p.vanish, "Hidden"),
        (p.emboss, "Emboss"),
        (p.engrave, "Engrave"),
        (p.outline, "Outline"),
        (p.shadow, "Shadow"),
    ] {
        match prop {
            kata_model::ToggleProp::ToggleOn => out.push(name.into()),
            kata_model::ToggleProp::ForceOff => out.push(format!("Not {}", name.to_lowercase())),
            kata_model::ToggleProp::Inherit => {}
        }
    }
    if let Some(line) = p.underline {
        let named = UnderlineStyle::ALL.iter().find(|(s, ..)| *s == line);
        let name = named.map_or("None", |(_, _, name)| name);
        out.push(format!("Underline: {name}"));
    }
    match &p.color {
        Some(ColorValue::Rgb(c)) => out.push(format!("Color #{}", c.to_hex_rgb())),
        Some(ColorValue::Theme { .. }) => out.push("Theme color".into()),
        _ => {}
    }
    for (is_set, name) in [
        (p.highlight.is_some(), "Highlight"),
        (p.border.is_some(), "Border"),
        (p.shading.is_some(), "Shading"),
        (p.vertical_align.is_some(), "Raised or lowered"),
        (p.effects.is_some(), "Text effects"),
        (p.emphasis.is_some(), "Emphasis mark"),
    ] {
        if is_set {
            out.push(name.into());
        }
    }
    out.extend(
        p.spacing
            .map(|s| format!("Spacing {} pt", f64::from(s.0) / 20.0)),
    );
    out.extend(p.scale.map(|s| format!("Scale {s}%")));
    out.extend(
        p.raise
            .map(|s| format!("Position {} pt", f64::from(s.0) / 20.0)),
    );
    out.join(", ")
}

/// Names what a paragraph format sets.
pub(crate) fn describe_paragraph(p: &ParagraphProps) -> String {
    let mut out: Vec<String> = Vec::new();
    out.extend(p.alignment.map(|a| format!("{a:?}")));
    let inches = |t: Twip| Unit::Inches.show(f64::from(t.0));
    let points = |t: Twip| Unit::Points.show(f64::from(t.0));
    for (value, name) in [
        (p.indent_left, "Left"),
        (p.indent_right, "Right"),
        (p.first_line_indent, "First line"),
    ] {
        out.extend(value.map(|v| format!("{name}: {}", inches(v))));
    }
    for (value, name) in [(p.space_before, "Before"), (p.space_after, "After")] {
        out.extend(value.map(|v| format!("{name}: {}", points(v))));
    }
    out.extend(p.line_spacing.map(|l| match l {
        kata_model::LineSpacing::Auto(v) => {
            format!("Line spacing: {} lines", f64::from(v.0) / 240.0)
        }
        kata_model::LineSpacing::AtLeast(v) => format!("Line spacing: at least {}", points(v)),
        kata_model::LineSpacing::Exact(v) => format!("Line spacing: exactly {}", points(v)),
    }));
    for (is_set, name) in [
        (p.keep_next == Some(true), "Keep with next"),
        (p.keep_lines == Some(true), "Keep lines together"),
        (p.page_break_before == Some(true), "Page break before"),
        (p.outline_level.is_some_and(|l| l < 9), "Outline level"),
        (p.list_ref.is_some_and(|l| l.num_id != 0), "List"),
        (!p.tabs.is_empty(), "Tab stops"),
        (p.borders.is_some(), "Borders"),
        (p.shading.is_some(), "Shading"),
        (p.bidi == Some(true), "Right to left"),
    ] {
        if is_set {
            out.push(name.into());
        }
    }
    out.join(", ")
}

impl AppController {
    /// Styles for lists, the important ones first: id and name.
    pub(crate) fn style_list(&self, all: bool) -> Vec<(String, String)> {
        let used = |id: &str| {
            let of = |p: &Paragraph| {
                p.props.style_id.as_deref() == Some(id)
                    || p.runs
                        .iter()
                        .any(|r| r.props.char_style.as_deref() == Some(id))
            };
            self.doc.paragraphs.values().any(of)
        };
        let mut styles: Vec<&StyleDef> = self
            .doc
            .styles
            .styles
            .values()
            .filter(|s| matches!(s.kind, StyleKind::Paragraph | StyleKind::Character))
            .filter(|s| all || !s.hidden || (s.show_when_used && used(&s.id)))
            // The other half of a linked style is not offered twice.
            .filter(|s| s.kind != StyleKind::Character || s.linked_style.is_none())
            .collect();
        styles.sort_by_key(|s| (s.priority.unwrap_or(99), s.name.to_lowercase()));
        let entry = |s: &StyleDef| (s.id.clone(), shown_name(&s.name));
        styles.into_iter().map(entry).collect()
    }

    /// Gives the selection a style of either kind.
    pub fn apply_style(&mut self, id: &str) {
        match self.doc.styles.styles.get(id).map(|s| s.kind) {
            Some(StyleKind::Character) => {
                let id = id.to_string();
                self.toggle_run_format(|_, d| d.char_style = Some(id));
            }
            Some(_) => self.handle_ribbon_command(RibbonCommand::ApplyStyle(id.to_string())),
            None => self.say("This style is not in the document"),
        }
    }

    pub(crate) fn style_here(&self) -> String {
        let p = self.doc.paragraph(self.doc.selection.head.paragraph);
        let id = p.and_then(|p| p.props.style_id.clone());
        id.unwrap_or_else(|| "Normal".into())
    }

    fn style_name(&self, id: &str) -> String {
        let style = self.doc.styles.styles.get(id);
        style.map_or_else(|| id.to_string(), |s| shown_name(&s.name))
    }

    pub(crate) fn new_style_form(&mut self) -> Form {
        let here = self.style_here();
        let mut names = self.doc.styles.styles.values().map(|s| s.name.clone());
        let taken: Vec<String> = names.by_ref().collect();
        let name = (1..=taken.len() + 1)
            .map(|n| format!("Style{n}"))
            .find(|n| !taken.contains(n))
            .unwrap_or_default();
        let mut draft = StyleDef {
            name,
            kind: StyleKind::Paragraph,
            based_on: Some(here),
            quick: true,
            ..StyleDef::default()
        };
        // It begins with the look of the text at the cursor, as in Word.
        if let Some((ppr, rpr)) = self.formatting_here() {
            draft.ppr = ParagraphProps {
                style_id: None,
                list_ref: None,
                ..ppr
            };
            draft.rpr = rpr;
        }
        self.style_form(
            FormKind::NewStyle,
            "Create New Style from Formatting",
            draft,
        )
    }

    pub(crate) fn modify_style_form(&mut self) -> Form {
        let id = self
            .style_target
            .take()
            .unwrap_or_else(|| self.style_here());
        let styles = &self.doc.styles.styles;
        let draft = styles.get(&id).or_else(|| styles.get("Normal"));
        let draft = draft.cloned().unwrap_or_default();
        self.style_form(FormKind::ModifyStyle, "Modify Style", draft)
    }

    fn style_form(&mut self, kind: FormKind, title: &'static str, draft: StyleDef) -> Form {
        let mut f = Form::new(kind, title, 520.0);
        f.title("Properties");
        f.text("name", "Name:", 6, shown_name(&draft.name));
        if kind == FormKind::NewStyle {
            f.pick("kind", "Style type:", 6, KINDS, Some(0));
        } else {
            let at = match (draft.kind, &draft.linked_style) {
                (StyleKind::Character, _) => 1,
                (_, Some(_)) => 2,
                _ => 0,
            };
            f.pick("kind", "Style type:", 6, KINDS, Some(at));
            f.enable("kind", false);
        }
        // A style cannot be based on itself or on one that builds on it.
        let builds_on_it = |id: &str| {
            let chain = self.doc.styles.inheritance_chain(id);
            chain.iter().any(|s| s.id == draft.id)
        };
        let bases = std::iter::once((String::new(), "(no style)".to_string()));
        let all = self.style_list(true).into_iter();
        let bases: Vec<(String, String)> = bases
            .chain(all.filter(|(id, _)| !builds_on_it(id)))
            .collect();
        let base = draft.based_on.clone().unwrap_or_default();
        let at = bases.iter().position(|(id, _)| *id == base);
        f.pick(
            "base",
            "Style based on:",
            6,
            bases.iter().map(|b| b.1.clone()),
            at,
        );
        let same = std::iter::once((String::new(), "(the same style)".to_string()));
        let next: Vec<(String, String)> = same.chain(self.style_list(true)).collect();
        let own = draft
            .next
            .clone()
            .filter(|n| *n != draft.id)
            .unwrap_or_default();
        let at = next.iter().position(|(id, _)| *id == own);
        f.pick(
            "next",
            "Style for following paragraph:",
            6,
            next.iter().map(|b| b.1.clone()),
            at,
        );
        f.title("Formatting");
        f.pick("font", "Font:", 6, self.font_menu(), None);
        f.text("size", "Size:", 3, "");
        f.color("color", "Color:", 3, "Automatic", None);
        f.check("bold", "Bold", 3, Some(false));
        f.check("italic", "Italic", 3, Some(false));
        f.check("underline", "Underline", 3, Some(false));
        f.pick("align", "", 3, ALIGNMENTS.map(|(_, n)| n), None);
        f.button("font_more", "Font...", 3);
        f.button("paragraph_more", "Paragraph...", 3);
        f.button("tabs_more", "Tabs...", 3);
        f.button("borders_more", "Borders...", 3);
        f.add("sample", "", 12, Input::Preview(84.0));
        f.check("quick", "Add to the Styles gallery", 6, Some(draft.quick));
        f.check(
            "automatic",
            "Automatically update",
            6,
            Some(draft.automatic),
        );
        f.check("template", "Also in new documents", 12, Some(false));
        f.data = FormData::Style(Box::new(draft));
        self.sync_style_form(&mut f);
        f.focus_on("name");
        f
    }

    /// The look of a style that may not be in the document yet.
    fn look_of(&self, style: &StyleDef) -> (kata_model::ResolvedParagraphProps, ResolvedRunProps) {
        let mut styles = self.doc.styles.clone();
        let mut style = style.clone();
        if style.id.is_empty() {
            style.id = "?".into();
        }
        let id = Some(style.id.clone());
        let character = style.kind == StyleKind::Character;
        styles.styles.insert(style.id.clone(), style);
        let props = ParagraphProps {
            style_id: id.clone().filter(|_| !character),
            ..ParagraphProps::default()
        };
        let run = RunProps {
            char_style: id.filter(|_| character),
            ..RunProps::default()
        };
        let theme = &self.doc.theme;
        (
            styles.resolve_paragraph_props(&props, None, theme),
            styles.resolve_run_props(&props, &run, None, theme),
        )
    }

    /// Shows the format of the draft in the fields, for example after the Font dialog.
    pub(super) fn sync_style_form(&self, f: &mut Form) {
        let FormData::Style(draft) = &f.data else {
            return;
        };
        let character = draft.kind == StyleKind::Character;
        let (ppr, rpr) = self.look_of(draft);
        let fonts = self.font_menu();
        let known = |n: &String| n.eq_ignore_ascii_case(&rpr.font_family);
        if let Some(at) = fonts.iter().position(known) {
            f.set_options("font", fonts, Some(at));
        } else {
            let own = std::iter::once(rpr.font_family.clone());
            f.set_options("font", own.chain(fonts).collect::<Vec<_>>(), Some(0));
        }
        if f.focus != Some("size") {
            f.set_text("size", size_text(rpr.size));
        }
        f.set_color("color", plain_color(rpr.color));
        f.set_check("bold", rpr.bold);
        f.set_check("italic", rpr.italic);
        f.set_check("underline", rpr.underline != UnderlineStyle::None);
        if let Some(at) = ALIGNMENTS.iter().position(|(a, _)| *a == ppr.alignment) {
            f.choose("align", at);
        }
        for key in [
            "next",
            "align",
            "paragraph_more",
            "tabs_more",
            "borders_more",
        ] {
            f.enable(key, !character);
        }
    }

    pub(super) fn style_form_changed(&self, f: &mut Form, key: Key) {
        let font = f.chosen_text("font").map(String::from);
        let size = f.text_of("size").trim().replace(',', ".").parse::<f64>();
        let size = size.ok().filter(|s| (1.0..=1638.0).contains(s));
        let color = f.color_of("color").unwrap_or(ColorValue::Auto);
        let on = f.is_on(key);
        let align = f.chosen("align");
        let base = f.chosen_text("base").map(String::from);
        let kind = f.chosen("kind");
        let all = self.style_list(true);
        let FormData::Style(draft) = &mut f.data else {
            return;
        };
        match key {
            "font" => draft.rpr.font = font.map(FontRef::Direct),
            "size" => {
                if let Some(size) = size {
                    draft.rpr.size = Some(HalfPt((size * 2.0).round() as u16));
                }
            }
            "color" => draft.rpr.color = Some(color),
            "bold" => draft.rpr.bold = on_off(on),
            "italic" => draft.rpr.italic = on_off(on),
            "underline" => {
                let style = if on {
                    UnderlineStyle::Single
                } else {
                    UnderlineStyle::None
                };
                draft.rpr.underline = Some(style);
            }
            "align" => draft.ppr.alignment = align.map(|at| ALIGNMENTS[at].0),
            "base" => {
                let id = base.and_then(|name| all.into_iter().find(|(_, n)| *n == name));
                draft.based_on = id.map(|(id, _)| id);
            }
            "kind" => {
                draft.kind = if kind == Some(1) {
                    StyleKind::Character
                } else {
                    StyleKind::Paragraph
                };
                if kind == Some(1) {
                    (draft.based_on, draft.next) = (None, None);
                    draft.ppr = ParagraphProps::default();
                }
            }
            _ => {}
        }
        self.sync_style_form(f);
        if key == "kind" && kind == Some(1) {
            f.choose("base", 0);
        }
    }

    pub(super) fn apply_style_form(&mut self, f: &Form, is_new: bool) -> Result<(), String> {
        let FormData::Style(draft) = &f.data else {
            return Ok(());
        };
        let mut style = (**draft).clone();
        let mut name = f.text_of("name").trim().to_string();
        if name == shown_name(&style.name) {
            name.clone_from(&style.name);
        }
        if name.is_empty() {
            return Err("Type a name for the style".into());
        }
        let taken = |s: &StyleDef| s.name.eq_ignore_ascii_case(&name) && s.id != style.id;
        if self.doc.styles.styles.values().any(taken) {
            return Err(format!("There already is a style called {name}"));
        }
        if f.was_changed("next") {
            let all = self.style_list(true);
            let chosen = f.chosen_text("next").unwrap_or_default();
            style.next = all.into_iter().find(|(_, n)| n == chosen).map(|(id, _)| id);
        }
        if is_new {
            let id: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
            style.id = self.free_style_id(if id.is_empty() { "Style" } else { &id });
        }
        style.name.clone_from(&name);
        (style.quick, style.automatic) = (f.is_on("quick"), f.is_on("automatic"));
        let mut ops = Vec::new();
        if is_new && f.chosen("kind") == Some(2) {
            let id = self.free_style_id(&format!("{}Char", style.id));
            style.linked_style = Some(id);
        }
        let linked = style
            .linked_style
            .clone()
            .filter(|_| style.kind == StyleKind::Paragraph);
        if let Some(id) = linked {
            let old = self.doc.styles.styles.get(&id).cloned();
            ops.push(DocOp::UpsertStyle {
                style: Box::new(StyleDef {
                    id,
                    name: format!("{name} Char"),
                    kind: StyleKind::Character,
                    linked_style: Some(style.id.clone()),
                    rpr: style.rpr.clone(),
                    ..old.unwrap_or_default()
                }),
            });
        }
        if f.is_on("template") {
            self.settings.keep_style(style.clone());
            self.save_settings();
        }
        let id = style.id.clone();
        ops.push(DocOp::UpsertStyle {
            style: Box::new(style),
        });
        let label = if is_new {
            "Create Style"
        } else {
            "Modify Style"
        };
        self.commit_tx(Transaction::new(label, ops));
        if is_new {
            self.apply_style(&id);
        }
        Ok(())
    }

    fn free_style_id(&self, wanted: &str) -> String {
        let mut id = wanted.to_string();
        while self.doc.styles.styles.contains_key(&id) {
            id.push('1');
        }
        id
    }

    /// Three lines of the draft between grey ones.
    pub(super) fn style_sample(&mut self, f: &Form, room: (f32, f32)) -> Option<Sample> {
        let FormData::Style(draft) = &f.data else {
            return None;
        };
        self.sample_of_style(draft, room)
    }

    pub(crate) fn sample_of_style(&self, style: &StyleDef, room: (f32, f32)) -> Option<Sample> {
        let mut doc: Document = self.sample_document();
        let mut style = style.clone();
        if style.id.is_empty() {
            style.id = "?".into();
        }
        let first = doc.first_paragraph_id();
        let character = style.kind == StyleKind::Character;
        let id = Some(style.id.clone());
        let para = doc.paragraphs.get_mut(&first)?;
        para.props = ParagraphProps {
            style_id: id.clone().filter(|_| !character),
            page_break_before: Some(false),
            ..ParagraphProps::default()
        };
        let props = RunProps {
            char_style: id.filter(|_| character),
            ..RunProps::default()
        };
        para.runs = vec![Run::text("Sample text of this style. ".repeat(6), props)];
        doc.styles.styles.insert(style.id.clone(), style);
        self.sample(doc, room, 0.8, |s| s.margin_top = Twip(60))
    }

    pub(super) fn press_in_style_form(&mut self, key: Key) {
        let kind = match key {
            "font_more" => FormKind::Font(Target::Style),
            "paragraph_more" => FormKind::Paragraph(Target::Style),
            "tabs_more" => FormKind::Tabs(Target::Style),
            "borders_more" => FormKind::Borders(Target::Style),
            _ => return,
        };
        self.open_form(kind);
    }

    // ------------------------------------------------------------------------------ manage styles

    pub(crate) fn manage_styles_form(&self) -> Form {
        let mut f = Form::new(FormKind::ManageStyles, "Manage Styles", 480.0);
        let at = self
            .style_list(true)
            .iter()
            .position(|(id, _)| *id == self.style_here());
        f.list(
            "styles",
            "Styles in this document:",
            8,
            11,
            Vec::<String>::new(),
            at,
        );
        f.button("new", "New Style...", 4);
        f.button("modify", "Modify...", 4);
        f.button("delete", "Delete", 4);
        f.button("apply", "Apply", 4);
        f.check("shown", "Show in lists", 4, Some(true));
        f.check("quick", "In the gallery", 4, Some(false));
        f.number(
            "priority",
            "Place in lists:",
            4,
            Unit::Count,
            None,
            1.0,
            (1.0, 99.0),
        );
        f.button("import", "Import Styles...", 4);
        f.add("sample", "", 12, Input::Preview(64.0));
        f.ok = "Close";
        self.sync_manage_form(&mut f, at);
        f
    }

    fn sync_manage_form(&self, f: &mut Form, at: Option<usize>) {
        let all = self.style_list(true);
        let at = at.map(|at| at.min(all.len().saturating_sub(1)));
        let names: Vec<String> = all.iter().map(|(_, name)| name.clone()).collect();
        f.set_options("styles", names, at);
        let style = at.and_then(|at| self.doc.styles.styles.get(&all.get(at)?.0));
        if let Some(style) = style {
            f.set_check("shown", !style.hidden);
            f.set_check("quick", style.quick);
            f.set_number("priority", f64::from(style.priority.unwrap_or(99)));
        }
    }

    fn style_in_manage(&self, f: &Form) -> Option<StyleDef> {
        let (id, _) = self.style_list(true).into_iter().nth(f.chosen("styles")?)?;
        self.doc.styles.styles.get(&id).cloned()
    }

    pub(super) fn manage_sample(&self, f: &Form, room: (f32, f32)) -> Option<Sample> {
        self.sample_of_style(&self.style_in_manage(f)?, room)
    }

    pub(super) fn manage_form_changed(&mut self, f: &mut Form, key: Key) {
        let Some(mut style) = self.style_in_manage(f) else {
            return;
        };
        match key {
            "shown" => style.hidden = !f.is_on(key),
            "quick" => style.quick = f.is_on(key),
            "priority" => {
                let Some(place) = f.number_of(key) else {
                    return;
                };
                style.priority = Some(place as u16);
            }
            _ => {}
        }
        let id = style.id.clone();
        if self.doc.styles.styles.get(&id) != Some(&style) {
            let op = DocOp::UpsertStyle {
                style: Box::new(style),
            };
            self.commit_tx(Transaction::new("Manage Styles", vec![op]));
        }
        let at = self.style_list(true).iter().position(|(own, _)| *own == id);
        if key != "priority" {
            self.sync_manage_form(f, at);
        }
    }

    pub(super) fn press_in_manage_form(&mut self, key: Key) {
        let Some(style) = self.form.as_ref().and_then(|f| self.style_in_manage(f)) else {
            return;
        };
        match key {
            "new" => self.open_form(FormKind::NewStyle),
            "modify" => {
                self.style_target = Some(style.id);
                self.open_form(FormKind::ModifyStyle);
            }
            "apply" => self.apply_style(&style.id),
            "import" => {
                self.open_builtin_file_browser(crate::file_panel::FilePanelMode::ImportStyles, "");
            }
            _ => {
                let result = self.remove_style(&style.id);
                if let Some(mut form) = self.form.take() {
                    form.error = result.err();
                    let at = form.chosen("styles");
                    self.sync_manage_form(&mut form, at);
                    self.form = Some(form);
                }
            }
        }
    }

    /// Shows changes that a dialog above made.
    pub(crate) fn sync_form_below(&mut self) {
        let Some(mut form) = self.form.take() else {
            return;
        };
        match form.kind {
            FormKind::NewStyle | FormKind::ModifyStyle => self.sync_style_form(&mut form),
            FormKind::ManageStyles => {
                let at = form.chosen("styles");
                self.sync_manage_form(&mut form, at);
            }
            FormKind::Find => Self::show_find_formats(&mut form),
            FormKind::Caption => self.sync_labels(&mut form),
            FormKind::Sign => self.sync_certificates(&mut form),
            FormKind::MergeEmail => self.sync_sender(&mut form),
            FormKind::ManageSources => self.sync_manager(&mut form),
            FormKind::Organizer => self.sync_organizer(&mut form, None),
            _ => {}
        }
        self.form = Some(form);
    }

    /// Takes over the styles of another document; those of the same name change.
    pub(crate) fn import_styles(&mut self, other: &Document) {
        let ops: Vec<DocOp> = other
            .styles
            .styles
            .values()
            .filter(|s| self.doc.styles.styles.get(&s.id) != Some(s))
            .map(|style| {
                let mut style = style.clone();
                // Lists belong to the other document.
                style.ppr.list_ref = None;
                DocOp::UpsertStyle {
                    style: Box::new(style),
                }
            })
            .collect();
        let count = ops.len();
        if count > 0 {
            self.commit_tx(Transaction::new("Import Styles", ops));
        }
        self.sync_form_below();
        self.say(format!("Imported {count} style(s)"));
    }

    // ------------------------------------------------------------------------------- apply styles

    pub(crate) fn apply_styles_form(&self) -> Form {
        let mut f = Form::new(FormKind::ApplyStyles, "Apply Styles", 340.0);
        let here = self.style_here();
        let all = self.style_list(true);
        f.text("name", "Style name:", 12, self.style_name(&here));
        let at = all.iter().position(|(id, _)| *id == here);
        f.list(
            "styles",
            "",
            12,
            8,
            all.into_iter().map(|(_, name)| name),
            at,
        );
        f.button("modify", "Modify...", 4);
        f.ok = "Apply";
        f.focus_on("name");
        f
    }

    pub(super) fn apply_styles_changed(&self, f: &mut Form, key: Key) {
        let names: Vec<String> = self.style_list(true).into_iter().map(|(_, n)| n).collect();
        if key == "styles" {
            if let Some(name) = f.chosen_text(key).map(String::from) {
                f.set_text("name", name);
            }
        } else {
            let typed = f.text_of("name").trim().to_lowercase();
            let at = names
                .iter()
                .position(|n| n.to_lowercase().starts_with(&typed));
            f.set_options("styles", names, at.filter(|_| !typed.is_empty()));
        }
    }

    /// Applies the style, or makes a new one if there is none of this name.
    pub(super) fn apply_styles_ok(&mut self, f: &Form) -> Result<(), String> {
        let name = f.text_of("name").trim();
        if name.is_empty() {
            return Err("Type the name of a style".into());
        }
        let mut all = self.style_list(true).into_iter();
        match all.find(|(_, n)| n.eq_ignore_ascii_case(name)) {
            Some((id, _)) => self.apply_style(&id),
            None => self.create_style(name),
        }
        Ok(())
    }

    // ---------------------------------------------------------------------------------- inspector

    pub(crate) fn inspector_form(&self) -> Form {
        let mut f = Form::new(FormKind::StyleInspector, "Style Inspector", 440.0);
        let head = self.doc.selection.head;
        let para = self.doc.paragraph(head.paragraph);
        let own = para.map(|p| p.props.clone()).unwrap_or_default();
        let run = para
            .map(|p| p.run_props_at(head.byte_offset))
            .unwrap_or_default();
        let or_none = |text: String| {
            if text.is_empty() {
                "(none)".into()
            } else {
                text
            }
        };
        f.title("Paragraph formatting");
        f.note(format!("Style: {}", self.style_name(&self.style_here())));
        f.note(format!("Plus: {}", or_none(describe_paragraph(&own))));
        f.button("normal", "Reset to Normal", 6);
        f.button("clear_paragraph", "Clear Direct Formatting", 6);
        f.title("Text formatting");
        let style = run.char_style.as_deref().map(|id| self.style_name(id));
        let style = style.unwrap_or_else(|| "Default paragraph font".into());
        f.note(format!("Style: {style}"));
        f.note(format!("Plus: {}", or_none(describe_run(&run))));
        f.button("clear_char_style", "Reset Character Style", 6);
        f.button("clear_text", "Clear Direct Formatting", 6);
        f.button("new", "New Style...", 6);
        f.button("clear_all", "Clear All", 6);
        f.ok = "Close";
        f
    }

    pub(super) fn press_in_inspector(&mut self, key: Key) {
        match key {
            "new" => {
                self.open_form(FormKind::NewStyle);
                return;
            }
            "normal" => self.apply_style("Normal"),
            "clear_paragraph" => {
                self.handle_ribbon_command(RibbonCommand::ClearDirectParaFormat);
            }
            "clear_char_style" => self.clear_character_style(),
            "clear_text" => self.handle_ribbon_command(RibbonCommand::ClearDirectCharFormat),
            _ => {
                self.handle_ribbon_command(RibbonCommand::ClearDirectCharFormat);
                self.handle_ribbon_command(RibbonCommand::ClearDirectParaFormat);
                self.apply_style("Normal");
            }
        }
        self.form = Some(self.inspector_form());
    }

    fn clear_character_style(&mut self) {
        let head = self.doc.selection.head;
        let collapsed = self.doc.selection.is_collapsed();
        let ranges = self.selected_ranges();
        let paras: Vec<_> = ranges.iter().map(|r| r.0).collect();
        self.edit_runs("Reset Character Style", &paras, |para, at, run| {
            let end = at + run.logical_len();
            let hit = if collapsed {
                para == head.paragraph && at <= head.byte_offset && head.byte_offset <= end
            } else {
                ranges
                    .iter()
                    .any(|(p, from, to)| *p == para && at < *to && end > *from)
            };
            if hit {
                run.props.char_style = None;
            }
        });
    }
}
