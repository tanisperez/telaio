//! The small pieces of a title bar and of the bars under it: [`title_button`],
//! [`vertical_divider`] and [`no_drag`].

use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::Palette;
use crate::components::IconButton;
use crate::metrics::{TITLE_BUTTON_ICON_SIZE, TITLE_BUTTON_SIZE};

/// An [`IconButton`] of the size that fits a title bar.
pub fn title_button(id: impl Into<ElementId>, icon: impl Into<Icon>) -> IconButton {
    IconButton::new(id, icon)
        .box_size(TITLE_BUTTON_SIZE)
        .icon_size(TITLE_BUTTON_ICON_SIZE)
}

/// A thin line, `height` pixels tall, between groups of controls in a row.
pub fn vertical_divider(height: f32, palette: &Palette) -> Div {
    div()
        .flex_none()
        .w(px(1.0))
        .h(px(height))
        .bg(palette.border)
}

/// Wraps a control of the title bar so the mouse reaches it: the whole bar is a window drag area,
/// and on Windows the system would take the clicks.
pub fn no_drag(control: impl IntoElement) -> Div {
    div().flex_none().occlude().child(control)
}
