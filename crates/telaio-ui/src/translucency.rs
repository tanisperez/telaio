//! [`Translucency`]: a window that lets the desktop show behind it (ted #212).
//!
//! The app puts it in its [`crate::ThemeFamily`], gives the window
//! [`Translucency::window_background`] and paints its panels with three colors of the palette,
//! which are plain opaque colors while the window is opaque:
//!
//! - [`crate::Palette::chrome`]: the frame (title bar, sidebar, tab bar, status bar).
//! - [`crate::Palette::ground`]: under the content, painted once, by the app.
//! - [`crate::Palette::sheet`]: the background of a view that sits on the ground (an editor, a
//!   history). Clear in a translucent window, so the ground is not painted twice.
//!
//! Menus, popovers and dialogs keep their opaque colors.

use std::ops::RangeInclusive;

use gpui_kit::component::{Theme, ThemeToken};
use gpui_kit::{App, WindowBackgroundAppearance};

use crate::PaletteExt as _;

/// The opacities a slider offers. Below the minimum the text stops being readable.
pub const OPACITY_RANGE: RangeInclusive<f32> = 0.3..=1.0;
/// The step of an opacity slider.
pub const OPACITY_STEP: f32 = 0.02;

/// How much of the desktop shows behind the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Translucency {
    /// Opacity of the frame, 0 to 1.
    pub chrome: f32,
    /// Opacity of the content, 0 to 1.
    pub content: f32,
    /// Whether the desktop is blurred. The system draws the blur and decides its strength: gpui
    /// offers no radius. GNOME has none, and there the window is translucent without it.
    pub blur: bool,
}

impl Translucency {
    /// Whether nothing would show through.
    pub fn is_opaque(&self) -> bool {
        self.chrome >= 1.0 && self.content >= 1.0
    }

    /// The background to open the window with, or to give `Window::set_background_appearance`.
    /// `None` is an opaque window.
    pub fn window_background(translucency: Option<Self>) -> WindowBackgroundAppearance {
        match translucency.filter(|translucency| !translucency.is_opaque()) {
            None => WindowBackgroundAppearance::Opaque,
            Some(Translucency { blur: true, .. }) => WindowBackgroundAppearance::Blurred,
            Some(_) => WindowBackgroundAppearance::Transparent,
        }
    }
}

/// `value` on the slider's step and in range, so 0.62 is saved and not 0.61999995.
pub fn round_opacity(value: f32) -> f32 {
    let percent = (value.clamp(*OPACITY_RANGE.start(), *OPACITY_RANGE.end()) * 100.0).round();
    percent / 100.0
}

/// Clears the background gpui-kit's `Root` paints under the whole window while the palette is
/// translucent. Every theme change brings it back: [`crate::ThemeChoice::apply`] calls this, and
/// so must whoever calls `Theme::sync_system_appearance`.
pub fn clear_root_background(cx: &mut App) {
    if !cx.palette().is_translucent() {
        return;
    }
    let clear = Theme::global(cx).tokens.background.color.opacity(0.0);
    Theme::global_mut(cx).tokens.background = ThemeToken::new(clear, clear.into());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Palettes, ThemeFamily};
    use pretty_assertions::assert_eq;

    const GLASS: Translucency = Translucency {
        chrome: 0.62,
        content: 0.84,
        blur: true,
    };

    #[test]
    fn the_window_background_follows_the_translucency() {
        let background = Translucency::window_background;
        assert_eq!(background(None), WindowBackgroundAppearance::Opaque);
        assert_eq!(background(Some(GLASS)), WindowBackgroundAppearance::Blurred);
        let clear = Translucency {
            blur: false,
            ..GLASS
        };
        assert_eq!(
            background(Some(clear)),
            WindowBackgroundAppearance::Transparent
        );
        let solid = Translucency {
            chrome: 1.0,
            content: 1.0,
            blur: true,
        };
        assert_eq!(background(Some(solid)), WindowBackgroundAppearance::Opaque);
    }

    #[test]
    fn an_opaque_palette_paints_the_plain_colors() {
        let palette = Palettes::from_family(&ThemeFamily::new("Test")).dark;
        assert!(!palette.is_translucent());
        assert_eq!(palette.chrome, palette.surface);
        assert_eq!(palette.ground, palette.bg);
        assert_eq!(palette.sheet, palette.bg);
    }

    #[test]
    fn a_translucent_palette_only_changes_the_window_colors() {
        let family = ThemeFamily::new("Test").translucency(Some(GLASS));
        let palette = Palettes::from_family(&family).dark;
        assert!(palette.is_translucent());
        assert_eq!(palette.chrome, palette.surface.opacity(0.62));
        assert_eq!(palette.ground, palette.bg.opacity(0.84));
        assert_eq!(palette.sheet.a, 0.0);
        assert_eq!(palette.bg.a, 1.0);
        assert_eq!(palette.overlay.a, 1.0);
    }

    #[test]
    fn opacities_round_to_whole_percents_in_range() {
        assert_eq!(round_opacity(0.619_999_95), 0.62);
        assert_eq!(round_opacity(0.1), 0.3);
        assert_eq!(round_opacity(1.2), 1.0);
    }
}
