//! [`FontPreview`]: a few lines of code in the editor font, for the Font section of Settings.

use gpui_kit::IntoElement;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::PaletteExt as _;
use crate::metrics::RADIUS_MD;

/// Width of the column of the line numbers, and the gap between it and the text.
const GUTTER_WIDTH: f32 = 36.0;
const GUTTER_GAP: f32 = 12.0;

/// A box with sample lines in a font, a size and a line height, with line numbers and a
/// highlighted current line, as the editor draws them. The app gives the sample, which should end
/// in a comment with the characters that tell fonts apart (`0O 1lI {} [] => !=`).
///
/// ```ignore
/// FontPreview::new("Geist Mono", 12.5, line_height)
///     .line("const total = items")
///     .line("    .map((item) => item.price)")
///     .current(1)
///     .comment("// 0O 1lI {} [] => !=")
/// ```
#[derive(IntoElement)]
pub struct FontPreview {
    family: SharedString,
    size: f32,
    line_height: Pixels,
    /// The text of each line and whether it is a comment, drawn muted.
    lines: Vec<(SharedString, bool)>,
    current: Option<usize>,
}

impl FontPreview {
    /// An empty preview in `family` at `size` pixels, with lines `line_height` tall.
    pub fn new(family: impl Into<SharedString>, size: f32, line_height: Pixels) -> Self {
        Self {
            family: family.into(),
            size,
            line_height,
            lines: Vec::new(),
            current: None,
        }
    }

    /// Adds a line of code.
    pub fn line(mut self, text: impl Into<SharedString>) -> Self {
        self.lines.push((text.into(), false));
        self
    }

    /// Adds a comment line.
    pub fn comment(mut self, text: impl Into<SharedString>) -> Self {
        self.lines.push((text.into(), true));
        self
    }

    /// Highlights the line at `index`, from 0, as the one of the cursor.
    pub fn current(mut self, index: usize) -> Self {
        self.current = Some(index);
        self
    }
}

impl RenderOnce for FontPreview {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        let (height, current) = (self.line_height, self.current);
        v_flex()
            .w_full()
            .py(px(8.0))
            .overflow_hidden()
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(palette.border)
            .bg(palette.bg)
            .font_family(self.family)
            .text_size(px(self.size))
            .line_height(height)
            .children(
                self.lines
                    .into_iter()
                    .enumerate()
                    .map(|(index, (text, comment))| {
                        h_flex()
                            .h(height)
                            .when(current == Some(index), |row| row.bg(palette.hover))
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(GUTTER_WIDTH))
                                    .pr(px(GUTTER_GAP))
                                    .flex()
                                    .justify_end()
                                    .text_color(palette.fg_subtle)
                                    .child((index + 1).to_string()),
                            )
                            .child(
                                div()
                                    .whitespace_nowrap()
                                    .text_color(if comment {
                                        palette.fg_muted
                                    } else {
                                        palette.fg
                                    })
                                    .child(text),
                            )
                    }),
            )
    }
}
