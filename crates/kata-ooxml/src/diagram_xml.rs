//! The five parts of a diagram (`SmartArt`): its entries, layout, look, colours and drawing.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use kata_model::graphic::{
    Diagram, DiagramColors, DiagramFlow, DiagramLayout, DiagramNode, DiagramPicture, DiagramShape,
    DiagramText, DrawnDiagram, OwnDefinitions,
};
use kata_model::shape::{Fill, Geometry, Tone};
use kata_model::{Theme, ThemeColorSlot};

use crate::shape_xml::{
    Colors, MediaOf, read_fill, read_geometry, read_line, write_fill, write_geometry, write_line,
    write_tone,
};
use crate::writer::xml_escape;
use crate::xml_tree::Node;

const START: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const SPACES: &str = concat!(
    r#"xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" "#,
    r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" "#,
    r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#
);
const DSP: &str = "http://schemas.microsoft.com/office/drawing/2008/diagram";
const URN: &str = "urn:microsoft.com/office/officeart/2005/8/";
/// More entries than anyone can read.
const MOST: usize = 2_000;

/// The XML of the parts of a diagram.
pub(crate) struct Parts<'a> {
    pub data: &'a str,
    pub layout: &'a str,
    pub style: &'a str,
    pub colors: &'a str,
    pub drawing: Option<&'a str>,
    /// Pictures by the relationships of the data and of the drawing.
    pub media: MediaOf<'a>,
    pub drawn_media: MediaOf<'a>,
    /// The size of a picture in pixels.
    pub size: &'a dyn Fn(&str) -> Option<[u32; 2]>,
}

/// The relationship of the drawing, which is named in the data.
pub(crate) fn drawing_rid(data: &str) -> Option<&str> {
    let rest = data.split("relId=\"").nth(1)?;
    rest.split('"').next()
}

// ---------------------------------------------------------------------------------------- reading

fn all_text(node: &Node<'_>, out: &mut String) {
    for child in &node.children {
        match child.name.as_str() {
            "t" => out.push_str(&child.text),
            "br" => out.push(' '),
            _ => all_text(child, out),
        }
    }
}

/// The end of a name such as `urn:microsoft.com/office/officeart/2005/8/colors/accent1_2#3`.
fn known(uri: &str, group: &str) -> Option<String> {
    let rest = uri.strip_prefix(URN)?.strip_prefix(group)?;
    Some(rest.split('#').next()?.to_string())
}

fn unique_id(xml: &str, tag: &str) -> Option<String> {
    let node = Node::parse(xml, tag, &[])?;
    node.attr("uniqueId").map(str::to_string)
}

/// The layout Kata has that is most like a foreign one.
fn nearest(xml: &str) -> DiagramLayout {
    let node = Node::parse(xml, "layoutDef", &[]);
    let list = node.as_ref().and_then(|n| n.child("catLst"));
    let kinds = list.map_or(&[][..], |l| &l.children);
    let kind = |c: &Node<'_>| {
        let kind = c.attr("type")?;
        DiagramLayout::all().find(|l| l.category() == kind)
    };
    kinds.iter().find_map(kind).unwrap_or_default()
}

struct Points {
    nodes: Vec<DiagramNode>,
    /// The entry behind the id of a point, or of a shape that shows one.
    places: BTreeMap<String, usize>,
}

/// Puts the entries below another on the list of those still to be read.
fn put_children<'x>(
    below: &BTreeMap<&str, Vec<(i64, &'x str)>>,
    id: &str,
    level: u8,
    open: &mut Vec<(&'x str, u8)>,
) {
    let children = below.get(id).into_iter().flatten().rev();
    open.extend(children.map(|(_, to)| (*to, level)));
}

fn read_points(model: &Node<'_>, parts: &Parts<'_>) -> Option<Points> {
    let list = model.child("ptLst")?;
    let mut texts: BTreeMap<&str, (String, bool)> = BTreeMap::new();
    let mut shown: Vec<(&str, &str)> = Vec::new();
    let mut pictures: BTreeMap<&str, DiagramPicture> = BTreeMap::new();
    let mut root = None;
    for point in &list.children {
        let Some(id) = point.attr("modelId") else {
            continue;
        };
        match point.attr("type").unwrap_or("node") {
            "doc" => root = Some(id),
            kind @ ("node" | "asst") => {
                let mut text = String::new();
                let paragraphs = point.child("t").map_or(&[][..], |t| &t.children);
                for p in paragraphs.iter().filter(|c| c.name == "p") {
                    if !text.is_empty() {
                        text.push(' ');
                    }
                    all_text(p, &mut text);
                }
                texts.insert(id, (text, kind == "asst"));
            }
            "pres" => {
                let of = point.child("prSet").and_then(|p| p.attr("presAssocID"));
                shown.extend(of.map(|of| (id, of)));
                let fill = point.child("spPr").and_then(|p| p.child("blipFill"));
                let rid = fill.and_then(|f| f.child("blip")?.attr("embed"));
                if let (Some(of), Some(media_id)) = (of, rid.and_then(parts.media)) {
                    let size = (parts.size)(&media_id).unwrap_or_default();
                    pictures.insert(of, DiagramPicture { media_id, size });
                }
            }
            _ => {}
        }
    }
    let mut below: BTreeMap<&str, Vec<(i64, &str)>> = BTreeMap::new();
    for link in model.child("cxnLst").map_or(&[][..], |l| &l.children) {
        if link.attr("type").unwrap_or("parOf") != "parOf" {
            continue;
        }
        if let (Some(from), Some(to)) = (link.attr("srcId"), link.attr("destId")) {
            let order = link.int("srcOrd").unwrap_or(0);
            below.entry(from).or_default().push((order, to));
        }
    }
    for list in below.values_mut() {
        list.sort_by_key(|(order, _)| *order);
    }
    let mut out = Points {
        nodes: Vec::new(),
        places: BTreeMap::new(),
    };
    let mut open: Vec<(&str, u8)> = Vec::new();
    put_children(&below, root?, 0, &mut open);
    while let Some((id, level)) = open.pop() {
        let Some((text, assistant)) = texts.remove(id) else {
            continue;
        };
        if out.nodes.len() >= MOST {
            break;
        }
        out.places.insert(id.to_string(), out.nodes.len());
        out.nodes.push(DiagramNode {
            text,
            level,
            assistant,
            picture: pictures.remove(id),
        });
        put_children(&below, id, level.saturating_add(1), &mut open);
    }
    for (id, of) in shown {
        if let Some(n) = out.places.get(of).copied() {
            out.places.insert(id.to_string(), n);
        }
    }
    Some(out)
}

fn frame_of(xfrm: &Node<'_>) -> Option<[i64; 4]> {
    let (off, ext) = (xfrm.child("off")?, xfrm.child("ext")?);
    let most = |v: i64| v.clamp(-500_000_000, 500_000_000);
    Some([off.int("x")?, off.int("y")?, ext.int("cx")?, ext.int("cy")?].map(most))
}

fn read_text(body: &Node<'_>, colors: Colors<'_>, usual: &Tone) -> Vec<DiagramText> {
    let paragraphs = body.children.iter().filter(|c| c.name == "p");
    let read = |p: &Node<'_>| {
        let mut text = String::new();
        all_text(p, &mut text);
        let look = p.children.iter().find_map(|r| r.child("rPr"));
        let look = look.or_else(|| p.child("endParaRPr"));
        let place = p.child("pPr");
        let level = place.and_then(|p| p.int("lvl")).unwrap_or(0);
        let marked = place.is_some_and(|p| p.child("buChar").is_some());
        let fill = look.and_then(|l| l.child("solidFill"));
        DiagramText {
            text,
            bullet: if marked { level.clamp(1, 9) as u8 } else { 0 },
            size: look
                .and_then(|l| l.int("sz"))
                .map_or(1_800, |v| v.clamp(100, 400_000) as u32),
            bold: look.is_some_and(|l| l.flag("b")),
            tone: fill
                .and_then(|f| colors.tone(f))
                .unwrap_or_else(|| usual.clone()),
        }
    };
    let out: Vec<DiagramText> = paragraphs.map(read).collect();
    if out.iter().all(|t| t.text.trim().is_empty()) {
        return Vec::new();
    }
    out
}

/// Without the XML of an outline that Kata can write as well.
fn plain(mut geometry: Geometry) -> Geometry {
    if let Geometry::Custom(custom) = &mut geometry
        && custom.guides.is_empty()
    {
        custom.xml.clear();
        let usual = ["l", "t", "r", "b"].map(String::from);
        custom.text_rect = custom.text_rect.take().filter(|rect| *rect != usual);
    }
    geometry
}

fn read_shape(
    node: &Node<'_>,
    theme: &Theme,
    places: &BTreeMap<String, usize>,
    media: MediaOf<'_>,
) -> Option<DiagramShape> {
    let colors = Colors::new(theme);
    let properties = node.child("spPr")?;
    let xfrm = properties.child("xfrm")?;
    let style = node.child("style");
    let font = style.and_then(|s| s.child("fontRef"));
    let usual = font.and_then(|f| colors.tone(f));
    let usual = usual.unwrap_or_else(|| Tone::theme(ThemeColorSlot::Dark1));
    let turn = xfrm.int("rot").unwrap_or(0).rem_euclid(21_600_000) as i32;
    let body = node.child("txBody");
    let start = body
        .and_then(|b| b.child("bodyPr"))
        .and_then(|b| b.attr("anchor"));
    let text = body.map_or_else(Vec::new, |b| read_text(b, colors, &usual));
    let place = node.child("txXfrm");
    let room = place.and_then(frame_of);
    let text_turn = match place {
        Some(place) if !text.is_empty() => turn + place.int("rot").unwrap_or(0) as i32,
        _ => 0,
    };
    let frame = frame_of(xfrm)?;
    Some(DiagramShape {
        node: node.attr("modelId").and_then(|id| places.get(id)).copied(),
        frame,
        turn,
        flip: [xfrm.flag("flipH"), xfrm.flag("flipV")],
        geometry: read_geometry(properties).map_or_else(Geometry::default, plain),
        fill: read_fill(properties, colors, media, &Fill::None).unwrap_or_default(),
        line: read_line(properties.child("ln"), colors, None),
        room: room.filter(|r| *r != frame && !text.is_empty()),
        text,
        from_top: start == Some("t"),
        text_turn: text_turn.rem_euclid(21_600_000),
    })
}

/// Reads a diagram, or `None` if it has nothing Kata could show.
pub(crate) fn read(parts: &Parts<'_>, theme: &Theme) -> Option<Diagram> {
    let model = Node::parse(parts.data, "dataModel", &[])?;
    let points = read_points(&model, parts)?;
    let list = &model.child("ptLst")?.children;
    let about = list.iter().find(|p| p.attr("type") == Some("doc"))?;
    let about = about.child("prSet");
    let direction = about
        .and_then(|p| p.child("presLayoutVars"))
        .and_then(|v| v.child("dir"))
        .and_then(|d| d.attr("val"));
    let mut own = OwnDefinitions::default();
    let id = unique_id(parts.layout, "layoutDef");
    let layout = if let Some(layout) = id.and_then(|id| DiagramLayout::from_uri(&id)) {
        layout
    } else {
        own.layout = Some(parts.layout.to_string());
        nearest(parts.layout)
    };
    let id = unique_id(parts.colors, "colorsDef").and_then(|id| known(&id, "colors/"));
    let colors = id.and_then(|id| DiagramColors::from_id(&id));
    let colors = colors.unwrap_or_else(|| {
        own.colors = Some(parts.colors.to_string());
        DiagramColors::default()
    });
    let id = unique_id(parts.style, "styleDef").and_then(|id| known(&id, "quickstyle/simple"));
    let style = id.and_then(|id| id.parse::<u8>().ok()?.checked_sub(1));
    let style = style.filter(|n| *n < 5).unwrap_or_else(|| {
        own.style = Some(parts.style.to_string());
        0
    });
    let tree = parts
        .drawing
        .and_then(|xml| Node::parse(xml, "spTree", &[]));
    let shapes: Vec<DiagramShape> = tree.map_or_else(Vec::new, |tree| {
        let shapes = tree.children.iter().filter(|c| c.name == "sp");
        let shapes = shapes.filter_map(|s| read_shape(s, theme, &points.places, parts.drawn_media));
        shapes.take(MOST * 4).collect()
    });
    if points.nodes.is_empty() && shapes.is_empty() {
        return None;
    }
    Some(Diagram {
        nodes: points.nodes,
        layout,
        colors,
        style,
        reversed: direction == Some("rev"),
        drawn: (!shapes.is_empty()).then_some(DrawnDiagram {
            shapes,
            size: [0, 0],
        }),
        own,
        origin: None,
    })
}

// ---------------------------------------------------------------------------------------- writing

fn guid(kind: u8, n: usize) -> String {
    format!("{{4B415441-{kind:04X}-4000-8000-{n:012X}}}")
}

fn text_of(text: &str) -> String {
    if text.is_empty() {
        r#"<a:p><a:endParaRPr lang="en-US"/></a:p>"#.into()
    } else {
        let text = xml_escape(text);
        format!(r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>{text}</a:t></a:r></a:p>"#)
    }
}

/// The part with the entries. `drawing` is the relationship of the finished drawing.
pub(crate) fn write_data(diagram: &Diagram, drawing: &str, rid: MediaOf<'_>) -> String {
    let usual = |group: &str, name: &str| format!("{URN}{group}{name}");
    let own = |xml: &Option<String>, tag| xml.as_ref().and_then(|xml| unique_id(xml, tag));
    let layout = own(&diagram.own.layout, "layoutDef");
    let layout = layout.unwrap_or_else(|| diagram.layout.uri());
    let style = own(&diagram.own.style, "styleDef");
    let style =
        style.unwrap_or_else(|| usual("quickstyle/simple", &(diagram.style + 1).to_string()));
    let colors = own(&diagram.own.colors, "colorsDef");
    let colors = colors.unwrap_or_else(|| usual("colors/", &diagram.colors.id()));
    let family = match diagram.colors {
        DiagramColors::Dark(_) => "mainScheme".to_string(),
        DiagramColors::Colorful(_) => "colorful".to_string(),
        DiagramColors::Accent(n, _) => format!("accent{}", n + 1),
    };
    let mut points = String::new();
    let mut links = String::new();
    let doc = guid(1, 0);
    let direction = if diagram.reversed {
        r#"<dgm:presLayoutVars><dgm:dir val="rev"/></dgm:presLayoutVars>"#
    } else {
        ""
    };
    let _ = write!(
        points,
        concat!(
            r#"<dgm:pt modelId="{}" type="doc"><dgm:prSet loTypeId="{}" loCatId="{}" "#,
            r#"qsTypeId="{}" qsCatId="simple" csTypeId="{}" csCatId="{}">{}</dgm:prSet>"#,
            r#"<dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/>{}</dgm:t></dgm:pt>"#
        ),
        doc,
        xml_escape(&layout),
        diagram.layout.category(),
        xml_escape(&style),
        xml_escape(&colors),
        family,
        direction,
        text_of("")
    );
    let mut orders: BTreeMap<Option<usize>, usize> = BTreeMap::new();
    for (n, node) in diagram.nodes.iter().enumerate() {
        let parent = diagram.parent_of(n);
        let order = orders.entry(parent).or_default();
        let id = guid(2, n);
        let (link, there, next) = (guid(3, n), guid(4, n), guid(5, n));
        let kind = if node.assistant {
            r#" type="asst""#
        } else {
            ""
        };
        let holder = if node.text.is_empty() {
            r#"<dgm:prSet phldrT="[Text]" phldr="1"/>"#
        } else {
            "<dgm:prSet/>"
        };
        let _ = write!(
            points,
            concat!(
                r#"<dgm:pt modelId="{}"{}>{}<dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/>{}"#,
                r#"</dgm:t></dgm:pt>"#
            ),
            id,
            kind,
            holder,
            text_of(&node.text)
        );
        for (kind, id) in [("parTrans", &there), ("sibTrans", &next)] {
            let _ = write!(
                points,
                concat!(
                    r#"<dgm:pt modelId="{}" type="{}" cxnId="{}"><dgm:prSet/><dgm:spPr/>"#,
                    r#"<dgm:t><a:bodyPr/><a:lstStyle/>{}</dgm:t></dgm:pt>"#
                ),
                id,
                kind,
                link,
                text_of("")
            );
        }
        if let Some(rid) = node.picture.as_ref().and_then(|p| rid(&p.media_id)) {
            let _ = write!(
                points,
                concat!(
                    r#"<dgm:pt modelId="{}" type="pres"><dgm:prSet presAssocID="{}" "#,
                    r#"presName="image" presStyleCnt="0"/><dgm:spPr><a:blipFill>"#,
                    r#"<a:blip r:embed="{}"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>"#,
                    r#"</dgm:spPr></dgm:pt>"#
                ),
                guid(7, n),
                id,
                rid
            );
        }
        let from = parent.map_or_else(|| doc.clone(), |p| guid(2, p));
        let _ = write!(
            links,
            concat!(
                r#"<dgm:cxn modelId="{}" srcId="{}" destId="{}" srcOrd="{}" destOrd="0" "#,
                r#"parTransId="{}" sibTransId="{}"/>"#
            ),
            link, from, id, order, there, next
        );
        *order += 1;
    }
    format!(
        concat!(
            "{}\n<dgm:dataModel {}><dgm:ptLst>{}</dgm:ptLst><dgm:cxnLst>{}</dgm:cxnLst>",
            r#"<dgm:bg/><dgm:whole/><dgm:extLst><a:ext uri="{}">"#,
            r#"<dsp:dataModelExt xmlns:dsp="{}" relId="{}" "#,
            r#"minVer="http://schemas.openxmlformats.org/drawingml/2006/diagram"/></a:ext>"#,
            "</dgm:extLst></dgm:dataModel>"
        ),
        START,
        SPACES,
        points,
        links,
        DSP,
        DSP,
        xml_escape(drawing)
    )
}

fn write_text(shape: &DiagramShape, theme: &Theme, out: &mut String) {
    let first = shape.text.first().map_or(1_000, |t| t.size);
    // A hundredth of a point is 127 EMU.
    let pad = u64::from(first) * 127 * 15 / 100;
    let _ = write!(
        out,
        concat!(
            r#"<dsp:txBody><a:bodyPr spcFirstLastPara="0" vert="horz" wrap="square" "#,
            r#"lIns="{0}" tIns="{0}" rIns="{0}" bIns="{0}" numCol="1" spcCol="1270" "#,
            r#"anchor="{1}" anchorCtr="0"><a:noAutofit/></a:bodyPr><a:lstStyle/>"#
        ),
        pad,
        if shape.from_top { "t" } else { "ctr" }
    );
    for line in &shape.text {
        let left = shape.from_top || line.bullet > 0;
        let side = if left { "l" } else { "ctr" };
        let inwards = u64::from(line.size) * 127 * 9 / 10;
        let _ = write!(
            out,
            r#"<a:p><a:pPr marL="{}" lvl="{}" indent="{}" algn="{side}"><a:lnSpc><a:spcPct val="90000"/></a:lnSpc>"#,
            inwards * u64::from(line.bullet),
            line.bullet,
            if line.bullet > 0 {
                -(inwards as i64)
            } else {
                0
            }
        );
        out.push_str(if line.bullet > 0 {
            r#"<a:buChar char="&#8226;"/></a:pPr>"#
        } else {
            "<a:buNone/></a:pPr>"
        });
        let _ = write!(
            out,
            r#"<a:r><a:rPr lang="en-US" sz="{}"{} kern="1200"><a:solidFill>"#,
            line.size,
            if line.bold { r#" b="1""# } else { "" }
        );
        write_tone(&line.tone, theme, out);
        let _ = write!(
            out,
            "</a:solidFill></a:rPr><a:t>{}</a:t></a:r></a:p>",
            xml_escape(&line.text)
        );
    }
    out.push_str("</dsp:txBody>");
}

/// The finished drawing for a frame of this size in EMU.
pub(crate) fn write_drawing(
    diagram: &Diagram,
    theme: &Theme,
    size: [i64; 2],
    rid: MediaOf<'_>,
) -> String {
    let mut out = format!(
        concat!(
            "{}\n<dsp:drawing {} xmlns:dsp=\"{}\"><dsp:spTree><dsp:nvGrpSpPr>",
            r#"<dsp:cNvPr id="0" name=""/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/>"#
        ),
        START, SPACES, DSP
    );
    for (n, shape) in diagram.shapes(theme, size).iter().enumerate() {
        let id = shape.node.map_or_else(|| guid(6, n), |node| guid(2, node));
        let _ = write!(
            out,
            concat!(
                r#"<dsp:sp modelId="{}"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/>"#,
                "</dsp:nvSpPr><dsp:spPr><a:xfrm"
            ),
            id
        );
        if shape.turn != 0 {
            let _ = write!(out, r#" rot="{}""#, shape.turn);
        }
        for (flip, name) in shape.flip.iter().zip(["flipH", "flipV"]) {
            if *flip {
                let _ = write!(out, r#" {name}="1""#);
            }
        }
        let place = |[x, y, w, h]: [i64; 4]| {
            format!(r#"<a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/>"#)
        };
        let _ = write!(out, ">{}</a:xfrm>", place(shape.frame));
        write_geometry(&shape.geometry, &mut out);
        write_fill(&shape.fill, theme, rid, &mut out);
        write_line(shape.line.as_ref(), theme, "a:ln", &mut out);
        out.push_str(concat!(
            r#"</dsp:spPr><dsp:style><a:lnRef idx="0"><a:scrgbClr r="0" g="0" b="0"/></a:lnRef>"#,
            r#"<a:fillRef idx="0"><a:scrgbClr r="0" g="0" b="0"/></a:fillRef>"#,
            r#"<a:effectRef idx="0"><a:scrgbClr r="0" g="0" b="0"/></a:effectRef>"#,
            r#"<a:fontRef idx="minor"/></dsp:style>"#
        ));
        if !shape.text.is_empty() {
            write_text(shape, theme, &mut out);
            let room = place(shape.room.unwrap_or(shape.frame));
            let turn = match shape.text_turn - shape.turn {
                0 => String::new(),
                turn => format!(r#" rot="{turn}""#),
            };
            let _ = write!(out, "<dsp:txXfrm{turn}>{room}</dsp:txXfrm>");
        }
        out.push_str("</dsp:sp>");
    }
    out.push_str("</dsp:spTree></dsp:drawing>");
    out
}

/// Kinds of shapes, with the reference of their line, fill, effect and font in the theme.
const LABELS: [(&str, bool); 10] = [
    ("node0", true),
    ("node1", true),
    ("lnNode1", true),
    ("vennNode1", true),
    ("alignNode1", true),
    ("sibTrans2D1", true),
    ("parChTrans1D2", false),
    ("alignAccFollowNode1", false),
    ("bgShp", false),
    ("revTx", false),
];

pub(crate) fn write_style(diagram: &Diagram) -> String {
    if let Some(own) = &diagram.own.style {
        return own.clone();
    }
    let n = diagram.style + 1;
    let scene = concat!(
        r#"<dgm:scene3d><a:camera prst="orthographicFront"/>"#,
        r#"<a:lightRig rig="threePt" dir="t"/></dgm:scene3d>"#
    );
    let mut out = format!(
        concat!(
            "{}\n<dgm:styleDef {} uniqueId=\"{}quickstyle/simple{}\">",
            r#"<dgm:title val=""/><dgm:desc val=""/>"#,
            r#"<dgm:catLst><dgm:cat type="simple" pri="1010{}"/></dgm:catLst>{}"#
        ),
        START, SPACES, URN, n, n, scene
    );
    for (name, full) in LABELS {
        let (line, fill, effect) = match (n, full) {
            (_, false) => (1, 1, 0),
            (2, _) => (3, 1, 1),
            (3, _) => (1, 2, 1),
            (4, _) => (0, 3, 2),
            (5, _) => (0, 3, 3),
            _ => (2, 1, 0),
        };
        let font = if full && n != 3 {
            r#"<a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef>"#
        } else {
            r#"<a:fontRef idx="minor"/>"#
        };
        let black = r#"<a:scrgbClr r="0" g="0" b="0"/>"#;
        let _ = write!(
            out,
            concat!(
                r#"<dgm:styleLbl name="{}">{}<dgm:sp3d/><dgm:txPr/><dgm:style>"#,
                r#"<a:lnRef idx="{}">{}</a:lnRef><a:fillRef idx="{}">{}</a:fillRef>"#,
                r#"<a:effectRef idx="{}">{}</a:effectRef>{}</dgm:style></dgm:styleLbl>"#
            ),
            name, scene, line, black, fill, black, effect, black, font
        );
    }
    out.push_str("</dgm:styleDef>");
    out
}

pub(crate) fn write_colors(diagram: &Diagram, theme: &Theme) -> String {
    if let Some(own) = &diagram.own.colors {
        return own.clone();
    }
    let colors = diagram.colors;
    let kind = match colors {
        DiagramColors::Dark(_) => "mainScheme".to_string(),
        DiagramColors::Colorful(_) => "colorful".to_string(),
        DiagramColors::Accent(n, _) => format!("accent{}", n + 1),
    };
    let mut out = format!(
        concat!(
            "{}\n<dgm:colorsDef {} uniqueId=\"{}colors/{}\"><dgm:title val=\"\"/>",
            r#"<dgm:desc val=""/><dgm:catLst><dgm:cat type="{}" pri="11200"/></dgm:catLst>"#
        ),
        START,
        SPACES,
        URN,
        colors.id(),
        kind
    );
    let mut main = String::new();
    for n in 0..5 {
        let mut one = String::new();
        write_tone(&colors.tone(n, 5, theme), theme, &mut one);
        if !main.contains(&one) {
            main.push_str(&one);
        }
    }
    let (light, dark) = (r#"<a:schemeClr val="lt1"/>"#, r#"<a:schemeClr val="dk1"/>"#);
    let pale = main.replace(
        "/>",
        r#"><a:alpha val="90000"/><a:tint val="40000"/></a:schemeClr>"#,
    );
    // Only colours of the theme without changes can be made paler that simply.
    let pale = if main.contains("srgbClr") || main.contains("</") {
        main.clone()
    } else {
        pale
    };
    for (name, full) in LABELS {
        let (fill, line, text) = match (full, name) {
            _ if colors.is_outline() => (light, main.as_str(), dark),
            (true, _) => (main.as_str(), light, light),
            (_, "revTx") => ("", "", dark),
            (_, "parChTrans1D2") => (main.as_str(), main.as_str(), dark),
            _ => (pale.as_str(), pale.as_str(), dark),
        };
        let _ = write!(
            out,
            concat!(
                r#"<dgm:styleLbl name="{}"><dgm:fillClrLst meth="repeat">{}</dgm:fillClrLst>"#,
                r#"<dgm:linClrLst meth="repeat">{}</dgm:linClrLst><dgm:effectClrLst/>"#,
                r#"<dgm:txLinClrLst/><dgm:txFillClrLst meth="repeat">{}</dgm:txFillClrLst>"#,
                r#"<dgm:txEffectClrLst/></dgm:styleLbl>"#
            ),
            name, fill, line, text
        );
    }
    out.push_str("</dgm:colorsDef>");
    out
}

// ---------------------------------------------------------------------------------------- layouts

fn alg(kind: &str, params: &[(&str, &str)]) -> String {
    let mut out = format!(r#"<dgm:alg type="{kind}">"#);
    for (name, value) in params {
        let _ = write!(out, r#"<dgm:param type="{name}" val="{value}"/>"#);
    }
    out + "</dgm:alg>"
}

const NO_SHAPE: &str = r#"<dgm:shape r:blip=""><dgm:adjLst/></dgm:shape><dgm:presOf/>"#;
const SHRINK: &str =
    r#"<dgm:ruleLst><dgm:rule type="primFontSz" val="5" fact="NaN" max="NaN"/></dgm:ruleLst>"#;

/// A shape with the text of an entry; `whole` takes in everything below it.
fn text_node(name: &str, label: &str, shape: &str, whole: bool) -> String {
    let axis = if whole { "desOrSelf" } else { "self" };
    let margins = ["tMarg", "bMarg", "lMarg", "rMarg"]
        .map(|m| format!(r#"<dgm:constr type="{m}" refType="primFontSz" fact="0.3"/>"#));
    format!(
        concat!(
            r#"<dgm:layoutNode name="{}" styleLbl="{}"><dgm:varLst>"#,
            r#"<dgm:bulletEnabled val="1"/></dgm:varLst><dgm:alg type="tx"/>"#,
            r#"<dgm:shape type="{}" r:blip=""><dgm:adjLst/></dgm:shape>"#,
            r#"<dgm:presOf axis="{}" ptType="node"/><dgm:constrLst>{}</dgm:constrLst>{}"#,
            "</dgm:layoutNode>"
        ),
        name,
        label,
        shape,
        axis,
        margins.concat(),
        SHRINK
    )
}

fn constr(items: &[(&str, &str, &str, f64)]) -> String {
    let mut out = String::from("<dgm:constrLst>");
    for (kind, of, reference, fact) in items {
        let _ = write!(out, r#"<dgm:constr type="{kind}""#);
        if !of.is_empty() {
            let _ = write!(out, r#" for="ch" forName="{of}""#);
        }
        if let Some((kind, name)) = reference.split_once(' ') {
            let _ = write!(out, r#" refType="{kind}" refFor="ch" refForName="{name}""#);
        } else {
            let _ = write!(out, r#" refType="{reference}""#);
        }
        let _ = write!(out, r#" fact="{fact}"/>"#);
    }
    out + "</dgm:constrLst>"
}

fn for_each(name: &str, axis: &str, kind: &str, inside: &str) -> String {
    let once = if axis == "followSib" {
        r#" cnt="1""#
    } else {
        ""
    };
    format!(
        r#"<dgm:forEach name="{name}" axis="{axis}" ptType="{kind}"{once}>{inside}</dgm:forEach>"#
    )
}

fn space(name: &str) -> String {
    format!(r#"<dgm:layoutNode name="{name}"><dgm:alg type="sp"/>{NO_SHAPE}</dgm:layoutNode>"#)
}

/// Something between two entries: an arrow or a sign.
fn between(shape: &str, kind: &str) -> String {
    let algorithm = if kind == "conn" {
        alg("conn", &[("begPts", "auto"), ("endPts", "auto")])
    } else {
        alg(kind, &[])
    };
    format!(
        concat!(
            r#"<dgm:layoutNode name="sibTrans" styleLbl="sibTrans2D1">{}"#,
            r#"<dgm:shape type="{}" r:blip=""><dgm:adjLst/></dgm:shape>"#,
            r#"<dgm:presOf axis="self"/></dgm:layoutNode>"#
        ),
        algorithm, shape
    )
}

/// The way of laying out, in the terms of the file format.
fn layout_body(layout: DiagramLayout) -> String {
    use DiagramLayout as L;
    let nodes = |label: &str, shape: &str, more: &str| {
        let next = if more.is_empty() {
            String::new()
        } else {
            for_each("next", "followSib", "sibTrans", more)
        };
        for_each(
            "each",
            "ch",
            "node",
            &(text_node("node", label, shape, true) + &next),
        )
    };
    let snake = |side: f64| {
        alg(
            "snake",
            &[
                ("grDir", "tL"),
                ("flowDir", "row"),
                ("contDir", "sameDir"),
                ("off", "ctr"),
            ],
        ) + NO_SHAPE
            + &constr(&[
                ("w", "node", "w", 1.0),
                ("h", "node", "w node", side),
                ("w", "sibTrans", "w node", 0.1),
                ("sp", "", "w sibTrans", 1.0),
            ])
    };
    let line = |from: &str, items: &[(&str, &str, &str, f64)]| {
        alg("lin", &[("linDir", from)]) + NO_SHAPE + &constr(items)
    };
    match layout {
        L::BLOCK_LIST => snake(0.6) + &nodes("node1", "rect", &space("sibTrans")),
        L::MATRIX => snake(1.0) + &nodes("node1", "roundRect", &space("sibTrans")),
        L::PROCESS => {
            line(
                "fromL",
                &[
                    ("w", "node", "w", 1.0),
                    ("h", "node", "w node", 0.6),
                    ("w", "sibTrans", "w node", 0.4),
                    ("h", "sibTrans", "h node", 0.4),
                ],
            ) + &nodes("node1", "roundRect", &between("conn", "conn"))
        }
        L::DOWN_PROCESS => {
            line(
                "fromT",
                &[
                    ("w", "node", "w", 1.0),
                    ("h", "node", "h", 1.0),
                    ("h", "sibTrans", "h node", 0.5),
                    ("w", "sibTrans", "h node", 0.5),
                ],
            ) + &nodes("node1", "roundRect", &between("conn", "conn"))
        }
        L::ARROW_PROCESS => {
            line(
                "fromL",
                &[
                    ("w", "node", "w", 1.0),
                    ("h", "node", "h", 0.4),
                    ("w", "sibTrans", "w node", 0.1),
                ],
            ) + &nodes("node1", "roundRect", &space("sibTrans"))
        }
        L::CHEVRONS => {
            line(
                "fromL",
                &[
                    ("w", "node", "w", 1.0),
                    ("h", "node", "w node", 0.4),
                    ("w", "sibTrans", "w node", -0.1),
                ],
            ) + &nodes("node1", "chevron", &space("sibTrans"))
        }
        L::EQUATION => {
            line(
                "fromL",
                &[
                    ("w", "node", "w", 1.0),
                    ("h", "node", "w node", 1.0),
                    ("w", "sibTrans", "w node", 0.58),
                    ("h", "sibTrans", "w node", 0.58),
                ],
            ) + &nodes("node1", "ellipse", &between("mathPlus", "tx"))
        }
        L::BULLET_LIST | L::COLUMN_LIST | L::TARGET => {
            let below = r#"<dgm:layoutNode name="childText" styleLbl="revTx"><dgm:varLst><dgm:bulletEnabled val="1"/></dgm:varLst><dgm:alg type="tx"><dgm:param type="stBulletLvl" val="1"/><dgm:param type="txAnchorVert" val="t"/></dgm:alg><dgm:shape type="rect" r:blip=""><dgm:adjLst/></dgm:shape><dgm:presOf axis="des" ptType="node"/>"#;
            let below = format!("{below}{SHRINK}</dgm:layoutNode>");
            let head = text_node("parentText", "node1", "roundRect", false);
            if layout == L::COLUMN_LIST {
                let column = format!(
                    r#"<dgm:layoutNode name="column">{}{NO_SHAPE}{}{head}{below}</dgm:layoutNode>"#,
                    alg("lin", &[("linDir", "fromT")]),
                    constr(&[
                        ("w", "parentText", "w", 1.0),
                        ("h", "parentText", "h", 0.3),
                        ("w", "childText", "w", 1.0),
                        ("h", "childText", "h", 0.7),
                    ])
                );
                let next = for_each("next", "followSib", "sibTrans", &space("sibTrans"));
                line(
                    "fromL",
                    &[
                        ("w", "column", "w", 1.0),
                        ("h", "column", "h", 1.0),
                        ("w", "sibTrans", "w column", 0.14),
                    ],
                ) + &for_each("each", "ch", "node", &(column + &next))
            } else {
                line(
                    "fromT",
                    &[
                        ("w", "parentText", "w", 1.0),
                        ("h", "parentText", "primFontSz parentText", 0.52),
                        ("w", "childText", "w", 1.0),
                        ("h", "childText", "primFontSz parentText", 0.46),
                    ],
                ) + &for_each("each", "ch", "node", &(head + &below))
            }
        }
        L::CYCLE => {
            alg("cycle", &[("stAng", "0"), ("spanAng", "360")])
                + NO_SHAPE
                + &constr(&[
                    ("w", "node", "w", 1.0),
                    ("h", "node", "w node", 1.0),
                    ("w", "sibTrans", "w node", 0.35),
                    ("sibSp", "", "w node", 0.45),
                ])
                + &nodes("node1", "ellipse", &between("conn", "conn"))
        }
        L::VENN => {
            alg("cycle", &[("stAng", "0"), ("spanAng", "360")])
                + NO_SHAPE
                + &constr(&[
                    ("w", "node", "w", 1.0),
                    ("h", "node", "w node", 1.0),
                    ("sibSp", "", "w node", -0.4),
                ])
                + &nodes("vennNode1", "ellipse", "")
        }
        L::RADIAL => {
            let outer = for_each(
                "outer",
                "ch",
                "node",
                &text_node("node", "node1", "ellipse", true),
            );
            alg(
                "cycle",
                &[("stAng", "0"), ("spanAng", "360"), ("ctrShpMap", "fNode")],
            ) + NO_SHAPE
                + &constr(&[
                    ("w", "centerShape", "w", 1.0),
                    ("h", "centerShape", "w centerShape", 1.0),
                    ("w", "node", "w centerShape", 1.0),
                    ("h", "node", "w centerShape", 1.0),
                    ("sp", "", "w centerShape", 0.3),
                    ("sibSp", "", "w centerShape", 0.1),
                ])
                + &for_each(
                    "each",
                    "ch",
                    "node",
                    &(text_node("centerShape", "node0", "ellipse", false) + &outer),
                )
        }
        L::ORG_CHART | L::HIERARCHY | L::SIDE_HIERARCHY => tree_body(layout),
        L::PYRAMID | L::INVERTED_PYRAMID => {
            let from = if layout == L::PYRAMID {
                "fromT"
            } else {
                "fromB"
            };
            alg("pyra", &[("linDir", from), ("txDir", "fromT")])
                + NO_SHAPE
                + &nodes("node1", "trapezoid", "")
        }
        _ => plain_body(layout),
    }
}

/// The flow of a layout with one shape for each entry, and a place for a picture if it has one.
/// Programs that know the layout by its name use their own, finer description.
fn plain_body(layout: DiagramLayout) -> String {
    let flow = match layout.flow() {
        DiagramFlow::Tree => return tree_body(layout),
        DiagramFlow::Rows => alg(
            "snake",
            &[
                ("grDir", "tL"),
                ("flowDir", "row"),
                ("contDir", "sameDir"),
                ("off", "ctr"),
            ],
        ),
        DiagramFlow::Across => alg("lin", &[("linDir", "fromL")]),
        DiagramFlow::Down => alg("lin", &[("linDir", "fromT")]),
        DiagramFlow::Round => alg("cycle", &[("stAng", "0"), ("spanAng", "360")]),
    };
    let shape = layout.main_shape();
    let (name, node) = if layout.has_pictures() {
        let image = format!(
            concat!(
                r#"<dgm:layoutNode name="image" styleLbl="node1"><dgm:alg type="sp"/>"#,
                r#"<dgm:shape type="{}" r:blip="" blipPhldr="1"><dgm:adjLst/></dgm:shape>"#,
                r#"<dgm:presOf/></dgm:layoutNode>"#
            ),
            layout.picture_shape()
        );
        let node = format!(
            r#"<dgm:layoutNode name="both">{}{NO_SHAPE}{}{image}{}</dgm:layoutNode>"#,
            alg("composite", &[]),
            constr(&[
                ("w", "image", "w", 1.0),
                ("h", "image", "h", 0.7),
                ("w", "node", "w", 1.0),
                ("h", "node", "h", 0.3),
                ("t", "node", "h", 0.7),
            ]),
            text_node("node", "node1", shape, true)
        );
        ("both", node)
    } else {
        ("node", text_node("node", "node1", shape, true))
    };
    let next = for_each("next", "followSib", "sibTrans", &space("sibTrans"));
    let same = format!("w {name}");
    flow + NO_SHAPE
        + &constr(&[
            ("w", name, "w", 1.0),
            ("h", name, &same, 0.7),
            ("w", "sibTrans", &same, 0.1),
            ("h", "sibTrans", &same, 0.1),
        ])
        + &for_each("each", "ch", "node", &(node + &next))
}

fn tree_body(layout: DiagramLayout) -> String {
    let side = layout == DiagramLayout::SIDE_HIERARCHY;
    let (down, across) = if side {
        ("fromL", "fromT")
    } else {
        ("fromT", "fromL")
    };
    let line = format!(
        concat!(
            r#"<dgm:layoutNode name="line" styleLbl="parChTrans1D2">{}"#,
            r#"<dgm:shape type="conn" r:blip=""><dgm:adjLst/></dgm:shape>"#,
            r#"<dgm:presOf axis="self"/></dgm:layoutNode>"#
        ),
        alg(
            "conn",
            &[
                ("dim", "1D"),
                ("connRout", "bend"),
                ("begPts", if side { "midR" } else { "bCtr" }),
                ("endPts", if side { "midL" } else { "tCtr" }),
                ("endSty", "noArr"),
            ]
        )
    );
    let again = concat!(r#"<dgm:forEach name="deeper" ref="branch"/>"#, "");
    let children = format!(
        r#"<dgm:layoutNode name="children">{}{NO_SHAPE}{again}</dgm:layoutNode>"#,
        alg("hierChild", &[("linDir", across), ("chAlign", "l")])
    );
    let root = format!(
        r#"<dgm:layoutNode name="branchRoot">{}{NO_SHAPE}{}{}{}</dgm:layoutNode>"#,
        alg("hierRoot", &[]),
        constr(&[("primFontSz", "box", "w", 65.0)])
            .replace(r#" refType="w" fact="65""#, r#" val="65""#),
        text_node("box", "node1", "rect", false),
        children
    );
    let lines = for_each("lines", "precedSib", "parTrans", &line).replace(
        r#"axis="precedSib" ptType="parTrans""#,
        r#"axis="precedSib" ptType="parTrans" st="-1" cnt="1""#,
    );
    let _ = down;
    alg("hierChild", &[("linDir", across), ("chAlign", "l")])
        + NO_SHAPE
        + &format!(
            concat!(
                r#"<dgm:constrLst><dgm:constr type="w" for="des" forName="box" refType="w"/>"#,
                r#"<dgm:constr type="h" for="des" forName="box" refType="w" refFor="des" "#,
                r#"refForName="box" fact="0.5"/><dgm:constr type="sibSp" refType="w" refFor="des" "#,
                r#"refForName="box" fact="0.2"/><dgm:constr type="sibSp" for="des" "#,
                r#"forName="children" refType="w" refFor="des" refForName="box" fact="0.2"/>"#,
                r#"<dgm:constr type="sp" for="des" forName="branchRoot" refType="w" refFor="des" "#,
                r#"refForName="box" fact="0.25"/></dgm:constrLst>{}"#
            ),
            for_each("branch", "ch", "node asst", &(lines + &root))
                .replace(r#"axis="ch" ptType="node asst""#, r#"axis="ch""#)
        )
}

pub(crate) fn write_layout(diagram: &Diagram) -> String {
    if let Some(own) = &diagram.own.layout {
        return own.clone();
    }
    let layout = diagram.layout;
    let data = r#" useDef="1"><dgm:dataModel><dgm:ptLst/><dgm:bg/><dgm:whole/></dgm:dataModel>"#;
    format!(
        concat!(
            "{}\n<dgm:layoutDef {} uniqueId=\"{}\"><dgm:title val=\"{}\"/>",
            r#"<dgm:desc val=""/><dgm:catLst><dgm:cat type="{}" pri="400"/></dgm:catLst>"#,
            "<dgm:sampData{}</dgm:sampData><dgm:styleData{}</dgm:styleData>",
            "<dgm:clrData{}</dgm:clrData>",
            r#"<dgm:layoutNode name="diagram"><dgm:varLst><dgm:dir/>"#,
            r#"<dgm:resizeHandles val="exact"/></dgm:varLst>{}</dgm:layoutNode></dgm:layoutDef>"#
        ),
        START,
        SPACES,
        layout.uri(),
        layout.name(),
        layout.category(),
        data,
        data,
        data,
        layout_body(layout)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [i64; 2] = [5_486_400, 3_200_400];

    fn rid(media_id: &str) -> Option<String> {
        (media_id == "one.png").then(|| "rId1".to_string())
    }

    fn media(rid: &str) -> Option<String> {
        (rid == "rId1").then(|| "one.png".to_string())
    }

    #[test]
    fn every_layout_is_read_back_as_it_was() {
        let theme = Theme::default();
        for layout in DiagramLayout::all() {
            let name = layout.name();
            let mut diagram = Diagram::sample(layout);
            for (n, node) in diagram.nodes.iter_mut().enumerate().skip(1) {
                node.text = format!("Entry <{n}> & more");
            }
            if let Some(node) = diagram.nodes.last_mut() {
                node.picture = Some(DiagramPicture {
                    media_id: "one.png".into(),
                    size: [640, 480],
                });
            }
            diagram.style = 1;
            diagram.reversed = layout == DiagramLayout::PROCESS;
            diagram.colors = DiagramColors::Colorful(2);
            let data = write_data(&diagram, "rId9", &rid);
            assert_eq!(drawing_rid(&data), Some("rId9"));
            let (layout, style) = (write_layout(&diagram), write_style(&diagram));
            let colors = write_colors(&diagram, &theme);
            let drawing = write_drawing(&diagram, &theme, SIZE, &rid);
            let parts = Parts {
                data: &data,
                layout: &layout,
                style: &style,
                colors: &colors,
                drawing: Some(&drawing),
                media: &media,
                drawn_media: &media,
                size: &|_| Some([640, 480]),
            };
            let mut again = read(&parts, &theme).expect("a diagram");
            let drawn = again.drawn.clone().map(|d| d.shapes);
            let wanted = diagram.shapes(&theme, SIZE);
            for (a, b) in drawn.iter().flatten().zip(&wanted) {
                assert_eq!(a, b, "{name}");
            }
            assert_eq!(drawn.map(|d| d.len()), Some(wanted.len()));
            again.settle(&theme, SIZE);
            assert_eq!(again, diagram, "{name}");
        }
    }

    #[test]
    fn foreign_definitions_are_kept() {
        let theme = Theme::default();
        let diagram = Diagram::sample(DiagramLayout::CYCLE);
        let layout = write_layout(&diagram).replace("layout/cycle2", "layout/unheardOf");
        let (data, style) = (write_data(&diagram, "x", &rid), write_style(&diagram));
        let colors = write_colors(&diagram, &theme);
        let parts = Parts {
            data: &data,
            layout: &layout,
            style: &style,
            colors: &colors,
            drawing: None,
            media: &media,
            drawn_media: &media,
            size: &|_| None,
        };
        let again = read(&parts, &theme).expect("a diagram");
        assert_eq!(again.layout, DiagramLayout::CYCLE, "the nearest");
        assert_eq!(write_layout(&again), layout);
        assert!(write_data(&again, "x", &rid).contains("layout/unheardOf"));
    }
}
