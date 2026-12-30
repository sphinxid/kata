//! Changes to the colours of a picture that are made each time it is shown.

use kata_model::shape::{Recolor, WHOLE};
use kata_model::{PictureFormat, Theme};
use kata_primitives::Color;
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TintColors {
    #[default]
    Own,
    Grayscale,
    BlackWhite(u16),
    Duotone(Color, Color),
}

/// All values are thousandths; none of them changes anything at its default.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PictureTint {
    pub brightness: i16,
    pub contrast: i16,
    pub colors: TintColors,
    pub transparency: u16,
    /// Shares of width and height over which the edges fade.
    pub soft: (u16, u16),
    /// A mirror image that fades from its bottom edge: opacity there and the share of the height.
    pub fade: Option<(u16, u16)>,
}

impl PictureTint {
    /// `size` is the shown size in EMU.
    pub fn new(format: &PictureFormat, theme: &Theme, size: (f64, f64)) -> Self {
        let look = &format.look;
        let soft = format.effects.soft_edge.map_or(0.0, |e| e.0 as f64);
        let part = |side: f64| (soft / side.max(1.0) * 1000.0).clamp(0.0, 500.0) as u16;
        Self {
            brightness: look.brightness,
            contrast: look.contrast,
            colors: match &look.recolor {
                Recolor::None => TintColors::Own,
                Recolor::Grayscale => TintColors::Grayscale,
                Recolor::BlackWhite(at) => TintColors::BlackWhite(*at),
                Recolor::Duotone(dark, light) => TintColors::Duotone(
                    dark.resolve(theme, Color::BLACK),
                    light.resolve(theme, Color::WHITE),
                ),
            },
            transparency: WHOLE - look.opacity.min(WHOLE),
            soft: (part(size.0), part(size.1)),
            fade: None,
        }
    }

    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }

    /// Changes RGBA pixels with their colours not multiplied by alpha.
    pub fn apply(&self, pixels: &mut [u8], width: u32, height: u32) {
        if self.is_none() || width == 0 {
            return;
        }
        // Brightness and contrast work on every channel the same way.
        let bright = f32::from(self.brightness) / 1000.0;
        let contrast = f32::from(self.contrast.clamp(-1000, 990)) / 1000.0;
        let slope = if contrast >= 0.0 {
            1.0 / (1.0 - contrast)
        } else {
            1.0 + contrast
        };
        let curve: [u8; 256] = std::array::from_fn(|v| {
            let v = (v as f32 / 255.0 + bright - 0.5) * slope + 0.5;
            (v * 255.0).round().clamp(0.0, 255.0) as u8
        });
        let opacity = f32::from(WHOLE - self.transparency.min(WHOLE)) / 1000.0;
        let (sx, sy) = (
            f32::from(self.soft.0) / 1000.0,
            f32::from(self.soft.1) / 1000.0,
        );
        let mix = |a: u8, b: u8, t: f32| (f32::from(a) + (f32::from(b) - f32::from(a)) * t) as u8;
        for (n, px) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let [r, g, b] = [px[0], px[1], px[2]];
            let gray = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
            let [r, g, b] = match self.colors {
                TintColors::Own => [r, g, b],
                TintColors::Grayscale => [gray.round() as u8; 3],
                TintColors::BlackWhite(at) => {
                    let white = gray * 1000.0 >= f32::from(at) * 255.0;
                    [if white { 255 } else { 0 }; 3]
                }
                TintColors::Duotone(dark, light) => {
                    let t = gray / 255.0;
                    [
                        mix(dark.r, light.r, t),
                        mix(dark.g, light.g, t),
                        mix(dark.b, light.b, t),
                    ]
                }
            };
            for (channel, value) in px.iter_mut().zip([r, g, b]) {
                *channel = curve[usize::from(value)];
            }
            let mut alpha = opacity;
            let x = ((n as u32 % width) as f32 + 0.5) / width as f32;
            let y = ((n as u32 / width) as f32 + 0.5) / height.max(1) as f32;
            if sx > 0.0 {
                alpha *= (x.min(1.0 - x) / sx).min(1.0);
            }
            if sy > 0.0 {
                alpha *= (y.min(1.0 - y) / sy).min(1.0);
            }
            if let Some((from, size)) = self.fade {
                let size = (f32::from(size) / 1000.0).max(0.001);
                alpha *= f32::from(from) / 1000.0 * (1.0 - (1.0 - y) / size).max(0.0);
            }
            px[3] = (f32::from(px[3]) * alpha).round() as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(tint: PictureTint, pixel: [u8; 4]) -> [u8; 4] {
        let mut px = pixel;
        tint.apply(&mut px, 1, 1);
        px
    }

    #[test]
    fn colors_change_as_asked() {
        let red = [200, 40, 40, 255];
        assert_eq!(shown(PictureTint::default(), red), red);
        let gray = PictureTint {
            colors: TintColors::Grayscale,
            ..PictureTint::default()
        };
        assert_eq!(shown(gray, red), [88, 88, 88, 255]);
        let brighter = PictureTint {
            brightness: 200,
            transparency: 500,
            ..PictureTint::default()
        };
        assert_eq!(shown(brighter, red), [251, 91, 91, 128]);
        let duotone = PictureTint {
            colors: TintColors::Duotone(Color::rgb(0, 0, 100), Color::WHITE),
            ..PictureTint::default()
        };
        assert_eq!(shown(duotone, [0, 0, 0, 255]), [0, 0, 100, 255]);
    }
}
