#![forbid(unsafe_code)]

mod shared;

pub use shared::{Files, SharedMap};

use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Lets a program without a window of its own run without one on Windows, where it would show an
/// empty black one for a moment.
pub fn without_console(command: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Exact 1/20th of a typographic point (`1 inch = 1440 Twips`, `1 pt = 20 Twips`).
/// All document layout geometry uses integer Twips to prevent floating-point drift.
#[derive(
    Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Twip(pub i32);

impl Twip {
    pub const ZERO: Self = Self(0);
    pub const PER_PT: i32 = 20;
    pub const PER_INCH: i32 = 1440;
    pub const LETTER_WIDTH: Self = Self(12_240); // 8.5 in
    pub const LETTER_HEIGHT: Self = Self(15_840); // 11.0 in
    pub const A4_WIDTH: Self = Self(11_906); // 210 mm
    pub const A4_HEIGHT: Self = Self(16_838); // 297 mm
    pub const DEFAULT_MARGIN: Self = Self(1440); // 1.0 in
    pub const DEFAULT_TAB_STOP: Self = Self(720); // 0.5 in
    pub const DEFAULT_HEADER_FOOTER_DIST: Self = Self(720); // 0.5 in

    #[inline]
    pub const fn from_pt(pt: i32) -> Self {
        Self(pt.saturating_mul(Self::PER_PT))
    }

    #[inline]
    pub fn from_pt_f64(pt: f64) -> Self {
        if !pt.is_finite() {
            return Self::ZERO;
        }
        let scaled = (pt * f64::from(Self::PER_PT)).round();
        let clamped = scaled.clamp(f64::from(i32::MIN), f64::from(i32::MAX));
        Self(clamped as i32)
    }

    #[inline]
    pub fn from_inches(inches: f64) -> Self {
        if !inches.is_finite() {
            return Self::ZERO;
        }
        let scaled = (inches * f64::from(Self::PER_INCH)).round();
        let clamped = scaled.clamp(f64::from(i32::MIN), f64::from(i32::MAX));
        Self(clamped as i32)
    }

    #[inline]
    pub fn from_cm(cm: f64) -> Self {
        Self::from_inches(cm / 2.54)
    }

    #[inline]
    pub const fn from_half_pt(hp: HalfPt) -> Self {
        Self((hp.0 as i32).saturating_mul(10))
    }

    #[inline]
    pub const fn to_pt_f32(self) -> f32 {
        self.0 as f32 / 20.0
    }

    #[inline]
    pub const fn to_pt_f64(self) -> f64 {
        self.0 as f64 / 20.0
    }

    #[inline]
    pub const fn to_px_f32(self, dpi: f32) -> f32 {
        (self.0 as f32) * dpi / 1440.0
    }

    #[inline]
    pub fn from_px_f32(px: f32, dpi: f32) -> Self {
        if !px.is_finite() || !dpi.is_finite() || dpi <= 0.0 {
            return Self::ZERO;
        }
        let twips = (f64::from(px) * 1440.0 / f64::from(dpi)).round();
        Self(twips.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32)
    }

    #[inline]
    pub const fn saturating_add(self, rhs: Self) -> Self {
        Self(self.0.saturating_add(rhs.0))
    }

    #[inline]
    pub const fn saturating_sub(self, rhs: Self) -> Self {
        Self(self.0.saturating_sub(rhs.0))
    }

    #[inline]
    pub const fn saturating_mul(self, factor: i32) -> Self {
        Self(self.0.saturating_mul(factor))
    }

    #[inline]
    pub const fn max_zero(self) -> Self {
        if self.0 < 0 { Self::ZERO } else { self }
    }

    #[inline]
    pub const fn clamp_range(self, min: Self, max: Self) -> Self {
        if self.0 < min.0 {
            min
        } else if self.0 > max.0 {
            max
        } else {
            self
        }
    }
}

impl Add for Twip {
    type Output = Self;
    #[inline]
    fn add(self, rhs: Self) -> Self {
        self.saturating_add(rhs)
    }
}

impl AddAssign for Twip {
    #[inline]
    fn add_assign(&mut self, rhs: Self) {
        *self = self.saturating_add(rhs);
    }
}

impl Sub for Twip {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: Self) -> Self {
        self.saturating_sub(rhs)
    }
}

impl SubAssign for Twip {
    #[inline]
    fn sub_assign(&mut self, rhs: Self) {
        *self = self.saturating_sub(rhs);
    }
}

impl Neg for Twip {
    type Output = Self;
    #[inline]
    fn neg(self) -> Self {
        Self(self.0.saturating_neg())
    }
}

/// English Metric Unit (`1 inch = 914,400 EMU`, `1 Twip = 635 EMU`, `1 pt = 12,700 EMU`).
#[derive(
    Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Emu(pub i64);

impl Emu {
    pub const ZERO: Self = Self(0);
    pub const PER_TWIP: i64 = 635;
    pub const PER_PT: i64 = 12_700;
    pub const PER_INCH: i64 = 914_400;

    #[inline]
    pub const fn from_twip(t: Twip) -> Self {
        Self((t.0 as i64).saturating_mul(Self::PER_TWIP))
    }

    #[inline]
    pub const fn to_twip(self) -> Twip {
        let twips = self.0 / Self::PER_TWIP;
        if twips > i32::MAX as i64 {
            Twip(i32::MAX)
        } else if twips < i32::MIN as i64 {
            Twip(i32::MIN)
        } else {
            Twip(twips as i32)
        }
    }

    #[inline]
    pub fn from_inches(inches: f64) -> Self {
        if !inches.is_finite() {
            return Self::ZERO;
        }
        let val = (inches * (Self::PER_INCH as f64)).round();
        Self(val.clamp(i64::MIN as f64, i64::MAX as f64) as i64)
    }
}

/// Font size in half-points (`11 pt = HalfPt(22)`), matching OOXML `w:sz`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct HalfPt(pub u16);

impl HalfPt {
    pub const DEFAULT_BODY: Self = Self(22); // 11pt

    #[inline]
    pub const fn from_pt(pt: u16) -> Self {
        Self(pt.saturating_mul(2))
    }

    #[inline]
    pub const fn to_pt_f32(self) -> f32 {
        self.0 as f32 / 2.0
    }

    #[inline]
    pub const fn to_twip(self) -> Twip {
        Twip::from_half_pt(self)
    }
}

impl Default for HalfPt {
    fn default() -> Self {
        Self::DEFAULT_BODY
    }
}

/// Border width in eighth-points (`1 pt = EighthPt(8)`), matching OOXML border `w:sz`.
#[derive(
    Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct EighthPt(pub u16);

impl EighthPt {
    #[inline]
    pub const fn to_pt_f32(self) -> f32 {
        self.0 as f32 / 8.0
    }

    #[inline]
    pub const fn to_twip(self) -> Twip {
        // 1 pt = 20 twips => 1/8 pt = 2.5 twips -> round to nearest twip
        Twip(((self.0 as i32).saturating_mul(5) + 1) / 2)
    }
}

/// Proportional line spacing in 1/240ths of a single line (`240 = 1.0x`, `360 = 1.5x`, `480 = 2.0x`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Line240(pub i32);

impl Line240 {
    pub const SINGLE: Self = Self(240);
    pub const ONE_POINT_ONE_FIVE: Self = Self(276);
    pub const ONE_HALF: Self = Self(360);
    pub const DOUBLE: Self = Self(480);

    #[inline]
    pub const fn multiplier(self) -> f32 {
        self.0 as f32 / 240.0
    }
}

impl Default for Line240 {
    fn default() -> Self {
        Self::SINGLE
    }
}

/// Percentage in 1/50ths of a percent (`5000 = 100%`), matching OOXML `w:type="pct"`.
#[derive(
    Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Pct50(pub i32);

impl Pct50 {
    pub const FULL: Self = Self(5000);

    #[inline]
    pub const fn apply_to(self, total: Twip) -> Twip {
        let num = (total.0 as i64).saturating_mul(self.0 as i64);
        let res = num / 5000;
        if res > i32::MAX as i64 {
            Twip(i32::MAX)
        } else if res < i32::MIN as i64 {
            Twip(i32::MIN)
        } else {
            Twip(res as i32)
        }
    }
}

/// RGBA sRGB color.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);
    pub const LINK_BLUE: Self = Self::rgb(0x05, 0x63, 0xC1);
    pub const SELECTION_BLUE: Self = Self::rgba(0x2B, 0x57, 0x9A, 0x55);

    #[inline]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    #[inline]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn from_hex(hex: &str) -> Option<Self> {
        let s = hex.trim().trim_start_matches('#');
        match s.len() {
            6 => {
                let r = u8::from_str_radix(&s[0..2], 16).ok()?;
                let g = u8::from_str_radix(&s[2..4], 16).ok()?;
                let b = u8::from_str_radix(&s[4..6], 16).ok()?;
                Some(Self::rgb(r, g, b))
            }
            8 => {
                let r = u8::from_str_radix(&s[0..2], 16).ok()?;
                let g = u8::from_str_radix(&s[2..4], 16).ok()?;
                let b = u8::from_str_radix(&s[4..6], 16).ok()?;
                let a = u8::from_str_radix(&s[6..8], 16).ok()?;
                Some(Self::rgba(r, g, b, a))
            }
            _ => None,
        }
    }

    pub fn to_hex_rgb(self) -> String {
        format!("{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Red, green and blue from 0 to 1.
    #[must_use]
    pub fn parts(self) -> [f64; 3] {
        [self.r, self.g, self.b].map(|v| f64::from(v) / 255.0)
    }

    #[must_use]
    pub fn from_parts(parts: [f64; 3]) -> Self {
        let [r, g, b] = parts.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8);
        Self::rgb(r, g, b)
    }

    /// Applies `themeTint` and `themeShade`: they scale the lightness and keep the hue.
    #[must_use]
    pub fn apply_tint_shade(self, tint: Option<u8>, shade: Option<u8>) -> Self {
        if tint.is_none() && shade.is_none() {
            return self;
        }
        let [h, s, mut l] = rgb_to_hsl(self.parts());
        if let Some(tint) = tint {
            let keep = f64::from(tint) / 255.0;
            l = l * keep + 1.0 - keep;
        }
        if let Some(shade) = shade {
            l *= f64::from(shade) / 255.0;
        }
        Self {
            a: self.a,
            ..Self::from_parts(hsl_to_rgb([h, s, l]))
        }
    }
}

/// Hue, saturation and lightness, all from 0 to 1.
#[must_use]
pub fn rgb_to_hsl([r, g, b]: [f64; 3]) -> [f64; 3] {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let light = f64::midpoint(max, min);
    let spread = max - min;
    if spread < 1e-9 {
        return [0.0, 0.0, light];
    }
    let saturation = spread / (1.0 - (2.0 * light - 1.0).abs()).max(1e-9);
    let sector = if r >= g && r >= b {
        ((g - b) / spread).rem_euclid(6.0)
    } else if g >= b {
        (b - r) / spread + 2.0
    } else {
        (r - g) / spread + 4.0
    };
    [sector / 6.0, saturation.min(1.0), light]
}

#[must_use]
pub fn hsl_to_rgb([h, s, l]: [f64; 3]) -> [f64; 3] {
    let chroma = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let sector = h.rem_euclid(1.0) * 6.0;
    let second = chroma * (1.0 - (sector.rem_euclid(2.0) - 1.0).abs());
    let parts = match sector as u8 {
        0 => [chroma, second, 0.0],
        1 => [second, chroma, 0.0],
        2 => [0.0, chroma, second],
        3 => [0.0, second, chroma],
        4 => [second, 0.0, chroma],
        _ => [chroma, 0.0, second],
    };
    parts.map(|v| v + l - chroma / 2.0)
}

impl Default for Color {
    fn default() -> Self {
        Self::BLACK
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PointTwip {
    pub x: Twip,
    pub y: Twip,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SizeTwip {
    pub width: Twip,
    pub height: Twip,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RectTwip {
    pub x: Twip,
    pub y: Twip,
    pub width: Twip,
    pub height: Twip,
}

impl RectTwip {
    #[inline]
    pub const fn new(x: Twip, y: Twip, width: Twip, height: Twip) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[must_use]
    pub const fn translate(self, dx: Twip, dy: Twip) -> Self {
        Self {
            x: self.x.saturating_add(dx),
            y: self.y.saturating_add(dy),
            ..self
        }
    }

    /// The smallest rectangle around both.
    #[must_use]
    pub fn union(self, other: Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let right = self.right().max(other.right());
        let bottom = self.bottom().max(other.bottom());
        Self::new(x, y, right - x, bottom - y)
    }

    #[inline]
    pub const fn right(self) -> Twip {
        self.x.saturating_add(self.width)
    }

    #[inline]
    pub const fn bottom(self) -> Twip {
        self.y.saturating_add(self.height)
    }

    #[inline]
    pub const fn contains(self, pt: PointTwip) -> bool {
        pt.x.0 >= self.x.0
            && pt.x.0 <= self.right().0
            && pt.y.0 >= self.y.0
            && pt.y.0 <= self.bottom().0
    }
}

/// Deterministic structural node identifier (ordered for reproducible serialization & Undo/WAL).
#[derive(
    Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct NodeId(pub u64);

/// Monotonic document revision counter.
#[derive(
    Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct RevisionId(pub u64);

impl RevisionId {
    #[inline]
    pub const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

/// Identifies which document story a position belongs to.
#[derive(
    Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum StoryId {
    #[default]
    Body,
    Header(u32),
    Footer(u32),
    Footnote(u32),
    Endnote(u32),
    Comment(u32),
}

/// Caret visual affinity at soft line-wrap boundaries.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CaretAffinity {
    /// End of the preceding wrapped line.
    Upstream,
    /// Start of the following wrapped line (default).
    #[default]
    Downstream,
}

#[derive(Debug, Error)]
pub enum PrimitiveError {
    #[error("invalid hex color string: `{0}`")]
    InvalidHexColor(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TC-DOM-001: Twip & EMU Exact Conversions + overflow saturation.
    #[test]
    fn tc_dom_001_twip_and_emu_exact_conversions() {
        assert_eq!(Twip::from_inches(1.0), Twip(1440));
        assert_eq!(Twip::from_pt(12), Twip(240));
        assert_eq!(Twip::from_half_pt(HalfPt(23)), Twip(230)); // 11.5 pt = 230 twips
        assert_eq!(HalfPt(23).to_pt_f32(), 11.5);
        assert_eq!(EighthPt(12).to_twip(), Twip(30)); // 1.5 pt = 30 twips
        assert_eq!(Twip::from_cm(2.54), Twip(1440));

        // EMU exact round-trip
        let one_inch_emu = Emu::from_inches(1.0);
        assert_eq!(one_inch_emu, Emu(914_400));
        assert_eq!(one_inch_emu.to_twip(), Twip(1440));
        assert_eq!(Emu::from_twip(Twip(1440)), Emu(914_400));

        // Saturation safety (no overflow panics)
        assert_eq!(Twip(i32::MAX) + Twip(100), Twip(i32::MAX));
        assert_eq!(Twip(i32::MIN) - Twip(100), Twip(i32::MIN));
        assert_eq!(Twip::from_pt_f64(f64::INFINITY), Twip::ZERO);
        assert_eq!(Twip::from_pt_f64(f64::NAN), Twip::ZERO);
        assert_eq!(Twip::from_inches(1e20), Twip(i32::MAX));

        // Percentage math
        assert_eq!(Pct50(2500).apply_to(Twip(10_000)), Twip(5_000));
        assert_eq!(Pct50::FULL.apply_to(Twip(9_360)), Twip(9_360));

        // Color hex & tint/shade
        let blue = Color::from_hex("#2B579A").unwrap();
        assert_eq!(blue.to_hex_rgb(), "2B579A");
        let darker = blue.apply_tint_shade(None, Some(128));
        assert!(darker.r < blue.r && darker.b < blue.b);
        let lighter = blue.apply_tint_shade(Some(128), None);
        assert!(lighter.r > blue.r && lighter.b > blue.b);
    }

    /// Shades as Word shows them for "Lighter 60%" and the like.
    #[test]
    fn shades_of_theme_colors_match_word() {
        for (base, tint, shade, word) in [
            ("44546A", Some(0x99), None, "8496B0"),
            ("44546A", Some(0x66), None, "ADB9CA"),
            ("44546A", None, Some(0x80), "222A35"),
            ("4472C4", Some(0x66), None, "B4C6E7"),
            ("4472C4", None, Some(0xBF), "2F5496"),
            ("000000", Some(0xA6), None, "595959"),
            ("FFFFFF", None, Some(0xD9), "D9D9D9"),
        ] {
            let ours = Color::from_hex(base).unwrap().apply_tint_shade(tint, shade);
            let word = Color::from_hex(word).unwrap();
            for (a, b) in ours.parts().into_iter().zip(word.parts()) {
                assert!((a - b).abs() < 1.5 / 255.0, "{base}: {ours:?} {word:?}");
            }
        }
    }
}
