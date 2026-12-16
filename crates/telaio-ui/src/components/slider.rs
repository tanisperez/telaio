//! [`Slider`]: a horizontal slider for one value, as the opacity of a terminal's background
//! (tterm #63).
//!
//! gpui-component's `Slider` paints its track with the accent at 20 %, which does not match the
//! other controls. This one is built on gpui-base's unstyled pieces, which keep the behavior
//! (pointer, drag, keys, accessibility): a `border_strong` track, an accent fill up to the value
//! and a light thumb with the card shadow, ringed with the focus halo while it has the focus.
//!
//! The value lives in a [`SliderState`] entity the app keeps between frames; it emits
//! [`SliderEvent::Change`] while the value moves and [`SliderEvent::Release`] when the pointer
//! lets go.

use gpui_kit::IntoElement;
use gpui_kit::base::{Slider as BaseSlider, SliderIndicator, SliderThumb, SliderTrack};
use gpui_kit::prelude::*;
use gpui_kit::*;

pub use gpui_kit::component::slider::{SliderEvent, SliderState, SliderValue};

use crate::PaletteExt as _;
use crate::metrics::{INPUT_HALO, SLIDER_HEIGHT, SLIDER_THUMB_SIZE, SLIDER_TRACK_HEIGHT};

/// A horizontal slider over `state`. It takes the width of its parent: give the parent one.
#[derive(IntoElement)]
pub struct Slider {
    state: Entity<SliderState>,
    disabled: bool,
    label: Option<SharedString>,
}

impl Slider {
    /// A slider showing and changing `state`.
    pub fn new(state: &Entity<SliderState>) -> Self {
        Self {
            state: state.clone(),
            disabled: false,
            label: None,
        }
    }

    /// Greys the slider out and ignores the pointer and the keys.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The label read by screen readers, usually the label of its row.
    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        let fraction = self.state.read(cx).percentage().end;
        let focus = window
            .use_keyed_state(
                ("telaio-slider-focus", self.state.entity_id()),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let focused = focus.is_focused(window);
        let (track, fill, thumb) = if self.disabled {
            (palette.border, palette.border_strong, palette.fg_subtle)
        } else {
            (palette.border_strong, palette.accent, palette.accent_fg)
        };
        let halo = palette.focus_halo;
        let shadow = palette.shadow.clone();
        // The thumb carries the halo as its padding, so the ring sits outside the thumb.
        let outer = SLIDER_THUMB_SIZE + 2.0 * INPUT_HALO;
        let offset = (SLIDER_TRACK_HEIGHT - outer) / 2.0;
        BaseSlider::new(&self.state)
            .horizontal()
            .disabled(self.disabled)
            .when(!self.disabled, |slider| slider.track_focus(&focus))
            .when_some(self.label, |slider, label| {
                slider.accessibility_label(label)
            })
            .w_full()
            .h(px(SLIDER_HEIGHT))
            .flex()
            .items_center()
            .when(!self.disabled, |slider| slider.cursor_pointer())
            .child(
                SliderTrack::new(&self.state)
                    .disabled(self.disabled)
                    .flex()
                    .items_center()
                    .w_full()
                    .h(px(SLIDER_HEIGHT))
                    .child(
                        SliderIndicator::new(&self.state)
                            .relative()
                            .w_full()
                            .h(px(SLIDER_TRACK_HEIGHT))
                            .rounded_full()
                            .bg(track)
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top_0()
                                    .h_full()
                                    .w(relative(fraction))
                                    .rounded_full()
                                    .bg(fill),
                            )
                            .child(
                                SliderThumb::new(&self.state)
                                    .disabled(self.disabled)
                                    .absolute()
                                    .top(px(offset))
                                    .left(relative(fraction))
                                    .ml(px(-outer / 2.0))
                                    .size(px(outer))
                                    .p(px(INPUT_HALO))
                                    .rounded_full()
                                    .when(focused, |ring| ring.bg(halo))
                                    .child(
                                        div().size_full().rounded_full().bg(thumb).shadow(shadow),
                                    ),
                            ),
                    ),
            )
    }
}
