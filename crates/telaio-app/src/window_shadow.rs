//! A deeper shadow for the windows whose frame the app draws (Linux).
//!
//! The frame of gpui-component casts a light shadow, much weaker than the one KDE gives to its
//! windows, so an app looked flat next to them. Its size and strength are fixed there: this paints
//! another shadow under it, in the same margin around the window.

use gpui_kit::base::{Root, RootPlugin};
use gpui_kit::*;

/// The margin gpui-component leaves around the frame for its shadow (`SHADOW_SIZE` in its
/// `window_border.rs`, private there). Nothing can be painted beyond it.
const MARGIN: f32 = 20.0;
/// The shadow has to fade out inside [`MARGIN`], or the edge of the window would cut it: gpui still
/// paints 1% of it at 2.3 times the blur.
const BLUR: f32 = 8.5;
const DROP: f32 = 2.0;
/// Next to the frame it darkens the desktop as much as the shadow of KDE's Breeze.
const STRENGTH: f32 = 0.55;
/// How much of it is left while another window has the focus, as in gpui-component.
const INACTIVE: f32 = 0.7;

/// Gives the shadow to every window opened from now on. Call after `gpui_kit::init`: the frame has
/// to be there already, to go over the shadow.
pub(crate) fn init(cx: &mut App) {
    if cfg!(target_os = "linux") {
        Root::register_plugin(cx, |_, _| WindowShadow);
    }
}

struct WindowShadow;

impl Render for WindowShadow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl RootPlugin for WindowShadow {
    fn decorate(
        &self,
        surface: AnyElement,
        _: &Root,
        _: &mut Window,
        _: &mut App,
    ) -> impl IntoElement {
        div()
            .size_full()
            .child(
                canvas(
                    |_, _, _| (),
                    |bounds, _, window, cx| paint(bounds, window, cx),
                )
                .absolute()
                .size_full(),
            )
            .child(surface)
    }

    fn has_open_layers(&self, _: &App) -> bool {
        false
    }
}

fn paint(bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    // The system draws the frame, or the window has no space around it.
    let Decorations::Client { tiling } = window.window_decorations() else {
        return;
    };
    if tiling.is_tiled() {
        return;
    }
    let focus = if window.is_window_active() {
        1.0
    } else {
        INACTIVE
    };
    let shadow = BoxShadow {
        color: hsla(0.0, 0.0, 0.0, STRENGTH * focus),
        offset: point(px(0.0), px(DROP)),
        blur_radius: px(BLUR),
        spread_radius: px(0.0),
        inset: false,
    };
    let radii = gpui_kit::component::window_corner_radii(window, cx);
    let frame = bounds.inset(px(MARGIN));
    // gpui paints a shadow under the whole box: a translucent window would show it.
    for region in around(bounds, frame, radii.top_left) {
        window.with_content_mask(Some(ContentMask { bounds: region }), |window| {
            window.paint_drop_shadows(frame, radii, std::slice::from_ref(&shadow));
        });
    }
}

/// What of the window is outside its frame: the four sides, and the square of each round corner.
fn around(window: Bounds<Pixels>, frame: Bounds<Pixels>, radius: Pixels) -> Vec<Bounds<Pixels>> {
    let corner = size(radius, radius);
    let sides = [
        Bounds::from_corners(window.origin, point(window.right(), frame.top())),
        Bounds::from_corners(point(window.left(), frame.bottom()), window.bottom_right()),
        Bounds::from_corners(
            point(window.left(), frame.top()),
            point(frame.left(), frame.bottom()),
        ),
        Bounds::from_corners(
            point(frame.right(), frame.top()),
            point(window.right(), frame.bottom()),
        ),
        Bounds::new(frame.origin, corner),
        Bounds::new(point(frame.right() - radius, frame.top()), corner),
        Bounds::new(point(frame.left(), frame.bottom() - radius), corner),
        Bounds::new(
            point(frame.right() - radius, frame.bottom() - radius),
            corner,
        ),
    ];
    sides
        .into_iter()
        .filter(|side| side.size.width > px(0.0) && side.size.height > px(0.0))
        .collect()
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, Pixels, point, px, size};
    use pretty_assertions::assert_eq;

    use super::{MARGIN, around};

    fn area(bounds: &Bounds<Pixels>) -> f32 {
        f32::from(bounds.size.width) * f32::from(bounds.size.height)
    }

    #[test]
    fn the_shadow_is_painted_only_outside_the_frame() {
        let window = Bounds::new(point(px(0.0), px(0.0)), size(px(300.0), px(200.0)));
        let frame = window.inset(px(MARGIN));
        let square = around(window, frame, px(0.0));
        assert_eq!(
            square.iter().map(area).sum::<f32>(),
            area(&window) - area(&frame)
        );
        assert!(square.iter().all(|side| !side.intersects(&frame)));
        // A round corner leaves a piece of its square outside the frame.
        assert_eq!(around(window, frame, px(10.0)).len(), 8);
    }
}
