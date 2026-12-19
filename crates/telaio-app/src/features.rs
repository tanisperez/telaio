//! Built-in features that can be turned off in Settings (ted #170): parts of an app that cost load
//! time or memory, compiled in and never loaded at run time. Off, a feature builds nothing and
//! shows nothing.
//!
//! - [`Feature`]: the app's enum of features, with their keys, names and icons.
//! - [`Features`]: the switches, read from and written to the `[features.<key>]` tables of the
//!   app's `settings.toml` (the app holds the TOML, so telaio needs no TOML crate of its own).
//! - [`FeatureHooks`]: what a feature does when it goes on or off, its settings change, a folder
//!   opens or a file is saved. [`toggle`], [`apply_changes`], [`folder_opened`] and
//!   [`file_saved`] call them for the features that are on.
//! - [`features_page`] and [`feature_card`]: the Features page of Settings, a card with an icon, a
//!   switch and the feature's own rows per feature.
//!
//! Go to definition in ted, step by step:
//!
//! 1. A folder opens: [`folder_opened`] runs its hook, which builds the index.
//! 2. A Java file is saved: [`file_saved`] runs its hook, which parses it again.
//! 3. A language is added to its table: the app calls `reconfigure`, which builds the index again.
//! 4. Its switch goes off: [`toggle`] runs `disable`, which drops the index.

use std::marker::PhantomData;
use std::path::Path;

use gpui_kit::assets::IconName;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use telaio_ui::Palette;
use telaio_ui::components::switch_halo;

/// A feature of an app that can be turned off: implemented by the app's enum.
pub trait Feature: Copy + Eq + 'static {
    /// Every feature, in the order Settings lists them.
    const ALL: &'static [Self];

    /// Its table in `settings.toml`, `[features.<key>]`.
    fn key(self) -> &'static str;

    /// Whether it is on before the user says otherwise.
    fn default_enabled(self) -> bool {
        true
    }

    /// Its name, in the active language.
    fn label(self) -> String;

    /// What it does, in the active language.
    fn description(self) -> String;

    /// What having it on costs, for the pill of its card, when it is worth saying.
    fn cost(self) -> Option<String> {
        None
    }

    /// The icon of its card.
    fn icon(self) -> IconName;
}

/// Which features are on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Features<F: Feature> {
    enabled: Vec<bool>,
    kind: PhantomData<F>,
}

impl<F: Feature> Default for Features<F> {
    fn default() -> Self {
        Self {
            enabled: F::ALL
                .iter()
                .map(|feature| feature.default_enabled())
                .collect(),
            kind: PhantomData,
        }
    }
}

impl<F: Feature> Features<F> {
    fn index(feature: F) -> usize {
        F::ALL
            .iter()
            .position(|candidate| *candidate == feature)
            .unwrap_or(0)
    }

    /// Whether `feature` is on.
    pub fn enabled(&self, feature: F) -> bool {
        self.enabled
            .get(Self::index(feature))
            .copied()
            .unwrap_or(false)
    }

    /// Turns `feature` on or off.
    pub fn set(&mut self, feature: F, on: bool) {
        if let Some(slot) = self.enabled.get_mut(Self::index(feature)) {
            *slot = on;
        }
    }

    /// The switches as `settings.toml` has them: `enabled_of(key)` is the `enabled` of
    /// `[features.<key>]`, `None` when the table or the field is missing or not a bool, which
    /// keeps the default.
    pub fn parse(enabled_of: impl Fn(&str) -> Option<bool>) -> Self {
        let mut features = Self::default();
        for feature in F::ALL {
            if let Some(on) = enabled_of(feature.key()) {
                features.set(*feature, on);
            }
        }
        features
    }

    /// Every feature with whether it is on, in [`Feature::ALL`]'s order, to write
    /// `[features.<key>] enabled = ...`.
    pub fn switches(&self) -> impl Iterator<Item = (F, bool)> + '_ {
        F::ALL
            .iter()
            .map(|feature| (*feature, self.enabled(*feature)))
    }

    /// The features whose switch differs from `before`, with their new state.
    pub fn changes(&self, before: &Self) -> Vec<(F, bool)> {
        self.switches()
            .filter(|(feature, on)| before.enabled(*feature) != *on)
            .collect()
    }
}

/// What a feature does for the app's view `V`. Every hook does nothing by default: a feature
/// implements the ones it needs.
pub trait FeatureHooks<V: 'static> {
    /// Its switch went on: build what it needs for what is open.
    fn enable(&self, _view: &mut V, _window: &mut Window, _cx: &mut Context<V>) {}

    /// Its switch went off: drop everything it built.
    fn disable(&self, _view: &mut V, _window: &mut Window, _cx: &mut Context<V>) {}

    /// Its own settings changed while it is on. By default, off and on again.
    fn reconfigure(&self, view: &mut V, window: &mut Window, cx: &mut Context<V>) {
        self.disable(view, window, cx);
        self.enable(view, window, cx);
    }

    /// A folder opened (`Some`) or the window has none any more (`None`). Only while it is on.
    fn folder_opened(&self, _view: &mut V, _root: Option<&Path>, _cx: &mut Context<V>) {}

    /// The app saved `path`. Only while it is on.
    fn file_saved(&self, _view: &mut V, _path: &Path, _cx: &mut Context<V>) {}
}

/// The hooks of each feature, for the view `V`: implemented by the app's enum, usually with a
/// unit struct per feature.
pub trait FeatureRegistry<V: 'static>: Feature {
    /// The hooks of this feature.
    fn hooks(self) -> &'static dyn FeatureHooks<V>;
}

/// Runs `enable` or `disable` of `feature`, which the app has just turned `on` or off and saved.
pub fn toggle<V: 'static, F: FeatureRegistry<V>>(
    feature: F,
    on: bool,
    view: &mut V,
    window: &mut Window,
    cx: &mut Context<V>,
) {
    log::info!(
        "feature {} {}",
        feature.key(),
        if on { "on" } else { "off" }
    );
    if on {
        feature.hooks().enable(view, window, cx);
    } else {
        feature.hooks().disable(view, window, cx);
    }
}

/// Runs `enable` or `disable` of every feature whose switch is not as in `before`: after the
/// settings were reset, say.
pub fn apply_changes<V: 'static, F: FeatureRegistry<V>>(
    before: &Features<F>,
    now: &Features<F>,
    view: &mut V,
    window: &mut Window,
    cx: &mut Context<V>,
) {
    for (feature, on) in now.changes(before) {
        toggle(feature, on, view, window, cx);
    }
}

/// Tells the features that are on that a folder opened, or that the window has none.
pub fn folder_opened<V: 'static, F: FeatureRegistry<V>>(
    features: &Features<F>,
    root: Option<&Path>,
    view: &mut V,
    cx: &mut Context<V>,
) {
    for (feature, on) in features.switches() {
        if on {
            feature.hooks().folder_opened(view, root, cx);
        }
    }
}

/// Tells the features that are on that the app saved `path`.
pub fn file_saved<V: 'static, F: FeatureRegistry<V>>(
    features: &Features<F>,
    path: &Path,
    view: &mut V,
    cx: &mut Context<V>,
) {
    for (feature, on) in features.switches() {
        if on {
            feature.hooks().file_saved(view, path, cx);
        }
    }
}

/// The Features page of Settings: `intro`, then a [`feature_card`] per feature. `rows(feature)`
/// gives the feature's own settings, shown under its card while it is on; `on_toggle` runs when
/// a switch changes, and the app saves it and calls [`toggle`]. One section: the layout draws a
/// rule between sections, and the cards have their own borders.
pub fn features_page<F: Feature>(
    features: &Features<F>,
    intro: impl Into<SharedString>,
    mut rows: impl FnMut(F) -> Vec<AnyElement>,
    on_toggle: impl Fn(F, bool, &mut Window, &mut App) + Clone + 'static,
    palette: &Palette,
) -> Vec<AnyElement> {
    let mut cards = vec![
        div()
            .text_size(px(12.0))
            .text_color(palette.fg_muted)
            .child(intro.into())
            .into_any_element(),
    ];
    for (feature, on) in features.switches() {
        let extra = if on { rows(feature) } else { Vec::new() };
        let on_toggle = on_toggle.clone();
        cards.push(feature_card(
            feature,
            on,
            extra,
            move |checked, window, cx| on_toggle(feature, checked, window, cx),
            palette,
        ));
    }
    vec![v_flex().gap(px(10.0)).children(cards).into_any_element()]
}

/// The card of `feature`: its icon, its name with what it costs, its description and its switch,
/// and under them `extra`, its own settings.
pub fn feature_card<F: Feature>(
    feature: F,
    on: bool,
    extra: Vec<AnyElement>,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
    palette: &Palette,
) -> AnyElement {
    let id = SharedString::from(format!("feature-{}", feature.key()));
    let toggle = switch_halo(
        SharedString::from(format!("{id}-halo")),
        Switch::new(id)
            .checked(on)
            .on_click(move |checked, window, cx| on_toggle(*checked, window, cx)),
        palette,
    );
    let title = h_flex()
        .gap(px(8.0))
        .items_center()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if on { palette.fg } else { palette.fg_muted })
                .child(feature.label()),
        )
        .children(feature.cost().map(|cost| {
            div()
                .px(px(7.0))
                .py(px(1.0))
                .rounded_full()
                .border_1()
                .border_color(palette.border)
                .text_size(px(11.0))
                .text_color(palette.fg_subtle)
                .child(cost)
        }));
    let header = h_flex()
        .items_start()
        .gap(px(12.0))
        .px(px(14.0))
        .py(px(12.0))
        .child(
            div()
                .flex_none()
                .size(px(30.0))
                .rounded(px(7.0))
                .flex()
                .items_center()
                .justify_center()
                .bg(if on {
                    palette.accent_subtle
                } else {
                    palette.hover
                })
                .text_color(if on {
                    palette.accent_text
                } else {
                    palette.fg_subtle
                })
                .child(Icon::new(feature.icon()).with_size(px(15.0))),
        )
        .child(
            v_flex().flex_1().min_w_0().gap(px(3.0)).child(title).child(
                div()
                    .text_size(px(12.0))
                    .text_color(palette.fg_muted)
                    .child(feature.description()),
            ),
        )
        .child(div().flex_none().pt(px(4.0)).child(toggle));
    v_flex()
        .rounded(px(10.0))
        .border_1()
        .border_color(palette.border)
        .when(on, |card| card.bg(palette.raised))
        .child(header)
        .when(!extra.is_empty(), |card| {
            card.child(
                v_flex()
                    .gap(px(12.0))
                    .border_t_1()
                    .border_color(palette.border)
                    .pl(px(56.0))
                    .pr(px(14.0))
                    .pt(px(10.0))
                    .pb(px(12.0))
                    .children(extra),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui_kit::assets::IconName;
    use pretty_assertions::assert_eq;

    use super::{Feature, Features};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Sample {
        Minimap,
        Vim,
    }

    impl Feature for Sample {
        const ALL: &'static [Sample] = &[Sample::Minimap, Sample::Vim];

        fn key(self) -> &'static str {
            match self {
                Sample::Minimap => "minimap",
                Sample::Vim => "vim",
            }
        }

        fn default_enabled(self) -> bool {
            self != Sample::Vim
        }

        fn label(self) -> String {
            self.key().to_string()
        }

        fn description(self) -> String {
            String::new()
        }

        fn icon(self) -> IconName {
            IconName::Map
        }
    }

    #[test]
    fn the_defaults_come_from_each_feature() {
        let features = Features::<Sample>::default();
        assert!(features.enabled(Sample::Minimap));
        assert!(!features.enabled(Sample::Vim));
    }

    #[test]
    fn parsing_keeps_the_default_of_a_missing_switch() {
        let features = Features::<Sample>::parse(|key| (key == "vim").then_some(true));
        assert!(features.enabled(Sample::Minimap));
        assert!(features.enabled(Sample::Vim));
        let off = Features::<Sample>::parse(|key| (key == "minimap").then_some(false));
        assert!(!off.enabled(Sample::Minimap));
    }

    #[test]
    fn the_switches_round_trip_and_report_their_changes() {
        let mut features = Features::<Sample>::default();
        features.set(Sample::Vim, true);
        features.set(Sample::Minimap, false);
        let written: Vec<(&str, bool)> = features
            .switches()
            .map(|(feature, on)| (feature.key(), on))
            .collect();
        assert_eq!(written, vec![("minimap", false), ("vim", true)]);
        let read = Features::<Sample>::parse(|key| {
            written
                .iter()
                .find(|(candidate, _)| *candidate == key)
                .map(|(_, on)| *on)
        });
        assert_eq!(read, features);
        assert_eq!(
            features.changes(&Features::default()),
            vec![(Sample::Minimap, false), (Sample::Vim, true)]
        );
        assert!(features.changes(&read).is_empty());
    }
}
