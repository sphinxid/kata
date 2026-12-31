//! A small tree of XML elements, for parts that are easier to understand as a whole.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::reader::local_name;

/// Deeper nesting than any real drawing has; a damaged file must not use up the stack.
const MAX_DEPTH: usize = 64;

#[derive(Debug, Default)]
pub(crate) struct Node<'a> {
    /// Name without the prefix.
    pub name: String,
    attributes: Vec<(String, String)>,
    pub children: Vec<Node<'a>>,
    pub text: String,
    /// The whole element as it is in the file.
    pub outer: &'a str,
    /// Its content.
    pub inner: &'a str,
}

impl<'a> Node<'a> {
    /// The first element with one of these names, wherever it is. The content of elements named in
    /// `closed` is not looked at.
    pub fn parse(xml: &'a str, wanted: &str, closed: &[&str]) -> Option<Self> {
        let mut reader = Reader::from_reader(xml.as_bytes());
        reader.config_mut().trim_text(false);
        loop {
            let before = reader.buffer_position() as usize;
            match reader.read_event().ok()? {
                Event::Start(e) if local_name(e.name().as_ref()) == wanted => {
                    let e = e.into_owned();
                    return Self::read(xml, &mut reader, &e, before, closed, 0);
                }
                Event::Empty(e) if local_name(e.name().as_ref()) == wanted => {
                    let end = reader.buffer_position() as usize;
                    return Self::start(&e, xml.get(before..end)?);
                }
                Event::Eof => return None,
                _ => {}
            }
        }
    }

    fn start(e: &BytesStart<'_>, outer: &'a str) -> Option<Self> {
        let mut attributes = Vec::new();
        for attribute in e.attributes() {
            let attribute = attribute.ok()?;
            let raw = attribute.value.into_owned();
            let value = quick_xml::escape::unescape(&raw).map(std::borrow::Cow::into_owned);
            let name = local_name(attribute.key.as_ref());
            attributes.push((name, value.unwrap_or(raw)));
        }
        Some(Self {
            name: local_name(e.name().as_ref()),
            attributes,
            outer,
            ..Self::default()
        })
    }

    fn read(
        xml: &'a str,
        reader: &mut Reader<&[u8]>,
        e: &BytesStart<'_>,
        from: usize,
        closed: &[&str],
        depth: usize,
    ) -> Option<Self> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut node = Self::start(e, "")?;
        let inner = reader.buffer_position() as usize;
        if closed.contains(&node.name.as_str()) {
            let span = reader.read_to_end(e.to_end().name()).ok()?;
            node.inner = xml.get(span.start as usize..span.end as usize)?;
            node.outer = xml.get(from..reader.buffer_position() as usize)?;
            return Some(node);
        }
        loop {
            let before = reader.buffer_position() as usize;
            match reader.read_event().ok()? {
                Event::Start(e) => {
                    let e = e.into_owned();
                    let child = Self::read(xml, reader, &e, before, closed, depth + 1)?;
                    node.children.push(child);
                }
                Event::Empty(e) => {
                    let end = reader.buffer_position() as usize;
                    node.children.push(Self::start(&e, xml.get(before..end)?)?);
                }
                Event::Text(t) => node.text.push_str(t.as_ref()),
                Event::CData(t) => node.text.push_str(t.as_ref()),
                Event::GeneralRef(_) => {
                    let raw = xml.get(before..reader.buffer_position() as usize)?;
                    if let Ok(text) = quick_xml::escape::unescape(raw) {
                        node.text.push_str(&text);
                    }
                }
                Event::End(_) => {
                    node.inner = xml.get(inner..before)?;
                    node.outer = xml.get(from..reader.buffer_position() as usize)?;
                    return Some(node);
                }
                Event::Eof => return None,
                _ => {}
            }
        }
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        let found = self.attributes.iter().find(|(n, _)| n == name);
        found.map(|(_, value)| value.as_str())
    }

    pub fn attributes(&self) -> &[(String, String)] {
        &self.attributes
    }

    pub fn int(&self, name: &str) -> Option<i64> {
        self.attr(name)?.trim().parse().ok()
    }

    pub fn flag(&self, name: &str) -> bool {
        matches!(self.attr(name), Some("1" | "true" | "on"))
    }

    pub fn child(&self, name: &str) -> Option<&Self> {
        self.children.iter().find(|c| c.name == name)
    }

    /// Follows names from element to element.
    pub fn at(&self, path: &[&str]) -> Option<&Self> {
        path.iter().try_fold(self, |node, name| node.child(name))
    }

    pub fn find(&self, name: &str) -> Option<&Self> {
        self.children.iter().find_map(|c| {
            if c.name == name {
                Some(c)
            } else {
                c.find(name)
            }
        })
    }
}
