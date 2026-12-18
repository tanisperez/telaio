//! The theme picker of Settings, Appearance (ted #200): one card per [`ColorTheme`], side by
//! side. Each card shows a mini window in the theme's own colors, with its tab, its selected
//! explorer row and a few lines of code in its syntax colors, then a radio, the theme's name and
//! four swatches (the accent, keywords, functions and strings). The previews follow the active
//! mode: in dark mode every card shows its theme's dark version.
//!
//! The selected card has a 2 px accent frame and a filled radio, as [`super::ThemeCard`]; a
//! hovered card lightens its frame. The picker only reports the click: the app saves the setting
//! and rebuilds its theme family (`ThemeFamily::color_theme`).

use std::rc::Rc;

use gpui_kit::IntoElement;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::PaletteExt;
use crate::metrics::{CHECKBOX_HALO_PADDING, RADIUS_LG, RADIUS_SM};
use crate::palette::{Palette, hex};
use crate::syntax::SyntaxTheme;
use crate::themes::ColorTheme;

type SelectHandler = Rc<dyn Fn(ColorTheme, &mut Window, &mut App)>;

/// Height of a card's mini window.
const PREVIEW_HEIGHT: f32 = 96.0;
/// Padding of a card; the selected card's 2 px frame takes one of them.
const CARD_PADDING: f32 = 10.0;
/// Height of a line of code in the mini window.
const CODE_LINE_HEIGHT: f32 = 5.0;
/// Diameter of a swatch.
const SWATCH_SIZE: f32 = 8.0;

/// A row of theme cards. It fills the width its parent gives it.
#[derive(IntoElement)]
pub struct ThemePicker {
    id: ElementId,
    selected: ColorTheme,
    themes: Vec<ColorTheme>,
    on_select: Option<SelectHandler>,
}

impl ThemePicker {
    /// The picker with every theme of [`ColorTheme::ALL`], `selected` marked.
    pub fn new(id: impl Into<ElementId>, selected: ColorTheme) -> Self {
        Self {
            id: id.into(),
            selected,
            themes: ColorTheme::ALL.to_vec(),
            on_select: None,
        }
    }

    /// Runs when a card is clicked, with its theme. Clicking the selected card runs it too.
    pub fn on_select(
        mut self,
        handler: impl Fn(ColorTheme, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ThemePicker {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let host = cx.palette();
        let id = self.id;
        h_flex()
            .id(id.clone())
            .w_full()
            .gap(px(12.0))
            .items_stretch()
            .children(self.themes.into_iter().map(|theme| {
                card(
                    &id,
                    theme,
                    theme == self.selected,
                    &host,
                    self.on_select.clone(),
                )
            }))
    }
}

/// One card: the mini window, then the radio, the name and the swatches.
fn card(
    picker: &ElementId,
    theme: ColorTheme,
    selected: bool,
    host: &Palette,
    on_select: Option<SelectHandler>,
) -> impl IntoElement {
    let dark = host.dark;
    let colors = Palette::new(&theme.tokens(dark), dark);
    let syntax = theme.syntax(dark);
    let group = SharedString::from(format!("{picker}-{}", theme.key()));
    let (frame_hover, halo_hover, halo_pressed) =
        (host.border_hover, host.pressed, host.border_strong);

    let mut radio = div()
        .size(px(14.0))
        .rounded_full()
        .border_color(if selected {
            host.accent
        } else {
            host.border_strong
        });
    radio = if selected {
        radio.border_4().bg(host.accent_fg)
    } else {
        radio
            .border_1()
            .bg(host.bg)
            .group_hover(group.clone(), move |style| style.border_color(frame_hover))
    };
    // The checkbox's halo: 3 px around the ring, kept out of the layout by a negative margin.
    let radio = div()
        .id(SharedString::from(format!("{group}-radio")))
        .flex_none()
        .p(px(CHECKBOX_HALO_PADDING))
        .m(px(-CHECKBOX_HALO_PADDING))
        .rounded_full()
        .group_hover(group.clone(), move |style| style.bg(halo_hover))
        .group_active(group.clone(), move |style| style.bg(halo_pressed))
        .child(radio);

    let swatches = h_flex().flex_none().gap(px(2.0)).children(
        [
            colors.accent,
            syntax_color(&syntax, "keyword", &colors),
            syntax_color(&syntax, "function", &colors),
            syntax_color(&syntax, "string", &colors),
        ]
        .map(|color| {
            div()
                .size(px(SWATCH_SIZE))
                .rounded_full()
                .bg(color)
                .border_1()
                .border_color(host.border)
        }),
    );

    let label = h_flex()
        .items_center()
        .gap(px(8.0))
        .text_size(px(12.5))
        .text_color(host.fg)
        .child(radio)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .when(selected, |name| name.font_weight(FontWeight::SEMIBOLD))
                .child(theme.name()),
        )
        .child(swatches);

    let mut frame = v_flex()
        .id(group.clone())
        .group(group.clone())
        .flex_1()
        .min_w_0()
        .gap(px(9.0))
        .rounded(px(RADIUS_LG))
        .bg(host.raised)
        .cursor_pointer();
    frame = if selected {
        frame
            .border_2()
            .border_color(host.accent)
            .p(px(CARD_PADDING - 1.0))
    } else {
        let surface = host.surface;
        frame
            .border_1()
            .border_color(host.border)
            .p(px(CARD_PADDING))
            .hover(move |style| style.border_color(frame_hover).bg(surface))
    };
    frame
        .child(mini_window(&colors, &syntax))
        .child(label)
        .when_some(on_select, |frame, on_select| {
            frame.on_click(move |_, window, cx| on_select(theme, window, cx))
        })
}

/// The mini window of a card in the theme's `colors`: a title strip, an explorer with its
/// selected row, a tab strip with the active tab's accent line, and five lines of code.
fn mini_window(colors: &Palette, syntax: &SyntaxTheme) -> impl IntoElement {
    let c = |capture| syntax_color(syntax, capture, colors);
    let code = v_flex()
        .px(px(8.0))
        .py(px(7.0))
        .gap(px(5.0))
        .child(code_line(
            0.0,
            &[
                (c("keyword"), 16.0),
                (c("function"), 26.0),
                (colors.fg_muted, 10.0),
            ],
        ))
        .child(code_line(
            10.0,
            &[
                (c("keyword"), 12.0),
                (c("variable"), 22.0),
                (c("string"), 30.0),
            ],
        ))
        .child(code_line(
            10.0,
            &[
                (c("preproc"), 12.0),
                (c("variable"), 16.0),
                (c("type"), 24.0),
            ],
        ))
        .child(code_line(
            20.0,
            &[(c("property"), 20.0), (c("number"), 10.0)],
        ))
        .child(code_line(10.0, &[(c("comment"), 56.0)]));
    let bar = |width: f32, color: Hsla| {
        div()
            .h(px(CODE_LINE_HEIGHT))
            .w(px(width))
            .rounded(px(3.0))
            .bg(color)
    };
    // gpui clips children to a rectangle, not to rounded corners, so the strips round their own
    // top corners inside the 1 px border.
    let inner = px(RADIUS_SM - 1.0);
    v_flex()
        .h(px(PREVIEW_HEIGHT))
        .overflow_hidden()
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(colors.border)
        .bg(colors.bg)
        .child(
            div()
                .h(px(12.0))
                .flex_none()
                .rounded_t(inner)
                .bg(colors.surface)
                .border_b_1()
                .border_color(colors.border),
        )
        .child(
            h_flex()
                .flex_1()
                .items_stretch()
                .child(
                    v_flex()
                        .w(px(34.0))
                        .flex_none()
                        .px(px(4.0))
                        .py(px(6.0))
                        .gap(px(4.0))
                        .bg(colors.surface)
                        .border_r_1()
                        .border_color(colors.border)
                        .child(bar(20.0, colors.border_strong))
                        .child(div().h(px(7.0)).rounded(px(2.0)).bg(colors.accent_subtle))
                        .child(bar(18.0, colors.border_strong)),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            h_flex()
                                .h(px(10.0))
                                .flex_none()
                                .bg(colors.surface)
                                .border_b_1()
                                .border_color(colors.border)
                                .child(
                                    div()
                                        .w(px(30.0))
                                        .h_full()
                                        .bg(colors.bg)
                                        .border_t_2()
                                        .border_color(colors.accent),
                                ),
                        )
                        .child(code),
                ),
        )
}

/// A line of code: bars of `(color, width)`, `indent` pixels in.
fn code_line(indent: f32, parts: &[(Hsla, f32)]) -> impl IntoElement {
    h_flex()
        .ml(px(indent))
        .gap(px(4.0))
        .children(parts.iter().map(|(color, width)| {
            div()
                .h(px(CODE_LINE_HEIGHT))
                .w(px(*width))
                .flex_none()
                .rounded(px(3.0))
                .bg(*color)
        }))
}

/// The color `syntax` gives `capture`, or the text color when it gives none.
fn syntax_color(syntax: &SyntaxTheme, capture: &str, colors: &Palette) -> Hsla {
    syntax
        .get(capture)
        .map(|style| hex(style.color))
        .unwrap_or(colors.fg)
}
