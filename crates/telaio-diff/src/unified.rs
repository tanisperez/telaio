//! The diff in one column (ted #167): the lines of a patch with their old and new numbers, the
//! changed words emphasized and colored as in the editor, a check and a Revert per change block,
//! and a minimap. [`UnifiedView`] draws it; the app reads the patch, keeps the commit selection
//! and carries out its [`UnifiedEvent`]s.
//!
//! First the plain helpers, tested without a window: the syntax colors of every line of a diff,
//! worked out once in the background from the two sides of the file, the styled pieces of one
//! line, where those colors meet the emphasis of the changed words, and the block of a row.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::scroll::{Scrollbar, ScrollbarAxis, ScrollbarHandle, ScrollbarMode};
use gpui_kit::component::{ActiveTheme, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use telaio_editor::SyntaxColors;
use telaio_ui::components::{CheckState, GhostButton, TriCheckbox};
use telaio_ui::{Palette, PaletteExt};

use telaio_git::{FileDiff, LineKind};
use telaio_syntax::{Highlight, Language, SyntaxTree};
use telaio_text::Buffer;

/// Columns a tab is drawn with in the diff.
pub const TAB_WIDTH: usize = 4;

/// The syntax spans of one line: byte ranges of its text and their class.
pub type LineSpans = Vec<(Range<usize>, Highlight)>;

/// The syntax spans of every line of `diff`, byte ranges of each line's text. Each side of the
/// file (the old one: context and removed lines; the new one: context and added lines) is parsed
/// whole, so a line inside a block comment or a string is colored as in the editor. Empty when
/// the language has no grammar or a side is over `max_bytes`. Blocking: run it in the background.
pub fn diff_syntax(diff: &FileDiff, language: Language, max_bytes: usize) -> Vec<LineSpans> {
    if !language.has_grammar() || diff.lines.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![Vec::new(); diff.lines.len()];
    for skipped in [LineKind::Added, LineKind::Removed] {
        let side: Vec<usize> = (0..diff.lines.len())
            .filter(|&index| diff.lines[index].kind != skipped)
            .collect();
        let bytes: usize = side.iter().map(|&i| diff.lines[i].text.len() + 1).sum();
        if bytes > max_bytes {
            return Vec::new();
        }
        let mut text = String::with_capacity(bytes);
        let mut starts = Vec::with_capacity(side.len());
        for &index in &side {
            starts.push(text.len());
            text.push_str(&diff.lines[index].text);
            text.push('\n');
        }
        let buffer = Buffer::from_text(&text);
        let Some(tree) = SyntaxTree::parse(language, &buffer, None, max_bytes) else {
            return Vec::new();
        };
        for span in tree.highlights(&buffer, 0..text.len()) {
            // The side lines the span covers, each with its part of the span.
            let first = starts.partition_point(|&start| start <= span.range.start) - 1;
            for (position, &index) in side.iter().enumerate().skip(first) {
                let start = starts[position];
                if start >= span.range.end {
                    break;
                }
                let len = diff.lines[index].text.len();
                let from = span.range.start.max(start) - start;
                let to = (span.range.end - start).min(len);
                // Context lines get the new side's colors only, so they are not added twice.
                let context_again =
                    skipped == LineKind::Added && diff.lines[index].kind == LineKind::Context;
                if from < to && !context_again {
                    lines[index].push((from..to, span.highlight));
                }
            }
        }
    }
    lines
}

/// A piece of a line as drawn: its byte range in the text with tabs expanded, its syntax class
/// (`None` for plain text) and whether it is one of the changed words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub range: Range<usize>,
    pub highlight: Option<Highlight>,
    pub emphasis: bool,
}

/// The text of a line as drawn, with every tab as [`TAB_WIDTH`] spaces.
pub fn expand_tabs(text: &str) -> String {
    text.replace('\t', &" ".repeat(TAB_WIDTH))
}

/// The pieces of `text` to style: where `syntax` (sorted, non-overlapping byte ranges) and
/// `emphasis` (the changed words) change, with the ranges moved to the text with tabs expanded.
/// Plain pieces that are not emphasized are left out.
pub fn segments(
    text: &str,
    syntax: &[(Range<usize>, Highlight)],
    emphasis: &[Range<usize>],
) -> Vec<Segment> {
    let len = text.len();
    let mut cuts: Vec<usize> = vec![0, len];
    for (range, _) in syntax {
        cuts.extend([range.start.min(len), range.end.min(len)]);
    }
    for range in emphasis {
        cuts.extend([range.start.min(len), range.end.min(len)]);
    }
    cuts.sort_unstable();
    cuts.dedup();
    // The drawn offset of every cut: each tab before it adds TAB_WIDTH - 1 bytes.
    let drawn = |offset: usize| {
        offset
            + text.as_bytes()[..offset]
                .iter()
                .filter(|&&byte| byte == b'\t')
                .count()
                * (TAB_WIDTH - 1)
    };
    let mut out: Vec<Segment> = Vec::new();
    for pair in cuts.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        let highlight = syntax
            .iter()
            .find(|(range, _)| range.start <= start && end <= range.end)
            .map(|(_, highlight)| *highlight);
        let emphasized = emphasis
            .iter()
            .any(|range| range.start <= start && end <= range.end);
        if highlight.is_none() && !emphasized {
            continue;
        }
        let range = drawn(start)..drawn(end);
        match out.last_mut() {
            Some(last)
                if last.range.end == range.start
                    && last.highlight == highlight
                    && last.emphasis == emphasized =>
            {
                last.range.end = range.end;
            }
            _ => out.push(Segment {
                range,
                highlight,
                emphasis: emphasized,
            }),
        }
    }
    out
}

/// The 0 based line of the new file where change block `block` of `diff` starts: its first
/// added line, or for a pure removal the line that follows it (as Postino).
pub fn block_new_line(diff: &FileDiff, block: usize) -> Option<usize> {
    let block = diff.blocks.get(block)?;
    Some(block.new_start.saturating_sub(1) as usize)
}

/// The change block that line `row` of the diff is part of, `None` for a context line.
pub fn block_at_row(diff: &FileDiff, row: usize) -> Option<usize> {
    let index = diff
        .blocks
        .partition_point(|block| block.first_line <= row)
        .checked_sub(1)?;
    let block = &diff.blocks[index];
    (row < block.first_line + block.removed + block.added).then_some(index)
}

/// Width of the check column, left of the line numbers.
const CHECK_WIDTH: f32 = 22.0;
/// Width of each line number column.
const NUMBER_WIDTH: f32 = 52.0;
/// Width of the `+` / `−` column.
const SIGN_WIDTH: f32 = 16.0;
/// Room after the longest line, so its end is not under the scrollbar.
const END_PADDING: f32 = 24.0;
/// Width of the minimap on the right.
const MINIMAP_WIDTH: f32 = 64.0;
/// The shortest mark of the minimap, so a one line change still shows.
const MINIMAP_MIN_MARK: f32 = 2.0;
/// The room the list leaves on its right and bottom edges for the scrollbars laid over it.
const SCROLLBAR_GUTTER: f32 = 12.0;

/// The words [`UnifiedView`] shows, in the app's language.
#[derive(Debug, Clone)]
pub struct UnifiedLabels {
    pub revert: SharedString,
}

/// What [`UnifiedView`] asks the app to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnifiedEvent {
    /// A click on a changed line made its block the current one.
    Select(usize),
    /// The check of a change block was clicked.
    ToggleCheck(usize),
    /// Revert of a change block was clicked.
    Revert(usize),
}

/// The diff of one file in one column.
pub struct UnifiedView {
    diff: Arc<FileDiff>,
    /// Per line, its syntax spans; empty without a grammar.
    syntax: Arc<Vec<LineSpans>>,
    /// The columns of the longest line, as drawn (tabs are four columns).
    longest: usize,
    /// The changed rows for the minimap: first row, how many, removed or added.
    marks: Arc<Vec<(usize, usize, LineKind)>>,
    labels: UnifiedLabels,
    scroll: UniformListScrollHandle,
    /// The sideways scroll of the lines' text, kept by an empty element as wide as the longest
    /// line, under the list.
    text_scroll: ScrollHandle,
    /// The minimap's bounds in the last frame, for a click or a drag on it.
    minimap_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The change block with the accent bar.
    current: usize,
    /// Scroll to [`Self::current`] on the next render, where the layout is known.
    scroll_pending: bool,
    /// The block under the pointer, which shows its Revert.
    hovered: Option<usize>,
    /// The check of each change block, `None` for a block without one; no checks at all when
    /// `None`.
    checks: Option<Vec<Option<CheckState>>>,
    /// Whether the blocks have Revert: not for a commit's change.
    actions: bool,
}

impl EventEmitter<UnifiedEvent> for UnifiedView {}

impl UnifiedView {
    /// The view of `diff`, colored with `syntax` (see [`diff_syntax`]).
    pub fn new(diff: Arc<FileDiff>, syntax: Arc<Vec<LineSpans>>, labels: UnifiedLabels) -> Self {
        let (marks, longest) = measure(&diff);
        Self {
            diff,
            syntax,
            longest,
            marks: Arc::new(marks),
            labels,
            scroll: UniformListScrollHandle::new(),
            text_scroll: ScrollHandle::new(),
            minimap_bounds: Rc::new(Cell::new(None)),
            current: 0,
            scroll_pending: false,
            hovered: None,
            checks: None,
            actions: true,
        }
    }

    /// A new read of the same file: the lines change, the scroll stays.
    pub fn set_diff(
        &mut self,
        diff: Arc<FileDiff>,
        syntax: Arc<Vec<LineSpans>>,
        cx: &mut Context<Self>,
    ) {
        let (marks, longest) = measure(&diff);
        (self.diff, self.syntax, self.marks, self.longest) =
            (diff, syntax, Arc::new(marks), longest);
        self.hovered = None;
        cx.notify();
    }

    pub fn diff(&self) -> &Arc<FileDiff> {
        &self.diff
    }

    pub fn current(&self) -> usize {
        self.current
    }

    /// Makes `block` the current one, scrolled into the middle when `scroll`.
    pub fn set_current(&mut self, block: usize, scroll: bool, cx: &mut Context<Self>) {
        self.current = block;
        self.scroll_pending |= scroll;
        cx.notify();
    }

    /// The check of each change block, from the app's commit selection.
    pub fn set_checks(&mut self, checks: Option<Vec<Option<CheckState>>>, cx: &mut Context<Self>) {
        self.checks = checks;
        cx.notify();
    }

    /// Whether the blocks have Revert.
    pub fn set_actions(&mut self, actions: bool, cx: &mut Context<Self>) {
        self.actions = actions;
        cx.notify();
    }

    /// A click on a changed line makes its block the current one.
    fn select_row(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some(block) = block_at_row(&self.diff, row) {
            self.current = block;
            cx.emit(UnifiedEvent::Select(block));
            cx.notify();
        }
    }

    /// A click or a drag at `y` on the minimap centers the diff on that point of the file.
    fn scroll_minimap(&mut self, y: Pixels, cx: &mut Context<Self>) {
        let Some(bounds) = self.minimap_bounds.get() else {
            return;
        };
        let height = f32::from(bounds.size.height);
        if height <= 0.0 {
            return;
        }
        let fraction = (f32::from(y - bounds.origin.y) / height).clamp(0.0, 1.0);
        let count = self.diff.lines.len();
        let row = ((fraction * count as f32) as usize).min(count.saturating_sub(1));
        self.scroll.scroll_to_item(row, ScrollStrategy::Center);
        cx.notify();
    }

    /// The minimap: the whole file in the height of the diff, with the removed and added rows
    /// marked in their colors and the visible part as a box (ted #105). It paints only the
    /// marks, one per side of a block, never the lines.
    fn render_minimap(&self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let marks = self.marks.clone();
        let count = self.diff.lines.len().max(1) as f32;
        let scroll = self.scroll.clone();
        let cell = self.minimap_bounds.clone();
        let (added, removed) = (palette.success, palette.danger);
        let (viewport_fill, viewport_border) = (palette.hover, palette.border_strong);
        let painter = canvas(
            move |bounds, _, _| cell.set(Some(bounds)),
            move |bounds, _, window, _| {
                let height = f32::from(bounds.size.height);
                for (first, rows, kind) in marks.iter() {
                    let top = *first as f32 / count * height;
                    let tall = (*rows as f32 / count * height).max(MINIMAP_MIN_MARK);
                    let color = if *kind == LineKind::Added {
                        added
                    } else {
                        removed
                    };
                    window.paint_quad(fill(
                        Bounds::new(
                            point(bounds.origin.x, bounds.origin.y + px(top)),
                            size(bounds.size.width, px(tall)),
                        ),
                        color,
                    ));
                }
                // The visible part, from the list's last layout.
                let state = scroll.0.borrow();
                if let Some(item) = state.last_item_size {
                    let content = f32::from(item.contents.height);
                    if content > f32::from(item.item.height) && content > 0.0 {
                        let offset = -f32::from(state.base_handle.offset().y);
                        let top = offset / content * height;
                        let tall = f32::from(item.item.height) / content * height;
                        window.paint_quad(
                            fill(
                                Bounds::new(
                                    point(bounds.origin.x, bounds.origin.y + px(top)),
                                    size(bounds.size.width, px(tall.max(4.0))),
                                ),
                                viewport_fill,
                            )
                            .border_widths(px(1.0))
                            .border_color(viewport_border),
                        );
                    }
                }
            },
        )
        .size_full();
        div()
            .id("diff-minimap")
            .flex_none()
            .w(px(MINIMAP_WIDTH))
            .h_full()
            .border_l_1()
            .border_color(palette.border)
            .cursor_pointer()
            .child(painter)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, _, cx| {
                    view.scroll_minimap(event.position.y, cx)
                }),
            )
            .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    view.scroll_minimap(event.position.y, cx);
                }
            }))
            .into_any_element()
    }
}

/// The minimap's marks of `diff` (the removed rows of each block, then its added ones: first row,
/// how many, kind) and the columns of its longest line, as drawn.
fn measure(diff: &FileDiff) -> (Vec<(usize, usize, LineKind)>, usize) {
    let marks = diff
        .blocks
        .iter()
        .flat_map(|block| {
            [
                (block.first_line, block.removed, LineKind::Removed),
                (
                    block.first_line + block.removed,
                    block.added,
                    LineKind::Added,
                ),
            ]
        })
        .filter(|(_, rows, _)| *rows > 0)
        .collect();
    let longest = diff
        .lines
        .iter()
        .map(|line| {
            line.text
                .chars()
                .map(|ch| if ch == '\t' { TAB_WIDTH } else { 1 })
                .sum()
        })
        .max()
        .unwrap_or(0);
    (marks, longest)
}

impl Render for UnifiedView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let count = self.diff.lines.len();
        let theme = cx.theme();
        let text_system = window.text_system();
        let char_width = text_system
            .advance(
                text_system.resolve_font(&font(theme.mono_font_family.clone())),
                theme.mono_font_size,
                '0',
            )
            .map_or(theme.mono_font_size * 0.6, |advance| advance.width);
        let text_width = char_width * self.longest as f32
            + px(CHECK_WIDTH + NUMBER_WIDTH * 2.0 + SIGN_WIDTH + END_PADDING);
        let mut lines = uniform_list(
            "diff-lines",
            count,
            cx.processor(|view, range: Range<usize>, _window, cx| {
                let palette = cx.palette();
                let colors = SyntaxColors::new(&cx.theme().highlight_theme, &palette);
                let diff = view.diff.clone();
                let syntax = view.syntax.clone();
                let current = diff
                    .blocks
                    .get(view.current)
                    .map(|block| block.first_line..block.first_line + block.removed + block.added);
                range
                    .filter_map(|index| diff.lines.get(index).map(|line| (index, line)))
                    .map(|(index, line)| {
                        let block = diff
                            .blocks
                            .iter()
                            .position(|block| block.first_line == index);
                        let check = block.and_then(|block| {
                            let state = view.checks.as_ref()?.get(block).copied().flatten()?;
                            Some(
                                TriCheckbox::new(("diff-check", block), state)
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        cx.emit(UnifiedEvent::ToggleCheck(block))
                                    }))
                                    .into_any_element(),
                            )
                        });
                        let actions = block
                            .filter(|_| view.actions)
                            .filter(|block| view.hovered == Some(*block) || view.current == *block)
                            .map(|block| {
                                GhostButton::new(("diff-revert", block), view.labels.revert.clone())
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        cx.emit(UnifiedEvent::Revert(block))
                                    }))
                                    .into_any_element()
                            });
                        let row_block = block_at_row(&diff, index);
                        let scroll_x = view.text_scroll.offset().x;
                        let spans = syntax.get(index).map_or(&[][..], Vec::as_slice);
                        let style = LineStyle {
                            palette: &palette,
                            colors: &colors,
                            current: current.as_ref().is_some_and(|rows| rows.contains(&index)),
                        };
                        div()
                            .id(("diff-row", index))
                            .on_click(cx.listener(move |view, _, _, cx| view.select_row(index, cx)))
                            .on_hover(cx.listener(move |view, hovered: &bool, _, cx| {
                                if *hovered && view.hovered != row_block {
                                    view.hovered = row_block;
                                    cx.notify();
                                }
                            }))
                            .child(render_line(
                                index, line, spans, check, actions, scroll_x, style, cx,
                            ))
                            .into_any_element()
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full()
        // The block buttons and the last line stay clear of the scrollbars.
        .pr(px(SCROLLBAR_GUTTER))
        .pb(px(SCROLLBAR_GUTTER));
        // A sideways wheel moves the text, not the lines.
        lines.style().restrict_scroll_to_axis = Some(true);
        if std::mem::take(&mut self.scroll_pending)
            && let Some(block) = self.diff.blocks.get(self.current)
        {
            self.scroll
                .scroll_to_item(block.first_line, ScrollStrategy::Center);
        }
        let minimap = self.render_minimap(&palette, cx);
        let list_area = div()
            .id("diff-list-area")
            .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
                if !*hovered && view.hovered.take().is_some() {
                    cx.notify();
                }
            }))
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                div()
                    .id("diff-text-scroll")
                    .absolute()
                    .inset_0()
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.text_scroll)
                    .child(div().h_full().w(text_width)),
            )
            .child(lines)
            .child(scrollbar_overlay(
                &self.scroll,
                ScrollbarAxis::Vertical,
                "diff-vertical-scrollbar",
                &palette,
            ))
            .child(scrollbar_overlay(
                &self.text_scroll,
                ScrollbarAxis::Horizontal,
                "diff-horizontal-scrollbar",
                &palette,
            ));
        h_flex()
            .size_full()
            .min_h_0()
            .child(list_area)
            .child(minimap)
    }
}

/// A scrollbar of `axis` laid over the area scrolled with `handle`, always shown, with a
/// transparent track so only the thumb stands out.
fn scrollbar_overlay<H: ScrollbarHandle + Clone>(
    handle: &H,
    axis: ScrollbarAxis,
    id: &'static str,
    palette: &Palette,
) -> Div {
    let track = palette.overlay.opacity(0.0);
    let scrollbar = match axis {
        ScrollbarAxis::Horizontal => Scrollbar::horizontal(handle),
        _ => Scrollbar::vertical(handle),
    };
    div()
        .absolute()
        .inset_0()
        .child(
            scrollbar
                .id(id)
                .mode(ScrollbarMode::Always)
                .styles(move |styles| {
                    styles
                        .track(|style| style.bg(track).border_color(track))
                        .track_hover(|style| style.bg(track).border_color(track))
                        .track_active(|style| style.bg(track).border_color(track))
                }),
        )
}

/// The colors a line is drawn with, looked up once per frame.
#[derive(Clone, Copy)]
struct LineStyle<'a> {
    palette: &'a Palette,
    colors: &'a SyntaxColors,
    /// Whether the line is in the current block: an accent bar on its left edge.
    current: bool,
}

/// One line of the diff: its check, the old and new line numbers, the sign, the text with its
/// changed words emphasized, and the block's Revert on its first line.
#[allow(clippy::too_many_arguments)]
fn render_line(
    index: usize,
    line: &telaio_git::DiffLine,
    syntax: &[(Range<usize>, Highlight)],
    check: Option<AnyElement>,
    actions: Option<AnyElement>,
    scroll_x: Pixels,
    style: LineStyle,
    cx: &App,
) -> AnyElement {
    let palette = style.palette;
    let (tint, emphasis, sign, sign_color) = kind_style(line.kind, palette);
    let theme = cx.theme();
    let mono = theme.mono_font_family.clone();
    let size = theme.mono_font_size;
    let number = |number: Option<u32>| {
        div()
            .flex_none()
            .w(px(NUMBER_WIDTH))
            .pr(px(10.0))
            .text_right()
            .text_color(palette.fg_subtle)
            .child(number.map(|n| n.to_string()).unwrap_or_default())
    };
    // Tabs are drawn as four spaces; `segments` moves the ranges to match.
    let text: SharedString = expand_tabs(&line.text).into();
    let highlights: Vec<_> = segments(&line.text, syntax, &line.emphasis)
        .into_iter()
        .map(|segment| {
            (
                segment.range,
                HighlightStyle {
                    color: segment
                        .highlight
                        .and_then(|highlight| style.colors.get(highlight)),
                    background_color: segment.emphasis.then_some(emphasis),
                    ..Default::default()
                },
            )
        })
        .collect();
    h_flex()
        .id(("diff-line", index))
        .w_full()
        .h(px(f32::from(size) * 1.6))
        .items_center()
        .font_family(mono)
        .text_size(size)
        .when_some(tint, |row, tint| row.bg(tint))
        .relative()
        .when(style.current, |row| {
            row.child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(px(2.0))
                    .bg(palette.accent),
            )
        })
        .child(
            h_flex()
                .flex_none()
                .w(px(CHECK_WIDTH))
                .h_full()
                .items_center()
                .justify_center()
                .children(check),
        )
        .child(number(line.old_number))
        .child(number(line.new_number))
        .child(
            div()
                .flex_none()
                .w(px(SIGN_WIDTH))
                .text_color(sign_color)
                .child(sign),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .child(
                    div()
                        .ml(scroll_x)
                        .child(StyledText::new(text).with_highlights(highlights)),
                ),
        )
        .children(actions.map(|actions| {
            div()
                .flex_none()
                .pr_2()
                .font_family(theme.font_family.clone())
                .text_size(theme.font_size)
                .child(actions)
        }))
        .into_any_element()
}

/// The tint, the emphasis of the changed words, the sign and its color of a line of `kind`.
fn kind_style(kind: LineKind, palette: &Palette) -> (Option<Hsla>, Hsla, &'static str, Hsla) {
    match kind {
        LineKind::Added => (
            Some(palette.success.opacity(0.10)),
            palette.success.opacity(0.28),
            "+",
            palette.success,
        ),
        LineKind::Removed => (
            Some(palette.danger.opacity(0.10)),
            palette.danger.opacity(0.28),
            "\u{2212}",
            palette.danger,
        ),
        LineKind::Context => (None, palette.hover, " ", palette.fg_subtle),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    // Over gpui's `test`, which the glob above brings in.
    use std::prelude::rust_2024::test;
    use telaio_git::parse_file_diff;

    fn segment(range: Range<usize>, highlight: Option<Highlight>, emphasis: bool) -> Segment {
        Segment {
            range,
            highlight,
            emphasis,
        }
    }

    #[test]
    fn syntax_and_emphasis_split_into_pieces() {
        // "let x = 1;" with `let` a keyword, `1` a number and "x = 1" changed.
        let got = segments(
            "let x = 1;",
            &[(0..3, Highlight::Keyword), (8..9, Highlight::Number)],
            &[Range { start: 4, end: 9 }],
        );
        assert_eq!(
            got,
            vec![
                segment(0..3, Some(Highlight::Keyword), false),
                segment(4..8, None, true),
                segment(8..9, Some(Highlight::Number), true),
            ]
        );
    }

    #[test]
    fn tabs_move_the_ranges() {
        let got = segments("\tfn", &[(1..3, Highlight::Keyword)], &[]);
        assert_eq!(got, vec![segment(4..6, Some(Highlight::Keyword), false)]);
        assert_eq!(expand_tabs("\tfn"), "    fn");
    }

    #[test]
    fn ranges_past_the_end_are_clipped() {
        let got = segments("ab", &[(0..9, Highlight::String)], &[]);
        assert_eq!(got, vec![segment(0..2, Some(Highlight::String), false)]);
    }

    #[test]
    fn each_side_is_colored_as_a_whole_file() {
        // A block comment opened on a context line keeps coloring the removed line inside it,
        // and the added line, which is code, gets its own colors.
        let patch = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,3 +1,3 @@\n /*\n-old\n */\n+fn x() {}\n";
        let diff = parse_file_diff(patch);
        let kinds: Vec<_> = diff.lines.iter().map(|line| line.kind).collect();
        assert_eq!(
            kinds,
            [
                LineKind::Context,
                LineKind::Removed,
                LineKind::Context,
                LineKind::Added
            ]
        );
        let syntax = diff_syntax(&diff, Language::Rust, 1 << 20);
        assert_eq!(syntax.len(), 4);
        assert!(syntax[1].iter().any(|(_, h)| *h == Highlight::Comment));
        assert!(syntax[3].iter().any(|(_, h)| *h == Highlight::Keyword));
        // Context lines are colored once.
        assert_eq!(syntax[0].len(), 1);
    }

    #[test]
    fn finds_the_block_of_a_row_and_its_new_line() {
        // Lines: 0 context, 1 removed, 2 added, 3 context, 4 added.
        let patch = "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,3 +1,4 @@\n a\n-b\n+B\n c\n+d\n";
        let diff = parse_file_diff(patch);
        assert_eq!(diff.blocks.len(), 2);
        assert_eq!(block_at_row(&diff, 0), None);
        assert_eq!(block_at_row(&diff, 1), Some(0));
        assert_eq!(block_at_row(&diff, 2), Some(0));
        assert_eq!(block_at_row(&diff, 3), None);
        assert_eq!(block_at_row(&diff, 4), Some(1));
        assert_eq!(block_new_line(&diff, 0), Some(1));
        assert_eq!(block_new_line(&diff, 1), Some(3));
        assert_eq!(block_new_line(&diff, 2), None);
    }

    #[test]
    fn no_grammar_or_too_big_means_no_colors() {
        let patch =
            "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-a\n+fn b() {}\n";
        let diff = parse_file_diff(patch);
        assert!(diff_syntax(&diff, Language::PlainText, 1 << 20).is_empty());
        assert!(diff_syntax(&diff, Language::Rust, 4).is_empty());
    }
}
