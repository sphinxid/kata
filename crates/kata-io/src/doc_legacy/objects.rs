//! Pictures, shapes and text boxes of a `.doc` file.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::io::Read;

use super::bytes::{Places, i16_at, i32_at, u8_at, u16_at, u32_at, wide};
use super::file::{File, Table};
use super::format::escape;

const EMU: i64 = 635;

/// A picture, with the ending of its file.
#[derive(Clone)]
pub(super) struct Picture {
    pub ending: &'static str,
    pub bytes: Vec<u8>,
}

/// Records: kind with a number, and what they hold.
fn records(b: &[u8]) -> impl Iterator<Item = (u16, u16, &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let (head, kind) = (u16_at(b, at)?, u16_at(b, at + 2)?);
        let size = u32_at(b, at + 4)? as usize;
        let from = at + 8;
        at = from.saturating_add(size).min(b.len());
        Some((head >> 4, kind, b.get(from..at)?))
    })
}

fn picture(instance: u16, kind: u16, b: &[u8]) -> Option<Picture> {
    // Some have a second identification.
    let double = matches!(
        instance,
        0x3D5 | 0x217 | 0x543 | 0x46B | 0x6E3 | 0x6E1 | 0x7A9 | 0x6E5
    );
    let at = if double { 32 } else { 16 };
    let ending = match kind {
        0xF01A => "emf",
        0xF01B => "wmf",
        0xF01D | 0xF02A => "jpeg",
        0xF01E => "png",
        0xF01F => "bmp",
        0xF029 => "tiff",
        _ => return None,
    };
    if !matches!(kind, 0xF01A | 0xF01B) {
        let bytes = b.get(at + 1..)?;
        let bytes = if ending == "bmp" {
            bitmap_file(bytes)?
        } else {
            bytes.to_vec()
        };
        return Some(Picture { ending, bytes });
    }
    let packed = u8_at(b, at + 32)? == 0;
    let data = b.get(at + 34..)?;
    let mut bytes = Vec::new();
    if ending == "wmf" {
        // Without its size the picture would be useless.
        let side = |n: usize| i32_at(b, at + 4 + n * 4).unwrap_or(0) as i16;
        let points = i32_at(b, at + 20).unwrap_or(0) / 12_700;
        bytes = metafile_head([0, 1, 2, 3].map(side), points);
    }
    if packed {
        let most = 256 * 1024 * 1024;
        flate2::read::ZlibDecoder::new(data)
            .take(most)
            .read_to_end(&mut bytes)
            .ok()?;
    } else {
        bytes.extend_from_slice(data);
    }
    Some(Picture { ending, bytes })
}

/// What a metafile needs in front of it to tell its size: its sides, and its width in points.
fn metafile_head(sides: [i16; 4], points: i32) -> Vec<u8> {
    let mut head = vec![0xD7, 0xCD, 0xC6, 0x9A, 0, 0];
    head.extend(sides.iter().flat_map(|v| v.to_le_bytes()));
    let width = i32::from(sides[2]) - i32::from(sides[0]);
    let per_inch = (width * 72)
        .checked_div(points)
        .unwrap_or(1440)
        .clamp(1, 30_000);
    head.extend((per_inch as u16).to_le_bytes());
    head.extend([0; 4]);
    let words = head.as_chunks::<2>().0.iter();
    let sum = words.fold(0, |sum, w| sum ^ u16::from_le_bytes(*w));
    head.extend(sum.to_le_bytes());
    head
}

/// A metafile that is in the text as it is, as in files from before Word 97. Its width and height
/// are in twentieths of a point.
fn bare_metafile(body: &[u8], width: i32, height: i32) -> Option<Picture> {
    if !matches!(u16_at(body, 0), Some(1 | 2)) || u16_at(body, 2) != Some(9) {
        return None;
    }
    // Where the picture starts and how large it is are told by its first commands.
    let (mut origin, mut size) = ((0, 0), (width as i16, height as i16));
    let mut at = 18;
    for _ in 0..40 {
        let Some(words) = u32_at(body, at).filter(|n| *n >= 3) else {
            break;
        };
        let pair = || Some((i16_at(body, at + 8)? as i16, i16_at(body, at + 6)? as i16));
        match u16_at(body, at + 4) {
            Some(0x020B) => origin = pair()?,
            Some(0x020C) => {
                size = pair()?;
                break;
            }
            _ => {}
        }
        at = at.checked_add(words as usize * 2)?;
    }
    let sides = [
        origin.0,
        origin.1,
        origin.0.saturating_add(size.0),
        origin.1.saturating_add(size.1),
    ];
    let mut bytes = metafile_head(sides, width / 20);
    bytes.extend_from_slice(body);
    Some(Picture {
        ending: "wmf",
        bytes,
    })
}

/// A bitmap without the head of its file gets one.
fn bitmap_file(b: &[u8]) -> Option<Vec<u8>> {
    let head = u32_at(b, 0)?;
    let depth = u16_at(b, 14)?;
    let used = u32_at(b, 32).unwrap_or(0);
    let colors = match depth {
        1 | 4 | 8 if used == 0 => 1 << depth,
        _ => used,
    };
    let start = 14 + head + colors * 4;
    let mut out = b"BM".to_vec();
    out.extend((b.len() as u32 + 14).to_le_bytes());
    out.extend([0; 4]);
    out.extend(start.to_le_bytes());
    out.extend_from_slice(b);
    Some(out)
}

/// A picture with a description, directly after it or elsewhere in the file.
fn stored_picture(b: &[u8], file: &File<'_>) -> Option<Picture> {
    let name = usize::from(u8_at(b, 33)?);
    let own = b.get(36 + name..).and_then(|b| records(b).next());
    let place = u32_at(b, 28)? as usize;
    let elsewhere = || records(file.main.get(place..)?).next();
    let (instance, kind, body) = own.or_else(elsewhere)?;
    picture(instance, kind, body)
}

/// Settings of a shape: a number for each, and data for some.
#[derive(Clone, Default)]
struct Settings<'a>(BTreeMap<u16, (u32, &'a [u8])>);

impl<'a> Settings<'a> {
    fn read(&mut self, count: u16, b: &'a [u8]) {
        let count = usize::from(count);
        let mut data = count * 6;
        for n in 0..count {
            let Some((what, value)) = u16_at(b, n * 6).zip(u32_at(b, n * 6 + 2)) else {
                break;
            };
            let mut own: &[u8] = &[];
            if what & 0x8000 != 0 {
                let size = value as usize;
                own = b.get(data..data.saturating_add(size)).unwrap_or(&[]);
                data = data.saturating_add(size);
            }
            self.0.insert(what & 0x3FFF, (value, own));
        }
    }

    fn get(&self, what: u16) -> Option<u32> {
        self.0.get(&what).map(|(n, _)| *n)
    }

    fn number(&self, what: u16, usual: i32) -> i32 {
        self.get(what).map_or(usual, u32::cast_signed)
    }

    fn text(&self, what: u16) -> Option<String> {
        let (_, data) = self.0.get(&what)?;
        let text = wide(data, 0, data.len() / 2)?;
        Some(text.trim_end_matches('\0').to_string()).filter(|t| !t.is_empty())
    }

    /// One of 16 switches that share a number; the upper half says which are set.
    fn switch(&self, what: u16, bit: u32) -> Option<bool> {
        let n = self.get(what)?;
        (n >> (bit + 16) & 1 == 1).then_some(n >> bit & 1 == 1)
    }

    fn color(&self, what: u16) -> Option<String> {
        let [r, g, b, special] = self.get(what)?.to_le_bytes();
        (special & 0x18 == 0).then(|| format!("{r:02X}{g:02X}{b:02X}"))
    }

    /// Left, top, right and bottom part that is cut off, in 1/100,000.
    fn crop(&self) -> [i64; 4] {
        [0x102, 0x100, 0x103, 0x101]
            .map(|what| (i64::from(self.number(what, 0)) * 100_000 / 65_536).clamp(0, 99_000))
    }
}

/// A shape or a group of them.
#[derive(Clone, Default)]
pub(super) struct Shape<'a> {
    pub id: u32,
    kind: u16,
    flip: (bool, bool),
    settings: Settings<'a>,
    /// Place in the group that it belongs to.
    place: Option<[i32; 4]>,
    /// The room in a group in which its members have their places.
    inside: Option<[i32; 4]>,
    members: Vec<Shape<'a>>,
    text: Option<u32>,
}

fn read_shape(b: &[u8]) -> Shape<'_> {
    let mut shape = Shape::default();
    let rect = |b: &[u8]| Some([i32_at(b, 0)?, i32_at(b, 4)?, i32_at(b, 8)?, i32_at(b, 12)?]);
    for (instance, kind, body) in records(b) {
        match kind {
            0xF00A => {
                shape.kind = instance;
                shape.id = u32_at(body, 0).unwrap_or(0);
                let flags = u32_at(body, 4).unwrap_or(0);
                shape.flip = (flags & 0x40 != 0, flags & 0x80 != 0);
            }
            0xF00B | 0xF121 | 0xF122 => shape.settings.read(instance, body),
            0xF009 => shape.inside = rect(body),
            0xF00F => shape.place = rect(body),
            0xF00D => shape.text = u32_at(body, 0),
            _ => {}
        }
    }
    if shape.text.is_none() {
        shape.text = shape.settings.get(0x80).filter(|n| *n != 0);
    }
    shape
}

fn read_group(b: &[u8], depth: u8) -> Vec<Shape<'_>> {
    let mut out = Vec::new();
    for (_, kind, body) in records(b) {
        match kind {
            0xF004 => out.push(read_shape(body)),
            0xF003 if depth < 16 => {
                // The first one stands for the group.
                let mut all = read_group(body, depth + 1);
                if !all.is_empty() {
                    let mut group = all.remove(0);
                    group.members = all;
                    out.push(group);
                }
            }
            _ => {}
        }
    }
    out
}

/// All drawings: those of the text and those of headers and footers.
#[derive(Default)]
pub(super) struct Drawings<'a> {
    pub pictures: Vec<Option<Picture>>,
    shapes: BTreeMap<(bool, u32), Shape<'a>>,
}

impl<'a> Drawings<'a> {
    pub fn read(file: &File<'a>) -> Self {
        let mut out = Self::default();
        let mut b = file.list(Table::Drawings);
        let size = |b: &[u8]| u32_at(b, 4).map_or(0, |n| n as usize + 8);
        let Some((_, 0xF000, all)) = records(b).next() else {
            return out;
        };
        for (_, kind, body) in records(all) {
            if kind == 0xF001 {
                out.pictures = records(body)
                    .map(|(instance, kind, body)| match kind {
                        0xF007 => stored_picture(body, file),
                        _ => picture(instance, kind, body),
                    })
                    .collect();
            }
        }
        b = b.get(size(b)..).unwrap_or(&[]);
        while let Some(which) = u8_at(b, 0) {
            let rest = &b[1..];
            let Some((_, 0xF002, drawing)) = records(rest).next() else {
                break;
            };
            for group in read_group(drawing, 0) {
                let members = group.members.into_iter();
                let members = members.map(|shape| ((which == 1, shape.id), shape));
                out.shapes.extend(members);
            }
            b = rest.get(size(rest)..).unwrap_or(&[]);
        }
        out
    }

    pub fn shape(&self, in_header: bool, id: u32) -> Option<&Shape<'a>> {
        self.shapes.get(&(in_header, id))
    }
}

/// What the elements of shapes need from the rest of the document.
pub(super) trait Around {
    /// Stores a picture and gives the name of the relation to it.
    fn store(&mut self, picture: &Picture) -> String;
    /// The contents of a text box.
    fn box_text(&mut self, number: u32) -> Option<String>;
    fn next_id(&mut self) -> u32;
}

const NAMESPACES: &str = "xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" \
xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\" \
xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\" \
xmlns:wpg=\"http://schemas.microsoft.com/office/word/2010/wordprocessingGroup\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";

const GEOMETRY: [(u16, &str); 128] = [
    (2, "roundRect"),
    (3, "ellipse"),
    (4, "diamond"),
    (5, "triangle"),
    (6, "rtTriangle"),
    (7, "parallelogram"),
    (8, "trapezoid"),
    (9, "hexagon"),
    (10, "octagon"),
    (11, "plus"),
    (12, "star5"),
    (13, "rightArrow"),
    (15, "homePlate"),
    (16, "cube"),
    (17, "wedgeRoundRectCallout"),
    (19, "arc"),
    (20, "line"),
    (21, "plaque"),
    (22, "can"),
    (23, "donut"),
    (32, "straightConnector1"),
    (33, "bentConnector2"),
    (34, "bentConnector3"),
    (35, "bentConnector4"),
    (36, "bentConnector5"),
    (37, "curvedConnector2"),
    (38, "curvedConnector3"),
    (39, "curvedConnector4"),
    (40, "curvedConnector5"),
    (41, "callout1"),
    (42, "callout2"),
    (43, "callout3"),
    (44, "accentCallout1"),
    (45, "accentCallout2"),
    (46, "accentCallout3"),
    (47, "borderCallout1"),
    (48, "borderCallout2"),
    (49, "borderCallout3"),
    (50, "accentBorderCallout1"),
    (51, "accentBorderCallout2"),
    (52, "accentBorderCallout3"),
    (53, "ribbon"),
    (54, "ribbon2"),
    (55, "chevron"),
    (56, "pentagon"),
    (57, "noSmoking"),
    (58, "star8"),
    (59, "star16"),
    (60, "star32"),
    (61, "wedgeRectCallout"),
    (62, "wedgeRoundRectCallout"),
    (63, "wedgeEllipseCallout"),
    (64, "wave"),
    (65, "foldedCorner"),
    (66, "leftArrow"),
    (67, "downArrow"),
    (68, "upArrow"),
    (69, "leftRightArrow"),
    (70, "upDownArrow"),
    (71, "irregularSeal1"),
    (72, "irregularSeal2"),
    (73, "lightningBolt"),
    (74, "heart"),
    (76, "quadArrow"),
    (77, "leftArrowCallout"),
    (78, "rightArrowCallout"),
    (79, "upArrowCallout"),
    (80, "downArrowCallout"),
    (81, "leftRightArrowCallout"),
    (82, "upDownArrowCallout"),
    (83, "quadArrowCallout"),
    (84, "bevel"),
    (85, "leftBracket"),
    (86, "rightBracket"),
    (87, "leftBrace"),
    (88, "rightBrace"),
    (89, "leftUpArrow"),
    (90, "bentUpArrow"),
    (91, "bentArrow"),
    (92, "star24"),
    (93, "stripedRightArrow"),
    (94, "notchedRightArrow"),
    (95, "blockArc"),
    (96, "smileyFace"),
    (97, "verticalScroll"),
    (98, "horizontalScroll"),
    (99, "circularArrow"),
    (101, "uturnArrow"),
    (102, "curvedRightArrow"),
    (103, "curvedLeftArrow"),
    (104, "curvedUpArrow"),
    (105, "curvedDownArrow"),
    (106, "cloudCallout"),
    (107, "ellipseRibbon"),
    (108, "ellipseRibbon2"),
    (109, "flowChartProcess"),
    (110, "flowChartDecision"),
    (111, "flowChartInputOutput"),
    (112, "flowChartPredefinedProcess"),
    (113, "flowChartInternalStorage"),
    (114, "flowChartDocument"),
    (115, "flowChartMultidocument"),
    (116, "flowChartTerminator"),
    (117, "flowChartPreparation"),
    (118, "flowChartManualInput"),
    (119, "flowChartManualOperation"),
    (120, "flowChartConnector"),
    (121, "flowChartPunchedCard"),
    (122, "flowChartPunchedTape"),
    (123, "flowChartSummingJunction"),
    (124, "flowChartOr"),
    (125, "flowChartCollate"),
    (126, "flowChartSort"),
    (127, "flowChartExtract"),
    (128, "flowChartMerge"),
    (130, "flowChartOnlineStorage"),
    (131, "flowChartMagneticTape"),
    (132, "flowChartMagneticDisk"),
    (133, "flowChartMagneticDrum"),
    (134, "flowChartDisplay"),
    (135, "flowChartDelay"),
    (176, "flowChartAlternateProcess"),
    (177, "flowChartOffpageConnector"),
    (183, "sun"),
    (184, "moon"),
    (185, "bracketPair"),
    (186, "bracePair"),
    (187, "star4"),
];

/// Left, top, width and height.
type Place = [i64; 4];

fn turned_place(place: Place, degrees: f64) -> Place {
    // Objects that lie on their side are stored with the room that they take up.
    let lies = (45.0..135.0).contains(&(degrees.rem_euclid(180.0)));
    let [x, y, w, h] = place;
    if lies {
        [x + (w - h) / 2, y + (h - w) / 2, h, w]
    } else {
        place
    }
}

impl Shape<'_> {
    fn degrees(&self) -> f64 {
        f64::from(self.settings.number(4, 0)) / 65_536.0
    }

    fn frame_xml(&self, prefix: &str, place: Place) -> String {
        let [x, y, w, h] = turned_place(place, self.degrees());
        let turn = (self.degrees().rem_euclid(360.0) * 60_000.0).round() as i64;
        let mut out = format!("<{prefix}:xfrm rot=\"{turn}\"");
        if self.flip.0 {
            out.push_str(" flipH=\"1\"");
        }
        if self.flip.1 {
            out.push_str(" flipV=\"1\"");
        }
        let _ = write!(
            out,
            "><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{w}\" cy=\"{h}\"/>"
        );
        if let Some([l, t, r, b]) = self.inside.filter(|_| !self.members.is_empty()) {
            let _ = write!(
                out,
                "<a:chOff x=\"{l}\" y=\"{t}\"/><a:chExt cx=\"{}\" cy=\"{}\"/>",
                i64::from(r) - i64::from(l),
                i64::from(b) - i64::from(t)
            );
        }
        let _ = write!(out, "</{prefix}:xfrm>");
        out
    }

    fn path_xml(&self) -> Option<String> {
        let s = &self.settings;
        let (_, points) = s.0.get(&0x145)?;
        let (_, steps) = s.0.get(&0x146)?;
        let count = usize::from(u16_at(points, 0)?);
        let short = u16_at(points, 4)? == 0xFFF0;
        let point = |n: usize| {
            if n >= count {
                return None;
            }
            let (x, y) = if short {
                (i16_at(points, 6 + n * 4)?, i16_at(points, 8 + n * 4)?)
            } else {
                (i32_at(points, 6 + n * 8)?, i32_at(points, 10 + n * 8)?)
            };
            Some(format!("<a:pt x=\"{x}\" y=\"{y}\"/>"))
        };
        let (left, top) = (s.number(0x140, 0), s.number(0x141, 0));
        let (w, h) = (
            s.number(0x142, 21_600) - left,
            s.number(0x143, 21_600) - top,
        );
        if (left, top) != (0, 0) || w <= 0 || h <= 0 {
            return None;
        }
        let mut out = format!("<a:custGeom><a:pathLst><a:path w=\"{w}\" h=\"{h}\">");
        let mut at = 0;
        for n in 0..usize::from(u16_at(steps, 0)?) {
            let step = u16_at(steps, 6 + n * 2)?;
            let times = usize::from(step & 0x1FFF);
            match step >> 13 {
                0 => {
                    for _ in 0..times.max(1) {
                        let _ = write!(out, "<a:lnTo>{}</a:lnTo>", point(at)?);
                        at += 1;
                    }
                }
                1 => {
                    for _ in 0..times.max(1) {
                        let _ = write!(
                            out,
                            "<a:cubicBezTo>{}{}{}</a:cubicBezTo>",
                            point(at)?,
                            point(at + 1)?,
                            point(at + 2)?
                        );
                        at += 3;
                    }
                }
                2 => {
                    let _ = write!(out, "<a:moveTo>{}</a:moveTo>", point(at)?);
                    at += 1;
                }
                3 => out.push_str("<a:close/>"),
                4 => break,
                _ => return None,
            }
        }
        out.push_str("</a:path></a:pathLst></a:custGeom>");
        Some(out)
    }

    fn geometry_xml(&self) -> String {
        if self.kind == 0
            && let Some(path) = self.path_xml()
        {
            return path;
        }
        let found = GEOMETRY.iter().find(|(kind, _)| *kind == self.kind);
        let name = found.map_or("rect", |(_, name)| *name);
        format!("<a:prstGeom prst=\"{name}\"><a:avLst/></a:prstGeom>")
    }

    fn look_xml(&self, around: &mut dyn Around, pictures: &[Option<Picture>]) -> String {
        let s = &self.settings;
        let mut out = String::new();
        let is_line = matches!(self.kind, 20 | 32..=40);
        let is_picture = self.kind == 75;
        let alpha = |what: u16| {
            let part = i64::from(s.number(what, 65_536)).clamp(0, 65_536);
            if part == 65_536 {
                String::new()
            } else {
                format!("<a:alpha val=\"{}\"/>", part * 100_000 / 65_536)
            }
        };
        let blip = s.get(0x186).filter(|_| matches!(s.get(0x180), Some(1..=3)));
        let blip = blip.and_then(|n| pictures.get((n as usize).checked_sub(1)?)?.as_ref());
        if is_line || is_picture || !s.switch(0x1BF, 4).unwrap_or(true) {
            out.push_str("<a:noFill/>");
        } else if let Some(picture) = blip {
            let id = around.store(picture);
            let _ = write!(
                out,
                "<a:blipFill><a:blip r:embed=\"{id}\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>"
            );
        } else {
            let color = s.color(0x181).unwrap_or_else(|| "FFFFFF".into());
            let back = s.color(0x183).unwrap_or_else(|| "FFFFFF".into());
            if matches!(s.get(0x180), Some(4..=8)) {
                let angle = f64::from(s.number(0x18B, 0)) / 65_536.0;
                let angle = ((90.0 - angle).rem_euclid(360.0) * 60_000.0) as i64;
                let _ = write!(
                    out,
                    "<a:gradFill><a:gsLst><a:gs pos=\"0\"><a:srgbClr val=\"{back}\"/></a:gs>\
                     <a:gs pos=\"100000\"><a:srgbClr val=\"{color}\"/></a:gs></a:gsLst>\
                     <a:lin ang=\"{angle}\"/></a:gradFill>"
                );
            } else {
                let _ = write!(
                    out,
                    "<a:solidFill><a:srgbClr val=\"{color}\">{}</a:srgbClr></a:solidFill>",
                    alpha(0x182)
                );
            }
        }
        if s.switch(0x1FF, 3).unwrap_or(!is_picture) {
            let color = s.color(0x1C0).unwrap_or_else(|| "000000".into());
            let _ = write!(
                out,
                "<a:ln w=\"{}\"><a:solidFill><a:srgbClr val=\"{color}\">{}</a:srgbClr></a:solidFill>",
                s.number(0x1CB, 9525),
                alpha(0x1C1)
            );
            let dash = match s.get(0x1CE) {
                Some(1) => "sysDash",
                Some(2) => "sysDot",
                Some(3) => "sysDashDot",
                Some(4) => "sysDashDotDot",
                Some(5) => "dot",
                Some(6) => "dash",
                Some(7) => "lgDash",
                Some(8) => "dashDot",
                Some(9) => "lgDashDot",
                Some(10) => "lgDashDotDot",
                _ => "solid",
            };
            let _ = write!(out, "<a:prstDash val=\"{dash}\"/>");
            for (what, name) in [(0x1D0, "headEnd"), (0x1D1, "tailEnd")] {
                let kinds = ["none", "triangle", "stealth", "diamond", "oval", "arrow"];
                let kind = kinds.get(s.get(what).unwrap_or(0) as usize);
                if let Some(kind) = kind.filter(|k| **k != "none") {
                    let _ = write!(out, "<a:{name} type=\"{kind}\"/>");
                }
            }
            out.push_str("</a:ln>");
        } else {
            out.push_str("<a:ln><a:noFill/></a:ln>");
        }
        out
    }

    fn properties_xml(&self, around: &mut dyn Around, tag: &str) -> String {
        let s = &self.settings;
        let id = around.next_id();
        let name = s.text(0x380).unwrap_or_else(|| format!("Object {id}"));
        let about = s.text(0x381).unwrap_or_default();
        format!(
            "<{tag} id=\"{id}\" name=\"{}\" descr=\"{}\"/>",
            escape(&name),
            escape(&about)
        )
    }

    /// The object itself, without its anchor.
    fn body_xml(
        &self,
        around: &mut dyn Around,
        pictures: &[Option<Picture>],
        place: Place,
        outermost: bool,
    ) -> String {
        let s = &self.settings;
        if !self.members.is_empty() {
            let tag = if outermost { "wpg:wgp" } else { "wpg:grpSp" };
            let mut out = format!("<{tag}>");
            if !outermost {
                out.push_str(&self.properties_xml(around, "wpg:cNvPr"));
            }
            let _ = write!(
                out,
                "<wpg:cNvGrpSpPr/><wpg:grpSpPr>{}</wpg:grpSpPr>",
                self.frame_xml("a", place)
            );
            for member in &self.members {
                let [l, t, r, b] = member.place.unwrap_or_default().map(i64::from);
                out.push_str(&member.body_xml(around, pictures, [l, t, r - l, b - t], false));
            }
            let _ = write!(out, "</{tag}>");
            return out;
        }
        let picture = s.get(0x104).and_then(|n| {
            let n = (n as usize).checked_sub(1)?;
            pictures.get(n)?.as_ref()
        });
        if let Some(picture) = picture {
            let id = around.store(picture);
            let [l, t, r, b] = s.crop();
            return format!(
                "<pic:pic><pic:nvPicPr>{}<pic:cNvPicPr/></pic:nvPicPr><pic:blipFill>\
                 <a:blip r:embed=\"{id}\"/><a:srcRect l=\"{l}\" t=\"{t}\" r=\"{r}\" b=\"{b}\"/>\
                 <a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr>{}\
                 <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>{}</pic:spPr></pic:pic>",
                self.properties_xml(around, "pic:cNvPr"),
                self.frame_xml("a", place),
                self.look_xml(around, pictures)
            );
        }
        let word_art = s
            .text(0xC0)
            .filter(|_| (24..=31).contains(&self.kind) || (136..=175).contains(&self.kind));
        let look = if word_art.is_some() {
            "<a:noFill/><a:ln><a:noFill/></a:ln>".to_string()
        } else {
            self.look_xml(around, pictures)
        };
        let mut out = format!(
            "<wps:wsp>{}<wps:cNvSpPr/><wps:spPr>{}{}{look}</wps:spPr>",
            self.properties_xml(around, "wps:cNvPr"),
            self.frame_xml("a", place),
            self.geometry_xml()
        );
        let text = match &word_art {
            Some(text) => Some(self.word_art_xml(text)),
            None => self.text.and_then(|n| around.box_text(n >> 16)),
        };
        if let Some(text) = text {
            let _ = write!(
                out,
                "<wps:txbx><w:txbxContent>{text}</w:txbxContent></wps:txbx>"
            );
        }
        let side = |what: u16, usual: i32| s.number(what, usual);
        let anchor = match s.get(0x87) {
            Some(1 | 4) => "ctr",
            Some(2 | 5) => "b",
            _ => "t",
        };
        let turn = match s.get(0x88) {
            Some(1 | 5) => "vert",
            Some(2) => "vert270",
            _ => "horz",
        };
        let grows = s.switch(0xBF, 1).unwrap_or(false);
        let _ = write!(
            out,
            "<wps:bodyPr lIns=\"{}\" tIns=\"{}\" rIns=\"{}\" bIns=\"{}\" anchor=\"{anchor}\" vert=\"{turn}\">",
            side(0x81, 91_440),
            side(0x82, 45_720),
            side(0x83, 91_440),
            side(0x84, 45_720)
        );
        if word_art.is_some() {
            out.push_str("<a:prstTxWarp prst=\"textPlain\"><a:avLst/></a:prstTxWarp>");
        }
        out.push_str(if grows {
            "<a:spAutoFit/>"
        } else {
            "<a:noAutofit/>"
        });
        out.push_str("</wps:bodyPr></wps:wsp>");
        out
    }

    fn word_art_xml(&self, text: &str) -> String {
        let s = &self.settings;
        let font = s.text(0xC5).unwrap_or_else(|| "Arial Black".into());
        let color = s.color(0x181).unwrap_or_else(|| "000000".into());
        let size = (i64::from(s.number(0xC3, 36 << 16)) >> 15).clamp(2, 3276);
        let mut out = String::new();
        for line in text.split(['\r', '\n']) {
            let _ = write!(
                out,
                "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:rPr>\
                 <w:rFonts w:ascii=\"{0}\" w:hAnsi=\"{0}\"/><w:color w:val=\"{color}\"/>\
                 <w:sz w:val=\"{size}\"/></w:rPr><w:t xml:space=\"preserve\">{1}</w:t></w:r></w:p>",
                escape(&font),
                escape(line)
            );
        }
        out
    }
}

/// An object that is anchored in the text, from its place in the list `Objects`.
pub(super) fn anchored(
    drawings: &Drawings<'_>,
    list: &Places<'_>,
    at: usize,
    in_header: bool,
    around: &mut dyn Around,
) -> Option<String> {
    let n = list.at.iter().position(|p| *p == at)?;
    let b = list.record(n);
    let shape = drawings.shape(in_header, u32_at(b, 0)?)?;
    let side = |n: usize| i32_at(b, 4 + n * 4).map(|v| i64::from(v) * EMU);
    let (l, t, r, bottom) = (side(0)?, side(1)?, side(2)?, side(3)?);
    let flags = u16_at(b, 20)?;
    let place = turned_place([l, t, (r - l).max(1), (bottom - t).max(1)], shape.degrees());
    let s = &shape.settings;
    if s.switch(0x3BF, 1) == Some(true) {
        return None;
    }
    let from = |known: Option<u32>, old: u16, names: [&'static str; 3]| match known {
        Some(0) => names[0],
        Some(1) => names[1],
        Some(_) => names[2],
        None => names[usize::from(old.min(2))],
    };
    let across = from(s.get(0x390), flags >> 1 & 3, ["margin", "page", "column"]);
    let down = from(
        s.get(0x392),
        flags >> 3 & 3,
        ["margin", "page", "paragraph"],
    );
    let position = |what: u16, names: [&str; 5], offset: i64| match s.get(what) {
        Some(n @ 1..=5) => format!("<wp:align>{}</wp:align>", names[n as usize - 1]),
        _ => format!("<wp:posOffset>{offset}</wp:posOffset>"),
    };
    let x = position(
        0x38F,
        ["left", "center", "right", "inside", "outside"],
        place[0],
    );
    let y = position(
        0x391,
        ["top", "center", "bottom", "inside", "outside"],
        place[1],
    );
    let wrap = match flags >> 5 & 15 {
        1 => "<wp:wrapTopAndBottom/>",
        3 => "<wp:wrapNone/>",
        4 | 5 => "<wp:wrapTight wrapText=\"bothSides\"/>",
        _ => "<wp:wrapSquare wrapText=\"bothSides\"/>",
    };
    let behind = flags >> 14 & 1 == 1 || s.switch(0x3BF, 5) == Some(true);
    let own = [0, 0, place[2], place[3]];
    // `body_xml` turns the place again for objects that lie on their side.
    let own = if turned_place(own, shape.degrees()) == own {
        own
    } else {
        [0, 0, place[3], place[2]]
    };
    let body = shape.body_xml(around, &drawings.pictures, own, true);
    let uri = match body.get(..5) {
        Some("<pic:") => "http://schemas.openxmlformats.org/drawingml/2006/picture",
        Some("<wpg:") => "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup",
        _ => "http://schemas.microsoft.com/office/word/2010/wordprocessingShape",
    };
    Some(format!(
        "<w:drawing {NAMESPACES}><wp:anchor behindDoc=\"{}\" relativeHeight=\"{}\">\
         <wp:positionH relativeFrom=\"{across}\">{x}</wp:positionH>\
         <wp:positionV relativeFrom=\"{down}\">{y}</wp:positionV>\
         <wp:extent cx=\"{}\" cy=\"{}\"/>{wrap}{}<a:graphic><a:graphicData uri=\"{uri}\">{body}\
         </a:graphicData></a:graphic></wp:anchor></w:drawing>",
        u8::from(behind),
        n + 1,
        place[2],
        place[3],
        shape.properties_xml(around, "wp:docPr")
    ))
}

/// A picture that stands in the text like a letter.
pub(super) fn in_line(file: &File<'_>, at: u32, around: &mut dyn Around) -> Option<String> {
    let b = file.data.get(at as usize..)?;
    let size = u32_at(b, 0)? as usize;
    let b = b.get(..size.min(b.len()))?;
    let mut body = b.get(usize::from(u16_at(b, 4)?)..)?;
    if u16_at(b, 6)? == 0x66 {
        body = body.get(1 + usize::from(u8_at(body, 0)?)..)?;
    }
    let mut shape = Shape::default();
    let goal = |at| i16_at(b, at).unwrap_or(0);
    let mut found = bare_metafile(body, goal(28), goal(30));
    let whole = if found.is_some() { &[][..] } else { body };
    if found.is_some() {
        // Parts that are cut off, in twentieths of a point
        for (n, (what, side)) in [(0x102, 28), (0x100, 30), (0x103, 28), (0x101, 30)]
            .into_iter()
            .enumerate()
        {
            let share = f64::from(goal(36 + n * 2)) / f64::from(goal(side)).max(1.0);
            let share = (share * 65_536.0) as i32;
            shape.settings.0.insert(what, (share as u32, &[]));
        }
    }
    for (instance, kind, data) in records(whole) {
        match kind {
            0xF004 => shape = read_shape(data),
            0xF007 => found = found.or_else(|| stored_picture(data, file)),
            _ => found = found.or_else(|| picture(instance, kind, data)),
        }
    }
    let picture = found?;
    // The scale leads to the size of what is shown, whatever is cut off.
    let side = |goal: usize, scale: usize| {
        let scale = i64::from(u16_at(b, scale)?);
        let scale = if scale == 0 { 1000 } else { scale };
        Some((i64::from(i16_at(b, goal)?) * EMU * scale / 1000).max(1))
    };
    let (width, height) = (side(28, 32)?, side(30, 34)?);
    // The picture is found here and not in the list of all pictures.
    shape.settings.0.insert(0x104, (1, &[]));
    let body = shape.body_xml(around, &[Some(picture)], [0, 0, width, height], true);
    Some(format!(
        "<w:drawing {NAMESPACES}><wp:inline><wp:extent cx=\"{width}\" cy=\"{height}\"/>{}\
         <a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
         {body}</a:graphicData></a:graphic></wp:inline></w:drawing>",
        shape.properties_xml(around, "wp:docPr")
    ))
}
