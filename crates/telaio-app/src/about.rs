//! The header of an About pane: the logo square with the app's initial, or the app's own logo, the name, the version and
//! platform, the line crediting telaio with a link to it, and the release notes and GitHub
//! buttons. Everything the pane shows below it (updates, install source) is the app's own.

use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use telaio_ui::Palette;
use telaio_ui::components::SecondaryButton;

use crate::AppIdentity;

/// The About header for `identity`, running on `platform` (for example `Linux x86_64`). The
/// version is the identity's, the release notes button opens its tag on GitHub, and the GitHub
/// button opens its repository. Texts follow the active language.
///
/// `mono_font_family` is the font of the version numbers. Cheap to build: no IO and nothing
/// proportional to data, so it can be called from `render`.
pub fn header(
    identity: &AppIdentity,
    platform: &str,
    palette: &Palette,
    mono_font_family: &SharedString,
) -> AnyElement {
    let initial: String = identity.name.chars().take(1).collect();
    let logo = div()
        .flex_none()
        .size(px(LOGO_SIZE))
        .rounded(px(11.0))
        .bg(palette.accent)
        .text_color(palette.accent_fg)
        .text_size(px(22.0))
        .font_weight(FontWeight::BOLD)
        .flex()
        .items_center()
        .justify_center()
        .child(initial)
        .into_any_element();
    header_with_logo(identity, platform, palette, mono_font_family, logo)
}

/// The side of the logo of the About header, in logical pixels: an app that draws its own icon
/// with [`header_with_logo`] draws it this size.
pub const LOGO_SIZE: f32 = 44.0;

/// [`header`] with the app's own `logo`, such as its icon [`LOGO_SIZE`] pixels square, in place
/// of the square with its initial.
pub fn header_with_logo(
    identity: &AppIdentity,
    platform: &str,
    palette: &Palette,
    mono_font_family: &SharedString,
    logo: AnyElement,
) -> AnyElement {
    let notes_url = identity.release_notes_url();
    header_with_notes(
        identity,
        platform,
        palette,
        mono_font_family,
        logo,
        move |_, cx| cx.open_url(&notes_url),
    )
}

/// [`header_with_logo`] whose release notes button runs `on_release_notes` instead of opening
/// the tag on GitHub: an app with a What's new tab opens it there.
pub fn header_with_notes(
    identity: &AppIdentity,
    platform: &str,
    palette: &Palette,
    mono_font_family: &SharedString,
    logo: AnyElement,
    on_release_notes: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let repository = identity.repository;
    h_flex()
        .items_center()
        .gap(px(14.0))
        .child(logo)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(identity.name),
                )
                .child(
                    h_flex()
                        .gap(px(4.0))
                        .text_color(palette.fg_muted)
                        .child(t!("telaio_app.about.version"))
                        .child(
                            div()
                                .font_family(mono_font_family.clone())
                                .text_color(palette.fg)
                                .child(identity.version),
                        )
                        .child(format!("\u{b7} {platform}")),
                )
                .child(
                    h_flex()
                        .gap(px(4.0))
                        .text_size(px(12.0))
                        .text_color(palette.fg_muted)
                        .child(t!("telaio_app.about.design_system"))
                        .child(
                            div()
                                .id("about-telaio")
                                .cursor_pointer()
                                .text_color(palette.accent_text)
                                .hover(|style| style.underline())
                                .child("telaio")
                                .on_click(|_, _, cx| cx.open_url(telaio_ui::REPOSITORY)),
                        )
                        .child(
                            div()
                                .font_family(mono_font_family.clone())
                                .child(telaio_ui::VERSION),
                        ),
                ),
        )
        .child(
            h_flex()
                .flex_none()
                .gap(px(6.0))
                .child(
                    SecondaryButton::new(
                        "about-release-notes",
                        t!("telaio_app.about.release_notes"),
                    )
                    .icon(Icon::new(gpui_kit::assets::IconName::FileText))
                    .on_click(move |_, window, cx| on_release_notes(window, cx)),
                )
                .child(
                    SecondaryButton::new("about-github", "GitHub")
                        .icon(Icon::new(gpui_kit::assets::IconName::Github))
                        .on_click(move |_, _, cx| cx.open_url(repository)),
                ),
        )
        .into_any_element()
}
