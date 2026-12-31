//! Converts the pictures in a PDF to JPEG or PNG.
use std::collections::HashMap;
use std::io::Cursor;
use std::rc::Rc;

use image::{DynamicImage, GrayImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use kata_primitives::Color;
use lopdf::{Dictionary, Document as Pdf, Object, Stream};

use super::functions::Function;
use super::{MAX_STREAM, number};

const MAX_PIXELS: u64 = 80_000_000;

pub(super) struct Picture {
    pub bytes: Vec<u8>,
    pub extension: &'static str,
}

/// Colour spaces reduced to what is needed to compute RGB.
#[derive(Clone)]
pub(super) enum Space {
    Gray,
    Rgb,
    Cmyk,
    /// Amount of ink: 1 is dark.
    Tint(usize),
    /// Inks that a function turns into another space
    Ink {
        count: usize,
        base: Box<Space>,
        function: Rc<Function>,
    },
    /// The range of the two color axes
    Lab([f64; 4]),
    Indexed {
        base: Box<Space>,
        table: Vec<u8>,
    },
}

impl Space {
    pub fn components(&self) -> usize {
        match self {
            Self::Gray | Self::Indexed { .. } => 1,
            Self::Rgb | Self::Lab(..) => 3,
            Self::Cmyk => 4,
            Self::Tint(n) | Self::Ink { count: n, .. } => *n,
        }
    }

    pub fn resolve(
        pdf: &Pdf,
        object: &Object,
        resources: Option<&Dictionary>,
        depth: u8,
    ) -> Option<Self> {
        let (_, object) = pdf.dereference(object).ok()?;
        if let Ok(name) = object.as_name() {
            return Some(match name {
                b"DeviceGray" | b"G" | b"CalGray" => Self::Gray,
                b"DeviceRGB" | b"RGB" | b"CalRGB" => Self::Rgb,
                b"DeviceCMYK" | b"CMYK" => Self::Cmyk,
                name if depth < 4 => {
                    let spaces = resources?
                        .get_deref(b"ColorSpace", pdf)
                        .ok()?
                        .as_dict()
                        .ok()?;
                    return Self::resolve(pdf, spaces.get(name).ok()?, None, depth + 1);
                }
                _ => return None,
            });
        }
        let parts = object.as_array().ok()?;
        match parts.first()?.as_name().ok()? {
            b"ICCBased" => {
                let profile = pdf.dereference(parts.get(1)?).ok()?.1.as_stream().ok()?;
                match profile.dict.get_deref(b"N", pdf).ok().and_then(number)? as u8 {
                    1 => Some(Self::Gray),
                    3 => Some(Self::Rgb),
                    4 => Some(Self::Cmyk),
                    _ => None,
                }
            }
            b"Separation" => Some(Self::ink(pdf, parts, 1, resources, depth)),
            b"Lab" => {
                let about = pdf.dereference(parts.get(1)?).ok()?.1.as_dict().ok()?;
                let list = |key: &[u8]| -> Option<Vec<f64>> {
                    let list = about.get_deref(key, pdf).ok()?.as_array().ok()?;
                    Some(list.iter().filter_map(number).collect())
                };
                let range = list(b"Range").and_then(|v| v.try_into().ok());
                Some(Self::Lab(range.unwrap_or([-100.0, 100.0, -100.0, 100.0])))
            }
            b"DeviceN" => {
                let names = pdf.dereference(parts.get(1)?).ok()?.1.as_array().ok()?;
                (1..=8)
                    .contains(&names.len())
                    .then(|| Self::ink(pdf, parts, names.len(), resources, depth))
            }
            b"Indexed" | b"I" if depth < 4 => {
                let base = Self::resolve(pdf, parts.get(1)?, resources, depth + 1)?;
                let table = match pdf.dereference(parts.get(3)?).ok()?.1 {
                    Object::String(bytes, _) => bytes.clone(),
                    Object::Stream(s) => s.get_plain_content_with_limit(MAX_STREAM).ok()?,
                    _ => return None,
                };
                Some(Self::Indexed {
                    base: Box::new(base),
                    table,
                })
            }
            b"CalRGB" => Some(Self::Rgb),
            b"CalGray" => Some(Self::Gray),
            b"DeviceGray" | b"DeviceRGB" | b"DeviceCMYK" => {
                Self::resolve(pdf, parts.first()?, None, 4)
            }
            _ => None,
        }
    }

    /// The space of `count` inks. Without its function they are shown in gray.
    fn ink(
        pdf: &Pdf,
        parts: &[Object],
        count: usize,
        resources: Option<&Dictionary>,
        depth: u8,
    ) -> Self {
        let known = || {
            let base = Self::resolve(pdf, parts.get(2)?, resources, depth + 1)?;
            let function = Function::read(pdf, parts.get(3)?, 0)?;
            (depth < 4 && !matches!(base, Self::Indexed { .. })).then(|| Self::Ink {
                count,
                base: Box::new(base),
                function: Rc::new(function),
            })
        };
        known().unwrap_or(Self::Tint(count))
    }

    /// What the values of a picture stand for that says nothing about them.
    pub fn usual_range(&self, component: usize) -> (f64, f64) {
        match (self, component) {
            (Self::Lab(..), 0) => (0.0, 100.0),
            (Self::Lab(r), n) => (r[(n * 2 - 2).min(2)], r[(n * 2 - 1).min(3)]),
            _ => (0.0, 1.0),
        }
    }

    /// `values` are in `0.0..=1.0`, except for the index of an indexed space and for Lab.
    pub fn to_rgb(&self, values: &[f64]) -> [u8; 3] {
        let v = |i: usize| values.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0);
        let byte = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
        match self {
            Self::Gray => [byte(v(0)); 3],
            Self::Rgb => [byte(v(0)), byte(v(1)), byte(v(2))],
            Self::Cmyk => [0, 1, 2].map(|i| byte((1.0 - v(i)) * (1.0 - v(3)))),
            Self::Tint(n) => {
                let ink = (0..*n).map(v).fold(0.0, f64::max);
                [byte(1.0 - ink); 3]
            }
            Self::Ink { base, function, .. } => base.to_rgb(&function.call(values)),
            Self::Lab(range) => {
                let raw = |i: usize| values.get(i).copied().unwrap_or(0.0);
                let light = (raw(0).clamp(0.0, 100.0) + 16.0) / 116.0;
                let a = raw(1).clamp(range[0], range[1].max(range[0])) / 500.0;
                let b = raw(2).clamp(range[2], range[3].max(range[2])) / 200.0;
                let back = |t: f64| {
                    if t > 6.0 / 29.0 {
                        t.powi(3)
                    } else {
                        (t - 4.0 / 29.0) * 108.0 / 841.0
                    }
                };
                // As if the white of the paper were the white of the screen
                let x = back(light + a) * 0.9505;
                let y = back(light);
                let z = back(light - b) * 1.089;
                let bent = |v: f64| {
                    if v > 0.003_130_8 {
                        1.055 * v.powf(1.0 / 2.4) - 0.055
                    } else {
                        12.92 * v
                    }
                };
                [
                    3.2406 * x - 1.5372 * y - 0.4986 * z,
                    -0.9689 * x + 1.8758 * y + 0.0415 * z,
                    0.0557 * x - 0.204 * y + 1.057 * z,
                ]
                .map(|v| byte(bent(v)))
            }
            Self::Indexed { base, table } => {
                let n = base.components();
                let index = values.first().copied().unwrap_or(0.0).max(0.0) as usize;
                let entry: Vec<f64> = (0..n)
                    .map(|i| {
                        let share = f64::from(table.get(index * n + i).copied().unwrap_or(0));
                        let (lo, hi) = base.usual_range(i);
                        lo + share / 255.0 * (hi - lo)
                    })
                    .collect();
                base.to_rgb(&entry)
            }
        }
    }
}

fn get<'a>(pdf: &'a Pdf, dict: &'a Dictionary, long: &[u8], short: &[u8]) -> Option<&'a Object> {
    dict.get_deref(long, pdf)
        .or_else(|_| dict.get_deref(short, pdf))
        .ok()
}

/// Returns `None` for formats that cannot be converted.
pub(super) fn convert(
    pdf: &Pdf,
    stream: &Stream,
    resources: Option<&Dictionary>,
    fill: Color,
) -> Option<Picture> {
    let dict = &stream.dict;
    let size = |long, short| {
        get(pdf, dict, long, short)
            .and_then(number)
            .filter(|v| *v >= 1.0)
    };
    let width = size(b"Width", b"W")? as u32;
    let height = size(b"Height", b"H")? as u32;
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return None;
    }
    let is_mask = get(pdf, dict, b"ImageMask", b"IM")
        .and_then(|o| o.as_bool().ok())
        .unwrap_or(false);
    let filters: Vec<&[u8]> = match get(pdf, dict, b"Filter", b"F") {
        Some(Object::Name(n)) => vec![n],
        Some(Object::Array(list)) => list
            .iter()
            .filter_map(|o| pdf.dereference(o).ok()?.1.as_name().ok())
            .collect(),
        _ => Vec::new(),
    };
    let soft_mask = dict
        .get_deref(b"SMask", pdf)
        .and_then(Object::as_stream)
        .ok()
        .or_else(|| {
            dict.get_deref(b"Mask", pdf)
                .and_then(Object::as_stream)
                .ok()
        });

    if matches!(filters.last(), Some(&b"DCTDecode" | &b"DCT")) {
        let jpeg = if filters.len() == 1 {
            stream.content.clone()
        } else {
            let mut outer = stream.clone();
            let rest = filters[..filters.len() - 1]
                .iter()
                .map(|f| Object::Name(f.to_vec()))
                .collect();
            outer.dict.set("Filter", Object::Array(rest));
            outer.dict.remove(b"DecodeParms");
            outer.get_plain_content_with_limit(MAX_STREAM).ok()?
        };
        let decoded = || image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg).ok();
        if let Some(mask) = soft_mask {
            return png(&DynamicImage::ImageRgba8(with_mask(
                pdf,
                decoded()?.to_rgba8(),
                mask,
            )));
        }
        // CMYK pictures are unusual outside of print; other programs often cannot show them.
        let cmyk = get(pdf, dict, b"ColorSpace", b"CS")
            .and_then(|o| Space::resolve(pdf, o, resources, 0))
            .is_some_and(|s| s.components() == 4);
        if cmyk {
            return png(&DynamicImage::ImageRgb8(decoded()?.to_rgb8()));
        }
        return Some(Picture {
            bytes: jpeg,
            extension: "jpg",
        });
    }
    let data = if let [b"CCITTFaxDecode" | b"CCF"] = filters.as_slice() {
        fax(pdf, stream, width, height)?
    } else if filters.iter().any(|f| {
        matches!(
            *f,
            b"JPXDecode" | b"JBIG2Decode" | b"CCITTFaxDecode" | b"CCF"
        )
    }) {
        return None;
    } else {
        stream.get_plain_content_with_limit(MAX_STREAM).ok()?
    };
    let bits = if is_mask {
        1
    } else {
        size(b"BitsPerComponent", b"BPC").unwrap_or(8.0) as u32
    };
    if !matches!(bits, 1 | 2 | 4 | 8 | 16) {
        return None;
    }
    let decode: Vec<f64> = get(pdf, dict, b"Decode", b"D")
        .and_then(|o| o.as_array().ok())
        .map(|a| a.iter().filter_map(number).collect())
        .unwrap_or_default();

    if is_mask {
        let paint = u32::from(decode.first().is_some_and(|d| *d > 0.5));
        let samples = Samples::new(&data, width, 1, 1)?;
        let mut out = RgbaImage::new(width, height);
        for (x, y, pixel) in out.enumerate_pixels_mut() {
            let on = samples.get(x, y, 0) == paint;
            *pixel = Rgba([fill.r, fill.g, fill.b, if on { 255 } else { 0 }]);
        }
        return png(&DynamicImage::ImageRgba8(out));
    }

    let space =
        get(pdf, dict, b"ColorSpace", b"CS").and_then(|o| Space::resolve(pdf, o, resources, 0))?;
    let out = to_rgb_image(&data, width, height, bits, &space, &decode)?;
    let out = DynamicImage::ImageRgb8(out);
    match soft_mask {
        Some(mask) => png(&DynamicImage::ImageRgba8(with_mask(
            pdf,
            out.to_rgba8(),
            mask,
        ))),
        None => png(&out),
    }
}

/// Decodes the compression of scanned black and white pages into one bit per pixel.
fn fax(pdf: &Pdf, stream: &Stream, width: u32, height: u32) -> Option<Vec<u8>> {
    let settings = match get(pdf, &stream.dict, b"DecodeParms", b"DP") {
        Some(Object::Array(list)) => list
            .first()
            .and_then(|o| pdf.dereference(o).ok()?.1.as_dict().ok()),
        Some(object) => object.as_dict().ok(),
        None => None,
    };
    let value = |key: &[u8]| settings?.get_deref(key, pdf).ok();
    let is_set = |key: &[u8]| value(key).is_some_and(|o| o.as_bool().unwrap_or(false));
    let kind = value(b"K").and_then(number).unwrap_or(0.0);
    let columns = value(b"Columns").and_then(number).unwrap_or(1728.0) as u32;
    let columns16 = u16::try_from(columns).ok().filter(|c| *c > 0)?;
    let rows = u16::try_from(height).ok()?;
    let stride = (width as usize).div_ceil(8);
    // Without this setting, 0 is black.
    let black_is_1 = is_set(b"BlackIs1");
    let mut out = Vec::with_capacity(stride * height as usize);
    let mut line = |changes: &[u16]| {
        if out.len() >= stride * height as usize {
            return;
        }
        let start = out.len();
        out.resize(start + stride, if black_is_1 { 0_u8 } else { 0xFF });
        for (x, color) in fax::decoder::pels(changes, columns16)
            .take(width as usize)
            .enumerate()
        {
            if color == fax::Color::Black {
                out[start + x / 8] ^= 0x80 >> (x % 8);
            }
        }
    };
    let data = stream.content.iter().copied();
    // Damaged data still shows what was decoded before the damage.
    if kind < 0.0 {
        let _ = fax::decoder::decode_g4(data, columns16, Some(rows), &mut line);
    } else if kind == 0.0 {
        let _ = fax::decoder::decode_g3(data, &mut line);
    } else {
        return None;
    }
    while !out.is_empty() && out.len() < stride * height as usize {
        out.push(if black_is_1 { 0 } else { 0xFF });
    }
    (!out.is_empty()).then_some(out)
}

struct Samples<'d> {
    data: &'d [u8],
    stride: usize,
    components: usize,
    bits: usize,
}

impl<'d> Samples<'d> {
    fn new(data: &'d [u8], width: u32, components: usize, bits: u32) -> Option<Self> {
        let bits = bits as usize;
        let stride = (width as usize * components * bits).div_ceil(8);
        // Damaged files may lack the last rows, but not everything.
        (data.len() >= stride).then_some(Self {
            data,
            stride,
            components,
            bits,
        })
    }

    fn get(&self, x: u32, y: u32, component: usize) -> u32 {
        let bit = (x as usize * self.components + component) * self.bits;
        let at = y as usize * self.stride + bit / 8;
        let Some(byte) = self.data.get(at) else {
            return 0;
        };
        match self.bits {
            8 => u32::from(*byte),
            16 => u32::from(*byte) << 8 | u32::from(self.data.get(at + 1).copied().unwrap_or(0)),
            bits => u32::from(*byte) >> (8 - bits - bit % 8) & ((1 << bits) - 1),
        }
    }
}

fn to_rgb_image(
    data: &[u8],
    width: u32,
    height: u32,
    bits: u32,
    space: &Space,
    decode: &[f64],
) -> Option<RgbImage> {
    let n = space.components();
    let samples = Samples::new(data, width, n, bits)?;
    let max = f64::from((1_u32 << bits) - 1);
    let indexed = matches!(space, Space::Indexed { .. });
    let mut out = RgbImage::new(width, height);
    let mut values = vec![0.0; n];
    // Some colors take long to work out, and most come up again and again.
    let is_slow = matches!(space, Space::Ink { .. } | Space::Lab(_));
    let mut known: HashMap<Vec<u32>, [u8; 3]> = HashMap::new();
    let mut raws = vec![0; n];
    for (x, y, pixel) in out.enumerate_pixels_mut() {
        for (c, raw) in raws.iter_mut().enumerate() {
            *raw = samples.get(x, y, c);
        }
        if is_slow && let Some(color) = known.get(&raws) {
            *pixel = Rgb(*color);
            continue;
        }
        for (c, value) in values.iter_mut().enumerate() {
            let raw = f64::from(raws[c]);
            *value = match (decode.get(2 * c), decode.get(2 * c + 1)) {
                (Some(lo), Some(hi)) => lo + raw / max * (hi - lo),
                _ if indexed => raw,
                _ => {
                    let (lo, hi) = space.usual_range(c);
                    lo + raw / max * (hi - lo)
                }
            };
        }
        *pixel = Rgb(space.to_rgb(&values));
        if is_slow && known.len() < 200_000 {
            known.insert(raws.clone(), pixel.0);
        }
    }
    Some(out)
}

fn with_mask(pdf: &Pdf, mut picture: RgbaImage, mask: &Stream) -> RgbaImage {
    let stencil = mask
        .dict
        .get_deref(b"ImageMask", pdf)
        .and_then(Object::as_bool)
        .unwrap_or(false);
    let value = |key: &[u8]| mask.dict.get_deref(key, pdf).ok().and_then(number);
    let (Some(w), Some(h)) = (value(b"Width"), value(b"Height")) else {
        return picture;
    };
    let (w, h) = (w as u32, h as u32);
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return picture;
    }
    let bits = if stencil {
        1
    } else {
        value(b"BitsPerComponent").unwrap_or(8.0) as u32
    };
    let is_jpeg = mask.filters().is_ok_and(|f| f == [b"DCTDecode"]);
    let alpha: Option<GrayImage> = if is_jpeg {
        image::load_from_memory(&mask.content)
            .ok()
            .map(|i| i.to_luma8())
    } else {
        mask.get_plain_content_with_limit(MAX_STREAM)
            .ok()
            .and_then(|data| {
                let own = mask.dict.get_deref(b"Decode", pdf);
                let own = own.and_then(Object::as_array).ok();
                let mut decode: Vec<f64> = own
                    .map(|list| list.iter().filter_map(number).collect())
                    .filter(|list: &Vec<f64>| list.len() == 2)
                    .unwrap_or_else(|| vec![0.0, 1.0]);
                // Black is where a stencil lets paint through.
                if stencil {
                    decode.reverse();
                }
                let rgb = to_rgb_image(&data, w, h, bits.clamp(1, 16), &Space::Gray, &decode)?;
                Some(DynamicImage::ImageRgb8(rgb).to_luma8())
            })
    };
    let Some(alpha) = alpha else {
        return picture;
    };
    // A mask is often finer than the picture, for example for scanned text.
    if u64::from(alpha.width()) * u64::from(alpha.height())
        > u64::from(picture.width()) * u64::from(picture.height())
    {
        picture = image::imageops::resize(
            &picture,
            alpha.width(),
            alpha.height(),
            image::imageops::FilterType::Triangle,
        );
    }
    let (pw, ph) = picture.dimensions();
    let (aw, ah) = alpha.dimensions();
    for (x, y, pixel) in picture.enumerate_pixels_mut() {
        let ax = (u64::from(x) * u64::from(aw) / u64::from(pw)) as u32;
        let ay = (u64::from(y) * u64::from(ah) / u64::from(ph)) as u32;
        pixel.0[3] = alpha.get_pixel(ax, ay).0[0];
    }
    picture
}

fn png(picture: &DynamicImage) -> Option<Picture> {
    let mut bytes = Vec::new();
    picture
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .ok()?;
    Some(Picture {
        bytes,
        extension: "png",
    })
}
