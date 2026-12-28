//! Small helpers to start the app and open its main window the same way in every app. They are
//! meant to be called from the app's own `main`, which keeps its flow (settings, open queue,
//! root view, debug hooks):
//!
//! ```ignore
//! let app = telaio_app::window::application();
//! app.run(move |cx| {
//!     telaio_app::window::init(cx, &IDENTITY);
//!     // key bindings, telaio_ui::install(...)
//!     let options = telaio_app::window::options(cx, &IDENTITY, WindowSizes::default());
//!     cx.spawn(async move |cx| {
//!         cx.open_window(options, |window, cx| {
//!             choice.apply(Some(window), cx);
//!             let view = cx.new(|cx| MyView::new(window, cx));
//!             telaio_app::window::follow_system_appearance(window, |cx| ...);
//!             cx.new(|cx| Root::new(view, window, cx))
//!         })
//!         .await
//!     })
//!     .detach();
//! });
//! ```

use gpui_kit::component::TitleBar;
use gpui_kit::component::theme::Theme;
use gpui_kit::*;

use telaio_ui::PaletteExt as _;

use crate::AppIdentity;

/// Width of the frame border gpui-kit draws around a client decorated window (`BORDER_SIZE` in
/// its `window_border.rs`, private there).
const FRAME_BORDER: f32 = 1.0;

/// The corner radii for what paints a background in a corner of the window: the window's own
/// radii (telaio's theme rounds it on Linux) less the frame border, so the content is concentric
/// with the border's inner edge. With the window's radii as they are, the content's curve sits
/// a fraction of a pixel inside that edge, and the desktop shows through the gap: the border
/// seems to fade along the curve. Zero where the window is square.
pub fn content_corner_radii(window: &Window, cx: &App) -> Corners<Pixels> {
    inside_border(gpui_kit::component::window_corner_radii(window, cx))
}

fn inside_border(radii: Corners<Pixels>) -> Corners<Pixels> {
    let inner = |radius: Pixels| (radius - px(FRAME_BORDER)).max(px(0.0));
    Corners {
        top_left: inner(radii.top_left),
        top_right: inner(radii.top_right),
        bottom_right: inner(radii.bottom_right),
        bottom_left: inner(radii.bottom_left),
    }
}

/// Rounds what paints a background in a corner of the window to [`content_corner_radii`], so
/// it follows the window's rounded frame on Linux and stays square elsewhere, maximized or tiled.
/// Implemented for every `Styled` element:
///
/// ```ignore
/// use telaio_app::window::WindowCorners as _;
///
/// v_flex().size_full().bg(background).window_corners(window, cx) // the root view
/// h_flex().h(px(24.0)).bg(surface).window_bottom_corners(window, cx) // the status bar
/// ```
///
/// The title bar is [`title_bar`], already rounded.
pub trait WindowCorners: Styled + Sized {
    /// All four corners, for the root view that fills the window.
    fn window_corners(self, window: &Window, cx: &App) -> Self {
        let radii = content_corner_radii(window, cx);
        self.rounded_tl(radii.top_left)
            .rounded_tr(radii.top_right)
            .rounded_br(radii.bottom_right)
            .rounded_bl(radii.bottom_left)
    }

    /// The top corners, for a bar along the top edge.
    fn window_top_corners(self, window: &Window, cx: &App) -> Self {
        let radii = content_corner_radii(window, cx);
        self.rounded_tl(radii.top_left).rounded_tr(radii.top_right)
    }

    /// The bottom corners, for a bar along the bottom edge, such as the status bar.
    fn window_bottom_corners(self, window: &Window, cx: &App) -> Self {
        let radii = content_corner_radii(window, cx);
        self.rounded_bl(radii.bottom_left)
            .rounded_br(radii.bottom_right)
    }
}

impl<E: Styled> WindowCorners for E {}

/// gpui-kit's `TitleBar` with its top corners inside the frame's border. `TitleBar::new()` alone
/// rounds them with the window's own radii, so on Linux its background reaches over the border's
/// curve and the corner looks blurred. Use this instead of `TitleBar::new()` in every app.
pub fn title_bar(window: &Window, cx: &App) -> TitleBar {
    let palette = cx.palette();
    let bar = TitleBar::new().window_top_corners(window, cx);
    // gpui-kit mixes the bar's color itself, opaque.
    if palette.is_translucent() {
        bar.bg(palette.chrome)
    } else {
        bar
    }
}

/// The window size used when the OS reports no display at the time the window opens.
const FALLBACK_SIZE: (f32, f32) = (1280.0, 760.0);

/// How much of the display's visible area a window may take at most.
const MAX_DISPLAY_FRACTION: f32 = 0.9;

/// The sizes of the main window, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowSizes {
    /// The size the window opens with, capped to 90% of the display's visible bounds.
    pub default: (f32, f32),
    /// The smallest size the user can resize it to.
    pub min: (f32, f32),
}

impl Default for WindowSizes {
    /// 1440x900, at least 760x480.
    fn default() -> Self {
        Self {
            default: (1440.0, 900.0),
            min: (760.0, 480.0),
        }
    }
}

/// The gpui application with the complete Lucide icon catalog registered.
///
/// `with_assets` registers the bundled icon SVGs: without it every `Icon` (tree chevrons, window
/// controls, checkboxes) renders as empty space. `gpui_kit::assets::Assets` only embeds a small
/// curated subset; `AllAssets` embeds the full catalog (`gpui_kit::assets::IconName`), a strict
/// superset of it.
pub fn application() -> Application {
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets)
}

/// Gives the OS the app's id and name (the AppUserModelID on Windows, the name for notifications
/// elsewhere), runs `gpui_kit::init` and gives the windows their shadow on Linux. Call first inside
/// `Application::run`.
pub fn init(cx: &mut App, identity: &AppIdentity) {
    cx.set_app_identity(identity.app_id, identity.name);
    gpui_kit::init(cx);
    crate::window_shadow::init(cx);
}

/// The options of the main window: centered at `sizes.default` capped to 90% of the display's
/// visible bounds, client side decorations on Linux so the `TitleBar` is the only one (`Root`
/// then draws the border and resize edges; other platforms ignore the option), and the app id as
/// the Wayland `app_id` and X11 `WM_CLASS`, which must match the desktop file for the right icon
/// and name in the dock and alt-tab.
///
/// `cx.primary_display()` can legitimately return nothing while the app starts: on Wayland the
/// compositor hands over the display only after the window's first configure event, which no
/// synchronous call at window creation can observe. Without a fallback, gpui's own default
/// placement can come out taller than the visible screen and hide the status bar, so a fixed
/// 1280x760 is used then.
pub fn options(cx: &App, identity: &AppIdentity, sizes: WindowSizes) -> WindowOptions {
    let window_bounds = match cx.primary_display() {
        Some(display) => {
            let visible = display.visible_bounds();
            let cap = size(
                visible.size.width * MAX_DISPLAY_FRACTION,
                visible.size.height * MAX_DISPLAY_FRACTION,
            );
            let target = size(px(sizes.default.0), px(sizes.default.1)).min(&cap);
            WindowBounds::Windowed(Bounds::centered_at(visible.center(), target))
        }
        None => WindowBounds::Windowed(Bounds {
            origin: point(px(0.0), px(0.0)),
            size: size(px(FALLBACK_SIZE.0), px(FALLBACK_SIZE.1)),
        }),
    };
    WindowOptions {
        window_bounds: Some(window_bounds),
        window_min_size: Some(size(px(sizes.min.0), px(sizes.min.1))),
        window_decorations: Some(WindowDecorations::Client),
        app_id: Some(identity.app_id.to_string()),
        ..TitleBar::window_options()
    }
}

/// Keeps the theme in step with the OS light or dark setting while `follows_system` says the
/// app's current choice is `System`.
///
/// The observer is always attached, whatever the choice at startup: a settings view can switch to
/// `System` at any time and must start following the OS at once. Asking the app on every OS change
/// (instead of attaching only when the choice is `System`) is what lets `Light` and `Dark` stop
/// following it without detaching anything: the observer simply does nothing while they are
/// active. Idle windows do no work, since it only runs when the OS appearance changes.
pub fn follow_system_appearance(
    window: &mut Window,
    follows_system: impl Fn(&App) -> bool + 'static,
) {
    window
        .observe_window_appearance(move |window, cx| {
            if follows_system(cx) {
                Theme::sync_system_appearance(Some(window), cx);
                telaio_ui::translucency::clear_root_background(cx);
            }
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::WindowSizes;
    use gpui_kit::{Corners, px};

    #[test]
    fn content_corners_sit_inside_the_frame_border() {
        let radii = Corners {
            top_left: px(10.0),
            top_right: px(10.0),
            bottom_right: px(0.0),
            bottom_left: px(0.5),
        };
        let inner = super::inside_border(radii);
        assert_eq!(inner.top_left, px(9.0));
        assert_eq!(inner.top_right, px(9.0));
        assert_eq!(inner.bottom_right, px(0.0));
        assert_eq!(inner.bottom_left, px(0.0));
    }
    use pretty_assertions::assert_eq;

    #[test]
    fn the_default_sizes_are_the_apps_usual_ones() {
        let sizes = WindowSizes::default();
        assert_eq!(sizes.default, (1440.0, 900.0));
        assert_eq!(sizes.min, (760.0, 480.0));
    }
}
