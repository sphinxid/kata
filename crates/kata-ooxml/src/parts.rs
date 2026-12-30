use std::collections::BTreeMap;
use std::fmt::Write as FmtWrite;

use kata_model::{
    AbstractNum, Comment, Document, NumAlign, NumFmt, NumFollow, NumInstance, NumLevel,
};
use kata_primitives::Twip;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::OoxmlError;
use crate::reader::{SecurityLimits, decode_entity};

fn local_name(s: &str) -> String {
    match s.rsplit_once(':') {
        Some((_, local)) => local.to_string(),
        None => s.to_string(),
    }
}

fn attr_val(e: &BytesStart<'_>, wanted_local: &str) -> Option<String> {
    for attr in e.attributes().flatten() {
        if local_name(attr.key.as_ref()) == wanted_local {
            return Some(attr.value.into_owned());
        }
    }
    None
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Parses `word/comments.xml` and `word/commentsExtended.xml` (`TC-REV-004`).
pub fn parse_comments(
    comments_xml: &[u8],
    comments_ext_xml: Option<&[u8]>,
    doc: &mut Document,
    limits: SecurityLimits,
) -> Result<(), OoxmlError> {
    let mut reader = Reader::from_reader(comments_xml);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut depth = 0_usize;

    let mut cur: Option<(u32, String, String, String)> = None;
    let mut in_t = false;
    // The last paragraph of a comment is how the other file refers to it.
    let mut by_para: BTreeMap<String, u32> = BTreeMap::new();
    let fallback_para = doc.first_paragraph_id();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                depth += 1;
                if depth > limits.max_xml_depth {
                    return Err(OoxmlError::ResourceLimitExceeded("XML depth limit".into()));
                }
                match local_name(e.name().as_ref()).as_str() {
                    "comment" => {
                        let id = attr_val(e, "id")
                            .and_then(|s| s.parse::<u32>().ok())
                            .unwrap_or(0);
                        let author = attr_val(e, "author").unwrap_or_default();
                        let date = attr_val(e, "date").unwrap_or_default();
                        cur = Some((id, author, date, String::new()));
                    }
                    "p" => {
                        if let Some((id, _, _, text)) = &mut cur {
                            if !text.is_empty() {
                                text.push('\n');
                            }
                            if let Some(para) = attr_val(e, "paraId") {
                                by_para.insert(para.to_uppercase(), *id);
                            }
                        }
                    }
                    "t" if cur.is_some() => in_t = true,
                    _ => {}
                }
            }
            Ok(Event::Text(ref e)) if in_t => {
                if let Some((_, _, _, ref mut text)) = cur {
                    text.push_str(e.as_ref());
                }
            }
            Ok(Event::GeneralRef(ref e)) if in_t => {
                if let Some((_, _, _, ref mut text)) = cur {
                    text.push_str(&decode_entity(e.as_ref()));
                }
            }
            Ok(Event::End(ref e)) => {
                depth = depth.saturating_sub(1);
                match local_name(e.name().as_ref()).as_str() {
                    "t" => in_t = false,
                    "comment" => {
                        if let Some((id, author, timestamp, text)) = cur.take() {
                            if let Some(existing) = doc.comments.get_mut(&id) {
                                existing.author = author;
                                existing.timestamp = timestamp;
                                existing.text = text;
                            } else {
                                doc.comments.insert(
                                    id,
                                    Comment {
                                        id,
                                        parent_id: None,
                                        author,
                                        timestamp,
                                        text,
                                        resolved: false,
                                        start_para: fallback_para,
                                        start_offset: 0,
                                        end_para: fallback_para,
                                        end_offset: 0,
                                    },
                                );
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(OoxmlError::Xml(e.to_string())),
            _ => {}
        }
        buf.clear();
    }

    // Which comments answer another one, and which are resolved
    if let Some(ext_bytes) = comments_ext_xml {
        let mut r = Reader::from_reader(ext_bytes);
        let mut b = Vec::new();
        // Older Kata versions wrote the number of the comment itself.
        let comment_of = |para: String| {
            let known = by_para.get(&para.to_uppercase()).copied();
            known.or_else(|| para.parse::<u32>().ok().filter(|_| by_para.is_empty()))
        };
        loop {
            match r.read_event_into(&mut b) {
                Ok(Event::Empty(ref e) | Event::Start(ref e)) => {
                    if local_name(e.name().as_ref()) == "commentEx"
                        && let Some(cid) = attr_val(e, "paraId").and_then(comment_of)
                        && let Some(c) = doc.comments.get_mut(&cid)
                    {
                        c.parent_id = attr_val(e, "paraIdParent").and_then(comment_of);
                        c.resolved = matches!(attr_val(e, "done").as_deref(), Some("1" | "true"));
                    }
                }
                Ok(Event::Eof) => break,
                Err(e) => return Err(OoxmlError::Xml(e.to_string())),
                _ => {}
            }
            b.clear();
        }
    }

    Ok(())
}

/// Word knows a comment by its last paragraph. The value has to be below 0x80000000.
fn comment_para_id(comment: u32) -> String {
    format!("{:08X}", 0x4B00_0000 + (comment & 0x00FF_FFFF))
}

pub fn serialize_comments_xml(doc: &Document) -> String {
    let mut s = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" mc:Ignorable="w14">
"#,
    );
    for c in doc.comments.values() {
        let _ = write!(
            s,
            r#"  <w:comment w:id="{}" w:author="{}""#,
            c.id,
            xml_escape(&c.author)
        );
        if !c.timestamp.is_empty() {
            let _ = write!(s, r#" w:date="{}""#, xml_escape(&c.timestamp));
        }
        s.push('>');
        let lines: Vec<&str> = c.text.split('\n').collect();
        for (i, line) in lines.iter().enumerate() {
            let id = if i + 1 == lines.len() {
                format!(r#" w14:paraId="{}""#, comment_para_id(c.id))
            } else {
                String::new()
            };
            let _ = write!(
                s,
                r#"<w:p{id}><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                xml_escape(line)
            );
        }
        s.push_str("</w:comment>\n");
    }
    s.push_str("</w:comments>\n");
    s
}

pub fn serialize_comments_extended_xml(doc: &Document) -> String {
    let mut s = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w15:commentsEx xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml">
"#,
    );
    for c in doc.comments.values() {
        let id = comment_para_id(c.id);
        let parent = c.parent_id.map_or_else(String::new, |parent| {
            format!(r#" w15:paraIdParent="{}""#, comment_para_id(parent))
        });
        let done = i32::from(c.resolved);
        let _ = writeln!(
            s,
            r#"  <w15:commentEx w15:paraId="{id}"{parent} w15:done="{done}"/>"#
        );
    }
    s.push_str("</w15:commentsEx>\n");
    s
}

/// Parses `word/numbering.xml` abstract & concrete list definitions (`TC-STY-006`).
pub fn parse_numbering(
    bytes: &[u8],
    doc: &mut Document,
    limits: SecurityLimits,
) -> Result<(), OoxmlError> {
    let mut reader = Reader::from_reader(bytes);
    let mut buf = Vec::new();
    let mut depth = 0_usize;

    let mut cur_abs: Option<AbstractNum> = None;
    let mut cur_lvl: Option<NumLevel> = None;
    let mut cur_num: Option<NumInstance> = None;
    let mut cur_override_ilvl: Option<u8> = None;
    let mut in_rpr = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                depth += 1;
                if depth > limits.max_xml_depth {
                    return Err(OoxmlError::ResourceLimitExceeded("XML depth limit".into()));
                }
                match local_name(e.name().as_ref()).as_str() {
                    "abstractNum" => {
                        let id = attr_val(e, "abstractNumId")
                            .and_then(|s| s.parse::<u32>().ok())
                            .unwrap_or(0);
                        cur_abs = Some(AbstractNum {
                            id,
                            levels: BTreeMap::new(),
                        });
                    }
                    "lvl" if cur_abs.is_some() => {
                        let ilvl = attr_val(e, "ilvl")
                            .and_then(|s| s.parse::<u8>().ok())
                            .unwrap_or(0);
                        cur_lvl = Some(NumLevel {
                            ilvl,
                            start: 1,
                            fmt: NumFmt::Decimal,
                            lvl_text: format!("%{}.", ilvl + 1),
                            lvl_restart: None,
                            indent_left: Twip(720 * (i32::from(ilvl) + 1)),
                            hanging: Twip(360),
                            ..NumLevel::default()
                        });
                    }
                    "num" => {
                        let id = attr_val(e, "numId")
                            .and_then(|s| s.parse::<u32>().ok())
                            .unwrap_or(0);
                        cur_num = Some(NumInstance {
                            id,
                            abstract_num_id: 1,
                            start_overrides: BTreeMap::new(),
                        });
                    }
                    "rPr" if cur_lvl.is_some() => in_rpr = true,
                    "lvlOverride" if cur_num.is_some() => {
                        cur_override_ilvl = attr_val(e, "ilvl").and_then(|s| s.parse::<u8>().ok());
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(ref e)) => {
                let name = local_name(e.name().as_ref());
                if let Some(lvl) = cur_lvl.as_mut() {
                    match name.as_str() {
                        "start" => {
                            if let Some(v) = attr_val(e, "val").and_then(|s| s.parse::<u32>().ok())
                            {
                                lvl.start = v;
                            }
                        }
                        "numFmt" => {
                            lvl.fmt = attr_val(e, "val")
                                .and_then(|name| NumFmt::from_word_name(&name))
                                .unwrap_or_default();
                        }
                        "lvlText" => {
                            if let Some(v) = attr_val(e, "val") {
                                lvl.lvl_text = v;
                            }
                        }
                        "ind" => {
                            let number = |name| {
                                let value: Option<String> = attr_val(e, name);
                                value.and_then(|s| s.parse::<i32>().ok()).map(Twip)
                            };
                            if let Some(left) = number("left").or_else(|| number("start")) {
                                lvl.indent_left = left;
                            }
                            lvl.hanging = number("hanging")
                                .or_else(|| number("firstLine").map(|first| -first))
                                .unwrap_or(lvl.hanging);
                        }
                        "suff" => {
                            lvl.follow = match attr_val(e, "val").as_deref() {
                                Some("space") => NumFollow::Space,
                                Some("nothing") => NumFollow::Nothing,
                                _ => NumFollow::Tab,
                            };
                        }
                        "lvlJc" => {
                            lvl.align = match attr_val(e, "val").as_deref() {
                                Some("center") => NumAlign::Center,
                                Some("right" | "end") => NumAlign::Right,
                                _ => NumAlign::Left,
                            };
                        }
                        "pStyle" => lvl.style = attr_val(e, "val"),
                        _ if in_rpr => crate::reader::apply_rpr_element(e, &mut lvl.props),
                        "lvlRestart" => {
                            if let Some(v) = attr_val(e, "val").and_then(|s| s.parse::<u8>().ok()) {
                                // Zero: the level goes on counting through all others.
                                lvl.lvl_restart = Some(v.wrapping_sub(1));
                            }
                        }
                        _ => {}
                    }
                } else if let Some(num) = cur_num.as_mut() {
                    match name.as_str() {
                        "abstractNumId" => {
                            if let Some(v) = attr_val(e, "val").and_then(|s| s.parse::<u32>().ok())
                            {
                                num.abstract_num_id = v;
                            }
                        }
                        "startOverride" => {
                            if let (Some(ilvl), Some(val)) = (
                                cur_override_ilvl,
                                attr_val(e, "val").and_then(|s| s.parse::<u32>().ok()),
                            ) {
                                num.start_overrides.insert(ilvl, val);
                            }
                        }
                        _ => {}
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                depth = depth.saturating_sub(1);
                match local_name(e.name().as_ref()).as_str() {
                    "lvl" => {
                        if let (Some(abs), Some(lvl)) = (cur_abs.as_mut(), cur_lvl.take()) {
                            abs.levels.insert(lvl.ilvl, lvl);
                        }
                    }
                    "abstractNum" => {
                        if let Some(abs) = cur_abs.take() {
                            doc.numbering.abstract_nums.insert(abs.id, abs);
                        }
                    }
                    "rPr" => in_rpr = false,
                    "lvlOverride" => cur_override_ilvl = None,
                    "num" => {
                        if let Some(num) = cur_num.take() {
                            doc.numbering.nums.insert(num.id, num);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(OoxmlError::Xml(e.to_string())),
            _ => {}
        }
        buf.clear();
    }
    Ok(())
}

pub fn serialize_numbering_xml(doc: &Document) -> String {
    let mut s = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
"#,
    );
    for abs in doc.numbering.abstract_nums.values() {
        let _ = writeln!(
            s,
            r#"  <w:abstractNum w:abstractNumId="{}"><w:multiLevelType w:val="multilevel"/>"#,
            abs.id
        );
        for lvl in abs.levels.values() {
            let fmt = lvl.fmt.word_name();
            let _ = write!(
                s,
                r#"    <w:lvl w:ilvl="{}"><w:start w:val="{}"/><w:numFmt w:val="{fmt}"/>"#,
                lvl.ilvl, lvl.start,
            );
            if let Some(r) = lvl.lvl_restart {
                let _ = write!(s, r#"<w:lvlRestart w:val="{}"/>"#, r.wrapping_add(1));
            }
            if let Some(style) = &lvl.style {
                let _ = write!(s, r#"<w:pStyle w:val="{}"/>"#, xml_escape(style));
            }
            match lvl.follow {
                NumFollow::Tab => {}
                NumFollow::Space => s.push_str(r#"<w:suff w:val="space"/>"#),
                NumFollow::Nothing => s.push_str(r#"<w:suff w:val="nothing"/>"#),
            }
            let align = match lvl.align {
                NumAlign::Left => "left",
                NumAlign::Center => "center",
                NumAlign::Right => "right",
            };
            let first = if lvl.hanging.0 < 0 {
                "firstLine"
            } else {
                "hanging"
            };
            let _ = write!(
                s,
                r#"<w:lvlText w:val="{}"/><w:lvlJc w:val="{align}"/><w:pPr><w:ind w:left="{}" w:{first}="{}"/></w:pPr>"#,
                xml_escape(&lvl.lvl_text),
                lvl.indent_left.0,
                lvl.hanging.0.abs()
            );
            if lvl.props != kata_model::RunProps::default() {
                s.push_str("<w:rPr>");
                crate::writer::write_rpr_inner(&lvl.props, &doc.theme, &mut s);
                s.push_str("</w:rPr>");
            }
            s.push_str("</w:lvl>\n");
        }
        s.push_str("  </w:abstractNum>\n");
    }
    for num in doc.numbering.nums.values() {
        let _ = writeln!(s, r#"  <w:num w:numId="{}">"#, num.id);
        let _ = writeln!(
            s,
            r#"    <w:abstractNumId w:val="{}"/>"#,
            num.abstract_num_id
        );
        for (&ilvl, &start) in &num.start_overrides {
            let _ = writeln!(
                s,
                r#"    <w:lvlOverride w:ilvl="{ilvl}"><w:startOverride w:val="{start}"/></w:lvlOverride>"#
            );
        }
        s.push_str("  </w:num>\n");
    }
    s.push_str("</w:numbering>\n");
    s
}
