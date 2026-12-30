//! [`IconButton`]: a small icon-only ghost button, in the 24 and 28 px sizes.
//!
//! Wraps gpui-kit's [`Button`]: its click, disabled and tooltip handling work as is. The icon
//! color is pinned to [`crate::Palette::fg_muted`] and the hover and pressed fills are the
//! neutral `hover`/`pressed` tokens ([`NeutralButtonExt::neutral_ghost`]), not the ghost
//! variant's accent tinted hover (Postino #138).

use gpui_kit::IntoElement;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::NeutralButtonExt;
use super::buttons::DISABLED_OPACITY;
use crate::PaletteExt;
use crate::metrics::{ICON_BUTTON_LG, ICON_BUTTON_SM};

/// The background of a [`IconButton::tint`] button under the pointer and pressed, as an opacity of
/// its color.
const TINT_HOVER: f32 = 0.22;
const TINT_PRESSED: f32 = 0.34;

/// The share of a `Size::Size` button that gpui-kit gives to its icon.
const ICON_SCALE: f32 = 0.75;

/// An icon-only button without a border, a 24 or 28 px square.
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: Icon,
    large: bool,
    box_size: Option<f32>,
    icon_size: Option<f32>,
    disabled: bool,
    selected: bool,
    tint: Option<Hsla>,
    tooltip: Option<SharedString>,
    on_click: Option<ClickHandler>,
}

/// A boxed click handler, factored out because clippy's `type_complexity` flags the inline form.
type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

impl IconButton {
    /// A small (24x24) icon button.
    pub fn new(id: impl Into<ElementId>, icon: impl Into<Icon>) -> Self {
        Self {
            id: id.into(),
            icon: icon.into(),
            large: false,
            box_size: None,
            icon_size: None,
            disabled: false,
            selected: false,
            tint: None,
            tooltip: None,
            on_click: None,
        }
    }

    /// Switches to the large (28x28) size.
    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }

    /// Keeps the small icon but makes the button a `size` x `size` square, for a roomier hover
    /// background.
    pub fn box_size(mut self, size: f32) -> Self {
        self.box_size = Some(size);
        self
    }

    /// Draws the icon `size` px wide instead of the size's own (14 px small, 21 px large), for a
    /// header whose icons are bigger than the toolbar's (ted #134). Combine it with
    /// [`Self::box_size`] for the square around it.
    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = Some(size);
        self
    }

    /// Sets a tooltip shown on hover.
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// Disables the button (45% opacity, no click).
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Shows the button as a toggle that is on: `accent_subtle` behind an `accent_text` icon, as
    /// the panel toggles of a status bar (ted #181, the explorer's Follow the opened file).
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Draws the icon in `color`, with a hover of the same color: for what a click does at once,
    /// as running (`success`) or stopping (`danger`) a program (ted #250).
    pub fn tint(mut self, color: Hsla) -> Self {
        self.tint = Some(color);
        self
    }

    /// Sets the click handler.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl IconButton {
    /// The underlying [`Button`], for callers that attach a gpui-kit trait to it, such as a
    /// dropdown menu (the button is not an element of its own, so the trait cannot go on
    /// `IconButton`).
    pub(crate) fn into_button(self, cx: &App) -> Button {
        let palette = cx.palette();
        let size = if let Some(icon) = self.icon_size {
            // gpui-kit draws the icon of a `Size::Size` button at three quarters of it; the box
            // goes back to the button's own size just below.
            gpui_kit::component::Size::Size(px(icon / ICON_SCALE))
        } else if self.large {
            gpui_kit::component::Size::Size(px(ICON_BUTTON_LG))
        } else {
            gpui_kit::component::Size::Small
        };

        let color = self.tint.unwrap_or(palette.fg_muted);
        let button = Button::new(self.id);
        let button = match self.tint {
            Some(tint) => {
                let transparent = tint.opacity(0.0);
                button
                    .custom(
                        ButtonCustomVariant::new(cx)
                            .color(transparent)
                            .foreground(tint)
                            .hover(tint.opacity(TINT_HOVER))
                            .active(tint.opacity(TINT_PRESSED)),
                    )
                    .bg(transparent)
            }
            None => button.neutral_ghost(cx, palette.fg_muted),
        };
        let mut button = button
            .with_size(size)
            .icon(self.icon)
            .text_color(color)
            .disabled(self.disabled)
            // The fixed text color hides the theme's disabled look, so dim it like the buttons.
            .when(self.disabled, |button| button.opacity(DISABLED_OPACITY))
            .when(self.selected, |button| {
                button
                    .bg(palette.accent_subtle)
                    .text_color(palette.accent_text)
            });
        if let Some(size) = self.box_size {
            button = button.size(px(size));
        } else if self.icon_size.is_some() {
            let side = if self.large {
                ICON_BUTTON_LG
            } else {
                ICON_BUTTON_SM
            };
            button = button.size(px(side));
        }
        if let Some(tooltip) = self.tooltip {
            button = button.tooltip(tooltip);
        }
        if let Some(handler) = self.on_click {
            button = button.on_click(move |event, window, cx| handler(event, window, cx));
        }
        button
    }
}

impl RenderOnce for IconButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_button(cx)
    }
}
