//! [`ScrollbarOverlay`]: an always-shown vertical scrollbar laid over a scrolling area, and
//! [`across_overlay`], the same at the bottom.
//!
//! Wraps gpui-kit's `Scrollbar` in `ScrollbarMode::Always`, unlike the theme's default that only
//! shows it while scrolling: on a short window nothing else tells the user that more content lies
//! below. Its track is transparent with no border, so only the thumb stands out: the theme's
//! track color is the window's `bg`, which would show as a darker strip on a modal, and an opaque
//! one would square off a rounded corner where the content reaches the bottom.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::IntoElement;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarHandle, ScrollbarMode};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::{Palette, PaletteExt};

/// A vertical scrollbar for the area scrolled with `handle`.
///
/// Put it in a `relative()` wrapper next to the scrolling element, which must call
/// `.track_scroll(&handle)` with the same handle:
///
/// ```ignore
/// div().relative().child(v_flex().id("body").overflow_y_scroll().track_scroll(&handle))
///     .child(ScrollbarOverlay::new(&handle))
/// ```
#[derive(IntoElement)]
pub struct ScrollbarOverlay {
    handle: ScrollHandle,
}

impl ScrollbarOverlay {
    /// A scrollbar following `handle`. Nothing is drawn while the content does not overflow.
    pub fn new(handle: &ScrollHandle) -> Self {
        Self {
            handle: handle.clone(),
        }
    }
}

impl RenderOnce for ScrollbarOverlay {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        overlay(&self.handle, None, &cx.palette())
    }
}

/// A [`ScrollbarOverlay`] for a virtualized list (a `UniformListScrollHandle`), whose scrollbar
/// keeps its state under `id`. The list leaves [`crate::metrics::SCROLLBAR_GUTTER`] free at its
/// right so the thumb covers none of its rows' controls.
pub fn list_overlay<H: ScrollbarHandle + Clone>(
    handle: &H,
    id: impl Into<ElementId>,
    palette: &Palette,
) -> Div {
    overlay(handle, Some(id.into()), palette)
}

/// The scrollbar at the bottom of what is wider than its place, for any scroll handle: the
/// `ScrollHandle` of an element that scrolls sideways, or a [`PaintedAcross`]. `id` keeps its
/// state. The content leaves [`crate::metrics::SCROLLBAR_GUTTER`] free at its bottom.
pub fn across_overlay<H: ScrollbarHandle + Clone>(
    handle: &H,
    id: impl Into<ElementId>,
    palette: &Palette,
) -> Div {
    laid_over(Scrollbar::horizontal(handle).id(id.into()), palette)
}

/// The overlay of [`ScrollbarOverlay`] for any scroll handle (a `UniformListScrollHandle` for a
/// virtualized list), with an explicit element `id` for the scrollbar's own state when several
/// share a call site.
pub(crate) fn overlay<H: ScrollbarHandle + Clone>(
    handle: &H,
    id: Option<ElementId>,
    palette: &Palette,
) -> Div {
    let mut scrollbar = Scrollbar::vertical(handle);
    if let Some(id) = id {
        scrollbar = scrollbar.id(id);
    }
    laid_over(scrollbar, palette)
}

/// `scrollbar` always shown, with a transparent track, over its `relative()` parent.
fn laid_over(scrollbar: Scrollbar, palette: &Palette) -> Div {
    let track = palette.overlay.opacity(0.0);
    let scrollbar = scrollbar.mode(ScrollbarMode::Always).styles(move |styles| {
        styles
            .track(|style| style.bg(track).border_color(track))
            .track_hover(|style| style.bg(track).border_color(track))
            .track_active(|style| style.bg(track).border_color(track))
    });
    div().absolute().inset_0().child(scrollbar)
}

/// The sideways scroll of something that is painted and not laid out, such as the lines of a hex
/// viewer: gpui knows neither its width nor where it is. The painter calls [`Self::fit`] in each
/// frame and moves what it paints by [`Self::left`]. Clones share the same place.
#[derive(Clone, Default)]
pub struct PaintedAcross {
    left: Rc<Cell<f32>>,
    width: Rc<Cell<f32>>,
    place: Rc<Cell<Bounds<Pixels>>>,
}

impl PaintedAcross {
    /// Tells the place where the content is seen and its whole width. What was scrolled further
    /// than the new end comes back to it.
    pub fn fit(&self, place: Bounds<Pixels>, width: f32) {
        self.place.set(place);
        self.width.set(width);
        self.set_left(self.left());
    }

    /// How far the content is moved to the left, in pixels.
    pub fn left(&self) -> f32 {
        self.left.get()
    }

    /// Moves the content, never past its ends.
    pub fn set_left(&self, left: f32) {
        self.left.set(left.clamp(0.0, self.furthest()));
    }

    fn furthest(&self) -> f32 {
        (self.width.get() - f32::from(self.place.get().size.width)).max(0.0)
    }

    /// Whether the content is wider than its place, so there is something to scroll.
    pub fn overflows(&self) -> bool {
        self.furthest() > 0.5
    }

    /// Moves as little as needed to show what goes from `from` to `to`. When both do not fit,
    /// `from` shows.
    pub fn reveal(&self, from: f32, to: f32) {
        let seen = f32::from(self.place.get().size.width);
        self.set_left(self.left().max(to - seen).min(from));
    }
}

impl ScrollbarHandle for PaintedAcross {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.place.get()
    }

    fn offset(&self) -> Point<Pixels> {
        point(px(-self.left()), px(0.0))
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.set_left(-f32::from(offset.x));
    }

    fn content_size(&self) -> Size<Pixels> {
        size(px(self.width.get()), self.place.get().size.height)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::scroll::ScrollbarHandle as _;
    use gpui_kit::{Bounds, Pixels, point, px, size};

    use super::PaintedAcross;

    fn seen(width: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(20.0), px(10.0)), size(px(width), px(50.0)))
    }

    #[test]
    fn stays_inside_the_content() {
        let across = PaintedAcross::default();
        across.fit(seen(100.0), 300.0);
        assert!(across.overflows());
        across.set_left(500.0);
        assert_eq!(across.left(), 200.0);
        across.set_left(-5.0);
        assert_eq!(across.left(), 0.0);
        across.set_left(200.0);
        // A wider window shows more, and the end does not leave a gap.
        across.fit(seen(250.0), 300.0);
        assert_eq!(across.left(), 50.0);
        across.fit(seen(400.0), 300.0);
        assert_eq!(across.left(), 0.0);
        assert!(!across.overflows());
    }

    #[test]
    fn reveals_with_the_least_movement() {
        let across = PaintedAcross::default();
        across.fit(seen(100.0), 300.0);
        across.reveal(20.0, 40.0);
        assert_eq!(across.left(), 0.0);
        across.reveal(150.0, 170.0);
        assert_eq!(across.left(), 70.0);
        across.reveal(60.0, 80.0);
        assert_eq!(across.left(), 60.0);
        // Wider than the place: its start shows.
        across.reveal(100.0, 290.0);
        assert_eq!(across.left(), 100.0);
    }

    #[test]
    fn the_scrollbar_and_the_painter_share_the_place() {
        let across = PaintedAcross::default();
        across.fit(seen(100.0), 300.0);
        across.clone().set_offset(point(px(-30.0), px(0.0)));
        assert_eq!(across.left(), 30.0);
        assert_eq!(across.offset(), point(px(-30.0), px(0.0)));
        assert_eq!(across.content_size(), size(px(300.0), px(50.0)));
    }
}
