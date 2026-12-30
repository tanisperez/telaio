//! The editor: [`EditorView`], the entity that owns an [`EditorState`] and takes the keyboard, and
//! [`EditorElement`], the editor's own gpui element that paints it.
//!
//! The element lays out and paints only the visible lines. Each one is shaped through gpui's text
//! system, whose line layout cache reuses the previous frame's shapes, so scrolling within the
//! same lines costs a hash per line. Lines longer than [`LONG_LINE`] bytes are shaped only around
//! the visible columns, assuming the editor font is monospaced, so a one line 1 MB JSON costs the
//! same as a short line.
//!
//! The cursor blinks only when the app asks for it ([`EditorDisplay::cursor_blink`], ted #195),
//! while the editor has the focus in the active window, and stops, visible, after
//! [`BLINK_STOP_AFTER`] without a change: an idle window repaints nothing.
//!
//! Text comes in through gpui's input handler ([`EntityInputHandler`]), so typing, dead keys and
//! input methods (with their marked text) work as in any native field; editing keys (Enter, Tab,
//! Backspace, the clipboard, undo) are actions bound in the `Editor` key context.

use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme;
use gpui_kit::component::input::InputState;
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use std::ops::Range;
use std::rc::Rc;

use telaio_text::{EditKind, Position, SearchQuery, Selection};

use super::change_panel::ChangePanel;
use super::completion::{CompletionMenu, CompletionProvider, CompletionTrigger, ShowCompletion};
use super::language::LanguageServices;
use crate::metrics::{
    EDITOR_GUTTER_ICON_SIZE, EDITOR_GUTTER_ICONS, EDITOR_GUTTER_PADDING, EDITOR_GUTTER_RIGHT,
    EDITOR_SCROLLBAR_WIDTH, EDITOR_TEXT_PADDING,
};
use crate::state::editor::{
    EditorState, Movement, PADDING_TOP, Viewport, column_for_expanded, expand_tabs, expanded_index,
    next_occurrence,
};
use crate::state::find::{Find, STEP};
use crate::state::fold::{MAX_CLOSER_LEN, markdown_blocks};
use crate::state::guides::{GUIDE_LOOKAROUND, guides, line_indent};
use crate::state::gutter::{GutterIcon, GutterIconKind, MarkKind};
use crate::state::minimap::{
    EditorMeasures, LINE_HEIGHT as MINIMAP_LINE, MAX_COLUMNS as MINIMAP_COLUMNS, MinimapLayout,
    line_blocks,
};
use crate::state::occurrences::{OccurrenceColor, Occurrences};
use crate::state::syntax::{ParseRequest, decorated_runs, with_link};
use crate::state::tags::tag_pair;
use crate::state::vim::{Vim, VimCommand};
use crate::state::wrap::wraps_by_default;
use crate::syntax_colors::SyntaxColors;
use telaio_syntax::Severity;
use telaio_ui::PaletteExt;
use telaio_ui::components::{EditActions, EditState, MenuEntries, MenuItem, edit_entries};

/// Lines longer than this, in bytes, are shaped only around the visible columns.
const LONG_LINE: usize = 2_000;
/// Columns shaped on each side of the visible ones on a long line.
const LONG_LINE_MARGIN: usize = 64;
/// Height of a find match mark on the scrollbar track, and of the rows the track is cut in.
const MATCH_MARK_HEIGHT: f32 = 3.0;
/// Smallest height of the scrollbar thumb, in pixels.
const MIN_THUMB: f32 = 24.0;
/// Largest share of its track the scrollbar thumb takes, so it can always move.
const MAX_THUMB_SHARE: f32 = 0.9;
/// Width of the text cursor, in pixels.
const CURSOR_WIDTH: f32 = 2.0;
/// Height of the underline cursor.
const UNDERLINE_CURSOR_HEIGHT: f32 = 2.0;
/// How long the blinking cursor stays on, and off: GTK's rhythm.
const BLINK_INTERVAL: std::time::Duration = std::time::Duration::from_millis(530);
/// The cursor stops blinking, visible, this long after the last change of the text or the cursor.
const BLINK_STOP_AFTER: std::time::Duration = std::time::Duration::from_secs(10);
/// The opacity of Vim's block cursor, so the character under it still reads.
const BLOCK_CURSOR_ALPHA: f32 = 0.55;
/// Opacity of the background of a run or stop icon of the gutter under the pointer.
const GUTTER_RUN_HOVER: f32 = 0.22;
/// The x of the git change marks from the left of the gutter.
const GIT_MARK_LEFT: f32 = 4.0;
/// The width of a git change mark (and the height of a deletion mark).
const GIT_MARK_WIDTH: f32 = 3.0;

actions!(
    editor,
    [
        /// Moves the cursor one character left.
        MoveLeft,
        /// Moves the cursor one character right.
        MoveRight,
        /// Moves the cursor to the start of the previous word.
        MoveWordLeft,
        /// Moves the cursor to the end of the next word.
        MoveWordRight,
        /// Moves the cursor one line up.
        MoveUp,
        /// Moves the cursor one line down.
        MoveDown,
        /// Moves the cursor to the start of its line.
        MoveToLineStart,
        /// Moves the cursor to the end of its line.
        MoveToLineEnd,
        /// Moves the cursor and the view one page up.
        PageUp,
        /// Moves the cursor and the view one page down.
        PageDown,
        /// Moves the cursor to the start of the document.
        MoveToDocumentStart,
        /// Moves the cursor to the end of the document.
        MoveToDocumentEnd,
        /// Extends the selection one character left.
        SelectLeft,
        /// Extends the selection one character right.
        SelectRight,
        /// Extends the selection to the start of the previous word.
        SelectWordLeft,
        /// Extends the selection to the end of the next word.
        SelectWordRight,
        /// Extends the selection one line up.
        SelectUp,
        /// Extends the selection one line down.
        SelectDown,
        /// Extends the selection to the start of the line.
        SelectToLineStart,
        /// Extends the selection to the end of the line.
        SelectToLineEnd,
        /// Extends the selection one page up.
        SelectPageUp,
        /// Extends the selection one page down.
        SelectPageDown,
        /// Extends the selection to the start of the document.
        SelectToDocumentStart,
        /// Extends the selection to the end of the document.
        SelectToDocumentEnd,
        /// Selects the whole document.
        SelectAll,
        /// Deletes the selection or the character before the cursor.
        Backspace,
        /// Deletes the selection or the character after the cursor.
        Delete,
        /// Deletes the selection or back to the start of the previous word.
        DeleteWordLeft,
        /// Deletes the selection or up to the end of the next word.
        DeleteWordRight,
        /// Deletes the selection or back to the start of the line.
        DeleteToLineStart,
        /// Breaks the line, keeping its indentation.
        Newline,
        /// Indents the selected lines, or inserts indentation.
        Indent,
        /// Removes one indentation level from the selected lines.
        Outdent,
        /// Copies the selection, or the whole line without one.
        Copy,
        /// Cuts the selection, or the whole line without one.
        Cut,
        /// Pastes the clipboard's text.
        Paste,
        /// Undoes the last change.
        Undo,
        /// Redoes the last undone change.
        Redo,
        /// Keeps only the primary cursor.
        CollapseCursors,
        /// Selects the word at the cursor, or adds the next occurrence of the selection.
        SelectNextOccurrence,
        /// Removes the last occurrence added.
        UnselectOccurrence,
        /// Duplicates the line, or the selection.
        DuplicateLine,
        /// Deletes the whole line.
        DeleteLine,
        /// Moves the line one line up.
        MoveLineUp,
        /// Moves the line one line down.
        MoveLineDown,
        /// Selects the whole line, or adds the next line to a selection of whole lines.
        SelectLine,
        /// Inserts a line below the cursor's and moves there.
        InsertLineBelow,
        /// Inserts a line above the cursor's and moves there.
        InsertLineAbove,
        /// Indents the whole line, wherever the cursor is.
        IndentLine,
        /// Removes one indentation level from the line.
        OutdentLine,
        /// Comments out the lines, or uncomments them.
        ToggleComment,
        /// Wraps long lines into rows, or stops wrapping them, in this document.
        ToggleWrap,
        /// Scrolls one line up, the cursor stays.
        ScrollLineUp,
        /// Scrolls one line down, the cursor stays.
        ScrollLineDown,
        /// Folds the block the cursor is in.
        FoldBlock,
        /// Unfolds the block on the cursor's line.
        UnfoldBlock,
        /// Folds every block of the first level ([`EditorState::fold_all`]).
        FoldAll,
        /// Unfolds every block.
        UnfoldAll,
    ]
);

/// How far below the pointer the hover tooltip starts.
const HOVER_OFFSET_Y: f32 = 20.0;
/// The decoration index that marks the Ctrl link in a painted segment's runs.
const LINK_RUN: usize = usize::MAX;
/// The same for the problems of the language.
const ERROR_RUN: usize = usize::MAX - 1;
const WARNING_RUN: usize = usize::MAX - 2;

/// Side of the chevron that folds a block, centered in the gutter's right padding.
const FOLD_ICON_SIZE: f32 = 12.0;
/// Space between the end of a folded line and its marker, and the marker's side padding.
const FOLD_MARKER_GAP: f32 = 6.0;
const FOLD_MARKER_PADDING: f32 = 5.0;
/// Markdown files bigger than this fold by indentation only, in bytes.
const MARKDOWN_BLOCKS_MAX: usize = 4 * 1024 * 1024;

/// Width of the minimap column, its left padding, and the narrowest editor that shows it.
const MINIMAP_WIDTH: f32 = 100.0;
const MINIMAP_PADDING: f32 = 6.0;
const MINIMAP_MIN_EDITOR_WIDTH: f32 = 480.0;
/// Height of a block in the minimap's 2 px lines, and how strong its color is.
const MINIMAP_BLOCK_HEIGHT: f32 = 1.5;
const MINIMAP_ALPHA: f32 = 0.6;
/// The most bytes the minimap's lines may span for one highlight query over all of them; past
/// it (very long lines) each line is queried on its own start.
const MINIMAP_MAX_RANGE: usize = 256 * 1024;

/// Alpha of the `warning` color behind the find bar's matches, and behind the selected one,
/// which also gets a 1 px `warning` outline so it is not lost when jumping with F3 (telaio#62).
const MATCH_ALPHA: f32 = 0.14;
const CURRENT_MATCH_ALPHA: f32 = 0.35;
/// Alpha of the occurrences' color behind each occurrence of the selected word, in the dark and
/// light modes (ted #133). Their border and marks take the color itself.
const OCCURRENCE_ALPHA_DARK: f32 = 0.35;
const OCCURRENCE_ALPHA_LIGHT: f32 = 0.24;
/// Corner radius of a find match's fill and outline.
const MATCH_RADIUS: f32 = 3.0;

/// The key context of the editor, for its bindings.
pub const KEY_CONTEXT: &str = "Editor";

/// Registers the editor's key bindings.
pub fn bind_keys(cx: &mut App) {
    let context = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("left", MoveLeft, context),
        KeyBinding::new("right", MoveRight, context),
        KeyBinding::new("up", MoveUp, context),
        KeyBinding::new("down", MoveDown, context),
        KeyBinding::new("home", MoveToLineStart, context),
        KeyBinding::new("end", MoveToLineEnd, context),
        KeyBinding::new("pageup", PageUp, context),
        KeyBinding::new("pagedown", PageDown, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("shift-up", SelectUp, context),
        KeyBinding::new("shift-down", SelectDown, context),
        KeyBinding::new("shift-home", SelectToLineStart, context),
        KeyBinding::new("shift-end", SelectToLineEnd, context),
        KeyBinding::new("shift-pageup", SelectPageUp, context),
        KeyBinding::new("shift-pagedown", SelectPageDown, context),
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("shift-backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("enter", Newline, context),
        KeyBinding::new("shift-enter", Newline, context),
        KeyBinding::new("tab", Indent, context),
        KeyBinding::new("shift-tab", Outdent, context),
        KeyBinding::new("escape", CollapseCursors, context),
        KeyBinding::new("alt-z", ToggleWrap, context),
    ]);
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-up", MoveToDocumentStart, context),
        KeyBinding::new("cmd-down", MoveToDocumentEnd, context),
        KeyBinding::new("cmd-left", MoveToLineStart, context),
        KeyBinding::new("cmd-right", MoveToLineEnd, context),
        KeyBinding::new("cmd-shift-up", SelectToDocumentStart, context),
        KeyBinding::new("cmd-shift-down", SelectToDocumentEnd, context),
        KeyBinding::new("cmd-shift-left", SelectToLineStart, context),
        KeyBinding::new("cmd-shift-right", SelectToLineEnd, context),
        KeyBinding::new("alt-left", MoveWordLeft, context),
        KeyBinding::new("alt-right", MoveWordRight, context),
        KeyBinding::new("alt-shift-left", SelectWordLeft, context),
        KeyBinding::new("alt-shift-right", SelectWordRight, context),
        KeyBinding::new("alt-backspace", DeleteWordLeft, context),
        KeyBinding::new("alt-delete", DeleteWordRight, context),
        KeyBinding::new("cmd-backspace", DeleteToLineStart, context),
        KeyBinding::new("cmd-l", SelectLine, context),
        KeyBinding::new("cmd-/", ToggleComment, context),
        KeyBinding::new("cmd-enter", InsertLineBelow, context),
        KeyBinding::new("cmd-shift-enter", InsertLineAbove, context),
        KeyBinding::new("cmd-]", IndentLine, context),
        KeyBinding::new("cmd-[", OutdentLine, context),
        KeyBinding::new("cmd-alt-[", FoldBlock, context),
        KeyBinding::new("cmd-alt-]", UnfoldBlock, context),
        KeyBinding::new("cmd-a", SelectAll, context),
        KeyBinding::new("cmd-c", Copy, context),
        KeyBinding::new("cmd-x", Cut, context),
        KeyBinding::new("cmd-v", Paste, context),
        KeyBinding::new("cmd-z", Undo, context),
        KeyBinding::new("cmd-shift-z", Redo, context),
        // Option+J types a character on macOS, so Control takes its place.
        KeyBinding::new("ctrl-j", SelectNextOccurrence, context),
        KeyBinding::new("ctrl-shift-j", UnselectOccurrence, context),
        KeyBinding::new("cmd-d", DuplicateLine, context),
        KeyBinding::new("cmd-alt-d", DeleteLine, context),
        KeyBinding::new("alt-up", MoveLineUp, context),
        KeyBinding::new("alt-down", MoveLineDown, context),
    ]);
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([
        KeyBinding::new("ctrl-home", MoveToDocumentStart, context),
        KeyBinding::new("ctrl-end", MoveToDocumentEnd, context),
        KeyBinding::new("ctrl-shift-home", SelectToDocumentStart, context),
        KeyBinding::new("ctrl-shift-end", SelectToDocumentEnd, context),
        KeyBinding::new("ctrl-left", MoveWordLeft, context),
        KeyBinding::new("ctrl-right", MoveWordRight, context),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, context),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, context),
        KeyBinding::new("ctrl-backspace", DeleteWordLeft, context),
        KeyBinding::new("ctrl-delete", DeleteWordRight, context),
        KeyBinding::new("ctrl-l", SelectLine, context),
        KeyBinding::new("ctrl-/", ToggleComment, context),
        KeyBinding::new("ctrl-enter", InsertLineBelow, context),
        KeyBinding::new("ctrl-shift-enter", InsertLineAbove, context),
        KeyBinding::new("ctrl-]", IndentLine, context),
        KeyBinding::new("ctrl-[", OutdentLine, context),
        KeyBinding::new("ctrl-up", ScrollLineUp, context),
        KeyBinding::new("ctrl-down", ScrollLineDown, context),
        KeyBinding::new("ctrl-shift-[", FoldBlock, context),
        KeyBinding::new("ctrl-shift-]", UnfoldBlock, context),
        // Where the platform reports the shifted character instead.
        KeyBinding::new("ctrl-{", FoldBlock, context),
        KeyBinding::new("ctrl-}", UnfoldBlock, context),
        KeyBinding::new("ctrl-a", SelectAll, context),
        // The context menu shows the last binding of each action: the usual ones go last.
        KeyBinding::new("ctrl-insert", Copy, context),
        KeyBinding::new("ctrl-c", Copy, context),
        KeyBinding::new("shift-delete", Cut, context),
        KeyBinding::new("ctrl-x", Cut, context),
        KeyBinding::new("shift-insert", Paste, context),
        KeyBinding::new("ctrl-v", Paste, context),
        KeyBinding::new("ctrl-z", Undo, context),
        KeyBinding::new("ctrl-y", Redo, context),
        KeyBinding::new("ctrl-shift-z", Redo, context),
        KeyBinding::new("alt-j", SelectNextOccurrence, context),
        KeyBinding::new("alt-shift-j", UnselectOccurrence, context),
        KeyBinding::new("ctrl-d", DuplicateLine, context),
        KeyBinding::new("ctrl-alt-d", DeleteLine, context),
        KeyBinding::new("alt-up", MoveLineUp, context),
        KeyBinding::new("alt-down", MoveLineDown, context),
    ]);
}

/// What an editor shows and which of its extras are on, read by the element on every frame.
///
/// The app sets the default of every editor with `cx.set_global` (ted, from its settings) and
/// gives one editor its own with [`EditorView::set_display`] (Postino: a read only response with
/// no minimap, a script with every extra). Without either, [`EditorDisplay::default`] applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditorDisplay {
    /// The line numbers in the gutter.
    pub line_numbers: bool,
    /// The background of the cursor's line, and its line number in the text color.
    pub current_line: bool,
    /// The minimap between the text and the scrollbar, on an editor wide enough.
    pub minimap: bool,
    /// Whether code wraps by default (prose always does), until the user toggles it (Alt+Z).
    pub word_wrap: bool,
    /// Folding: the gutter chevrons and the fold and unfold actions.
    pub folding: bool,
    /// The find bar (Ctrl+F, and Ctrl+H when the editor is not read only).
    pub find: bool,
    /// The Go to line dialog (Ctrl+G).
    pub goto_line: bool,
    /// A thin line at each indentation level of the visible lines, stronger for the cursor's
    /// block, and a border at the right of the gutter (ted #114, #115).
    pub indent_guides: bool,
    /// The column of the right margin line, 0 for none (ted #116).
    pub ruler: usize,
    /// When a whole word is selected, marks its other occurrences in this color, in the text,
    /// the minimap and the scrollbar track (ted #133). `None`: off.
    pub occurrences: Option<OccurrenceColor>,
    /// Vim key bindings: normal, insert and visual mode (ted #163, `state::vim`).
    pub vim: bool,
    /// The shape of the cursor, also in Vim's insert mode (its normal mode keeps a block).
    pub cursor_shape: CursorShape,
    /// Whether the cursor blinks (ted #195).
    pub cursor_blink: bool,
    /// The height of each line, in proportion to the font size (ted #208).
    pub line_height: LineHeight,
}

/// The height of a line of the editor, in proportion to the monospace font size (ted #208).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineHeight {
    /// 1.4 times the font size.
    Compact,
    /// 1.6 times the font size, the editor's height before there was a choice.
    #[default]
    Normal,
    /// 1.8 times the font size.
    Relaxed,
}

impl LineHeight {
    /// Every choice, in the order a Settings control shows them.
    pub const ALL: [LineHeight; 3] = [LineHeight::Compact, LineHeight::Normal, LineHeight::Relaxed];

    /// How many times the font size a line is high.
    pub fn factor(self) -> f32 {
        match self {
            LineHeight::Compact => 1.4,
            LineHeight::Normal => 1.6,
            LineHeight::Relaxed => 1.8,
        }
    }

    /// The name of the choice in `settings.toml`: `compact`, `normal` or `relaxed`.
    pub fn key(self) -> &'static str {
        match self {
            LineHeight::Compact => "compact",
            LineHeight::Normal => "normal",
            LineHeight::Relaxed => "relaxed",
        }
    }

    /// The choice named `key` in `settings.toml`, `None` for an unknown name.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|choice| choice.key() == key)
    }

    /// The height of a line of text at `font_size`, rounded to whole pixels.
    pub fn of(self, font_size: Pixels) -> Pixels {
        (font_size * self.factor()).round()
    }
}

/// The shape of the cursor, as in terminals (ted #195).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorShape {
    /// A thin bar before the character.
    #[default]
    Bar,
    /// A block over the character, which shows in the background color.
    Block,
    /// A line under the character.
    Underline,
}

/// Ranges the app marks in the text, as the uses of a name (ted #184): each with whether it is
/// a write (a declaration or an assignment) or a read, drawn in two colors, with marks on the
/// scrollbar. They go when the text changes or with Escape; F3 and Shift+F3 step through them.
#[derive(Clone, Debug, PartialEq)]
pub struct Highlight {
    /// Byte offsets in the document.
    pub range: Range<usize>,
    pub write: bool,
}

/// The highlights set, sorted, and the text version they were set for.
struct Highlights {
    ranges: Vec<Highlight>,
    version: u64,
}

/// Of the fill of a read highlight, and of a write one.
const HIGHLIGHT_READ_ALPHA: f32 = 0.22;
const HIGHLIGHT_WRITE_ALPHA: f32 = 0.26;

/// The blinking of the cursor: on or off now, and since when nothing changed.
struct Blink {
    visible: bool,
    /// The cursor, its other cursors and the text version last painted: a change shows the
    /// cursor and starts the count to [`BLINK_STOP_AFTER`] again.
    key: (usize, usize, u64),
    since: std::time::Instant,
    /// Whether the timer runs.
    running: bool,
    task: Option<Task<()>>,
}

impl Default for EditorDisplay {
    fn default() -> Self {
        Self {
            line_numbers: true,
            current_line: true,
            minimap: true,
            word_wrap: false,
            folding: true,
            find: true,
            goto_line: true,
            indent_guides: true,
            ruler: 0,
            occurrences: None,
            vim: false,
            cursor_shape: CursorShape::Bar,
            cursor_blink: false,
            line_height: LineHeight::Normal,
        }
    }
}

impl Global for EditorDisplay {}

/// The names of a tag and of its pair, under the text version and cursor offset they were found
/// for.
type TagCache = ((u64, usize), Vec<Range<usize>>);

/// One editor: a document, its cursor and scroll, and the keyboard focus.
pub struct EditorView {
    pub state: EditorState,
    focus_handle: FocusHandle,
    /// The lines painted in the last frame, for mouse hit testing.
    painted: Vec<PaintedLine>,
    /// While the scrollbar thumb is dragged: the distance from the thumb's top to the pointer.
    thumb_grab: Option<f32>,
    /// While the horizontal scrollbar thumb is dragged: the distance from its left to the
    /// pointer.
    hthumb_grab: Option<f32>,
    /// While the minimap's slider is dragged.
    minimap_grab: Option<MinimapGrab>,
    /// While the mouse button that started a selection is down.
    selecting: bool,
    /// While Alt+J searches the next occurrence: further presses wait for it.
    searching_occurrence: bool,
    /// While the middle button is down: the line and display column where the column selection
    /// started.
    column_start: Option<(usize, usize)>,
    /// The text an input method is composing, as byte offsets: shown in the document, replaced
    /// as the composition changes and committed when it ends.
    marked: Option<Range<usize>>,
    /// Whether the pointer is over the gutter: the chevrons of the blocks show then.
    gutter_hovered: bool,
    /// Whether the gutter keeps a column for icons ([`Self::set_gutter_icons_column`]).
    gutter_icons_column: bool,
    /// The tooltip of the gutter's icon under the pointer: its line, its text and where.
    gutter_tip: Option<(usize, SharedString, Point<Pixels>)>,
    /// While the Markdown blocks of the text are being found in the background.
    finding_blocks: bool,
    /// The text area's top left corner and line height in the last frame, for the input method's
    /// candidate window.
    text_origin: Point<Pixels>,
    line_height: Pixels,
    /// The find bar's query and matches (`views/find.rs`).
    pub(crate) find: Find,
    /// The occurrences of the selected word (ted #133).
    occurrences: Occurrences,
    /// Whether the find bar shows.
    pub(crate) find_open: bool,
    /// The find bar's field, made the first time it opens.
    pub(crate) find_input: Option<Entity<InputState>>,
    /// Whether the Go to line bar shows.
    pub(crate) goto_open: bool,
    /// The Go to line field, made the first time the bar opens.
    pub(crate) goto_input: Option<Entity<InputState>>,
    /// Select the first match after the cursor as soon as the search finds one (the query just
    /// changed).
    pub(crate) find_jump: bool,
    /// Whether the find bar shows its replace row (`Ctrl+H`).
    pub(crate) replace_open: bool,
    /// `F3` (`true`) or `Shift+F3` (`false`) pressed with the find bar closed, waiting for the
    /// search of the last query to finish before it selects the match.
    pub(crate) pending_step: Option<bool>,
    /// Where `Alt+Up` and `Alt+Down` are in the session's find history: the replace field
    /// (`true`) or the find field, and the entry shown.
    pub(crate) history_pos: Option<(bool, usize)>,
    /// The replace field, made the first time the replace row opens.
    pub(crate) replace_input: Option<Entity<InputState>>,
    /// This editor's own display, over the app's global one ([`EditorDisplay`]).
    display: Option<EditorDisplay>,
    /// The app's change to the global display for this editor ([`Self::adjust_display`]).
    display_adjust: Option<fn(EditorDisplay) -> EditorDisplay>,
    /// The blinking of the cursor, when [`EditorDisplay::cursor_blink`] is on.
    blink: Blink,
    /// The app's highlights ([`Self::set_highlights`]).
    highlights: Option<Highlights>,
    /// The app's part of the right-click menu ([`Self::set_context_menu`]).
    menu: Option<EditorMenu>,
    /// The buffer version of the last [`EditorEvent::Changed`], or of the last
    /// [`Self::set_text`]: a newer version means the user changed the text since.
    notified_version: u64,
    /// The app's styles over ranges of the text ([`Self::set_decorations`]), sorted.
    decorations: Vec<Decoration>,
    /// The app's backgrounds of whole lines ([`Self::set_line_backgrounds`]), sorted.
    line_backgrounds: Vec<(Range<usize>, Hsla)>,
    /// What the pointer shows a tooltip for ([`Self::set_hover`]).
    hover_provider: Option<HoverProvider>,
    /// The tooltip on screen: the range it explains, its text and where it shows.
    pub(crate) hover: Option<(Range<usize>, SharedString, Point<Pixels>)>,
    /// What the language of the document answers (`views::language`).
    pub(crate) language: LanguageServices,
    /// What Ctrl+click follows ([`Self::set_links`]).
    link_provider: Option<LinkProvider>,
    /// The link under the pointer while Ctrl (Cmd on macOS) is held: underlined, and followed on
    /// click.
    link: Option<Range<usize>>,
    /// The byte offset under the pointer, kept only while there is a link provider, so pressing
    /// Ctrl without moving the pointer shows the link.
    pointer_offset: Option<usize>,
    /// What the app completes ([`Self::set_completion`]).
    pub(crate) completion_provider: Option<(CompletionProvider, CompletionTrigger)>,
    /// The open autocompletion menu.
    pub(crate) completion: Option<CompletionMenu>,
    /// The open panel of a git change (ted #150).
    pub(crate) change_panel: Option<ChangePanel>,
    /// Where that panel goes: under its change, as wide as the text. `None` while the change is
    /// off screen.
    pub(crate) change_anchor: Option<Bounds<Pixels>>,
    /// The names of the tag under the cursor and of its pair, under the text version and the
    /// cursor offset they were found for (ted #112).
    tag_cache: Option<TagCache>,
    /// The bottom left corner of the primary cursor in the window, as last painted: where the
    /// autocompletion menu opens.
    pub(crate) cursor_anchor: Option<Point<Pixels>>,
    /// The byte offset of the text under the last right click ([`Self::menu_offset`]).
    menu_offset: Option<usize>,
    /// The Vim state, while [`EditorDisplay::vim`] is on.
    pub(crate) vim: Option<Vim>,
    /// Gives the keys to Vim before the key bindings (`views::vim`).
    _vim_keys: Subscription,
}

/// A style the app lays over a range of the text, on top of the syntax colors: Postino's
/// `{{variables}}`, in its accent color or with a red wavy underline.
#[derive(Debug, Clone, PartialEq)]
pub struct Decoration {
    /// Byte offsets in the document.
    pub range: Range<usize>,
    pub color: Option<Hsla>,
    pub background: Option<Hsla>,
    /// A wavy underline in this color.
    pub wavy_underline: Option<Hsla>,
}

/// The decorations of `decorations` (sorted) over `segment`, a byte range of the document, as
/// ranges relative to its start with their index. A binary search, then only the ones it covers.
fn decorations_in(decorations: &[Decoration], segment: Range<usize>) -> Vec<(Range<usize>, usize)> {
    let first = decorations.partition_point(|decoration| decoration.range.end <= segment.start);
    decorations[first..]
        .iter()
        .enumerate()
        .take_while(|(_, decoration)| decoration.range.start < segment.end)
        .map(|(index, decoration)| {
            let start = decoration.range.start.max(segment.start) - segment.start;
            let end = decoration.range.end.min(segment.end) - segment.start;
            (start..end, first + index)
        })
        .collect()
}

/// Answers what the pointer is over: for a byte offset of the text, the range a tooltip explains
/// and its text, or `None` for no tooltip. See [`EditorView::set_hover`].
pub type HoverProvider = Rc<dyn Fn(usize, &App) -> Option<(Range<usize>, SharedString)>>;

/// Answers what Ctrl+click follows: for the editor's state and a byte offset of its text, the
/// range of the link there
/// (an identifier with a definition), or `None`. See [`EditorView::set_links`].
pub type LinkProvider = Rc<dyn Fn(&EditorState, usize, &App) -> Option<Range<usize>>>;

/// What an editor tells the app, through `cx.subscribe`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorEvent {
    /// The user changed the text: typing, paste, cut, undo, a line action, a replace. Not sent
    /// for [`EditorView::set_text`], which the app calls itself.
    Changed,
    /// The change panel's Show diff, for the change that starts at `line` (0 based): the app
    /// opens its comparer there (ted #150).
    ShowDiff { line: usize },
    /// A Vim command line command the app carries out: `:w`, `:q` (ted #163).
    VimCommand(VimCommand),
    /// The Vim mode, the pending keys or the command line changed: the app's mode indicator
    /// reads [`EditorView::vim_status`] again.
    VimChanged,
    /// Ctrl+click (Cmd+click on macOS) on a link of [`EditorView::set_links`], at this byte
    /// offset: the app goes to its definition (ted #168). The cursor is already there.
    FollowLink { offset: usize },
    /// A click on an icon of [`EditorView::set_gutter_icons`]: its `id`, and the bottom left
    /// corner of the icon in the window, where a popup about it opens (ted #218).
    GutterIcon {
        id: usize,
        kind: GutterIconKind,
        position: Point<Pixels>,
    },
}

impl EventEmitter<EditorEvent> for EditorView {}

/// A line as painted in the last frame.
struct PaintedLine {
    line: usize,
    /// The line's text, tabs not expanded (the window of it, for a long line).
    text: String,
    /// The byte column of the line where `text` starts (zero unless the line is long or wraps).
    start_column: usize,
    /// The byte column where `text` ends.
    end_column: usize,
    /// Whether it is the line's first row (always, unless the line wraps).
    first: bool,
    /// Whether it is the line's last row, the one with its end (always, unless the line wraps).
    last: bool,
    shaped: ShapedLine,
    /// The x of `shaped`'s first glyph, relative to the start of the text area, scroll included.
    x: Pixels,
    /// The top of its row, relative to the top of the editor.
    y: Pixels,
}

/// What one row of the screen shows, before it is shaped.
struct Segment {
    line: usize,
    /// Its bytes in the line.
    range: Range<usize>,
    /// The display column it starts at (the window of a long line).
    start_display: usize,
    first: bool,
    last: bool,
}

impl PaintedLine {
    /// Whether this row is where `column` of `line` shows: a wrapped line's columns belong to
    /// the row that starts at or before them.
    fn holds(&self, line: usize, column: usize) -> bool {
        self.line == line
            && (self.first || column >= self.start_column)
            && (self.last || column < self.end_column)
    }
}

impl EditorView {
    pub fn new(state: EditorState, cx: &mut Context<Self>) -> Self {
        let notified_version = state.buffer.version();
        Self {
            notified_version,
            decorations: Vec::new(),
            line_backgrounds: Vec::new(),
            hover_provider: None,
            hover: None,
            language: LanguageServices::default(),
            link_provider: None,
            link: None,
            pointer_offset: None,
            completion_provider: None,
            completion: None,
            change_panel: None,
            change_anchor: None,
            tag_cache: None,
            occurrences: Occurrences::default(),
            cursor_anchor: None,
            menu_offset: None,
            state,
            focus_handle: cx.focus_handle(),
            painted: Vec::new(),
            thumb_grab: None,
            hthumb_grab: None,
            minimap_grab: None,
            selecting: false,
            column_start: None,
            searching_occurrence: false,
            marked: None,
            gutter_hovered: false,
            gutter_icons_column: false,
            gutter_tip: None,
            finding_blocks: false,
            text_origin: Point::default(),
            line_height: px(20.0),
            find: Find::default(),
            find_open: false,
            find_input: None,
            goto_open: false,
            goto_input: None,
            find_jump: false,
            replace_open: false,
            pending_step: None,
            history_pos: None,
            replace_input: None,
            display: None,
            display_adjust: None,
            highlights: None,
            blink: Blink {
                visible: true,
                key: (0, 0, 0),
                since: std::time::Instant::now(),
                running: false,
                task: None,
            },
            menu: None,
            vim: None,
            _vim_keys: Self::intercept_vim_keys(cx),
        }
    }

    /// The whole text. Linear in its size: call it when the text is needed (a save, a send), not
    /// on every frame.
    pub fn text(&self) -> String {
        self.state.buffer.to_text()
    }

    /// Replaces the whole text, as a new document (see [`EditorState::set_text`]).
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.close_completion(cx);
        self.hide_tip();
        self.state.set_text(text);
        self.notified_version = self.state.buffer.version();
        self.painted.clear();
        // A find in selection searched a range of the old text: search the whole new one. An
        // open find bar searches again on the next frame (its version no longer matches).
        self.find.scope = None;
        self.goto_open = false;
        cx.notify();
    }

    /// Replaces the whole text as one edit the user can undo, keeping the cursor on its line
    /// where it still exists: an app's "Format". Sends no [`EditorEvent::Changed`], as the app
    /// made the change. Nothing happens when the text is read only.
    pub fn replace_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.close_completion(cx);
        self.hide_tip();
        let cursor = self.state.cursor;
        let len = self.state.buffer.len();
        self.state
            .replace(0..len, text, telaio_text::EditKind::Other);
        self.state.set_cursor(cursor, false);
        self.notified_version = self.state.buffer.version();
        self.painted.clear();
        cx.notify();
    }

    /// Highlights the text as `language` from now on.
    /// Rewrites every line break as `ending`, as one undo step (ted #118).
    pub fn convert_line_endings(
        &mut self,
        ending: telaio_text::LineEnding,
        cx: &mut Context<Self>,
    ) {
        self.state.convert_line_endings(ending);
        self.emit_if_changed(cx);
        cx.notify();
    }

    /// Rewrites the indentation of every line in `indent`, as one undo step, and indents with it
    /// from now on (ted #119).
    pub fn convert_indentation(&mut self, indent: telaio_text::Indent, cx: &mut Context<Self>) {
        self.state.convert_indentation(indent);
        self.emit_if_changed(cx);
        cx.notify();
    }

    /// Indents with `indent` from now on, without touching the text (ted #119).
    pub fn set_indent_style(&mut self, indent: telaio_text::Indent, cx: &mut Context<Self>) {
        self.state.set_indent_style(indent);
        cx.notify();
    }

    pub fn set_language(&mut self, language: telaio_syntax::Language, cx: &mut Context<Self>) {
        if self.state.syntax.language != language {
            self.close_completion(cx);
            self.hide_tip();
        }
        self.state.syntax.set_language(language);
        cx.notify();
    }

    /// Whether the text can be selected, searched and copied but not changed.
    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        if self.state.read_only != read_only {
            self.state.read_only = read_only;
            cx.notify();
        }
    }

    /// Gives this editor its own display and extras, over the app's global [`EditorDisplay`].
    pub fn set_display(&mut self, display: EditorDisplay, cx: &mut Context<Self>) {
        self.display = Some(display);
        cx.notify();
    }

    /// Follows the app's global [`EditorDisplay`] with `adjust` applied to it, so this editor
    /// keeps the user's settings and changes only what it needs (no minimap in a small field,
    /// say). Unlike [`Self::set_display`], a later change of the global reaches it.
    pub fn adjust_display(
        &mut self,
        adjust: fn(EditorDisplay) -> EditorDisplay,
        cx: &mut Context<Self>,
    ) {
        self.display_adjust = Some(adjust);
        cx.notify();
    }

    /// What this editor shows: its own display, else the app's global one (or the default)
    /// through its adjustment.
    pub fn display(&self, cx: &App) -> EditorDisplay {
        if let Some(display) = self.display {
            return display;
        }
        let global = cx
            .try_global::<EditorDisplay>()
            .copied()
            .unwrap_or_default();
        match self.display_adjust {
            Some(adjust) => adjust(global),
            None => global,
        }
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus_handle
    }

    /// Styles ranges of the text over its syntax colors, in place of the ones set before. The
    /// ranges are byte offsets in the current text and must not overlap. The app sets them again
    /// when the text changes (on [`EditorEvent::Changed`] and after [`Self::set_text`]); until
    /// then they stay where they were.
    pub fn set_decorations(&mut self, mut decorations: Vec<Decoration>, cx: &mut Context<Self>) {
        decorations.sort_by_key(|decoration| decoration.range.start);
        if self.decorations != decorations {
            self.decorations = decorations;
            cx.notify();
        }
    }

    /// Highlights `ranges` of the current text in place of those set before (ted #184), until the
    /// text changes or Escape. Empty clears them.
    pub fn set_highlights(&mut self, mut ranges: Vec<Highlight>, cx: &mut Context<Self>) {
        ranges.sort_by_key(|highlight| highlight.range.start);
        self.highlights = (!ranges.is_empty()).then(|| Highlights {
            ranges,
            version: self.state.buffer.version(),
        });
        cx.notify();
    }

    /// Keeps a column at the left of the gutter for [`Self::set_gutter_icons`]. The app says so
    /// as the document opens, so the text does not move when the icons arrive. Without it, there
    /// is one only while there are icons.
    pub fn set_gutter_icons_column(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.gutter_icons_column != shown {
            self.gutter_icons_column = shown;
            cx.notify();
        }
    }

    /// Shows `icons` in the gutter's column in place of those set before (ted #218). They follow
    /// the edits of the text; the app sets them again when it works them out anew. A click sends
    /// [`EditorEvent::GutterIcon`].
    pub fn set_gutter_icons(&mut self, icons: Vec<GutterIcon>, cx: &mut Context<Self>) {
        self.state.set_gutter_icons(icons);
        self.gutter_tip = None;
        cx.notify();
    }

    /// Shows `icons` in place of those of `kinds`, and leaves the others where they are: for an
    /// app with more than one source of icons (ted #252).
    pub fn replace_gutter_icons(
        &mut self,
        kinds: &[GutterIconKind],
        icons: Vec<GutterIcon>,
        cx: &mut Context<Self>,
    ) {
        let others = (self.gutter_icons().iter())
            .filter(|icon| !kinds.contains(&icon.kind))
            .cloned();
        let icons = others.chain(icons).collect();
        self.set_gutter_icons(icons, cx);
    }

    fn shows_gutter_icons(&self) -> bool {
        self.gutter_icons_column || !self.state.gutter_icons.is_empty()
    }

    /// The icons of the gutter on the lines they are in now, after the edits since they were set.
    /// To change some and keep the rest where they are, as when one starts to run (ted #252).
    pub fn gutter_icons(&mut self) -> &[GutterIcon] {
        self.state.sync_folds();
        &self.state.gutter_icons
    }

    /// Whether highlights are shown.
    pub fn has_highlights(&self) -> bool {
        self.highlights.is_some()
    }

    /// F3 and Shift+F3 with highlights and no find bar: the cursor on the next or previous one,
    /// around the ends.
    pub(crate) fn step_highlight(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        let Some(highlights) = &self.highlights else {
            return false;
        };
        let at = self.state.buffer.position_to_offset(self.state.cursor);
        let ranges = &highlights.ranges;
        let next = if forward {
            ranges
                .iter()
                .find(|highlight| highlight.range.start > at)
                .or(ranges.first())
        } else {
            ranges
                .iter()
                .rev()
                .find(|highlight| highlight.range.start < at)
                .or(ranges.last())
        };
        let Some(start) = next.map(|highlight| highlight.range.start) else {
            return false;
        };
        self.state.set_selection(Selection {
            anchor: start,
            head: start,
        });
        self.state.scroll_to_cursor();
        cx.notify();
        true
    }

    /// Paints the lines of each range (0 based, end excluded) with its color, across the whole
    /// width of the text, under the current line and the selection: a diff's added and removed
    /// lines (ted's comparer). The ranges must not overlap. As decorations, the app sets them
    /// again when the text changes.
    pub fn set_line_backgrounds(
        &mut self,
        mut backgrounds: Vec<(Range<usize>, Hsla)>,
        cx: &mut Context<Self>,
    ) {
        backgrounds.sort_by_key(|(lines, _)| lines.start);
        if self.line_backgrounds != backgrounds {
            self.line_backgrounds = backgrounds;
            cx.notify();
        }
    }

    /// Shows a tooltip while the pointer is over the text that `provider` explains: it gets the
    /// byte offset under the pointer and returns the range it explains and the tooltip's text.
    /// Called only when the pointer moves over the text, so it must be cheap.
    pub fn set_hover(
        &mut self,
        provider: impl Fn(usize, &App) -> Option<(Range<usize>, SharedString)> + 'static,
    ) {
        self.hover_provider = Some(Rc::new(provider));
    }

    /// Makes identifiers links while Ctrl (Cmd on macOS) is held: `provider` gets the editor's
    /// state (its text and language) and the byte offset under the pointer and returns the range of the link there, if any. The link is underlined
    /// in the accent color, the pointer becomes a hand, and a click sends
    /// [`EditorEvent::FollowLink`]. Called only when the pointer moves or Ctrl changes with the
    /// pointer over the text, so it must be cheap.
    pub fn set_links(
        &mut self,
        provider: impl Fn(&EditorState, usize, &App) -> Option<Range<usize>> + 'static,
    ) {
        self.link_provider = Some(Rc::new(provider));
    }

    /// Updates the link for the pointer at `offset` with Ctrl `held`. Whether it changed.
    fn update_link(&mut self, offset: Option<usize>, held: bool, cx: &App) -> bool {
        self.pointer_offset = offset;
        if let (Some(link), Some(offset)) = (&self.link, offset)
            && held
            && link.contains(&offset)
        {
            return false;
        }
        let found = match (&self.link_provider, offset) {
            (Some(provider), Some(offset)) if held => provider(&self.state, offset, cx),
            _ => None,
        };
        let changed = self.link != found;
        self.link = found;
        changed
    }

    /// Updates the tooltip for the pointer at `offset` (`None`: not over the text). Repaints only
    /// when the tooltip changes.
    fn update_hover(
        &mut self,
        offset: Option<usize>,
        position: Point<Pixels>,
        cx: &mut App,
    ) -> bool {
        if let (Some((range, _, _)), Some(offset)) = (&self.hover, offset)
            && range.contains(&offset)
        {
            return false;
        }
        let found = match (&self.hover_provider, offset) {
            (Some(provider), Some(offset)) => provider(offset, cx),
            _ => None,
        };
        let changed = self.hover.is_some() || found.is_some();
        self.hover = found.map(|(range, text)| (range, text, position));
        changed
    }

    /// The bottom left corner of the primary cursor in the window, as last painted: where a popup
    /// about the text at the cursor opens (ted's definition picker). `None` before the first
    /// paint or with the cursor off screen.
    pub fn cursor_anchor(&self) -> Option<Point<Pixels>> {
        self.cursor_anchor
    }

    /// Puts the cursor at the start of `line` (0 based, clamped to the text), scrolls to it and
    /// focuses the editor.
    pub fn reveal_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let line = line.min(self.state.buffer.line_count().saturating_sub(1));
        self.state.set_cursor(Position::new(line, 0), false);
        self.state.scroll_to_cursor();
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// The byte offset of the text under the right click that opened the menu, for an app's
    /// entries about what was clicked (Postino's `{{variable}}` entries). `None` before any right
    /// click on the text. Read it while building the menu ([`Self::set_context_menu`]).
    pub fn menu_offset(&self) -> Option<usize> {
        self.menu_offset
    }

    /// Sends [`EditorEvent::Changed`] when the text changed since the last one. Called after
    /// every path that can change the text.
    pub(crate) fn emit_if_changed(&mut self, cx: &mut Context<Self>) {
        let version = self.state.buffer.version();
        if version != self.notified_version {
            self.notified_version = version;
            // The marks no longer match the text: their panel goes.
            self.change_panel = None;
            self.hide_tip();
            cx.emit(EditorEvent::Changed);
        }
    }

    /// Runs a parse on the background executor and hands its tree to the state, which may ask
    /// for the next one (the text changed meanwhile).
    fn parse(&self, request: ParseRequest, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let started = std::time::Instant::now();
            let tree = cx.background_spawn(async move { request.run() }).await;
            log::debug!("parsed in {:?}", started.elapsed());
            let _ = this.update(cx, |editor, cx| {
                let state = &mut editor.state;
                if let Some(next) = state.syntax.parsed(tree, &mut state.buffer) {
                    editor.parse(next, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Finds the Markdown blocks of the text in the background when it changed. A change meanwhile
    /// is picked up by the next frame.
    /// How many occurrences the selected word has, once they are counted, and whether there are
    /// more (the count stopped at its cap). `None` with no word selected or while counting.
    pub fn occurrence_count(&self) -> Option<(usize, bool)> {
        self.occurrences.count()
    }

    /// Searches the whole text for the occurrences of `generation` in the background, in steps,
    /// until the cap; each step is dropped once another word is selected.
    fn search_occurrences(&mut self, generation: u64, query: SearchQuery, cx: &mut Context<Self>) {
        let rope = self.state.buffer.rope().clone();
        cx.spawn(async move |this, cx| {
            let len = rope.len();
            let mut offset = 0;
            loop {
                let end = (offset + STEP).min(len);
                let (step_query, step_rope) = (query.clone(), rope.clone());
                let (matches, next) = cx
                    .background_spawn(async move {
                        let mut matches = Vec::new();
                        step_query.find_in(&step_rope, offset..end, |found| {
                            matches.push(found);
                            matches.len() <= crate::state::occurrences::MAX_KEPT
                        });
                        let next = matches.last().map_or(end, |last| last.end.max(end));
                        (matches, next)
                    })
                    .await;
                let done = next >= len;
                let go_on = this.update(cx, |editor, cx| {
                    let go_on = editor.occurrences.add(generation, matches, done);
                    cx.notify();
                    go_on
                });
                if !matches!(go_on, Ok(true)) || done {
                    break;
                }
                offset = next;
            }
        })
        .detach();
    }

    fn find_markdown_blocks(&mut self, cx: &mut Context<Self>) {
        let state = &self.state;
        let version = state.buffer.version();
        if self.finding_blocks
            || state.syntax.language != telaio_syntax::Language::Markdown
            || state.buffer.len() > MARKDOWN_BLOCKS_MAX
            || state
                .markdown_blocks
                .as_ref()
                .is_some_and(|(found, _)| *found == version)
        {
            return;
        }
        self.finding_blocks = true;
        let rope = state.buffer.rope().clone();
        cx.spawn(async move |this, cx| {
            let blocks = cx
                .background_spawn(
                    async move { markdown_blocks(&telaio_text::Buffer::from_rope(rope)) },
                )
                .await;
            let _ = this.update(cx, |editor, cx| {
                editor.finding_blocks = false;
                editor.state.markdown_blocks = Some((version, blocks.into()));
                if editor.gutter_hovered {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn move_cursor(&mut self, movement: Movement, select: bool, cx: &mut Context<Self>) {
        // The open autocompletion menu takes Up and Down; any other move closes it.
        if !select
            && matches!(movement, Movement::Up | Movement::Down)
            && self.move_completion(movement == Movement::Down, cx)
        {
            return;
        }
        self.close_completion(cx);
        self.marked = None;
        self.state.move_cursor(movement, select);
        cx.notify();
    }

    /// Runs an edit on the state and repaints.
    fn edit(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut EditorState)) {
        self.marked = None;
        let version = self.state.buffer.version();
        edit(&mut self.state);
        let changed = self.state.buffer.version() != version;
        self.emit_if_changed(cx);
        if changed {
            self.completion_after_edit(cx);
        } else {
            self.close_completion(cx);
        }
        cx.notify();
    }

    fn copy(&mut self, cut: bool, cx: &mut Context<Self>) {
        self.state.select_lines_if_empty();
        let text = if cut {
            self.state.cut()
        } else {
            self.state.copied_text()
        };
        if let Some(text) = text {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        self.emit_if_changed(cx);
        cx.notify();
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        // Pasted lines take the document's line ending.
        let text = text.replace("\r\n", "\n");
        let text = text.replace('\n', self.state.buffer.line_ending().as_str());
        self.edit(cx, |state| state.paste(&text));
    }

    /// Alt+J: selects the word at the cursor, or searches the next occurrence of the selection
    /// in the background and adds it if the text has not changed meanwhile.
    fn select_next_occurrence(&mut self, cx: &mut Context<Self>) {
        if self.searching_occurrence {
            return;
        }
        self.marked = None;
        let Some((query, from, selected)) = self.state.occurrence_search() else {
            cx.notify();
            return;
        };
        let rope = self.state.buffer.rope().clone();
        let version = self.state.buffer.version();
        self.searching_occurrence = true;
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { next_occurrence(&rope, &query, from, &selected) })
                .await;
            let _ = this.update(cx, |editor, cx| {
                editor.searching_occurrence = false;
                if let Some(found) = found
                    && editor.state.buffer.version() == version
                {
                    editor.state.add_occurrence(found);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A UTF-16 range of the platform input as a byte range of the buffer.
    fn bytes_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let buffer = &self.state.buffer;
        buffer.utf16_to_byte(range.start)..buffer.utf16_to_byte(range.end)
    }

    fn utf16_from_bytes(&self, range: &Range<usize>) -> Range<usize> {
        let buffer = &self.state.buffer;
        buffer.byte_to_utf16(range.start)..buffer.byte_to_utf16(range.end)
    }

    /// The document position under a point relative to the text area's top left corner.
    /// The line and display column under a point relative to the text area's top left corner,
    /// for the column selection: past the end of a line the column keeps growing.
    fn column_at(&self, point: Point<Pixels>) -> (usize, usize) {
        let line = self.state.line_at_y(f32::from(point.y));
        let char_width = self.state.viewport.char_width.max(1.0);
        let column = ((f32::from(point.x) + self.state.scroll_x) / char_width).round();
        (line, column.max(0.0) as usize)
    }

    fn position_at(&self, point: Point<Pixels>) -> Position {
        if self.state.wrap {
            return self.wrapped_position_at(point);
        }
        let line = self.state.line_at_y(f32::from(point.y));
        let Some(painted) = self.painted.iter().find(|painted| painted.line == line) else {
            return Position::new(line, 0);
        };
        let index = painted.shaped.closest_index_for_x(point.x - painted.x);
        let column = painted.start_column + column_for_expanded(&painted.text, index);
        Position::new(line, column)
    }
}

impl EditorView {
    /// [`Self::position_at`] while lines wrap: the row under the point among the painted ones
    /// (the first or the last one above or below them).
    fn wrapped_position_at(&self, point: Point<Pixels>) -> Position {
        let line_height = self.line_height;
        let row = self
            .painted
            .iter()
            .find(|row| point.y < row.y + line_height)
            .or(self.painted.last());
        let Some(row) = row else {
            return Position::new(0, 0);
        };
        let index = row.shaped.closest_index_for_x(point.x - row.x);
        let mut column = row.start_column + column_for_expanded(&row.text, index);
        // The end of a row that is not the line's last shows as the start of the next one.
        if !row.last && column >= row.end_column && row.end_column > row.start_column {
            let text = self.state.buffer.line(row.line).to_string();
            column = text.floor_char_boundary(row.end_column - 1);
        }
        Position::new(row.line, column)
    }
}

impl Focusable for EditorView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EditorView {
    /// Whether the cursor shows in this frame. With `blinking` (on in the settings, and the
    /// editor focused), a change of the text or of the cursor shows it and starts the timer, which
    /// hides and shows it every [`BLINK_INTERVAL`] while the window is active, and stops, visible,
    /// [`BLINK_STOP_AFTER`] after the last change. Without, no timer runs.
    fn blink_tick(&mut self, blinking: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !blinking {
            self.blink.task = None;
            self.blink.running = false;
            self.blink.visible = true;
            return true;
        }
        let state = &self.state;
        let key = (
            state.buffer.position_to_offset(state.cursor),
            state.others.len(),
            state.buffer.version(),
        );
        if key != self.blink.key {
            self.blink.key = key;
            self.blink.since = std::time::Instant::now();
            self.blink.visible = true;
        }
        if !self.blink.running && self.blink.since.elapsed() < BLINK_STOP_AFTER {
            self.blink.running = true;
            self.blink.task = Some(cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(BLINK_INTERVAL).await;
                    let go_on = this.update_in(cx, |editor, window, cx| {
                        let blink = &mut editor.blink;
                        let idle = blink.since.elapsed();
                        let stop = idle >= BLINK_STOP_AFTER
                            || !window.is_window_active()
                            || !editor.focus_handle.is_focused(window);
                        if stop {
                            blink.running = false;
                            blink.visible = true;
                        } else if idle >= BLINK_INTERVAL {
                            // Typing keeps it on: it blinks again only once the keys stop.
                            blink.visible = !blink.visible;
                        }
                        cx.notify();
                        !stop
                    });
                    if !go_on.unwrap_or(false) {
                        break;
                    }
                }
            }));
        }
        self.blink.visible
    }
}

impl Render for EditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_vim(cx);
        // The app's tooltip for the text under the pointer, below it as gpui's tooltips are.
        let gutter_tip = self
            .gutter_tip
            .as_ref()
            .map(|(_, text, position)| (text, position));
        let hover = self
            .hover
            .as_ref()
            .map(|(_, text, position)| (text, position));
        let tooltip = match gutter_tip.or(hover) {
            Some((text, position)) => {
                let tooltip = Tooltip::new(text.clone()).build(window, cx);
                Some((tooltip.into_any_element(), *position))
            }
            None => self.render_language_tip(cx),
        };
        let tooltip = tooltip.map(|(tooltip, position)| {
            deferred(
                anchored()
                    .position(position + point(px(0.0), px(HOVER_OFFSET_Y)))
                    .snap_to_window_with_margin(px(8.0))
                    .child(tooltip),
            )
            .with_priority(1)
        });
        let editor =
            div()
                .id("editor")
                .key_context(KEY_CONTEXT)
                .track_focus(&self.focus_handle)
                .size_full()
                .on_action(cx.listener(|this, _: &MoveLeft, _, cx| {
                    this.move_cursor(Movement::Left, false, cx)
                }))
                .on_action(cx.listener(|this, _: &MoveRight, _, cx| {
                    this.move_cursor(Movement::Right, false, cx)
                }))
                .on_action(cx.listener(|this, _: &MoveWordLeft, _, cx| {
                    this.move_cursor(Movement::WordLeft, false, cx)
                }))
                .on_action(cx.listener(|this, _: &MoveWordRight, _, cx| {
                    this.move_cursor(Movement::WordRight, false, cx)
                }))
                .on_action(
                    cx.listener(|this, _: &MoveUp, _, cx| {
                        this.move_cursor(Movement::Up, false, cx)
                    }),
                )
                .on_action(cx.listener(|this, _: &MoveDown, _, cx| {
                    this.move_cursor(Movement::Down, false, cx)
                }))
                .on_action(cx.listener(|this, _: &MoveToLineStart, _, cx| {
                    this.move_cursor(Movement::LineStart, false, cx)
                }))
                .on_action(cx.listener(|this, _: &MoveToLineEnd, _, cx| {
                    this.move_cursor(Movement::LineEnd, false, cx)
                }))
                .on_action(cx.listener(|this, _: &PageUp, _, cx| {
                    this.move_cursor(Movement::PageUp, false, cx)
                }))
                .on_action(cx.listener(|this, _: &PageDown, _, cx| {
                    this.move_cursor(Movement::PageDown, false, cx)
                }))
                .on_action(cx.listener(|this, _: &MoveToDocumentStart, _, cx| {
                    this.move_cursor(Movement::DocumentStart, false, cx)
                }))
                .on_action(cx.listener(|this, _: &MoveToDocumentEnd, _, cx| {
                    this.move_cursor(Movement::DocumentEnd, false, cx)
                }))
                .on_action(cx.listener(|this, _: &SelectLeft, _, cx| {
                    this.move_cursor(Movement::Left, true, cx)
                }))
                .on_action(cx.listener(|this, _: &SelectRight, _, cx| {
                    this.move_cursor(Movement::Right, true, cx)
                }))
                .on_action(cx.listener(|this, _: &SelectWordLeft, _, cx| {
                    this.move_cursor(Movement::WordLeft, true, cx)
                }))
                .on_action(cx.listener(|this, _: &SelectWordRight, _, cx| {
                    this.move_cursor(Movement::WordRight, true, cx)
                }))
                .on_action(
                    cx.listener(|this, _: &SelectUp, _, cx| {
                        this.move_cursor(Movement::Up, true, cx)
                    }),
                )
                .on_action(cx.listener(|this, _: &SelectDown, _, cx| {
                    this.move_cursor(Movement::Down, true, cx)
                }))
                .on_action(cx.listener(|this, _: &SelectToLineStart, _, cx| {
                    this.move_cursor(Movement::LineStart, true, cx)
                }))
                .on_action(cx.listener(|this, _: &SelectToLineEnd, _, cx| {
                    this.move_cursor(Movement::LineEnd, true, cx)
                }))
                .on_action(cx.listener(|this, _: &SelectPageUp, _, cx| {
                    this.move_cursor(Movement::PageUp, true, cx)
                }))
                .on_action(cx.listener(|this, _: &SelectPageDown, _, cx| {
                    this.move_cursor(Movement::PageDown, true, cx)
                }))
                .on_action(cx.listener(|this, _: &SelectToDocumentStart, _, cx| {
                    this.move_cursor(Movement::DocumentStart, true, cx)
                }))
                .on_action(cx.listener(|this, _: &SelectToDocumentEnd, _, cx| {
                    this.move_cursor(Movement::DocumentEnd, true, cx)
                }))
                .on_action(
                    cx.listener(|this, _: &SelectAll, _, cx| {
                        this.edit(cx, EditorState::select_all)
                    }),
                )
                .on_action(
                    cx.listener(|this, _: &Backspace, _, cx| this.edit(cx, EditorState::backspace)),
                )
                .on_action(
                    cx.listener(|this, _: &Delete, _, cx| this.edit(cx, EditorState::delete)),
                )
                .on_action(cx.listener(|this, _: &DeleteWordLeft, _, cx| {
                    this.edit(cx, EditorState::delete_word_backward)
                }))
                .on_action(cx.listener(|this, _: &DeleteWordRight, _, cx| {
                    this.edit(cx, EditorState::delete_word_forward)
                }))
                .on_action(cx.listener(|this, _: &DeleteToLineStart, _, cx| {
                    this.edit(cx, EditorState::delete_to_line_start)
                }))
                .on_action(cx.listener(|this, _: &Newline, _, cx| {
                    if !this.confirm_completion(cx) {
                        this.edit(cx, EditorState::newline)
                    }
                }))
                .on_action(cx.listener(|this, _: &Indent, _, cx| {
                    if !this.confirm_completion(cx) {
                        this.edit(cx, EditorState::indent)
                    }
                }))
                .on_action(cx.listener(|this, _: &ShowCompletion, _, cx| this.show_completion(cx)))
                .on_action(
                    cx.listener(|this, _: &Outdent, _, cx| this.edit(cx, EditorState::outdent)),
                )
                .on_action(cx.listener(|this, _: &Copy, _, cx| this.copy(false, cx)))
                .on_action(cx.listener(|this, _: &Cut, _, cx| this.copy(true, cx)))
                .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste(cx)))
                .on_action(cx.listener(|this, _: &Undo, _, cx| this.edit(cx, EditorState::undo)))
                .on_action(cx.listener(|this, _: &Redo, _, cx| this.edit(cx, EditorState::redo)))
                .on_action(cx.listener(|this, _: &SelectNextOccurrence, _, cx| {
                    this.select_next_occurrence(cx)
                }))
                .on_action(cx.listener(|this, _: &UnselectOccurrence, _, cx| {
                    this.edit(cx, EditorState::unselect_occurrence)
                }))
                .on_action(cx.listener(|this, _: &DuplicateLine, _, cx| {
                    this.edit(cx, EditorState::duplicate)
                }))
                .on_action(cx.listener(|this, _: &DeleteLine, _, cx| {
                    this.edit(cx, EditorState::delete_lines)
                }))
                .on_action(cx.listener(|this, _: &SelectLine, _, cx| {
                    this.edit(cx, EditorState::select_lines_extending)
                }))
                .on_action(cx.listener(|this, _: &InsertLineBelow, _, cx| {
                    this.edit(cx, |state| state.insert_line(false))
                }))
                .on_action(cx.listener(|this, _: &InsertLineAbove, _, cx| {
                    this.edit(cx, |state| state.insert_line(true))
                }))
                .on_action(cx.listener(|this, _: &IndentLine, _, cx| {
                    this.edit(cx, EditorState::indent_lines)
                }))
                .on_action(
                    cx.listener(|this, _: &OutdentLine, _, cx| this.edit(cx, EditorState::outdent)),
                )
                .on_action(cx.listener(|this, _: &ToggleWrap, _, cx| {
                    this.edit(cx, EditorState::toggle_wrap)
                }))
                .on_action(cx.listener(|this, _: &ToggleComment, _, cx| {
                    this.edit(cx, EditorState::toggle_comment)
                }))
                .on_action(cx.listener(|this, _: &FoldBlock, _, cx| {
                    if this.display(cx).folding {
                        this.edit(cx, EditorState::fold_at_cursor)
                    }
                }))
                .on_action(cx.listener(|this, _: &UnfoldBlock, _, cx| {
                    if this.display(cx).folding {
                        this.edit(cx, EditorState::unfold_at_cursor)
                    }
                }))
                .on_action(cx.listener(|this, _: &FoldAll, _, cx| {
                    if this.display(cx).folding {
                        this.edit(cx, EditorState::fold_all)
                    }
                }))
                .on_action(cx.listener(|this, _: &UnfoldAll, _, cx| {
                    if this.display(cx).folding {
                        this.edit(cx, EditorState::unfold_all)
                    }
                }))
                .on_action(cx.listener(|this, _: &ScrollLineUp, _, cx| {
                    this.state.scroll_lines(-1.0);
                    cx.notify();
                }))
                .on_action(cx.listener(|this, _: &ScrollLineDown, _, cx| {
                    this.state.scroll_lines(1.0);
                    cx.notify();
                }))
                .on_action(cx.listener(|this, _: &MoveLineUp, _, cx| {
                    this.edit(cx, |state| state.move_lines(true))
                }))
                .on_action(cx.listener(|this, _: &MoveLineDown, _, cx| {
                    this.edit(cx, |state| state.move_lines(false))
                }))
                .on_action(cx.listener(|this, _: &CollapseCursors, window, cx| {
                    // Escape closes, in order: the autocompletion menu, the change panel, the
                    // extra cursors, the find bar.
                    if this.close_completion(cx) || this.close_change_panel(cx) {
                        return;
                    }
                    if this.state.collapse_cursors() {
                        cx.notify();
                    } else if this.find_open {
                        this.close_find(window, cx);
                    } else if this.highlights.take().is_some() {
                        cx.notify();
                    } else {
                        cx.propagate();
                    }
                }))
                .child(EditorElement {
                    editor: cx.entity(),
                });
        let this = cx.entity().downgrade();
        let editor = editor.context_menu(move |menu, window, cx| {
            let Some(editor) = this.upgrade() else {
                return menu;
            };
            let (edit, focus, extend, wrap) = {
                let view = editor.read(cx);
                (
                    view.edit_state(),
                    view.focus_handle.clone(),
                    view.menu.clone(),
                    view.state.wrap,
                )
            };
            let entries = edit_entries(edit, editor_actions());
            let entries = match extend {
                Some(extend) => extend(entries, edit, window, cx),
                None => entries,
            };
            // Last in every editor's menu, after the app's entries.
            let entries = entries.section(wrap_entries(wrap));
            entries.render(menu.action_context(focus), window, cx)
        });
        if self.offers_language() && !self.focus_handle.is_focused(window) {
            // The focus went away while the language was answering.
            self.close_completion(cx);
        }
        let completion = self.render_completion(cx);
        let change = self.render_change_panel(window, cx);
        let command_line = self.render_vim_command_line(cx);
        let editor = editor
            .children(command_line)
            .children(tooltip)
            .children(completion)
            .children(change);
        self.with_find_bar(editor, cx)
    }
}

/// Builds an editor's right-click menu from the standard entries and the editor's
/// [`EditState`]. See [`EditorView::set_context_menu`].
pub type EditorMenu = Rc<dyn Fn(MenuEntries, EditState, &mut Window, &mut App) -> MenuEntries>;

/// The editor's own actions for telaio's standard edit entries, so the menu shows the editor's
/// shortcuts and its items act on the editor.
pub fn editor_actions() -> EditActions {
    EditActions {
        undo: Box::new(Undo),
        redo: Box::new(Redo),
        cut: Box::new(Cut),
        copy: Box::new(Copy),
        paste: Box::new(Paste),
        select_all: Box::new(SelectAll),
    }
}

/// The line entries (Duplicate line, Delete line) an editable code editor may add to its menu.
/// None for a read only one.
pub fn line_entries(edit: EditState) -> MenuEntries {
    if !edit.editable {
        return MenuEntries::new();
    }
    MenuEntries::new()
        .action(
            t!("telaio_editor.menu.duplicate_line"),
            Box::new(DuplicateLine),
        )
        .action(t!("telaio_editor.menu.delete_line"), Box::new(DeleteLine))
}

/// Fold all and Unfold all, for an app to add to an editor's menu where folding helps, such as
/// a JSON response. They do nothing while [`EditorDisplay::folding`] is off.
pub fn fold_entries() -> MenuEntries {
    MenuEntries::new()
        .action(t!("telaio_editor.menu.fold_all"), Box::new(FoldAll))
        .action(t!("telaio_editor.menu.unfold_all"), Box::new(UnfoldAll))
}

/// The Wrap lines entry every editor's menu ends with: Alt+Z, checked while the lines wrap.
pub fn wrap_entries(wrap: bool) -> MenuEntries {
    MenuEntries::new().item(
        MenuItem::action(t!("telaio_editor.menu.wrap_lines"), Box::new(ToggleWrap)).checked(wrap),
    )
}

impl EditorView {
    /// The editor's right-click menu: `extend` gets the standard entries (Undo, Redo, Cut, Copy,
    /// Paste, Select all, or Copy and Select all when read only) and what the editor allows now,
    /// and returns the menu. Without it the menu has the standard entries only. Either way the
    /// editor adds [`wrap_entries`] at the end.
    ///
    /// ```ignore
    /// editor.set_context_menu(|entries, edit, _, _| {
    ///     entries.section(MenuEntries::new().action("Format", Box::new(Format)))
    /// });
    /// ```
    pub fn set_context_menu(
        &mut self,
        extend: impl Fn(MenuEntries, EditState, &mut Window, &mut App) -> MenuEntries + 'static,
    ) {
        self.menu = Some(Rc::new(extend));
    }

    /// What the editor allows now, for its menu: Cut and Copy need a selection, editing needs a
    /// document that is not read only, Undo and Redo need history.
    pub fn edit_state(&self) -> EditState {
        let state = &self.state;
        let editable = !state.read_only;
        EditState {
            editable,
            enabled: true,
            has_selection: state
                .selections()
                .iter()
                .any(|selection| !selection.is_empty()),
            masked: false,
            can_undo: Some(state.history.can_undo()),
            can_redo: Some(state.history.can_redo()),
        }
    }
}

impl EntityInputHandler for EditorView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let bytes = self.bytes_from_utf16(&range);
        *adjusted_range = Some(self.utf16_from_bytes(&bytes));
        Some(self.state.buffer.text_in(bytes))
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let selection = self.state.selection();
        Some(UTF16Selection {
            range: self.utf16_from_bytes(&selection.range()),
            reversed: selection.head < selection.anchor,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked
            .as_ref()
            .map(|range| self.utf16_from_bytes(range))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked = None;
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Outside insert mode Vim takes every key: no text reaches the document.
        if self.vim_blocks_typing() {
            return;
        }
        let range = range.map(|range| self.bytes_from_utf16(&range));
        let primary = self.state.selection().range();
        match range.or(self.marked.take()) {
            // Plain typing: at every cursor.
            None => self.state.insert(text, EditKind::Typing),
            Some(range) if range == primary => self.state.insert(text, EditKind::Typing),
            Some(range) => self.state.replace(range, text, EditKind::Typing),
        }
        self.emit_if_changed(cx);
        self.completion_after_typing(text, cx);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.vim_blocks_typing() {
            return;
        }
        let range = range
            .map(|range| self.bytes_from_utf16(&range))
            .or(self.marked.clone())
            .unwrap_or_else(|| self.state.selection().range());
        let start = range.start;
        self.state.replace(range, new_text, EditKind::Typing);
        self.emit_if_changed(cx);
        self.marked = (!new_text.is_empty()).then(|| start..start + new_text.len());
        // The selection inside the composition, in UTF-16 units of the new text.
        if let Some(selected) = new_selected_range {
            let to_byte = |utf16: usize| {
                let mut units = 0;
                for (index, ch) in new_text.char_indices() {
                    if units >= utf16 {
                        return index;
                    }
                    units += ch.len_utf16();
                }
                new_text.len()
            };
            self.state.set_selection(Selection {
                anchor: start + to_byte(selected.start),
                head: start + to_byte(selected.end),
            });
        }
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let start = self.bytes_from_utf16(&range_utf16).start;
        let position = self.state.buffer.offset_to_position(start);
        let painted = self
            .painted
            .iter()
            .find(|painted| painted.holds(position.line, position.column))?;
        let column = position.column.checked_sub(painted.start_column)?;
        let x = painted.shaped.x_for_index(expanded_index(
            &painted.text,
            column.min(painted.text.len()),
        ));
        let y = painted.y;
        Some(Bounds::new(
            self.text_origin + point(painted.x + x, y),
            size(px(CURSOR_WIDTH), self.line_height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let position = self.position_at(point - self.text_origin);
        let offset = self.state.buffer.position_to_offset(position);
        Some(self.state.buffer.byte_to_utf16(offset))
    }
}

/// The element that paints an [`EditorView`].
pub struct EditorElement {
    editor: Entity<EditorView>,
}

/// What prepaint measured and shaped for paint.
pub struct EditorLayout {
    gutter: Bounds<Pixels>,
    /// The border at the right of the gutter, with line numbers on.
    gutter_border: Option<Bounds<Pixels>>,
    /// The indent guides of the visible rows, `true` for the cursor's block.
    guides: Vec<(Bounds<Pixels>, bool)>,
    /// The right margin line.
    ruler: Option<Bounds<Pixels>>,
    /// The name of the tag under the cursor and of its pair.
    tag_pair: Vec<Bounds<Pixels>>,
    text: Bounds<Pixels>,
    scrollbar: Option<Scrollbar>,
    /// The horizontal scrollbar, over the bottom of the text, while lines are wider than it.
    hscrollbar: Option<Scrollbar>,
    minimap: Option<Minimap>,
    minimap_hitbox: Option<Hitbox>,
    line_height: Pixels,
    /// The line numbers and the top of their rows, relative to the top of the editor.
    numbers: Vec<(Pixels, ShapedLine)>,
    /// The git change marks of the visible lines, in the gutter, with the index of each in the
    /// marks and whether its panel is open.
    git_marks: Vec<(Bounds<Pixels>, Hsla, usize, bool)>,
    /// The icons of the visible lines, with their hitboxes.
    gutter_icons: Vec<(GutterIcon, Bounds<Pixels>, Hitbox)>,
    /// The chevrons of the blocks on screen.
    fold_chevrons: Vec<FoldChevron>,
    /// The markers after the folded lines, which unfold them on click.
    fold_markers: Vec<FoldMarker>,
    painted: Vec<PaintedLine>,
    cursors: Vec<Bounds<Pixels>>,
    /// Vim's block cursor: drawn translucent over the character.
    block_cursor: bool,
    /// The app's highlights on the visible lines, and on the scrollbar track, with whether each
    /// is a write.
    highlights: Vec<(Bounds<Pixels>, bool)>,
    highlight_marks: Vec<(Bounds<Pixels>, bool)>,
    /// The characters under a solid block cursor, shaped in the background color.
    cursor_glyphs: Vec<(Point<Pixels>, ShapedLine)>,
    /// The app's line backgrounds on the visible lines.
    line_backgrounds: Vec<(Bounds<Pixels>, Hsla)>,
    current_lines: Vec<Bounds<Pixels>>,
    /// The selected parts of the visible lines.
    selection: Vec<Bounds<Pixels>>,
    /// The find bar's matches on the visible lines.
    matches: Vec<Bounds<Pixels>>,
    /// The selected match, painted stronger and over the selection.
    current_match: Vec<Bounds<Pixels>>,
    /// The marks of the find bar's matches on the scrollbar track, and of the selected one.
    match_marks: Vec<Bounds<Pixels>>,
    current_mark: Option<Bounds<Pixels>>,
    /// The occurrences of the selected word, when the display marks them.
    occurrences: Option<Occurrence>,
    /// The whole element: the mouse acts on the editor only while this is hovered, so a modal
    /// or a menu drawn over it keeps its clicks and wheel.
    hitbox: Hitbox,
    text_hitbox: Hitbox,
    gutter_hitbox: Hitbox,
}

/// The occurrences of the selected word to paint (ted #133).
struct Occurrence {
    color: Hsla,
    /// Of the fill behind each one.
    alpha: f32,
    /// On the visible lines, the selection apart: it keeps its own fill and gets the border.
    rects: Vec<Bounds<Pixels>>,
    selected: Vec<Bounds<Pixels>>,
    /// On the scrollbar track.
    marks: Vec<Bounds<Pixels>>,
}

/// A chevron in the gutter: down on a block that can fold, right on a folded one.
struct FoldChevron {
    line: usize,
    folded: bool,
    bounds: Bounds<Pixels>,
    hitbox: Hitbox,
}

/// The marker after a folded line: `⋯`, and the closing line when the fold hides one.
struct FoldMarker {
    line: usize,
    bounds: Bounds<Pixels>,
    text: ShapedLine,
    hitbox: Hitbox,
}

/// The minimap of a frame: where it is and its blocks with their colors.
pub struct Minimap {
    geometry: MinimapGeometry,
    blocks: Vec<(Bounds<Pixels>, Hsla)>,
}

/// What the mouse handlers need of the minimap.
#[derive(Clone, Copy)]
struct MinimapGeometry {
    area: Bounds<Pixels>,
    slider: Bounds<Pixels>,
    layout: MinimapLayout,
}

/// A drag of the minimap's slider: where it was grabbed and how far it travels.
#[derive(Clone, Copy)]
struct MinimapGrab {
    /// The distance from the slider's top to the pointer.
    grab: f64,
    layout: MinimapLayout,
    /// The minimap's top.
    top: Pixels,
}

/// A scrollbar, vertical or horizontal.
#[derive(Clone, Copy)]
struct Scrollbar {
    track: Bounds<Pixels>,
    thumb: Bounds<Pixels>,
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = EditorLayout;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let theme = cx.theme();
        let font = font(theme.mono_font_family.clone());
        let font_size = theme.mono_font_size;
        let palette = cx.palette();
        let display = self.editor.read(cx).display(cx);
        let line_height = display.line_height.of(font_size);
        let text_system = window.text_system().clone();
        let font_id = text_system.resolve_font(&font);
        let char_width = text_system
            .advance(font_id, font_size, '0')
            .map(|size| size.width)
            .unwrap_or(font_size * 0.6);

        // Gutter: as many digits as the last line number, at least two. Without line numbers,
        // only its right padding stays, so the text does not touch the edge.
        let started = std::time::Instant::now();
        let gutter_width = if display.line_numbers {
            let gutter_lines = self.editor.read(cx).state.gutter_lines();
            let digits = gutter_lines.to_string().len().max(2) as f32;
            px(digits * f32::from(char_width).ceil() + EDITOR_GUTTER_PADDING)
        } else {
            px(EDITOR_GUTTER_RIGHT)
        };
        let gutter_width = match self.editor.read(cx).shows_gutter_icons() {
            true => gutter_width + px(EDITOR_GUTTER_ICONS),
            false => gutter_width,
        };
        let gutter = Bounds::new(bounds.origin, size(gutter_width, bounds.size.height));
        let text_left = bounds.left() + gutter_width + px(EDITOR_TEXT_PADDING);
        // The minimap sits between the text and the scrollbar, when the editor is wide enough.
        let text_right = bounds.right() - px(EDITOR_SCROLLBAR_WIDTH);
        let minimap_area = (display.minimap && bounds.size.width > px(MINIMAP_MIN_EDITOR_WIDTH))
            .then(|| {
                Bounds::from_corners(
                    point(text_right - px(MINIMAP_WIDTH), bounds.top()),
                    point(text_right, bounds.bottom()),
                )
            });
        let text = Bounds::from_corners(
            point(text_left, bounds.top()),
            point(
                minimap_area.map_or(text_right, |area| area.left()),
                bounds.bottom(),
            ),
        );

        let viewport = Viewport {
            width: f32::from(text.size.width),
            height: f32::from(bounds.size.height),
            line_height: f32::from(line_height),
            char_width: f32::from(char_width),
        };
        let focused = self.editor.read(cx).focus_handle.is_focused(window);
        let colors = SyntaxColors::new(&cx.theme().highlight_theme, &cx.palette());
        let dark = cx.theme().is_dark();
        let occurrence_color = display.occurrences.map(|color| color.for_mode(dark));

        self.editor.update(cx, |editor, cx| {
            editor.state.sync_folds();
            editor.find_markdown_blocks(cx);
            let gutter_hovered = editor.gutter_hovered;
            // Vim draws a block on the character, at the moving end of a visual selection.
            let vim_cursor = editor
                .vim
                .as_ref()
                .map(|vim| (vim.block_cursor(), vim.visual_cursor(&editor.state)));
            let block_cursor = vim_cursor.is_some_and(|(block, _)| block);
            // Only in the active window: an inactive one stops the timer, and starting it again here
            // would repaint it forever.
            let blinking = display.cursor_blink && focused && window.is_window_active();
            let blink_visible = editor.blink_tick(blinking, window, cx);
            let state = &mut editor.state;
            if let Some(request) = state.syntax.sync(&mut state.buffer) {
                editor.parse(request, cx);
            }
            // The text changed under an open find bar: count its matches again.
            if editor.find_open && editor.find.version != editor.state.buffer.version() {
                editor.search(cx);
            }
            // The occurrences of the selected word, searched again when the word changes. Not
            // with the find bar open, whose matches win, nor with several cursors.
            if occurrence_color.is_some() && !editor.find_open && editor.state.others.is_empty() {
                let state = &editor.state;
                if let Some((generation, query)) = editor.occurrences.sync(
                    state.buffer.rope(),
                    state.buffer.version(),
                    state.selection().range(),
                ) {
                    editor.search_occurrences(generation, query, cx);
                }
            } else if editor.occurrences.query.is_some() {
                editor.occurrences.reset();
            }
            let state = &mut editor.state;
            state.set_viewport(viewport);
            let wrap = state
                .wrap_override
                .or(state.wrap_default)
                .unwrap_or_else(|| wraps_by_default(state.syntax.language, display.word_wrap));
            state.set_wrap(wrap);
            if std::mem::take(&mut state.center_on_layout) {
                state.center_cursor();
            }
            // What each row of the screen shows: a whole line (or the visible window of a long
            // one) without wrap, a part of a line with it.
            let (segments, first_y) = if wrap {
                let (rows, first_y) = state.visible_rows();
                let segments: Vec<Segment> = rows
                    .into_iter()
                    .map(|row| Segment {
                        line: row.line,
                        range: row.range,
                        start_display: 0,
                        first: row.first,
                        last: row.last,
                    })
                    .collect();
                (segments, first_y)
            } else {
                let (lines, first_y) = state.visible_lines();
                let segments = state
                    .folds
                    .runs(lines)
                    .into_iter()
                    .flat_map(|(_, lines)| lines)
                    .map(|line| {
                        let slice = state.buffer.line(line);
                        let (range, start_display) = if slice.len() > LONG_LINE {
                            // A window of characters around the visible columns. Tabs count as
                            // one column here: long lines are data (minified JSON, logs), not
                            // indented code.
                            let first_visible = (state.scroll_x / viewport.char_width) as usize;
                            let start_char = first_visible.saturating_sub(LONG_LINE_MARGIN);
                            let visible = (viewport.width / viewport.char_width) as usize;
                            let total_chars = slice.len_chars();
                            let end_char =
                                (first_visible + visible + LONG_LINE_MARGIN).min(total_chars);
                            let start_char = start_char.min(end_char);
                            state.widest_seen = state.widest_seen.max(total_chars);
                            let start = slice.char_to_byte_idx(start_char);
                            let end = slice.char_to_byte_idx(end_char);
                            (start..end, start_char)
                        } else {
                            (0..slice.len(), 0)
                        };
                        Segment {
                            line,
                            range,
                            start_display,
                            first: true,
                            last: true,
                        }
                    })
                    .collect();
                (segments, first_y)
            };
            let lines = match (segments.first(), segments.last()) {
                (Some(first), Some(last)) => first.line..last.line + 1,
                _ => 0..0,
            };
            let scroll_x = px(state.scroll_x);
            let text_color = palette.fg;

            let mut painted = Vec::with_capacity(segments.len());
            let mut widest = state.widest_seen;
            for (row, segment) in segments.into_iter().enumerate() {
                let line = segment.line;
                let slice = state.buffer.line(line);
                let line_text = slice.slice(segment.range.clone()).to_string();
                let start_column = segment.range.start;
                let start_display = segment.start_display;
                let display = expand_tabs(&line_text);
                if !wrap {
                    widest = widest.max(start_display + display.chars().count());
                }
                let spans = state.syntax.line_spans(
                    &state.buffer,
                    line,
                    start_column..start_column + line_text.len(),
                );
                let segment_start = state.buffer.line_to_byte(line) + start_column;
                let segment_end = segment_start + line_text.len();
                let mut decorated = decorations_in(&editor.decorations, segment_start..segment_end);
                for (range, problem) in state.syntax.problems(segment_start..segment_end) {
                    let start = range.start.max(segment_start) - segment_start;
                    let end = range.end.min(segment_end) - segment_start;
                    let run = match problem.severity {
                        Severity::Error => ERROR_RUN,
                        Severity::Warning => WARNING_RUN,
                    };
                    decorated = with_link(&decorated, start..end, run);
                }
                if let Some(link) = &editor.link
                    && link.start < segment_end
                    && link.end > segment_start
                {
                    let start = link.start.max(segment_start) - segment_start;
                    let end = link.end.min(segment_end) - segment_start;
                    decorated = with_link(&decorated, start..end, LINK_RUN);
                }
                let runs: Vec<TextRun> = decorated_runs(&line_text, &spans, &decorated)
                    .into_iter()
                    .map(|(len, highlight, decoration)| {
                        if decoration == Some(LINK_RUN) {
                            return TextRun {
                                len,
                                font: font.clone(),
                                color: palette.accent_text,
                                background_color: None,
                                underline: Some(UnderlineStyle {
                                    thickness: px(1.0),
                                    color: Some(palette.accent_text),
                                    wavy: false,
                                }),
                                strikethrough: None,
                            };
                        }
                        let problem = match decoration {
                            Some(ERROR_RUN) => Some(palette.danger),
                            Some(WARNING_RUN) => Some(palette.warning),
                            _ => None,
                        };
                        let decoration = decoration.and_then(|at| editor.decorations.get(at));
                        TextRun {
                            len,
                            font: font.clone(),
                            color: decoration
                                .and_then(|decoration| decoration.color)
                                .or_else(|| highlight.and_then(|highlight| colors.get(highlight)))
                                .unwrap_or(text_color),
                            background_color: decoration
                                .and_then(|decoration| decoration.background),
                            underline: decoration
                                .and_then(|decoration| decoration.wavy_underline)
                                .or(problem)
                                .map(|color| UnderlineStyle {
                                    thickness: px(1.0),
                                    color: Some(color),
                                    wavy: true,
                                }),
                            strikethrough: None,
                        }
                    })
                    .collect();
                let shaped = text_system.shape_line(display.into(), font_size, &runs, None);
                painted.push(PaintedLine {
                    line,
                    text: line_text,
                    start_column,
                    end_column: segment.range.end,
                    first: segment.first,
                    last: segment.last,
                    shaped,
                    x: char_width * start_display as f32 - scroll_x,
                    y: px(first_y) + line_height * row as f32,
                });
            }
            state.widest_seen = widest;

            // The top of the first row of a visible line and the bottom of its last one. A line
            // past the visible ones starts where the last row ends.
            let line_span = |line: usize| {
                let first = painted.partition_point(|row: &PaintedLine| row.line < line);
                let end = painted.partition_point(|row: &PaintedLine| row.line <= line);
                let top = match painted.get(first) {
                    Some(row) => row.y,
                    None => px(first_y) + line_height * painted.len() as f32,
                };
                let bottom = top + line_height * end.saturating_sub(first).max(1) as f32;
                (bounds.top() + top, bounds.top() + bottom)
            };
            let row_top = |line: usize| line_span(line).0;

            // The cursors on the visible lines: the primary one and a binary search of the
            // others, so a column selection over the whole file costs the same per frame.
            let others = state.others_on_lines(lines.clone());
            let primary = vim_cursor
                .and_then(|(_, visual)| visual)
                .unwrap_or(state.cursor);
            let visible_cursors: Vec<Position> = std::iter::once(primary)
                .chain(others.iter().map(|caret| caret.cursor))
                .filter(|cursor| lines.contains(&cursor.line))
                .collect();
            let mut cursor_lines: Vec<usize> =
                visible_cursors.iter().map(|cursor| cursor.line).collect();
            cursor_lines.sort_unstable();
            cursor_lines.dedup();
            // The app's line backgrounds that cross the visible lines, a binary search first.
            let line_backgrounds = {
                let (first_line, last_line) = match (painted.first(), painted.last()) {
                    (Some(first), Some(last)) => (first.line, last.line),
                    _ => (0, 0),
                };
                let from = editor
                    .line_backgrounds
                    .partition_point(|(lines, _)| lines.end <= first_line);
                editor.line_backgrounds[from..]
                    .iter()
                    .take_while(|(lines, _)| lines.start <= last_line)
                    .flat_map(|(lines, color)| {
                        let shown = lines.start.max(first_line)..lines.end.min(last_line + 1);
                        shown
                            // A folded away line has no row.
                            .filter(|&line| {
                                let at = painted.partition_point(|row| row.line < line);
                                painted.get(at).is_some_and(|row| row.line == line)
                            })
                            .map(|line| {
                                let (top, bottom) = line_span(line);
                                (
                                    Bounds::from_corners(
                                        point(bounds.left(), top),
                                        point(bounds.right(), bottom),
                                    ),
                                    *color,
                                )
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect()
            };
            let current_lines = cursor_lines
                .iter()
                .filter(|_| display.current_line)
                .map(|&line| {
                    let (top, bottom) = line_span(line);
                    Bounds::from_corners(point(bounds.left(), top), point(bounds.right(), bottom))
                })
                .collect();
            // Vim's normal mode keeps its translucent block; elsewhere, the shape of the settings.
            let shape = match block_cursor {
                true => CursorShape::Block,
                false => display.cursor_shape,
            };
            let mut cursor_glyphs = Vec::new();
            let cursors: Vec<Bounds<Pixels>> = visible_cursors
                .iter()
                .filter(|_| focused)
                .filter_map(|cursor| {
                    let painted = painted
                        .iter()
                        .find(|painted| painted.holds(cursor.line, cursor.column))?;
                    let column = cursor.column.checked_sub(painted.start_column)?;
                    let column = column.min(painted.text.len());
                    let index = expanded_index(&painted.text, column);
                    let x = painted.shaped.x_for_index(index);
                    let under = painted.text[column..].chars().next();
                    let width = if shape == CursorShape::Bar {
                        px(CURSOR_WIDTH)
                    } else {
                        // The width of the character under it, or of one column at the end.
                        let next =
                            under.map(|ch| expanded_index(&painted.text, column + ch.len_utf8()));
                        next.map_or(char_width, |next| painted.shaped.x_for_index(next) - x)
                            .max(px(CURSOR_WIDTH))
                    };
                    let origin = point(text_left + painted.x + x, bounds.top() + painted.y);
                    // A solid block shows its character in the background color (not Vim's,
                    // which is translucent, nor a tab, which is blank).
                    if shape == CursorShape::Block
                        && !block_cursor
                        && let Some(ch) = under.filter(|ch| !ch.is_whitespace())
                    {
                        let run = TextRun {
                            len: ch.len_utf8(),
                            font: font.clone(),
                            color: palette.bg,
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let glyph =
                            text_system.shape_line(ch.to_string().into(), font_size, &[run], None);
                        cursor_glyphs.push((origin, glyph));
                    }
                    Some(match shape {
                        CursorShape::Underline => Bounds::new(
                            origin + point(px(0.0), line_height - px(UNDERLINE_CURSOR_HEIGHT)),
                            size(width, px(UNDERLINE_CURSOR_HEIGHT)),
                        ),
                        _ => Bounds::new(origin, size(width, line_height)),
                    })
                })
                .collect();
            // Where the autocompletion menu opens; it follows the cursor while it is open.
            let anchor = cursors
                .first()
                .map(|cursor: &Bounds<Pixels>| cursor.bottom_left());
            if editor.cursor_anchor != anchor {
                editor.cursor_anchor = anchor;
                if editor.completion.is_some() {
                    cx.notify();
                }
            }
            // A blink hides the cursor, not where it is.
            let (cursors, cursor_glyphs) = match blink_visible {
                true => (cursors, cursor_glyphs),
                false => (Vec::new(), Vec::new()),
            };

            // The selection, one rectangle per visible line it covers. A line whose break is
            // selected shows one more character's width.
            // The tag under the cursor and its pair, in markup, found again only when the cursor
            // or the text changes.
            let markup = matches!(
                state.syntax.language,
                telaio_syntax::Language::Xml | telaio_syntax::Language::Html
            );
            let tag_ranges = if markup && others.is_empty() && state.selection().is_empty() {
                let offset = state.buffer.position_to_offset(state.cursor);
                let key = (state.buffer.version(), offset);
                if editor.tag_cache.as_ref().map(|(cached, _)| *cached) != Some(key) {
                    editor.tag_cache = Some((key, tag_pair(&state.buffer, offset)));
                }
                editor
                    .tag_cache
                    .as_ref()
                    .map(|(_, ranges)| ranges.clone())
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let rects = |range: Range<usize>| {
                let start = state.buffer.offset_to_position(range.start);
                let end = state.buffer.offset_to_position(range.end);
                range_rects(&painted, start, end, char_width, |painted, left, right| {
                    let top = bounds.top() + painted.y;
                    Bounds::from_corners(
                        point(text_left + left, top),
                        point(text_left + right, top + line_height),
                    )
                })
            };
            let tag_rects: Vec<Bounds<Pixels>> = tag_ranges.into_iter().flat_map(rects).collect();
            let selection = state.selection();
            let mut selection_rects = Vec::new();
            for caret in std::iter::once((state.cursor, state.anchor))
                .chain(others.iter().map(|caret| (caret.cursor, caret.anchor)))
            {
                if let (cursor, Some(anchor)) = caret {
                    let range = state.buffer.position_to_offset(anchor.min(cursor))
                        ..state.buffer.position_to_offset(anchor.max(cursor));
                    selection_rects.extend(rects(range));
                }
            }
            // The visible matches of the find bar, searched in the painted part of each line.
            let mut match_rects = Vec::new();
            let mut current_rects = Vec::new();
            let selected = selection.range();
            if let Some(query) = editor
                .find_open
                .then_some(editor.find.query.as_ref())
                .flatten()
            {
                // A wrapped line is searched once over all its visible rows, so a match across
                // a row break is found.
                let mut spans: Vec<(usize, usize, usize)> = Vec::new();
                for row in &painted {
                    match spans.last_mut() {
                        Some((line, _, end)) if *line == row.line => *end = row.end_column,
                        _ => spans.push((row.line, row.start_column, row.end_column)),
                    }
                }
                for (line, start, end) in spans {
                    let line_start = state.buffer.line_to_byte(line);
                    query.find_in(
                        state.buffer.rope(),
                        line_start + start..line_start + end,
                        |found| {
                            if found == selected {
                                current_rects.extend(rects(found));
                            } else {
                                match_rects.extend(rects(found));
                            }
                            true
                        },
                    );
                }
            }

            // The visible occurrences of the selected word, searched in the painted part of each
            // line as the find bar's matches. The selection itself gets only the border.
            let mut occurrence_rects = Vec::new();
            let mut occurrence_selected = Vec::new();
            if let Some(query) = editor
                .occurrences
                .query
                .as_ref()
                .filter(|_| occurrence_color.is_some())
            {
                let mut spans: Vec<(usize, usize, usize)> = Vec::new();
                for row in &painted {
                    match spans.last_mut() {
                        Some((line, _, end)) if *line == row.line => *end = row.end_column,
                        _ => spans.push((row.line, row.start_column, row.end_column)),
                    }
                }
                for (line, start, end) in spans {
                    let line_start = state.buffer.line_to_byte(line);
                    query.find_in(
                        state.buffer.rope(),
                        line_start + start..line_start + end,
                        |found| {
                            if found == selected {
                                occurrence_selected.extend(rects(found));
                            } else {
                                occurrence_rects.extend(rects(found));
                            }
                            true
                        },
                    );
                }
            }

            // The app's highlights on the painted lines; they go when the text changes.
            if editor
                .highlights
                .as_ref()
                .is_some_and(|highlights| highlights.version != state.buffer.version())
            {
                editor.highlights = None;
            }
            let mut highlight_rects = Vec::new();
            if let (Some(highlights), Some(first), Some(last)) =
                (&editor.highlights, painted.first(), painted.last())
            {
                let start = state.buffer.line_to_byte(first.line);
                let end = state.buffer.line_to_byte(last.line + 1);
                let from = highlights
                    .ranges
                    .partition_point(|highlight| highlight.range.end <= start);
                for highlight in highlights.ranges[from..]
                    .iter()
                    .take_while(|highlight| highlight.range.start < end)
                {
                    highlight_rects.extend(
                        rects(highlight.range.clone())
                            .into_iter()
                            .map(|rect| (rect, highlight.write)),
                    );
                }
            }

            // A number on the first row of each line.
            let numbers = painted
                .iter()
                .filter(|row| display.line_numbers && row.first)
                .map(|row| {
                    let line = row.line;
                    let label = SharedString::from((line + 1).to_string());
                    let color = if display.current_line && cursor_lines.binary_search(&line).is_ok()
                    {
                        palette.fg_muted
                    } else {
                        palette.fg_subtle
                    };
                    let run = TextRun {
                        len: label.len(),
                        font: font.clone(),
                        color,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    (
                        row.y,
                        text_system.shape_line(label, font_size, &[run], None),
                    )
                })
                .collect();

            // The chevrons: always on a folded block, on the others while the pointer is over the
            // gutter. Finding out reads only the lines right below each visible one.
            let mut fold_chevrons = Vec::new();
            let mut fold_markers = Vec::new();
            let chevron_x = gutter.right() - px(EDITOR_GUTTER_RIGHT + FOLD_ICON_SIZE) / 2.0;
            let chevron_inset = (line_height - px(FOLD_ICON_SIZE)) / 2.0;
            for row in painted.iter() {
                let fold = state.folds.fold_at(row.line);
                if display.folding
                    && row.first
                    && (fold.is_some() || (gutter_hovered && state.starts_block(row.line)))
                {
                    let bounds = Bounds::new(
                        point(chevron_x, bounds.top() + row.y + chevron_inset),
                        size(px(FOLD_ICON_SIZE), px(FOLD_ICON_SIZE)),
                    );
                    fold_chevrons.push(FoldChevron {
                        line: row.line,
                        folded: fold.is_some(),
                        bounds,
                        hitbox: window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    });
                }
                let Some(fold) = fold.filter(|_| row.last) else {
                    continue;
                };
                let closer = fold
                    .closes
                    .then(|| state.buffer.line(fold.last).to_string())
                    .map(|line| line.trim().to_string())
                    .filter(|closer| closer.len() <= MAX_CLOSER_LEN);
                let label: SharedString = match closer {
                    Some(closer) => format!("\u{22ef} {closer}").into(),
                    None => "\u{22ef}".into(),
                };
                let run = TextRun {
                    len: label.len(),
                    font: font.clone(),
                    color: palette.fg_muted,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = text_system.shape_line(label, font_size, &[run], None);
                let left = text_left + row.x + row.shaped.width + px(FOLD_MARKER_GAP);
                let marker = Bounds::new(
                    point(left, bounds.top() + row.y),
                    size(shaped.width + px(FOLD_MARKER_PADDING * 2.0), line_height),
                );
                fold_markers.push(FoldMarker {
                    line: row.line,
                    bounds: marker,
                    text: shaped,
                    hitbox: window.insert_hitbox(marker, HitboxBehavior::Normal),
                });
            }

            // The app's icons, right of the change marks.
            let mut gutter_icons = Vec::new();
            if !state.gutter_icons.is_empty() {
                let icons = &state.gutter_icons;
                let left = gutter.left() + px(GIT_MARK_LEFT + GIT_MARK_WIDTH + 2.0);
                let inset = (line_height - px(EDITOR_GUTTER_ICON_SIZE)) / 2.0;
                for row in painted.iter().filter(|row| row.first) {
                    let first = icons.partition_point(|icon| icon.line < row.line);
                    let Some(icon) = icons.get(first).filter(|icon| icon.line == row.line) else {
                        continue;
                    };
                    let bounds = Bounds::new(
                        point(left, bounds.top() + row.y + inset),
                        size(px(EDITOR_GUTTER_ICON_SIZE), px(EDITOR_GUTTER_ICON_SIZE)),
                    );
                    gutter_icons.push((
                        icon.clone(),
                        bounds,
                        window.insert_hitbox(bounds.dilate(px(2.0)), HitboxBehavior::Normal),
                    ));
                }
            }

            // The git change marks, only while the text is the one they were computed for.
            let mut git_marks = Vec::new();
            let open_change = editor.change_panel.as_ref().map(|panel| panel.index);
            let mut change_anchor = None;
            let state = &mut editor.state;
            if let Some(marks) = &state.git_marks
                && marks.version == state.buffer.version()
            {
                let x = gutter.left() + px(GIT_MARK_LEFT);
                // The panel of a change goes under its last line (a deletion: where the lines
                // were), while that is on screen.
                if let Some(mark) = open_change.and_then(|index| marks.marks.get(index))
                    && mark.lines.start >= lines.start
                    && mark.lines.start <= lines.end
                    && !state.folds.hides_all(mark.lines.clone())
                {
                    let y = match mark.kind {
                        MarkKind::Deleted => row_top(mark.lines.start),
                        _ => line_span(mark.lines.end.saturating_sub(1).max(mark.lines.start)).1,
                    };
                    change_anchor = Some(Bounds::new(
                        point(gutter.right(), y),
                        size(bounds.right() - gutter.right(), px(0.0)),
                    ));
                }
                for (index, mark) in marks.on_lines_indexed(lines.clone()) {
                    if state.folds.hides_all(mark.lines.clone()) {
                        continue;
                    }
                    let (color, top, height) = match mark.kind {
                        MarkKind::Added | MarkKind::Modified => {
                            let first = mark.lines.start.max(lines.start);
                            let last = mark.lines.end.min(lines.end);
                            let top = row_top(first);
                            let bottom = match last > first {
                                true => line_span(last - 1).1,
                                false => top,
                            };
                            (
                                if mark.kind == MarkKind::Added {
                                    palette.success
                                } else {
                                    palette.accent
                                },
                                top,
                                bottom - top,
                            )
                        }
                        MarkKind::Deleted => {
                            let line = mark.lines.start.clamp(lines.start, lines.end);
                            (
                                palette.danger,
                                row_top(line) - px(GIT_MARK_WIDTH / 2.0),
                                px(GIT_MARK_WIDTH),
                            )
                        }
                    };
                    // A deletion is a short horizontal bar between two lines.
                    let width = if mark.kind == MarkKind::Deleted {
                        GIT_MARK_WIDTH * 3.0
                    } else {
                        GIT_MARK_WIDTH
                    };
                    git_marks.push((
                        Bounds::new(point(x, top), size(px(width), height)),
                        color,
                        index,
                        open_change == Some(index),
                    ));
                }
            }
            if editor.change_anchor != change_anchor {
                editor.change_anchor = change_anchor;
                // Known only now, after the layout: draw the panel in the next frame. A notify
                // during the draw would be dropped, so it waits for the draw to end.
                if editor.change_panel.is_some() {
                    let this = cx.entity().downgrade();
                    cx.defer(move |cx| {
                        let _ = this.update(cx, |_, cx| cx.notify());
                    });
                }
            }
            let state = &mut editor.state;

            let minimap = minimap_area.map(|area| {
                let layout = MinimapLayout::new(EditorMeasures {
                    lines: state.display_lines(),
                    line_height: f64::from(viewport.line_height),
                    scroll_y: state.scroll_y,
                    max_scroll_y: state.max_scroll_y(),
                    viewport_height: f64::from(viewport.height),
                });
                let height = f64::from(area.size.height);
                let mut blocks = Vec::new();
                let places = layout.lines(state.display_lines(), height);
                let max_bytes = MINIMAP_COLUMNS * 4;
                for (first_place, lines) in state.folds.runs(places) {
                    let spans = state.syntax.lines_spans(
                        &state.buffer,
                        lines.clone(),
                        max_bytes,
                        MINIMAP_MAX_RANGE,
                    );
                    for (place, (line, spans)) in (first_place..).zip(lines.zip(spans)) {
                        let top = (place as f64 * MINIMAP_LINE - layout.scroll) as f32;
                        let slice = state.buffer.line(line);
                        let end = slice.floor_char_boundary(slice.len().min(max_bytes));
                        let text = slice.slice(..end).to_string();
                        for (columns, highlight) in line_blocks(&text, &spans) {
                            let color = highlight
                                .and_then(|highlight| colors.get(highlight))
                                .unwrap_or(text_color);
                            blocks.push((
                                Bounds::new(
                                    point(
                                        area.left() + px(MINIMAP_PADDING + columns.start as f32),
                                        area.top() + px(top),
                                    ),
                                    size(px(columns.len() as f32), px(MINIMAP_BLOCK_HEIGHT)),
                                ),
                                color.opacity(MINIMAP_ALPHA),
                            ));
                        }
                        // A line with an occurrence of the selected word: a band across the
                        // whole minimap, over its text.
                        if let Some(color) = occurrence_color
                            && editor.occurrences.query.is_some()
                            && editor.occurrences.any_in(
                                state.buffer.line_to_byte(line)
                                    ..state.buffer.line_to_byte(line + 1),
                            )
                        {
                            blocks.push((
                                Bounds::new(
                                    point(area.left(), area.top() + px(top)),
                                    size(area.size.width, px(MINIMAP_LINE as f32)),
                                ),
                                color,
                            ));
                        }
                    }
                }
                let slider = Bounds::new(
                    point(area.left(), area.top() + px(layout.slider_top as f32)),
                    size(area.size.width, px(layout.slider_height as f32)),
                );
                Minimap {
                    geometry: MinimapGeometry {
                        area,
                        slider,
                        layout,
                    },
                    blocks,
                }
            });

            // Where the find bar's matches are in the whole text: a 3 px mark per row of the
            // scrollbar track that holds one, from the cached rows of `Find::marks`.
            let mut match_marks = Vec::new();
            let mut current_mark = None;
            if editor.find_open && editor.find.query.is_some() {
                let track = Bounds::from_corners(
                    point(bounds.right() - px(EDITOR_SCROLLBAR_WIDTH), bounds.top()),
                    bounds.bottom_right(),
                );
                let rows = (f32::from(track.size.height) / MATCH_MARK_HEIGHT).max(1.0) as usize;
                let buffer = &editor.state.buffer;
                let lines = buffer.line_count();
                let mark = |row: usize| {
                    Bounds::new(
                        point(
                            track.left() + px(2.0),
                            track.top() + px(row as f32 * MATCH_MARK_HEIGHT),
                        ),
                        size(track.size.width - px(4.0), px(MATCH_MARK_HEIGHT)),
                    )
                };
                match_marks = editor
                    .find
                    .marks(rows, lines, |offset| buffer.byte_to_line(offset))
                    .iter()
                    .map(|row| mark(*row))
                    .collect();
                if !current_rects.is_empty() {
                    current_mark = Some(mark(
                        buffer.byte_to_line(selected.start) * rows / lines.max(1),
                    ));
                }
            }
            // The occurrences on the scrollbar track, as the find bar's matches.
            let mut occurrence_marks = Vec::new();
            if occurrence_color.is_some() && editor.occurrences.query.is_some() {
                let track = Bounds::from_corners(
                    point(bounds.right() - px(EDITOR_SCROLLBAR_WIDTH), bounds.top()),
                    bounds.bottom_right(),
                );
                let rows = (f32::from(track.size.height) / MATCH_MARK_HEIGHT).max(1.0) as usize;
                let buffer = &editor.state.buffer;
                let lines = buffer.line_count();
                occurrence_marks = editor
                    .occurrences
                    .marks(rows, lines, |offset| buffer.byte_to_line(offset))
                    .iter()
                    .map(|row| {
                        Bounds::new(
                            point(
                                track.left() + px(2.0),
                                track.top() + px(*row as f32 * MATCH_MARK_HEIGHT),
                            ),
                            size(track.size.width - px(4.0), px(MATCH_MARK_HEIGHT)),
                        )
                    })
                    .collect();
            }
            // The highlights on the scrollbar track, one mark per row that holds one.
            let mut highlight_marks: Vec<(Bounds<Pixels>, bool)> = Vec::new();
            if let Some(highlights) = &editor.highlights {
                let track = Bounds::from_corners(
                    point(bounds.right() - px(EDITOR_SCROLLBAR_WIDTH), bounds.top()),
                    bounds.bottom_right(),
                );
                let rows = (f32::from(track.size.height) / MATCH_MARK_HEIGHT).max(1.0) as usize;
                let buffer = &editor.state.buffer;
                let lines = buffer.line_count().max(1);
                let mut last: Option<(usize, bool)> = None;
                for highlight in &highlights.ranges {
                    let row = buffer.byte_to_line(highlight.range.start) * rows / lines;
                    if last == Some((row, highlight.write)) {
                        continue;
                    }
                    last = Some((row, highlight.write));
                    highlight_marks.push((
                        Bounds::new(
                            point(
                                track.left() + px(2.0),
                                track.top() + px(row as f32 * MATCH_MARK_HEIGHT),
                            ),
                            size(track.size.width - px(4.0), px(MATCH_MARK_HEIGHT)),
                        ),
                        highlight.write,
                    ));
                }
            }
            let state = &mut editor.state;

            let content_height = state.content_height();
            let max_scroll_y = state.max_scroll_y();
            let scrollbar = (max_scroll_y > 0.0).then(|| {
                let track = Bounds::from_corners(
                    point(bounds.right() - px(EDITOR_SCROLLBAR_WIDTH), bounds.top()),
                    bounds.bottom_right(),
                );
                let track_height = f32::from(track.size.height);
                // The height of wrapped text is an estimate, which may fall short of the screen.
                let thumb_height = ((f64::from(track_height) * f64::from(viewport.height)
                    / content_height) as f32)
                    .min(track_height * MAX_THUMB_SHARE)
                    .max(MIN_THUMB);
                let fraction = (state.scroll_y / max_scroll_y) as f32;
                let thumb_top = (track_height - thumb_height) * fraction;
                let thumb = Bounds::new(
                    point(track.left(), track.top() + px(thumb_top)),
                    size(track.size.width, px(thumb_height)),
                );
                Scrollbar { track, thumb }
            });
            // The horizontal one overlays the bottom of the text, as wide as the text area.
            let content_width = state.content_width();
            let hscrollbar = (!wrap && content_width > viewport.width).then(|| {
                let track = Bounds::from_corners(
                    point(text.left(), bounds.bottom() - px(EDITOR_SCROLLBAR_WIDTH)),
                    point(text.right(), bounds.bottom()),
                );
                let track_width = f32::from(track.size.width);
                let thumb_width =
                    (track_width * viewport.width / content_width).clamp(MIN_THUMB, track_width);
                let fraction = match state.max_scroll_x() {
                    max if max > 0.0 => state.scroll_x / max,
                    _ => 0.0,
                };
                let thumb = Bounds::new(
                    point(
                        track.left() + px((track_width - thumb_width) * fraction),
                        track.top(),
                    ),
                    size(px(thumb_width), track.size.height),
                );
                Scrollbar { track, thumb }
            });

            // The indent guides of the first row of each visible line: the following rows of a
            // wrapped line start at its left edge, where a guide would cross the text.
            let mut guide_rects = Vec::new();
            if display.indent_guides && !painted.is_empty() {
                let tab = crate::state::editor::tab_size();
                let unit = match state.indent_style() {
                    telaio_text::Indent::Spaces(count) => usize::from(count),
                    telaio_text::Indent::Tabs => tab,
                };
                let indent_of =
                    |line: usize| line_indent(state.buffer.line(line).chars().take(1024), tab);
                let mut lines: Vec<usize> = painted.iter().map(|row| row.line).collect();
                lines.dedup();
                let indents: Vec<Option<usize>> =
                    lines.iter().map(|&line| indent_of(line)).collect();
                let first = lines.first().copied().unwrap_or(0);
                let last = lines.last().copied().unwrap_or(0);
                let before = (first.saturating_sub(GUIDE_LOOKAROUND)..first)
                    .rev()
                    .find_map(indent_of);
                let line_count = state.buffer.line_count();
                let after =
                    (last + 1..(last + 1 + GUIDE_LOOKAROUND).min(line_count)).find_map(indent_of);
                let cursor = lines.iter().position(|&line| line == state.cursor.line);
                let found = guides(&indents, before, after, unit, cursor);
                let mut index = 0;
                for row in painted.iter().filter(|row| row.first) {
                    while lines.get(index).is_some_and(|&line| line != row.line) {
                        index += 1;
                    }
                    let Some(columns) = found.columns.get(index) else {
                        break;
                    };
                    for &column in columns {
                        let x = (text_left - scroll_x + char_width * column as f32).round();
                        if x < text_left {
                            continue;
                        }
                        let active = found
                            .active
                            .as_ref()
                            .is_some_and(|(at, range)| *at == column && range.contains(&index));
                        guide_rects.push((
                            Bounds::new(point(x, bounds.top() + row.y), size(px(1.0), line_height)),
                            active,
                        ));
                    }
                }
            }
            let ruler_column = state.ruler_override.unwrap_or(display.ruler);
            let ruler = (ruler_column > 0)
                .then(|| (text_left - scroll_x + char_width * ruler_column as f32).round())
                .filter(|x| *x >= text_left)
                .map(|x| Bounds::new(point(x, bounds.top()), size(px(1.0), bounds.size.height)));
            let gutter_border = (display.indent_guides && display.line_numbers).then(|| {
                Bounds::new(
                    point(gutter.right() - px(1.0), bounds.top()),
                    size(px(1.0), bounds.size.height),
                )
            });

            log::trace!(
                "editor prepaint: {} lines in {:?}",
                painted.len(),
                started.elapsed()
            );
            EditorLayout {
                gutter,
                gutter_border,
                guides: guide_rects,
                ruler,
                tag_pair: tag_rects,
                text,
                scrollbar,
                hscrollbar,
                minimap_hitbox: minimap.as_ref().map(|minimap| {
                    window.insert_hitbox(minimap.geometry.area, HitboxBehavior::Normal)
                }),
                minimap,
                line_height,
                numbers,
                git_marks,
                gutter_icons,
                fold_chevrons,
                fold_markers,
                painted,
                cursors,
                block_cursor,
                highlights: highlight_rects,
                highlight_marks,
                cursor_glyphs,
                line_backgrounds,
                current_lines,
                selection: selection_rects,
                matches: match_rects,
                current_match: current_rects,
                match_marks,
                current_mark,
                occurrences: occurrence_color.map(|color| Occurrence {
                    color,
                    alpha: if dark {
                        OCCURRENCE_ALPHA_DARK
                    } else {
                        OCCURRENCE_ALPHA_LIGHT
                    },
                    rects: occurrence_rects,
                    selected: occurrence_selected,
                    marks: occurrence_marks,
                }),
                hitbox: window.insert_hitbox(bounds, HitboxBehavior::Normal),
                text_hitbox: window.insert_hitbox(text, HitboxBehavior::Normal),
                gutter_hitbox: window.insert_hitbox(gutter, HitboxBehavior::Normal),
            }
        })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        layout: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let palette = cx.palette();
        let over_link = self.editor.read(cx).link.is_some();
        let text_cursor = if over_link {
            CursorStyle::PointingHand
        } else {
            CursorStyle::IBeam
        };
        window.set_cursor_style(text_cursor, &layout.text_hitbox);
        window.set_cursor_style(CursorStyle::Arrow, &layout.gutter_hitbox);

        window.paint_quad(fill(bounds, palette.sheet));
        // A half visible row at the top or the bottom must not spill over the title bar or the
        // status bar, so everything per row is clipped to the editor.
        let editor_mask = ContentMask { bounds };
        window.with_content_mask(Some(editor_mask), |window| {
            for (rect, color) in &layout.line_backgrounds {
                window.paint_quad(fill(*rect, *color));
            }
            for current_line in &layout.current_lines {
                window.paint_quad(fill(*current_line, palette.hover));
            }
        });

        let line_height = layout.line_height;
        window.with_content_mask(
            Some(ContentMask {
                bounds: layout.text,
            }),
            |window| {
                // The backgrounds of the decorations (a diff's changed words), under the rest.
                for painted in &layout.painted {
                    let origin = point(layout.text.left() + painted.x, bounds.top() + painted.y);
                    let _ = painted.shaped.paint_background(
                        origin,
                        line_height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
                for (rect, active) in &layout.guides {
                    let color = match active {
                        true => palette.border_strong,
                        false => palette.border,
                    };
                    window.paint_quad(fill(*rect, color));
                }
                if let Some(ruler) = layout.ruler {
                    window.paint_quad(fill(ruler, palette.border));
                }
                for rect in &layout.tag_pair {
                    window.paint_quad(
                        fill(*rect, palette.hover)
                            .corner_radii(px(2.0))
                            .border_widths(px(1.0))
                            .border_color(palette.fg_subtle),
                    );
                }
                for rect in &layout.matches {
                    window.paint_quad(
                        fill(*rect, palette.warning.opacity(MATCH_ALPHA))
                            .corner_radii(px(MATCH_RADIUS)),
                    );
                }
                if let Some(occurrence) = &layout.occurrences {
                    for rect in &occurrence.rects {
                        window.paint_quad(
                            fill(*rect, occurrence.color.opacity(occurrence.alpha))
                                .corner_radii(px(MATCH_RADIUS))
                                .border_widths(px(1.0))
                                .border_color(occurrence.color),
                        );
                    }
                }
                for (rect, write) in &layout.highlights {
                    let color = match write {
                        true => palette.warning.opacity(HIGHLIGHT_WRITE_ALPHA),
                        false => palette.info.opacity(HIGHLIGHT_READ_ALPHA),
                    };
                    window.paint_quad(fill(*rect, color).corner_radii(px(2.0)));
                }
                for rect in &layout.selection {
                    window.paint_quad(fill(*rect, palette.accent_subtle));
                }
                if let Some(occurrence) = &layout.occurrences {
                    for rect in &occurrence.selected {
                        window.paint_quad(
                            fill(*rect, transparent_black())
                                .corner_radii(px(MATCH_RADIUS))
                                .border_widths(px(1.0))
                                .border_color(occurrence.color),
                        );
                    }
                }
                for rect in &layout.current_match {
                    window.paint_quad(
                        fill(*rect, palette.warning.opacity(CURRENT_MATCH_ALPHA))
                            .corner_radii(px(MATCH_RADIUS))
                            .border_widths(px(1.0))
                            .border_color(palette.warning),
                    );
                }
                for painted in &layout.painted {
                    let origin = point(layout.text.left() + painted.x, bounds.top() + painted.y);
                    let _ = painted.shaped.paint(
                        origin,
                        line_height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
                for marker in &layout.fold_markers {
                    window.set_cursor_style(CursorStyle::PointingHand, &marker.hitbox);
                    let background = if marker.hitbox.is_hovered(window) {
                        palette.accent_subtle
                    } else {
                        palette.hover
                    };
                    window.paint_quad(fill(marker.bounds, background).corner_radii(px(4.0)));
                    let origin = marker.bounds.origin + point(px(FOLD_MARKER_PADDING), px(0.0));
                    let _ =
                        marker
                            .text
                            .paint(origin, line_height, TextAlign::Left, None, window, cx);
                }
                let cursor_color = if layout.block_cursor {
                    palette.accent.opacity(BLOCK_CURSOR_ALPHA)
                } else {
                    palette.accent
                };
                for cursor in &layout.cursors {
                    window.paint_quad(fill(*cursor, cursor_color));
                }
                for (origin, glyph) in &layout.cursor_glyphs {
                    let _ = glyph.paint(*origin, line_height, TextAlign::Left, None, window, cx);
                }
            },
        );

        // Line numbers, right aligned, never scrolled horizontally.
        let number_right = layout.gutter.right() - px(EDITOR_GUTTER_RIGHT);
        window.with_content_mask(Some(editor_mask), |window| {
            if let Some(border) = layout.gutter_border {
                window.paint_quad(fill(border, palette.border));
            }
            for (rect, color, _, open) in &layout.git_marks {
                // The mark of the open panel carries a halo.
                if *open {
                    window.paint_quad(
                        fill(rect.dilate(px(2.0)), color.opacity(0.35)).corner_radii(px(2.0)),
                    );
                }
                window.paint_quad(fill(*rect, *color));
            }
            for (icon, bounds, hitbox) in &layout.gutter_icons {
                window.set_cursor_style(CursorStyle::PointingHand, hitbox);
                let (shape, color, hover) = match icon.kind {
                    GutterIconKind::Implemented => {
                        (IconName::CircleArrowDown, palette.success, palette.hover)
                    }
                    GutterIconKind::Implements => {
                        (IconName::CircleArrowUp, palette.accent_text, palette.hover)
                    }
                    // These two do something at once, so their hover has their color.
                    GutterIconKind::Run => (
                        IconName::Play,
                        palette.success,
                        palette.success.opacity(GUTTER_RUN_HOVER),
                    ),
                    GutterIconKind::Stop => (
                        IconName::Square,
                        palette.danger,
                        palette.danger.opacity(GUTTER_RUN_HOVER),
                    ),
                };
                if hitbox.is_hovered(window) {
                    let area = bounds.dilate(px(2.0));
                    window.paint_quad(fill(area, hover).corner_radii(px(4.0)));
                }
                let _ = window.paint_svg(
                    *bounds,
                    shape.path(),
                    None,
                    TransformationMatrix::unit(),
                    color,
                    cx,
                );
            }
            for (y, number) in &layout.numbers {
                let origin = point(number_right - number.width, bounds.top() + *y);
                let _ = number.paint(origin, line_height, TextAlign::Left, None, window, cx);
            }
            for chevron in &layout.fold_chevrons {
                window.set_cursor_style(CursorStyle::PointingHand, &chevron.hitbox);
                let hovered = chevron.hitbox.is_hovered(window);
                if hovered {
                    let area = chevron.bounds.dilate(px(1.0));
                    window.paint_quad(fill(area, palette.hover).corner_radii(px(3.0)));
                }
                let icon = match chevron.folded {
                    true => IconName::ChevronRight,
                    false => IconName::ChevronDown,
                };
                let color = if hovered {
                    palette.fg
                } else {
                    palette.fg_muted
                };
                let _ = window.paint_svg(
                    chevron.bounds,
                    icon.path(),
                    None,
                    TransformationMatrix::unit(),
                    color,
                    cx,
                );
            }
        });

        if let Some(minimap) = &layout.minimap {
            if let Some(hitbox) = &layout.minimap_hitbox {
                window.set_cursor_style(CursorStyle::Arrow, hitbox);
            }
            let dragging = self.editor.read(cx).minimap_grab.is_some();
            window.with_content_mask(
                Some(ContentMask {
                    bounds: minimap.geometry.area,
                }),
                |window| {
                    for (rect, color) in &minimap.blocks {
                        window.paint_quad(fill(*rect, *color));
                    }
                    let slider = if dragging {
                        palette.pressed
                    } else {
                        palette.hover
                    };
                    window.paint_quad(fill(minimap.geometry.slider, slider));
                },
            );
        }

        // The thumbs are inset 2 px in their 10 px tracks, as the design's scrollbar.
        for scrollbar in layout.scrollbar.iter().chain(&layout.hscrollbar) {
            let thumb = Bounds::from_corners(
                scrollbar.thumb.origin + point(px(2.0), px(2.0)),
                scrollbar.thumb.bottom_right() - point(px(2.0), px(2.0)),
            );
            window.paint_quad(fill(thumb, palette.border_strong).corner_radii(px(3.0)));
        }
        if let Some(occurrence) = &layout.occurrences {
            for mark in &occurrence.marks {
                window.paint_quad(fill(*mark, occurrence.color).corner_radii(px(1.0)));
            }
        }
        for (mark, write) in &layout.highlight_marks {
            let color = if *write {
                palette.warning
            } else {
                palette.info
            };
            window.paint_quad(fill(*mark, color).corner_radii(px(1.0)));
        }
        for mark in &layout.match_marks {
            window.paint_quad(fill(*mark, palette.warning).corner_radii(px(1.0)));
        }
        if let Some(mark) = layout.current_mark {
            window.paint_quad(fill(mark, palette.accent_text).corner_radii(px(1.0)));
        }

        let text_origin = layout.text.origin;
        self.editor.update(cx, |editor, _| {
            editor.painted = std::mem::take(&mut layout.painted);
            editor.text_origin = text_origin;
            editor.line_height = line_height;
        });
        let focus_handle = self.editor.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.editor.clone()),
            cx,
        );

        self.register_mouse_handlers(layout, window);
    }
}

impl EditorElement {
    fn register_mouse_handlers(&self, layout: &EditorLayout, window: &mut Window) {
        let line_height = layout.line_height;
        let text = layout.text;
        let scrollbar = layout.scrollbar;
        let hscrollbar = layout.hscrollbar;
        let minimap = layout.minimap.as_ref().map(|minimap| minimap.geometry);
        let hitbox = layout.hitbox.clone();
        let gutter_hitbox = layout.gutter_hitbox.clone();
        // What a click folds or unfolds: the chevrons and the markers on screen.
        let fold_targets: Vec<(Bounds<Pixels>, usize)> = layout
            .fold_chevrons
            .iter()
            .map(|chevron| (chevron.bounds.dilate(px(2.0)), chevron.line))
            .chain(
                layout
                    .fold_markers
                    .iter()
                    .map(|marker| (marker.bounds, marker.line)),
            )
            .collect();
        let icon_targets: Vec<(Bounds<Pixels>, GutterIcon)> = layout
            .gutter_icons
            .iter()
            .map(|(icon, bounds, _)| (bounds.dilate(px(2.0)), icon.clone()))
            .collect();
        let icon_tips = icon_targets.clone();
        // What a click on a git change mark opens: the mark, widened to the gutter's edge and
        // to an easy height (ted #150).
        let change_targets: Vec<(Bounds<Pixels>, usize)> = layout
            .git_marks
            .iter()
            .map(|(rect, _, index, _)| {
                let left = layout.gutter.left();
                let top = rect.top() - px(2.0);
                let bottom = rect.bottom().max(rect.top() + px(4.0)) + px(2.0);
                (
                    Bounds::from_corners(point(left, top), point(rect.right() + px(3.0), bottom)),
                    *index,
                )
            })
            .collect();

        let editor = self.editor.clone();
        let wheel_hitbox = hitbox.clone();
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            // Not `is_hovered`, which is false from a key press until the mouse moves.
            if !phase.bubble() || !wheel_hitbox.should_handle_scroll(window) {
                return;
            }
            // Ctrl (Cmd on macOS) and the wheel is the app's zoom: let it go up (ted #111).
            if event.modifiers.secondary(cx) {
                return;
            }
            let delta = event.delta.pixel_delta(line_height);
            let (mut dx, dy) = (f32::from(delta.x), f32::from(delta.y));
            // Shift turns a plain wheel into horizontal scrolling.
            let dy = if event.modifiers.shift && dx == 0.0 {
                dx = dy;
                0.0
            } else {
                dy
            };
            editor.update(cx, |editor, cx| {
                let before = (editor.state.scroll_x, editor.state.scroll_y);
                editor.state.scroll_by(-dx, -dy);
                if before != (editor.state.scroll_x, editor.state.scroll_y) {
                    // The text moved from under the tooltip.
                    editor.hide_tip();
                    editor.gutter_tip = None;
                    cx.notify();
                }
            });
            cx.stop_propagation();
        });

        // A right click outside the selections moves the cursor there first, as other editors
        // do. The event goes on to the context menu, which opens on it.
        let editor = self.editor.clone();
        let right_hitbox = hitbox.clone();
        let move_hitbox = hitbox.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if !phase.bubble()
                || event.button != MouseButton::Right
                || !right_hitbox.is_hovered(window)
                || !text.contains(&event.position)
            {
                return;
            }
            editor.update(cx, |editor, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.marked = None;
                let position = editor.position_at(event.position - text.origin);
                let offset = editor.state.buffer.position_to_offset(position);
                editor.menu_offset = Some(offset);
                // The menu opens where the tooltip was.
                editor.hide_tip();
                editor.close_completion(cx);
                if !editor.state.is_selected(offset) {
                    editor.state.set_cursor(position, false);
                }
                cx.notify();
            });
        });

        let editor = self.editor.clone();
        let middle_hitbox = hitbox.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            // The middle button starts a column selection, as in IntelliJ. It never pastes the
            // primary selection.
            if !phase.bubble()
                || event.button != MouseButton::Middle
                || !middle_hitbox.is_hovered(window)
                || !text.contains(&event.position)
            {
                return;
            }
            editor.update(cx, |editor, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.marked = None;
                let start = editor.column_at(event.position - text.origin);
                editor.column_start = Some(start);
                editor.state.select_columns(start, start);
                cx.notify();
            });
            cx.stop_propagation();
        });

        let editor = self.editor.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if !phase.bubble() || event.button != MouseButton::Left || !hitbox.is_hovered(window) {
                return;
            }
            if let Some((bounds, icon)) = icon_targets
                .iter()
                .find(|(bounds, _)| bounds.contains(&event.position))
            {
                editor.update(cx, |editor, cx| {
                    editor.hide_tip();
                    editor.gutter_tip = None;
                    editor.close_completion(cx);
                    cx.emit(EditorEvent::GutterIcon {
                        id: icon.id,
                        kind: icon.kind,
                        position: bounds.bottom_left(),
                    });
                    cx.notify();
                });
                cx.stop_propagation();
                return;
            }
            if let Some((_, index)) = change_targets
                .iter()
                .find(|(bounds, _)| bounds.contains(&event.position))
            {
                editor.update(cx, |editor, cx| {
                    editor.hide_tip();
                    editor.close_completion(cx);
                    let open = editor.change_panel.as_ref().map(|panel| panel.index);
                    if open == Some(*index) {
                        editor.close_change_panel(cx);
                    } else {
                        editor.open_change_panel(*index, cx);
                    }
                });
                cx.stop_propagation();
                return;
            }
            editor.update(cx, |editor, cx| {
                editor.hide_tip();
                editor.close_completion(cx);
                editor.close_change_panel(cx);
            });
            if let Some(minimap) = minimap
                && minimap.area.contains(&event.position)
            {
                editor.update(cx, |editor, cx| {
                    if minimap.slider.contains(&event.position) {
                        editor.minimap_grab = Some(MinimapGrab {
                            grab: f64::from(event.position.y - minimap.slider.top()),
                            layout: minimap.layout,
                            top: minimap.area.top(),
                        });
                    } else {
                        // A click outside the slider centers that line.
                        let y = f64::from(event.position.y - minimap.area.top());
                        let line = minimap.layout.line_at(y);
                        let state = &mut editor.state;
                        let line_height = f64::from(state.viewport.line_height);
                        let top = f64::from(PADDING_TOP) + line as f64 * line_height;
                        let centered = top - f64::from(state.viewport.height) / 2.0;
                        state.scroll_y = centered.clamp(0.0, state.max_scroll_y());
                    }
                    cx.notify();
                });
                cx.stop_propagation();
                return;
            }
            if let Some(scrollbar) = scrollbar
                && scrollbar.track.contains(&event.position)
            {
                editor.update(cx, |editor, cx| {
                    let grab = if scrollbar.thumb.contains(&event.position) {
                        event.position.y - scrollbar.thumb.top()
                    } else {
                        scrollbar.thumb.size.height / 2.0
                    };
                    editor.thumb_grab = Some(f32::from(grab));
                    drag_thumb(editor, scrollbar, event.position.y);
                    cx.notify();
                });
                cx.stop_propagation();
                return;
            }
            if let Some(hscrollbar) = hscrollbar
                && hscrollbar.track.contains(&event.position)
            {
                editor.update(cx, |editor, cx| {
                    let grab = if hscrollbar.thumb.contains(&event.position) {
                        event.position.x - hscrollbar.thumb.left()
                    } else {
                        hscrollbar.thumb.size.width / 2.0
                    };
                    editor.hthumb_grab = Some(f32::from(grab));
                    drag_hthumb(editor, hscrollbar, event.position.x);
                    cx.notify();
                });
                cx.stop_propagation();
                return;
            }
            if let Some((_, line)) = fold_targets
                .iter()
                .find(|(bounds, _)| bounds.contains(&event.position))
            {
                editor.update(cx, |editor, cx| {
                    window.focus(&editor.focus_handle, cx);
                    editor.marked = None;
                    if editor.state.toggle_fold(*line) {
                        cx.notify();
                    }
                });
                cx.stop_propagation();
                return;
            }
            editor.update(cx, |editor, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.marked = None;
                let local = point(
                    event.position.x - text.left(),
                    event.position.y - text.top(),
                );
                let position = editor.position_at(local);
                if event.click_count == 1
                    && event.modifiers.secondary(cx)
                    && !event.modifiers.shift
                    && !event.modifiers.alt
                    && editor.link_provider.is_some()
                {
                    let offset = editor.state.buffer.position_to_offset(position);
                    let follows = editor
                        .link
                        .as_ref()
                        .is_some_and(|link| link.contains(&offset))
                        || editor
                            .link_provider
                            .as_ref()
                            .is_some_and(|provider| provider(&editor.state, offset, cx).is_some());
                    if follows {
                        editor.state.set_cursor(position, false);
                        editor.link = None;
                        cx.emit(EditorEvent::FollowLink { offset });
                        cx.notify();
                        return;
                    }
                }
                match event.click_count {
                    // Alt+click (Option+click on macOS) adds or removes a cursor.
                    1 if event.modifiers.alt && !event.modifiers.shift => {
                        editor.state.toggle_cursor(position);
                    }
                    2 => {
                        editor.state.select_word_at(position);
                        editor.vim_take_mouse_selection(cx);
                    }
                    3 => {
                        editor.state.select_line(position.line);
                        editor.vim_take_mouse_selection(cx);
                    }
                    _ => {
                        editor.state.set_cursor(position, event.modifiers.shift);
                        editor.selecting = true;
                    }
                }
                cx.notify();
            });
            cx.stop_propagation();
        });

        let editor = self.editor.clone();
        window.on_modifiers_changed(move |event: &ModifiersChangedEvent, _window, cx| {
            editor.update(cx, |editor, cx| {
                if editor.link_provider.is_none() {
                    return;
                }
                let offset = editor.pointer_offset;
                if editor.update_link(offset, event.modifiers.secondary(cx), cx) {
                    cx.notify();
                }
            });
        });

        let editor = self.editor.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if !phase.bubble() {
                return;
            }
            let over_gutter = gutter_hitbox.is_hovered(window);
            let over_text = move_hitbox.is_hovered(window);
            editor.update(cx, |editor, cx| {
                // A repaint only when it changes, so moving the pointer costs nothing otherwise.
                if editor.gutter_hovered != over_gutter {
                    editor.gutter_hovered = over_gutter;
                    cx.notify();
                }
                let tip = icon_tips
                    .iter()
                    .find(|(bounds, _)| over_gutter && bounds.contains(&event.position));
                if editor.gutter_tip.as_ref().map(|(line, ..)| *line)
                    != tip.map(|(_, icon)| icon.line)
                {
                    editor.gutter_tip = tip.map(|(bounds, icon)| {
                        (icon.line, icon.tooltip.clone().into(), bounds.origin)
                    });
                    cx.notify();
                }
                if let Some(start) = editor.column_start {
                    if event.pressed_button == Some(MouseButton::Middle) {
                        let end = editor.column_at(event.position - text.origin);
                        editor.state.select_columns(start, end);
                        editor.state.scroll_to_cursor();
                        cx.notify();
                    } else {
                        editor.column_start = None;
                    }
                    return;
                }
                if editor.selecting {
                    if event.pressed_button == Some(MouseButton::Left) {
                        let local = point(
                            event.position.x - text.left(),
                            event.position.y - text.top(),
                        );
                        let position = editor.position_at(local);
                        editor.state.set_cursor(position, true);
                        editor.state.scroll_to_cursor();
                        cx.notify();
                    } else {
                        editor.selecting = false;
                    }
                    return;
                }
                if editor.link_provider.is_some() {
                    let offset = (event.pressed_button.is_none()
                        && text.contains(&event.position)
                        && !over_gutter)
                        .then(|| {
                            let local = point(
                                event.position.x - text.left(),
                                event.position.y - text.top(),
                            );
                            let position = editor.position_at(local);
                            editor.state.buffer.position_to_offset(position)
                        });
                    if editor.update_link(offset, event.modifiers.secondary(cx), cx) {
                        cx.notify();
                    }
                }
                if event.pressed_button.is_none()
                    && (editor.hover_provider.is_some() || editor.hover.is_some())
                {
                    let offset = (text.contains(&event.position) && !over_gutter).then(|| {
                        let local = point(
                            event.position.x - text.left(),
                            event.position.y - text.top(),
                        );
                        let position = editor.position_at(local);
                        editor.state.buffer.position_to_offset(position)
                    });
                    if editor.update_hover(offset, event.position, cx) {
                        cx.notify();
                    }
                }
                if event.pressed_button.is_none() && editor.state.syntax.language.is_custom() {
                    let over = text.contains(&event.position) && !over_gutter && over_text;
                    let offset = over.then(|| {
                        let position = editor.position_at(event.position - text.origin);
                        editor.state.buffer.position_to_offset(position)
                    });
                    if editor.update_language_tip(offset, event.position, cx) {
                        cx.notify();
                    }
                }
                if let Some(grab) = editor.minimap_grab {
                    if event.pressed_button == Some(MouseButton::Left) {
                        let slider_top = f64::from(event.position.y - grab.top) - grab.grab;
                        let fraction = grab.layout.fraction_for_slider(slider_top);
                        editor.state.scroll_to_fraction(fraction);
                    } else {
                        editor.minimap_grab = None;
                    }
                    cx.notify();
                    return;
                }
                if let Some(hscrollbar) = hscrollbar
                    && editor.hthumb_grab.is_some()
                {
                    if event.pressed_button == Some(MouseButton::Left) {
                        drag_hthumb(editor, hscrollbar, event.position.x);
                    } else {
                        editor.hthumb_grab = None;
                    }
                    cx.notify();
                    return;
                }
                let Some(scrollbar) = scrollbar else { return };
                if editor.thumb_grab.is_some() {
                    if event.pressed_button == Some(MouseButton::Left) {
                        drag_thumb(editor, scrollbar, event.position.y);
                    } else {
                        editor.thumb_grab = None;
                    }
                    cx.notify();
                }
            });
        });

        let editor = self.editor.clone();
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _window, cx| {
            if phase.bubble() {
                editor.update(cx, |editor, cx| {
                    editor.thumb_grab = None;
                    editor.hthumb_grab = None;
                    if std::mem::take(&mut editor.selecting) {
                        editor.vim_take_mouse_selection(cx);
                    }
                    editor.column_start = None;
                    if editor.minimap_grab.take().is_some() {
                        cx.notify();
                    }
                });
            }
        });
    }
}

/// Scrolls so the thumb's top sits at the pointer minus where it was grabbed.
fn drag_thumb(editor: &mut EditorView, scrollbar: Scrollbar, pointer_y: Pixels) {
    let grab = editor.thumb_grab.unwrap_or(0.0);
    let range = f32::from(scrollbar.track.size.height - scrollbar.thumb.size.height);
    if range <= 0.0 {
        return;
    }
    let top = f32::from(pointer_y - scrollbar.track.top()) - grab;
    editor.state.scroll_to_fraction(f64::from(top / range));
}

/// Scrolls so the horizontal thumb's left sits at the pointer minus where it was grabbed.
fn drag_hthumb(editor: &mut EditorView, scrollbar: Scrollbar, pointer_x: Pixels) {
    let grab = editor.hthumb_grab.unwrap_or(0.0);
    let range = f32::from(scrollbar.track.size.width - scrollbar.thumb.size.width);
    if range <= 0.0 {
        return;
    }
    let left = f32::from(pointer_x - scrollbar.track.left()) - grab;
    editor.state.scroll_to_fraction_x(left / range);
}

/// The rectangles that cover the text from `start` to `end` on the painted lines, one per line,
/// built by `rect` from a line and its left and right x. A line whose break is covered shows
/// one more character's width; an empty range shows half a character.
fn range_rects(
    painted: &[PaintedLine],
    start: Position,
    end: Position,
    char_width: Pixels,
    rect: impl Fn(&PaintedLine, Pixels, Pixels) -> Bounds<Pixels>,
) -> Vec<Bounds<Pixels>> {
    let mut rects = Vec::new();
    for line in painted {
        if line.line < start.line || line.line > end.line {
            continue;
        }
        // A row of a wrapped line before the start or after the end of the range.
        if (line.line == start.line && !line.last && start.column >= line.end_column)
            || (line.line == end.line && !line.first && end.column <= line.start_column)
        {
            continue;
        }
        let x_at = |column: usize| {
            let column = column.saturating_sub(line.start_column);
            let column = column.min(line.text.len());
            line.x + line.shaped.x_for_index(expanded_index(&line.text, column))
        };
        let left = if line.line == start.line && start.column >= line.start_column {
            x_at(start.column)
        } else {
            line.x
        };
        // The range goes on past this row: to its end, and one more character's width for a
        // line break.
        let past = line.line < end.line || (!line.last && end.column >= line.end_column);
        let mut right = match past {
            false => x_at(end.column),
            true if line.last => x_at(usize::MAX) + char_width,
            true => x_at(usize::MAX),
        };
        if right <= left {
            right = left + char_width * 0.5;
        }
        rects.push(rect(line, left, right));
    }
    rects
}

#[cfg(test)]
mod tests {
    use super::{Decoration, decorations_in, wrap_entries};

    fn decoration(range: std::ops::Range<usize>) -> Decoration {
        Decoration {
            range,
            color: None,
            background: None,
            wavy_underline: None,
        }
    }

    #[test]
    fn decorations_are_cut_to_the_segment_and_made_relative() {
        let decorations = [decoration(2..5), decoration(8..14), decoration(20..22)];
        // A segment from 10 to 21: the end of the second one and the start of the third.
        assert_eq!(
            decorations_in(&decorations, 10..21),
            vec![(0..4, 1), (10..11, 2)]
        );
        assert_eq!(decorations_in(&decorations, 5..8), vec![]);
    }
    use telaio_ui::components::MenuEntry;

    #[test]
    fn the_wrap_entry_is_checked_while_the_lines_wrap() {
        for wrap in [false, true] {
            let entries = wrap_entries(wrap);
            let visible = entries.visible();
            assert_eq!(visible.len(), 1);
            let MenuEntry::Item(item) = visible[0] else {
                panic!("an item");
            };
            assert_eq!(item.is_checked(), wrap);
            assert!(!item.is_disabled());
        }
    }

    #[test]
    fn line_height_keys_round_trip() {
        for choice in super::LineHeight::ALL {
            assert_eq!(super::LineHeight::from_key(choice.key()), Some(choice));
        }
        assert_eq!(super::LineHeight::from_key("tall"), None);
        assert_eq!(super::LineHeight::default(), super::LineHeight::Normal);
    }

    #[test]
    fn line_height_rounds_to_whole_pixels() {
        use gpui_kit::px;
        assert_eq!(super::LineHeight::Normal.of(px(12.5)), px(20.0));
        assert_eq!(super::LineHeight::Compact.of(px(12.5)), px(18.0));
        assert_eq!(super::LineHeight::Relaxed.of(px(12.5)), px(23.0));
    }
}
