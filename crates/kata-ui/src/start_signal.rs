//! What the desktop is told when Kata starts.
//!
//! A Linux desktop that starts a program shows the mouse as busy until the program says that it is
//! there. For that it hands over a token, which the first window gives back.

use winit::event_loop::ActiveEventLoop;
use winit::window::WindowAttributes;

/// The name of the file in `packaging/linux`, without `.desktop`. The desktop finds the icon by it.
#[cfg(target_os = "linux")]
const APP_ID: &str = "kata";

/// The token that the desktop handed over, for each of the two window systems of Linux.
#[derive(Debug, Default)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct StartSignal {
    wayland: Option<String>,
    x11: Option<String>,
}

impl StartSignal {
    /// Takes the token out of the environment, so that programs that Kata starts do not get it.
    ///
    /// The environment may only be changed as long as there is one thread: call it first in `main`.
    #[must_use]
    pub fn take() -> Self {
        #[cfg(target_os = "linux")]
        {
            let signal = Self::new(
                std::env::var("XDG_ACTIVATION_TOKEN").ok(),
                std::env::var("DESKTOP_STARTUP_ID").ok(),
            );
            winit::platform::startup_notify::reset_activation_token_env();
            signal
        }
        #[cfg(not(target_os = "linux"))]
        Self::default()
    }

    #[cfg(any(target_os = "linux", test))]
    fn new(wayland: Option<String>, x11: Option<String>) -> Self {
        let filled = |token: Option<String>| token.filter(|t| !t.is_empty());
        Self {
            wayland: filled(wayland),
            x11: filled(x11),
        }
    }

    /// The token of this window system. It is good for one window, so there is none the next time.
    #[cfg(any(target_os = "linux", test))]
    fn token(&mut self, on_wayland: bool) -> Option<String> {
        let Self { wayland, x11 } = std::mem::take(self);
        if on_wayland { wayland } else { x11 }
    }

    /// Lets a new window say whose it is, and the first one also that Kata is there.
    #[cfg(target_os = "linux")]
    pub(crate) fn give(
        &mut self,
        event_loop: &ActiveEventLoop,
        attrs: WindowAttributes,
    ) -> WindowAttributes {
        use winit::platform::startup_notify::WindowAttributesExtStartupNotify;
        use winit::platform::wayland::{ActiveEventLoopExtWayland, WindowAttributesExtWayland};
        use winit::window::ActivationToken;

        // This is the name for X11 too.
        let attrs = attrs.with_name(APP_ID, APP_ID);
        match self.token(event_loop.is_wayland()) {
            Some(token) => attrs.with_activation_token(ActivationToken::from_raw(token)),
            None => attrs,
        }
    }

    #[cfg(not(target_os = "linux"))]
    #[allow(clippy::unused_self, clippy::needless_pass_by_ref_mut)]
    pub(crate) fn give(
        &mut self,
        _event_loop: &ActiveEventLoop,
        attrs: WindowAttributes,
    ) -> WindowAttributes {
        attrs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn both() -> StartSignal {
        StartSignal::new(Some("way".into()), Some("x_TIME1".into()))
    }

    #[test]
    fn only_the_first_window_gives_the_token_back() {
        let mut signal = both();
        assert_eq!(signal.token(true).as_deref(), Some("way"));
        assert_eq!(signal.token(true), None);
        assert_eq!(signal.token(false), None);
        assert_eq!(both().token(false).as_deref(), Some("x_TIME1"));
    }

    #[test]
    fn an_empty_token_is_none() {
        let mut signal = StartSignal::new(Some(String::new()), None);
        assert_eq!(signal.token(true), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_start_menu_entry_belongs_to_the_windows() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging/linux/");
        let entry = std::fs::read_to_string(format!("{folder}{APP_ID}.desktop")).unwrap();
        let has = |line: &str| entry.lines().any(|l| l == line);
        assert!(has("StartupNotify=true"));
        assert!(has(&format!("StartupWMClass={APP_ID}")));
    }
}
