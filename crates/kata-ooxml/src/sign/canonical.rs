//! XML in the one form in which it is signed (Canonical XML 1.0, with and without the names of the
//! elements around it).

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

const DEEPEST: usize = 128;
const XML: &str = "http://www.w3.org/XML/1998/namespace";

/// Which element is written out
#[derive(Copy, Clone, Debug)]
pub(super) enum Wanted<'a> {
    Whole,
    /// The one with this `Id`
    Id(&'a str),
    /// The first one with this name, without prefix
    Named(&'a str),
}

struct Element {
    name: String,
    /// Prefixes and what they stand for, as they were declared on this element
    declared: Vec<(String, String)>,
    /// Those that were written on it
    written: Vec<(String, String)>,
    /// `xml:lang` and the like
    own_xml: Vec<(String, String)>,
}

fn split(name: &str) -> (&str, &str) {
    name.split_once(':').unwrap_or(("", name))
}

fn put_text(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#xD;"),
            c => out.push(c),
        }
    }
}

fn put_value(out: &mut String, name: &str, value: &str) {
    out.push(' ');
    out.push_str(name);
    out.push_str("=\"");
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#x9;"),
            '\n' => out.push_str("&#xA;"),
            '\r' => out.push_str("&#xD;"),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn find<'a>(stack: &'a [Element], prefix: &str, written: bool) -> Option<&'a str> {
    stack.iter().rev().find_map(|e| {
        let list = if written { &e.written } else { &e.declared };
        let found = list.iter().find(|(p, _)| p == prefix);
        found.map(|(_, uri)| uri.as_str())
    })
}

/// Writes an element in canonical form. `exclusive`: only the prefixes that it uses are declared,
/// and those in the list.
pub(super) fn canonical(
    xml: &str,
    wanted: Wanted<'_>,
    exclusive: Option<&[&str]>,
    comments: bool,
) -> Option<String> {
    // Ends of lines are the same everywhere before anything else is done.
    let xml = xml.replace("\r\n", "\n").replace('\r', "\n");
    let xml = xml.trim_start_matches('\u{feff}');
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    reader.config_mut().expand_empty_elements = true;
    let mut stack: Vec<Element> = Vec::new();
    let mut out = String::new();
    // How deep the element is that is written out
    let mut inside: Option<usize> = matches!(wanted, Wanted::Whole).then_some(0);
    let mut root_done = false;
    loop {
        let event = reader.read_event().ok()?;
        match event {
            Event::Start(e) => {
                if stack.len() > DEEPEST {
                    return None;
                }
                let element = read_element(&e)?;
                let starts = match wanted {
                    _ if inside.is_some() => false,
                    Wanted::Whole => false,
                    Wanted::Named(name) => split(&element.0.name).1 == name,
                    Wanted::Id(id) => element
                        .1
                        .iter()
                        .any(|(n, v)| n.eq_ignore_ascii_case("id") && v == id),
                };
                if starts {
                    inside = Some(stack.len());
                }
                let (element, attributes) = element;
                stack.push(element);
                if let Some(top) = inside {
                    start(&mut out, &mut stack, top, attributes, exclusive)?;
                }
            }
            Event::End(_) => {
                let element = stack.pop()?;
                if let Some(top) = inside {
                    out.push_str("</");
                    out.push_str(&element.name);
                    out.push('>');
                    if stack.len() == top && !matches!(wanted, Wanted::Whole) {
                        return Some(out);
                    }
                    root_done |= stack.is_empty();
                }
            }
            Event::Text(t) if inside.is_some() && !stack.is_empty() => put_text(&mut out, &t),
            Event::CData(t) if inside.is_some() => put_text(&mut out, &t),
            Event::GeneralRef(r) if inside.is_some() => {
                let whole = format!("&{};", &*r);
                put_text(&mut out, &quick_xml::escape::unescape(&whole).ok()?);
            }
            Event::PI(p) if inside.is_some() => {
                let text = format!("<?{}?>", p.trim_end());
                around(&mut out, &text, stack.is_empty(), root_done);
            }
            Event::Comment(c) if comments && inside.is_some() => {
                around(
                    &mut out,
                    &format!("<!--{}-->", &*c),
                    stack.is_empty(),
                    root_done,
                );
            }
            // Entities of its own are nothing a signature should be about.
            Event::DocType(_) => return None,
            Event::Eof => return (root_done && matches!(wanted, Wanted::Whole)).then_some(out),
            _ => {}
        }
    }
}

/// Things beside the whole document are on lines of their own.
fn around(out: &mut String, text: &str, outside: bool, after: bool) {
    if outside && after {
        out.push('\n');
    }
    out.push_str(text);
    if outside && !after {
        out.push('\n');
    }
}

type Attributes = Vec<(String, String)>;

fn read_element(e: &BytesStart<'_>) -> Option<(Element, Attributes)> {
    let mut element = Element {
        name: e.name().as_ref().to_string(),
        declared: Vec::new(),
        written: Vec::new(),
        own_xml: Vec::new(),
    };
    let mut attributes = Vec::new();
    for attribute in e.attributes() {
        let attribute = attribute.ok()?;
        let name = attribute.key.as_ref().to_string();
        let value = attribute.normalized_value(XmlVersion::Implicit1_0).ok()?;
        let value = value.into_owned();
        if name == "xmlns" {
            element.declared.push((String::new(), value));
        } else if let Some(prefix) = name.strip_prefix("xmlns:") {
            element.declared.push((prefix.to_string(), value));
        } else {
            if name.starts_with("xml:") {
                element.own_xml.push((name.clone(), value.clone()));
            }
            attributes.push((name, value));
        }
    }
    Some((element, attributes))
}

fn start(
    out: &mut String,
    stack: &mut [Element],
    top: usize,
    mut attributes: Attributes,
    exclusive: Option<&[&str]>,
) -> Option<()> {
    let depth = stack.len() - 1;
    let mut prefixes: Vec<String> = Vec::new();
    let mut want = |prefix: &str| {
        if prefix != "xml" && !prefixes.iter().any(|p| p == prefix) {
            prefixes.push(prefix.to_string());
        }
    };
    let own = stack[depth].name.clone();
    match exclusive {
        Some(listed) => {
            want(split(&own).0);
            for (name, _) in &attributes {
                let prefix = split(name).0;
                if !prefix.is_empty() {
                    want(prefix);
                }
            }
            for prefix in listed {
                let prefix = if *prefix == "#default" { "" } else { prefix };
                if find(stack, prefix, false).is_some() {
                    want(prefix);
                }
            }
        }
        // All that are known here; further down only those that are new
        None if depth == top => {
            for element in stack.iter() {
                element.declared.iter().for_each(|(p, _)| want(p));
            }
        }
        None => stack[depth].declared.iter().for_each(|(p, _)| want(p)),
    }
    // What stands around the element is said on it.
    if exclusive.is_none() && depth == top {
        for element in stack[..depth].iter().rev() {
            for (name, value) in &element.own_xml {
                if !attributes.iter().any(|(n, _)| n == name) {
                    attributes.push((name.clone(), value.clone()));
                }
            }
        }
    }
    prefixes.sort();
    let mut written = Vec::new();
    for prefix in prefixes {
        let uri = find(stack, &prefix, false).unwrap_or("").to_string();
        let before = find(&stack[top..depth], &prefix, true).unwrap_or("");
        if uri == before || (uri.is_empty() && !prefix.is_empty()) {
            continue;
        }
        written.push((prefix, uri));
    }
    out.push('<');
    out.push_str(&own);
    for (prefix, uri) in &written {
        if prefix.is_empty() {
            put_value(out, "xmlns", uri);
        } else {
            put_value(out, &format!("xmlns:{prefix}"), uri);
        }
    }
    let mut sorted = Vec::new();
    for (name, value) in attributes {
        let (prefix, local) = split(&name);
        let uri = match prefix {
            "" => String::new(),
            "xml" => XML.to_string(),
            prefix => find(stack, prefix, false)?.to_string(),
        };
        sorted.push((uri, local.to_string(), name.clone(), value));
    }
    sorted.sort();
    for (_, _, name, value) in &sorted {
        put_value(out, name, value);
    }
    out.push('>');
    stack[depth].written = written;
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elements_have_one_form() {
        let xml = "<?xml version=\"1.0\"?>\r\n<!-- no --><a xmlns='u' xmlns:p=\"v\" p:z='1' b='&quot;x&#10;&lt;' a=\"2\">\
                   <b  Id='one'><p:c/>x &gt; &#13;<![CDATA[<&]]></b></a>";
        assert_eq!(
            canonical(xml, Wanted::Whole, None, false).unwrap(),
            "<a xmlns=\"u\" xmlns:p=\"v\" a=\"2\" b=\"&quot;x&#xA;&lt;\" p:z=\"1\"><b Id=\"one\"><p:c></p:c>x &gt; &#xD;&lt;&amp;</b></a>"
        );
        assert_eq!(
            canonical(xml, Wanted::Id("one"), None, false).unwrap(),
            "<b xmlns=\"u\" xmlns:p=\"v\" Id=\"one\"><p:c></p:c>x &gt; &#xD;&lt;&amp;</b>"
        );
        assert_eq!(
            canonical(xml, Wanted::Named("b"), Some(&[]), false).unwrap(),
            "<b xmlns=\"u\" Id=\"one\"><p:c xmlns:p=\"v\"></p:c>x &gt; &#xD;&lt;&amp;</b>"
        );
        let nested = "<a xmlns='u'><b xmlns=''><c xmlns='u'/></b></a>";
        assert_eq!(
            canonical(nested, Wanted::Whole, None, false).unwrap(),
            "<a xmlns=\"u\"><b xmlns=\"\"><c xmlns=\"u\"></c></b></a>"
        );
        assert!(canonical("<a><b></a>", Wanted::Whole, None, false).is_none());
        assert!(
            canonical(
                "<!DOCTYPE a [<!ENTITY x 'y'>]><a>&x;</a>",
                Wanted::Whole,
                None,
                false
            )
            .is_none()
        );
    }
}
