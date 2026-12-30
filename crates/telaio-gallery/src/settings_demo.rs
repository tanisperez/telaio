//! The demo of the Settings pieces: the searchable select and the Settings dialog.
//!
//! All its state is in [`SettingsDemo`], created once by the gallery, so the pieces stay out of
//! the rest of the gallery's state.

use gpui_kit::assets::IconName;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use telaio_ui::components::{
    ColorPreview, FontPreview, GhostButton, LabeledRow, NumberStepper, SearchableSelect,
    SecondaryButton, SectionHeading, SelectHandle, SelectOption, SettingsCategory, SettingsLayout,
    Slider, SliderEvent, SliderState, ThemeCard, ThemePicker, on_pick, select_state,
    settings_dialog, settings_section, switch_halo,
};
use telaio_ui::{ColorTheme, Palette, PaletteExt, ThemeChoice};

use crate::gallery::Gallery;

/// Font names for the long, searchable select.
const FONTS: [&str; 60] = [
    "Adwaita Mono",
    "Adwaita Sans",
    "Almendra",
    "Arimo",
    "Bitstream Vera Sans",
    "Bitter",
    "Cantarell",
    "Caladea",
    "Carlito",
    "Cascadia Code",
    "Cascadia Mono",
    "Charis SIL",
    "Comfortaa",
    "Cousine",
    "DejaVu Sans",
    "DejaVu Sans Mono",
    "DejaVu Serif",
    "Droid Sans",
    "EB Garamond",
    "Fira Code",
    "Fira Mono",
    "Fira Sans",
    "Gelasio",
    "Geist",
    "Geist Mono",
    "Hack",
    "IBM Plex Mono",
    "IBM Plex Sans",
    "IBM Plex Serif",
    "Inconsolata",
    "Inter",
    "JetBrains Mono",
    "Lato",
    "Liberation Mono",
    "Liberation Sans",
    "Liberation Serif",
    "Libre Baskerville",
    "Lora",
    "Merriweather",
    "Montserrat",
    "Noto Mono",
    "Noto Sans",
    "Noto Sans Mono",
    "Noto Serif",
    "Nunito",
    "Open Sans",
    "Oxygen",
    "PT Sans",
    "Playfair Display",
    "Poppins",
    "Raleway",
    "Roboto",
    "Roboto Mono",
    "Source Code Pro",
    "Source Sans 3",
    "Source Serif 4",
    "Space Mono",
    "Ubuntu",
    "Ubuntu Mono",
    "Work Sans",
];

/// The log levels of the short select.
const LEVELS: [&str; 5] = ["Error", "Warn", "Info", "Debug", "Trace"];

/// The options of the font select, labelled by name.
fn font_options() -> Vec<SelectOption> {
    FONTS
        .iter()
        .map(|name| SelectOption::new(*name, *name))
        .collect()
}

/// Sample color themes: name, background, text, then red, green, yellow, blue and magenta.
const THEMES: [(&str, u32, u32, [u32; 5]); 6] = [
    (
        "Catppuccin Mocha",
        0x1e1e2e,
        0xcdd6f4,
        [0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7],
    ),
    (
        "Dracula",
        0x282a36,
        0xf8f8f2,
        [0xff5555, 0x50fa7b, 0xf1fa8c, 0xbd93f9, 0xff79c6],
    ),
    (
        "Gruvbox Dark",
        0x282828,
        0xebdbb2,
        [0xcc241d, 0x98971a, 0xd79921, 0x458588, 0xb16286],
    ),
    (
        "Nord",
        0x2e3440,
        0xd8dee9,
        [0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead],
    ),
    (
        "Catppuccin Latte",
        0xeff1f5,
        0x4c4f69,
        [0xd20f39, 0x40a02b, 0xdf8e1d, 0x1e66f5, 0xea76cb],
    ),
    (
        "Solarized Light",
        0xfdf6e3,
        0x657b83,
        [0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682],
    ),
];

/// The options of the theme select, each with its color preview.
fn theme_options() -> Vec<SelectOption> {
    THEMES
        .iter()
        .map(|(name, background, foreground, colors)| {
            SelectOption::new(*name, *name).preview(ColorPreview {
                background: rgb(*background).into(),
                foreground: rgb(*foreground).into(),
                colors: colors.iter().map(|color| rgb(*color).into()).collect(),
            })
        })
        .collect()
}

/// The options of the short select: the value is the position, apart from the label.
fn level_options() -> Vec<SelectOption> {
    LEVELS
        .iter()
        .enumerate()
        .map(|(index, name)| SelectOption::new(index.to_string(), *name))
        .collect()
}

/// The categories of the sample Settings dialog: icon and label.
const CATEGORIES: [(IconName, &str); 3] = [
    (IconName::Palette, "Appearance"),
    (IconName::Globe, "Requests"),
    (IconName::Wrench, "Advanced"),
];

/// The UI font size steps and range of the dialog's stepper.
const SIZE_STEP: f32 = 0.5;
const SIZE_RANGE: (f32, f32) = (10.0, 20.0);

/// Every piece of state the Settings demo needs.
pub struct SettingsDemo {
    /// A short select, without search.
    pub(crate) level: SelectHandle,
    /// A long select with a search box.
    pub(crate) font: SelectHandle,
    /// A searchable select whose options carry a color preview.
    pub(crate) theme_select: SelectHandle,
    /// The same two selects inside the sample dialog, so their popups do not share state with the
    /// ones on the page.
    dialog_level: SelectHandle,
    dialog_font: SelectHandle,
    /// The sample dialog's selected category.
    category: usize,
    theme: ThemeChoice,
    size: f32,
    verify: bool,
    follow: bool,
    verbose: bool,
    /// The opacity slider, from 30 % to 100 % in steps of 5 %, and a disabled one.
    pub(crate) opacity: Entity<SliderState>,
    pub(crate) opacity_disabled: Entity<SliderState>,
    _subscriptions: Vec<Subscription>,
}

/// A slider state for an opacity, as tterm's (#63).
fn opacity_state(value: f32, cx: &mut App) -> Entity<SliderState> {
    cx.new(|_| {
        SliderState::new()
            .min(0.3)
            .max(1.0)
            .step(0.05)
            .default_value(value)
    })
}

impl SettingsDemo {
    /// The demo state, with the selects routed to the gallery's "Last action" line.
    pub fn new(window: &mut Window, cx: &mut Context<Gallery>) -> Self {
        let level = select_state(level_options(), Some("2"), false, window, cx);
        let font = select_state(font_options(), Some("Geist"), true, window, cx);
        let theme_select = select_state(theme_options(), Some("Nord"), true, window, cx);
        let dialog_level = select_state(level_options(), Some("2"), false, window, cx);
        let dialog_font = select_state(font_options(), Some("Geist"), true, window, cx);
        let opacity = opacity_state(0.7, cx);
        let opacity_disabled = opacity_state(0.5, cx);
        let subscriptions = vec![
            cx.subscribe_in(
                &opacity,
                window,
                |gallery, _, event: &SliderEvent, _, cx| {
                    if let SliderEvent::Release(value) = event {
                        gallery.record(format!("Opacity: {:.0} %", value.end() * 100.0), cx);
                    }
                },
            ),
            on_pick(&level, window, cx, |gallery, value, _, cx| {
                let name = value
                    .parse::<usize>()
                    .ok()
                    .and_then(|index| LEVELS.get(index))
                    .copied()
                    .unwrap_or("?");
                gallery.record(format!("Log level: {name}"), cx);
            }),
            on_pick(&font, window, cx, |gallery, value, _, cx| {
                gallery.record(format!("Font: {value}"), cx);
            }),
            on_pick(&theme_select, window, cx, |gallery, value, _, cx| {
                gallery.record(format!("Theme: {value}"), cx);
            }),
            on_pick(&dialog_level, window, cx, |gallery, value, _, cx| {
                gallery.record(format!("Dialog log level: {value}"), cx);
            }),
            on_pick(&dialog_font, window, cx, |gallery, value, _, cx| {
                gallery.record(format!("Dialog font: {value}"), cx);
            }),
        ];
        Self {
            level,
            font,
            theme_select,
            dialog_level,
            dialog_font,
            category: 0,
            theme: ThemeChoice::System,
            size: 13.0,
            verify: true,
            follow: true,
            verbose: false,
            opacity,
            opacity_disabled,
            _subscriptions: subscriptions,
        }
    }
}

impl Gallery {
    /// The Settings pieces: a short select and a long searchable one.
    pub(crate) fn render_settings_demo(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let demo = &self.settings;
        let caption = |text: SharedString| {
            div()
                .text_size(px(11.0))
                .text_color(palette.fg_subtle)
                .child(text)
        };
        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(24.0))
                    .items_start()
                    .child(
                        v_flex()
                            .gap_1()
                            .child(SearchableSelect::new("demo-level", &demo.level))
                            .child(caption("Short list, no search".into())),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .child(SearchableSelect::new("demo-font", &demo.font))
                            .child(caption("60 fonts, searchable, 12 rows kept".into())),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                SearchableSelect::new("demo-theme", &demo.theme_select)
                                    .width(240.0),
                            )
                            .child(caption("Color themes, with a preview".into())),
                    ),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(24.0))
                    .items_start()
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div().w(px(160.0)).child(
                                    Slider::new(&demo.opacity).accessibility_label("Opacity"),
                                ),
                            )
                            .child(caption(slider_caption(&demo.opacity, cx))),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .w(px(160.0))
                                    .child(Slider::new(&demo.opacity_disabled).disabled(true)),
                            )
                            .child(caption("Disabled".into())),
                    ),
            )
            .child(h_flex().child(
                SecondaryButton::new("open-settings-demo", "Open settings dialog").on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.open_settings_demo(window, cx);
                    }),
                ),
            ))
    }

    /// Opens the sample Settings dialog, built from `SettingsLayout`. The builder runs on every
    /// render and reads the demo state, so every change shows at once.
    fn open_settings_demo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        let weak = cx.weak_entity();
        window.open_dialog(cx, move |dialog, window, _| {
            let weak = weak.clone();
            settings_dialog(dialog, window, move |_, cx| match weak.upgrade() {
                Some(gallery) => {
                    let gallery = gallery.read(cx);
                    render_sample_settings(&weak, &gallery.settings, gallery.sample, cx)
                }
                None => div().into_any_element(),
            })
        });
    }
}

/// The sample dialog's content for the current state of `demo`.
fn render_sample_settings(
    weak: &WeakEntity<Gallery>,
    demo: &SettingsDemo,
    sample: ColorTheme,
    cx: &App,
) -> AnyElement {
    let palette = cx.palette();
    let category = demo.category;
    let sections = match category {
        0 => vec![
            color_theme_section(weak, sample),
            theme_section(weak, &palette, demo.theme),
            font_section(weak, demo),
        ],
        1 => vec![
            switch_section(
                weak,
                &palette,
                "Connections",
                [
                    (
                        "settings-verify",
                        "Verify certificates",
                        "Check them against the system store.",
                        demo.verify,
                        |demo: &mut SettingsDemo, on| demo.verify = on,
                    ),
                    (
                        "settings-follow",
                        "Follow redirects",
                        "Send the request again to the new address.",
                        demo.follow,
                        |demo: &mut SettingsDemo, on| demo.follow = on,
                    ),
                ],
            ),
            switch_section(
                weak,
                &palette,
                "Diagnostics",
                [(
                    "settings-verbose",
                    "Verbose output",
                    "Write every step to the log.",
                    demo.verbose,
                    |demo: &mut SettingsDemo, on| demo.verbose = on,
                )],
            ),
        ],
        _ => vec![
            settings_section(Some("Logging".into()))
                .child(
                    LabeledRow::new(
                        "Log level",
                        SearchableSelect::new("settings-level", &demo.dialog_level),
                    )
                    .description("What the log file records."),
                )
                .into_any_element(),
        ],
    };
    let weak_select = weak.clone();
    let reset = weak.clone();
    SettingsLayout::new("gallery-settings")
        .title("Settings")
        .categories(
            CATEGORIES
                .iter()
                .map(|(icon, label)| SettingsCategory::new(*icon, *label)),
        )
        .selected(category)
        .on_select(move |index, _, cx| {
            let _ = weak_select.update(cx, |gallery, cx| {
                gallery.settings.category = index;
                cx.notify();
            });
        })
        .nav_footer("Saved to ~/.config/app/settings.toml")
        .heading(CATEGORIES[category.min(CATEGORIES.len() - 1)].1)
        .sections(sections)
        .footer(
            div()
                .truncate()
                .child("Changes apply immediately, and are kept in ~/.config/app/settings.toml"),
            GhostButton::new("settings-reset", "Reset to defaults").on_click(move |_, _, cx| {
                let _ = reset.update(cx, |gallery, cx| {
                    let demo = &mut gallery.settings;
                    demo.theme = ThemeChoice::System;
                    demo.size = 13.0;
                    demo.verify = true;
                    demo.follow = true;
                    demo.verbose = false;
                    gallery.record("Settings reset", cx);
                });
            }),
        )
        .into_any_element()
}

/// The "Color theme" section: the theme picker, which switches the whole gallery's theme.
fn color_theme_section(weak: &WeakEntity<Gallery>, current: ColorTheme) -> AnyElement {
    let weak = weak.clone();
    v_flex()
        .gap(px(10.0))
        .child(
            SectionHeading::new("Color theme")
                .description("The colors of the window and of the code, light and dark."),
        )
        .child(ThemePicker::new("settings-color-theme", current).on_select(
            move |theme, window, cx| {
                let _ = weak.update(cx, |gallery, cx| gallery.set_sample(theme, window, cx));
            },
        ))
        .into_any_element()
}

/// The "Theme" section: a heading and the three theme cards.
fn theme_section(
    weak: &WeakEntity<Gallery>,
    _palette: &Palette,
    current: ThemeChoice,
) -> AnyElement {
    v_flex()
        .gap(px(10.0))
        .child(SectionHeading::new("Theme").description("Light, dark or the system's."))
        .child(
            h_flex()
                .gap(px(12.0))
                .children(ThemeChoice::ALL.map(|choice| {
                    let weak = weak.clone();
                    ThemeCard::new(
                        SharedString::from(format!("settings-theme-{choice:?}")),
                        choice,
                    )
                    .selected(choice == current)
                    .on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |gallery, cx| {
                            gallery.settings.theme = choice;
                            cx.notify();
                        });
                    })
                })),
        )
        .into_any_element()
}

/// The "Font" section: the searchable select and the size stepper.
fn font_section(weak: &WeakEntity<Gallery>, demo: &SettingsDemo) -> AnyElement {
    settings_section(Some("Font".into()))
        .child(LabeledRow::new(
            "Family",
            SearchableSelect::new("settings-font", &demo.dialog_font),
        ))
        .child(LabeledRow::new("Size", stepper(weak, demo.size)))
        .child(
            FontPreview::new("Geist Mono", demo.size, px((demo.size * 1.6).round()))
                .line("const total = items")
                .line("    .map((item) => item.price)")
                .line("    .reduce((sum, price) => sum + price);")
                .comment("// 0O 1lI {} [] => !=")
                .current(1),
        )
        .into_any_element()
}

/// The size stepper, a [`NumberStepper`] writing into the demo's state.
fn stepper(weak: &WeakEntity<Gallery>, value: f32) -> AnyElement {
    let weak = weak.clone();
    NumberStepper::new("settings-size", value)
        .step(SIZE_STEP)
        .range(SIZE_RANGE.0, SIZE_RANGE.1)
        .unit("px")
        .on_change(move |value, _, cx| {
            let _ = weak.update(cx, |gallery, cx| {
                gallery.settings.size = value;
                cx.notify();
            });
        })
        .into_any_element()
}

/// One row of [`switch_section`]: id, label, description, whether it is on and what flips it.
type SwitchRow = (
    &'static str,
    &'static str,
    &'static str,
    bool,
    fn(&mut SettingsDemo, bool),
);

/// A section of rows that end in a switch: `(id, label, description, on, setter)` each.
fn switch_section<const N: usize>(
    weak: &WeakEntity<Gallery>,
    palette: &Palette,
    title: &'static str,
    rows: [SwitchRow; N],
) -> AnyElement {
    v_flex()
        .gap(px(14.0))
        .child(SectionHeading::new(title))
        .children(rows.map(|(id, label, description, on, set)| {
            let weak = weak.clone();
            LabeledRow::new(
                label,
                switch_halo(
                    SharedString::from(format!("{id}-halo")),
                    Switch::new(id)
                        .checked(on)
                        .on_click(move |checked: &bool, _, cx| {
                            let checked = *checked;
                            let _ = weak.update(cx, |gallery, cx| {
                                set(&mut gallery.settings, checked);
                                cx.notify();
                            });
                        }),
                    palette,
                ),
            )
            .description(description)
        }))
        .into_any_element()
}

/// The caption of a slider: its value, and the keys that move it.
fn slider_caption(state: &Entity<SliderState>, cx: &App) -> SharedString {
    let value = state.read(cx).value().end();
    format!("Opacity {:.0} %, drag or use the arrow keys", value * 100.0).into()
}
