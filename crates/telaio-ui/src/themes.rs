//! The color themes every app can offer: Blue Moon, Indigo and Graphite (ted #200). A theme sets
//! every color at once, the UI [`Tokens`] and the editors' [`SyntaxTheme`], in light and dark, so
//! the code and the controls always go together. Each app picks its theme in its own settings and
//! chooses its own default; [`crate::components::ThemePicker`] is the Settings control.
//!
//! - **Blue Moon**: the blue of VS Code's interface (`#0078d4`, `#005fb8` in light mode) over
//!   telaio's neutrals, and VS Code's Dark+ and Light+ syntax as they are.
//! - **Indigo**: telaio's own tokens ([`Tokens::DEFAULT_LIGHT`], [`Tokens::DEFAULT_DARK`]) and a
//!   syntax made to match them: the indigo only on keywords and constants, variables close to
//!   the text color and fields in periwinkle, VS Code's colors for the rest.
//! - **Graphite**: Vano's monochrome, pure grays with the text color as the accent, and a syntax
//!   in grays with peach functions and numbers and mint strings.
//!
//! Every hex literal of the themes is written once, here.

use crate::palette::Tokens;
use crate::syntax::{SyntaxStyle, SyntaxTheme};
use crate::theme::ThemeFamily;

/// The capture of flow keywords (`if`, `for`, `return`), `telaio_editor::syntax_colors`'
/// `CONTROL_CAPTURE`, which this crate cannot name: the highlighter reports them as `preproc`,
/// a name gpui-kit knows.
const CONTROL: &str = "preproc";

/// One of the shared color themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColorTheme {
    /// VS Code's blue and syntax.
    BlueMoon,
    /// telaio's indigo.
    Indigo,
    /// Vano's monochrome.
    Graphite,
}

impl ColorTheme {
    /// Every theme, in the order the picker shows them.
    pub const ALL: [ColorTheme; 3] = [
        ColorTheme::BlueMoon,
        ColorTheme::Indigo,
        ColorTheme::Graphite,
    ];

    /// The name shown to the user. A proper noun, the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            ColorTheme::BlueMoon => "Blue Moon",
            ColorTheme::Indigo => "Indigo",
            ColorTheme::Graphite => "Graphite",
        }
    }

    /// The value written in a settings file.
    pub fn key(self) -> &'static str {
        match self {
            ColorTheme::BlueMoon => "blue_moon",
            ColorTheme::Indigo => "indigo",
            ColorTheme::Graphite => "graphite",
        }
    }

    /// The theme named by `text`: its [`Self::key`] or its [`Self::name`], in any case, with
    /// spaces, dashes or underscores.
    pub fn parse(text: &str) -> Option<Self> {
        let wanted: String = text
            .trim()
            .chars()
            .filter(|c| !matches!(c, ' ' | '-' | '_'))
            .map(|c| c.to_ascii_lowercase())
            .collect();
        Self::ALL.into_iter().find(|theme| {
            let key: String = theme.key().chars().filter(|c| *c != '_').collect();
            key == wanted
        })
    }

    /// The UI tokens of the theme in light or dark mode.
    pub fn tokens(self, dark: bool) -> Tokens {
        match (self, dark) {
            (ColorTheme::BlueMoon, false) => BLUE_MOON_LIGHT,
            (ColorTheme::BlueMoon, true) => BLUE_MOON_DARK,
            (ColorTheme::Indigo, false) => Tokens::DEFAULT_LIGHT,
            (ColorTheme::Indigo, true) => Tokens::DEFAULT_DARK,
            (ColorTheme::Graphite, false) => GRAPHITE_LIGHT,
            (ColorTheme::Graphite, true) => GRAPHITE_DARK,
        }
    }

    /// The syntax colors of the theme in light or dark mode.
    pub fn syntax(self, dark: bool) -> SyntaxTheme {
        match (self, dark) {
            (ColorTheme::BlueMoon, false) => BLUE_MOON_SYNTAX_LIGHT,
            (ColorTheme::BlueMoon, true) => BLUE_MOON_SYNTAX_DARK,
            (ColorTheme::Indigo, false) => INDIGO_SYNTAX_LIGHT,
            (ColorTheme::Indigo, true) => INDIGO_SYNTAX_DARK,
            (ColorTheme::Graphite, false) => GRAPHITE_SYNTAX_LIGHT,
            (ColorTheme::Graphite, true) => GRAPHITE_SYNTAX_DARK,
        }
    }
}

impl ThemeFamily {
    /// Sets the tokens and the syntax colors of both modes to those of `theme`.
    pub fn color_theme(self, theme: ColorTheme) -> Self {
        self.tokens(theme.tokens(false), theme.tokens(true))
            .syntax(theme.syntax(false), theme.syntax(true))
    }
}

/// Blue Moon, light: telaio's neutrals with Light Modern's blue.
const BLUE_MOON_LIGHT: Tokens = Tokens {
    accent: "#005fb8",
    accent_fg: "#ffffff",
    accent_text: "#005fb8",
    accent_subtle: "#dbe9f7",
    ..Tokens::DEFAULT_LIGHT
};

/// Blue Moon, dark: telaio's neutrals with the blue of VS Code's buttons and focus, and its link
/// color for the text.
const BLUE_MOON_DARK: Tokens = Tokens {
    accent: "#0078d4",
    accent_fg: "#ffffff",
    accent_text: "#4daafc",
    accent_subtle: "#0f2c48",
    ..Tokens::DEFAULT_DARK
};

/// Graphite, light: Vano's values.
const GRAPHITE_LIGHT: Tokens = Tokens {
    bg: "#fcfcfc",
    surface: "#f5f5f5",
    border: "#e5e5e5",
    border_strong: "#d0d0d0",
    fg: "#171717",
    fg_muted: "#5e5e5e",
    fg_subtle: "#8f8f8f",
    // `fg` at 7.5%, like telaio's own light tokens.
    hover: "#17171713",
    accent: "#171717",
    accent_text: "#171717",
    accent_subtle: "#ececec",
    ..Tokens::DEFAULT_LIGHT
};

/// Graphite, dark: Vano's values. The accent is the text color, so text on it is dark.
const GRAPHITE_DARK: Tokens = Tokens {
    bg: "#141414",
    surface: "#1a1a1a",
    raised: "#232323",
    overlay: "#262626",
    border: "#2d2d2d",
    border_strong: "#3d3d3d",
    fg: "#ededed",
    fg_muted: "#a3a3a3",
    fg_subtle: "#717171",
    hover: "#ffffff0d",
    accent: "#ededed",
    accent_fg: "#141414",
    accent_text: "#ffffff",
    accent_subtle: "#2e2e2e",
    ..Tokens::DEFAULT_DARK
};

/// Visual Studio Code's Light+: keywords in pure blue, flow keywords in magenta.
const BLUE_MOON_SYNTAX_LIGHT: SyntaxTheme = SyntaxTheme(&[
    ("comment", SyntaxStyle::color("#008000")),
    ("keyword", SyntaxStyle::color("#0000ff")),
    (CONTROL, SyntaxStyle::color("#af00db")),
    ("function", SyntaxStyle::color("#795e26")),
    ("property", SyntaxStyle::color("#001080")),
    ("attribute", SyntaxStyle::color("#e50000")),
    ("string", SyntaxStyle::color("#a31515")),
    ("number", SyntaxStyle::color("#098658")),
    ("type", SyntaxStyle::color("#267f99")),
    ("boolean", SyntaxStyle::color("#0000ff")),
    ("constant", SyntaxStyle::color("#0070c1")),
    ("tag", SyntaxStyle::color("#800000")),
    ("variable", SyntaxStyle::color("#001080")),
    ("variable.special", SyntaxStyle::color("#0000ff")),
]);

/// Visual Studio Code's Dark+: keywords in its blue, flow keywords in magenta, variables in light
/// blue, functions in yellow, types in teal and strings in orange.
const BLUE_MOON_SYNTAX_DARK: SyntaxTheme = SyntaxTheme(&[
    ("comment", SyntaxStyle::color("#6a9955")),
    ("keyword", SyntaxStyle::color("#569cd6")),
    (CONTROL, SyntaxStyle::color("#c586c0")),
    ("function", SyntaxStyle::color("#dcdcaa")),
    ("property", SyntaxStyle::color("#9cdcfe")),
    ("attribute", SyntaxStyle::color("#9cdcfe")),
    ("string", SyntaxStyle::color("#ce9178")),
    ("number", SyntaxStyle::color("#b5cea8")),
    ("type", SyntaxStyle::color("#4ec9b0")),
    ("boolean", SyntaxStyle::color("#569cd6")),
    ("constant", SyntaxStyle::color("#4fc1ff")),
    ("tag", SyntaxStyle::color("#569cd6")),
    ("variable", SyntaxStyle::color("#9cdcfe")),
    ("variable.special", SyntaxStyle::color("#569cd6")),
]);

/// Indigo, light: Light+ with the indigo on keywords, a deep navy for variables and a deep indigo
/// for fields.
const INDIGO_SYNTAX_LIGHT: SyntaxTheme = SyntaxTheme(&[
    ("comment", SyntaxStyle::color("#008000")),
    ("keyword", SyntaxStyle::color("#4450d6")),
    (CONTROL, SyntaxStyle::color("#af00db")),
    ("function", SyntaxStyle::color("#795e26")),
    ("property", SyntaxStyle::color("#2f3b9e")),
    ("attribute", SyntaxStyle::color("#e50000")),
    ("string", SyntaxStyle::color("#a31515")),
    ("number", SyntaxStyle::color("#098658")),
    ("type", SyntaxStyle::color("#267f99")),
    ("boolean", SyntaxStyle::color("#4450d6")),
    ("constant", SyntaxStyle::color("#3f47c4")),
    ("tag", SyntaxStyle::color("#800000")),
    ("variable", SyntaxStyle::color("#262c4a")),
    ("variable.special", SyntaxStyle::color("#4450d6")),
]);

/// Indigo, dark: Dark+ with a bluish indigo on keywords, variables close to the text color and
/// fields in periwinkle, so the code is not tinted purple.
const INDIGO_SYNTAX_DARK: SyntaxTheme = SyntaxTheme(&[
    ("comment", SyntaxStyle::color("#6a9955")),
    ("keyword", SyntaxStyle::color("#8f9cf9")),
    (CONTROL, SyntaxStyle::color("#c586c0")),
    ("function", SyntaxStyle::color("#dcdcaa")),
    ("property", SyntaxStyle::color("#aab6f2")),
    ("attribute", SyntaxStyle::color("#aab6f2")),
    ("string", SyntaxStyle::color("#ce9178")),
    ("number", SyntaxStyle::color("#b5cea8")),
    ("type", SyntaxStyle::color("#4ec9b0")),
    ("boolean", SyntaxStyle::color("#8f9cf9")),
    ("constant", SyntaxStyle::color("#a3b1ff")),
    ("tag", SyntaxStyle::color("#8f9cf9")),
    ("variable", SyntaxStyle::color("#d0d5e6")),
    ("variable.special", SyntaxStyle::color("#8f9cf9")),
]);

/// Graphite, light: grays, burnt orange functions and numbers, deep mint strings.
const GRAPHITE_SYNTAX_LIGHT: SyntaxTheme = SyntaxTheme(&[
    ("comment", SyntaxStyle::color("#767676")),
    ("keyword", SyntaxStyle::color("#5e5e5e")),
    (CONTROL, SyntaxStyle::color("#5e5e5e")),
    ("function", SyntaxStyle::color("#a14a00")),
    ("property", SyntaxStyle::color("#3d3d3d")),
    ("attribute", SyntaxStyle::color("#3d3d3d")),
    ("string", SyntaxStyle::color("#0f7a5a")),
    ("number", SyntaxStyle::color("#a14a00")),
    ("type", SyntaxStyle::color("#171717")),
    ("boolean", SyntaxStyle::color("#a14a00")),
    ("constant", SyntaxStyle::color("#a14a00")),
    ("tag", SyntaxStyle::color("#5e5e5e")),
    ("variable", SyntaxStyle::color("#171717")),
    ("variable.special", SyntaxStyle::color("#5e5e5e")),
]);

/// Graphite, dark: grays, peach functions and numbers, mint strings.
const GRAPHITE_SYNTAX_DARK: SyntaxTheme = SyntaxTheme(&[
    ("comment", SyntaxStyle::color("#767676")),
    ("keyword", SyntaxStyle::color("#a3a3a3")),
    (CONTROL, SyntaxStyle::color("#a3a3a3")),
    ("function", SyntaxStyle::color("#ffd2a6")),
    ("property", SyntaxStyle::color("#d4d4d4")),
    ("attribute", SyntaxStyle::color("#d4d4d4")),
    ("string", SyntaxStyle::color("#9fe0c8")),
    ("number", SyntaxStyle::color("#ffd2a6")),
    ("type", SyntaxStyle::color("#ededed")),
    ("boolean", SyntaxStyle::color("#ffd2a6")),
    ("constant", SyntaxStyle::color("#ffd2a6")),
    ("tag", SyntaxStyle::color("#a3a3a3")),
    ("variable", SyntaxStyle::color("#ededed")),
    ("variable.special", SyntaxStyle::color("#a3a3a3")),
]);

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn keys_and_names_parse_back() {
        for theme in ColorTheme::ALL {
            assert_eq!(ColorTheme::parse(theme.key()), Some(theme));
            assert_eq!(ColorTheme::parse(theme.name()), Some(theme));
        }
        assert_eq!(ColorTheme::parse("Blue-Moon"), Some(ColorTheme::BlueMoon));
        assert_eq!(ColorTheme::parse("bluemoon"), Some(ColorTheme::BlueMoon));
        assert_eq!(ColorTheme::parse("electric"), None);
    }

    #[test]
    fn the_thumb_of_a_slider_is_light_in_every_theme() {
        for theme in ColorTheme::ALL {
            for dark in [false, true] {
                let thumb = crate::Palette::new(&theme.tokens(dark), dark).thumb();
                assert!(thumb.l > 0.9, "{theme:?}, dark {dark}: {thumb:?}");
            }
        }
    }

    #[test]
    fn both_modes_of_a_theme_color_the_same_captures() {
        let names = |theme: SyntaxTheme| theme.0.iter().map(|(name, _)| *name).collect::<Vec<_>>();
        let reference = names(ColorTheme::BlueMoon.syntax(true));
        for theme in ColorTheme::ALL {
            assert_eq!(names(theme.syntax(false)), reference, "{theme:?} light");
            assert_eq!(names(theme.syntax(true)), reference, "{theme:?} dark");
        }
    }

    #[test]
    fn the_capture_names_are_the_ones_gpui_kit_knows() {
        // A name gpui-kit does not know would be dropped from the theme without an error.
        for theme in ColorTheme::ALL {
            let syntax = theme.syntax(true);
            let entries = syntax.0.iter().map(|(name, style)| {
                let value = serde_json::json!({ "color": style.color });
                ((*name).to_string(), value)
            });
            let json = serde_json::Value::Object(entries.collect());
            let parsed: gpui_kit::component::highlighter::SyntaxColors =
                serde_json::from_value(json).unwrap();
            for (name, _) in syntax.0 {
                assert!(parsed.style(name).is_some(), "{theme:?} {name}");
            }
        }
    }

    #[test]
    fn blue_moon_is_vs_code_and_indigo_keeps_telaio_tokens() {
        assert_eq!(ColorTheme::BlueMoon.tokens(true).accent, "#0078d4");
        assert_eq!(
            ColorTheme::BlueMoon
                .syntax(true)
                .get("keyword")
                .map(|s| s.color),
            Some("#569cd6")
        );
        assert_eq!(ColorTheme::Indigo.tokens(false), Tokens::DEFAULT_LIGHT);
        assert_eq!(ColorTheme::Graphite.tokens(true).accent_fg, "#141414");
    }
}
