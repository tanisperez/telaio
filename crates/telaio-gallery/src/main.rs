//! telaio gallery: every telaio component in every state, interactive, under switchable themes.
//!
//! The toolbar switches the theme mode (System, Light, Dark), the color theme (Blue Moon, Indigo,
//! Graphite), the language of telaio's own strings and the UI font size.
//!
//! Optional environment variables set the startup state, for scripted screenshots. Each is
//! ignored when unset or invalid:
//!
//! - `TELAIO_THEME=system|light|dark`
//! - `TELAIO_PALETTE=blue_moon|indigo|graphite`
//! - `TELAIO_LANG=en|es|gl|it`
//! - `TELAIO_TAB=actions|inputs|navigation|data|editors|feedback|surfaces`

mod gallery;
mod settings_demo;
mod tabs;

use gpui_kit::component::theme::Theme;
use gpui_kit::component::{Root, TitleBar};
use gpui_kit::*;
use telaio_app::AppIdentity;
use telaio_ui::ThemeChoice;

use gallery::{Gallery, Language};
use tabs::Tab;
use telaio_ui::ColorTheme;

const IDENTITY: AppIdentity = AppIdentity {
    name: "telaio gallery",
    slug: "telaio-gallery",
    app_id: "codes.tanis.telaio-gallery",
    version: env!("CARGO_PKG_VERSION"),
    env_prefix: "TELAIO",
    repository: "https://github.com/tanisperez/telaio",
};

/// The theme mode named by `value`, or `None`.
fn parse_choice(value: &str) -> Option<ThemeChoice> {
    match value {
        "system" => Some(ThemeChoice::System),
        "light" => Some(ThemeChoice::Light),
        "dark" => Some(ThemeChoice::Dark),
        _ => None,
    }
}

/// The value of the environment variable `name`, parsed with `parse`; `None` when it is unset
/// or invalid.
fn env_choice<T>(name: &str, parse: fn(&str) -> Option<T>) -> Option<T> {
    std::env::var(name)
        .ok()
        .and_then(|value| parse(value.trim().to_lowercase().as_str()))
}

fn main() {
    let choice = env_choice("TELAIO_THEME", parse_choice).unwrap_or_default();
    let sample = env_choice("TELAIO_PALETTE", ColorTheme::parse).unwrap_or(ColorTheme::Indigo);
    let language = env_choice("TELAIO_LANG", Language::parse).unwrap_or(Language::En);
    let tab = env_choice("TELAIO_TAB", Tab::parse).unwrap_or(Tab::Actions);
    rust_i18n::set_locale(language.code());

    // Without `AllAssets` every `Icon` renders as empty space.
    let app = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);
    app.run(move |cx| {
        telaio_app::window::init(cx, &IDENTITY);
        telaio_editor::init(cx);
        telaio_ui::install(cx, &gallery::family(sample, 13.0));

        let mut options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.0), px(0.0)),
                size: size(px(1100.0), px(800.0)),
            })),
            window_min_size: Some(size(px(560.), px(400.))),
            // On Linux the compositor would draw its own title bar on top of `TitleBar`.
            window_decorations: Some(WindowDecorations::Client),
            app_id: Some(IDENTITY.app_id.to_string()),
            ..TitleBar::window_options()
        };
        if let Some(titlebar) = options.titlebar.as_mut() {
            titlebar.title = Some(IDENTITY.name.into());
        }

        cx.spawn(async move |cx| {
            let opened = cx.open_window(options, move |window, cx| {
                choice.apply(Some(window), cx);
                let view = cx.new(|cx| Gallery::new(choice, sample, language, tab, window, cx));

                // "System" must keep following the OS, whichever mode the gallery started in,
                // so the observer is always attached and checks the current mode.
                let weak = view.downgrade();
                window
                    .observe_window_appearance(move |window, cx| {
                        let follows_system = weak
                            .upgrade()
                            .is_some_and(|view| view.read(cx).choice == ThemeChoice::System);
                        if follows_system {
                            Theme::sync_system_appearance(Some(window), cx);
                        }
                    })
                    .detach();

                cx.new(|cx| Root::new(view, window, cx))
            });
            let opened = opened.await;
            #[allow(clippy::expect_used)]
            opened.expect("failed to open the gallery window");
        })
        .detach();
    });
}
