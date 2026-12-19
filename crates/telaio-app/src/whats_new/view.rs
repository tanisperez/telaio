//! [`WhatsNewView`], the What's new tab.

use gpui_kit::assets::IconName;
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use telaio_ui::PaletteExt;
use telaio_ui::components::scrollbar::ScrollbarOverlay;
use telaio_ui::components::{SecondaryButton, labelled_checkbox};

use crate::AppIdentity;

/// Widest the column gets, centered in the tab.
const COLUMN_WIDTH: f32 = 760.0;
/// Space over the header.
const TOP_PADDING: f32 = 56.0;

/// What the tab asks the app to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhatsNewEvent {
    /// The "Show after an update" checkbox changed: save it in the app's `show_whats_new`
    /// setting.
    ShowAfterUpdate(bool),
}

/// The What's new tab of `identity`'s running version.
pub struct WhatsNewView {
    identity: &'static AppIdentity,
    text: Entity<TextViewState>,
    scroll: ScrollHandle,
    show_after_update: bool,
    focus: FocusHandle,
}

impl EventEmitter<WhatsNewEvent> for WhatsNewView {}

impl Focusable for WhatsNewView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl WhatsNewView {
    /// The tab for `notes`, the embedded release notes of this version (`None` in a build that
    /// has none yet), with the checkbox showing `show_after_update`. Parses the Markdown once,
    /// here: render does no Markdown work.
    pub fn new(
        identity: &'static AppIdentity,
        notes: Option<&str>,
        show_after_update: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = match notes {
            Some(notes) => super::link_issues(notes, identity.repository),
            None => t!("telaio_app.whats_new.no_notes").into_owned(),
        };
        Self {
            identity,
            text: cx.new(|cx| TextViewState::markdown(&text, cx)),
            scroll: ScrollHandle::new(),
            show_after_update,
            focus: cx.focus_handle(),
        }
    }

    /// The title of the tab, "What's new".
    pub fn tab_title() -> SharedString {
        t!("telaio_app.whats_new.tab").into_owned().into()
    }

    /// Follows the setting when it changes elsewhere, such as in Settings.
    pub fn set_show_after_update(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.show_after_update != on {
            self.show_after_update = on;
            cx.notify();
        }
    }
}

impl Render for WhatsNewView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let release = self.identity.release_notes_url();
        let header = h_flex()
            .items_start()
            .justify_between()
            .gap(px(16.0))
            .pb(px(20.0))
            .border_b_1()
            .border_color(palette.border)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(24.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.fg)
                            .child(t!(
                                "telaio_app.whats_new.title",
                                app = self.identity.name,
                                version = self.identity.version
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(palette.fg_muted)
                            .child(t!("telaio_app.whats_new.subtitle")),
                    ),
            )
            .child(
                SecondaryButton::new("whats-new-release", t!("telaio_app.whats_new.release_page"))
                    .icon(Icon::new(IconName::ExternalLink))
                    .on_click(move |_, _, cx| cx.open_url(&release)),
            );
        let notes = div()
            .pt(px(20.0))
            .text_size(px(14.0))
            .text_color(palette.fg)
            .child(TextView::new(&self.text));
        let view = cx.weak_entity();
        let footer = h_flex()
            .pt(px(16.0))
            .border_t_1()
            .border_color(palette.border)
            .text_size(px(12.5))
            .child(div().flex_1())
            .child(
                labelled_checkbox(
                    "whats-new-show-after-update",
                    self.show_after_update,
                    t!("telaio_app.whats_new.show_after_update"),
                    &palette,
                )
                .on_change(move |checked, _, cx| {
                    let checked = *checked;
                    let _ = view.update(cx, |view, cx| {
                        view.show_after_update = checked;
                        cx.emit(WhatsNewEvent::ShowAfterUpdate(checked));
                        cx.notify();
                    });
                }),
            );
        let column = v_flex()
            .w_full()
            .max_w(px(COLUMN_WIDTH))
            .pt(px(TOP_PADDING))
            .px(px(40.0))
            .pb(px(32.0))
            .child(header)
            .child(notes)
            .child(div().flex_1().min_h(px(24.0)))
            .child(footer);
        // Not `overflow_scrollbar`: its wrapper stretches the content to the area's height, so
        // the tab would no longer scroll.
        div()
            .relative()
            .size_full()
            .bg(palette.bg)
            .track_focus(&self.focus)
            .child(
                div()
                    .id("whats-new-tab")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(
                        h_flex()
                            .w_full()
                            .min_h_full()
                            .items_stretch()
                            .justify_center()
                            .child(column),
                    ),
            )
            .child(ScrollbarOverlay::new(&self.scroll))
    }
}
