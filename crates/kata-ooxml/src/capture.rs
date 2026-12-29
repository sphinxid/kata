//! Verbatim copies of XML subtrees.
use quick_xml::Reader;
use quick_xml::events::Event;

use crate::OoxmlError;
use crate::reader::{SecurityLimits, attr_val, local_name};

/// Appends an event to `out` exactly as it appeared in the source.
pub(crate) fn push_event(event: &Event<'_>, out: &mut String) {
    let (open, body, close): (&str, &str, &str) = match event {
        Event::Start(e) => ("<", e.as_ref(), ">"),
        Event::Empty(e) => ("<", e.as_ref(), "/>"),
        Event::End(e) => ("</", e.as_ref(), ">"),
        Event::Text(e) => ("", e.as_ref(), ""),
        Event::GeneralRef(e) => ("&", e.as_ref(), ";"),
        _ => return,
    };
    out.push_str(open);
    out.push_str(body);
    out.push_str(close);
}

/// One direct child of a part's root element.
pub(crate) struct RootChild {
    pub id: Option<String>,
    pub kind: Option<String>,
    /// The whole element including its own tag.
    pub xml: String,
}

/// Splits a part such as `footnotes.xml` or `styles.xml` into the children called `wanted`.
pub(crate) fn root_children(
    bytes: &[u8],
    wanted: &[&str],
    limits: SecurityLimits,
) -> Result<Vec<RootChild>, OoxmlError> {
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut depth = 0_usize;
    let mut current: Option<RootChild> = None;
    let mut out = Vec::new();
    loop {
        let event = reader
            .read_event_into(&mut buf)
            .map_err(|e| OoxmlError::Xml(e.to_string()))?;
        match &event {
            Event::Start(e) => {
                depth += 1;
                if depth > limits.max_xml_depth {
                    return Err(OoxmlError::ResourceLimitExceeded("XML depth limit".into()));
                }
                let name = local_name(e.name().as_ref());
                if depth == 2 && wanted.contains(&name.as_str()) {
                    current = Some(RootChild {
                        id: attr_val(e, "id").or_else(|| attr_val(e, "styleId")),
                        kind: attr_val(e, "type"),
                        xml: String::new(),
                    });
                }
            }
            Event::Eof => break,
            _ => {}
        }
        if let Some(child) = current.as_mut() {
            push_event(&event, &mut child.xml);
        }
        if matches!(event, Event::End(_)) {
            if depth == 2 {
                out.extend(current.take());
            }
            depth = depth.saturating_sub(1);
        }
        buf.clear();
    }
    Ok(out)
}
