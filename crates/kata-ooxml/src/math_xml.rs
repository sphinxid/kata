//! Equations in Office Math Markup.

use std::fmt::Write as _;

use kata_model::math::Letters;
use kata_model::{
    FontRef, FracKind, MathAlign, MathExpr, MathLook, MathNode, RunProps, Theme, ToggleProp,
};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::reader::{apply_rpr_element, attr_val, decode_entity};
use crate::writer::write_rpr_inner;

pub const M_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

/// The font Office wants for equations. It is not kept as formatting of the user.
const MATH_FONT: &str = "Cambria Math";

struct Writer<'a> {
    out: &'a mut String,
    /// `w:rPr` of all runs
    run_props: String,
    words_props: String,
    bold: bool,
}

/// Writes an equation as `<m:oMath>`, or in an `<m:oMathPara>` if it has a line of its own.
pub(crate) fn write_omml(
    expr: &MathExpr,
    display: bool,
    align: MathAlign,
    props: &RunProps,
    theme: &Theme,
    out: &mut String,
) {
    let mut words = String::new();
    write_rpr_inner(props, theme, &mut words);
    let with_font = RunProps {
        font: Some(FontRef::Direct(MATH_FONT.into())),
        ..props.clone()
    };
    let mut own = String::new();
    write_rpr_inner(&with_font, theme, &mut own);
    let wrap = |inner: String| {
        if inner.is_empty() {
            inner
        } else {
            format!("<w:rPr>{inner}</w:rPr>")
        }
    };
    if display {
        out.push_str("<m:oMathPara>");
        let jc = match align {
            MathAlign::CenterGroup => None,
            MathAlign::Center => Some("center"),
            MathAlign::Left => Some("left"),
            MathAlign::Right => Some("right"),
        };
        if let Some(jc) = jc {
            let _ = write!(
                out,
                r#"<m:oMathParaPr><m:jc m:val="{jc}"/></m:oMathParaPr>"#
            );
        }
    }
    out.push_str("<m:oMath>");
    let mut w = Writer {
        out,
        run_props: wrap(own),
        words_props: wrap(words),
        bold: props.bold == ToggleProp::ToggleOn,
    };
    w.row(expr);
    out.push_str("</m:oMath>");
    if display {
        out.push_str("</m:oMathPara>");
    }
}

impl Writer<'_> {
    fn row(&mut self, expr: &MathExpr) {
        for node in &expr.nodes {
            self.node(node);
        }
    }

    fn part(&mut self, tag: &str, expr: &MathExpr) {
        let _ = write!(self.out, "<m:{tag}>");
        self.row(expr);
        let _ = write!(self.out, "</m:{tag}>");
    }

    fn run(&mut self, text: &str, look: Option<MathLook>) {
        self.out.push_str("<m:r>");
        let bold = self.bold || look.is_some_and(|l| l.bold);
        let look = look.unwrap_or_default();
        let mut props = String::new();
        if look.normal {
            props.push_str("<m:nor/>");
        } else {
            let script = match look.letters {
                Letters::Roman => None,
                Letters::Script => Some("script"),
                Letters::Fraktur => Some("fraktur"),
                Letters::DoubleStruck => Some("double-struck"),
                Letters::Sans => Some("sans-serif"),
                Letters::Mono => Some("monospace"),
            };
            if let Some(script) = script {
                let _ = write!(props, r#"<m:scr m:val="{script}"/>"#);
            }
            let style = match (bold, look.upright || script.is_some()) {
                (true, true) => Some("b"),
                (true, false) => Some("bi"),
                (false, true) => Some("p"),
                (false, false) => None,
            };
            if let Some(style) = style {
                let _ = write!(props, r#"<m:sty m:val="{style}"/>"#);
            }
        }
        if !props.is_empty() {
            let _ = write!(self.out, "<m:rPr>{props}</m:rPr>");
        }
        let run_props = if look.normal {
            self.words_props.clone()
        } else {
            self.run_props.clone()
        };
        if look.bold && !self.bold {
            // Word shows letters bold only with both.
            let own = if run_props.is_empty() {
                "<w:rPr><w:b/></w:rPr>".to_string()
            } else if let Some(at) = run_props
                .find("/>")
                .filter(|_| run_props.contains("rFonts"))
            {
                format!("{}<w:b/>{}", &run_props[..at + 2], &run_props[at + 2..])
            } else {
                run_props.replacen("<w:rPr>", "<w:rPr><w:b/>", 1)
            };
            self.out.push_str(&own);
        } else {
            self.out.push_str(&run_props);
        }
        let space = if text.starts_with(' ') || text.ends_with(' ') {
            r#" xml:space="preserve""#
        } else {
            ""
        };
        let _ = write!(self.out, "<m:t{space}>{}</m:t></m:r>", escape(text));
    }

    fn sign(&mut self, tag: &str, value: &str) {
        let _ = write!(self.out, r#"<m:{tag} m:val="{}"/>"#, escape(value));
    }

    fn node(&mut self, node: &MathNode) {
        match node {
            MathNode::Run(text) => self.run(text, None),
            MathNode::Styled { text, look } => self.run(text, Some(*look)),
            MathNode::Frac { num, den, kind } => {
                self.out.push_str("<m:f>");
                let kind = match kind {
                    FracKind::Bar => None,
                    FracKind::Skewed => Some("skw"),
                    FracKind::Linear => Some("lin"),
                    FracKind::NoBar => Some("noBar"),
                };
                if let Some(kind) = kind {
                    let _ = write!(self.out, r#"<m:fPr><m:type m:val="{kind}"/></m:fPr>"#);
                }
                self.part("num", num);
                self.part("den", den);
                self.out.push_str("</m:f>");
            }
            MathNode::Radical { degree, body } => {
                self.out.push_str("<m:rad>");
                if let Some(degree) = degree {
                    self.part("deg", degree);
                } else {
                    self.out
                        .push_str(r#"<m:radPr><m:degHide m:val="1"/></m:radPr><m:deg/>"#);
                }
                self.part("e", body);
                self.out.push_str("</m:rad>");
            }
            MathNode::Script { base, sub, sup } => {
                let tag = match (sub, sup) {
                    (Some(_), Some(_)) => "sSubSup",
                    (Some(_), None) => "sSub",
                    (None, Some(_)) => "sSup",
                    (None, None) => return self.row(base),
                };
                let _ = write!(self.out, "<m:{tag}>");
                self.part("e", base);
                for (tag, part) in [("sub", sub), ("sup", sup)] {
                    if let Some(part) = part {
                        self.part(tag, part);
                    }
                }
                let _ = write!(self.out, "</m:{tag}>");
            }
            MathNode::Prescript { sub, sup, body } => {
                self.out.push_str("<m:sPre>");
                self.part("sub", sub);
                self.part("sup", sup);
                self.part("e", body);
                self.out.push_str("</m:sPre>");
            }
            MathNode::Nary {
                op,
                lower,
                upper,
                body,
                around,
            } => {
                self.out.push_str("<m:nary><m:naryPr>");
                self.sign("chr", op);
                self.sign("limLoc", if *around { "undOvr" } else { "subSup" });
                if lower.is_none() {
                    self.sign("subHide", "1");
                }
                if upper.is_none() {
                    self.sign("supHide", "1");
                }
                self.out.push_str("</m:naryPr>");
                let none = MathExpr::default();
                self.part("sub", lower.as_ref().unwrap_or(&none));
                self.part("sup", upper.as_ref().unwrap_or(&none));
                self.part("e", body);
                self.out.push_str("</m:nary>");
            }
            MathNode::Matrix { rows } => {
                let columns = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
                let _ = write!(
                    self.out,
                    concat!(
                        r#"<m:m><m:mPr><m:mcs><m:mc><m:mcPr><m:count m:val="{}"/>"#,
                        r#"<m:mcJc m:val="center"/></m:mcPr></m:mc></m:mcs></m:mPr>"#
                    ),
                    columns
                );
                for row in rows {
                    self.out.push_str("<m:mr>");
                    for cell in row {
                        self.part("e", cell);
                    }
                    self.out.push_str("</m:mr>");
                }
                self.out.push_str("</m:m>");
            }
            MathNode::Lines(lines) => {
                self.out.push_str("<m:eqArr>");
                for line in lines {
                    self.part("e", line);
                }
                self.out.push_str("</m:eqArr>");
            }
            MathNode::Delim {
                open,
                close,
                separator,
                parts,
            } => {
                self.out.push_str("<m:d><m:dPr>");
                self.sign("begChr", open);
                if separator != "|" {
                    self.sign("sepChr", separator);
                }
                self.sign("endChr", close);
                self.out.push_str("</m:dPr>");
                for part in parts {
                    self.part("e", part);
                }
                self.out.push_str("</m:d>");
            }
            MathNode::Func { name, arg } => {
                self.out.push_str("<m:func>");
                self.part("fName", name);
                self.part("e", arg);
                self.out.push_str("</m:func>");
            }
            MathNode::Accent { mark, body } => {
                self.out.push_str("<m:acc><m:accPr>");
                self.sign("chr", mark);
                self.out.push_str("</m:accPr>");
                self.part("e", body);
                self.out.push_str("</m:acc>");
            }
            MathNode::Bar { over, body } => {
                self.out.push_str("<m:bar><m:barPr>");
                self.sign("pos", if *over { "top" } else { "bot" });
                self.out.push_str("</m:barPr>");
                self.part("e", body);
                self.out.push_str("</m:bar>");
            }
            MathNode::Brace { mark, over, body } => {
                self.out.push_str("<m:groupChr><m:groupChrPr>");
                self.sign("chr", mark);
                self.sign("pos", if *over { "top" } else { "bot" });
                // Where the line of text is: at what is in it
                self.sign("vertJc", if *over { "bot" } else { "top" });
                self.out.push_str("</m:groupChrPr>");
                self.part("e", body);
                self.out.push_str("</m:groupChr>");
            }
            MathNode::Limit { base, limit, over } => {
                let tag = if *over { "limUpp" } else { "limLow" };
                let _ = write!(self.out, "<m:{tag}>");
                self.part("e", base);
                self.part("lim", limit);
                let _ = write!(self.out, "</m:{tag}>");
            }
            MathNode::Boxed(body) => {
                self.out.push_str("<m:borderBox>");
                self.part("e", body);
                self.out.push_str("</m:borderBox>");
            }
            MathNode::Numbered { body, number } => {
                // As Word does it: one line, with the number after a `#`
                self.out
                    .push_str(r#"<m:eqArr><m:eqArrPr><m:maxDist m:val="1"/></m:eqArrPr><m:e>"#);
                self.row(body);
                self.run("#", None);
                self.row(number);
                self.out.push_str("</m:e></m:eqArr>");
            }
        }
    }
}

/// An element with what is in it.
#[derive(Default)]
struct Element {
    /// Without the prefix.
    name: String,
    val: Option<String>,
    children: Vec<Element>,
    text: String,
    /// For elements of `w:rPr`
    props: RunProps,
}

impl Element {
    fn child(&self, name: &str) -> Option<&Self> {
        self.children.iter().find(|c| c.name == name)
    }

    /// The value of a property, as in `<m:fPr><m:type m:val="lin"/></m:fPr>`.
    fn setting(&self, props: &str, name: &str) -> Option<&str> {
        let own = self.child(props)?.child(name)?;
        Some(own.val.as_deref().unwrap_or(""))
    }

    fn is_on(&self, props: &str, name: &str) -> bool {
        self.setting(props, name)
            .is_some_and(|v| !matches!(v, "0" | "off" | "false"))
    }

    fn part(&self, name: &str) -> MathExpr {
        self.child(name).map(Self::row).unwrap_or_default()
    }

    fn row(&self) -> MathExpr {
        let mut out = MathExpr::new(self.children.iter().flat_map(Self::nodes).collect());
        out.tidy();
        out
    }

    fn nodes(&self) -> Vec<MathNode> {
        let node = match self.name.as_str() {
            "r" => return self.run(),
            "f" => MathNode::Frac {
                num: self.part("num"),
                den: self.part("den"),
                kind: match self.setting("fPr", "type") {
                    Some("skw") => FracKind::Skewed,
                    Some("lin") => FracKind::Linear,
                    Some("noBar") => FracKind::NoBar,
                    _ => FracKind::Bar,
                },
            },
            "rad" => {
                let degree = self.part("deg");
                let hidden = self.is_on("radPr", "degHide");
                let shown = !hidden && (!degree.is_empty() || self.child("deg").is_some());
                MathNode::Radical {
                    degree: shown.then_some(degree),
                    body: self.part("e"),
                }
            }
            "sSub" | "sSup" | "sSubSup" => MathNode::Script {
                base: self.part("e"),
                sub: (self.name != "sSup").then(|| self.part("sub")),
                sup: (self.name != "sSub").then(|| self.part("sup")),
            },
            "sPre" => MathNode::Prescript {
                sub: self.part("sub"),
                sup: self.part("sup"),
                body: self.part("e"),
            },
            "nary" => {
                let op = self.setting("naryPr", "chr").unwrap_or("∫").to_string();
                let limit = |name, hidden| {
                    let part = self.part(name);
                    (!self.is_on("naryPr", hidden)).then_some(part)
                };
                let around = match self.setting("naryPr", "limLoc") {
                    Some(place) => place == "undOvr",
                    // The usual setting of documents
                    None => {
                        op.chars().next().and_then(kata_model::math::large_operator) == Some(true)
                    }
                };
                MathNode::Nary {
                    lower: limit("sub", "subHide"),
                    upper: limit("sup", "supHide"),
                    body: self.part("e"),
                    op,
                    around,
                }
            }
            "m" => {
                let rows = self.children.iter().filter(|c| c.name == "mr");
                MathNode::Matrix {
                    rows: rows.map(Self::parts).collect(),
                }
            }
            "eqArr" => {
                let mut lines = self.parts();
                if self.is_on("eqArrPr", "maxDist")
                    && lines.len() == 1
                    && let Some((body, number)) = divide_at_number(&lines[0])
                {
                    MathNode::Numbered { body, number }
                } else {
                    if lines.is_empty() {
                        lines.push(MathExpr::default());
                    }
                    MathNode::Lines(lines)
                }
            }
            "d" => {
                let sign = |name, usual: &str| {
                    let own = self.setting("dPr", name);
                    own.unwrap_or(usual).to_string()
                };
                let mut parts = self.parts();
                if parts.is_empty() {
                    parts.push(MathExpr::default());
                }
                MathNode::Delim {
                    open: sign("begChr", "("),
                    close: sign("endChr", ")"),
                    separator: sign("sepChr", "|"),
                    parts,
                }
            }
            "func" => MathNode::Func {
                name: self.part("fName"),
                arg: self.part("e"),
            },
            "acc" => MathNode::Accent {
                mark: self.setting("accPr", "chr").unwrap_or("\u{302}").into(),
                body: self.part("e"),
            },
            "bar" => MathNode::Bar {
                over: self.setting("barPr", "pos") == Some("top"),
                body: self.part("e"),
            },
            "groupChr" => MathNode::Brace {
                mark: self.setting("groupChrPr", "chr").unwrap_or("⏟").into(),
                over: self.setting("groupChrPr", "pos") == Some("top"),
                body: self.part("e"),
            },
            "limLow" | "limUpp" => MathNode::Limit {
                base: self.part("e"),
                limit: self.part("lim"),
                over: self.name == "limUpp",
            },
            "borderBox" => MathNode::Boxed(self.part("e")),
            // Only settings
            name if name.ends_with("Pr") => return Vec::new(),
            // `box`, `phant`, changes and whatever else is around parts of an equation
            _ => return self.children.iter().flat_map(Self::nodes).collect(),
        };
        vec![node]
    }

    fn parts(&self) -> Vec<MathExpr> {
        let parts = self.children.iter().filter(|c| c.name == "e");
        parts.map(Self::row).collect()
    }

    fn run(&self) -> Vec<MathNode> {
        let texts = self.children.iter().filter(|c| c.name == "t");
        let text: String = texts.map(|t| t.text.as_str()).collect();
        // `m:rPr` and `w:rPr` have the same name here; the settings differ.
        let own = |name: &str| {
            let props = self.children.iter().filter(|c| c.name == "rPr");
            props.flat_map(|p| &p.children).find(|c| c.name == name)
        };
        let on = |e: &Self| !matches!(e.val.as_deref(), Some("0" | "off" | "false"));
        let style = own("sty").and_then(|s| s.val.as_deref());
        let look = MathLook {
            normal: own("nor").is_some_and(on),
            bold: matches!(style, Some("b" | "bi"))
                || own("nor").is_some_and(on) && own("b").is_some_and(on),
            upright: matches!(style, Some("p" | "b")) || own("nor").is_some_and(on),
            letters: match own("scr").and_then(|s| s.val.as_deref()) {
                Some("script") => Letters::Script,
                Some("fraktur") => Letters::Fraktur,
                Some("double-struck") => Letters::DoubleStruck,
                Some("sans-serif") => Letters::Sans,
                Some("monospace") => Letters::Mono,
                _ => Letters::Roman,
            },
        };
        let look = MathLook {
            // Letters in other shapes are never italic here.
            upright: look.upright && look.letters == Letters::Roman,
            ..look
        };
        if look == MathLook::default() {
            vec![MathNode::Run(text)]
        } else {
            vec![MathNode::Styled { text, look }]
        }
    }

    /// The formatting of the first run.
    fn run_props(&self) -> Option<&RunProps> {
        if self.name == "r" {
            let props = self.children.iter().filter(|c| c.name == "rPr");
            return props.map(|p| &p.props).find(|p| !p.is_empty());
        }
        self.children.iter().find_map(Self::run_props)
    }
}

/// `E=mc²#(1)`: what is before and after the sign.
fn divide_at_number(line: &MathExpr) -> Option<(MathExpr, MathExpr)> {
    let (at, before, after) = line.nodes.iter().enumerate().find_map(|(n, node)| {
        let MathNode::Run(text) = node else {
            return None;
        };
        let (before, after) = text.split_once('#')?;
        Some((n, before.to_string(), after.to_string()))
    })?;
    let mut body = MathExpr::new(line.nodes[..at].to_vec());
    body.nodes.push(MathNode::Run(before));
    let mut number = MathExpr::new(vec![MathNode::Run(after)]);
    number.nodes.extend_from_slice(&line.nodes[at + 1..]);
    body.tidy();
    number.tidy();
    Some((body, number))
}

/// An equation as it is in a file.
pub(crate) struct ReadMath {
    pub expr: MathExpr,
    pub display: bool,
    pub align: MathAlign,
    pub props: RunProps,
}

/// Reads an `<m:oMath>` or `<m:oMathPara>` element.
pub(crate) fn parse_omml_xml(xml: &str) -> ReadMath {
    let root = parse_element(xml);
    let para = root.child("oMathPara");
    let align = match para.and_then(|p| p.setting("oMathParaPr", "jc")) {
        Some("left") => MathAlign::Left,
        Some("right") => MathAlign::Right,
        Some("center") => MathAlign::Center,
        _ => MathAlign::CenterGroup,
    };
    let formulas: Vec<MathExpr> = match para {
        Some(para) => {
            let all = para.children.iter().filter(|c| c.name == "oMath");
            all.map(Element::row).collect()
        }
        None => vec![root.row()],
    };
    let mut expr = match <[MathExpr; 1]>::try_from(formulas) {
        Ok([one]) => one,
        // Several under each other
        Err(all) if all.is_empty() => MathExpr::default(),
        Err(all) => MathExpr::new(vec![MathNode::Lines(all)]),
    };
    let mut props = root.run_props().cloned().unwrap_or_default();
    if matches!(&props.font, Some(FontRef::Direct(name)) if name.as_str() == MATH_FONT) {
        props.font = None;
    }
    // Being italic is a matter of the letters.
    props.italic = ToggleProp::default();
    if props.bold == ToggleProp::ToggleOn && all_bold(&expr) {
        make_plain(&mut expr);
        expr.tidy();
    } else {
        props.bold = ToggleProp::default();
    }
    ReadMath {
        expr,
        display: para.is_some(),
        align,
        props,
    }
}

fn all_bold(expr: &MathExpr) -> bool {
    expr.nodes.iter().all(|n| match n {
        MathNode::Run(_) => false,
        MathNode::Styled { look, .. } => look.bold,
        other => other.slots().into_iter().all(all_bold),
    })
}

fn make_plain(expr: &mut MathExpr) {
    for node in &mut expr.nodes {
        if let MathNode::Styled { text, look } = node {
            look.bold = false;
            if *look == MathLook::default() {
                *node = MathNode::Run(std::mem::take(text));
            }
        } else {
            node.slots_mut().into_iter().for_each(make_plain);
        }
    }
}

fn parse_element(xml: &str) -> Element {
    let mut reader = Reader::from_str(xml);
    let mut open = vec![Element::default()];
    let mut buf = Vec::new();
    let close = |open: &mut Vec<Element>| {
        if open.len() > 1
            && let Some(done) = open.pop()
            && let Some(parent) = open.last_mut()
        {
            parent.children.push(done);
        }
    };
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => start(e, &mut open),
            Ok(Event::Empty(ref e)) => {
                start(e, &mut open);
                close(&mut open);
            }
            Ok(Event::Text(ref e)) => {
                if let Some(own) = open.last_mut() {
                    own.text.push_str(e.as_ref());
                }
            }
            Ok(Event::GeneralRef(ref e)) => {
                if let Some(own) = open.last_mut() {
                    own.text.push_str(&decode_entity(e.as_ref()));
                }
            }
            Ok(Event::End(_)) => close(&mut open),
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    while open.len() > 1 {
        close(&mut open);
    }
    open.pop().unwrap_or_default()
}

fn start(e: &BytesStart<'_>, open: &mut Vec<Element>) {
    let qualified = e.name();
    let full: &str = qualified.as_ref();
    let name = full.rsplit(':').next().unwrap_or(full).to_string();
    let val = attr_val(e, "val");
    if let Some(parent) = open.last_mut()
        && parent.name == "rPr"
        && !full.starts_with("m:")
    {
        apply_rpr_element(e, &mut parent.props);
    }
    open.push(Element {
        name,
        val,
        ..Element::default()
    });
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}
