//! [`CompareView`]: the two editors, the strip between them and the column of marks.
//!
//! ```text
//! +----------------------+------------------+----------------------+--+
//! | (lock) HEAD read only |                  | (pencil) Working copy |  |  the names of the sides
//! +----------------------+------------------+----------------------+--+
//! | fn three() -> u32 {  |   16 ==== 16     | fn three() -> u32 {  |  |
//! |   let value = 3;     | » 17 ==>  17 [x] |   let value = 3 + 1; |##|  a block: `»`, its band,
//! |   value * 2          |   18 ==== 18     |   value * 2          |  |  its check
//! +----------------------+------------------+----------------------+--+
//!   left editor           strip: numbers     right editor           marks
//! ```

use std::cell::Cell;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use telaio_editor::state::syntax::Syntax;
use telaio_editor::{Decoration, EditorEvent, EditorState, EditorView, Language};
use telaio_text::{Buffer, EditKind};
use telaio_ui::components::{CheckState, IconButton, TriCheckbox};
use telaio_ui::{Palette, PaletteExt};

use crate::state::{self, Block, BlockKind};

/// Width of the strip between the two sides, which holds the line numbers of both (ted #151).
const STRIP_WIDTH: f32 = 132.0;
/// Where the strip's parts are, from its left edge: the `»` of a block, the right edge of the
/// left numbers, the band between the two sides, the right edge of the right numbers and the
/// check of a block.
const REVERT_LEFT: f32 = 0.0;
const LEFT_NUMBERS_RIGHT: f32 = 50.0;
const BAND_LEFT: f32 = 58.0;
const BAND_RIGHT: f32 = 74.0;
const RIGHT_NUMBERS_RIGHT: f32 = 106.0;
const CHECK_LEFT: f32 = 112.0;
/// Side of a block's check.
const CHECK_SIZE: f32 = 14.0;
/// The size of the line numbers.
const NUMBER_SIZE: f32 = 11.5;
/// Width of the column of change marks at the right.
const MARKS_WIDTH: f32 = 12.0;
/// Height of the row that names the two sides.
const HEADER_HEIGHT: f32 = 28.0;
/// Side of a block's button in the strip.
const STRIP_BUTTON: f32 = 18.0;
/// The least height of a mark in the column of marks.
const MIN_MARK: f32 = 3.0;
/// The least share of the width a side keeps when the strip is dragged.
const MIN_SPLIT: f32 = 0.15;
/// How strong the tint of a block is, the same in both editors, the strip's numbers and its band
/// (ted #158): of any block, of the current one, of a changed word, and of the line that marks a
/// side with no lines.
const LINE_ALPHA: f32 = 0.12;
const CURRENT_ALPHA: f32 = 0.20;
const WORD_ALPHA: f32 = 0.30;
const EMPTY_ALPHA: f32 = 0.70;
/// The bar that marks the current block on the inner edge of each side.
const CURRENT_BAR: f32 = 2.0;
/// How far from the top of the editor a block lands when it becomes the current one, as a share
/// of the editor's height.
const LAND_SHARE: f32 = 0.3;

/// The right side's text and what the app knows of its file.
pub struct WorkSide {
    pub buffer: Buffer,
    /// Whether the file starts with a byte order mark, kept when it is saved.
    pub bom: bool,
    /// Whether the right side cannot be edited (a file that is not valid UTF-8, a deleted one).
    pub read_only: bool,
    /// The file, for the app to save the editor.
    pub path: Option<PathBuf>,
    /// The file's modified time when it was read, to tell a new read from the same one.
    pub modified: Option<SystemTime>,
}

/// The name of a side over its editor: an icon, a title and a muted detail.
#[derive(Clone)]
pub struct SideLabel {
    pub icon: IconName,
    pub title: SharedString,
    pub detail: SharedString,
}

/// Every text the comparer shows, from the app, which knows what each side is.
#[derive(Clone)]
pub struct CompareLabels {
    pub left: SideLabel,
    /// The right side; its `detail` shows while it can be edited and has no unsaved changes.
    pub right: SideLabel,
    /// The right side's detail while it has unsaved changes.
    pub right_unsaved: SharedString,
    /// The right side's detail while it cannot be edited.
    pub right_read_only: SharedString,
    /// The tooltip of a block's `»`.
    pub revert: SharedString,
}

/// What the comparer tells the app.
#[derive(Debug, Clone, PartialEq)]
pub enum CompareEvent {
    /// New blocks for the current texts. The current block stays in range.
    BlocksChanged,
    /// The user made another block the current one: with a click on the marks or on a `»`.
    CurrentChanged(usize),
    /// A block of the right side was put back as on the left, as one edit that can be undone.
    /// `clean` says whether the right side had no unsaved changes before: the app saves it then,
    /// so the file follows.
    Reverted { clean: bool },
    /// The check of `block` was clicked: the app chooses it for the next commit, or not, and
    /// gives the checks back with [`CompareView::set_checks`] (ted #151).
    CheckToggled { block: usize, checked: bool },
    /// The strip was moved to share the width as `split` (the left side's share), for the app to
    /// remember with [`CompareView::set_split`].
    SplitChanged(f32),
}

/// The side by side comparer. Create it with [`CompareView::new`], keep it, and render it as a
/// child; feed it new texts with [`CompareView::refresh`].
pub struct CompareView {
    left: Entity<EditorView>,
    right: Entity<EditorView>,
    labels: CompareLabels,
    /// The left side's text.
    base: Arc<str>,
    /// The blocks for the current texts, and their keys ([`state::block_key`]).
    blocks: Arc<Vec<Block>>,
    keys: Arc<Vec<u64>>,
    /// Whether each block is checked, from the app; `None` shows no checks.
    checks: Option<Vec<bool>>,
    /// The block the app's navigation is on, and whether to scroll to it on the next render.
    current: usize,
    scroll_pending: bool,
    generation: u64,
    task: Option<Task<()>>,
    /// The scroll of each side when it was last seen or set, to tell which one the user moved.
    seen: (f64, f64),
    /// The share of the sides' width the left one takes, moved by dragging the strip.
    split: f32,
    split_drag: bool,
    /// The blocks and the current one the editors' line backgrounds were painted for.
    lines_painted: Option<(usize, usize)>,
    /// Whether the pointer is over the strip, for its grip.
    strip_hovered: bool,
    /// The row of the two sides, the strip and the marks in the last frame.
    row_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The strip's height and the marks' bounds in the last frame.
    strip_height: Rc<Cell<f32>>,
    marks_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<CompareEvent> for CompareView {}

impl CompareView {
    /// A comparer of `base` (left, read only) and `work` (right; `None` shows an empty read only
    /// side, as for a deleted file), both colored as `language` up to `max_bytes`.
    /// `make_editor` builds each side's editor from its state, for the app to give them its
    /// menu and display settings (`EditorView::new` will do); the comparer then turns off the
    /// minimap, folding and wrapping, which would move one side's lines away from the other's.
    pub fn new(
        base: String,
        work: Option<WorkSide>,
        language: Language,
        max_bytes: usize,
        labels: CompareLabels,
        make_editor: impl Fn(EditorState, &mut Context<EditorView>) -> EditorView,
        cx: &mut Context<Self>,
    ) -> Self {
        let side = |mut state: EditorState, cx: &mut Context<Self>| {
            state.syntax = Syntax::new(language, max_bytes);
            state.wrap_override = Some(false);
            state.set_wrap(false);
            cx.new(|cx| {
                let mut editor = make_editor(state, cx);
                let mut display = editor.display(cx);
                // The numbers of both sides are in the strip.
                display.line_numbers = false;
                display.minimap = false;
                display.folding = false;
                display.word_wrap = false;
                editor.set_display(display, cx);
                editor
            })
        };
        let mut left_state = EditorState::new(Buffer::from_text(&base));
        left_state.read_only = true;
        let left = side(left_state, cx);
        let right_state = match work {
            Some(work) => {
                let mut state = EditorState::new(work.buffer);
                state.bom = work.bom;
                state.read_only = work.read_only;
                state.path = work.path;
                state.disk_modified = work.modified;
                state
            }
            None => {
                let mut state = EditorState::new(Buffer::default());
                state.read_only = true;
                state
            }
        };
        let right = side(right_state, cx);
        let subscriptions = vec![
            cx.subscribe(&right, |view, _, event: &EditorEvent, cx| {
                if matches!(event, EditorEvent::Changed) {
                    view.recompute(cx);
                    cx.notify();
                }
            }),
            cx.observe(&left, |view, _, cx| view.sync_scroll(false, cx)),
            cx.observe(&right, |view, _, cx| view.sync_scroll(true, cx)),
        ];
        let mut view = CompareView {
            left,
            right,
            labels,
            base: base.into(),
            blocks: Arc::default(),
            keys: Arc::default(),
            checks: None,
            current: 0,
            scroll_pending: false,
            generation: 0,
            task: None,
            seen: (0.0, 0.0),
            split: 0.5,
            split_drag: false,
            lines_painted: None,
            strip_hovered: false,
            row_bounds: Rc::default(),
            strip_height: Rc::new(Cell::new(0.0)),
            marks_bounds: Rc::default(),
            _subscriptions: subscriptions,
        };
        view.recompute(cx);
        view
    }

    /// The left editor (read only).
    pub fn left(&self) -> &Entity<EditorView> {
        &self.left
    }

    /// The right editor, for the app to save it or to ask about unsaved changes.
    pub fn right(&self) -> &Entity<EditorView> {
        &self.right
    }

    /// The blocks for the current texts.
    pub fn blocks(&self) -> &Arc<Vec<Block>> {
        &self.blocks
    }

    /// The keys of the blocks, in the same order ([`state::block_key`]).
    pub fn keys(&self) -> &Arc<Vec<u64>> {
        &self.keys
    }

    /// Shows a check per block, checked where `checks` says (one per block, as [`Self::blocks`]),
    /// or none with `None`.
    pub fn set_checks(&mut self, checks: Option<Vec<bool>>, cx: &mut Context<Self>) {
        if self.checks != checks {
            self.checks = checks;
            cx.notify();
        }
    }

    /// The checks of the blocks, when shown.
    pub fn checks(&self) -> Option<&[bool]> {
        self.checks.as_deref()
    }

    /// The left side's share of the width.
    pub fn split(&self) -> f32 {
        self.split
    }

    /// Shares the width as `split` (the left side's share), as the app remembered it.
    pub fn set_split(&mut self, split: f32, cx: &mut Context<Self>) {
        self.split = split.clamp(MIN_SPLIT, 1.0 - MIN_SPLIT);
        cx.notify();
    }

    /// The current block.
    pub fn current(&self) -> usize {
        self.current
    }

    /// Makes `block` the current one and scrolls to it on the next render.
    pub fn set_current(&mut self, block: usize, cx: &mut Context<Self>) {
        self.current = block;
        self.scroll_pending = true;
        cx.notify();
    }

    /// Takes a new read: the left text, and the right one when the right side has no unsaved
    /// changes and `work.modified` differs from what it shows. Recomputes the blocks always: the
    /// app may also have reloaded the right editor, which sends no change event.
    pub fn refresh(&mut self, base: String, work: Option<WorkSide>, cx: &mut Context<Self>) {
        if *self.base != *base {
            self.left
                .update(cx, |editor, cx| editor.set_text(&base, cx));
            self.base = base.into();
        }
        if let Some(work) = work {
            self.right.update(cx, |editor, cx| {
                if editor.state.has_unsaved() || editor.state.disk_modified == work.modified {
                    return;
                }
                editor.state.reload(work.buffer, work.modified);
                cx.notify();
            });
        }
        self.recompute(cx);
    }

    /// Puts `block` back in the right side as it is on the left, as one edit that can be undone.
    /// Only the block's lines are replaced, so the view stays where it is. Emits
    /// [`CompareEvent::Reverted`]. Does nothing when the right side cannot be edited.
    pub fn revert(&mut self, block: usize, cx: &mut Context<Self>) {
        let Some(block) = self.blocks.get(block).cloned() else {
            return;
        };
        let (clean, text) = {
            let editor = self.right.read(cx);
            if editor.state.read_only {
                return;
            }
            (!editor.state.has_unsaved(), editor.text())
        };
        let (range, lines) = state::revert_edit(&self.base, &text, &block);
        self.right.update(cx, |editor, cx| {
            editor.state.replace(range, &lines, EditKind::Other);
            cx.notify();
        });
        self.recompute(cx);
        cx.emit(CompareEvent::Reverted { clean });
        cx.notify();
    }

    /// Computes the blocks and the changed words of the current texts in the background, then
    /// paints them on both editors. A result for older texts is dropped.
    fn recompute(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        let base = self.base.clone();
        let right = self.right.read(cx).text();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let blocks = state::blocks(&base, &right);
                    let words = state::changed_words(&base, &right, &blocks);
                    let keys = state::block_keys(&base, &right, &blocks);
                    (blocks, words, keys)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.generation != generation {
                    return;
                }
                let (blocks, (left_words, right_words), keys) = result;
                view.paint_words(left_words, right_words, cx);
                view.current = view.current.min(blocks.len().saturating_sub(1));
                // Checks of the old blocks would land on the wrong ones: the app sends new ones.
                if view
                    .checks
                    .as_ref()
                    .is_some_and(|checks| checks.len() != blocks.len())
                {
                    view.checks = Some(vec![false; blocks.len()]);
                }
                view.blocks = Arc::new(blocks);
                view.keys = Arc::new(keys);
                cx.emit(CompareEvent::BlocksChanged);
                cx.notify();
            });
        }));
    }

    /// Sets the changed words of both editors, in the tint of a modified block.
    fn paint_words(
        &self,
        left_words: Vec<Range<usize>>,
        right_words: Vec<Range<usize>>,
        cx: &mut Context<Self>,
    ) {
        let palette = cx.palette();
        let words = |ranges: Vec<Range<usize>>| -> Vec<Decoration> {
            ranges
                .into_iter()
                .map(|range| Decoration {
                    range,
                    color: None,
                    background: Some(palette.info.opacity(WORD_ALPHA)),
                    wavy_underline: None,
                })
                .collect()
        };
        self.left.update(cx, |editor, cx| {
            editor.set_decorations(words(left_words), cx)
        });
        self.right.update(cx, |editor, cx| {
            editor.set_decorations(words(right_words), cx)
        });
    }

    /// Sets the line backgrounds of both editors when the blocks or the current one changed since
    /// the last time: the current block is tinted stronger, as in the strip.
    fn paint_lines(&mut self, cx: &mut Context<Self>) {
        let key = (Arc::as_ptr(&self.blocks) as usize, self.current);
        if self.lines_painted == Some(key) {
            return;
        }
        self.lines_painted = Some(key);
        let palette = cx.palette();
        let (blocks, current) = (self.blocks.clone(), self.current);
        let backgrounds = |right: bool| -> Vec<(Range<usize>, Hsla)> {
            blocks
                .iter()
                .enumerate()
                .map(|(index, block)| {
                    let lines = if right { &block.right } else { &block.left };
                    let alpha = if index == current {
                        CURRENT_ALPHA
                    } else {
                        LINE_ALPHA
                    };
                    (
                        lines.clone(),
                        kind_color(block.kind(), &palette).opacity(alpha),
                    )
                })
                .filter(|(lines, _)| !lines.is_empty())
                .collect()
        };
        let (left_lines, right_lines) = (backgrounds(false), backgrounds(true));
        self.left
            .update(cx, |editor, cx| editor.set_line_backgrounds(left_lines, cx));
        self.right.update(cx, |editor, cx| {
            editor.set_line_backgrounds(right_lines, cx)
        });
    }

    /// After one side notified (`from_right` says which), moves the other to the level line when
    /// it scrolled, and paints the strip again. The editors also notify for the cursor: then
    /// nothing moved and nothing happens.
    fn sync_scroll(&mut self, from_right: bool, cx: &mut Context<Self>) {
        let left_y = self.left.read(cx).state.scroll_y;
        let right_y = self.right.read(cx).state.scroll_y;
        let moved_left = left_y != self.seen.0;
        let moved_right = right_y != self.seen.1;
        if !moved_left && !moved_right {
            return;
        }
        let (source, target) = match from_right {
            true => (&self.right, &self.left),
            false => (&self.left, &self.right),
        };
        if (from_right && moved_right) || (!from_right && moved_left) {
            let line_height = f64::from(source.read(cx).state.viewport.line_height).max(1.0);
            let source_y = source.read(cx).state.scroll_y;
            let level = state::map_line(&self.blocks, source_y / line_height, from_right);
            target.update(cx, |editor, cx| {
                let max = editor.state.max_scroll_y();
                let y = (level * line_height).clamp(0.0, max.max(0.0));
                if (editor.state.scroll_y - y).abs() > 0.5 {
                    editor.state.scroll_y = y;
                    cx.notify();
                }
            });
        }
        self.seen = (
            self.left.read(cx).state.scroll_y,
            self.right.read(cx).state.scroll_y,
        );
        cx.notify();
    }

    /// Scrolls the right side so the current block sits near the top, and the left with it.
    /// Scrolls to the current block. `false` when the editors are not laid out yet (a comparer
    /// built in this frame, ted #197): their height is unknown, so the scroll would stay at 0.
    fn show_current(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(lines) = self
            .blocks
            .get(self.current)
            .map(|block| block.right.clone())
        else {
            return true;
        };
        if self.right.read(cx).state.viewport.height <= 0.0 {
            return false;
        }
        self.right.update(cx, |editor, cx| {
            let state = &mut editor.state;
            let line_height = f64::from(state.viewport.line_height).max(1.0);
            let above = f64::from(state.viewport.height * LAND_SHARE);
            let max = state.max_scroll_y().max(0.0);
            state.scroll_y = (lines.start as f64 * line_height - above).clamp(0.0, max);
            cx.notify();
        });
        self.sync_scroll(true, cx);
        true
    }

    /// Each block's top and bottom on the left and on the right, relative to the editors' top.
    fn geometry(&self, cx: &App) -> Vec<BlockShape> {
        let span = |editor: &EditorView, lines: &Range<usize>| {
            let state = &editor.state;
            let top = state.line_top(lines.start);
            (top, top + state.viewport.line_height * lines.len() as f32)
        };
        let (left, right) = (self.left.read(cx), self.right.read(cx));
        self.blocks
            .iter()
            .map(|block| BlockShape {
                kind: block.kind(),
                left: span(left, &block.left),
                right: span(right, &block.right),
            })
            .collect()
    }

    /// Moves the strip to `x`, keeping each side at least [`MIN_SPLIT`] of the width.
    fn drag_split(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(bounds) = self.row_bounds.get() else {
            return;
        };
        let sides = f32::from(bounds.size.width) - STRIP_WIDTH - MARKS_WIDTH;
        if sides <= 0.0 {
            return;
        }
        let left = f32::from(x - bounds.left()) - STRIP_WIDTH / 2.0;
        self.split = (left / sides).clamp(MIN_SPLIT, 1.0 - MIN_SPLIT);
        cx.notify();
    }

    /// Ends a drag of the strip; with `reset`, shares the width in halves again.
    fn end_drag(&mut self, reset: bool, cx: &mut Context<Self>) {
        self.split_drag = false;
        if reset {
            self.split = 0.5;
        }
        cx.emit(CompareEvent::SplitChanged(self.split));
        cx.notify();
    }

    /// The line numbers of a side on screen, with the top of each row relative to the editors'
    /// top.
    fn visible_numbers(&self, right: bool, height: f32, cx: &App) -> Vec<(usize, f32)> {
        let editor = if right { &self.right } else { &self.left };
        let state = &editor.read(cx).state;
        let line_height = state.viewport.line_height.max(1.0);
        let count = state.buffer.line_count();
        let first = (state.scroll_y as f32 / line_height).floor().max(0.0) as usize;
        let mut numbers = Vec::new();
        for line in first.saturating_sub(1)..count {
            let top = state.line_top(line);
            if top > height {
                break;
            }
            if top + line_height >= 0.0 {
                numbers.push((line, top));
            }
        }
        numbers
    }

    /// The strip: the shapes and each block's `»`. Dragging it moves it; a double click shares
    /// the width in halves again.
    fn render_strip(
        &self,
        shapes: &[BlockShape],
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = self.current;
        let height = self.strip_height.clone();
        let painted = shapes.to_vec();
        let paint_palette = palette.clone();
        let painter = canvas(
            move |bounds, _, _| height.set(f32::from(bounds.size.height)),
            move |bounds, _, window, _| {
                paint_strip(bounds, &painted, current, &paint_palette, window)
            },
        )
        .absolute()
        .inset_0();
        let visible = self.strip_height.get();
        let line_height = self.right.read(cx).state.viewport.line_height.max(1.0);
        let mono = cx.theme().mono_font_family.clone();
        let number = |line: usize, top: f32, right_edge: f32, color: Hsla| {
            div()
                .absolute()
                .top(px(top))
                .left(px(right_edge - 40.0))
                .w(px(40.0))
                .h(px(line_height))
                .flex()
                .items_center()
                .justify_end()
                .text_size(px(NUMBER_SIZE))
                .text_color(color)
                .child((line + 1).to_string())
        };
        let mut numbers = Vec::new();
        for (right, edge) in [(false, LEFT_NUMBERS_RIGHT), (true, RIGHT_NUMBERS_RIGHT)] {
            for (line, top) in self.visible_numbers(right, visible, cx) {
                numbers.push(number(line, top, edge, palette.fg_subtle));
            }
        }
        let mut buttons = Vec::new();
        // A right side that cannot be edited (a commit's file, ted #197) takes no `»`.
        let revertible = !self.right.read(cx).state.read_only;
        for (index, shape) in shapes.iter().enumerate().filter(|_| revertible) {
            let top = shape.left.0 + (line_height - STRIP_BUTTON) / 2.0;
            if top + STRIP_BUTTON < 0.0 || top > visible {
                continue;
            }
            let revert = IconButton::new(("compare-revert", index), IconName::ChevronsRight)
                .box_size(STRIP_BUTTON)
                .icon_size(13.0)
                .tooltip(self.labels.revert.clone())
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.current = index;
                    cx.emit(CompareEvent::CurrentChanged(index));
                    view.revert(index, cx);
                }));
            buttons.push(
                div()
                    .absolute()
                    .top(px(top))
                    .left(px(REVERT_LEFT))
                    // A press on the button is not a drag of the strip.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(revert),
            );
        }
        // The check of each block, on the first line of its right side (a removal: where its
        // lines were).
        let mut checks = Vec::new();
        if let Some(checked) = &self.checks {
            for (index, shape) in shapes.iter().enumerate() {
                let top = shape.right.0
                    + if shape.right.1 - shape.right.0 < 2.0 {
                        -CHECK_SIZE / 2.0
                    } else {
                        (line_height - CHECK_SIZE) / 2.0
                    };
                if top + CHECK_SIZE < 0.0 || top > visible {
                    continue;
                }
                let on = checked.get(index).copied().unwrap_or(false);
                let state = if on {
                    CheckState::Checked
                } else {
                    CheckState::Unchecked
                };
                checks.push(
                    div()
                        .absolute()
                        .top(px(top))
                        .left(px(CHECK_LEFT))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(TriCheckbox::new(("compare-check", index), state).on_click(
                            cx.listener(move |_, _, _, cx| {
                                cx.emit(CompareEvent::CheckToggled {
                                    block: index,
                                    checked: !on,
                                });
                            }),
                        )),
                );
            }
        }
        // The grip at the bottom, a hint that the strip can be dragged: the pill of the resize
        // handles of gpui-kit (Postino's splitters), growing as the strip is hovered and dragged
        // (ted #161).
        let grip = render_grip(self.split_drag, self.strip_hovered, window, cx);
        div()
            .id("compare-strip")
            .relative()
            .flex_none()
            .w(px(STRIP_WIDTH))
            .h_full()
            .overflow_hidden()
            .cursor(CursorStyle::ResizeLeftRight)
            .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
                if view.strip_hovered != *hovered {
                    view.strip_hovered = *hovered;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, _, cx| {
                    if event.click_count >= 2 {
                        view.end_drag(true, cx);
                    } else {
                        view.split_drag = true;
                        cx.notify();
                    }
                }),
            )
            .bg(palette.surface)
            .border_l_1()
            .border_r_1()
            .border_color(palette.border)
            .font_family(mono)
            .child(painter)
            .children(numbers)
            .children(buttons)
            .children(checks)
            .child(grip)
            .into_any_element()
    }

    /// The column of marks: one per block, at its place in the whole right side. A click makes
    /// the block under it, or the nearest one, the current one.
    fn render_marks(&self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let line_count = self.right.read(cx).state.buffer.line_count();
        let count = line_count.max(1) as f32;
        let (marks, current) = (self.blocks.clone(), self.current);
        let paint_palette = palette.clone();
        let cell = self.marks_bounds.clone();
        let painter = canvas(
            move |bounds, _, _| cell.set(Some(bounds)),
            move |bounds, _, window, _| {
                let height = f32::from(bounds.size.height);
                for (index, block) in marks.iter().enumerate() {
                    let top = block.right.start as f32 / count * height;
                    let tall = (block.right.len().max(1) as f32 / count * height).max(MIN_MARK);
                    let inset = if index == current { 1.0 } else { 3.0 };
                    window.paint_quad(fill(
                        Bounds::new(
                            point(bounds.left() + px(inset), bounds.top() + px(top)),
                            size(bounds.size.width - px(inset * 2.0), px(tall)),
                        ),
                        kind_color(block.kind(), &paint_palette),
                    ));
                }
            },
        )
        .size_full();
        div()
            .id("compare-marks")
            .flex_none()
            .w(px(MARKS_WIDTH))
            .h_full()
            .border_l_1()
            .border_color(palette.border)
            .cursor_pointer()
            .child(painter)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                    let Some(bounds) = view.marks_bounds.get() else {
                        return;
                    };
                    let height = f32::from(bounds.size.height).max(1.0);
                    let fraction = f32::from(event.position.y - bounds.top()) / height;
                    let line = (fraction.clamp(0.0, 1.0) * count) as usize;
                    let nearest = view
                        .blocks
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, block)| block.right.start.abs_diff(line))
                        .map(|(index, _)| index);
                    if let Some(index) = nearest {
                        view.set_current(index, cx);
                        cx.emit(CompareEvent::CurrentChanged(index));
                    }
                }),
            )
            .into_any_element()
    }
}

impl Render for CompareView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.scroll_pending) && !self.show_current(cx) {
            // Once the editors have their size.
            self.scroll_pending = true;
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        self.paint_lines(cx);
        let palette = cx.palette();
        let shapes = self.geometry(cx);
        let right_detail = {
            let state = &self.right.read(cx).state;
            match (state.read_only, state.has_unsaved()) {
                (true, _) => self.labels.right_read_only.clone(),
                (false, true) => self.labels.right_unsaved.clone(),
                (false, false) => self.labels.right.detail.clone(),
            }
        };
        // The sides share the row's width less the strip and the marks by flex ratios, laid out in
        // the same frame the row changes width (ted #157): a width taken from the last frame's
        // row lagged a frame, or more when nothing else repainted, when the row narrowed.
        let split = self.split;
        let share = move |cell: Div, left: bool| {
            cell.flex_basis(px(0.0))
                .flex_grow(if left { split } else { 1.0 - split })
                .flex_shrink_1()
        };
        let side_name = |label: &SideLabel, detail: SharedString, left: bool| {
            share(h_flex(), left)
                .min_w_0()
                .gap_2()
                .px_3()
                .items_center()
                .child(
                    Icon::new(label.icon)
                        .size(px(13.0))
                        .text_color(palette.fg_muted),
                )
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::MEDIUM)
                        .child(label.title.clone()),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(11.5))
                        .text_color(palette.fg_muted)
                        .child(detail),
                )
        };
        let header = h_flex()
            .flex_none()
            .h(px(HEADER_HEIGHT))
            .items_center()
            .border_b_1()
            .border_color(palette.border)
            .bg(palette.surface)
            .text_size(px(12.0))
            .child(side_name(
                &self.labels.left,
                self.labels.left.detail.clone(),
                true,
            ))
            .child(div().flex_none().w(px(STRIP_WIDTH)))
            .child(side_name(&self.labels.right, right_detail, false))
            .child(div().flex_none().w(px(MARKS_WIDTH)));

        let strip = self.render_strip(&shapes, &palette, window, cx);
        let marks = self.render_marks(&palette, cx);
        let cell = self.row_bounds.clone();
        let measure = canvas(move |bounds, _, _| cell.set(Some(bounds)), |_, _, _, _| {})
            .absolute()
            .inset_0();
        // While the strip is dragged, a layer over the row follows the pointer and ends the drag.
        // The second press of a double click lands on it too.
        let drag = self.split_drag.then(|| {
            div()
                .id("compare-split-drag")
                .absolute()
                .inset_0()
                .occlude()
                .cursor(CursorStyle::ResizeLeftRight)
                .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, cx| {
                    view.drag_split(event.position.x, cx)
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|view, event: &MouseDownEvent, _, cx| {
                        if event.click_count >= 2 {
                            view.end_drag(true, cx);
                        }
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|view, _: &MouseUpEvent, _, cx| view.end_drag(false, cx)),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|view, _: &MouseUpEvent, _, cx| view.end_drag(false, cx)),
                )
        });
        v_flex().size_full().min_h_0().child(header).child(
            h_flex()
                .relative()
                .flex_1()
                .min_h_0()
                .child(measure)
                .child(
                    share(div(), true)
                        .min_w_0()
                        .h_full()
                        .relative()
                        // The marks of blocks scrolled out of sight must not paint over the
                        // header and the tabs (ted #191).
                        .overflow_hidden()
                        .child(self.left.clone())
                        .children(empty_marks(&shapes, false, &palette)),
                )
                .child(strip)
                .child(
                    share(div(), false)
                        .min_w_0()
                        .h_full()
                        .relative()
                        // The marks of blocks scrolled out of sight must not paint over the
                        // header and the tabs (ted #191).
                        .overflow_hidden()
                        .child(self.right.clone())
                        .children(empty_marks(&shapes, true, &palette)),
                )
                .child(marks)
                .children(drag),
        )
    }
}

/// The 2 px lines over a side's editor where a block has no lines on that side (an addition on
/// the left, a removal on the right), at the height the strip draws them (ted #158).
fn empty_marks(shapes: &[BlockShape], right: bool, palette: &Palette) -> Vec<Div> {
    shapes
        .iter()
        .filter_map(|shape| {
            let (top, bottom) = if right { shape.right } else { shape.left };
            (bottom - top < 1.0).then(|| {
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(top - 1.0))
                    .h(px(2.0))
                    .bg(kind_color(shape.kind, palette).opacity(EMPTY_ALPHA))
            })
        })
        .collect()
}

/// How long the grip's pill is and how solid: at rest, hovered and dragged, as the resize
/// handles of gpui-kit.
fn grip_look(dragging: bool, hovered: bool) -> (f32, f32) {
    match (dragging, hovered) {
        (true, _) => (44.0, 0.9),
        (false, true) => (20.0, 0.5),
        (false, false) => (14.0, 0.3),
    }
}

/// The pill at the bottom of the strip, centered, animated with the theme's motion.
fn render_grip(dragging: bool, hovered: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    const THICKNESS: f32 = 3.0;
    let (target_length, target_opacity) = grip_look(dragging, hovered);
    let motion = cx.theme().motion_tokens();
    let policy = base::Transition::new(motion.duration_fast).easing(motion.easing_move.clone());
    let length = base::transition(
        "compare-grip-length",
        px(target_length),
        policy.clone(),
        window,
        cx,
    );
    let opacity = base::transition("compare-grip-opacity", target_opacity, policy, window, cx)
        .clamp(0.0, 1.0);
    div()
        .absolute()
        .bottom(px(8.0))
        .left(px((STRIP_WIDTH - THICKNESS) / 2.0))
        .w(px(THICKNESS))
        .h(length)
        .rounded(cx.theme().radius_full())
        .bg(cx.theme().muted_foreground)
        .opacity(opacity)
        .into_any_element()
}

/// Where a block is drawn in the strip.
#[derive(Debug, Clone, Copy)]
struct BlockShape {
    kind: BlockKind,
    left: (f32, f32),
    right: (f32, f32),
}

/// The color of a block: blue when modified, green when added, red when removed.
fn kind_color(kind: BlockKind, palette: &Palette) -> Hsla {
    match kind {
        BlockKind::Modified => palette.info,
        BlockKind::Added => palette.success,
        BlockKind::Removed => palette.danger,
    }
}

/// The strip's shapes: per block, a band from its lines on the left to its lines on the right
/// with curved edges, in the tint of its lines (ted #158), and a 2 px line on a side with no
/// lines. The current block is stronger and has a bar on each edge.
fn paint_strip(
    bounds: Bounds<Pixels>,
    shapes: &[BlockShape],
    current: usize,
    palette: &Palette,
    window: &mut Window,
) {
    let (x0, x1) = (
        bounds.left() + px(BAND_LEFT),
        bounds.left() + px(BAND_RIGHT),
    );
    let mid = (x0 + x1) / 2.0;
    let y = |offset: f32| bounds.top() + px(offset);
    for (index, shape) in shapes.iter().enumerate() {
        let color = kind_color(shape.kind, palette);
        let strong = index == current;
        let tint = color.opacity(if strong { CURRENT_ALPHA } else { LINE_ALPHA });
        // The lines' tint goes on under the numbers, up to the band, and the band takes the same
        // one with no outline: the lines read as crossing from one side to the other.
        for ((top, bottom), from, to) in [
            (shape.left, bounds.left(), x0),
            (shape.right, x1, bounds.right()),
        ] {
            if bottom - top >= 1.0 {
                window.paint_quad(fill(
                    Bounds::from_corners(point(from, y(top)), point(to, y(bottom))),
                    tint,
                ));
            } else {
                // A side with no lines: a 2 px line where they would go, as in its editor.
                window.paint_quad(fill(
                    Bounds::from_corners(point(from, y(top - 1.0)), point(to, y(top + 1.0))),
                    color.opacity(EMPTY_ALPHA),
                ));
            }
        }
        // The current block: a bar on each edge of the strip, by the editors.
        if strong {
            for ((top, bottom), from) in [
                (shape.left, bounds.left()),
                (shape.right, bounds.right() - px(CURRENT_BAR)),
            ] {
                if bottom - top >= 1.0 {
                    window.paint_quad(fill(
                        Bounds::new(point(from, y(top)), size(px(CURRENT_BAR), px(bottom - top))),
                        color,
                    ));
                }
            }
        }
        let widen = |(top, bottom): (f32, f32)| match bottom - top < 2.0 {
            true => (top - 1.0, top + 1.0),
            false => (top, bottom),
        };
        let (lt, lb) = widen(shape.left);
        let (rt, rb) = widen(shape.right);
        if lb.max(rb) < 0.0 || lt.min(rt) > f32::from(bounds.size.height) {
            continue;
        }
        let mut band = PathBuilder::fill();
        band.move_to(point(x0, y(lt)));
        band.cubic_bezier_to(point(x1, y(rt)), point(mid, y(lt)), point(mid, y(rt)));
        band.line_to(point(x1, y(rb)));
        band.cubic_bezier_to(point(x0, y(lb)), point(mid, y(rb)), point(mid, y(lb)));
        band.close();
        if let Ok(path) = band.build() {
            window.paint_path(path, tint);
        }
    }
}
