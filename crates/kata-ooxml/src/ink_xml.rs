//! Reads and writes ink (`InkML`).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use kata_model::graphic::{INK_UNIT, Ink, InkPen, InkPoint, InkStroke, PenTip, USUAL_FORCE};
use kata_primitives::Color;

use crate::xml_tree::Node;

/// What the channels of a digitizer mean.
#[derive(Copy, Clone, Debug)]
struct Channels {
    count: usize,
    x: usize,
    y: usize,
    force: Option<usize>,
    /// How many units of the grid one step is.
    step: [f64; 2],
    most_force: f64,
}

impl Default for Channels {
    fn default() -> Self {
        Self {
            count: 2,
            x: 0,
            y: 1,
            force: None,
            step: [1.0; 2],
            most_force: 32_767.0,
        }
    }
}

fn read_channels(source: &Node<'_>) -> Option<Channels> {
    let format = source.find("traceFormat")?;
    let channels: Vec<&Node<'_>> = format
        .children
        .iter()
        .filter(|c| c.name == "channel")
        .collect();
    let place = |name| channels.iter().position(|c| c.attr("name") == Some(name));
    let step = |name: &str| {
        let properties = source.child("channelProperties");
        let resolution = properties
            .into_iter()
            .flat_map(|p| &p.children)
            .find(|p| p.attr("channel") == Some(name) && p.attr("name") == Some("resolution"))?;
        let value: f64 = resolution.attr("value")?.parse().ok()?;
        // Grid units in the unit that is counted.
        let unit = match resolution.attr("units").unwrap_or("1/cm") {
            "1/mm" => 100.0,
            "1/in" => 2_540.0,
            "1/m" => 100_000.0,
            _ => 1_000.0,
        };
        (value > 0.0).then_some(unit / value)
    };
    let force = place("F");
    let most = force.and_then(|n| channels[n].attr("max")?.parse().ok());
    Some(Channels {
        count: channels.len(),
        x: place("X")?,
        y: place("Y")?,
        force,
        step: [step("X").unwrap_or(1.0), step("Y").unwrap_or(1.0)],
        most_force: most.filter(|m| *m > 0.0).unwrap_or(32_767.0),
    })
}

fn read_brush(brush: &Node<'_>) -> InkPen {
    let property = |name: &str| {
        let own = brush.children.iter();
        let mut own = own.filter(|p| p.name == "brushProperty");
        own.find(|p| p.attr("name") == Some(name))
    };
    let length = |name: &str| {
        let property = property(name)?;
        let value: f64 = property.attr("value")?.parse().ok()?;
        let unit = match property.attr("units").unwrap_or("cm") {
            "mm" => 36_000.0,
            "in" => 914_400.0,
            "pt" => 12_700.0,
            "himetric" => 360.0,
            _ => 360_000.0,
        };
        (value > 0.0).then(|| (value * unit).round().min(1e8) as i64)
    };
    let value = |name: &str| property(name).and_then(|p| p.attr("value"));
    let color =
        value("color").and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok());
    let [_, r, g, b] = color.unwrap_or(0).to_be_bytes();
    let tip = if value("rasterOp") == Some("maskPen") {
        PenTip::Highlighter
    } else if value("inkEffects") == Some("pencil") {
        PenTip::Pencil
    } else {
        PenTip::Pen
    };
    let (wide, high) = (length("width"), length("height"));
    let width = match tip {
        PenTip::Highlighter => wide.max(high),
        _ => wide,
    };
    InkPen {
        tip,
        color: Color::rgb(r, g, b),
        width: width.unwrap_or(19_050),
    }
}

/// The numbers of a trace. Each can be given as it is, or as a change from the one before.
fn read_points(text: &str, channels: Channels) -> Vec<InkPoint> {
    #[derive(Copy, Clone, Default)]
    struct Channel {
        /// 0: values, 1: differences, 2: differences of differences
        order: u8,
        value: f64,
        speed: f64,
    }
    let mut state = vec![Channel::default(); channels.count];
    let mut out = Vec::new();
    for point in text.split(',') {
        let bytes = point.as_bytes();
        let mut at = 0;
        let mut channel = 0;
        let mut order = None;
        while at < bytes.len() && channel < state.len() {
            let own = &mut state[channel];
            match bytes[at] {
                b'\'' => order = Some(1),
                b'"' => order = Some(2),
                b'!' => order = Some(0),
                b'*' | b'?' | b'T' | b'F' => {
                    // The same as before: again the value, or again the same way on.
                    if bytes[at] == b'*' && own.order > 0 {
                        own.value += own.speed;
                    }
                    channel += 1;
                }
                b'-' | b'+' | b'.' | b'0'..=b'9' => {
                    let from = at;
                    at += 1;
                    while at < bytes.len() && matches!(bytes[at], b'.' | b'0'..=b'9') {
                        at += 1;
                    }
                    let number: f64 = point[from..at].parse().unwrap_or(0.0);
                    own.order = order.take().unwrap_or(own.order);
                    match own.order {
                        0 => {
                            own.speed = number - own.value;
                            own.value = number;
                        }
                        1 => {
                            own.speed = number;
                            own.value += number;
                        }
                        _ => {
                            own.speed += number;
                            own.value += own.speed;
                        }
                    }
                    channel += 1;
                    continue;
                }
                _ => {}
            }
            at += 1;
        }
        if channel == 0 {
            continue;
        }
        let place = |n: usize, step: f64| (state[n].value * step).round().clamp(-1e8, 1e8) as i32;
        let force = channels.force.map(|n| state[n].value);
        // Without a measured force there is nothing to show.
        let force = force.filter(|f| *f > 0.0).map_or(USUAL_FORCE, |f| {
            (f / channels.most_force * 32_767.0).clamp(0.0, 32_767.0) as u16
        });
        out.push(InkPoint {
            x: place(channels.x, channels.step[0]),
            y: place(channels.y, channels.step[1]),
            force,
        });
    }
    out
}

pub(crate) fn read(xml: &str) -> Option<Ink> {
    let ink = Node::parse(xml, "ink", &[])?;
    let mut contexts: BTreeMap<String, Channels> = BTreeMap::new();
    let mut brushes: BTreeMap<String, InkPen> = BTreeMap::new();
    let definitions = ink.children.iter().filter(|c| c.name == "definitions");
    let definitions = definitions.flat_map(|d| &d.children).chain(&ink.children);
    for node in definitions {
        let id = node.attr("id").unwrap_or("").to_string();
        match node.name.as_str() {
            "context" => {
                contexts.insert(id, read_channels(node).unwrap_or_default());
            }
            "brush" => {
                brushes.insert(id, read_brush(node));
            }
            _ => {}
        }
    }
    // The source of the ink may be next to its context instead of in it.
    let usual = read_channels(ink.child("definitions").unwrap_or(&ink)).unwrap_or_default();
    let mut strokes = Vec::new();
    let mut open: Vec<(&Node<'_>, Option<&str>, Option<&str>)> =
        ink.children.iter().rev().map(|c| (c, None, None)).collect();
    while let Some((node, context, brush)) = open.pop() {
        let context = node.attr("contextRef").or(context);
        let brush = node.attr("brushRef").or(brush);
        match node.name.as_str() {
            "traceGroup" => {
                let inner = node.children.iter().rev();
                open.extend(inner.map(|c| (c, context, brush)));
            }
            "trace" if node.attr("type") != Some("penUp") => {
                fn find<T: Copy>(all: &BTreeMap<String, T>, name: Option<&str>) -> Option<T> {
                    all.get(name?.trim_start_matches('#')).copied()
                }
                let channels = find(&contexts, context).unwrap_or(usual);
                let mut points = read_points(&node.text, channels);
                points.dedup();
                if !points.is_empty() {
                    let pen = find(&brushes, brush);
                    let pen = pen.unwrap_or(InkPen::new(PenTip::Pen, Color::BLACK, 1.5));
                    strokes.push(InkStroke { pen, points });
                }
            }
            _ => {}
        }
    }
    (!strokes.is_empty()).then(|| Ink::new(strokes))
}

pub(crate) fn write(ink: &Ink) -> String {
    let mut pens: Vec<InkPen> = Vec::new();
    for stroke in &ink.strokes {
        if !pens.contains(&stroke.pen) {
            pens.push(stroke.pen);
        }
    }
    let mut out = String::from(concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        "\n",
        r#"<inkml:ink xmlns:inkml="http://www.w3.org/2003/InkML"><inkml:definitions>"#,
        r#"<inkml:context xml:id="ctx0"><inkml:inkSource xml:id="inkSrc0"><inkml:traceFormat>"#,
        r#"<inkml:channel name="X" type="integer" min="-2.14748E9" max="2.14748E9" units="cm"/>"#,
        r#"<inkml:channel name="Y" type="integer" min="-2.14748E9" max="2.14748E9" units="cm"/>"#,
        r#"<inkml:channel name="F" type="integer" max="32767" units="dev"/></inkml:traceFormat>"#,
        r#"<inkml:channelProperties>"#,
        r#"<inkml:channelProperty channel="X" name="resolution" value="1000" units="1/cm"/>"#,
        r#"<inkml:channelProperty channel="Y" name="resolution" value="1000" units="1/cm"/>"#,
        r#"<inkml:channelProperty channel="F" name="resolution" value="0" units="1/dev"/>"#,
        r#"</inkml:channelProperties></inkml:inkSource></inkml:context>"#
    ));
    for (n, pen) in pens.iter().enumerate() {
        let cm = |emu: i64| emu as f64 / (INK_UNIT * 1_000) as f64;
        let (wide, high) = match pen.tip {
            PenTip::Highlighter => (pen.width / 2, pen.width),
            _ => (pen.width, pen.width),
        };
        let Color { r, g, b, .. } = pen.color;
        let _ = write!(
            out,
            concat!(
                r#"<inkml:brush xml:id="br{}">"#,
                r#"<inkml:brushProperty name="width" value="{:.7}" units="cm"/>"#,
                r#"<inkml:brushProperty name="height" value="{:.7}" units="cm"/>"#,
                r##"<inkml:brushProperty name="color" value="#{:02X}{:02X}{:02X}"/>"##
            ),
            n,
            cm(wide),
            cm(high),
            r,
            g,
            b
        );
        out.push_str(match pen.tip {
            PenTip::Pen => "",
            PenTip::Pencil => r#"<inkml:brushProperty name="inkEffects" value="pencil"/>"#,
            PenTip::Highlighter => concat!(
                r#"<inkml:brushProperty name="tip" value="rectangle"/>"#,
                r#"<inkml:brushProperty name="rasterOp" value="maskPen"/>"#,
                r#"<inkml:brushProperty name="ignorePressure" value="1"/>"#
            ),
        });
        out.push_str("</inkml:brush>");
    }
    out.push_str("</inkml:definitions>");
    for stroke in &ink.strokes {
        let pen = pens.iter().position(|p| *p == stroke.pen).unwrap_or(0);
        let _ = write!(
            out,
            r##"<inkml:trace contextRef="#ctx0" brushRef="#br{pen}">"##
        );
        for (n, p) in stroke.points.iter().enumerate() {
            let comma = if n > 0 { "," } else { "" };
            let _ = write!(out, "{comma}{} {} {}", p.x, p.y, p.force);
        }
        out.push_str("</inkml:trace>");
    }
    out.push_str("</inkml:ink>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ink_comes_back_as_it_was() {
        let pens = InkPen::usual();
        let point = |n: i32| InkPoint {
            x: n * 13 - 40,
            y: 700 - n * n,
            force: 20_000 + n as u16,
        };
        let strokes = pens.into_iter().map(|pen| InkStroke {
            pen,
            points: (0..30).map(point).collect(),
        });
        let ink = Ink::new(strokes.collect());
        assert_eq!(read(&write(&ink)), Some(ink));
    }

    #[test]
    fn differences_add_up() {
        let channels = Channels {
            count: 3,
            force: Some(2),
            ..Channels::default()
        };
        let places = |text: &str| {
            let points = read_points(text, channels);
            points.iter().map(|p| (p.x, p.y)).collect::<Vec<_>>()
        };
        assert_eq!(
            places("10 20 24575, '5'-3'0,5-3 0, 1 1-10"),
            [(10, 20), (15, 17), (20, 14), (21, 15)]
        );
        assert_eq!(
            places("10 0 9,'2'0'0,\"1\"0\"0,1 0 0,!50!60!9,* * *"),
            [(10, 0), (12, 0), (15, 0), (19, 0), (50, 60), (50, 60)]
        );
        assert_eq!(places(""), []);
        assert_eq!(places("nonsense"), []);
    }
}
