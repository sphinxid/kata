//! The scaling of the system: Kata counts in units, and the screen shows each as one or more pixels.

use accesskit::{Affine, TreeUpdate};
use kata_render::Frame;

/// The room of a window on its screen, and how large the system wants things to be.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Screen {
    /// In pixels
    pub width: u32,
    pub height: u32,
    scale: f64,
}

impl Screen {
    pub fn new(width: u32, height: u32, scale: f64) -> Self {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale.clamp(0.5, 8.0)
        } else {
            1.0
        };
        Self {
            width: width.max(1),
            height: height.max(1),
            scale,
        }
    }

    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// The size in the units of Kata. A unit that is seen only in part counts too.
    pub fn units(&self) -> (u32, u32) {
        // 1920 / 1.2 is a little more than 1600 for a computer.
        let units = |px: u32| (f64::from(px) / self.scale - 1e-6).ceil().max(1.0) as u32;
        (units(self.width), units(self.height))
    }

    /// A length or place on the screen in the units of Kata.
    pub fn to_units(&self, pixels: f64) -> f32 {
        (pixels / self.scale) as f32
    }

    /// The same frame for the pixels of this screen.
    pub fn frame<'a>(&self, frame: &Frame<'a>) -> Frame<'a> {
        Frame {
            width: self.width,
            height: self.height,
            scale: self.scale,
            ..*frame
        }
    }

    /// The same description, with the places that screen readers need: in pixels.
    pub fn described(&self, mut update: TreeUpdate) -> TreeUpdate {
        let root = update.tree.as_ref().map(|t| t.root);
        if (self.scale - 1.0).abs() > 1e-6
            && let Some((_, node)) = update.nodes.iter_mut().find(|(id, _)| Some(*id) == root)
        {
            node.set_transform(Affine::scale(self.scale));
        }
        update
    }
}

/// How large a new window is, in units: as `wanted`, but not larger than the screen.
pub fn first_size(wanted: (u32, u32), screen: Option<Screen>) -> (u32, u32) {
    let Some(screen) = screen else {
        return wanted;
    };
    let (w, h) = screen.units();
    // The system needs some room for its bars and the title.
    (
        wanted.0.min(w * 19 / 20).max(320),
        wanted.1.min(h * 17 / 20).max(240),
    )
}
