//! `DrawingML` pictures and text boxes: `wp:inline`, `wp:anchor`, `pic:pic` and `wps:wsp`.
//!
//! Reading is deliberately conservative. [`parse_drawing`] returns `None` for anything Kata cannot
//! represent (charts, `SmartArt`, groups, linked pictures, plain shapes) so the caller can keep the
//! original XML verbatim instead of saving a lossy approximation.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use kata_model::{
    AnchorRelH, AnchorRelV, BorderSpec, BorderStyle, ColorValue, Document, FloatContent,
    FloatingObject, ImageCrop, ObjectTransform, WrapMode,
};
use kata_primitives::{Color, EighthPt, Emu, NodeId, Twip};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::reader::{attr_val, local_name, parse_theme_color_slot};
use crate::writer::xml_escape;

/// Namespace declarations for `w:document`. Verbatim-preserved fragments may use any of these
/// prefixes, and an undeclared prefix makes Word reject the whole file.
pub(crate) const DRAWING_NAMESPACES: &str = concat!(
    r#" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing""#,
    r#" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#,
    r#" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture""#,
    r#" xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart""#,
    r#" xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram""#,
    r#" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006""#,
    r#" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape""#,
    r#" xmlns:wpg="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup""#,
    r#" xmlns:wpc="http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas""#,
    r#" xmlns:wpi="http://schemas.microsoft.com/office/word/2010/wordprocessingInk""#,
    r#" xmlns:wp14="http://schemas.microsoft.com/office/word/2010/wordprocessingDrawing""#,
    r#" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml""#,
    r#" xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml""#,
    r#" xmlns:v="urn:schemas-microsoft-com:vml""#,
    r#" xmlns:o="urn:schemas-microsoft-com:office:office""#,
    r#" xmlns:w10="urn:schemas-microsoft-com:office:word""#,
    r#" mc:Ignorable="w14 w15 wp14""#,
);

const PICTURE_URI: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const SHAPE_URI: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape";
const DEFAULT_GEOMETRY: &str = r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#;
const IMAGE_REL_SUFFIX: &str = "/image";

/// Largest picture side accepted from a file (200 inches), keeping later twip arithmetic in range.
const MAX_EXTENT: i64 = Emu::PER_INCH * 200;

/// Relationship ids and counters shared by everything written into `word/document.xml`.
pub(crate) struct WriteCtx {
    pub link_rids: BTreeMap<(NodeId, u32), String>,
    pub media: MediaParts,
    next_drawing_id: Cell<u32>,
    paragraph_lead: RefCell<Option<String>>,
}

impl WriteCtx {
    pub fn new(link_rids: BTreeMap<(NodeId, u32), String>, media: MediaParts) -> Self {
        Self {
            link_rids,
            media,
            next_drawing_id: Cell::new(1),
            paragraph_lead: RefCell::new(None),
        }
    }

    /// Context for the header, footer and note parts, which have relationships of their own.
    pub fn for_stories(&self, media: MediaParts) -> Self {
        Self {
            next_drawing_id: Cell::new(500_000),
            ..Self::new(self.link_rids.clone(), media)
        }
    }

    /// Runs to put in front of the next paragraph's content: a note mark or watermark.
    pub fn set_paragraph_lead(&self, xml: String) {
        self.paragraph_lead.replace(Some(xml));
    }

    pub fn take_paragraph_lead(&self) -> Option<String> {
        self.paragraph_lead.take()
    }

    /// `wp:docPr/@id` must be unique within the document.
    fn drawing_id(&self) -> u32 {
        let id = self.next_drawing_id.get();
        self.next_drawing_id.set(id + 1);
        id
    }
}

/// Where each `Document::media` entry lives inside the package.
#[derive(Default)]
pub(crate) struct MediaParts {
    /// `media_id -> file name below word/media/`.
    pub part_names: BTreeMap<String, String>,
    /// `media_id -> relationship id`.
    rids: BTreeMap<String, String>,
    /// Relationships that do not exist in the preserved set yet: `(rId, target)`.
    pub new_rels: Vec<(String, String)>,
}

impl MediaParts {
    /// `reuse` keeps the ids that the original `document.xml.rels` gave its pictures.
    pub fn assign(doc: &Document, reuse: bool, mut alloc_rid: impl FnMut() -> String) -> Self {
        let mut parts = Self::default();
        let mut taken: BTreeSet<String> = doc.media.keys().cloned().collect();
        for (media_id, bytes) in &doc.media {
            let name = if extension(media_id).is_some() {
                media_id.clone()
            } else {
                let ext = sniff_extension(bytes);
                let mut candidate = format!("{media_id}.{ext}");
                let mut n = 2;
                while !taken.insert(candidate.clone()) {
                    candidate = format!("{media_id}_{n}.{ext}");
                    n += 1;
                }
                candidate
            };
            let target = format!("media/{name}");
            let rid = doc
                .passthrough
                .extra_document_rels
                .iter()
                .find(|r| {
                    reuse
                        && r.rel_type.ends_with(IMAGE_REL_SUFFIX)
                        && r.target_mode.is_none()
                        && media_name(&r.target) == Some(name.as_str())
                })
                .map_or_else(
                    || {
                        let rid = alloc_rid();
                        parts.new_rels.push((rid.clone(), target));
                        rid
                    },
                    |r| r.id.clone(),
                );
            parts.rids.insert(media_id.clone(), rid);
            parts.part_names.insert(media_id.clone(), name);
        }
        parts
    }

    /// Lower-cased file extensions in use, for `[Content_Types].xml`.
    pub fn extensions(&self) -> BTreeSet<String> {
        self.part_names
            .values()
            .filter_map(|n| extension(n))
            .collect()
    }
}

/// File name below `word/media/` for a relationship target, if it points there.
pub(crate) fn media_name(target: &str) -> Option<&str> {
    target
        .strip_prefix("media/")
        .or_else(|| target.strip_prefix("/word/media/"))
}

fn extension(name: &str) -> Option<String> {
    let (stem, ext) = name.rsplit_once('.')?;
    let valid = !stem.is_empty()
        && (1..=5).contains(&ext.len())
        && ext.bytes().all(|b| b.is_ascii_alphanumeric());
    valid.then(|| ext.to_ascii_lowercase())
}

fn sniff_extension(bytes: &[u8]) -> &'static str {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xFF, 0xD8, 0xFF, ..] => "jpeg",
        [b'G', b'I', b'F', b'8', ..] => "gif",
        [b'B', b'M', ..] => "bmp",
        [b'I', b'I', 0x2A, 0, ..] | [b'M', b'M', 0, 0x2A, ..] => "tiff",
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => "webp",
        _ => "dat",
    }
}

pub(crate) fn content_type_for_extension(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" | "jpe" | "jfif" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "emf" => "image/x-emf",
        "wmf" => "image/x-wmf",
        _ => "application/octet-stream",
    }
}

// ---------------------------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------------------------

/// A picture as stored in the document, independent of whether it is inline or floating.
#[derive(Copy, Clone)]
pub(crate) struct Picture<'a> {
    pub media_id: &'a str,
    pub crop: ImageCrop,
    pub alt: &'a str,
    pub transform: ObjectTransform,
    /// Original `pic:spPr` children after `a:xfrm` (geometry, border, effects).
    pub shape_xml: Option<&'a str>,
}

fn write_extent(cx: i64, cy: i64, transform: ObjectTransform, out: &mut String) {
    // `wp:extent` is the unrotated size; `wp:effectExtent` reserves what rotation adds around it.
    let (bw, bh) = transform.bounds(Emu(cx).to_twip(), Emu(cy).to_twip());
    let pad_x = ((Emu::from_twip(bw).0 - cx) / 2).max(0);
    let pad_y = ((Emu::from_twip(bh).0 - cy) / 2).max(0);
    let (pad_x, pad_y) = if transform.rotation == 0 {
        (0, 0)
    } else {
        (pad_x, pad_y)
    };
    let _ = write!(
        out,
        r#"<wp:extent cx="{cx}" cy="{cy}"/><wp:effectExtent l="{pad_x}" t="{pad_y}" r="{pad_x}" b="{pad_y}"/>"#
    );
}

fn write_xfrm(cx: i64, cy: i64, transform: ObjectTransform, out: &mut String) {
    out.push_str("<a:xfrm");
    if transform.rotation != 0 {
        let _ = write!(out, r#" rot="{}""#, transform.rotation);
    }
    if transform.flip_h {
        out.push_str(r#" flipH="1""#);
    }
    if transform.flip_v {
        out.push_str(r#" flipV="1""#);
    }
    let _ = write!(
        out,
        r#"><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>"#
    );
}

fn write_picture_graphic(rid: &str, pic: Picture<'_>, id: u32, cx: i64, cy: i64, out: &mut String) {
    let _ = write!(
        out,
        concat!(
            r#"<wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></wp:cNvGraphicFramePr>"#,
            r#"<a:graphic><a:graphicData uri="{uri}"><pic:pic><pic:nvPicPr>"#,
            r#"<pic:cNvPr id="{id}" name="Picture {id}" descr="{alt}"/><pic:cNvPicPr/></pic:nvPicPr>"#,
            r#"<pic:blipFill><a:blip r:embed="{rid}"/>"#
        ),
        uri = PICTURE_URI,
        id = id,
        alt = xml_escape(pic.alt),
        rid = xml_escape(rid),
    );
    if pic.crop != ImageCrop::default() {
        // `a:srcRect` counts thousandths of a percent.
        let _ = write!(
            out,
            r#"<a:srcRect l="{}" t="{}" r="{}" b="{}"/>"#,
            u32::from(pic.crop.left_permille) * 100,
            u32::from(pic.crop.top_permille) * 100,
            u32::from(pic.crop.right_permille) * 100,
            u32::from(pic.crop.bottom_permille) * 100,
        );
    }
    out.push_str("<a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr>");
    write_xfrm(cx, cy, pic.transform, out);
    out.push_str(pic.shape_xml.unwrap_or(DEFAULT_GEOMETRY));
    out.push_str("</pic:spPr></pic:pic></a:graphicData></a:graphic>");
}

pub(crate) fn write_inline_picture(
    ctx: &WriteCtx,
    pic: Picture<'_>,
    width: Emu,
    height: Emu,
    out: &mut String,
) {
    let Some(rid) = ctx.media.rids.get(pic.media_id) else {
        return;
    };
    let id = ctx.drawing_id();
    let (cx, cy) = (width.0.max(1), height.0.max(1));
    out.push_str(r#"<w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0">"#);
    write_extent(cx, cy, pic.transform, out);
    let _ = write!(
        out,
        r#"<wp:docPr id="{id}" name="Picture {id}" descr="{}"/>"#,
        xml_escape(pic.alt)
    );
    write_picture_graphic(rid, pic, id, cx, cy, out);
    out.push_str("</wp:inline></w:drawing>");
}

/// Writes one floating object as a run. `write_blocks` serializes text box content.
pub(crate) fn write_float(
    ctx: &WriteCtx,
    doc: &Document,
    fl: &FloatingObject,
    write_blocks: impl FnOnce(&mut String),
    out: &mut String,
) {
    let cx = Emu::from_twip(fl.width).0.max(1);
    let cy = Emu::from_twip(fl.height).0.max(1);
    match &fl.content {
        FloatContent::Image {
            media_id,
            crop,
            alt,
            transform,
        } => {
            let Some(rid) = ctx.media.rids.get(media_id) else {
                return;
            };
            let id = ctx.drawing_id();
            out.push_str("<w:r><w:drawing>");
            write_anchor_start(fl, cx, cy, *transform, out);
            let _ = write!(
                out,
                r#"<wp:docPr id="{id}" name="Picture {id}" descr="{}"/>"#,
                xml_escape(alt)
            );
            let pic = Picture {
                media_id,
                crop: *crop,
                alt,
                transform: *transform,
                shape_xml: None,
            };
            write_picture_graphic(rid, pic, id, cx, cy, out);
            out.push_str("</wp:anchor></w:drawing></w:r>");
        }
        FloatContent::TextBox {
            rotation_deg,
            fill,
            border,
            ..
        } => {
            let transform = ObjectTransform::default().with_degrees(f64::from(*rotation_deg));
            let id = ctx.drawing_id();
            out.push_str(r#"<w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing>"#);
            write_anchor_start(fl, cx, cy, transform, out);
            let _ = write!(
                out,
                concat!(
                    r#"<wp:docPr id="{id}" name="Text Box {id}"/><wp:cNvGraphicFramePr/>"#,
                    r#"<a:graphic><a:graphicData uri="{uri}"><wps:wsp><wps:cNvSpPr txBox="1"/><wps:spPr>"#
                ),
                id = id,
                uri = SHAPE_URI
            );
            write_xfrm(cx, cy, transform, out);
            out.push_str(DEFAULT_GEOMETRY);
            match fill {
                Some(c) => write_solid_fill(c.resolve(&doc.theme, Color::WHITE), out),
                None => out.push_str("<a:noFill/>"),
            }
            match border {
                Some(b) if b.style != BorderStyle::None => {
                    let w = i64::from(b.width.0) * Emu::PER_PT / 8;
                    let _ = write!(out, r#"<a:ln w="{w}">"#);
                    write_solid_fill(b.color.resolve(&doc.theme, Color::BLACK), out);
                    match b.style {
                        BorderStyle::Dashed => out.push_str(r#"<a:prstDash val="dash"/>"#),
                        BorderStyle::Dotted => out.push_str(r#"<a:prstDash val="sysDot"/>"#),
                        _ => {}
                    }
                    out.push_str("</a:ln>");
                }
                _ => out.push_str("<a:ln><a:noFill/></a:ln>"),
            }
            out.push_str("</wps:spPr><wps:txbx><w:txbxContent>");
            write_blocks(out);
            out.push_str(concat!(
                "</w:txbxContent></wps:txbx>",
                r#"<wps:bodyPr rot="0" vert="horz" wrap="square" lIns="45720" tIns="45720" rIns="45720" bIns="45720" anchor="t"/>"#,
                "</wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></mc:Choice></mc:AlternateContent></w:r>"
            ));
        }
    }
}

fn write_solid_fill(color: Color, out: &mut String) {
    let _ = write!(
        out,
        r#"<a:solidFill><a:srgbClr val="{}"/></a:solidFill>"#,
        color.to_hex_rgb()
    );
}

fn write_anchor_start(
    fl: &FloatingObject,
    cx: i64,
    cy: i64,
    transform: ObjectTransform,
    out: &mut String,
) {
    let rel_h = match fl.rel_h {
        AnchorRelH::Page => "page",
        AnchorRelH::Margin => "margin",
        AnchorRelH::Column => "column",
    };
    let rel_v = match fl.rel_v {
        AnchorRelV::Page => "page",
        AnchorRelV::Margin => "margin",
        AnchorRelV::Paragraph => "paragraph",
    };
    let _ = write!(
        out,
        concat!(
            r#"<wp:anchor distT="0" distB="0" distL="114300" distR="114300" simplePos="0" "#,
            r#"relativeHeight="{z}" behindDoc="{behind}" locked="0" layoutInCell="1" allowOverlap="1">"#,
            r#"<wp:simplePos x="0" y="0"/>"#,
            r#"<wp:positionH relativeFrom="{rel_h}"><wp:posOffset>{x}</wp:posOffset></wp:positionH>"#,
            r#"<wp:positionV relativeFrom="{rel_v}"><wp:posOffset>{y}</wp:posOffset></wp:positionV>"#
        ),
        z = fl.id,
        behind = u8::from(fl.wrap_mode == WrapMode::BehindText),
        rel_h = rel_h,
        rel_v = rel_v,
        x = Emu::from_twip(fl.x_offset).0,
        y = Emu::from_twip(fl.y_offset).0,
    );
    write_extent(cx, cy, transform, out);
    out.push_str(match fl.wrap_mode {
        WrapMode::Square => r#"<wp:wrapSquare wrapText="bothSides"/>"#,
        WrapMode::Tight => concat!(
            r#"<wp:wrapTight wrapText="bothSides"><wp:wrapPolygon edited="0"><wp:start x="0" y="0"/>"#,
            r#"<wp:lineTo x="0" y="21600"/><wp:lineTo x="21600" y="21600"/><wp:lineTo x="21600" y="0"/>"#,
            r#"<wp:lineTo x="0" y="0"/></wp:wrapPolygon></wp:wrapTight>"#
        ),
        WrapMode::TopAndBottom => "<wp:wrapTopAndBottom/>",
        WrapMode::BehindText | WrapMode::InFrontOfText => "<wp:wrapNone/>",
    });
}

// ---------------------------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------------------------

/// Alignment keyword used instead of an explicit offset (`wp:align`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum AnchorAlign {
    Start,
    Center,
    End,
}

#[derive(Debug)]
pub(crate) struct ParsedAnchor {
    pub x_offset: Twip,
    pub y_offset: Twip,
    pub rel_h: AnchorRelH,
    pub rel_v: AnchorRelV,
    pub align_h: Option<AnchorAlign>,
    pub align_v: Option<AnchorAlign>,
    pub wrap_mode: WrapMode,
}

#[derive(Debug)]
pub(crate) enum ParsedContent {
    Picture {
        rid: String,
        crop: ImageCrop,
        shape_xml: Option<String>,
    },
    TextBox {
        content_xml: String,
        fill: Option<ColorValue>,
        border: Option<BorderSpec>,
    },
}

#[derive(Debug)]
pub(crate) struct ParsedDrawing {
    pub width: Emu,
    pub height: Emu,
    pub transform: ObjectTransform,
    pub alt: String,
    /// `None` for `wp:inline`.
    pub anchor: Option<ParsedAnchor>,
    pub content: ParsedContent,
}

#[derive(Default)]
struct DrawingState {
    inline: bool,
    anchored: bool,
    behind: bool,
    wrap: Option<WrapMode>,
    graphic_uri: String,
    extent: Option<(i64, i64)>,
    shape_ext: Option<(i64, i64)>,
    transform: ObjectTransform,
    alt: String,
    rel_h: AnchorRelH,
    rel_v: AnchorRelV,
    offset_h: i64,
    offset_v: i64,
    align_h: Option<AnchorAlign>,
    align_v: Option<AnchorAlign>,
    rid: Option<String>,
    crop: ImageCrop,
    shape_xml: Option<String>,
    text_box: Option<String>,
    fill: Option<ColorValue>,
    line_color: Option<ColorValue>,
    line_width: Option<i64>,
    line_dash: Option<BorderStyle>,
    unsupported: bool,
}

/// Parses the first `w:drawing` found in `xml` (a bare `w:drawing` or an `mc:AlternateContent`).
pub(crate) fn parse_drawing(xml: &str) -> Option<ParsedDrawing> {
    let mut reader = Reader::from_reader(xml.as_bytes());
    reader.config_mut().trim_text(false);
    let mut st = DrawingState::default();
    let mut path: Vec<String> = Vec::new();
    let mut in_drawing = false;

    loop {
        match reader.read_event().ok()? {
            Event::Start(e) => {
                let name = local_name(e.name().as_ref());
                if name == "drawing" {
                    in_drawing = true;
                    continue;
                }
                if !in_drawing {
                    continue;
                }
                st.visit(&name, &e, &path);
                match name.as_str() {
                    "txbxContent" => {
                        let end = e.to_end().into_owned();
                        let span = reader.read_to_end(end.name()).ok()?;
                        st.text_box = Some(slice(xml, span.start as usize, span.end as usize)?);
                    }
                    "spPr" => {
                        // Remember everything after the transform so borders and effects survive.
                        let mut probe = reader.clone();
                        let end = e.to_end().into_owned();
                        let span = probe.read_to_end(end.name()).ok()?;
                        let inner = slice(xml, span.start as usize, span.end as usize)?;
                        st.shape_xml = after_xfrm(&inner);
                        path.push(name);
                    }
                    _ => path.push(name),
                }
            }
            Event::Empty(e) if in_drawing => {
                let name = local_name(e.name().as_ref());
                st.visit(&name, &e, &path);
            }
            Event::Text(t) if in_drawing => {
                let text: &str = t.as_ref();
                st.text(text.trim(), &path);
            }
            Event::End(e) if in_drawing => {
                if local_name(e.name().as_ref()) == "drawing" {
                    break;
                }
                path.pop();
            }
            Event::Eof => return None,
            _ => {}
        }
    }
    st.finish()
}

fn slice(xml: &str, start: usize, end: usize) -> Option<String> {
    xml.get(start..end).map(str::to_string)
}

/// Returns the `spPr` children that follow `a:xfrm`, or `None` when there are none.
fn after_xfrm(inner: &str) -> Option<String> {
    let rest = if let Some(pos) = inner.find("</a:xfrm>") {
        &inner[pos + "</a:xfrm>".len()..]
    } else {
        inner
    };
    let rest = rest.trim();
    (rest.starts_with("<a:") && !rest.starts_with("<a:xfrm") && rest != DEFAULT_GEOMETRY)
        .then(|| rest.to_string())
}

fn parse_color(kind: &str, e: &BytesStart<'_>) -> Option<ColorValue> {
    let val = attr_val(e, "val")?;
    let theme = |slot| {
        Some(ColorValue::Theme {
            slot,
            tint: None,
            shade: None,
        })
    };
    match (kind, val.as_str()) {
        ("srgbClr", hex) => Color::from_hex(hex).map(ColorValue::Rgb),
        ("sysClr", _) => attr_val(e, "lastClr")
            .and_then(|v| Color::from_hex(&v))
            .map(ColorValue::Rgb),
        ("prstClr", "black") => Some(ColorValue::Rgb(Color::BLACK)),
        ("prstClr", "white") => Some(ColorValue::Rgb(Color::WHITE)),
        ("schemeClr", "bg1") => theme(parse_theme_color_slot("background1")?),
        ("schemeClr", "tx1") => theme(parse_theme_color_slot("text1")?),
        ("schemeClr", "bg2") => theme(parse_theme_color_slot("background2")?),
        ("schemeClr", "tx2") => theme(parse_theme_color_slot("text2")?),
        ("schemeClr", "lt1") => theme(parse_theme_color_slot("light1")?),
        ("schemeClr", "dk1") => theme(parse_theme_color_slot("dark1")?),
        ("schemeClr", "lt2") => theme(parse_theme_color_slot("light2")?),
        ("schemeClr", "dk2") => theme(parse_theme_color_slot("dark2")?),
        ("schemeClr", other) => theme(parse_theme_color_slot(other)?),
        _ => None,
    }
}

impl DrawingState {
    fn visit(&mut self, name: &str, e: &BytesStart<'_>, path: &[String]) {
        let parent = path.last().map_or("", String::as_str);
        let int = |key: &str| attr_val(e, key).and_then(|v| v.parse::<i64>().ok());
        let flag = |key: &str| matches!(attr_val(e, key).as_deref(), Some("1" | "true" | "on"));
        match name {
            "inline" => self.inline = true,
            "anchor" => {
                self.anchored = true;
                self.behind = flag("behindDoc");
            }
            "extent" => self.extent = int("cx").zip(int("cy")),
            "docPr" => {
                self.alt = attr_val(e, "descr")
                    .filter(|s| !s.is_empty())
                    .or_else(|| attr_val(e, "title"))
                    .unwrap_or_default();
            }
            "positionH" => {
                self.rel_h = match attr_val(e, "relativeFrom").as_deref() {
                    Some("page" | "leftMargin" | "insideMargin") => AnchorRelH::Page,
                    Some("column" | "character") => AnchorRelH::Column,
                    _ => AnchorRelH::Margin,
                };
            }
            "positionV" => {
                self.rel_v = match attr_val(e, "relativeFrom").as_deref() {
                    Some("page" | "topMargin") => AnchorRelV::Page,
                    Some("margin") => AnchorRelV::Margin,
                    _ => AnchorRelV::Paragraph,
                };
            }
            "wrapSquare" => self.wrap = Some(WrapMode::Square),
            "wrapTight" | "wrapThrough" => self.wrap = Some(WrapMode::Tight),
            "wrapTopAndBottom" => self.wrap = Some(WrapMode::TopAndBottom),
            "graphicData" => self.graphic_uri = attr_val(e, "uri").unwrap_or_default(),
            // Groups and canvases hold several shapes; flattening one would lose the others.
            "wgp" | "wpc" | "grpSp" => self.unsupported = true,
            "blip" if parent == "blipFill" => {
                self.rid = attr_val(e, "embed").filter(|s| !s.is_empty());
            }
            "srcRect" => {
                let side = |key: &str| int(key).map_or(0, |v| (v / 100).clamp(0, 999) as u16);
                self.crop = ImageCrop {
                    left_permille: side("l"),
                    top_permille: side("t"),
                    right_permille: side("r"),
                    bottom_permille: side("b"),
                };
            }
            "xfrm" if parent == "spPr" => {
                self.transform = ObjectTransform {
                    rotation: 0,
                    flip_h: flag("flipH"),
                    flip_v: flag("flipV"),
                }
                .with_rotation(int("rot").unwrap_or(0));
            }
            "ext" if parent == "xfrm" => self.shape_ext = int("cx").zip(int("cy")),
            "ln" if parent == "spPr" => self.line_width = Some(int("w").unwrap_or(9_525)),
            "prstDash" if parent == "ln" => {
                self.line_dash = match attr_val(e, "val").as_deref() {
                    Some("solid") | None => None,
                    Some("dot" | "sysDot") => Some(BorderStyle::Dotted),
                    Some(_) => Some(BorderStyle::Dashed),
                };
            }
            "srgbClr" | "schemeClr" | "prstClr" | "sysClr" if parent == "solidFill" => {
                let color = parse_color(name, e);
                match path.iter().rev().nth(1).map(String::as_str) {
                    Some("spPr") => self.fill = color,
                    Some("ln") => self.line_color = color,
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn text(&mut self, text: &str, path: &[String]) {
        let [.., axis, field] = path else { return };
        let horizontal = match axis.as_str() {
            "positionH" => true,
            "positionV" => false,
            _ => return,
        };
        match field.as_str() {
            "posOffset" => {
                let v = text
                    .parse::<i64>()
                    .unwrap_or(0)
                    .clamp(-MAX_EXTENT, MAX_EXTENT);
                if horizontal {
                    self.offset_h = v;
                } else {
                    self.offset_v = v;
                }
            }
            "align" => {
                let align = Some(match text {
                    "center" => AnchorAlign::Center,
                    "right" | "bottom" | "outside" => AnchorAlign::End,
                    _ => AnchorAlign::Start,
                });
                if horizontal {
                    self.align_h = align;
                } else {
                    self.align_v = align;
                }
            }
            _ => {}
        }
    }

    fn finish(self) -> Option<ParsedDrawing> {
        if self.unsupported || self.inline == self.anchored {
            return None;
        }
        // The shape's own extent is unrotated by definition; `wp:extent` is the fallback.
        let positive = |ext: &(i64, i64)| ext.0 > 0 && ext.1 > 0;
        let (cx, cy) = self
            .shape_ext
            .filter(positive)
            .or(self.extent.filter(positive))?;
        let content = match self.graphic_uri.as_str() {
            PICTURE_URI => ParsedContent::Picture {
                rid: self.rid?,
                crop: self.crop,
                shape_xml: self.shape_xml,
            },
            SHAPE_URI if self.anchored => ParsedContent::TextBox {
                content_xml: self.text_box?,
                fill: self.fill,
                border: self.line_color.map(|color| BorderSpec {
                    style: self.line_dash.unwrap_or(BorderStyle::Single),
                    width: EighthPt(
                        ((self.line_width.unwrap_or(9_525) * 8 + Emu::PER_PT / 2) / Emu::PER_PT)
                            .clamp(2, 96) as _,
                    ),
                    color,
                    space_pt: 4,
                }),
            },
            _ => return None,
        };
        let anchor = self.anchored.then(|| ParsedAnchor {
            x_offset: Emu(self.offset_h).to_twip(),
            y_offset: Emu(self.offset_v).to_twip(),
            rel_h: self.rel_h,
            rel_v: self.rel_v,
            align_h: self.align_h,
            align_v: self.align_v,
            wrap_mode: self.wrap.unwrap_or(if self.behind {
                WrapMode::BehindText
            } else {
                WrapMode::InFrontOfText
            }),
        });
        Some(ParsedDrawing {
            width: Emu(cx.min(MAX_EXTENT)),
            height: Emu(cy.min(MAX_EXTENT)),
            transform: self.transform,
            alt: self.alt,
            anchor,
            content,
        })
    }
}
