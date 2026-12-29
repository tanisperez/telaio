//! [`NoticeBar`]: the strip across the window, under the title bar or the tabs, that says
//! something about what is open: it changed on the disk, it has changes that are not saved. An
//! [`InlineMessage`](super::InlineMessage) is the one inside a page.

use std::rc::Rc;

use gpui_kit::IntoElement;
use gpui_kit::component::button::Button;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;

use super::{CloseButton, InlineMessageKind, NeutralButtonExt as _};
use crate::PaletteExt;
use crate::metrics::{
    NOTICE_BAR_ACTION_HEIGHT, NOTICE_BAR_HEIGHT, NOTICE_BAR_ICON_SIZE, RADIUS_SM,
};

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// A full width notice: an icon, an optional name in bold, the text, what can be done about it
/// and a close button. A long text wraps and the bar grows.
#[derive(IntoElement)]
pub struct NoticeBar {
    id: SharedString,
    kind: InlineMessageKind,
    text: SharedString,
    icon: Option<Icon>,
    name: Option<SharedString>,
    actions: Vec<(SharedString, Handler)>,
    controls: Vec<AnyElement>,
    on_close: Option<Handler>,
}

impl NoticeBar {
    /// A bar of `kind` that says `text`. `id` must be unique on screen.
    pub fn new(
        id: impl Into<SharedString>,
        kind: InlineMessageKind,
        text: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            kind,
            text: text.into(),
            icon: None,
            name: None,
            actions: Vec::new(),
            controls: Vec::new(),
            on_close: None,
        }
    }

    /// Replaces the icon of the kind.
    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// What the notice is about, in bold before the text, such as the name of a file.
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Adds a text button. They show in the order they are added.
    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.actions.push((label.into(), Rc::new(handler)));
        self
    }

    /// Adds a control of the app after the actions, such as a primary button.
    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.controls.push(control.into_any_element());
        self
    }

    /// Shows a close button at the end. The app takes the bar away.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for NoticeBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        // An informational notice offers something, so it wears the accent and not the info color.
        let (color, background, action_color) = match self.kind {
            InlineMessageKind::Warning => (palette.warning, palette.warning_subtle, palette.fg),
            InlineMessageKind::Danger => (palette.danger, palette.danger_subtle, palette.fg),
            InlineMessageKind::Success => (palette.success, palette.success_subtle, palette.fg),
            InlineMessageKind::Info => (
                palette.accent_text,
                palette.accent_subtle,
                palette.accent_text,
            ),
        };
        let id = self.id;
        let actions = self
            .actions
            .into_iter()
            .enumerate()
            .map(|(index, (label, handler))| {
                Button::new(SharedString::from(format!("{id}-action-{index}")))
                    .neutral_ghost(cx, action_color)
                    .flex_none()
                    .h(px(NOTICE_BAR_ACTION_HEIGHT))
                    .px(px(8.0))
                    .rounded(px(RADIUS_SM))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                    .on_click(move |_, window, cx| handler(window, cx))
            })
            .collect::<Vec<_>>();
        h_flex()
            .id(id.clone())
            .role(Role::Status)
            .flex_none()
            .w_full()
            .min_h(px(NOTICE_BAR_HEIGHT))
            .gap(px(8.0))
            .pl(px(16.0))
            .pr(px(8.0))
            .py(px(4.0))
            .bg(background)
            .border_b_1()
            .border_color(palette.border)
            .text_color(palette.fg)
            .child(
                self.icon
                    .unwrap_or_else(|| self.kind.icon())
                    .flex_none()
                    .with_size(px(NOTICE_BAR_ICON_SIZE))
                    .text_color(color),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.0))
                    .children(self.name.map(|name| {
                        div()
                            .flex_none()
                            .max_w(relative(0.5))
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name)
                    }))
                    .child(div().min_w_0().child(self.text)),
            )
            .children(actions)
            .children(self.controls)
            .children(self.on_close.map(|handler| {
                CloseButton::new(SharedString::from(format!("{id}-close")))
                    .tooltip(t!("telaio.close"))
                    .on_click(move |_, window, cx| handler(window, cx))
            }))
    }
}
