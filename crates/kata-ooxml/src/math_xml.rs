use std::fmt::Write as _;

use kata_model::{MathExpr, MathNode};
use quick_xml::Reader;
use quick_xml::events::Event;

pub const M_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

/// Serializes an OMML `MathExpr` to valid `<m:oMath>` (or `<m:oMathPara>` when `display == true`).
pub fn write_omml(expr: &MathExpr, display: bool, out: &mut String) {
    if display {
        out.push_str("<m:oMathPara><m:oMath>");
    } else {
        out.push_str("<m:oMath>");
    }
    write_expr(expr, out);
    if display {
        out.push_str("</m:oMath></m:oMathPara>");
    } else {
        out.push_str("</m:oMath>");
    }
}

fn write_expr(expr: &MathExpr, out: &mut String) {
    for node in &expr.nodes {
        write_node(node, out);
    }
}

fn write_node(node: &MathNode, out: &mut String) {
    match node {
        MathNode::Run(s) => {
            out.push_str("<m:r><m:t>");
            out.push_str(&escape(s));
            out.push_str("</m:t></m:r>");
        }
        MathNode::Frac { num, den } => {
            out.push_str("<m:f><m:num>");
            write_expr(num, out);
            out.push_str("</m:num><m:den>");
            write_expr(den, out);
            out.push_str("</m:den></m:f>");
        }
        MathNode::Radical { degree, body } => {
            out.push_str("<m:rad><m:deg>");
            if let Some(d) = degree {
                write_expr(d, out);
            }
            out.push_str("</m:deg><m:e>");
            write_expr(body, out);
            out.push_str("</m:e></m:rad>");
        }
        MathNode::Script { base, sub, sup } => match (sub, sup) {
            (Some(sb), Some(sp)) => {
                out.push_str("<m:sSubSup><m:e>");
                write_node(base, out);
                out.push_str("</m:e><m:sub>");
                write_expr(sb, out);
                out.push_str("</m:sub><m:sup>");
                write_expr(sp, out);
                out.push_str("</m:sup></m:sSubSup>");
            }
            (Some(sb), None) => {
                out.push_str("<m:sSub><m:e>");
                write_node(base, out);
                out.push_str("</m:e><m:sub>");
                write_expr(sb, out);
                out.push_str("</m:sub></m:sSub>");
            }
            (None, Some(sp)) => {
                out.push_str("<m:sSup><m:e>");
                write_node(base, out);
                out.push_str("</m:e><m:sup>");
                write_expr(sp, out);
                out.push_str("</m:sup></m:sSup>");
            }
            (None, None) => write_node(base, out),
        },
        MathNode::Nary {
            op,
            lower,
            upper,
            body,
        } => {
            let _ = write!(
                out,
                r#"<m:nary><m:naryPr><m:chr m:val="{}"/></m:naryPr><m:sub>"#,
                escape(op)
            );
            if let Some(l) = lower {
                write_expr(l, out);
            }
            out.push_str("</m:sub><m:sup>");
            if let Some(u) = upper {
                write_expr(u, out);
            }
            out.push_str("</m:sup><m:e>");
            write_expr(body, out);
            out.push_str("</m:e></m:nary>");
        }
        MathNode::Matrix { rows } => {
            out.push_str("<m:m>");
            for row in rows {
                out.push_str("<m:mr>");
                for cell in row {
                    out.push_str("<m:e>");
                    write_expr(cell, out);
                    out.push_str("</m:e>");
                }
                out.push_str("</m:mr>");
            }
            out.push_str("</m:m>");
        }
        MathNode::Delim { open, close, body } => {
            let _ = write!(
                out,
                r#"<m:d><m:dPr><m:begChr m:val="{}"/><m:endChr m:val="{}"/></m:dPr><m:e>"#,
                escape(open),
                escape(close)
            );
            write_expr(body, out);
            out.push_str("</m:e></m:d>");
        }
    }
}

/// Parses an `<m:oMath>` or `<m:oMathPara>` XML fragment into `(MathExpr, is_display)`.
pub fn parse_omml_xml(xml: &str) -> (MathExpr, bool) {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let is_display =
        xml.trim_start().starts_with("<m:oMathPara") || xml.trim_start().starts_with("<oMathPara");

    let nodes = parse_children(&mut reader, &mut buf, None);
    (MathExpr::new(nodes), is_display)
}

fn parse_children(
    reader: &mut Reader<&[u8]>,
    buf: &mut Vec<u8>,
    end_tag: Option<&str>,
) -> Vec<MathNode> {
    let mut out = Vec::new();
    loop {
        buf.clear();
        match reader.read_event_into(buf) {
            Ok(Event::Start(ref e)) => {
                let name = local(e.name().as_ref());
                match name.as_str() {
                    "oMathPara" | "oMath" => {
                        let inner = parse_children(reader, &mut Vec::new(), Some(&name));
                        out.extend(inner);
                    }
                    "r" => {
                        let txt = read_run_text(reader);
                        if !txt.is_empty() {
                            out.push(MathNode::Run(txt));
                        }
                    }
                    "f" => {
                        out.push(parse_frac(reader));
                    }
                    "rad" => {
                        out.push(parse_rad(reader));
                    }
                    "sSub" | "sSup" | "sSubSup" => {
                        out.push(parse_script(reader, &name));
                    }
                    "nary" => {
                        out.push(parse_nary(reader));
                    }
                    "m" => {
                        out.push(parse_matrix(reader));
                    }
                    "d" => {
                        out.push(parse_delim(reader));
                    }
                    _ => {
                        skip_element(reader, &name);
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                let name = local(e.name().as_ref());
                if end_tag.is_some_and(|t| t == name) {
                    break;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

fn read_run_text(reader: &mut Reader<&[u8]>) -> String {
    let mut buf = Vec::new();
    let mut in_t = false;
    let mut acc = String::new();
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                if local(e.name().as_ref()) == "t" {
                    in_t = true;
                }
            }
            Ok(Event::Text(ref e)) if in_t => {
                acc.push_str(e.as_ref());
            }
            Ok(Event::GeneralRef(ref e)) if in_t => match e.as_ref() {
                "amp" => acc.push('&'),
                "lt" => acc.push('<'),
                "gt" => acc.push('>'),
                "quot" => acc.push('"'),
                "apos" => acc.push('\''),
                _ => {}
            },
            Ok(Event::End(ref e)) => {
                let name = local(e.name().as_ref());
                if name == "t" {
                    in_t = false;
                } else if name == "r" {
                    break;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    acc
}

fn parse_frac(reader: &mut Reader<&[u8]>) -> MathNode {
    let mut num = MathExpr::default();
    let mut den = MathExpr::default();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let name = local(e.name().as_ref());
                match name.as_str() {
                    "num" => {
                        num = MathExpr::new(parse_children(reader, &mut Vec::new(), Some("num")));
                    }
                    "den" => {
                        den = MathExpr::new(parse_children(reader, &mut Vec::new(), Some("den")));
                    }
                    _ => skip_element(reader, &name),
                }
            }
            Ok(Event::End(ref e)) if local(e.name().as_ref()) == "f" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    MathNode::Frac { num, den }
}

fn parse_rad(reader: &mut Reader<&[u8]>) -> MathNode {
    let mut degree = None;
    let mut body = MathExpr::default();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let name = local(e.name().as_ref());
                match name.as_str() {
                    "deg" => {
                        let d = parse_children(reader, &mut Vec::new(), Some("deg"));
                        if !d.is_empty() {
                            degree = Some(MathExpr::new(d));
                        }
                    }
                    "e" => body = MathExpr::new(parse_children(reader, &mut Vec::new(), Some("e"))),
                    _ => skip_element(reader, &name),
                }
            }
            Ok(Event::End(ref e)) if local(e.name().as_ref()) == "rad" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    MathNode::Radical { degree, body }
}

fn parse_script(reader: &mut Reader<&[u8]>, tag: &str) -> MathNode {
    let mut base_nodes = Vec::new();
    let mut sub = None;
    let mut sup = None;
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let name = local(e.name().as_ref());
                match name.as_str() {
                    "e" => base_nodes = parse_children(reader, &mut Vec::new(), Some("e")),
                    "sub" => {
                        let v = parse_children(reader, &mut Vec::new(), Some("sub"));
                        if !v.is_empty() {
                            sub = Some(MathExpr::new(v));
                        }
                    }
                    "sup" => {
                        let v = parse_children(reader, &mut Vec::new(), Some("sup"));
                        if !v.is_empty() {
                            sup = Some(MathExpr::new(v));
                        }
                    }
                    _ => skip_element(reader, &name),
                }
            }
            Ok(Event::End(ref e)) if local(e.name().as_ref()) == tag => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    let base = if base_nodes.len() == 1 {
        base_nodes.into_iter().next().unwrap()
    } else {
        MathNode::Delim {
            open: String::new(),
            close: String::new(),
            body: MathExpr::new(base_nodes),
        }
    };
    MathNode::Script {
        base: Box::new(base),
        sub,
        sup,
    }
}

fn parse_nary(reader: &mut Reader<&[u8]>) -> MathNode {
    let mut op = "∫".to_string();
    let mut lower = None;
    let mut upper = None;
    let mut body = MathExpr::default();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let name = local(e.name().as_ref());
                match name.as_str() {
                    "naryPr" => {
                        let mut pbuf = Vec::new();
                        loop {
                            pbuf.clear();
                            match reader.read_event_into(&mut pbuf) {
                                Ok(Event::Empty(ref pe) | Event::Start(ref pe))
                                    if local(pe.name().as_ref()) == "chr" =>
                                {
                                    if let Some(v) = attr_val(pe, "val") {
                                        op = v;
                                    }
                                }
                                Ok(Event::End(ref pe)) if local(pe.name().as_ref()) == "naryPr" => {
                                    break;
                                }
                                Ok(Event::Eof) | Err(_) => break,
                                _ => {}
                            }
                        }
                    }
                    "sub" => {
                        let v = parse_children(reader, &mut Vec::new(), Some("sub"));
                        if !v.is_empty() {
                            lower = Some(MathExpr::new(v));
                        }
                    }
                    "sup" => {
                        let v = parse_children(reader, &mut Vec::new(), Some("sup"));
                        if !v.is_empty() {
                            upper = Some(MathExpr::new(v));
                        }
                    }
                    "e" => body = MathExpr::new(parse_children(reader, &mut Vec::new(), Some("e"))),
                    _ => skip_element(reader, &name),
                }
            }
            Ok(Event::End(ref e)) if local(e.name().as_ref()) == "nary" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    MathNode::Nary {
        op,
        lower,
        upper,
        body,
    }
}

fn parse_matrix(reader: &mut Reader<&[u8]>) -> MathNode {
    let mut rows = Vec::new();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let name = local(e.name().as_ref());
                if name == "mr" {
                    let mut cells = Vec::new();
                    let mut rbuf = Vec::new();
                    loop {
                        rbuf.clear();
                        match reader.read_event_into(&mut rbuf) {
                            Ok(Event::Start(ref re)) if local(re.name().as_ref()) == "e" => {
                                cells.push(MathExpr::new(parse_children(
                                    reader,
                                    &mut Vec::new(),
                                    Some("e"),
                                )));
                            }
                            Ok(Event::End(ref re)) if local(re.name().as_ref()) == "mr" => break,
                            Ok(Event::Eof) | Err(_) => break,
                            _ => {}
                        }
                    }
                    rows.push(cells);
                } else {
                    skip_element(reader, &name);
                }
            }
            Ok(Event::End(ref e)) if local(e.name().as_ref()) == "m" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    MathNode::Matrix { rows }
}

fn parse_delim(reader: &mut Reader<&[u8]>) -> MathNode {
    let mut open = "(".to_string();
    let mut close = ")".to_string();
    let mut body = MathExpr::default();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let name = local(e.name().as_ref());
                match name.as_str() {
                    "dPr" => {
                        let mut pbuf = Vec::new();
                        loop {
                            pbuf.clear();
                            match reader.read_event_into(&mut pbuf) {
                                Ok(Event::Empty(ref pe) | Event::Start(ref pe)) => {
                                    let pn = local(pe.name().as_ref());
                                    if pn == "begChr" {
                                        open = attr_val(pe, "val").unwrap_or_default();
                                    } else if pn == "endChr" {
                                        close = attr_val(pe, "val").unwrap_or_default();
                                    }
                                }
                                Ok(Event::End(ref pe)) if local(pe.name().as_ref()) == "dPr" => {
                                    break;
                                }
                                Ok(Event::Eof) | Err(_) => break,
                                _ => {}
                            }
                        }
                    }
                    "e" => body = MathExpr::new(parse_children(reader, &mut Vec::new(), Some("e"))),
                    _ => skip_element(reader, &name),
                }
            }
            Ok(Event::End(ref e)) if local(e.name().as_ref()) == "d" => break,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    MathNode::Delim { open, close, body }
}

fn skip_element(reader: &mut Reader<&[u8]>, tag: &str) {
    let mut buf = Vec::new();
    let mut depth = 1_usize;
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) if local(e.name().as_ref()) == tag => depth += 1,
            Ok(Event::End(ref e)) if local(e.name().as_ref()) == tag => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
}

fn local(raw: &str) -> String {
    raw.rsplit(':').next().unwrap_or(raw).to_string()
}

fn attr_val(e: &quick_xml::events::BytesStart<'_>, key: &str) -> Option<String> {
    for a in e.attributes().flatten() {
        let k = local(a.key.as_ref());
        if k == key {
            return Some(a.value.into_owned());
        }
    }
    None
}

fn escape(s: &str) -> String {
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
