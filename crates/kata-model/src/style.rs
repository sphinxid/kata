use std::collections::{BTreeMap, BTreeSet};

use crate::asian::AsianRules;
use crate::typography::Typography;
use kata_primitives::{Color, EighthPt, HalfPt, Line240, Twip};
use serde::{Deserialize, Serialize};

use crate::numbering::ListRef;
use crate::shape::TextEffects;

/// OOXML boolean toggle property obeying Word's XOR inheritance rules.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToggleProp {
    #[default]
    Inherit,
    /// `<w:b/>` or `<w:b w:val="1"/>`: participates in style-level XOR toggle semantics.
    ToggleOn,
    /// `<w:b w:val="0"/>`: explicitly forces off regardless of inherited state.
    ForceOff,
}

impl ToggleProp {
    /// Applies a style-level toggle layer using Word's XOR semantics (ECMA-376 §17.7.3).
    #[inline]
    pub const fn apply_style_xor(current: bool, layer: Self) -> bool {
        match layer {
            Self::Inherit => current,
            Self::ToggleOn => !current,
            Self::ForceOff => false,
        }
    }

    /// Applies a direct run-level property override.
    /// Per Word behavior: direct formatting sets explicit true/false (or inherits).
    #[inline]
    pub const fn apply_direct(current: bool, direct: Self) -> bool {
        match direct {
            Self::Inherit => current,
            Self::ToggleOn => true,
            Self::ForceOff => false,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ThemeColorSlot {
    Dark1,
    Light1,
    Dark2,
    Light2,
    Accent1,
    Accent2,
    Accent3,
    Accent4,
    Accent5,
    Accent6,
    Hyperlink,
    FollowedHyperlink,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ThemeFontSlot {
    MajorAscii,
    MinorAscii,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ColorValue {
    Auto,
    Rgb(Color),
    Theme {
        slot: ThemeColorSlot,
        tint: Option<u8>,
        shade: Option<u8>,
    },
}

impl ColorValue {
    pub fn resolve(&self, theme: &Theme, default_color: Color) -> Color {
        match self {
            Self::Auto => default_color,
            Self::Rgb(c) => *c,
            Self::Theme { slot, tint, shade } => {
                theme.colors.get(*slot).apply_tint_shade(*tint, *shade)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FontRef {
    Direct(String),
    Theme(ThemeFontSlot),
}

impl FontRef {
    pub fn resolve<'a>(&'a self, theme: &'a Theme) -> &'a str {
        match self {
            Self::Direct(name) => name.as_str(),
            Self::Theme(ThemeFontSlot::MajorAscii) => theme.fonts.major_latin.as_str(),
            Self::Theme(ThemeFontSlot::MinorAscii) => theme.fonts.minor_latin.as_str(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeColorScheme {
    pub dark1: Color,
    pub light1: Color,
    pub dark2: Color,
    pub light2: Color,
    pub accent1: Color,
    pub accent2: Color,
    pub accent3: Color,
    pub accent4: Color,
    pub accent5: Color,
    pub accent6: Color,
    pub hyperlink: Color,
    pub followed_hyperlink: Color,
}

impl Default for ThemeColorScheme {
    fn default() -> Self {
        // Default Microsoft Office theme palette
        Self {
            dark1: Color::BLACK,
            light1: Color::WHITE,
            dark2: Color::rgb(0x44, 0x54, 0x6A),
            light2: Color::rgb(0xE7, 0xE6, 0xE6),
            accent1: Color::rgb(0x2F, 0x54, 0x96),
            accent2: Color::rgb(0xED, 0x7D, 0x31),
            accent3: Color::rgb(0xA5, 0xA5, 0xA5),
            accent4: Color::rgb(0xFF, 0xC0, 0x00),
            accent5: Color::rgb(0x5B, 0x9B, 0xD5),
            accent6: Color::rgb(0x70, 0xAD, 0x47),
            hyperlink: Color::LINK_BLUE,
            followed_hyperlink: Color::rgb(0x95, 0x4F, 0x72),
        }
    }
}

impl ThemeColorScheme {
    pub fn get(&self, slot: ThemeColorSlot) -> Color {
        match slot {
            ThemeColorSlot::Dark1 => self.dark1,
            ThemeColorSlot::Light1 => self.light1,
            ThemeColorSlot::Dark2 => self.dark2,
            ThemeColorSlot::Light2 => self.light2,
            ThemeColorSlot::Accent1 => self.accent1,
            ThemeColorSlot::Accent2 => self.accent2,
            ThemeColorSlot::Accent3 => self.accent3,
            ThemeColorSlot::Accent4 => self.accent4,
            ThemeColorSlot::Accent5 => self.accent5,
            ThemeColorSlot::Accent6 => self.accent6,
            ThemeColorSlot::Hyperlink => self.hyperlink,
            ThemeColorSlot::FollowedHyperlink => self.followed_hyperlink,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeFontScheme {
    pub major_latin: String,
    pub minor_latin: String,
}

impl Default for ThemeFontScheme {
    fn default() -> Self {
        Self {
            major_latin: "Liberation Sans".to_string(),
            minor_latin: "Liberation Sans".to_string(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Theme {
    pub name: String,
    pub colors: ThemeColorScheme,
    pub fonts: ThemeFontScheme,
}

impl Theme {
    pub fn office_default() -> Self {
        Self {
            name: "Office".to_string(),
            colors: ThemeColorScheme::default(),
            fonts: ThemeFontScheme::default(),
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UnderlineStyle {
    #[default]
    None,
    Single,
    Double,
    Thick,
    Dotted,
    Dashed,
    Wave,
    /// Under the words only, not under the room between them.
    Words,
    DottedHeavy,
    DashedHeavy,
    LongDash,
    LongDashHeavy,
    DotDash,
    DotDashHeavy,
    DotDotDash,
    DotDotDashHeavy,
    WaveHeavy,
    WaveDouble,
}

impl UnderlineStyle {
    /// Every style with its name in files and on the screen.
    pub const ALL: [(Self, &'static str, &'static str); 18] = [
        (Self::None, "none", "(none)"),
        (Self::Words, "words", "Words only"),
        (Self::Single, "single", "Single"),
        (Self::Double, "double", "Double"),
        (Self::Thick, "thick", "Thick"),
        (Self::Dotted, "dotted", "Dotted"),
        (Self::DottedHeavy, "dottedHeavy", "Dotted, thick"),
        (Self::Dashed, "dash", "Dashes"),
        (Self::DashedHeavy, "dashedHeavy", "Dashes, thick"),
        (Self::LongDash, "dashLong", "Long dashes"),
        (Self::LongDashHeavy, "dashLongHeavy", "Long dashes, thick"),
        (Self::DotDash, "dotDash", "Dot dash"),
        (Self::DotDashHeavy, "dashDotHeavy", "Dot dash, thick"),
        (Self::DotDotDash, "dotDotDash", "Dot dot dash"),
        (
            Self::DotDotDashHeavy,
            "dashDotDotHeavy",
            "Dot dot dash, thick",
        ),
        (Self::Wave, "wave", "Wave"),
        (Self::WaveHeavy, "wavyHeavy", "Wave, thick"),
        (Self::WaveDouble, "wavyDouble", "Double wave"),
    ];

    pub fn word_name(self) -> &'static str {
        let found = Self::ALL.iter().find(|(style, ..)| *style == self);
        found.map_or("single", |(_, name, _)| name)
    }

    pub fn from_word_name(name: &str) -> Self {
        let found = Self::ALL.iter().find(|(_, word, _)| *word == name);
        found.map_or(Self::Single, |(style, ..)| *style)
    }
}

/// A small mark above or below each character, as used for stress in Chinese and Japanese.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EmphasisMark {
    #[default]
    None,
    Dot,
    Comma,
    Circle,
    UnderDot,
}

impl EmphasisMark {
    pub const ALL: [(Self, &'static str, &'static str); 5] = [
        (Self::None, "none", "(none)"),
        (Self::Dot, "dot", "Dot above"),
        (Self::Comma, "comma", "Comma above"),
        (Self::Circle, "circle", "Circle above"),
        (Self::UnderDot, "underDot", "Dot below"),
    ];
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VerticalAlign {
    #[default]
    Baseline,
    Superscript,
    Subscript,
}

/// Sparse character/run properties participating in style cascade inheritance.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RunProps {
    pub char_style: Option<String>,
    pub font: Option<FontRef>,
    pub size: Option<HalfPt>,
    pub bold: ToggleProp,
    pub italic: ToggleProp,
    pub underline: Option<UnderlineStyle>,
    pub underline_color: Option<ColorValue>,
    pub strike: ToggleProp,
    pub double_strike: ToggleProp,
    pub all_caps: ToggleProp,
    pub small_caps: ToggleProp,
    pub vanish: ToggleProp,
    pub color: Option<ColorValue>,
    pub highlight: Option<Color>,
    pub vertical_align: Option<VerticalAlign>,
    pub lang: Option<String>,
    /// Extra room after every character; negative moves them closer together.
    #[serde(default)]
    pub spacing: Option<Twip>,
    #[serde(default)]
    pub effects: Option<Box<TextEffects>>,
    /// Width of the letters in percent.
    #[serde(default)]
    pub scale: Option<u16>,
    /// How far the text is above the baseline.
    #[serde(default)]
    pub raise: Option<Twip>,
    #[serde(default)]
    pub border: Option<BorderSpec>,
    /// `Auto` takes away the shading of a style.
    #[serde(default)]
    pub shading: Option<ColorValue>,
    #[serde(default)]
    pub emphasis: Option<EmphasisMark>,
    #[serde(default)]
    pub emboss: ToggleProp,
    #[serde(default)]
    pub engrave: ToggleProp,
    #[serde(default)]
    pub outline: ToggleProp,
    #[serde(default)]
    pub shadow: ToggleProp,
    /// Font for Chinese, Japanese and Korean characters.
    #[serde(default)]
    pub asian_font: Option<FontRef>,
    /// Font for scripts such as Arabic and Hebrew.
    #[serde(default)]
    pub complex_font: Option<FontRef>,
    /// Settings that are kept for other programs: the name of the element and its attributes.
    #[serde(default)]
    pub extras: BTreeMap<String, String>,
}

impl RunProps {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Merges direct formatting delta onto `self`.
    pub fn apply_delta(&mut self, delta: &Self) {
        if delta.char_style.is_some() {
            self.char_style.clone_from(&delta.char_style);
        }
        if delta.font.is_some() {
            self.font.clone_from(&delta.font);
        }
        if delta.size.is_some() {
            self.size = delta.size;
        }
        if delta.bold != ToggleProp::Inherit {
            self.bold = delta.bold;
        }
        if delta.italic != ToggleProp::Inherit {
            self.italic = delta.italic;
        }
        if delta.underline.is_some() {
            self.underline = delta.underline;
        }
        if delta.underline_color.is_some() {
            self.underline_color.clone_from(&delta.underline_color);
        }
        if delta.strike != ToggleProp::Inherit {
            self.strike = delta.strike;
        }
        if delta.double_strike != ToggleProp::Inherit {
            self.double_strike = delta.double_strike;
        }
        if delta.all_caps != ToggleProp::Inherit {
            self.all_caps = delta.all_caps;
        }
        if delta.small_caps != ToggleProp::Inherit {
            self.small_caps = delta.small_caps;
        }
        if delta.vanish != ToggleProp::Inherit {
            self.vanish = delta.vanish;
        }
        if delta.color.is_some() {
            self.color.clone_from(&delta.color);
            // A plain colour takes the place of a gradient.
            if let Some(effects) = &mut self.effects {
                effects.fill = None;
            }
        }
        if delta.effects.is_some() {
            self.effects.clone_from(&delta.effects);
        }
        if delta.highlight.is_some() {
            self.highlight = delta.highlight;
        }
        if delta.vertical_align.is_some() {
            self.vertical_align = delta.vertical_align;
        }
        if delta.lang.is_some() {
            self.lang.clone_from(&delta.lang);
        }
        if delta.spacing.is_some() {
            self.spacing = delta.spacing;
        }
        if delta.scale.is_some() {
            self.scale = delta.scale;
        }
        if delta.raise.is_some() {
            self.raise = delta.raise;
        }
        if delta.border.is_some() {
            self.border.clone_from(&delta.border);
        }
        if delta.shading.is_some() {
            self.shading.clone_from(&delta.shading);
        }
        if delta.emphasis.is_some() {
            self.emphasis = delta.emphasis;
        }
        for (own, new) in [
            (&mut self.emboss, delta.emboss),
            (&mut self.engrave, delta.engrave),
            (&mut self.outline, delta.outline),
            (&mut self.shadow, delta.shadow),
        ] {
            if new != ToggleProp::Inherit {
                *own = new;
            }
        }
        if delta.asian_font.is_some() {
            self.asian_font.clone_from(&delta.asian_font);
        }
        if delta.complex_font.is_some() {
            self.complex_font.clone_from(&delta.complex_font);
        }
        for (name, value) in &delta.extras {
            self.extras.insert(name.clone(), value.clone());
        }
    }
}

/// Fully resolved concrete run properties consumed by `kata-layout`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ResolvedRunProps {
    pub font_family: String,
    pub size: HalfPt,
    pub bold: bool,
    pub italic: bool,
    pub underline: UnderlineStyle,
    pub underline_color: Color,
    pub strike: bool,
    pub double_strike: bool,
    pub all_caps: bool,
    pub small_caps: bool,
    pub vanish: bool,
    pub color: Color,
    /// Nobody chose the colour: black, or white on something dark.
    #[serde(default)]
    pub auto_color: bool,
    pub highlight: Option<Color>,
    pub vertical_align: VerticalAlign,
    pub lang: String,
    #[serde(default)]
    pub spacing: Twip,
    #[serde(default)]
    pub effects: Option<Box<TextEffects>>,
    /// Width of the letters in percent.
    #[serde(default = "whole")]
    pub scale: u16,
    #[serde(default)]
    pub raise: Twip,
    #[serde(default)]
    pub border: Option<ResolvedBorder>,
    #[serde(default)]
    pub shading: Option<Color>,
    #[serde(default)]
    pub emphasis: EmphasisMark,
    #[serde(default)]
    pub emboss: bool,
    #[serde(default)]
    pub engrave: bool,
    #[serde(default)]
    pub outline: bool,
    #[serde(default)]
    pub shadow: bool,
    /// Empty: the same as the other text.
    #[serde(default)]
    pub asian_font: String,
    #[serde(default)]
    pub complex_font: String,
    #[serde(default)]
    pub typography: Typography,
}

fn whole() -> u16 {
    100
}

/// A line around text.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ResolvedBorder {
    pub style: BorderStyle,
    pub width: EighthPt,
    pub color: Color,
}

impl ResolvedRunProps {
    /// Keeps text without a colour of its own readable on this background, as Word does. What is
    /// decided once stays: the nearest background counts.
    pub fn stand_out(&mut self, background: Color) {
        if !self.auto_color || background.a == 0 {
            return;
        }
        self.auto_color = false;
        let [r, g, b] = [background.r, background.g, background.b].map(u32::from);
        // How bright it looks, of 255. Only really dark colours count.
        let bright = (r * 76 + g * 151 + b * 29) / 256;
        if bright <= 62 && self.color == Color::BLACK {
            self.color = Color::WHITE;
            if self.underline_color == Color::BLACK {
                self.underline_color = Color::WHITE;
            }
        }
    }

    fn base_default(theme: &Theme) -> Self {
        Self {
            font_family: theme.fonts.minor_latin.clone(),
            size: HalfPt::DEFAULT_BODY,
            bold: false,
            italic: false,
            underline: UnderlineStyle::None,
            underline_color: Color::BLACK,
            strike: false,
            double_strike: false,
            all_caps: false,
            small_caps: false,
            vanish: false,
            color: Color::BLACK,
            auto_color: true,
            highlight: None,
            vertical_align: VerticalAlign::Baseline,
            lang: "en-US".to_string(),
            spacing: Twip::ZERO,
            effects: None,
            scale: 100,
            raise: Twip::ZERO,
            border: None,
            shading: None,
            emphasis: EmphasisMark::None,
            emboss: false,
            engrave: false,
            outline: false,
            shadow: false,
            asian_font: String::new(),
            complex_font: String::new(),
            typography: Typography::default(),
        }
    }

    fn apply_layer(&mut self, layer: &RunProps, theme: &Theme, use_xor: bool) {
        if let Some(font) = &layer.font {
            self.font_family = font.resolve(theme).to_string();
        }
        if let Some(size) = layer.size {
            self.size = size;
        }
        if use_xor {
            self.bold = ToggleProp::apply_style_xor(self.bold, layer.bold);
            self.italic = ToggleProp::apply_style_xor(self.italic, layer.italic);
            self.strike = ToggleProp::apply_style_xor(self.strike, layer.strike);
            self.double_strike =
                ToggleProp::apply_style_xor(self.double_strike, layer.double_strike);
            self.all_caps = ToggleProp::apply_style_xor(self.all_caps, layer.all_caps);
            self.small_caps = ToggleProp::apply_style_xor(self.small_caps, layer.small_caps);
            self.vanish = ToggleProp::apply_style_xor(self.vanish, layer.vanish);
        } else {
            self.bold = ToggleProp::apply_direct(self.bold, layer.bold);
            self.italic = ToggleProp::apply_direct(self.italic, layer.italic);
            self.strike = ToggleProp::apply_direct(self.strike, layer.strike);
            self.double_strike = ToggleProp::apply_direct(self.double_strike, layer.double_strike);
            self.all_caps = ToggleProp::apply_direct(self.all_caps, layer.all_caps);
            self.small_caps = ToggleProp::apply_direct(self.small_caps, layer.small_caps);
            self.vanish = ToggleProp::apply_direct(self.vanish, layer.vanish);
        }
        if let Some(u) = layer.underline {
            self.underline = u;
        }
        if let Some(c) = &layer.color {
            self.color = c.resolve(theme, Color::BLACK);
            self.auto_color = matches!(c, ColorValue::Auto);
            // A plain colour takes the place of a gradient.
            if let Some(effects) = &mut self.effects {
                effects.fill = None;
            }
        }
        if let Some(effects) = &layer.effects {
            self.effects = Some(effects.clone()).filter(|e| !e.is_none());
        }
        if let Some(uc) = &layer.underline_color {
            self.underline_color = uc.resolve(theme, self.color);
        } else if layer.color.is_some() {
            self.underline_color = self.color;
        }
        if let Some(h) = layer.highlight {
            // A colour that cannot be seen takes the highlighting away.
            self.highlight = Some(h).filter(|c| c.a > 0);
        }
        if let Some(va) = layer.vertical_align {
            self.vertical_align = va;
        }
        if let Some(lang) = &layer.lang {
            self.lang.clone_from(lang);
        }
        if let Some(spacing) = layer.spacing {
            self.spacing = spacing;
        }
        if let Some(scale) = layer.scale {
            self.scale = scale.clamp(1, 600);
        }
        if let Some(raise) = layer.raise {
            self.raise = raise;
        }
        if let Some(border) = &layer.border {
            self.border = (border.style != BorderStyle::None).then(|| ResolvedBorder {
                style: border.style,
                width: border.width,
                color: border.color.resolve(theme, self.color),
            });
        }
        if let Some(shading) = &layer.shading {
            self.shading = match shading {
                ColorValue::Auto => None,
                color => Some(color.resolve(theme, Color::WHITE)),
            };
        }
        if let Some(emphasis) = layer.emphasis {
            self.emphasis = emphasis;
        }
        for (own, layer) in [
            (&mut self.emboss, layer.emboss),
            (&mut self.engrave, layer.engrave),
            (&mut self.outline, layer.outline),
            (&mut self.shadow, layer.shadow),
        ] {
            *own = if use_xor {
                ToggleProp::apply_style_xor(*own, layer)
            } else {
                ToggleProp::apply_direct(*own, layer)
            };
        }
        if let Some(font) = &layer.asian_font {
            self.asian_font = font.resolve(theme).to_string();
        }
        if let Some(font) = &layer.complex_font {
            self.complex_font = font.resolve(theme).to_string();
        }
        self.typography.apply(&layer.extras);
    }

    /// Whether the letters are drawn as outlines and not simply as text.
    #[must_use]
    pub fn needs_outlines(&self) -> bool {
        self.effects.is_some() || self.emboss || self.engrave || self.outline || self.shadow
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Alignment {
    #[default]
    Left,
    Center,
    Right,
    Justify,
    Distributed,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LineSpacing {
    Auto(Line240),
    AtLeast(Twip),
    Exact(Twip),
}

impl Default for LineSpacing {
    fn default() -> Self {
        Self::Auto(Line240::SINGLE)
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TabAlignment {
    #[default]
    Left,
    Center,
    Right,
    Decimal,
    Bar,
    Clear,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TabLeader {
    #[default]
    None,
    Dot,
    Hyphen,
    Underscore,
    MiddleDot,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TabStop {
    pub position: Twip,
    pub alignment: TabAlignment,
    pub leader: TabLeader,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BorderStyle {
    #[default]
    None,
    Single,
    Double,
    Dashed,
    Dotted,
    Thick,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BorderSpec {
    pub style: BorderStyle,
    pub width: EighthPt,
    pub color: ColorValue,
    pub space_pt: u16,
}

impl Default for BorderSpec {
    /// The thin line that Word begins with.
    fn default() -> Self {
        Self {
            style: BorderStyle::Single,
            width: EighthPt(4),
            color: ColorValue::Auto,
            space_pt: 0,
        }
    }
}

/// What the style of a table says about the text in one of its cells.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CellText {
    pub ppr: ParagraphProps,
    pub rpr: RunProps,
}

/// Sparse paragraph formatting properties participating in style inheritance.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ParagraphProps {
    pub style_id: Option<String>,
    pub alignment: Option<Alignment>,
    pub indent_left: Option<Twip>,
    pub indent_right: Option<Twip>,
    pub first_line_indent: Option<Twip>, // Positive = first-line, negative = hanging
    pub space_before: Option<Twip>,
    pub space_after: Option<Twip>,
    pub line_spacing: Option<LineSpacing>,
    pub widow_control: Option<bool>,
    pub keep_lines: Option<bool>,
    pub keep_next: Option<bool>,
    pub page_break_before: Option<bool>,
    pub contextual_spacing: Option<bool>,
    pub bidi: Option<bool>,
    pub tabs: Vec<TabStop>,
    pub shading: Option<ColorValue>,
    #[serde(default)]
    pub borders: Option<crate::CellBorders>,
    pub outline_level: Option<u8>,
    pub list_ref: Option<ListRef>,
    pub rpr_mark: Option<RunProps>,
    #[serde(default)]
    pub no_line_numbers: Option<bool>,
    #[serde(default)]
    pub no_hyphenation: Option<bool>,
    #[serde(default)]
    pub drop_cap: Option<DropCap>,
    /// Settings that are kept for other programs: the name of the element and its attributes.
    #[serde(default)]
    pub extras: BTreeMap<String, String>,
    /// The paragraph starts a table of contents, an index or another list that is made anew. This
    /// says how: `TOC \\o "1-3"`.
    #[serde(default)]
    pub list_code: Option<Box<str>>,
}

/// A paragraph with a large letter next to the one after it.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DropCap {
    pub lines: u8,
    /// In the margin and not in the text.
    pub in_margin: bool,
    /// Room between the letter and the text.
    pub distance: Twip,
}

impl ParagraphProps {
    pub fn clear_direct_keeping_style(&mut self) {
        let style = self.style_id.take();
        let list_code = self.list_code.take();
        *self = Self {
            style_id: style,
            // It says what the list is and not how it looks.
            list_code,
            ..Self::default()
        };
    }

    pub fn apply_delta(&mut self, delta: &Self) {
        if delta.style_id.is_some() {
            self.style_id.clone_from(&delta.style_id);
        }
        if delta.alignment.is_some() {
            self.alignment = delta.alignment;
        }
        if delta.indent_left.is_some() {
            self.indent_left = delta.indent_left;
        }
        if delta.indent_right.is_some() {
            self.indent_right = delta.indent_right;
        }
        if delta.first_line_indent.is_some() {
            self.first_line_indent = delta.first_line_indent;
        }
        if delta.space_before.is_some() {
            self.space_before = delta.space_before;
        }
        if delta.space_after.is_some() {
            self.space_after = delta.space_after;
        }
        if delta.line_spacing.is_some() {
            self.line_spacing = delta.line_spacing;
        }
        if delta.widow_control.is_some() {
            self.widow_control = delta.widow_control;
        }
        if delta.keep_lines.is_some() {
            self.keep_lines = delta.keep_lines;
        }
        if delta.keep_next.is_some() {
            self.keep_next = delta.keep_next;
        }
        if delta.page_break_before.is_some() {
            self.page_break_before = delta.page_break_before;
        }
        if delta.contextual_spacing.is_some() {
            self.contextual_spacing = delta.contextual_spacing;
        }
        if delta.bidi.is_some() {
            self.bidi = delta.bidi;
        }
        if !delta.tabs.is_empty() {
            self.tabs.clone_from(&delta.tabs);
        }
        if delta.shading.is_some() {
            self.shading.clone_from(&delta.shading);
        }
        if delta.borders.is_some() {
            self.borders.clone_from(&delta.borders);
        }
        if delta.outline_level.is_some() {
            self.outline_level = delta.outline_level;
        }
        if delta.list_ref.is_some() {
            self.list_ref = delta.list_ref;
        }
        if delta.rpr_mark.is_some() {
            self.rpr_mark.clone_from(&delta.rpr_mark);
        }
        if delta.no_line_numbers.is_some() {
            self.no_line_numbers = delta.no_line_numbers;
        }
        if delta.no_hyphenation.is_some() {
            self.no_hyphenation = delta.no_hyphenation;
        }
        if delta.drop_cap.is_some() {
            self.drop_cap = delta.drop_cap;
        }
        for (name, value) in &delta.extras {
            self.extras.insert(name.clone(), value.clone());
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ResolvedParagraphProps {
    pub style_id: String,
    pub alignment: Alignment,
    pub indent_left: Twip,
    pub indent_right: Twip,
    pub first_line_indent: Twip,
    pub space_before: Twip,
    pub space_after: Twip,
    pub line_spacing: LineSpacing,
    pub widow_control: bool,
    pub keep_lines: bool,
    pub keep_next: bool,
    pub page_break_before: bool,
    pub contextual_spacing: bool,
    pub bidi: bool,
    pub tabs: Vec<TabStop>,
    pub shading: Option<Color>,
    #[serde(default)]
    pub borders: Option<crate::CellBorders>,
    pub outline_level: Option<u8>,
    pub list_ref: Option<ListRef>,
    #[serde(default)]
    pub no_line_numbers: bool,
    #[serde(default)]
    pub no_hyphenation: bool,
    #[serde(default)]
    pub drop_cap: Option<DropCap>,
    #[serde(default)]
    pub asian: AsianRules,
}

impl Default for ResolvedParagraphProps {
    fn default() -> Self {
        Self {
            style_id: "Normal".to_string(),
            alignment: Alignment::Left,
            indent_left: Twip::ZERO,
            indent_right: Twip::ZERO,
            first_line_indent: Twip::ZERO,
            space_before: Twip::ZERO,
            space_after: Twip(160), // Word default 8pt after
            line_spacing: LineSpacing::Auto(Line240::ONE_POINT_ONE_FIVE),
            widow_control: true,
            keep_lines: false,
            keep_next: false,
            page_break_before: false,
            contextual_spacing: false,
            bidi: false,
            tabs: Vec::new(),
            shading: None,
            borders: None,
            outline_level: None,
            list_ref: None,
            no_line_numbers: false,
            no_hyphenation: false,
            asian: AsianRules::default(),
            drop_cap: None,
        }
    }
}

impl ResolvedParagraphProps {
    fn apply_layer(&mut self, layer: &ParagraphProps, theme: &Theme) {
        if let Some(a) = layer.alignment {
            self.alignment = a;
        }
        if let Some(v) = layer.indent_left {
            self.indent_left = v;
        }
        if let Some(v) = layer.indent_right {
            self.indent_right = v;
        }
        if let Some(v) = layer.first_line_indent {
            self.first_line_indent = v;
        }
        if let Some(v) = layer.space_before {
            self.space_before = v;
        }
        if let Some(v) = layer.space_after {
            self.space_after = v;
        }
        if let Some(v) = layer.line_spacing {
            self.line_spacing = v;
        }
        if let Some(v) = layer.widow_control {
            self.widow_control = v;
        }
        if let Some(v) = layer.keep_lines {
            self.keep_lines = v;
        }
        if let Some(v) = layer.keep_next {
            self.keep_next = v;
        }
        if let Some(v) = layer.page_break_before {
            self.page_break_before = v;
        }
        if let Some(v) = layer.contextual_spacing {
            self.contextual_spacing = v;
        }
        if let Some(v) = layer.bidi {
            self.bidi = v;
        }
        if !layer.tabs.is_empty() {
            for tab in &layer.tabs {
                self.tabs.retain(|t| t.position != tab.position);
                if tab.alignment != TabAlignment::Clear {
                    self.tabs.push(*tab);
                }
            }
            self.tabs.sort_by_key(|t| t.position);
        }
        if let Some(sh) = &layer.shading {
            self.shading = Some(sh.resolve(theme, Color::TRANSPARENT));
        }
        if let Some(b) = &layer.borders {
            self.borders = Some(b.clone());
        }
        if let Some(lvl) = layer.outline_level {
            // Nine is body text.
            self.outline_level = Some(lvl).filter(|l| *l < 9);
        }
        if let Some(v) = layer.no_line_numbers {
            self.no_line_numbers = v;
        }
        if let Some(v) = layer.no_hyphenation {
            self.no_hyphenation = v;
        }
        if layer.drop_cap.is_some() {
            self.drop_cap = layer.drop_cap;
        }
        self.asian.apply(&layer.extras);
        if let Some(lr) = layer.list_ref {
            // Zero takes away the list of a style.
            self.list_ref = Some(lr).filter(|l| l.num_id != 0);
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StyleKind {
    #[default]
    Paragraph,
    Character,
    Table,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StyleDef {
    pub id: String,
    pub name: String,
    pub kind: StyleKind,
    pub based_on: Option<String>,
    pub next: Option<String>,
    /// Linked counterpart style ID (e.g., `Heading1` <-> `Heading1Char`).
    pub linked_style: Option<String>,
    pub is_default: bool,
    pub ppr: ParagraphProps,
    pub rpr: RunProps,
    /// Shows in the gallery of the ribbon.
    #[serde(default)]
    pub quick: bool,
    /// Lower ones come first in lists.
    #[serde(default)]
    pub priority: Option<u16>,
    /// Does not show in lists.
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub show_when_used: bool,
    /// Changes along with text that is formatted by hand.
    #[serde(default)]
    pub automatic: bool,
    /// Not to be used in a document that only allows some styles.
    #[serde(default)]
    pub locked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StyleRegistry {
    pub doc_default_ppr: ParagraphProps,
    pub doc_default_rpr: RunProps,
    pub styles: BTreeMap<String, StyleDef>,
}

impl Default for StyleRegistry {
    fn default() -> Self {
        Self::with_word_defaults()
    }
}

impl StyleRegistry {
    pub fn with_word_defaults() -> Self {
        let mut styles = BTreeMap::new();

        styles.insert(
            "Normal".to_string(),
            StyleDef {
                id: "Normal".to_string(),
                name: "Normal".to_string(),
                kind: StyleKind::Paragraph,
                based_on: None,
                next: Some("Normal".to_string()),
                linked_style: None,
                is_default: true,
                // Its spacing is in the defaults of the document, where table styles can change it.
                ppr: ParagraphProps {
                    widow_control: Some(true),
                    ..ParagraphProps::default()
                },
                rpr: RunProps::default(),
                ..StyleDef::default()
            },
        );

        styles.insert(
            "DefaultParagraphFont".to_string(),
            StyleDef {
                id: "DefaultParagraphFont".to_string(),
                name: "Default Paragraph Font".to_string(),
                kind: StyleKind::Character,
                based_on: None,
                next: None,
                linked_style: None,
                is_default: true,
                ppr: ParagraphProps::default(),
                rpr: RunProps::default(),
                ..StyleDef::default()
            },
        );

        // Linked Heading 1..3 + Character counterparts (matches Word linked style behavior)
        for (lvl, size_hp, before_twip) in [(1_u8, 32_u16, 240_i32), (2, 26, 200), (3, 24, 160)] {
            let id = format!("Heading{lvl}");
            let char_id = format!("Heading{lvl}Char");
            let rpr = RunProps {
                font: Some(FontRef::Theme(ThemeFontSlot::MajorAscii)),
                size: Some(HalfPt(size_hp)),
                bold: ToggleProp::ToggleOn,
                color: Some(ColorValue::Theme {
                    slot: ThemeColorSlot::Accent1,
                    tint: None,
                    shade: None,
                }),
                ..RunProps::default()
            };
            styles.insert(
                id.clone(),
                StyleDef {
                    id: id.clone(),
                    name: format!("heading {lvl}"),
                    kind: StyleKind::Paragraph,
                    based_on: Some("Normal".to_string()),
                    next: Some("Normal".to_string()),
                    linked_style: Some(char_id.clone()),
                    is_default: false,
                    ppr: ParagraphProps {
                        space_before: Some(Twip(before_twip)),
                        space_after: Some(Twip(80)),
                        keep_next: Some(true),
                        keep_lines: Some(true),
                        outline_level: Some(lvl - 1),
                        ..ParagraphProps::default()
                    },
                    rpr: rpr.clone(),
                    ..StyleDef::default()
                },
            );
            styles.insert(
                char_id.clone(),
                StyleDef {
                    id: char_id,
                    name: format!("Heading {lvl} Char"),
                    kind: StyleKind::Character,
                    based_on: Some("DefaultParagraphFont".to_string()),
                    next: None,
                    linked_style: Some(id),
                    is_default: false,
                    ppr: ParagraphProps::default(),
                    rpr,
                    ..StyleDef::default()
                },
            );
        }

        styles.insert(
            "Title".to_string(),
            StyleDef {
                id: "Title".to_string(),
                name: "Title".to_string(),
                kind: StyleKind::Paragraph,
                based_on: Some("Normal".to_string()),
                next: Some("Normal".to_string()),
                linked_style: None,
                is_default: false,
                ppr: ParagraphProps {
                    space_after: Some(Twip(120)),
                    contextual_spacing: Some(true),
                    ..ParagraphProps::default()
                },
                rpr: RunProps {
                    font: Some(FontRef::Theme(ThemeFontSlot::MajorAscii)),
                    size: Some(HalfPt(56)), // 28pt
                    ..RunProps::default()
                },
                ..StyleDef::default()
            },
        );

        styles.insert(
            "Strong".to_string(),
            StyleDef {
                id: "Strong".to_string(),
                name: "Strong".to_string(),
                kind: StyleKind::Character,
                based_on: Some("DefaultParagraphFont".to_string()),
                next: None,
                linked_style: None,
                is_default: false,
                ppr: ParagraphProps::default(),
                rpr: RunProps {
                    bold: ToggleProp::ToggleOn,
                    ..RunProps::default()
                },
                ..StyleDef::default()
            },
        );

        styles.insert(
            "Emphasis".to_string(),
            StyleDef {
                id: "Emphasis".to_string(),
                name: "Emphasis".to_string(),
                kind: StyleKind::Character,
                based_on: Some("DefaultParagraphFont".to_string()),
                next: None,
                linked_style: None,
                is_default: false,
                ppr: ParagraphProps::default(),
                rpr: RunProps {
                    italic: ToggleProp::ToggleOn,
                    ..RunProps::default()
                },
                ..StyleDef::default()
            },
        );

        styles.insert(
            "Hyperlink".to_string(),
            StyleDef {
                id: "Hyperlink".to_string(),
                name: "Hyperlink".to_string(),
                kind: StyleKind::Character,
                based_on: Some("DefaultParagraphFont".to_string()),
                next: None,
                linked_style: None,
                is_default: false,
                ppr: ParagraphProps::default(),
                rpr: RunProps {
                    color: Some(ColorValue::Theme {
                        slot: ThemeColorSlot::Hyperlink,
                        tint: None,
                        shade: None,
                    }),
                    underline: Some(UnderlineStyle::Single),
                    ..RunProps::default()
                },
                ..StyleDef::default()
            },
        );

        let hints = StyleDef::hints();
        styles.insert(hints.id.clone(), hints);

        Self {
            doc_default_ppr: ParagraphProps {
                space_after: Some(Twip(160)),
                line_spacing: Some(LineSpacing::Auto(Line240::ONE_POINT_ONE_FIVE)),
                ..ParagraphProps::default()
            },
            doc_default_rpr: RunProps {
                font: Some(FontRef::Theme(ThemeFontSlot::MinorAscii)),
                size: Some(HalfPt::DEFAULT_BODY),
                lang: Some("en-US".to_string()),
                ..RunProps::default()
            },
            styles,
        }
    }

    /// Collects the `basedOn` chain from root ancestor -> leaf style, guarding against cycles.
    pub fn inheritance_chain<'a>(&'a self, style_id: &str) -> Vec<&'a StyleDef> {
        let mut visited = BTreeSet::new();
        let mut chain = Vec::new();
        let mut current = Some(style_id);
        while let Some(id) = current {
            if !visited.insert(id.to_string()) {
                // Cycle detected — safely break without stack overflow (TC-STY-003)
                break;
            }
            if let Some(def) = self.styles.get(id) {
                chain.push(def);
                current = def.based_on.as_deref();
            } else {
                break;
            }
        }
        chain.reverse();
        chain
    }

    /// Verifies `INV-06`: no cyclic `basedOn` references exist.
    pub fn has_cycle(&self) -> bool {
        for id in self.styles.keys() {
            let mut visited = BTreeSet::new();
            let mut current = Some(id.as_str());
            while let Some(cur) = current {
                if !visited.insert(cur) {
                    return true;
                }
                current = self.styles.get(cur).and_then(|s| s.based_on.as_deref());
            }
        }
        false
    }

    pub fn next_style_for(&self, style_id: Option<&str>) -> Option<String> {
        let id = style_id.unwrap_or("Normal");
        self.styles
            .get(id)
            .and_then(|s| s.next.clone())
            .or_else(|| Some(id.to_string()))
    }

    pub fn linked_char_style(&self, para_style_id: &str) -> Option<String> {
        self.styles
            .get(para_style_id)
            .filter(|s| s.kind == StyleKind::Paragraph)
            .and_then(|s| s.linked_style.clone())
    }

    /// Resolves effective `ParagraphProps` through the ECMA-376 cascade.
    pub fn resolve_paragraph_props(
        &self,
        direct_ppr: &ParagraphProps,
        cell: Option<&CellText>,
        theme: &Theme,
    ) -> ResolvedParagraphProps {
        let mut res = ResolvedParagraphProps::default();

        // 1. Document defaults
        res.apply_layer(&self.doc_default_ppr, theme);

        // 2. Table style (if inside a table)
        if let Some(cell) = cell {
            res.apply_layer(&cell.ppr, theme);
        }

        // 3. Paragraph style chain
        let pstyle = direct_ppr.style_id.as_deref().unwrap_or("Normal");
        res.style_id = pstyle.to_string();
        for def in self.inheritance_chain(pstyle) {
            res.apply_layer(&def.ppr, theme);
        }

        // 4. Direct paragraph properties
        res.apply_layer(direct_ppr, theme);
        res
    }

    /// Resolves effective `RunProps` through the exact 8-level ECMA-376 §17.7.2 cascade,
    /// applying Word's XOR toggle semantics across style levels.
    pub fn resolve_run_props(
        &self,
        direct_ppr: &ParagraphProps,
        direct_rpr: &RunProps,
        cell: Option<&CellText>,
        theme: &Theme,
    ) -> ResolvedRunProps {
        let mut res = ResolvedRunProps::base_default(theme);

        // 1. Document defaults (direct base)
        res.apply_layer(&self.doc_default_rpr, theme, false);

        // 2. Table style (if inside a table)
        if let Some(cell) = cell {
            res.apply_layer(&cell.rpr, theme, true);
        }

        // 3. Paragraph style chain (XOR toggle semantics)
        let pstyle = direct_ppr.style_id.as_deref().unwrap_or("Normal");
        for def in self.inheritance_chain(pstyle) {
            res.apply_layer(&def.rpr, theme, true);
        }

        // 4. Character style chain (XOR toggle semantics against paragraph style!)
        if let Some(cstyle) = direct_rpr.char_style.as_deref() {
            for def in self.inheritance_chain(cstyle) {
                res.apply_layer(&def.rpr, theme, true);
            }
        }

        // 5. Direct run formatting (explicit override)
        res.apply_layer(direct_rpr, theme, false);
        res
    }
}

impl StyleDef {
    /// Grey text that says what to fill in.
    pub fn hints() -> Self {
        Self {
            id: crate::HINT_STYLE.into(),
            name: "Placeholder Text".into(),
            kind: StyleKind::Character,
            based_on: Some("DefaultParagraphFont".into()),
            priority: Some(99),
            hidden: true,
            rpr: RunProps {
                color: Some(ColorValue::Rgb(Color::rgb(0x66, 0x66, 0x66))),
                ..RunProps::default()
            },
            ..Self::default()
        }
    }
}
