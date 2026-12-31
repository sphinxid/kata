//! `DrawingML` pictures, shapes and groups: `wp:inline`, `wp:anchor`, `pic:pic`, `wps:wsp`,
//! `wpg:wgp` and `wpc:wpc`.
//!
//! Reading is deliberately conservative. [`parse_drawing`] returns `None` for anything Kata cannot
//! represent (charts, `SmartArt`, linked pictures, shapes in a line of text) so the caller can keep
//! the original XML verbatim instead of saving a lossy approximation.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use kata_model::graphic::ChartKind;
use kata_model::graphic::Ink;
use kata_model::shape::{Fill, PictureFormat, Shape, Tone};
use kata_model::{
    AnchorRelH, AnchorRelV, Document, FloatContent, FloatingObject, Graphic, ImageCrop,
    ObjectTransform, Theme, WrapMode,
};
use kata_primitives::{Emu, NodeId, Twip};

use crate::graphic_parts::GraphicParts;
use crate::ole;
use crate::shape_xml::{
    Colors, MediaOf, read_effects, read_fill, read_geometry, read_line, read_look, read_text_body,
    write_effects, write_fill, write_geometry, write_line, write_look, write_text_body,
};
use crate::writer::xml_escape;
use crate::xml_tree::Node;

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

const DIAGRAM_URI: &str = "http://schemas.openxmlformats.org/drawingml/2006/diagram";
const INK_URI: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingInk";
const CHART_URI: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const CHART_EX_URI: &str = "http://schemas.microsoft.com/office/drawing/2014/chartex";
const PICTURE_URI: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const SHAPE_URI: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape";
const GROUP_URI: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup";
const CANVAS_URI: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas";
const IMAGE_REL_SUFFIX: &str = "/image";

/// Largest picture side accepted from a file (200 inches), keeping later twip arithmetic in range.
const MAX_EXTENT: i64 = Emu::PER_INCH * 200;

/// Relationship ids and counters shared by everything written into `word/document.xml`.
pub(crate) struct WriteCtx {
    pub link_rids: BTreeMap<(NodeId, u32), String>,
    pub media: MediaParts,
    pub graphics: GraphicParts,
    next_drawing_id: Cell<u32>,
    paragraph_lead: RefCell<Option<String>>,
    /// Names of the hints of content controls.
    pub hints: crate::control_xml::HintNames,
    /// Content controls that were written already, and those of them that are still open.
    pub written: RefCell<BTreeSet<u32>>,
    pub inline: RefCell<BTreeSet<u32>>,
}

impl WriteCtx {
    pub fn new(
        link_rids: BTreeMap<(NodeId, u32), String>,
        media: MediaParts,
        graphics: GraphicParts,
    ) -> Self {
        Self {
            link_rids,
            media,
            graphics,
            next_drawing_id: Cell::new(1),
            paragraph_lead: RefCell::new(None),
            hints: crate::control_xml::HintNames::new(),
            written: RefCell::default(),
            inline: RefCell::default(),
        }
    }

    pub fn is_inline(&self, control: u32) -> bool {
        self.inline.borrow().contains(&control)
    }

    /// Context for the header, footer and note parts, which have relationships of their own.
    pub fn for_stories(&self, media: MediaParts) -> Self {
        Self {
            next_drawing_id: Cell::new(500_000),
            hints: self.hints.clone(),
            ..Self::new(self.link_rids.clone(), media, self.graphics.for_part())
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
    pub fn rid(&self, media_id: &str) -> Option<&str> {
        self.rids.get(media_id).map(String::as_str)
    }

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
    pub format: &'a PictureFormat,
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

fn write_xfrm(at: [i64; 4], transform: ObjectTransform, out: &mut String) {
    write_named_xfrm("a:xfrm", at, transform, out);
}

fn write_named_xfrm(tag: &str, at: [i64; 4], transform: ObjectTransform, out: &mut String) {
    let [x, y, cx, cy] = at;
    let _ = write!(out, "<{tag}");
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
        r#"><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></{tag}>"#
    );
}

/// Writes ink. `at` is the frame around the points, without the width of the pen.
fn write_ink(
    ctx: &WriteCtx,
    doc: &Document,
    graphic: &Graphic,
    names: Option<(u32, &str, &str)>,
    at: [i64; 4],
    transform: ObjectTransform,
    out: &mut String,
) {
    let rid = ctx.graphics.write(doc, graphic, [at[2], at[3]]);
    let _ = write!(
        out,
        r#"<w14:contentPart bwMode="auto" r:id="{}"><w14:nvContentPartPr>"#,
        xml_escape(&rid)
    );
    if let Some((id, name, alt)) = names {
        write_names("w14:cNvPr", id, name, alt, false, out);
    }
    out.push_str("<w14:cNvContentPartPr/></w14:nvContentPartPr>");
    write_named_xfrm("w14:xfrm", at, transform, out);
    out.push_str("</w14:contentPart>");
}

/// The frame of ink without the room for the width of the pen.
fn without_pen(ink: &Ink, [x, y, cx, cy]: [i64; 4]) -> [i64; 4] {
    let edge = Emu::from_twip(ink.margin()).0;
    [
        x + edge,
        y + edge,
        (cx - edge * 2).max(1),
        (cy - edge * 2).max(1),
    ]
}

fn write_names(tag: &str, id: u32, name: &str, alt: &str, hidden: bool, out: &mut String) {
    let (name, alt) = (xml_escape(name), xml_escape(alt));
    let _ = write!(out, r#"<{tag} id="{id}" name="{name}" descr="{alt}""#);
    out.push_str(if hidden { r#" hidden="1"/>"# } else { "/>" });
}

fn write_picture(
    (ctx, theme): (&WriteCtx, &Theme),
    pic: Picture<'_>,
    (id, name): (u32, &str),
    at: [i64; 4],
    out: &mut String,
) {
    let rid_of = |media: &str| ctx.media.rids.get(media).cloned();
    out.push_str("<pic:pic><pic:nvPicPr>");
    write_names("pic:cNvPr", id, name, pic.alt, false, out);
    let rid = xml_escape(&rid_of(pic.media_id).unwrap_or_default());
    let _ = write!(
        out,
        r#"<pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{rid}">"#
    );
    write_look(&pic.format.look, theme, &rid_of, out);
    out.push_str("</a:blip>");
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
    write_xfrm(at, pic.transform, out);
    write_geometry(&pic.format.geometry, out);
    if pic.format.line.is_some() {
        write_line(pic.format.line.as_ref(), theme, "a:ln", out);
    }
    write_effects(&pic.format.effects, theme, out);
    out.push_str("</pic:spPr></pic:pic>");
}

fn write_graphic_start(uri: &str, out: &mut String) {
    if uri == PICTURE_URI {
        out.push_str(concat!(
            r#"<wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/>"#,
            "</wp:cNvGraphicFramePr>"
        ));
    } else {
        out.push_str("<wp:cNvGraphicFramePr/>");
    }
    let _ = write!(out, r#"<a:graphic><a:graphicData uri="{uri}">"#);
}

fn graphic_uri(graphic: &Graphic) -> &'static str {
    match graphic {
        Graphic::Chart(chart) if chart.kind.kind.is_new() => CHART_EX_URI,
        Graphic::Chart(_) => CHART_URI,
        Graphic::Diagram(_) => DIAGRAM_URI,
        // Written in their own way
        Graphic::Object(_) | Graphic::Signature(_) => PICTURE_URI,
        Graphic::Ink(_) => INK_URI,
    }
}

/// Programs older than this kind of chart leave it out. Gives the end of what it starts.
fn start_choice(graphic: &Graphic, out: &mut String) -> &'static str {
    let Graphic::Chart(chart) = graphic else {
        return "";
    };
    if !chart.kind.kind.is_new() {
        return "";
    }
    let (name, date) = if chart.kind.kind == ChartKind::Funnel {
        ("cx2", "2015/10/21")
    } else {
        ("cx1", "2015/9/8")
    };
    let _ = write!(
        out,
        concat!(
            r#"<mc:AlternateContent><mc:Choice xmlns:{0}="http://schemas.microsoft.com/office/"#,
            r#"drawing/{1}/chartex" Requires="{0}">"#
        ),
        name, date
    );
    "</mc:Choice><mc:Fallback/></mc:AlternateContent>"
}

fn size_of(float: &FloatingObject) -> [i64; 2] {
    [float.width, float.height].map(|v| Emu::from_twip(v).0.max(1))
}

/// The element in `a:graphicData` for something Kata draws.
fn write_graphic(
    ctx: &WriteCtx,
    doc: &Document,
    graphic: &Graphic,
    size: [i64; 2],
    out: &mut String,
) {
    let rids = xml_escape(&ctx.graphics.write(doc, graphic, size));
    match graphic {
        Graphic::Chart(chart) if chart.kind.kind.is_new() => {
            let _ = write!(
                out,
                r#"<cx:chart xmlns:cx="{CHART_EX_URI}" r:id="{rids}"/>"#
            );
        }
        Graphic::Chart(_) => {
            let _ = write!(out, r#"<c:chart r:id="{rids}"/>"#);
        }
        Graphic::Diagram(_) => {
            out.push_str(concat!(
                "<dgm:relIds ",
                r#"xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram""#
            ));
            for (name, rid) in ["dm", "lo", "qs", "cs"].iter().zip(rids.split(' ')) {
                let _ = write!(out, r#" r:{name}="{rid}""#);
            }
            out.push_str("/>");
        }
        Graphic::Object(_) | Graphic::Signature(_) | Graphic::Ink(_) => {}
    }
}

/// Writes an embedded file or a line to sign on. `size` is in EMU.
fn write_old_graphic(
    ctx: &WriteCtx,
    doc: &Document,
    pic: &Picture<'_>,
    size: [i64; 2],
    float: Option<&FloatingObject>,
    out: &mut String,
) -> bool {
    let graphic = match pic.format.graphic.as_deref() {
        Some(graphic @ Graphic::Object(object)) => {
            ole::OldGraphic::File(object, ctx.graphics.write(doc, graphic, size))
        }
        Some(Graphic::Signature(line)) => ole::OldGraphic::Signature(line),
        _ => return false,
    };
    let picture = ctx.media.rid(pic.media_id);
    ole::write(
        &graphic,
        ctx.drawing_id(),
        size,
        pic.alt,
        picture,
        float,
        out,
    );
    true
}

pub(crate) fn write_inline_picture(
    ctx: &WriteCtx,
    doc: &Document,
    pic: Picture<'_>,
    width: Emu,
    height: Emu,
    out: &mut String,
) {
    let size = [width.0.max(1), height.0.max(1)];
    if write_old_graphic(ctx, doc, &pic, size, None, out) {
        return;
    }
    if let Some(graphic) = &pic.format.graphic
        && let Some(ink) = graphic.ink()
    {
        let id = ctx.drawing_id();
        let name = format!("Ink {id}");
        let [_, _, cx, cy] = without_pen(ink, [0, 0, size[0], size[1]]);
        let start = |cx, cy, out: &mut String| {
            out.push_str(r#"<w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0">"#);
            write_extent(cx, cy, pic.transform, out);
            write_names("wp:docPr", id, &name, pic.alt, false, out);
        };
        let end = "</a:graphicData></a:graphic></wp:inline></w:drawing>";
        out.push_str(r#"<mc:AlternateContent><mc:Choice Requires="wpi">"#);
        start(cx, cy, out);
        write_graphic_start(INK_URI, out);
        write_ink(ctx, doc, graphic, None, [0, 0, cx, cy], pic.transform, out);
        out.push_str(end);
        out.push_str("</mc:Choice><mc:Fallback>");
        if ctx.media.rids.contains_key(pic.media_id) {
            start(size[0], size[1], out);
            write_graphic_start(PICTURE_URI, out);
            let at = [0, 0, size[0], size[1]];
            write_picture((ctx, &doc.theme), pic, (id, &name), at, out);
            out.push_str(end);
        }
        out.push_str("</mc:Fallback></mc:AlternateContent>");
        return;
    }
    if let Some(graphic) = &pic.format.graphic {
        let id = ctx.drawing_id();
        let name = format!("{} {id}", graphic.name());
        let (cx, cy) = (width.0.max(1), height.0.max(1));
        let end = start_choice(graphic, out);
        out.push_str(r#"<w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0">"#);
        write_extent(cx, cy, ObjectTransform::default(), out);
        write_names("wp:docPr", id, &name, pic.alt, false, out);
        write_graphic_start(graphic_uri(graphic), out);
        write_graphic(ctx, doc, graphic, [cx, cy], out);
        out.push_str("</a:graphicData></a:graphic></wp:inline></w:drawing>");
        out.push_str(end);
        return;
    }
    if !ctx.media.rids.contains_key(pic.media_id) {
        return;
    }
    let id = ctx.drawing_id();
    let name = format!("Picture {id}");
    let (cx, cy) = (width.0.max(1), height.0.max(1));
    out.push_str(r#"<w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0">"#);
    write_extent(cx, cy, pic.transform, out);
    write_names("wp:docPr", id, &name, pic.alt, false, out);
    write_graphic_start(PICTURE_URI, out);
    write_picture((ctx, &doc.theme), pic, (id, &name), [0, 0, cx, cy], out);
    out.push_str("</a:graphicData></a:graphic></wp:inline></w:drawing>");
}

/// What an object is called unless it was given a name.
fn usual_name(fl: &FloatingObject, id: u32) -> String {
    if !fl.name.is_empty() {
        return fl.name.clone();
    }
    let kind = match &fl.content {
        FloatContent::Image { format, .. } => format
            .graphic
            .as_ref()
            .map_or("Picture", |graphic| graphic.name()),
        FloatContent::Shape(shape) if shape.canvas => "Canvas",
        FloatContent::Shape(shape) if shape.text_box => "Text Box",
        FloatContent::Shape(shape) if shape.geometry.is_line() => "Connector",
        FloatContent::Shape(_) => "Shape",
    };
    format!("{kind} {id}")
}

type WriteBlocks<'a> = &'a dyn Fn(&FloatingObject, &mut String);

/// Writes all objects anchored to a paragraph. `write_blocks` writes the text of a shape.
pub(crate) fn write_floats(
    ctx: &WriteCtx,
    doc: &Document,
    anchor: NodeId,
    write_blocks: WriteBlocks<'_>,
    out: &mut String,
) {
    let mut floats: Vec<_> = doc.floats.values().collect();
    floats.retain(|fl| fl.anchor_para == anchor);
    floats.sort_by_key(|fl| (fl.z, fl.id));
    let mut done = BTreeSet::new();
    for fl in &floats {
        let (before, after) = crate::writer::change_tags(fl.revision.as_ref());
        let mut own = String::new();
        let mut put = |xml: &str| {
            if !xml.is_empty() {
                out.extend([&before, xml, &after]);
            }
        };
        let Some(group) = fl.group else {
            write_float(ctx, doc, fl, write_blocks, &mut own);
            put(&own);
            continue;
        };
        if done.insert(group) {
            let members = floats.iter().filter(|m| m.group == Some(group));
            let mut members: Vec<_> = members.copied().collect();
            let is_canvas = |m: &FloatingObject| m.shape().is_some_and(|s| s.canvas);
            // A canvas is always the background.
            members.sort_by_key(|m| !is_canvas(m));
            if let [only] = members[..]
                && !is_canvas(only)
            {
                write_float(ctx, doc, only, write_blocks, &mut own);
            } else {
                write_group(ctx, doc, &members, write_blocks, &mut own);
            }
            put(&own);
        }
    }
}

fn extent(fl: &FloatingObject) -> (i64, i64) {
    let side = |v: Twip| Emu::from_twip(v).0.max(1);
    (side(fl.width), side(fl.height))
}

fn write_float(
    ctx: &WriteCtx,
    doc: &Document,
    fl: &FloatingObject,
    write_blocks: WriteBlocks<'_>,
    out: &mut String,
) {
    let (cx, cy) = extent(fl);
    let graphic = fl.graphic();
    let is_picture = match &fl.content {
        FloatContent::Image { .. } if graphic.is_some() => true,
        FloatContent::Image { media_id, .. } if !ctx.media.rids.contains_key(media_id) => return,
        FloatContent::Image { .. } => true,
        FloatContent::Shape(_) => false,
    };
    if let FloatContent::Image {
        media_id,
        crop,
        alt,
        transform,
        format,
    } = &fl.content
        && graphic.is_some_and(Graphic::is_old)
    {
        let picture = Picture {
            media_id,
            crop: *crop,
            alt,
            transform: *transform,
            format,
        };
        out.push_str("<w:r>");
        write_old_graphic(ctx, doc, &picture, size_of(fl), Some(fl), out);
        out.push_str("</w:r>");
        return;
    }
    let id = ctx.drawing_id();
    let name = usual_name(fl, id);
    if let Some(graphic) = graphic
        && let Some(ink) = graphic.ink()
    {
        let edge = ink.margin();
        let points = FloatingObject {
            x_offset: fl.x_offset + edge,
            y_offset: fl.y_offset + edge,
            width: (fl.width - edge - edge).max(Twip(1)),
            height: (fl.height - edge - edge).max(Twip(1)),
            ..fl.clone()
        };
        let (w, h) = extent(&points);
        out.push_str(r#"<w:r><mc:AlternateContent><mc:Choice Requires="wpi"><w:drawing>"#);
        write_anchor_start(&points, (w, h), fl.transform(), out);
        write_names("wp:docPr", id, &name, fl.alt(), fl.hidden, out);
        write_graphic_start(INK_URI, out);
        write_ink(ctx, doc, graphic, None, [0, 0, w, h], fl.transform(), out);
        let end = "</a:graphicData></a:graphic></wp:anchor></w:drawing>";
        out.push_str(end);
        out.push_str("</mc:Choice><mc:Fallback>");
        if let FloatContent::Image { media_id, .. } = &fl.content
            && ctx.media.rids.contains_key(media_id)
        {
            out.push_str("<w:drawing>");
            write_anchor_start(fl, (cx, cy), fl.transform(), out);
            write_names("wp:docPr", id, &name, fl.alt(), fl.hidden, out);
            write_graphic_start(PICTURE_URI, out);
            let picture = Picture {
                media_id,
                crop: ImageCrop::default(),
                alt: fl.alt(),
                transform: fl.transform(),
                format: &PictureFormat::default(),
            };
            write_picture((ctx, &doc.theme), picture, (id, &name), [0, 0, cx, cy], out);
            out.push_str(end);
        }
        out.push_str("</mc:Fallback></mc:AlternateContent></w:r>");
        return;
    }
    out.push_str("<w:r>");
    if !is_picture {
        out.push_str(r#"<mc:AlternateContent><mc:Choice Requires="wps">"#);
    }
    let end = graphic.map_or("", |g| start_choice(g, out));
    out.push_str("<w:drawing>");
    write_anchor_start(fl, (cx, cy), fl.transform(), out);
    write_names("wp:docPr", id, &name, fl.alt(), fl.hidden, out);
    if let Some(graphic) = graphic {
        write_graphic_start(graphic_uri(graphic), out);
        write_graphic(ctx, doc, graphic, size_of(fl), out);
    } else {
        write_graphic_start(if is_picture { PICTURE_URI } else { SHAPE_URI }, out);
        write_object(ctx, doc, fl, (id, &name), [0, 0, cx, cy], write_blocks, out);
    }
    out.push_str("</a:graphicData></a:graphic></wp:anchor></w:drawing>");
    if !is_picture {
        out.push_str("</mc:Choice></mc:AlternateContent>");
    }
    out.push_str(end);
    out.push_str("</w:r>");
}

fn write_object(
    ctx: &WriteCtx,
    doc: &Document,
    fl: &FloatingObject,
    names: (u32, &str),
    at: [i64; 4],
    write_blocks: WriteBlocks<'_>,
    out: &mut String,
) {
    match &fl.content {
        FloatContent::Image { format, alt, .. }
            if format.graphic.as_ref().is_some_and(|g| !g.is_old()) =>
        {
            let (id, name) = names;
            if let Some(graphic) = &format.graphic
                && let Some(ink) = graphic.ink()
            {
                let at = without_pen(ink, at);
                let names = Some((id, name, alt.as_str()));
                write_ink(ctx, doc, graphic, names, at, fl.transform(), out);
                return;
            }
            let [x, y, cx, cy] = at;
            out.push_str("<wpg:graphicFrame>");
            write_names("wpg:cNvPr", id, name, alt, false, out);
            let _ = write!(
                out,
                concat!(
                    r#"<wpg:cNvFrPr/><wpg:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/>"#,
                    "</wpg:xfrm>"
                ),
                x, y, cx, cy
            );
            if let Some(graphic) = &format.graphic {
                let uri = graphic_uri(graphic);
                let _ = write!(out, r#"<a:graphic><a:graphicData uri="{uri}">"#);
                write_graphic(ctx, doc, graphic, size_of(fl), out);
            }
            out.push_str("</a:graphicData></a:graphic></wpg:graphicFrame>");
        }
        FloatContent::Image {
            media_id,
            crop,
            alt,
            transform,
            format,
        } => {
            let pic = Picture {
                media_id,
                crop: *crop,
                alt,
                transform: *transform,
                format,
            };
            write_picture((ctx, &doc.theme), pic, names, at, out);
        }
        FloatContent::Shape(shape) => {
            write_shape(ctx, doc, fl.id, shape, names, at, out, &|out| {
                write_blocks(fl, out);
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn write_shape(
    ctx: &WriteCtx,
    doc: &Document,
    float: u32,
    shape: &Shape,
    (id, name): (u32, &str),
    at: [i64; 4],
    out: &mut String,
    write_blocks: &dyn Fn(&mut String),
) {
    out.push_str("<wps:wsp>");
    write_names("wps:cNvPr", id, name, &shape.alt, false, out);
    out.push_str(if shape.text_box {
        r#"<wps:cNvSpPr txBox="1"/>"#
    } else if shape.geometry.is_line() {
        "<wps:cNvCnPr/>"
    } else {
        "<wps:cNvSpPr/>"
    });
    out.push_str("<wps:spPr>");
    write_xfrm(at, shape.transform, out);
    write_geometry(&shape.geometry, out);
    let rid_of = |media: &str| ctx.media.rids.get(media).cloned();
    write_fill(&shape.fill, &doc.theme, &rid_of, out);
    write_line(shape.line.as_ref(), &doc.theme, "a:ln", out);
    write_effects(&shape.effects, &doc.theme, out);
    out.push_str("</wps:spPr>");
    match chain(doc, float) {
        Some((first, seq)) if seq > 0 => {
            let _ = write!(out, r#"<wps:linkedTxbx id="{first}" seq="{seq}"/>"#);
        }
        linked if linked.is_some() || !shape.blocks.is_empty() => {
            out.push_str("<wps:txbx");
            if let Some((first, _)) = linked {
                let _ = write!(out, r#" id="{first}""#);
            }
            out.push_str("><w:txbxContent>");
            write_blocks(out);
            out.push_str("</w:txbxContent></wps:txbx>");
        }
        _ => {}
    }
    write_text_body(&shape.text, out);
    out.push_str("</wps:wsp>");
}

/// The first text box of a chain and the place of this one in it.
fn chain(doc: &Document, float: u32) -> Option<(u32, usize)> {
    let next = |id: u32| doc.floats.get(&id)?.shape()?.next;
    let before = |id: u32| {
        let mut all = doc.floats.values();
        all.find(|f| f.shape().is_some_and(|s| s.next == Some(id)))
    };
    let (mut first, mut seq) = (float, 0);
    while let Some(previous) = before(first) {
        first = previous.id;
        seq += 1;
        if seq > doc.floats.len() {
            return None;
        }
    }
    (seq > 0 || next(float).is_some()).then_some((first, seq))
}

fn write_group(
    ctx: &WriteCtx,
    doc: &Document,
    members: &[&FloatingObject],
    write_blocks: WriteBlocks<'_>,
    out: &mut String,
) {
    let left = members.iter().map(|m| m.x_offset).min().unwrap_or_default();
    let top = members.iter().map(|m| m.y_offset).min().unwrap_or_default();
    let right = members.iter().map(|m| m.x_offset + m.width).max();
    let bottom = members.iter().map(|m| m.y_offset + m.height).max();
    let frame = FloatingObject {
        x_offset: left,
        y_offset: top,
        width: right.unwrap_or_default() - left,
        height: bottom.unwrap_or_default() - top,
        content: FloatContent::default(),
        ..members[0].clone()
    };
    let (cx, cy) = extent(&frame);
    let canvas = members[0].shape().filter(|s| s.canvas);
    let id = ctx.drawing_id();
    let (kind, uri, name) = match canvas {
        Some(_) => ("wpc", CANVAS_URI, "Canvas"),
        None => ("wpg", GROUP_URI, "Group"),
    };
    let _ = write!(
        out,
        r#"<w:r><mc:AlternateContent><mc:Choice Requires="{kind}"><w:drawing>"#
    );
    write_anchor_start(&frame, (cx, cy), ObjectTransform::default(), out);
    let alt = canvas.map_or("", |c| &c.alt);
    let hidden = members.iter().all(|m| m.hidden);
    write_names("wp:docPr", id, &format!("{name} {id}"), alt, hidden, out);
    write_graphic_start(uri, out);
    if let Some(canvas) = canvas {
        out.push_str("<wpc:wpc><wpc:bg>");
        let rid_of = |media: &str| ctx.media.rids.get(media).cloned();
        write_fill(&canvas.fill, &doc.theme, &rid_of, out);
        out.push_str("</wpc:bg><wpc:whole>");
        write_line(canvas.line.as_ref(), &doc.theme, "a:ln", out);
        out.push_str("</wpc:whole>");
    } else {
        let _ = write!(
            out,
            concat!(
                r#"<wpg:wgp><wpg:cNvGrpSpPr/><wpg:grpSpPr><a:xfrm><a:off x="0" y="0"/>"#,
                r#"<a:ext cx="{cx}" cy="{cy}"/><a:chOff x="0" y="0"/>"#,
                r#"<a:chExt cx="{cx}" cy="{cy}"/></a:xfrm></wpg:grpSpPr>"#
            ),
            cx = cx,
            cy = cy
        );
    }
    for member in members.iter().skip(usize::from(canvas.is_some())) {
        if let FloatContent::Image { media_id, .. } = &member.content
            && member.graphic().is_none()
            && !ctx.media.rids.contains_key(media_id)
        {
            continue;
        }
        let id = ctx.drawing_id();
        let name = usual_name(member, id);
        let (cx, cy) = extent(member);
        let x = Emu::from_twip(member.x_offset - left).0;
        let y = Emu::from_twip(member.y_offset - top).0;
        write_object(
            ctx,
            doc,
            member,
            (id, &name),
            [x, y, cx, cy],
            write_blocks,
            out,
        );
    }
    let _ = write!(
        out,
        concat!(
            "</{}></a:graphicData></a:graphic></wp:anchor></w:drawing>",
            "</mc:Choice></mc:AlternateContent></w:r>"
        ),
        if canvas.is_some() {
            "wpc:wpc"
        } else {
            "wpg:wgp"
        }
    );
}

fn write_anchor_start(
    fl: &FloatingObject,
    (cx, cy): (i64, i64),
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
        z = fl.z.clamp(0, i64::from(u32::MAX)),
        behind = u8::from(fl.wrap_mode == WrapMode::BehindText),
        rel_h = rel_h,
        rel_v = rel_v,
        x = Emu::from_twip(fl.x_offset).0,
        y = Emu::from_twip(fl.y_offset).0,
    );
    let transform = if fl.graphic().is_some_and(|g| !g.turns()) {
        ObjectTransform::default()
    } else {
        transform
    };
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
    pub z: i64,
}

#[derive(Debug)]
pub(crate) struct ParsedShape {
    /// Without its text, which has yet to be read.
    pub shape: Shape,
    pub text_xml: Option<String>,
    /// Colour of text that has none of its own.
    pub text_tone: Option<Tone>,
    /// Number of a chain of text boxes and the place in it.
    pub chain: Option<(i64, i64)>,
}

#[derive(Debug)]
pub(crate) enum ParsedContent {
    Picture {
        media_id: String,
        crop: ImageCrop,
        transform: ObjectTransform,
        format: Box<PictureFormat>,
    },
    Shape(Box<ParsedShape>),
}

#[derive(Debug)]
pub(crate) struct ParsedItem {
    /// Left, top, width and height, from the corner of the drawing, before it is rotated.
    pub frame: [Emu; 4],
    pub name: String,
    pub alt: String,
    pub hidden: bool,
    pub content: ParsedContent,
}

#[derive(Debug)]
pub(crate) struct ParsedDrawing {
    /// Size of all of it.
    pub width: Emu,
    pub height: Emu,
    /// `None` for `wp:inline`.
    pub anchor: Option<ParsedAnchor>,
    /// One object, or the members of a group from the back to the front.
    pub items: Vec<ParsedItem>,
}

/// Where the coordinates of a group end up.
#[derive(Copy, Clone)]
struct Placement {
    /// Size and position: `x * scale + shift`.
    scale: [f64; 2],
    shift: [f64; 2],
    /// The transform of the groups around it, applied about these points.
    transform: ObjectTransform,
    matrix: [f64; 6],
}

impl Placement {
    const NONE: Self = Self {
        scale: [1.0, 1.0],
        shift: [0.0, 0.0],
        transform: ObjectTransform {
            rotation: 0,
            flip_h: false,
            flip_v: false,
        },
        matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    };

    /// The final frame and transform of something in the group.
    fn place(&self, [x, y, w, h]: [f64; 4], own: ObjectTransform) -> ([f64; 4], ObjectTransform) {
        // Something turned on its side is stretched along the other axis.
        let quarter = (own.degrees() + 45.0).rem_euclid(180.0) >= 90.0;
        let (sx, sy) = if quarter {
            (self.scale[1], self.scale[0])
        } else {
            (self.scale[0], self.scale[1])
        };
        let cx = (x + w / 2.0) * self.scale[0] + self.shift[0];
        let cy = (y + h / 2.0) * self.scale[1] + self.shift[1];
        let [a, b, c, d, e, f] = self.matrix;
        let (cx, cy) = (a * cx + c * cy + e, b * cx + d * cy + f);
        let (w, h) = (w * sx, h * sy);
        let mirrored = self.transform.flip_h != self.transform.flip_v;
        let turn = i64::from(own.rotation) * if mirrored { -1 } else { 1 };
        let transform = ObjectTransform {
            rotation: 0,
            flip_h: self.transform.flip_h != own.flip_h,
            flip_v: self.transform.flip_v != own.flip_v,
        }
        .with_rotation(i64::from(self.transform.rotation) + turn);
        ([cx - w / 2.0, cy - h / 2.0, w, h], transform)
    }

    fn inside(&self, group: &Node<'_>) -> Option<Self> {
        let Some(xfrm) = group.at(&["grpSpPr", "xfrm"]) else {
            return Some(*self);
        };
        let [x, y, w, h] = rect(xfrm, "off", "ext")?;
        let [cx, cy, cw, ch] = rect(xfrm, "chOff", "chExt").unwrap_or([x, y, w, h]);
        let (frame, transform) = self.place([x, y, w, h], own_transform(xfrm));
        let scale = |full: f64, inner: f64| if inner > 0.0 { full / inner } else { 1.0 };
        let scale = [scale(frame[2], cw), scale(frame[3], ch)];
        Some(Self {
            scale,
            shift: [frame[0] - cx * scale[0], frame[1] - cy * scale[1]],
            transform,
            matrix: transform.matrix(frame[0], frame[1], frame[2], frame[3]),
        })
        .map(|placed| {
            // The matrix starts at the corner of the frame.
            let [a, b, c, d, e, f] = placed.matrix;
            let (x, y) = (frame[0], frame[1]);
            Self {
                matrix: [a, b, c, d, e - a * x - c * y, f - b * x - d * y],
                ..placed
            }
        })
    }
}

fn rect(xfrm: &Node<'_>, corner: &str, size: &str) -> Option<[f64; 4]> {
    let part = |node: &str, name: &str| {
        let value = xfrm.child(node)?.int(name)?;
        Some(value.clamp(-MAX_EXTENT, MAX_EXTENT) as f64)
    };
    Some([
        part(corner, "x").unwrap_or(0.0),
        part(corner, "y").unwrap_or(0.0),
        part(size, "cx")?,
        part(size, "cy")?,
    ])
}

fn own_transform(xfrm: &Node<'_>) -> ObjectTransform {
    ObjectTransform {
        rotation: 0,
        flip_h: xfrm.flag("flipH"),
        flip_v: xfrm.flag("flipV"),
    }
    .with_rotation(xfrm.int("rot").unwrap_or(0))
}

/// Turns the element in `a:graphicData` into something Kata draws.
pub(crate) type GraphicOf<'a> = &'a dyn Fn(&Node<'_>) -> Option<Graphic>;

struct DrawingReader<'a> {
    colors: Colors<'a>,
    media: MediaOf<'a>,
    graphic: GraphicOf<'a>,
    theme: &'a Theme,
    items: Vec<ParsedItem>,
}

/// Parses the first `w:drawing` found in `xml` (a bare `w:drawing` or an `mc:AlternateContent`).
pub(crate) fn parse_drawing(
    xml: &str,
    theme: &Theme,
    media: MediaOf<'_>,
    graphic: GraphicOf<'_>,
) -> Option<ParsedDrawing> {
    let drawing = Node::parse(xml, "drawing", &["txbxContent"])?;
    let (holder, anchored) = match (drawing.child("anchor"), drawing.child("inline")) {
        (Some(anchor), None) => (anchor, true),
        (None, Some(inline)) => (inline, false),
        _ => return None,
    };
    let data = holder.at(&["graphic", "graphicData"])?;
    let content = data.children.first()?;
    if !anchored
        && !matches!(
            content.name.as_str(),
            "pic" | "chart" | "relIds" | "contentPart"
        )
    {
        return None;
    }
    let side = |name| {
        let v = holder.child("extent").and_then(|e| e.int(name));
        v.unwrap_or(0).clamp(0, MAX_EXTENT) as f64
    };
    let extent = [0.0, 0.0, side("cx"), side("cy")];
    let mut reader = DrawingReader {
        colors: Colors::new(theme),
        media,
        graphic,
        theme,
        items: Vec::new(),
    };
    match content.name.as_str() {
        "wgp" | "wpc" => {
            let mut placement = Placement::NONE;
            if content.name == "wpc" {
                reader.canvas(content, extent);
            } else {
                placement = placement.inside(content)?;
            }
            reader.members(content, &placement, &Fill::None, 0)?;
        }
        "chart" | "relIds" => reader.drawn(content, None, &Placement::NONE, extent)?,
        "contentPart" => reader.ink(content, &Placement::NONE, extent)?,
        _ => reader.object(content, &Placement::NONE, &Fill::None, Some(extent))?,
    }
    let mut items = reader.items;
    if items.is_empty() {
        return None;
    }
    // A drawing starts at the corner of its shape, whatever that says. In a group places count.
    let in_group = matches!(content.name.as_str(), "wgp" | "wpc");
    if let [only] = &mut items[..]
        && !in_group
    {
        only.frame[0] = Emu(0);
        only.frame[1] = Emu(0);
    }
    for item in &mut items {
        item.make_room_for_pen();
    }
    if let Some(names) = holder.child("docPr") {
        let alt = names.attr("descr").filter(|s| !s.is_empty());
        let alt = alt.or_else(|| names.attr("title")).unwrap_or("");
        let single = items.len() == 1;
        if single || items[0].alt.is_empty() {
            items[0].alt = alt.to_string();
        }
        if single {
            items[0].name = names.attr("name").unwrap_or("").to_string();
        }
        for item in &mut items {
            item.hidden |= names.flag("hidden");
        }
    }
    let [width, height] = match &items[..] {
        [only] => [only.frame[2], only.frame[3]],
        _ => [Emu(extent[2] as i64), Emu(extent[3] as i64)],
    };
    Some(ParsedDrawing {
        width,
        height,
        anchor: anchored.then(|| read_anchor(holder)),
        items,
    })
}

impl ParsedItem {
    /// The frame in a file is around the points, that of Kata around the lines.
    fn make_room_for_pen(&mut self) {
        if let ParsedContent::Picture { format, .. } = &self.content
            && let Some(ink) = format.graphic.as_ref().and_then(|g| g.ink())
        {
            let edge = Emu::from_twip(ink.margin()).0;
            let [x, y, w, h] = self.frame.map(|v| v.0);
            self.frame = [x - edge, y - edge, w + edge * 2, h + edge * 2].map(Emu);
        }
    }
}

fn read_anchor(anchor: &Node<'_>) -> ParsedAnchor {
    let position = |name| anchor.child(name);
    let offset = |name| {
        let text = position(name).and_then(|p| p.find("posOffset"));
        let value: i64 = text.and_then(|t| t.text.trim().parse().ok()).unwrap_or(0);
        Emu(value.clamp(-MAX_EXTENT, MAX_EXTENT)).to_twip()
    };
    let align = |name| {
        let align = position(name)?.find("align")?;
        Some(match align.text.trim() {
            "center" => AnchorAlign::Center,
            "right" | "bottom" | "outside" => AnchorAlign::End,
            _ => AnchorAlign::Start,
        })
    };
    let from = |name| position(name).and_then(|p| p.attr("relativeFrom"));
    let wrap = anchor.children.iter().find_map(|c| match c.name.as_str() {
        "wrapSquare" => Some(WrapMode::Square),
        "wrapTight" | "wrapThrough" => Some(WrapMode::Tight),
        "wrapTopAndBottom" => Some(WrapMode::TopAndBottom),
        _ => None,
    });
    ParsedAnchor {
        x_offset: offset("positionH"),
        y_offset: offset("positionV"),
        rel_h: match from("positionH") {
            Some("page" | "leftMargin" | "insideMargin") => AnchorRelH::Page,
            Some("column" | "character") => AnchorRelH::Column,
            _ => AnchorRelH::Margin,
        },
        rel_v: match from("positionV") {
            Some("page" | "topMargin") => AnchorRelV::Page,
            Some("margin") => AnchorRelV::Margin,
            _ => AnchorRelV::Paragraph,
        },
        align_h: align("positionH"),
        align_v: align("positionV"),
        wrap_mode: wrap.unwrap_or(if anchor.flag("behindDoc") {
            WrapMode::BehindText
        } else {
            WrapMode::InFrontOfText
        }),
        z: anchor.int("relativeHeight").unwrap_or(0),
    }
}

impl DrawingReader<'_> {
    fn canvas(&mut self, node: &Node<'_>, extent: [f64; 4]) {
        let fill = node.child("bg");
        let fill = fill.and_then(|bg| read_fill(bg, self.colors, self.media, &Fill::None));
        let line = node.at(&["whole", "ln"]);
        let shape = Shape {
            fill: fill.unwrap_or_default(),
            line: line.and_then(|ln| read_line(Some(ln), self.colors, None)),
            canvas: true,
            ..Shape::default()
        };
        self.items.push(ParsedItem {
            frame: extent.map(|v| Emu(v as i64)),
            name: String::new(),
            alt: String::new(),
            hidden: false,
            content: ParsedContent::Shape(Box::new(ParsedShape {
                shape,
                text_xml: None,
                text_tone: None,
                chain: None,
            })),
        });
    }

    /// `None` if anything in the group cannot be represented.
    fn members(
        &mut self,
        group: &Node<'_>,
        placement: &Placement,
        fill: &Fill,
        depth: u8,
    ) -> Option<()> {
        if depth > 16 {
            return None;
        }
        let own = group.child("grpSpPr");
        let own = own.and_then(|p| read_fill(p, self.colors, self.media, fill));
        let fill = own.as_ref().unwrap_or(fill);
        for member in &group.children {
            match member.name.as_str() {
                "grpSp" | "wgp" => {
                    self.members(member, &placement.inside(member)?, fill, depth + 1)?;
                }
                "pic" | "wsp" => self.object(member, placement, fill, None)?,
                "contentPart" => self.ink(member, placement, [0.0; 4])?,
                "graphicFrame" => {
                    let content = member.at(&["graphic", "graphicData"])?.children.first()?;
                    let frame = rect(member.child("xfrm")?, "off", "ext")?;
                    self.drawn(content, member.child("cNvPr"), placement, frame)?;
                }
                "cNvGrpSpPr" | "cNvPr" | "grpSpPr" | "bg" | "whole" | "extLst" => {}
                _ => return None,
            }
        }
        Some(())
    }

    fn ink(&mut self, node: &Node<'_>, placement: &Placement, usual: [f64; 4]) -> Option<()> {
        let xfrm = node.child("xfrm");
        let frame = xfrm.and_then(|x| rect(x, "off", "ext")).unwrap_or(usual);
        let own = xfrm.map(own_transform).unwrap_or_default();
        let names = node.at(&["nvContentPartPr", "cNvPr"]);
        self.drawn(node, names, placement, frame)?;
        let (_, transform) = placement.place(frame, own);
        if let Some(ParsedContent::Picture { transform: t, .. }) =
            self.items.last_mut().map(|i| &mut i.content)
        {
            *t = transform;
        }
        Some(())
    }

    /// A chart or something like it, which has no form of its own.
    fn drawn(
        &mut self,
        node: &Node<'_>,
        names: Option<&Node<'_>>,
        placement: &Placement,
        frame: [f64; 4],
    ) -> Option<()> {
        let mut graphic = (self.graphic)(node)?;
        if let Graphic::Diagram(diagram) = &mut graphic {
            let size = [frame[2], frame[3]].map(|v| v.round() as i64);
            diagram.settle(self.theme, size);
        }
        let (frame, _) = placement.place(frame, ObjectTransform::default());
        let text = |name| names.and_then(|n| n.attr(name)).unwrap_or("").to_string();
        self.items.push(ParsedItem {
            frame: frame.map(|v| Emu((v.round() as i64).clamp(-MAX_EXTENT, MAX_EXTENT))),
            name: text("name"),
            alt: text("descr"),
            hidden: names.is_some_and(|n| n.flag("hidden")),
            content: ParsedContent::Picture {
                media_id: String::new(),
                crop: ImageCrop::default(),
                transform: ObjectTransform::default(),
                format: Box::new(PictureFormat {
                    graphic: Some(Box::new(graphic)),
                    ..PictureFormat::default()
                }),
            },
        });
        Some(())
    }

    fn object(
        &mut self,
        node: &Node<'_>,
        placement: &Placement,
        group_fill: &Fill,
        usual: Option<[f64; 4]>,
    ) -> Option<()> {
        let properties = node.child("spPr")?;
        let xfrm = properties.child("xfrm");
        let shown = |[_, _, w, h]: &[f64; 4]| *w >= 0.0 && *h >= 0.0 && w + h > 0.0;
        let frame = xfrm.and_then(|x| rect(x, "off", "ext")).filter(shown);
        let frame = frame.or(usual.filter(shown))?;
        let own = xfrm.map(own_transform).unwrap_or_default();
        let (frame, transform) = placement.place(frame, own);
        let geometry = read_geometry(properties).unwrap_or_default();
        let effects = read_effects(properties, self.colors);
        let names = match node.name.as_str() {
            "pic" => node.at(&["nvPicPr", "cNvPr"]),
            _ => node.child("cNvPr"),
        };
        let content = match node.name.as_str() {
            "pic" => {
                let blip = node.at(&["blipFill", "blip"])?;
                let crop = node.at(&["blipFill", "srcRect"]).map(|src| {
                    let side = |key| src.int(key).map_or(0, |v| (v / 100).clamp(0, 999) as u16);
                    ImageCrop {
                        left_permille: side("l"),
                        top_permille: side("t"),
                        right_permille: side("r"),
                        bottom_permille: side("b"),
                    }
                });
                ParsedContent::Picture {
                    media_id: (self.media)(blip.attr("embed")?)?,
                    crop: crop.unwrap_or_default(),
                    transform,
                    format: Box::new(PictureFormat {
                        geometry,
                        line: read_line(properties.child("ln"), self.colors, None),
                        effects,
                        look: read_look(blip, self.colors, self.media),
                        graphic: None,
                    }),
                }
            }
            "wsp" => {
                let mut shape = Shape {
                    geometry,
                    transform,
                    effects,
                    ..Shape::default()
                };
                ParsedContent::Shape(Box::new(self.shape(node, properties, group_fill, {
                    shape.text = read_text_body(node.child("bodyPr"));
                    shape
                })?))
            }
            _ => return None,
        };
        let text = |name| names.and_then(|n| n.attr(name)).unwrap_or("").to_string();
        self.items.push(ParsedItem {
            frame: frame.map(|v| Emu((v.round() as i64).clamp(-MAX_EXTENT, MAX_EXTENT))),
            name: text("name"),
            alt: text("descr"),
            hidden: names.is_some_and(|n| n.flag("hidden")),
            content,
        });
        Some(())
    }

    fn shape(
        &self,
        node: &Node<'_>,
        properties: &Node<'_>,
        group_fill: &Fill,
        mut shape: Shape,
    ) -> Option<ParsedShape> {
        // Colours and lines of the style are used where the shape does not say otherwise.
        let from_style = |name| {
            let reference = node.at(&["style", name])?;
            let index = reference.int("idx").unwrap_or(0);
            Some((index, self.colors.tone(reference)?))
        };
        let usual_line = from_style("lnRef").filter(|(idx, _)| *idx > 0);
        let usual_line = usual_line.map(|(idx, tone)| {
            let points = [0.5, 1.0, 1.5][(idx.clamp(1, 3) - 1) as usize];
            kata_model::Line::new(tone, points)
        });
        shape.line = read_line(properties.child("ln"), self.colors, usual_line);
        let own_fill = read_fill(properties, self.colors, self.media, group_fill);
        shape.fill = own_fill.unwrap_or_else(|| {
            let usual = from_style("fillRef").filter(|(idx, _)| *idx > 0);
            usual.map_or(Fill::None, |(_, tone)| Fill::Solid(tone))
        });
        shape.text_box = node.child("cNvSpPr").is_some_and(|c| c.flag("txBox"));
        let linked = node.child("linkedTxbx");
        let text = node.child("txbx");
        let chain = match (linked, text) {
            (Some(linked), _) => Some((linked.int("id")?, linked.int("seq")?)),
            (None, Some(text)) => text.int("id").map(|id| (id, 0)),
            (None, None) => None,
        };
        let content = text.and_then(|t| t.child("txbxContent"));
        Some(ParsedShape {
            shape,
            text_xml: content.map(|c| c.inner.to_string()),
            text_tone: from_style("fontRef").map(|(_, tone)| tone),
            chain,
        })
    }
}
