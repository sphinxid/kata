//! The scaling of the system: Kata counts in units, and the screen shows each as one or more pixels.

use accesskit::{Affine, TreeUpdate};
use kata_render::Frame;
use serde::{Deserialize, Serialize};

/// What the user can choose, in percent.
pub const SCREEN_CHOICES: [u16; 13] = [
    75, 90, 100, 110, 120, 125, 130, 140, 150, 175, 200, 250, 300,
];
pub const TEXT_CHOICES: [u16; 10] = [80, 90, 100, 110, 120, 125, 130, 150, 175, 200];

/// The scaling that the user wants, in percent.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scaling {
    /// Of the whole window; 0 to do as the system says.
    pub screen: u16,
    /// Of the ribbon, menus and dialogs beside that; 0 for 100. The page keeps its size.
    pub text: u16,
}

impl Scaling {
    /// How much larger the text of the program is than that of the page.
    pub fn text_factor(self) -> f64 {
        match self.text {
            0 => 1.0,
            percent => f64::from(percent.clamp(50, 300)) / 100.0,
        }
    }

    /// The pixels for a unit, on a system that says `system` and a screen with so many pixels.
    pub fn scale(self, system: f64, monitor: Option<(u32, u32)>) -> f64 {
        let system = valid(system);
        let screen = match self.screen {
            0 => system,
            percent => f64::from(percent.clamp(50, 500)) / 100.0,
        };
        // The options have to fit on the screen, or there is no way back.
        let most = monitor.map_or(8.0, |(w, h)| {
            (f64::from(w) / 640.0).min(f64::from(h) / 480.0).max(system)
        });
        valid(screen * self.text_factor()).min(most)
    }
}

fn valid(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        scale.clamp(0.5, 8.0)
    } else {
        1.0
    }
}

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
        Self {
            width: width.max(1),
            height: height.max(1),
            scale: valid(scale),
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
