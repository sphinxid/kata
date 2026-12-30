//! Files of other programs in a document and lines to sign on. Both are old drawings (`VML`)
//! with a picture that shows what is in them.

use std::fmt::Write as _;

use kata_model::graphic::{Blob, EmbeddedObject, SignatureLine};
use kata_model::node::{AnchorRelH, AnchorRelV, FloatingObject, WrapMode};
use kata_primitives::{Emu, Twip};

use crate::compound::{Entry, is_compound, read_streams, write_file};
use crate::sheet::{Cell, Sheet, read_workbook, write_workbook};
use crate::stories::{css, points};
use crate::writer::xml_escape;
use crate::xml_tree::Node;

/// The most of a workbook that is shown.
const MOST_ROWS: usize = 60;
const MOST_COLUMNS: usize = 26;
const PACKAGE: &str = "\u{1}Ole10Native";

/// Program, extension, content type and the start of the name of the part of new objects.
const KNOWN: [(&str, &str, &str, &str); 6] = [
    (
        "Excel.Sheet.12",
        "xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "Microsoft_Excel_Worksheet",
    ),
    (
        "Excel.SheetMacroEnabled.12",
        "xlsm",
        "application/vnd.ms-excel.sheet.macroEnabled.12",
        "Microsoft_Excel_Macro-Enabled_Worksheet",
    ),
    (
        "Word.Document.12",
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "Microsoft_Word_Document",
    ),
    (
        "Word.DocumentMacroEnabled.12",
        "docm",
        "application/vnd.ms-word.document.macroEnabled.12",
        "Microsoft_Word_Macro-Enabled_Document",
    ),
    (
        "PowerPoint.Show.12",
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "Microsoft_PowerPoint_Presentation",
    ),
    (
        "PowerPoint.ShowMacroEnabled.12",
        "pptm",
        "application/vnd.ms-powerpoint.presentation.macroEnabled.12",
        "Microsoft_PowerPoint_Macro-Enabled_Presentation",
    ),
];
const OLE_TYPE: &str = "application/vnd.openxmlformats-officedocument.oleObject";

/// The values of the first sheet, as they are shown.
fn cells_of(bytes: &[u8]) -> Vec<Vec<String>> {
    let sheets = read_workbook(bytes).unwrap_or_default();
    let Some(sheet) = sheets.into_iter().next() else {
        return Vec::new();
    };
    let rows = sheet.rows.iter().take(MOST_ROWS);
    let mut rows: Vec<Vec<String>> = rows
        .map(|row| row.iter().take(MOST_COLUMNS).map(Cell::text).collect())
        .collect();
    while rows
        .last()
        .is_some_and(|row| row.iter().all(String::is_empty))
    {
        rows.pop();
    }
    let used = |row: &Vec<String>| row.iter().rposition(|c| !c.is_empty()).map_or(0, |n| n + 1);
    let wide = rows.iter().map(used).max().unwrap_or(0);
    for row in &mut rows {
        row.resize(wide, String::new());
    }
    rows
}

/// Puts a file into a document.
pub fn embed_file(file_name: &str, bytes: Vec<u8>) -> EmbeddedObject {
    let mut object = EmbeddedObject {
        file_name: file_name.to_string(),
        ..EmbeddedObject::default()
    };
    let end = object.extension();
    let known = KNOWN.iter().find(|k| k.1 == end);
    // The name alone does not make it a package of that kind.
    let known = known.filter(|_| bytes.starts_with(b"PK"));
    object.program = known.map_or("Package", |k| k.0).to_string();
    if known.is_some() && end.starts_with("xls") {
        object.cells = cells_of(&bytes);
    }
    object.as_icon = object.cells.is_empty();
    object.data = Blob::new(bytes);
    object
}

/// Makes a workbook with these values, in the way they are typed into cells.
pub fn embed_sheet(file_name: &str, rows: &[Vec<String>]) -> Option<EmbeddedObject> {
    let cell = |text: &String| match kata_model::graphic::chart::number(text) {
        _ if text.trim().is_empty() => Cell::Empty,
        // Percents would look like other numbers.
        Some(n) if !text.contains('%') => Cell::Number(n),
        _ => Cell::Text(text.clone()),
    };
    let sheet = Sheet {
        name: "Sheet1".into(),
        rows: rows
            .iter()
            .map(|row| row.iter().map(cell).collect())
            .collect(),
    };
    let object = embed_file(file_name, write_workbook(&sheet).ok()?);
    (!object.cells.is_empty()).then_some(object)
}

fn put_text(out: &mut Vec<u8>, text: &str) {
    out.extend(
        text.chars()
            .map(|c| if c.is_ascii() { c as u8 } else { b'_' }),
    );
    out.push(0);
}

/// The container for a file that belongs to no program in particular.
fn write_package(object: &EmbeddedObject) -> Vec<u8> {
    let name = &object.file_name;
    let mut body = vec![2, 0];
    put_text(&mut body, name);
    put_text(&mut body, name);
    body.extend([0, 0, 3, 0]);
    body.extend((name.chars().count() as u32 + 1).to_le_bytes());
    put_text(&mut body, name);
    let data = object.data.bytes();
    body.extend((data.len() as u32).to_le_bytes());
    body.extend_from_slice(data);
    for _ in 0..3 {
        let wide: Vec<u16> = name.encode_utf16().collect();
        body.extend((wide.len() as u32).to_le_bytes());
        body.extend(wide.iter().flat_map(|c| c.to_le_bytes()));
    }
    let mut stream = (body.len() as u32).to_le_bytes().to_vec();
    stream.extend(body);
    let mut file = write_file(&[
        Entry {
            name: "Root Entry",
            data: None,
            links: [None, None, Some(1)],
        },
        Entry {
            name: PACKAGE,
            data: Some(&stream),
            links: [None; 3],
        },
    ]);
    // The class of packages, in the entry of the root.
    let class = [0x0C, 0, 3, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
    let first = file
        .get(48..52)
        .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let at = (first as usize + 1) * 512 + 80;
    if let Some(place) = file.get_mut(at..at + 16) {
        place.copy_from_slice(&class);
    }
    file
}

/// Name and content of the file in a package.
fn read_package(stream: &[u8]) -> Option<(String, Vec<u8>)> {
    let u32_at = |at: usize| {
        let b = stream.get(at..at + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let text_at = |at: usize| {
        let rest = stream.get(at..)?;
        let end = rest.iter().position(|b| *b == 0)?;
        let text = std::str::from_utf8(&rest[..end]).map_or_else(
            |_| rest[..end].iter().map(|b| char::from(*b)).collect(),
            str::to_string,
        );
        Some((text, at + end + 1))
    };
    let (label, at) = text_at(6)?;
    let (_, at) = text_at(at)?;
    let at = at + 4;
    let at = at + 4 + u32_at(at)?;
    let size = u32_at(at)?;
    let data = stream.get(at + 4..(at + 4).checked_add(size)?)?.to_vec();
    // The name with all its letters comes at the end, if at all.
    let mut at = at + 4 + size;
    let mut names = Vec::new();
    while let Some(count) = u32_at(at).filter(|n| *n < 4_096) {
        let Some(raw) = stream.get(at + 4..at + 4 + count * 2) else {
            break;
        };
        let wide: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .collect();
        names.push(String::from_utf16_lossy(&wide));
        at += 4 + count * 2;
    }
    let name = names.get(1).filter(|n| !n.is_empty()).unwrap_or(&label);
    let name = name.rsplit(['/', '\\']).next().unwrap_or("").to_string();
    Some((name, data))
}

/// The file in the part of an object.
fn unpack(program: &str, path: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let end = path.rsplit_once('.').map_or("", |p| p.1);
    let start = path.rsplit(['/', '.']).nth(1).unwrap_or("Object");
    if !is_compound(bytes) {
        return (format!("{start}.{end}"), bytes.to_vec());
    }
    let streams = read_streams(bytes).unwrap_or_default();
    if let Some((name, data)) = streams.get(PACKAGE).and_then(|s| read_package(s)) {
        return (name, data);
    }
    if let Some(data) = streams.get("Package") {
        let known = KNOWN.iter().find(|k| k.0 == program);
        return (
            format!("{start}.{}", known.map_or("bin", |k| k.1)),
            data.clone(),
        );
    }
    let end = match program.split('.').next().unwrap_or("") {
        "Excel" => "xls",
        "Word" => "doc",
        "PowerPoint" => "ppt",
        _ => "bin",
    };
    (format!("{start}.{end}"), bytes.to_vec())
}

/// The part for an object: the start of its name, extension, content type and bytes.
pub(crate) fn part_of(
    object: &EmbeddedObject,
) -> (&'static str, &'static str, &'static str, Vec<u8>) {
    let known = KNOWN.iter().find(|k| k.0 == object.program);
    match known {
        Some((_, end, kind, name)) => (name, end, kind, object.data.bytes().to_vec()),
        None if is_compound(object.data.bytes()) && object.program != "Package" => {
            ("oleObject", "bin", OLE_TYPE, object.data.bytes().to_vec())
        }
        None => ("oleObject", "bin", OLE_TYPE, write_package(object)),
    }
}

// ---------------------------------------------------------------------------------------- reading

/// Where an old drawing is on the page.
pub(crate) struct OldAnchor {
    pub x: Twip,
    pub y: Twip,
    pub rel_h: AnchorRelH,
    pub rel_v: AnchorRelV,
    pub wrap: WrapMode,
    pub z: i64,
}

pub(crate) enum OldContent {
    /// Program, relationship of the file and whether it is a symbol.
    File(String, String, bool),
    Signature(SignatureLine),
}

pub(crate) struct OldDrawing {
    pub content: OldContent,
    /// Relationship of the picture.
    pub picture: Option<String>,
    pub size: [Emu; 2],
    pub alt: String,
    pub anchor: Option<OldAnchor>,
}

/// A length that may be zero or negative.
fn offset(style: &str, name: &str) -> Option<Twip> {
    let text = css(style, name)?;
    if text.trim_start_matches('-').trim_start().starts_with('0') && points(text).is_none() {
        return Some(Twip::ZERO);
    }
    match text.strip_prefix('-') {
        Some(rest) => points(rest).map(|t| Twip(-t.0)),
        None => points(text),
    }
}

fn read_anchor(shape: &Node<'_>, style: &str) -> Option<OldAnchor> {
    // Only places given in numbers are understood.
    for side in ["horizontal", "vertical"] {
        let place = css(style, &format!("mso-position-{side}"));
        if place.is_some_and(|p| p != "absolute") {
            return None;
        }
    }
    let rel_h = match css(style, "mso-position-horizontal-relative") {
        Some("page") => AnchorRelH::Page,
        Some("margin") => AnchorRelH::Margin,
        None | Some("text") => AnchorRelH::Column,
        Some(_) => return None,
    };
    let rel_v = match css(style, "mso-position-vertical-relative") {
        Some("page") => AnchorRelV::Page,
        Some("margin") => AnchorRelV::Margin,
        None | Some("text") => AnchorRelV::Paragraph,
        Some(_) => return None,
    };
    let z: i64 = css(style, "z-index")
        .and_then(|z| z.parse().ok())
        .unwrap_or(0);
    let wrap = match shape.child("wrap").and_then(|w| w.attr("type")) {
        Some("square") => WrapMode::Square,
        Some("tight" | "through") => WrapMode::Tight,
        Some("topAndBottom") => WrapMode::TopAndBottom,
        _ if z < 0 => WrapMode::BehindText,
        _ => WrapMode::InFrontOfText,
    };
    Some(OldAnchor {
        x: offset(style, "margin-left").unwrap_or(Twip::ZERO),
        y: offset(style, "margin-top").unwrap_or(Twip::ZERO),
        rel_h,
        rel_v,
        wrap,
        z,
    })
}

/// Reads a `w:object` or `w:pict`, or gives `None` for old drawings of other kinds.
pub(crate) fn read(xml: &str) -> Option<OldDrawing> {
    let holder = Node::parse(xml, "object", &[]).or_else(|| Node::parse(xml, "pict", &[]))?;
    let mut shapes = holder.children.iter().filter(|c| c.name == "shape");
    let shape = shapes.next()?;
    if shapes.next().is_some() {
        return None;
    }
    let style = shape.attr("style").unwrap_or("");
    let width = css(style, "width").and_then(points)?;
    let height = css(style, "height").and_then(points)?;
    let content = if let Some(ole) = holder.child("OLEObject") {
        if ole.attr("Type") != Some("Embed") {
            return None;
        }
        OldContent::File(
            ole.attr("ProgID").unwrap_or("Package").to_string(),
            ole.attr("id")?.to_string(),
            ole.attr("DrawAspect") == Some("Icon"),
        )
    } else {
        let line = shape.child("signatureline")?;
        let text = |name| line.attr(name).unwrap_or("").to_string();
        let note = text("signinginstructions");
        OldContent::Signature(SignatureLine {
            signer: text("suggestedsigner"),
            title: text("suggestedsigner2"),
            email: text("suggestedsigneremail"),
            instructions: if note.is_empty() {
                SignatureLine::default().instructions
            } else {
                note
            },
            allow_comments: line
                .attr("allowcomments")
                .is_some_and(|v| v.starts_with('t')),
            show_date: !line
                .attr("showsigndate")
                .is_some_and(|v| v.starts_with('f')),
            id: text("id"),
        })
    };
    let floats = css(style, "position") == Some("absolute");
    let anchor = if floats {
        Some(read_anchor(shape, style)?)
    } else {
        None
    };
    let picture = shape.child("imagedata").and_then(|i| i.attr("id"));
    Some(OldDrawing {
        content,
        picture: picture.map(str::to_string),
        size: [Emu::from_twip(width), Emu::from_twip(height)],
        alt: shape.attr("alt").unwrap_or("").to_string(),
        anchor,
    })
}

/// Reads the file an object leads to.
pub(crate) fn read_file(program: &str, path: &str, bytes: &[u8], as_icon: bool) -> EmbeddedObject {
    let (file_name, data) = unpack(program, path, bytes);
    let mut object = EmbeddedObject {
        program: program.to_string(),
        file_name,
        as_icon,
        ..EmbeddedObject::default()
    };
    if object.extension().starts_with("xls") {
        object.cells = cells_of(&data);
    }
    object.data = Blob::new(data);
    object
}

// ---------------------------------------------------------------------------------------- writing

pub(crate) enum OldGraphic<'a> {
    /// With the relationship of its part.
    File(&'a EmbeddedObject, String),
    Signature(&'a SignatureLine),
}

/// Writes an object. `size` is in EMU, `picture` the relationship of its picture.
pub(crate) fn write(
    graphic: &OldGraphic<'_>,
    id: u32,
    size: [i64; 2],
    alt: &str,
    picture: Option<&str>,
    float: Option<&FloatingObject>,
    out: &mut String,
) {
    let [w, h] = size.map(|v| v as f64 / Emu::PER_PT as f64);
    let twips = size.map(|v| v / 635);
    let number = |v: f64| {
        let text = format!("{v:.2}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    let shape = format!("_x0000_i{}", 1024 + id);
    let mut style = String::new();
    let mut wrap = "";
    if let Some(float) = float {
        let place = |v: Twip| number(f64::from(v.0) / 20.0);
        let behind = float.wrap_mode == WrapMode::BehindText;
        let z = 251_658_240 + float.z.clamp(0, 1_000_000);
        let _ = write!(
            style,
            concat!(
                "position:absolute;margin-left:{}pt;margin-top:{}pt;z-index:{};",
                "mso-position-horizontal:absolute;mso-position-horizontal-relative:{};",
                "mso-position-vertical:absolute;mso-position-vertical-relative:{};"
            ),
            place(float.x_offset),
            place(float.y_offset),
            if behind { -z } else { z },
            match float.rel_h {
                AnchorRelH::Page => "page",
                AnchorRelH::Margin => "margin",
                AnchorRelH::Column => "text",
            },
            match float.rel_v {
                AnchorRelV::Page => "page",
                AnchorRelV::Margin => "margin",
                AnchorRelV::Paragraph => "text",
            }
        );
        wrap = match float.wrap_mode {
            WrapMode::Square => r#"<w10:wrap type="square"/>"#,
            WrapMode::Tight => r#"<w10:wrap type="tight"/>"#,
            WrapMode::TopAndBottom => r#"<w10:wrap type="topAndBottom"/>"#,
            WrapMode::BehindText | WrapMode::InFrontOfText => "",
        };
    }
    let _ = write!(style, "width:{}pt;height:{}pt", number(w), number(h));
    let spaces = concat!(
        r#"xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" "#,
        r#"xmlns:w10="urn:schemas-microsoft-com:office:word""#
    );
    let image = picture.map_or_else(String::new, |rid| {
        format!(r#"<v:imagedata r:id="{}" o:title=""/>"#, xml_escape(rid))
    });
    let start = |mark: &str| {
        format!(
            r##"<v:shape {spaces} id="{shape}" type="#_x0000_t75" alt="{}" style="{style}"{mark}>{image}"##,
            xml_escape(alt)
        )
    };
    match graphic {
        OldGraphic::File(object, rid) => {
            let _ = write!(
                out,
                concat!(
                    r#"<w:object w:dxaOrig="{}" w:dyaOrig="{}">{}{}</v:shape>"#,
                    r#"<o:OLEObject xmlns:o="urn:schemas-microsoft-com:office:office" "#,
                    r#"Type="Embed" ProgID="{}" ShapeID="{}" DrawAspect="{}" "#,
                    r#"ObjectID="_{}" r:id="{}"/></w:object>"#
                ),
                twips[0],
                twips[1],
                start(r#" o:ole="""#),
                wrap,
                xml_escape(&object.program),
                shape,
                if object.as_icon { "Icon" } else { "Content" },
                1_700_000_000 + id,
                xml_escape(rid)
            );
        }
        OldGraphic::Signature(line) => {
            let mut more = String::new();
            for (name, value) in [
                ("suggestedsigner", &line.signer),
                ("suggestedsigner2", &line.title),
                ("suggestedsigneremail", &line.email),
            ] {
                if !value.is_empty() {
                    let _ = write!(more, r#" o:{name}="{}""#, xml_escape(value));
                }
            }
            if line.instructions != SignatureLine::default().instructions {
                let _ = write!(
                    more,
                    r#" signinginstructionsset="t" o:signinginstructions="{}""#,
                    xml_escape(&line.instructions)
                );
            }
            if line.allow_comments {
                more.push_str(r#" allowcomments="t""#);
            }
            if !line.show_date {
                more.push_str(r#" showsigndate="f""#);
            }
            let _ = write!(
                out,
                concat!(
                    r#"<w:pict>{}<o:signatureline v:ext="edit" id="{}" "#,
                    r#"provid="{{00000000-0000-0000-0000-000000000000}}"{} "#,
                    r#"issignatureline="t"/>{}</v:shape></w:pict>"#
                ),
                start(""),
                xml_escape(&line.id),
                more,
                wrap
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_gives_back_the_file() {
        let object = embed_file(
            "Müller & Söhne.bin",
            (0..=255).cycle().take(9_000).collect(),
        );
        assert_eq!(object.program, "Package");
        let (_, end, _, bytes) = part_of(&object);
        assert_eq!(end, "bin");
        let again = read_file("Package", "word/embeddings/oleObject1.bin", &bytes, true);
        assert_eq!(again, object);
        let broken = read_file(
            "Package",
            "word/embeddings/oleObject1.bin",
            &bytes[..700],
            true,
        );
        assert_eq!(broken.extension(), "bin");
        assert_eq!(read_package(&[1, 0, 0, 0, 2, 0, 65]), None);
    }

    #[test]
    fn old_drawings_say_where_they_are() {
        let xml = r#"<w:pict><v:shape id="a" style="position:absolute;margin-left:-3.5pt;margin-top:0;width:2in;height:36pt;z-index:-5;mso-position-vertical-relative:page"><v:imagedata r:id="rId4"/><o:signatureline v:ext="edit" id="{1}" o:suggestedsigner="A &amp; B" showsigndate="f" issignatureline="t"/></v:shape></w:pict>"#;
        let drawing = read(xml).expect("a line");
        let anchor = drawing.anchor.expect("floats");
        assert_eq!((anchor.x, anchor.y), (Twip(-70), Twip::ZERO));
        assert_eq!(anchor.rel_v, AnchorRelV::Page);
        assert_eq!(anchor.wrap, WrapMode::BehindText);
        assert_eq!(drawing.size, [Emu(1_828_800), Emu(457_200)]);
        let OldContent::Signature(line) = drawing.content else {
            panic!("a line to sign on");
        };
        assert_eq!(line.signer, "A & B");
        assert!(!line.show_date);
        let centered = xml.replace("margin-top:0", "mso-position-horizontal:center");
        assert!(read(&centered).is_none(), "kept as it is");
    }
}
