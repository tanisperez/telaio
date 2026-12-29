//! The panel of a git change (ted #150), as in IntelliJ: a click on a change mark of the gutter
//! opens it under the change, with the lines of the base the change replaced and a bar to go to
//! the previous or next change, revert it, show it in the app's diff, or copy the original. The
//! keyboard focus stays in the text: Escape, a click outside it or any edit closes it.
//!
//! It is drawn over the lines below the change, not between them, so the rows of the editor
//! keep their place and their cost.

use std::ops::Range;

use gpui_kit::component::{ActiveTheme, Icon, IconName, Sizable, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use telaio_syntax::{Highlight, SyntaxTree};
use telaio_text::{Buffer, EditKind};
use telaio_ui::PaletteExt;
use telaio_ui::metrics::RADIUS_LG;

use super::editor::{EditorEvent, EditorView};
use crate::SyntaxColors;
use crate::metrics::EDITOR_TEXT_PADDING;
use crate::state::gutter::{GutterMark, MarkKind, revert_edit};

/// Lines of the original the panel shows before it scrolls.
const MAX_LINES: f32 = 12.0;
/// The largest original that gets syntax colors; a bigger one shows plain.
const MAX_HIGHLIGHT_BYTES: usize = 256 * 1024;

/// The open panel.
pub(crate) struct ChangePanel {
    /// The index of the change in the editor's git marks.
    pub(crate) index: usize,
    mark: GutterMark,
    /// The original's lines and the byte range of each in it.
    lines: Vec<Range<usize>>,
    /// The original's syntax classes, sorted, in bytes of the original.
    spans: Vec<(Range<usize>, Highlight)>,
    scroll: ScrollHandle,
}

impl EditorView {
    /// Opens the panel of the change `index` of the git marks, in place of an open one. Nothing
    /// happens when the marks are out of date.
    pub(crate) fn open_change_panel(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(marks) = &self.state.git_marks else {
            return;
        };
        if marks.version != self.state.buffer.version() {
            return;
        }
        let Some(mark) = marks.marks.get(index).cloned() else {
            return;
        };
        let original: &str = &mark.original;
        let mut lines = Vec::new();
        if mark.kind != MarkKind::Added {
            let mut start = 0;
            for line in original.split('\n') {
                lines.push(start..start + line.len());
                start += line.len() + 1;
            }
        }
        let spans = if original.is_empty() || original.len() > MAX_HIGHLIGHT_BYTES {
            Vec::new()
        } else {
            let buffer = Buffer::from_text(original);
            SyntaxTree::parse(
                // Only the grammar: this is a fragment, on the main thread.
                self.state.syntax.language.built_in(),
                &buffer,
                None,
                MAX_HIGHLIGHT_BYTES,
            )
            .map(|tree| {
                tree.highlights(&buffer, 0..buffer.len())
                    .into_iter()
                    .map(|span| (span.range, span.highlight))
                    .collect()
            })
            .unwrap_or_default()
        };
        self.change_panel = Some(ChangePanel {
            index,
            mark,
            lines,
            spans,
            scroll: ScrollHandle::new(),
        });
        self.change_anchor = None;
        cx.notify();
    }

    /// Closes the panel. Returns whether it was open.
    pub(crate) fn close_change_panel(&mut self, cx: &mut Context<Self>) -> bool {
        if self.change_panel.take().is_some() {
            cx.notify();
            true
        } else {
            false
        }
    }

    /// Opens the panel of the previous (`-1`) or next (`1`) change, with the cursor on it.
    fn step_change(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(panel), Some(marks)) = (&self.change_panel, &self.state.git_marks) else {
            return;
        };
        let count = marks.marks.len();
        let next = panel.index.saturating_add_signed(step);
        if next >= count || next == panel.index {
            return;
        }
        let line = marks.marks[next].lines.start;
        self.reveal_line(line, window, cx);
        self.open_change_panel(next, cx);
    }

    /// Puts the original lines of the open change back, as one step that undo takes back.
    fn revert_change(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.change_panel.take() else {
            return;
        };
        if self.state.read_only {
            return;
        }
        let (range, text) = revert_edit(&panel.mark, &self.state.buffer);
        self.state.replace(range, &text, EditKind::Other);
        self.emit_if_changed(cx);
        cx.notify();
    }

    /// The open panel, under its change while the change is on screen.
    pub(crate) fn render_change_panel(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let panel = self.change_panel.as_ref()?;
        let anchor = self.change_anchor?;
        let palette = cx.palette();
        let theme = cx.theme();
        let mono = theme.mono_font_family.clone();
        let font_size = theme.mono_font_size;
        let line_height = (font_size * 1.6).round();
        let colors = SyntaxColors::new(&theme.highlight_theme, &palette);
        let total = self
            .state
            .git_marks
            .as_ref()
            .map_or(0, |marks| marks.marks.len());
        let index = panel.index;
        let added = panel.mark.kind == MarkKind::Added;

        let button = |id: &'static str, label: Option<SharedString>, icon: Option<IconName>| {
            h_flex()
                .id(id)
                .h(px(24.0))
                .px_1p5()
                .gap_1()
                .items_center()
                .rounded(px(4.0))
                .text_sm()
                .text_color(palette.fg_muted)
                .cursor_pointer()
                .hover(|row| row.bg(palette.hover).text_color(palette.fg))
                .children(icon.map(|icon| Icon::new(icon).small()))
                .children(label)
        };
        // Every action runs on the press and stops it there, so the text keeps the focus.
        let on_press = |action: fn(&mut EditorView, &mut Window, &mut Context<EditorView>)| {
            cx.listener(move |editor, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                action(editor, window, cx);
            })
        };
        let can_step = |step: isize| {
            let next = index.saturating_add_signed(step);
            next != index && next < total
        };
        let bar = h_flex()
            .h(px(32.0))
            .px_1()
            .gap_0p5()
            .items_center()
            .border_b_1()
            .border_color(palette.border)
            .child(
                button("change-previous", None, Some(IconName::ArrowUp))
                    .when(!can_step(-1), |button| button.opacity(0.4))
                    .on_mouse_down(
                        MouseButton::Left,
                        on_press(|editor, window, cx| editor.step_change(-1, window, cx)),
                    ),
            )
            .child(
                button("change-next", None, Some(IconName::ArrowDown))
                    .when(!can_step(1), |button| button.opacity(0.4))
                    .on_mouse_down(
                        MouseButton::Left,
                        on_press(|editor, window, cx| editor.step_change(1, window, cx)),
                    ),
            )
            .child(div().w(px(1.0)).h(px(16.0)).mx_1().bg(palette.border))
            .when(!self.state.read_only, |bar| {
                bar.child(
                    button(
                        "change-revert",
                        Some(t!("telaio_editor.change.revert").into()),
                        Some(IconName::Undo2),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        on_press(|editor, _, cx| editor.revert_change(cx)),
                    ),
                )
            })
            .child(
                button(
                    "change-diff",
                    Some(t!("telaio_editor.change.show_diff").into()),
                    None,
                )
                .on_mouse_down(
                    MouseButton::Left,
                    on_press(|editor, _, cx| {
                        let Some(panel) = editor.change_panel.take() else {
                            return;
                        };
                        cx.emit(EditorEvent::ShowDiff {
                            line: panel.mark.lines.start,
                        });
                        cx.notify();
                    }),
                ),
            )
            .when(!added, |bar| {
                bar.child(
                    button(
                        "change-copy",
                        Some(t!("telaio_editor.change.copy_original").into()),
                        Some(IconName::Copy),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        on_press(|editor, _, cx| {
                            if let Some(panel) = editor.change_panel.take() {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    panel.mark.original.to_string(),
                                ));
                                cx.notify();
                            }
                        }),
                    ),
                )
            })
            .child(div().flex_1())
            .child(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(palette.fg_subtle)
                    .child(t!(
                        "telaio_editor.change.counter",
                        current = index + 1,
                        total = total
                    )),
            )
            .child(
                button("change-close", None, Some(IconName::Close)).on_mouse_down(
                    MouseButton::Left,
                    on_press(|editor, _, cx| {
                        editor.close_change_panel(cx);
                    }),
                ),
            );

        let body = if added {
            let count = panel.mark.lines.len();
            div()
                .px_3()
                .py_2()
                .text_sm()
                .text_color(palette.fg_muted)
                .child(if count == 1 {
                    t!("telaio_editor.change.added_one")
                } else {
                    t!("telaio_editor.change.added", count = count)
                })
                .into_any_element()
        } else {
            let original: &str = &panel.mark.original;
            let rows = panel.lines.iter().map(|range| {
                let text = &original[range.clone()];
                let first = panel
                    .spans
                    .partition_point(|(span, _)| span.end <= range.start);
                let highlights: Vec<(Range<usize>, HighlightStyle)> = panel.spans[first..]
                    .iter()
                    .take_while(|(span, _)| span.start < range.end)
                    .filter_map(|(span, highlight)| {
                        let color = colors.get(*highlight)?;
                        let start = span.start.max(range.start) - range.start;
                        let end = span.end.min(range.end) - range.start;
                        (start < end).then(|| {
                            (
                                start..end,
                                HighlightStyle {
                                    color: Some(color),
                                    ..Default::default()
                                },
                            )
                        })
                    })
                    .collect();
                // The text starts where the editor's does, under the changed lines.
                div()
                    .h(line_height)
                    .pl(px(EDITOR_TEXT_PADDING - 1.0))
                    .pr_3()
                    .whitespace_nowrap()
                    .child(
                        StyledText::new(text.replace('\t', "    ").to_string()).with_highlights(
                            // Tabs widen the text: keep the colors only where nothing moved.
                            if text.contains('\t') {
                                Vec::new()
                            } else {
                                highlights
                            },
                        ),
                    )
            });
            v_flex()
                .id("change-original")
                .py_1()
                .bg(palette.danger.opacity(0.08))
                .font_family(mono)
                .text_size(font_size)
                .line_height(line_height)
                .text_color(palette.fg)
                .max_h(line_height * MAX_LINES + px(8.0))
                .overflow_y_scroll()
                .track_scroll(&panel.scroll)
                .children(rows)
                .into_any_element()
        };

        let width = anchor
            .size
            .width
            .min(window.viewport_size().width - px(16.0));
        let panel = v_flex()
            .id("change-panel")
            .w(width)
            .bg(palette.overlay)
            .border_1()
            .border_color(palette.border)
            .rounded(px(RADIUS_LG))
            .shadow(palette.shadow.clone())
            .overflow_hidden()
            .occlude()
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                editor.close_change_panel(cx);
            }))
            .child(bar)
            .child(body);
        Some(
            deferred(
                anchored()
                    .position(anchor.origin)
                    .snap_to_window_with_margin(px(8.0))
                    .child(panel),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}
