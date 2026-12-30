//! Draws the windows with the processor or, if the user wants, with the graphics card.
//!
//! The card gets ready in the background, and the processor draws as long as it is not. It also
//! takes over if the card fails, and for pictures that are too much for the card.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use kata_render::{CpuPageRenderer, Frame, GpuPageRenderer, RenderError};

/// What the options tell about the graphics card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum CardState {
    #[default]
    Off,
    GetsReady,
    /// The name of the card
    Draws(String),
    /// What went wrong
    Failed(String),
}

impl CardState {
    pub(crate) fn describe(&self) -> String {
        match self {
            Self::Off => {
                "The processor draws now. Try the graphics card if a large window is slow.".into()
            }
            Self::GetsReady => "The graphics card is getting ready.".into(),
            Self::Draws(name) => format!("In use: {name}"),
            Self::Failed(why) => format!("Graphics card not used: {why}"),
        }
    }
}

enum Card {
    Off,
    GetsReady(Receiver<Result<GpuPageRenderer, RenderError>>),
    Ready(Box<GpuPageRenderer>),
    Failed(String),
}

/// What the variable `KATA_RENDERER` asks for, whatever the options say.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Order {
    Processor,
    /// Also takes drivers that work without a card.
    Card,
}

/// The graphics card for all windows.
pub struct Graphics {
    card: Card,
    order: Option<Order>,
}

impl Default for Graphics {
    fn default() -> Self {
        Self::with_order(std::env::var("KATA_RENDERER").ok().as_deref())
    }
}

impl Graphics {
    /// `cpu` never uses the card, `gpu` always, and anything else what the user chose.
    pub fn with_order(order: Option<&str>) -> Self {
        let order = match order.map(str::to_ascii_lowercase).as_deref() {
            Some("cpu") => Some(Order::Processor),
            Some("gpu") => Some(Order::Card),
            _ => None,
        };
        Self {
            card: Card::Off,
            order,
        }
    }

    /// Switches the card on or off. One that failed is tried again after it was switched off.
    pub fn follow(&mut self, wanted: bool) {
        let wanted = self.order.map_or(wanted, |o| o == Order::Card);
        if !wanted {
            self.card = Card::Off;
            return;
        }
        match &self.card {
            Card::Off => {
                let (done, ready) = channel();
                let also_software = self.order == Some(Order::Card);
                let start = move || {
                    // Nobody listens anymore if the card was switched off again.
                    let _ = done.send(GpuPageRenderer::new(also_software));
                };
                let thread = std::thread::Builder::new().name("graphics card".into());
                self.card = match thread.spawn(start) {
                    Ok(_) => Card::GetsReady(ready),
                    Err(e) => Card::Failed(e.to_string()),
                };
            }
            Card::GetsReady(ready) => match ready.try_recv() {
                Ok(Ok(card)) => self.card = Card::Ready(Box::new(card)),
                Ok(Err(e)) => self.fail(&e),
                Err(TryRecvError::Empty) => {}
                // Its thread ended without a word.
                Err(TryRecvError::Disconnected) => {
                    self.card = Card::Failed("the graphics card does not start".into());
                }
            },
            Card::Ready(_) | Card::Failed(_) => {}
        }
    }

    fn fail(&mut self, error: &RenderError) {
        tracing::warn!("{error}");
        self.card = Card::Failed(error.to_string());
    }

    pub fn state(&self) -> CardState {
        match &self.card {
            Card::Off => CardState::Off,
            Card::GetsReady(_) => CardState::GetsReady,
            Card::Ready(card) => CardState::Draws(card.name().to_string()),
            Card::Failed(why) => CardState::Failed(why.clone()),
        }
    }

    /// Draws a window. Returns whether the card did.
    pub fn draw(
        &mut self,
        processor: &mut CpuPageRenderer,
        frame: &Frame<'_>,
        pixels: &mut [u32],
    ) -> bool {
        if let Card::Ready(card) = &mut self.card {
            match card.draw_into_xrgb(frame, pixels) {
                Ok(true) => return true,
                Ok(false) => {}
                Err(e) => self.fail(&e),
            }
        }
        processor.draw_into_xrgb(frame, pixels);
        false
    }
}
