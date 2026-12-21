//! [`NoticeButton`]: the accent button of a title bar that says something waits for the user, a
//! downloaded update first of all (ted #213). It pulses [`PULSES`] times when it appears, then
//! stays still, so an idle window does no work.
//!
//! A click runs [`NoticeButton::on_click`], or opens the menu of [`NoticeButton::menu`].

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::IntoElement;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu};
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::PaletteExt as _;
use crate::components::OpenOnClickExt as _;
use crate::metrics::{NOTICE_BUTTON_HEIGHT, NOTICE_BUTTON_ICON_SIZE, NOTICE_BUTTON_TEXT_SIZE};

/// How many times the button pulses when it appears.
pub const PULSES: u32 = 3;
/// How long each pulse takes.
const PULSE_DURATION: Duration = Duration::from_millis(1200);
/// Repaints per second while it pulses: enough for a slow change of color.
const PULSE_FPS: f32 = 30.0;
/// How far a pulse goes from the accent toward `accent_subtle`.
const PULSE_DEPTH: f32 = 0.75;
/// Corner radius of the button.
const RADIUS: f32 = 7.0;
/// Horizontal padding of the button.
const PADDING_X: f32 = 10.0;

type ClickHandler = Rc<dyn Fn(&mut Window, &mut App)>;
type MenuBuilder = Rc<dyn Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu>;

/// What a click does.
enum OnClick {
    Nothing,
    Run(ClickHandler),
    Menu(MenuBuilder),
}

/// An accent button that pulses when it appears. See the module docs.
#[derive(IntoElement)]
pub struct NoticeButton {
    id: SharedString,
    label: SharedString,
    icon: Option<Icon>,
    tooltip: Option<SharedString>,
    on_click: OnClick,
}

impl NoticeButton {
    /// A button named `id`. Another `id` pulses again, so put what the notice is about in it (the
    /// version of an update).
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            tooltip: None,
            on_click: OnClick::Nothing,
        }
    }

    /// The icon before the label.
    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// The tooltip.
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// Runs `handler` on click.
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = OnClick::Run(Rc::new(handler));
        self
    }

    /// Opens a menu on click, under the button and aligned to its right edge.
    pub fn menu(
        mut self,
        build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> Self {
        self.on_click = OnClick::Menu(Rc::new(build));
        self
    }
}

impl RenderOnce for NoticeButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        // The box behind paints the accent, so only it is animated; the button is clear and
        // tints it under the pointer.
        let over = |color: Hsla| color.opacity(0.14);
        let variant = ButtonCustomVariant::new(cx)
            .color(palette.accent.opacity(0.0))
            .foreground(palette.accent_fg)
            .hover(over(palette.accent_fg))
            .active(over(palette.accent_fg).opacity(1.8));
        let button = Button::new(SharedString::from(format!("{}-button", self.id)))
            .custom(variant)
            .h(px(NOTICE_BUTTON_HEIGHT))
            .px(px(PADDING_X))
            .rounded(px(RADIUS))
            .child(
                h_flex()
                    .gap(px(6.0))
                    .items_center()
                    .text_size(px(NOTICE_BUTTON_TEXT_SIZE))
                    .font_weight(FontWeight::MEDIUM)
                    .whitespace_nowrap()
                    .text_color(palette.accent_fg)
                    .children(
                        self.icon
                            .map(|icon| icon.with_size(px(NOTICE_BUTTON_ICON_SIZE))),
                    )
                    .child(self.label),
            )
            .when_some(self.tooltip, |button, tooltip| button.tooltip(tooltip));
        let button = match self.on_click {
            OnClick::Nothing => button.into_any_element(),
            OnClick::Run(handler) => button
                .on_click(move |_, window, cx| handler(window, cx))
                .into_any_element(),
            OnClick::Menu(build) => button
                .open_on_click()
                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, window, cx| {
                    build(menu, window, cx)
                })
                .into_any_element(),
        };
        let (accent, dim) = (
            palette.accent,
            palette
                .accent
                .blend(palette.accent_subtle.opacity(PULSE_DEPTH)),
        );
        div()
            .flex_none()
            .rounded(px(RADIUS))
            .bg(accent)
            .child(button)
            .with_animation(
                self.id,
                Animation::new(PULSE_DURATION * PULSES).with_max_fps(PULSE_FPS),
                move |button, progress| button.bg(mix(accent, dim, pulse(progress))),
            )
    }
}

/// How far the pulse is, 0 to 1, at `progress` of the whole animation: [`PULSES`] waves that
/// start and end at 0.
fn pulse(progress: f32) -> f32 {
    let turn = progress * PULSES as f32 * std::f32::consts::TAU;
    (1.0 - turn.cos()) / 2.0
}

/// The color `amount` of the way from `from` to `to`, both opaque.
fn mix(from: Hsla, to: Hsla, amount: f32) -> Hsla {
    from.blend(to.opacity(amount))
}

#[cfg(test)]
mod tests {
    use super::{PULSES, pulse};

    #[test]
    fn the_pulse_starts_and_ends_still_and_peaks_once_per_turn() {
        assert!(pulse(0.0) < 0.001);
        assert!(pulse(1.0) < 0.001);
        for turn in 0..PULSES {
            let start = turn as f32 / PULSES as f32;
            assert!(pulse(start) < 0.001);
            assert!(pulse(start + 0.5 / PULSES as f32) > 0.999);
        }
    }
}
