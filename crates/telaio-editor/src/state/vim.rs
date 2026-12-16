//! Vim key bindings (ted #163): the modes, the parser of the normal and visual mode commands and
//! what they do to an [`EditorState`]. Plain Rust, no gpui: the view turns gpui keystrokes into
//! [`VimKey`]s, hands them to [`Vim::handle`] and carries out the [`VimEffect`]s it returns.
//!
//! What is covered:
//!
//! - Modes: normal, insert, visual and visual line.
//! - Motions: `h j k l w W b B e E 0 ^ $ gg G f F t T ; , % { }`, Enter, `+`, `-`, with counts.
//! - Operators: `d c y > <` with a motion, a text object or doubled (`dd`), and counts on both.
//! - Text objects: `iw aw iW aW` and the pairs `( ) b [ ] { } B < > " ' \``, inner and around.
//! - Commands: `x X D C Y s S p P J ~ r u Ctrl+R . i a I A o O v V n N`, `/` (the find bar),
//!   `Ctrl+D` and `Ctrl+U`, registers (`"a` to `"z`, `"+` for the clipboard).
//! - The command line: `:w`, `:q`, `:q!`, `:wq`, `:x` and `:<line>`.
//!
//! Not covered (ted #163 follow up): macros, marks, `:s`, visual block, the `g` commands other
//! than `gg`.
//!
//! Each change (a command and, when it enters insert mode, what is typed until Escape) is one
//! undo step, and `.` repeats it.

use std::cell::RefCell;
use std::collections::HashMap;

use telaio_text::{Position, Selection};

use super::editor::{EditorState, display_column};

/// The mode of a Vim editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VimMode {
    Normal,
    Insert,
    Visual,
    VisualLine,
}

/// A key as Vim reads it. Keys with Alt or Cmd, and Ctrl keys Vim does not use, never become one:
/// they keep their usual meaning in the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VimKey {
    Char(char),
    Ctrl(char),
    Escape,
    Enter,
    Backspace,
    Delete,
    Tab,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
}

/// What the app does for the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VimCommand {
    /// `:w`
    Write,
    /// `:q`: closes the document, asking first when it has unsaved changes.
    Quit,
    /// `:q!`: closes the document without saving.
    ForceQuit,
    /// `:wq` and `:x`
    WriteQuit,
}

/// What [`Vim::handle`] asks the view to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VimEffect {
    Command(VimCommand),
    /// `/`: open the find bar.
    OpenFind,
    /// `n` (`true`) and `N` (`false`): the next or previous match of the find bar's text.
    FindNext(bool),
    /// Put this text on the system clipboard (`"+y`).
    Clipboard(String),
}

/// The result of one key.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct VimOutcome {
    /// Whether Vim took the key. When not, the app handles it as usual (typing in insert mode,
    /// Ctrl+S anywhere).
    pub handled: bool,
    pub effects: Vec<VimEffect>,
}

impl VimOutcome {
    fn handled() -> Self {
        Self {
            handled: true,
            effects: Vec::new(),
        }
    }

    fn with(effect: VimEffect) -> Self {
        Self {
            handled: true,
            effects: vec![effect],
        }
    }
}

/// The text of a register and whether it holds whole lines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Register {
    text: String,
    linewise: bool,
}

thread_local! {
    /// The registers, shared by every editor as in Vim. The editors all live on the main
    /// thread; each test thread gets its own.
    static REGISTERS: RefCell<HashMap<char, Register>> = RefCell::new(HashMap::new());
}

fn register_get(name: char) -> Option<Register> {
    REGISTERS.with(|registers| registers.borrow().get(&name).cloned())
}

fn register_set(name: char, register: Register) {
    REGISTERS.with(|registers| registers.borrow_mut().insert(name, register));
}

/// How a motion's range is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Span {
    /// Up to the target, without it (`w`, `b`).
    Exclusive,
    /// Up to the target, with it (`e`, `$`, `f`).
    Inclusive,
    /// Whole lines (`j`, `G`).
    Linewise,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Motion {
    Left,
    Right,
    Up,
    Down,
    WordStart(bool),
    WordBack(bool),
    WordEnd(bool),
    LineStart,
    FirstNonBlank,
    LineEnd,
    /// `gg`: the first line, or line `count`.
    FileStart,
    /// `G`: the last line, or line `count`.
    FileEnd,
    Find(FindKind, char),
    RepeatFind(bool),
    MatchPair,
    ParagraphForward,
    ParagraphBack,
    NextLine,
    PreviousLine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FindKind {
    /// `f`: to the character.
    To,
    /// `t`: just before it.
    Till,
    /// `F`
    BackTo,
    /// `T`
    BackTill,
}

impl FindKind {
    fn reversed(self) -> Self {
        match self {
            Self::To => Self::BackTo,
            Self::Till => Self::BackTill,
            Self::BackTo => Self::To,
            Self::BackTill => Self::Till,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Operator {
    Delete,
    Change,
    Yank,
    Indent,
    Outdent,
}

impl Operator {
    fn from_char(ch: char) -> Option<Self> {
        Some(match ch {
            'd' => Self::Delete,
            'c' => Self::Change,
            'y' => Self::Yank,
            '>' => Self::Indent,
            '<' => Self::Outdent,
            _ => return None,
        })
    }

    fn char(self) -> char {
        match self {
            Self::Delete => 'd',
            Self::Change => 'c',
            Self::Yank => 'y',
            Self::Indent => '>',
            Self::Outdent => '<',
        }
    }
}

/// A text object: `iw`, `a(`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Object {
    around: bool,
    kind: char,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Motion(Motion),
    Object(Object),
    /// The operator doubled: `dd`, `cc`.
    Lines,
}

/// A whole command of the normal or the visual mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    Move(Motion),
    Operate(Operator, Target),
    /// `o`, `v`, `V`, `x`... the key itself.
    Key(char),
    Ctrl(char),
    Replace(char),
    /// A text object in visual mode: extends the selection.
    Select(Object),
}

/// What the parser makes of the keys so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Parse {
    /// More keys are needed.
    Pending,
    /// Not a command: the keys are dropped.
    Invalid,
    Done {
        register: Option<char>,
        count: Option<usize>,
        command: Command,
    },
}

/// Reads the keys of a command: `["x][count]command`.
fn parse(keys: &[VimKey], visual: bool) -> Parse {
    let mut rest = keys;
    let mut register = None;
    if let [VimKey::Char('"'), tail @ ..] = rest {
        match tail {
            [] => return Parse::Pending,
            [VimKey::Char(name), tail @ ..] if valid_register(*name) => {
                register = Some(*name);
                rest = tail;
            }
            _ => return Parse::Invalid,
        }
    }
    let (count, rest) = take_count(rest);
    let Some((&first, tail)) = rest.split_first() else {
        return Parse::Pending;
    };
    let done = |command| Parse::Done {
        register,
        count,
        command,
    };
    match first {
        VimKey::Ctrl(ch @ ('r' | 'd' | 'u')) => return done(Command::Ctrl(ch)),
        VimKey::Ctrl(_) => return Parse::Invalid,
        _ => {}
    }
    match parse_motion(first, tail) {
        MotionParse::Pending => return Parse::Pending,
        MotionParse::Done(motion, extra) => {
            return if extra.is_empty() {
                done(Command::Move(motion))
            } else {
                Parse::Invalid
            };
        }
        MotionParse::None => {}
    }
    let VimKey::Char(ch) = first else {
        return Parse::Invalid;
    };
    if visual {
        return match ch {
            'i' | 'a' => match tail {
                [] => Parse::Pending,
                [VimKey::Char(kind)] if is_object(*kind) => done(Command::Select(Object {
                    around: ch == 'a',
                    kind: *kind,
                })),
                _ => Parse::Invalid,
            },
            'r' => match tail {
                [] => Parse::Pending,
                [VimKey::Char(with)] => done(Command::Replace(*with)),
                _ => Parse::Invalid,
            },
            _ if tail.is_empty() => done(Command::Key(ch)),
            _ => Parse::Invalid,
        };
    }
    if let Some(operator) = Operator::from_char(ch) {
        let (inner_count, tail) = take_count(tail);
        let count = match (count, inner_count) {
            (Some(a), Some(b)) => Some(a * b),
            (a, b) => a.or(b),
        };
        let Some((&next, after)) = tail.split_first() else {
            return Parse::Pending;
        };
        let operate = |target| Parse::Done {
            register,
            count,
            command: Command::Operate(operator, target),
        };
        if next == VimKey::Char(operator.char()) {
            return if after.is_empty() {
                operate(Target::Lines)
            } else {
                Parse::Invalid
            };
        }
        if let VimKey::Char(around @ ('i' | 'a')) = next {
            return match after {
                [] => Parse::Pending,
                [VimKey::Char(kind)] if is_object(*kind) => operate(Target::Object(Object {
                    around: around == 'a',
                    kind: *kind,
                })),
                _ => Parse::Invalid,
            };
        }
        return match parse_motion(next, after) {
            MotionParse::Pending => Parse::Pending,
            MotionParse::Done(motion, []) => operate(Target::Motion(motion)),
            _ => Parse::Invalid,
        };
    }
    match ch {
        'r' => match tail {
            [] => Parse::Pending,
            [VimKey::Char(with)] => done(Command::Replace(*with)),
            _ => Parse::Invalid,
        },
        'x' | 'X' | 'D' | 'C' | 'Y' | 's' | 'S' | 'p' | 'P' | 'J' | '~' | 'u' | '.' | 'i' | 'a'
        | 'I' | 'A' | 'o' | 'O' | 'v' | 'V' | ':' | '/' | 'n' | 'N'
            if tail.is_empty() =>
        {
            done(Command::Key(ch))
        }
        _ => Parse::Invalid,
    }
}

fn valid_register(name: char) -> bool {
    name.is_ascii_lowercase() || matches!(name, '"' | '+' | '*' | '0')
}

fn is_object(kind: char) -> bool {
    matches!(
        kind,
        'w' | 'W' | '(' | ')' | 'b' | '[' | ']' | '{' | '}' | 'B' | '<' | '>' | '"' | '\'' | '`'
    )
}

/// A count at the start of `keys` (a `0` alone is a motion, not a count).
fn take_count(keys: &[VimKey]) -> (Option<usize>, &[VimKey]) {
    let mut count: Option<usize> = None;
    let mut rest = keys;
    while let [VimKey::Char(ch @ '0'..='9'), tail @ ..] = rest {
        if *ch == '0' && count.is_none() {
            break;
        }
        let digit = *ch as usize - '0' as usize;
        count = Some(count.unwrap_or(0).saturating_mul(10).saturating_add(digit));
        rest = tail;
    }
    (count, rest)
}

enum MotionParse<'a> {
    None,
    Pending,
    Done(Motion, &'a [VimKey]),
}

fn parse_motion(first: VimKey, tail: &[VimKey]) -> MotionParse<'_> {
    let motion = match first {
        VimKey::Left | VimKey::Backspace => Motion::Left,
        VimKey::Right => Motion::Right,
        VimKey::Up => Motion::Up,
        VimKey::Down => Motion::Down,
        VimKey::Home => Motion::LineStart,
        VimKey::End => Motion::LineEnd,
        VimKey::Enter => Motion::NextLine,
        VimKey::Char(ch) => match ch {
            'h' => Motion::Left,
            'l' | ' ' => Motion::Right,
            'k' => Motion::Up,
            'j' => Motion::Down,
            'w' => Motion::WordStart(false),
            'W' => Motion::WordStart(true),
            'b' => Motion::WordBack(false),
            'B' => Motion::WordBack(true),
            'e' => Motion::WordEnd(false),
            'E' => Motion::WordEnd(true),
            '0' => Motion::LineStart,
            '^' => Motion::FirstNonBlank,
            '$' => Motion::LineEnd,
            'G' => Motion::FileEnd,
            ';' => Motion::RepeatFind(false),
            ',' => Motion::RepeatFind(true),
            '%' => Motion::MatchPair,
            '}' => Motion::ParagraphForward,
            '{' => Motion::ParagraphBack,
            '+' => Motion::NextLine,
            '-' => Motion::PreviousLine,
            'g' => {
                return match tail.split_first() {
                    None => MotionParse::Pending,
                    Some((VimKey::Char('g'), rest)) => MotionParse::Done(Motion::FileStart, rest),
                    Some(_) => MotionParse::None,
                };
            }
            'f' | 't' | 'F' | 'T' => {
                let kind = match ch {
                    'f' => FindKind::To,
                    't' => FindKind::Till,
                    'F' => FindKind::BackTo,
                    _ => FindKind::BackTill,
                };
                return match tail.split_first() {
                    None => MotionParse::Pending,
                    Some((VimKey::Char(target), rest)) => {
                        MotionParse::Done(Motion::Find(kind, *target), rest)
                    }
                    Some(_) => MotionParse::None,
                };
            }
            _ => return MotionParse::None,
        },
        _ => return MotionParse::None,
    };
    MotionParse::Done(motion, tail)
}

/// The Vim state of one editor.
#[derive(Debug, Clone)]
pub struct Vim {
    mode: VimMode,
    /// The keys of the command being typed.
    keys: Vec<VimKey>,
    /// The command line after `:`, while it is open.
    command_line: Option<String>,
    /// Where visual mode started, as a byte offset.
    visual_anchor: usize,
    /// Where the visual selection's moving end is, as a byte offset.
    visual_head: usize,
    /// The display column `j` and `k` keep.
    preferred_column: Option<usize>,
    last_find: Option<(FindKind, char)>,
    /// The keys of the last change, for `.`.
    last_change: Vec<VimKey>,
    /// The keys of the change being made (its command, then what is typed in insert mode).
    recording: Option<Vec<VimKey>>,
    /// The undo depth when the current change started, to make it one step.
    change_depth: Option<usize>,
    /// Set while `.` replays keys, so they are not recorded again.
    replaying: bool,
}

impl Default for Vim {
    fn default() -> Self {
        Self::new()
    }
}

impl Vim {
    pub fn new() -> Self {
        Self {
            mode: VimMode::Normal,
            keys: Vec::new(),
            command_line: None,
            visual_anchor: 0,
            visual_head: 0,
            preferred_column: None,
            last_find: None,
            last_change: Vec::new(),
            recording: None,
            change_depth: None,
            replaying: false,
        }
    }

    pub fn mode(&self) -> VimMode {
        self.mode
    }

    /// The keys of the command being typed, as shown beside the mode ("2d", "\"a").
    pub fn pending(&self) -> String {
        self.keys.iter().map(|key| key_text(*key)).collect()
    }

    /// The command line after `:`, while it is open.
    pub fn command_line(&self) -> Option<&str> {
        self.command_line.as_deref()
    }

    /// Where to draw the block cursor in visual mode (the moving end of the selection), `None`
    /// in the other modes, where it is the editor's own cursor.
    pub fn visual_cursor(&self, state: &EditorState) -> Option<Position> {
        matches!(self.mode, VimMode::Visual | VimMode::VisualLine)
            .then(|| state.buffer.offset_to_position(self.visual_head))
    }

    /// Whether the cursor is a block (normal and visual mode) rather than a bar (insert).
    pub fn block_cursor(&self) -> bool {
        self.mode != VimMode::Insert
    }

    /// Back to normal mode with nothing pending, the cursor on a character: when Vim is turned
    /// on, or the document changes under it.
    pub fn reset(&mut self, state: &mut EditorState) {
        self.mode = VimMode::Normal;
        self.keys.clear();
        self.command_line = None;
        self.recording = None;
        self.change_depth = None;
        state.collapse_cursors();
        let cursor = state.cursor;
        state.set_cursor(cursor, false);
        clamp_normal(state);
    }

    /// Handles one key. `clipboard` is the system clipboard's text, read by the view only for a
    /// key that may paste it.
    pub fn handle(
        &mut self,
        key: VimKey,
        state: &mut EditorState,
        clipboard: Option<String>,
    ) -> VimOutcome {
        if let Some(line) = self.command_line.as_mut() {
            return match key {
                VimKey::Escape => {
                    self.command_line = None;
                    VimOutcome::handled()
                }
                VimKey::Backspace => {
                    if line.pop().is_none() {
                        self.command_line = None;
                    }
                    VimOutcome::handled()
                }
                VimKey::Enter => {
                    let line = self.command_line.take().unwrap_or_default();
                    self.run_command_line(line.trim(), state)
                }
                VimKey::Char(ch) => {
                    line.push(ch);
                    VimOutcome::handled()
                }
                _ => VimOutcome::handled(),
            };
        }
        match self.mode {
            VimMode::Insert => self.handle_insert(key, state),
            VimMode::Normal | VimMode::Visual | VimMode::VisualLine => {
                self.handle_command_key(key, state, clipboard)
            }
        }
    }

    fn handle_insert(&mut self, key: VimKey, state: &mut EditorState) -> VimOutcome {
        if matches!(key, VimKey::Escape | VimKey::Ctrl('[')) {
            self.leave_insert(state);
            return VimOutcome::handled();
        }
        // Typing goes on as usual; it is only recorded for `.`.
        if let Some(recording) = self.recording.as_mut() {
            recording.push(key);
        }
        VimOutcome::default()
    }

    fn leave_insert(&mut self, state: &mut EditorState) {
        self.mode = VimMode::Normal;
        state.collapse_cursors();
        if state.cursor.column > 0 {
            let line = state.buffer.line(state.cursor.line).to_string();
            let column = previous_boundary(&line, state.cursor.column);
            state.set_cursor(Position::new(state.cursor.line, column), false);
        } else {
            let cursor = state.cursor;
            state.set_cursor(cursor, false);
        }
        self.finish_change(state);
    }

    /// Ends the change being made: one undo step, and the keys for `.`.
    fn finish_change(&mut self, state: &mut EditorState) {
        if let Some(depth) = self.change_depth.take() {
            state.history.squash_since(depth, &state.buffer);
        }
        if let Some(mut keys) = self.recording.take()
            && !self.replaying
        {
            keys.push(VimKey::Escape);
            self.last_change = keys;
        }
    }

    fn handle_command_key(
        &mut self,
        key: VimKey,
        state: &mut EditorState,
        clipboard: Option<String>,
    ) -> VimOutcome {
        if matches!(key, VimKey::Escape | VimKey::Ctrl('[')) {
            let had_keys = !self.keys.is_empty();
            self.keys.clear();
            if matches!(self.mode, VimMode::Visual | VimMode::VisualLine) {
                self.leave_visual(state);
                return VimOutcome::handled();
            }
            // A plain Escape in normal mode is the app's (closing the find bar, the extra
            // cursors).
            return if had_keys {
                VimOutcome::handled()
            } else {
                VimOutcome::default()
            };
        }
        if matches!(key, VimKey::Tab | VimKey::Delete) && self.keys.is_empty() {
            if key == VimKey::Delete {
                self.keys.push(VimKey::Char('x'));
            } else {
                return VimOutcome::handled();
            }
        } else {
            self.keys.push(key);
        }
        let visual = self.mode != VimMode::Normal;
        match parse(&self.keys, visual) {
            Parse::Pending => VimOutcome::handled(),
            Parse::Invalid => {
                self.keys.clear();
                VimOutcome::handled()
            }
            Parse::Done {
                register,
                count,
                command,
            } => {
                let keys = std::mem::take(&mut self.keys);
                if visual {
                    self.run_visual(command, register, count, state, clipboard)
                } else {
                    self.run_normal(command, register, count, keys, state, clipboard)
                }
            }
        }
    }

    // ---------------------------------------------------------------- normal mode

    fn run_normal(
        &mut self,
        command: Command,
        register: Option<char>,
        count: Option<usize>,
        keys: Vec<VimKey>,
        state: &mut EditorState,
        clipboard: Option<String>,
    ) -> VimOutcome {
        let n = count.unwrap_or(1).max(1);
        let is_change = match command {
            Command::Operate(Operator::Yank, _) => false,
            Command::Operate(..) | Command::Replace(_) => true,
            Command::Key(ch) => "xXDCsSpPJ~iaIAoO".contains(ch),
            _ => false,
        };
        if is_change && state.read_only {
            return VimOutcome::handled();
        }
        if is_change && !self.replaying {
            self.recording = Some(keys);
        }
        if is_change {
            self.change_depth = Some(state.history.depth());
            state.history.break_group();
        }
        let mut outcome = VimOutcome::handled();
        match command {
            Command::Move(motion) => {
                if let Some((target, _)) = self.motion_target(state, motion, count, false) {
                    self.move_to(state, target, motion);
                }
            }
            Command::Operate(operator, target) => {
                if let Some(effect) = self.operate(state, operator, target, count, register) {
                    outcome.effects.push(effect);
                }
            }
            Command::Replace(with) => {
                let cursor = state.cursor;
                let line = state.buffer.line(cursor.line).to_string();
                let chars: Vec<(usize, char)> = line[cursor.column..].char_indices().collect();
                if chars.len() >= n {
                    let start = state.buffer.position_to_offset(cursor);
                    let end = chars
                        .get(n)
                        .map_or(line.len() - cursor.column, |(at, _)| *at);
                    let text: String = std::iter::repeat_n(with, n).collect();
                    replace_range(state, start..start + end, &text);
                    let last = start + text.len() - with.len_utf8();
                    set_offset(state, last);
                }
            }
            Command::Ctrl('r') => {
                for _ in 0..n {
                    state.redo();
                }
                clamp_normal(state);
            }
            Command::Ctrl(ch @ ('d' | 'u')) => {
                let half = (state.viewport.lines_per_page() / 2).max(1);
                let line = if ch == 'd' {
                    (state.cursor.line + half).min(state.buffer.line_count() - 1)
                } else {
                    state.cursor.line.saturating_sub(half)
                };
                state.scroll_lines(if ch == 'd' {
                    half as f32
                } else {
                    -(half as f32)
                });
                let column = first_non_blank(&state.buffer.line(line).to_string());
                state.set_cursor(Position::new(line, column), false);
                state.scroll_to_cursor();
            }
            Command::Key(ch) => {
                if let Some(effect) = self.run_key(ch, n, count, register, state, clipboard) {
                    outcome.effects.push(effect);
                }
            }
            Command::Ctrl(_) | Command::Select(_) => {}
        }
        if is_change && self.mode == VimMode::Normal {
            self.finish_change(state);
        }
        if self.mode == VimMode::Normal {
            clamp_normal(state);
        }
        outcome
    }

    fn run_key(
        &mut self,
        ch: char,
        n: usize,
        count: Option<usize>,
        register: Option<char>,
        state: &mut EditorState,
        clipboard: Option<String>,
    ) -> Option<VimEffect> {
        let cursor = state.cursor;
        let line = state.buffer.line(cursor.line).to_string();
        let offset = state.buffer.position_to_offset(cursor);
        match ch {
            'x' | 'X' => {
                let motion = if ch == 'x' {
                    Motion::Right
                } else {
                    Motion::Left
                };
                if ch == 'x' && line.is_empty() {
                    return None;
                }
                return self.operate(
                    state,
                    Operator::Delete,
                    Target::Motion(motion),
                    count,
                    register,
                );
            }
            'D' | 'C' => {
                let operator = if ch == 'D' {
                    Operator::Delete
                } else {
                    Operator::Change
                };
                return self.operate(
                    state,
                    operator,
                    Target::Motion(Motion::LineEnd),
                    count,
                    register,
                );
            }
            'Y' => {
                return self.operate(state, Operator::Yank, Target::Lines, count, register);
            }
            's' => {
                if line.is_empty() {
                    self.enter_insert(state);
                    return None;
                }
                return self.operate(
                    state,
                    Operator::Change,
                    Target::Motion(Motion::Right),
                    count,
                    register,
                );
            }
            'S' => {
                return self.operate(state, Operator::Change, Target::Lines, count, register);
            }
            'p' | 'P' => self.put(state, ch == 'p', n, register, clipboard),
            'J' => join_lines(state, n.max(2)),
            '~' => {
                let chars: Vec<(usize, char)> = line[cursor.column..].char_indices().collect();
                let end = chars
                    .get(n)
                    .map_or(line.len(), |(at, _)| cursor.column + at);
                if end > cursor.column {
                    let text: String = line[cursor.column..end].chars().map(toggle_case).collect();
                    replace_range(state, offset..offset + (end - cursor.column), &text);
                    let line = state.buffer.line(cursor.line).to_string();
                    let column = if end < line.len() {
                        end
                    } else {
                        previous_boundary(&line, line.len())
                    };
                    state.set_cursor(Position::new(cursor.line, column), false);
                }
            }
            'u' => {
                for _ in 0..n {
                    state.undo();
                }
            }
            '.' => self.repeat(state, count),
            'i' => self.enter_insert(state),
            'a' => {
                let column = if line.is_empty() {
                    0
                } else {
                    next_boundary(&line, cursor.column)
                };
                state.set_cursor(Position::new(cursor.line, column), false);
                self.enter_insert(state);
            }
            'I' => {
                state.set_cursor(Position::new(cursor.line, first_non_blank(&line)), false);
                self.enter_insert(state);
            }
            'A' => {
                state.set_cursor(Position::new(cursor.line, line.len()), false);
                self.enter_insert(state);
            }
            'o' | 'O' => {
                state.insert_line(ch == 'O');
                self.enter_insert(state);
            }
            'v' | 'V' => {
                self.mode = if ch == 'v' {
                    VimMode::Visual
                } else {
                    VimMode::VisualLine
                };
                self.visual_anchor = offset;
                self.visual_head = offset;
                self.show_visual(state);
            }
            ':' => self.command_line = Some(String::new()),
            '/' => return Some(VimEffect::OpenFind),
            'n' | 'N' => return Some(VimEffect::FindNext(ch == 'n')),
            _ => {}
        }
        None
    }

    fn enter_insert(&mut self, state: &mut EditorState) {
        if state.read_only {
            return;
        }
        self.mode = VimMode::Insert;
        state.history.break_group();
    }

    /// `.`: the keys of the last change again, with a new count if one is given.
    fn repeat(&mut self, state: &mut EditorState, count: Option<usize>) {
        let mut keys = self.last_change.clone();
        if keys.is_empty() {
            return;
        }
        if let Some(count) = count {
            // Drop the old count (after a register) and put the new one first.
            let skip = if keys.first() == Some(&VimKey::Char('"')) {
                2
            } else {
                0
            };
            let (register, rest) = keys.split_at(skip.min(keys.len()));
            let (_, rest) = take_count(rest);
            let mut new: Vec<VimKey> = register.to_vec();
            new.extend(count.to_string().chars().map(VimKey::Char));
            new.extend_from_slice(rest);
            keys = new;
        }
        self.replaying = true;
        // Repeat is itself one change.
        let depth = state.history.depth();
        let keys_for_last = keys.clone();
        for key in keys {
            if self.mode == VimMode::Insert && key != VimKey::Escape {
                replay_insert(state, key);
            } else {
                self.handle(key, state, None);
            }
        }
        if self.mode == VimMode::Insert {
            self.leave_insert(state);
        }
        state.history.squash_since(depth, &state.buffer);
        self.replaying = false;
        self.last_change = keys_for_last;
    }

    /// `p` and `P`.
    fn put(
        &mut self,
        state: &mut EditorState,
        after: bool,
        n: usize,
        register: Option<char>,
        clipboard: Option<String>,
    ) {
        let register = match register {
            Some('+' | '*') => clipboard.map(|text| Register {
                linewise: text.ends_with('\n'),
                text,
            }),
            Some(name) => register_get(name),
            None => register_get('"'),
        };
        let Some(register) = register else {
            return;
        };
        let cursor = state.cursor;
        let ending = state.buffer.line_ending().as_str().to_string();
        if register.linewise {
            let body = register.text.repeat(n);
            let line = if after { cursor.line + 1 } else { cursor.line };
            let at = if line >= state.buffer.line_count() {
                // After the last line: a line break first.
                let end = state.buffer.len();
                let body = body.strip_suffix('\n').unwrap_or(&body);
                let body = body.strip_suffix('\r').unwrap_or(body);
                replace_range(state, end..end, &format!("{ending}{body}"));
                end + ending.len()
            } else {
                let at = state.buffer.line_to_byte(line);
                replace_range(state, at..at, &body);
                at
            };
            let first = state.buffer.offset_to_position(at).line;
            let text = state.buffer.line(first).to_string();
            state.set_cursor(Position::new(first, first_non_blank(&text)), false);
        } else {
            let line = state.buffer.line(cursor.line).to_string();
            let column = if after && !line.is_empty() {
                next_boundary(&line, cursor.column)
            } else {
                cursor.column
            };
            let at = state
                .buffer
                .position_to_offset(Position::new(cursor.line, column));
            let body = register.text.repeat(n);
            replace_range(state, at..at, &body);
            let last = body
                .char_indices()
                .last()
                .map_or(at, |(index, _)| at + index);
            set_offset(state, last);
        }
    }

    // ---------------------------------------------------------------- operators

    /// Runs `operator` over `target` from the cursor. Returns the clipboard effect of `"+y`.
    fn operate(
        &mut self,
        state: &mut EditorState,
        operator: Operator,
        target: Target,
        count: Option<usize>,
        register: Option<char>,
    ) -> Option<VimEffect> {
        let n = count.unwrap_or(1).max(1);
        let cursor = state.cursor;
        let (start, end, linewise) = match target {
            Target::Lines => {
                let last = (cursor.line + n - 1).min(state.buffer.line_count() - 1);
                (cursor.line, last, true)
            }
            Target::Motion(motion) => {
                // `cw` on a word changes to its end, as `ce`.
                let motion = match motion {
                    Motion::WordStart(big)
                        if operator == Operator::Change && !on_blank(state, cursor) =>
                    {
                        Motion::WordEnd(big)
                    }
                    other => other,
                };
                let (target, span) = self.motion_target(state, motion, count, true)?;
                let here = state.buffer.position_to_offset(cursor);
                let there = state.buffer.position_to_offset(target);
                if span == Span::Linewise {
                    let (a, b) = (cursor.line.min(target.line), cursor.line.max(target.line));
                    (a, b, true)
                } else {
                    let (mut from, mut to) = (here.min(there), here.max(there));
                    if span == Span::Inclusive {
                        to = next_offset(state, to);
                    } else if let Motion::WordEnd(_) = motion {
                        // `cw` turned into `ce` is inclusive too.
                        to = next_offset(state, to);
                    }
                    // An exclusive motion that ends at the start of a later line stops at the
                    // end of the line before it (`dw` on the last word of a line).
                    if span == Span::Exclusive {
                        let end_position = state.buffer.offset_to_position(to);
                        let start_position = state.buffer.offset_to_position(from);
                        if end_position.column == 0 && end_position.line > start_position.line {
                            let previous = end_position.line - 1;
                            to = state.buffer.line_to_byte(previous)
                                + state.buffer.line_len(previous);
                        }
                    }
                    from = from.min(to);
                    return self.operate_chars(state, operator, from..to, register);
                }
            }
            Target::Object(object) => {
                let range = object_range(state, object)?;
                if object.kind.eq_ignore_ascii_case(&'w')
                    || !matches!(operator, Operator::Indent | Operator::Outdent)
                {
                    return self.operate_chars(state, operator, range, register);
                }
                let a = state.buffer.offset_to_position(range.start).line;
                let b = state.buffer.offset_to_position(range.end).line;
                (a, b, true)
            }
        };
        debug_assert!(linewise);
        self.operate_lines(state, operator, start, end, register)
    }

    fn operate_chars(
        &mut self,
        state: &mut EditorState,
        operator: Operator,
        range: std::ops::Range<usize>,
        register: Option<char>,
    ) -> Option<VimEffect> {
        let text = state.buffer.text_in(range.clone());
        let effect = store(register, operator, text, false);
        match operator {
            Operator::Yank => set_offset(state, range.start),
            Operator::Delete => {
                replace_range(state, range.clone(), "");
                set_offset(state, range.start);
            }
            Operator::Change => {
                replace_range(state, range.clone(), "");
                set_offset(state, range.start);
                self.enter_insert(state);
            }
            Operator::Indent | Operator::Outdent => {
                let a = state.buffer.offset_to_position(range.start).line;
                let b = state.buffer.offset_to_position(range.end).line;
                return self.operate_lines(state, operator, a, b, register);
            }
        }
        effect
    }

    fn operate_lines(
        &mut self,
        state: &mut EditorState,
        operator: Operator,
        first: usize,
        last: usize,
        register: Option<char>,
    ) -> Option<VimEffect> {
        let line_count = state.buffer.line_count();
        let start = state.buffer.line_to_byte(first);
        let end = state.buffer.line_to_byte((last + 1).min(line_count));
        let mut text = state.buffer.text_in(start..end);
        if last + 1 >= line_count {
            text.push_str(state.buffer.line_ending().as_str());
        }
        let effect = store(register, operator, text, true);
        match operator {
            Operator::Yank => {
                let column = state.cursor.column;
                if state.cursor.line > first {
                    state.set_cursor(Position::new(first, column), false);
                }
            }
            Operator::Delete => {
                // The last line takes the line break before it.
                let (from, to) = if last + 1 >= line_count && first > 0 {
                    let previous = first - 1;
                    (
                        state.buffer.line_to_byte(previous) + state.buffer.line_len(previous),
                        state.buffer.len(),
                    )
                } else {
                    (start, end)
                };
                replace_range(state, from..to, "");
                let line = first.min(state.buffer.line_count() - 1);
                let text = state.buffer.line(line).to_string();
                state.set_cursor(Position::new(line, first_non_blank(&text)), false);
            }
            Operator::Change => {
                let first_text = state.buffer.line(first).to_string();
                let indent = &first_text[..first_non_blank(&first_text)];
                let last_end = state.buffer.line_to_byte(last) + state.buffer.line_len(last);
                let indent = indent.to_string();
                replace_range(state, start..last_end, &indent);
                state.set_cursor(Position::new(first, indent.len()), false);
                self.enter_insert(state);
            }
            Operator::Indent | Operator::Outdent => {
                let last_len = state.buffer.line_len(last);
                state.set_selection(Selection {
                    anchor: start,
                    head: state.buffer.line_to_byte(last) + last_len,
                });
                if operator == Operator::Indent {
                    state.indent_lines();
                } else {
                    state.outdent();
                }
                let text = state.buffer.line(first).to_string();
                state.set_cursor(Position::new(first, first_non_blank(&text)), false);
            }
        }
        effect
    }

    // ---------------------------------------------------------------- motions

    /// Where `motion` goes from the cursor, and how its range is taken.
    fn motion_target(
        &mut self,
        state: &EditorState,
        motion: Motion,
        count: Option<usize>,
        for_operator: bool,
    ) -> Option<(Position, Span)> {
        let n = count.unwrap_or(1).max(1);
        let cursor = state.cursor;
        let line_count = state.buffer.line_count();
        let text = state.buffer.line(cursor.line).to_string();
        Some(match motion {
            Motion::Left => {
                let mut column = cursor.column;
                for _ in 0..n {
                    column = previous_boundary(&text, column);
                }
                (Position::new(cursor.line, column), Span::Exclusive)
            }
            Motion::Right => {
                let mut column = cursor.column;
                for _ in 0..n {
                    column = next_boundary(&text, column);
                }
                if !for_operator {
                    column = column.min(previous_boundary(&text, text.len()));
                }
                (Position::new(cursor.line, column), Span::Exclusive)
            }
            Motion::Up | Motion::Down | Motion::NextLine | Motion::PreviousLine => {
                let down = matches!(motion, Motion::Down | Motion::NextLine);
                let display = state.folds.display_line(cursor.line);
                let last_display = state.folds.display_line(line_count - 1);
                let target = if down {
                    (display + n).min(last_display)
                } else {
                    display.saturating_sub(n)
                };
                let line = state.folds.buffer_line(target);
                let line_text = state.buffer.line(line).to_string();
                let column = if matches!(motion, Motion::NextLine | Motion::PreviousLine) {
                    first_non_blank(&line_text)
                } else {
                    let wanted = *self
                        .preferred_column
                        .get_or_insert_with(|| display_column(&text, cursor.column));
                    column_at_display(&line_text, wanted)
                };
                (Position::new(line, column), Span::Linewise)
            }
            Motion::WordStart(big) => {
                let mut cells = Cells::new(state, cursor);
                for _ in 0..n {
                    word_forward(&mut cells, big);
                }
                (cells.position(), Span::Exclusive)
            }
            Motion::WordBack(big) => {
                let mut cells = Cells::new(state, cursor);
                for _ in 0..n {
                    word_back(&mut cells, big);
                }
                (cells.position(), Span::Exclusive)
            }
            Motion::WordEnd(big) => {
                let mut cells = Cells::new(state, cursor);
                for _ in 0..n {
                    word_end(&mut cells, big);
                }
                (cells.position(), Span::Inclusive)
            }
            Motion::LineStart => (Position::new(cursor.line, 0), Span::Exclusive),
            Motion::FirstNonBlank => (
                Position::new(cursor.line, first_non_blank(&text)),
                Span::Exclusive,
            ),
            Motion::LineEnd => {
                let line = (cursor.line + n - 1).min(line_count - 1);
                let line_text = state.buffer.line(line).to_string();
                let column = previous_boundary(&line_text, line_text.len());
                (Position::new(line, column), Span::Inclusive)
            }
            Motion::FileStart | Motion::FileEnd => {
                let line = match count {
                    Some(count) => count.clamp(1, line_count) - 1,
                    None if motion == Motion::FileStart => 0,
                    None => line_count - 1,
                };
                let line_text = state.buffer.line(line).to_string();
                (
                    Position::new(line, first_non_blank(&line_text)),
                    Span::Linewise,
                )
            }
            Motion::Find(kind, ch) => {
                self.last_find = Some((kind, ch));
                find_in_line(&text, cursor, kind, ch, n)?
            }
            Motion::RepeatFind(reverse) => {
                let (kind, ch) = self.last_find?;
                let kind = if reverse { kind.reversed() } else { kind };
                // `;` after `t` must not stay before the same character.
                let from = match kind {
                    FindKind::Till => {
                        Position::new(cursor.line, next_boundary(&text, cursor.column))
                    }
                    FindKind::BackTill => {
                        Position::new(cursor.line, previous_boundary(&text, cursor.column))
                    }
                    _ => cursor,
                };
                find_in_line(&text, from, kind, ch, n)?
            }
            Motion::MatchPair => (match_pair(state, cursor)?, Span::Inclusive),
            Motion::ParagraphForward | Motion::ParagraphBack => {
                let forward = motion == Motion::ParagraphForward;
                let mut line = cursor.line;
                for _ in 0..n {
                    line = paragraph(state, line, forward);
                }
                let column = if forward && line == line_count - 1 {
                    state.buffer.line_len(line)
                } else {
                    0
                };
                (Position::new(line, column), Span::Exclusive)
            }
        })
    }

    /// Moves the cursor (or the visual head) to `target`.
    fn move_to(&mut self, state: &mut EditorState, target: Position, motion: Motion) {
        if !matches!(motion, Motion::Up | Motion::Down) {
            self.preferred_column = None;
        }
        let preferred = self.preferred_column;
        state.set_cursor(target, false);
        clamp_normal(state);
        self.preferred_column = preferred;
        state.scroll_to_cursor();
    }

    // ---------------------------------------------------------------- visual mode

    fn run_visual(
        &mut self,
        command: Command,
        register: Option<char>,
        count: Option<usize>,
        state: &mut EditorState,
        clipboard: Option<String>,
    ) -> VimOutcome {
        let mut outcome = VimOutcome::handled();
        match command {
            Command::Move(motion) => {
                // Motions run from the moving end.
                state.set_cursor(state.buffer.offset_to_position(self.visual_head), false);
                if let Some((target, _)) = self.motion_target(state, motion, count, false) {
                    if !matches!(motion, Motion::Up | Motion::Down) {
                        self.preferred_column = None;
                    }
                    self.visual_head = state.buffer.position_to_offset(target);
                }
                self.show_visual(state);
            }
            Command::Select(object) => {
                state.set_cursor(state.buffer.offset_to_position(self.visual_head), false);
                if let Some(range) = object_range(state, object)
                    && range.end > range.start
                {
                    self.visual_anchor = range.start;
                    self.visual_head = previous_offset(state, range.end);
                }
                self.show_visual(state);
            }
            Command::Replace(with) => {
                if state.read_only {
                    return outcome;
                }
                let range = self.visual_range(state);
                let text = state.buffer.text_in(range.clone());
                let replaced: String = text
                    .chars()
                    .map(|ch| if ch == '\n' || ch == '\r' { ch } else { with })
                    .collect();
                self.begin_visual_change(state);
                replace_range(state, range.clone(), &replaced);
                self.end_visual(state, range.start);
            }
            Command::Key(ch) => {
                if let Some(effect) = self.visual_key(ch, register, state, clipboard) {
                    outcome.effects.push(effect);
                }
            }
            Command::Operate(..) | Command::Ctrl(_) => {}
        }
        outcome
    }

    fn visual_key(
        &mut self,
        ch: char,
        register: Option<char>,
        state: &mut EditorState,
        clipboard: Option<String>,
    ) -> Option<VimEffect> {
        let linewise = self.mode == VimMode::VisualLine;
        let (first, last) = {
            let a = state.buffer.offset_to_position(self.visual_anchor).line;
            let b = state.buffer.offset_to_position(self.visual_head).line;
            (a.min(b), a.max(b))
        };
        let operator = match ch {
            'd' | 'x' | 'X' | 'D' => Some(Operator::Delete),
            'c' | 's' | 'S' | 'C' => Some(Operator::Change),
            'y' | 'Y' => Some(Operator::Yank),
            '>' => Some(Operator::Indent),
            '<' => Some(Operator::Outdent),
            _ => None,
        };
        if let Some(operator) = operator {
            let whole_lines = linewise || "XDSCY".contains(ch);
            if operator != Operator::Yank {
                if state.read_only {
                    return None;
                }
                self.begin_visual_change(state);
            }
            self.mode = VimMode::Normal;
            state.collapse_cursors();
            let effect = if whole_lines || matches!(operator, Operator::Indent | Operator::Outdent)
            {
                let line_text = state.buffer.line(first).to_string();
                state.set_cursor(Position::new(first, first_non_blank(&line_text)), false);
                self.operate_lines(state, operator, first, last, register)
            } else {
                let range = self.visual_range(state);
                self.operate_chars(state, operator, range, register)
            };
            if self.mode == VimMode::Normal {
                if operator != Operator::Yank {
                    self.finish_change(state);
                }
                clamp_normal(state);
            }
            return effect;
        }
        match ch {
            'o' | 'O' => {
                std::mem::swap(&mut self.visual_anchor, &mut self.visual_head);
                self.show_visual(state);
            }
            'v' | 'V' => {
                let wanted = if ch == 'v' {
                    VimMode::Visual
                } else {
                    VimMode::VisualLine
                };
                if self.mode == wanted {
                    self.leave_visual(state);
                } else {
                    self.mode = wanted;
                    self.show_visual(state);
                }
            }
            '~' | 'u' | 'U' => {
                if state.read_only {
                    return None;
                }
                let range = self.visual_range(state);
                let text = state.buffer.text_in(range.clone());
                let changed: String = match ch {
                    'u' => text.to_lowercase(),
                    'U' => text.to_uppercase(),
                    _ => text.chars().map(toggle_case).collect(),
                };
                self.begin_visual_change(state);
                replace_range(state, range.clone(), &changed);
                self.end_visual(state, range.start);
            }
            'J' => {
                if state.read_only {
                    return None;
                }
                self.begin_visual_change(state);
                state.set_cursor(Position::new(first, 0), false);
                join_lines(state, (last - first + 1).max(2));
                let cursor = state.buffer.position_to_offset(state.cursor);
                self.end_visual(state, cursor);
            }
            'p' | 'P' => {
                if state.read_only {
                    return None;
                }
                let range = self.visual_range(state);
                let pasted = match register {
                    Some('+' | '*') => clipboard,
                    Some(name) => register_get(name).map(|register| register.text),
                    None => register_get('"').map(|register| register.text),
                };
                if let Some(text) = pasted {
                    self.begin_visual_change(state);
                    let replaced = state.buffer.text_in(range.clone());
                    replace_range(state, range.clone(), &text);
                    register_set(
                        '"',
                        Register {
                            text: replaced,
                            linewise,
                        },
                    );
                    let end = previous_offset(state, range.start + text.len());
                    self.end_visual(state, end.max(range.start));
                }
            }
            ':' => {
                self.leave_visual(state);
                self.command_line = Some(String::new());
            }
            _ => {}
        }
        None
    }

    fn begin_visual_change(&mut self, state: &mut EditorState) {
        self.change_depth = Some(state.history.depth());
        state.history.break_group();
    }

    fn end_visual(&mut self, state: &mut EditorState, cursor: usize) {
        self.mode = VimMode::Normal;
        set_offset(state, cursor);
        self.finish_change(state);
        clamp_normal(state);
    }

    fn leave_visual(&mut self, state: &mut EditorState) {
        self.mode = VimMode::Normal;
        let head = state.buffer.offset_to_position(self.visual_head);
        state.set_cursor(head, false);
        clamp_normal(state);
    }

    /// The bytes the visual selection covers.
    fn visual_range(&self, state: &EditorState) -> std::ops::Range<usize> {
        let (from, to) = (
            self.visual_anchor.min(self.visual_head),
            self.visual_anchor.max(self.visual_head),
        );
        if self.mode == VimMode::VisualLine {
            let first = state.buffer.offset_to_position(from).line;
            let last = state.buffer.offset_to_position(to).line;
            let end = (last + 1).min(state.buffer.line_count());
            return state.buffer.line_to_byte(first)..state.buffer.line_to_byte(end);
        }
        from..next_offset(state, to)
    }

    /// Shows the visual selection as the editor's selection.
    fn show_visual(&self, state: &mut EditorState) {
        let range = self.visual_range(state);
        let backwards = self.visual_head < self.visual_anchor;
        let (anchor, head) = if backwards {
            (range.end, range.start)
        } else {
            (range.start, range.end)
        };
        state.set_selection(Selection { anchor, head });
        state.scroll_to_cursor();
    }

    // ---------------------------------------------------------------- command line

    fn run_command_line(&mut self, line: &str, state: &mut EditorState) -> VimOutcome {
        let command = match line {
            "w" | "write" => VimCommand::Write,
            "q" | "quit" => VimCommand::Quit,
            "q!" | "quit!" => VimCommand::ForceQuit,
            "wq" | "x" | "xit" => VimCommand::WriteQuit,
            _ => {
                if let Ok(number) = line.parse::<usize>() {
                    let line = number.clamp(1, state.buffer.line_count()) - 1;
                    let text = state.buffer.line(line).to_string();
                    state.set_cursor(Position::new(line, first_non_blank(&text)), false);
                    state.center_cursor();
                }
                return VimOutcome::handled();
            }
        };
        VimOutcome::with(VimEffect::Command(command))
    }
}

/// Stores yanked or deleted text in the registers. Returns the clipboard effect for `"+`.
fn store(
    register: Option<char>,
    operator: Operator,
    text: String,
    linewise: bool,
) -> Option<VimEffect> {
    if matches!(operator, Operator::Indent | Operator::Outdent) {
        return None;
    }
    let value = Register {
        text: text.clone(),
        linewise,
    };
    match register {
        Some('+' | '*') => return Some(VimEffect::Clipboard(text)),
        Some(name) if name != '"' => register_set(name, value.clone()),
        _ => {}
    }
    if operator == Operator::Yank {
        register_set('0', value.clone());
    }
    register_set('"', value);
    None
}

/// Replays one key typed in insert mode, for `.`.
fn replay_insert(state: &mut EditorState, key: VimKey) {
    match key {
        VimKey::Char(ch) => state.insert(&ch.to_string(), telaio_text::EditKind::Typing),
        VimKey::Enter => state.newline(),
        VimKey::Backspace => state.backspace(),
        VimKey::Delete => state.delete(),
        VimKey::Tab => state.indent(),
        VimKey::Left => state.move_cursor(super::editor::Movement::Left, false),
        VimKey::Right => state.move_cursor(super::editor::Movement::Right, false),
        VimKey::Up => state.move_cursor(super::editor::Movement::Up, false),
        VimKey::Down => state.move_cursor(super::editor::Movement::Down, false),
        VimKey::Home => state.move_cursor(super::editor::Movement::LineStart, false),
        VimKey::End => state.move_cursor(super::editor::Movement::LineEnd, false),
        VimKey::Ctrl(_) | VimKey::Escape => {}
    }
}

/// Replaces `range` with `text`, as one edit of the current change.
fn replace_range(state: &mut EditorState, range: std::ops::Range<usize>, text: &str) {
    state.replace(range, text, telaio_text::EditKind::Other);
}

fn set_offset(state: &mut EditorState, offset: usize) {
    let position = state
        .buffer
        .offset_to_position(offset.min(state.buffer.len()));
    state.set_cursor(position, false);
}

/// In normal mode the cursor is on a character: never past the last one of its line.
fn clamp_normal(state: &mut EditorState) {
    let cursor = state.cursor;
    let line = state.buffer.line(cursor.line).to_string();
    let last = previous_boundary(&line, line.len());
    if !line.is_empty() && cursor.column > last {
        state.set_cursor(Position::new(cursor.line, last), false);
    }
}

/// `J`: joins `count` lines from the cursor's, with one space between them.
fn join_lines(state: &mut EditorState, count: usize) {
    let line = state.cursor.line;
    let joins = (count - 1).min(state.buffer.line_count() - 1 - line);
    let mut column = state.cursor.column;
    for _ in 0..joins {
        let text = state.buffer.line(line).to_string();
        let next = state.buffer.line(line + 1).to_string();
        let start = state.buffer.line_to_byte(line) + text.len();
        let end = state.buffer.line_to_byte(line + 1) + first_non_blank(&next);
        let trimmed = text.trim_end_matches([' ', '\t']);
        let start = start - (text.len() - trimmed.len());
        let rest = &next[first_non_blank(&next)..];
        let space = if trimmed.is_empty() || rest.is_empty() || rest.starts_with(')') {
            ""
        } else {
            " "
        };
        replace_range(state, start..end, space);
        column = trimmed.len();
    }
    state.set_cursor(Position::new(line, column), false);
}

fn toggle_case(ch: char) -> char {
    if ch.is_lowercase() {
        ch.to_uppercase().next().unwrap_or(ch)
    } else if ch.is_uppercase() {
        ch.to_lowercase().next().unwrap_or(ch)
    } else {
        ch
    }
}

fn key_text(key: VimKey) -> String {
    match key {
        VimKey::Char(ch) => ch.to_string(),
        VimKey::Ctrl(ch) => format!("^{}", ch.to_ascii_uppercase()),
        _ => String::new(),
    }
}

fn first_non_blank(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

fn previous_boundary(line: &str, column: usize) -> usize {
    line[..column.min(line.len())]
        .char_indices()
        .last()
        .map_or(0, |(index, _)| index)
}

fn next_boundary(line: &str, column: usize) -> usize {
    line[column.min(line.len())..]
        .chars()
        .next()
        .map_or(line.len(), |ch| column + ch.len_utf8())
}

/// The byte after the character at `offset`, a line break counting as one.
fn next_offset(state: &EditorState, offset: usize) -> usize {
    if offset >= state.buffer.len() {
        return state.buffer.len();
    }
    let position = state.buffer.offset_to_position(offset);
    let line = state.buffer.line(position.line).to_string();
    if position.column >= line.len() {
        // On the line break: past it.
        state
            .buffer
            .line_to_byte((position.line + 1).min(state.buffer.line_count()))
    } else {
        offset + next_boundary(&line, position.column) - position.column
    }
}

fn previous_offset(state: &EditorState, offset: usize) -> usize {
    if offset == 0 {
        return 0;
    }
    let position = state.buffer.offset_to_position(offset);
    if position.column == 0 {
        let previous = position.line - 1;
        return state.buffer.line_to_byte(previous) + state.buffer.line_len(previous);
    }
    let line = state.buffer.line(position.line).to_string();
    offset - (position.column - previous_boundary(&line, position.column))
}

fn on_blank(state: &EditorState, position: Position) -> bool {
    let line = state.buffer.line(position.line).to_string();
    line[position.column.min(line.len())..]
        .chars()
        .next()
        .is_none_or(char::is_whitespace)
}

/// The byte column of `line` at display column `wanted`, on a character.
fn column_at_display(line: &str, wanted: usize) -> usize {
    let mut last = 0;
    for (index, _) in line.char_indices() {
        if display_column(line, index) > wanted {
            break;
        }
        last = index;
    }
    last
}

fn find_in_line(
    line: &str,
    cursor: Position,
    kind: FindKind,
    ch: char,
    n: usize,
) -> Option<(Position, Span)> {
    let column = match kind {
        FindKind::To | FindKind::Till => {
            let start = next_boundary(line, cursor.column);
            let (found, _) = line[start..]
                .char_indices()
                .filter(|(_, c)| *c == ch)
                .nth(n - 1)?;
            let found = start + found;
            if kind == FindKind::Till {
                previous_boundary(line, found)
            } else {
                found
            }
        }
        FindKind::BackTo | FindKind::BackTill => {
            let (found, _) = line[..cursor.column.min(line.len())]
                .char_indices()
                .rev()
                .filter(|(_, c)| *c == ch)
                .nth(n - 1)?;
            if kind == FindKind::BackTill {
                next_boundary(line, found)
            } else {
                found
            }
        }
    };
    let span = match kind {
        FindKind::To | FindKind::Till => Span::Inclusive,
        _ => Span::Exclusive,
    };
    Some((Position::new(cursor.line, column), span))
}

/// The most bytes `%` and the pair text objects read looking for the other bracket.
const PAIR_SCAN_LIMIT: usize = 1 << 20;

/// `%`: the bracket that pairs with the one under or after the cursor on its line.
fn match_pair(state: &EditorState, cursor: Position) -> Option<Position> {
    let line = state.buffer.line(cursor.line).to_string();
    let (column, bracket) = line[cursor.column.min(line.len())..]
        .char_indices()
        .find(|(_, ch)| "()[]{}".contains(*ch))
        .map(|(index, ch)| (cursor.column + index, ch))?;
    let offset = state.buffer.line_to_byte(cursor.line) + column;
    let (open, close, forward) = match bracket {
        '(' => ('(', ')', true),
        '[' => ('[', ']', true),
        '{' => ('{', '}', true),
        ')' => ('(', ')', false),
        ']' => ('[', ']', false),
        _ => ('{', '}', false),
    };
    let found = if forward {
        scan_close(state, offset + 1, open, close)?
    } else {
        scan_open(state, offset, open, close)?
    };
    Some(state.buffer.offset_to_position(found))
}

/// The offset of the `close` that ends the block open at `from` (just after its `open`).
fn scan_close(state: &EditorState, from: usize, open: char, close: char) -> Option<usize> {
    let end = (from + PAIR_SCAN_LIMIT).min(state.buffer.len());
    let text = state.buffer.text_in(from..end);
    let mut depth = 0usize;
    for (index, ch) in text.char_indices() {
        if ch == open {
            depth += 1;
        } else if ch == close {
            if depth == 0 {
                return Some(from + index);
            }
            depth -= 1;
        }
    }
    None
}

/// The offset of the `open` whose block holds `before` (the text before it).
fn scan_open(state: &EditorState, before: usize, open: char, close: char) -> Option<usize> {
    let start = before.saturating_sub(PAIR_SCAN_LIMIT);
    let text = state.buffer.text_in(start..before);
    let mut depth = 0usize;
    for (index, ch) in text.char_indices().rev() {
        if ch == close {
            depth += 1;
        } else if ch == open {
            if depth == 0 {
                return Some(start + index);
            }
            depth -= 1;
        }
    }
    None
}

/// The range of a text object around the cursor.
fn object_range(state: &EditorState, object: Object) -> Option<std::ops::Range<usize>> {
    let cursor = state.cursor;
    let offset = state.buffer.position_to_offset(cursor);
    let line_start = state.buffer.line_to_byte(cursor.line);
    let line = state.buffer.line(cursor.line).to_string();
    match object.kind {
        'w' | 'W' => {
            let big = object.kind == 'W';
            if line.is_empty() {
                return None;
            }
            let class_at = |column: usize| line[column..].chars().next().map(|ch| class(ch, big));
            let here = class_at(cursor.column.min(previous_boundary(&line, line.len())))?;
            let mut start = cursor.column.min(previous_boundary(&line, line.len()));
            while start > 0 && class_at(previous_boundary(&line, start)) == Some(here) {
                start = previous_boundary(&line, start);
            }
            let mut end = start;
            while end < line.len() && class_at(end) == Some(here) {
                end = next_boundary(&line, end);
            }
            if object.around {
                // The blanks after the word, or before it when there are none after.
                let mut after = end;
                while after < line.len() && class_at(after) == Some(0) {
                    after = next_boundary(&line, after);
                }
                if after > end {
                    end = after;
                } else {
                    while start > 0 && class_at(previous_boundary(&line, start)) == Some(0) {
                        start = previous_boundary(&line, start);
                    }
                }
            }
            Some(line_start + start..line_start + end)
        }
        '"' | '\'' | '`' => {
            let quote = object.kind;
            let positions: Vec<usize> = line
                .char_indices()
                .filter(|(_, ch)| *ch == quote)
                .map(|(index, _)| index)
                .collect();
            // The pair around the cursor, or the first one after it.
            let pair = positions.chunks(2).find_map(|pair| match pair {
                [a, b] if *b >= cursor.column => Some((*a, *b)),
                _ => None,
            })?;
            let (open, close) = pair;
            Some(if object.around {
                line_start + open..line_start + close + 1
            } else {
                line_start + open + 1..line_start + close
            })
        }
        kind => {
            let (open, close) = match kind {
                '(' | ')' | 'b' => ('(', ')'),
                '[' | ']' => ('[', ']'),
                '{' | '}' | 'B' => ('{', '}'),
                _ => ('<', '>'),
            };
            let under = line[cursor.column.min(line.len())..].chars().next();
            // On the closing bracket, the text before it holds its opening one.
            let open_at = if under == Some(open) {
                offset
            } else {
                scan_open(state, offset, open, close)?
            };
            let close_at = scan_close(state, open_at + 1, open, close)?;
            Some(if object.around {
                open_at..close_at + 1
            } else {
                open_at + 1..close_at
            })
        }
    }
}

/// The line `{` or `}` stops at: the next blank line after the paragraph, or the document's end.
fn paragraph(state: &EditorState, from: usize, forward: bool) -> usize {
    let last = state.buffer.line_count() - 1;
    let blank = |line: usize| state.buffer.line(line).to_string().trim().is_empty();
    let mut line = from;
    if forward {
        while line < last && blank(line) {
            line += 1;
        }
        while line < last && !blank(line) {
            line += 1;
        }
    } else {
        while line > 0 && blank(line) {
            line -= 1;
        }
        while line > 0 && !blank(line) {
            line -= 1;
        }
    }
    line
}

/// The class of a character for word motions: 0 blank, 1 punctuation, 2 word (`W` and `B` put
/// everything that is not blank in 1).
fn class(ch: char, big: bool) -> u8 {
    if ch.is_whitespace() {
        0
    } else if big || !(ch.is_alphanumeric() || ch == '_') {
        1
    } else {
        2
    }
}

/// A position that walks the text one character at a time, the end of each line being a stop
/// of its own (a line break).
struct Cells<'a> {
    state: &'a EditorState,
    line: usize,
    text: String,
    column: usize,
}

impl<'a> Cells<'a> {
    fn new(state: &'a EditorState, position: Position) -> Self {
        let text = state.buffer.line(position.line).to_string();
        Self {
            state,
            line: position.line,
            column: position.column.min(text.len()),
            text,
        }
    }

    fn position(&self) -> Position {
        Position::new(self.line, self.column)
    }

    /// The character here, `None` at the end of the line.
    fn current(&self) -> Option<char> {
        self.text[self.column..].chars().next()
    }

    fn peek_next(&self) -> Option<char> {
        let next = next_boundary(&self.text, self.column);
        if self.column >= self.text.len() {
            return None;
        }
        self.text[next..].chars().next()
    }

    fn peek_previous(&self) -> Option<char> {
        self.text[..self.column].chars().next_back()
    }

    fn is_empty_line(&self) -> bool {
        self.text.is_empty()
    }

    fn set_line(&mut self, line: usize) {
        self.line = line;
        self.text = self.state.buffer.line(line).to_string();
    }

    /// One step forward; `false` at the end of the document.
    fn next(&mut self) -> bool {
        if self.column < self.text.len() {
            self.column = next_boundary(&self.text, self.column);
            true
        } else if self.line + 1 < self.state.buffer.line_count() {
            self.set_line(self.line + 1);
            self.column = 0;
            true
        } else {
            false
        }
    }

    /// One step back; `false` at the start of the document.
    fn previous(&mut self) -> bool {
        if self.column > 0 {
            self.column = previous_boundary(&self.text, self.column);
            true
        } else if self.line > 0 {
            self.set_line(self.line - 1);
            self.column = self.text.len();
            true
        } else {
            false
        }
    }
}

fn word_forward(cells: &mut Cells, big: bool) {
    if let Some(start) = cells.current().map(|ch| class(ch, big))
        && start != 0
    {
        while cells.current().map(|ch| class(ch, big)) == Some(start) {
            if !cells.next() {
                return;
            }
        }
    }
    loop {
        match cells.current() {
            Some(ch) if class(ch, big) == 0 => {
                if !cells.next() {
                    return;
                }
            }
            None => {
                if !cells.next() {
                    return;
                }
                if cells.is_empty_line() {
                    return;
                }
            }
            Some(_) => return,
        }
    }
}

fn word_end(cells: &mut Cells, big: bool) {
    if !cells.next() {
        return;
    }
    loop {
        match cells.current() {
            Some(ch) if class(ch, big) != 0 => break,
            _ => {
                if !cells.next() {
                    return;
                }
            }
        }
    }
    let Some(here) = cells.current().map(|ch| class(ch, big)) else {
        return;
    };
    while cells.peek_next().map(|ch| class(ch, big)) == Some(here) {
        cells.next();
    }
}

fn word_back(cells: &mut Cells, big: bool) {
    if !cells.previous() {
        return;
    }
    loop {
        match cells.current() {
            Some(ch) if class(ch, big) != 0 => break,
            None if cells.is_empty_line() => return,
            _ => {
                if !cells.previous() {
                    return;
                }
            }
        }
    }
    let Some(here) = cells.current().map(|ch| class(ch, big)) else {
        return;
    };
    while cells.peek_previous().map(|ch| class(ch, big)) == Some(here) {
        cells.previous();
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// A state with `text`, the cursor where `|` is (the `|` removed).
    fn editor(text: &str) -> EditorState {
        let at = text.find('|').expect("a cursor");
        let clean = text.replacen('|', "", 1);
        let mut state = EditorState::with_text(&clean, telaio_syntax::Language::PlainText);
        let position = state.buffer.offset_to_position(at);
        state.set_cursor(position, false);
        state
    }

    /// The text with `|` where the cursor is.
    fn shown(state: &EditorState) -> String {
        let mut text = state.buffer.to_text();
        text.insert(state.buffer.position_to_offset(state.cursor), '|');
        text
    }

    fn keys(text: &str) -> Vec<VimKey> {
        let mut out = Vec::new();
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '<' {
                let name: String = chars.by_ref().take_while(|c| *c != '>').collect();
                out.push(match name.as_str() {
                    "esc" => VimKey::Escape,
                    "cr" => VimKey::Enter,
                    "bs" => VimKey::Backspace,
                    "lt" => VimKey::Char('<'),
                    other if other.starts_with("c-") => VimKey::Ctrl(other.chars().nth(2).unwrap()),
                    other => panic!("unknown key {other}"),
                });
            } else {
                out.push(VimKey::Char(ch));
            }
        }
        out
    }

    /// Types `input` as Vim would get it: in insert mode the text goes to the editor, as the
    /// view does when Vim does not take a key.
    fn run(vim: &mut Vim, state: &mut EditorState, input: &str) -> Vec<VimEffect> {
        let mut effects = Vec::new();
        for key in keys(input) {
            let outcome = vim.handle(key, state, None);
            if !outcome.handled {
                replay_insert(state, key);
            }
            effects.extend(outcome.effects);
        }
        effects
    }

    fn check(before: &str, input: &str, after: &str) {
        let mut state = editor(before);
        let mut vim = Vim::new();
        run(&mut vim, &mut state, input);
        assert_eq!(shown(&state), after, "{before:?} + {input:?}");
    }

    #[test]
    fn motions() {
        check("|one two three", "w", "one |two three");
        check("|one two three", "2w", "one two |three");
        check("one two |three", "b", "one |two three");
        check("|one two", "e", "on|e two");
        check("|one two", "$", "one tw|o");
        check("  one |two", "^", "  |one two");
        check("  one |two", "0", "|  one two");
        check("|a.b c", "w", "a|.b c");
        check("|a.b c", "W", "a.b |c");
        check("one\n|two\nthree", "j", "one\ntwo\n|three");
        check("one\n|two\nthree", "gg", "|one\ntwo\nthree");
        check("|one\ntwo\nthree", "G", "one\ntwo\n|three");
        check("|one\ntwo\nthree", "2G", "one\n|two\nthree");
        check("|a(b)c", "fc", "a(b)|c");
        check("|a(b)c", "tc", "a(b|)c");
        check("a(b)|c", "F(", "a|(b)c");
        check("|a b a b", "fa;", "a b |a b");
        check("|f(a, (b))", "%", "f(a, (b)|)");
        check("|one\n\nthree", "}", "one\n|\nthree");
        check("one\nlonge|r\nab", "jk", "one\nlonge|r\nab");
        // At the end of a line `w` goes on to the next.
        check("on|e\ntwo", "w", "one\n|two");
        check("|one\n\ntwo", "w", "one\n|\ntwo");
    }

    #[test]
    fn the_cursor_stays_on_a_character() {
        check("|ab", "l l l l", "a|b");
        check("|one", "A!<esc>", "one|!");
        check("o|ne", "i<esc>", "|one");
    }

    #[test]
    fn operators_and_motions() {
        check("|one two three", "dw", "|two three");
        check("|one two three", "d2w", "|three");
        check("|one two three", "2dw", "|three");
        check("one |two\nthree", "dw", "one| \nthree");
        check("|one two", "de", "| two");
        check("one |two", "d$", "one| ");
        check("one |two", "D", "one| ");
        check("o|ne\ntwo\nthree", "dd", "|two\nthree");
        check("one\nt|wo", "dd", "|one");
        check("o|ne\ntwo\nthree", "2dd", "|three");
        check("o|ne\ntwo\nthree", "dj", "|three");
        check("|one two", "cwbig<esc>", "bi|g two");
        check("|one two", "cebig<esc>", "bi|g two");
        check("  o|ne\ntwo", "ccx<esc>", "  |x\ntwo");
        check("|abc", "x", "|bc");
        check("|abc", "3x", "|");
        check("ab|c", "X", "a|c");
        check("|abc", "sX<esc>", "|Xbc");
        check("a(|b, c)d", "di(", "a(|)d");
        check("a(|b, c)d", "da(", "a|d");
        check("say \"h|i you\" ok", "ci\"yo<esc>", "say \"y|o\" ok");
        check("one t|wo three", "diw", "one | three");
        check("one t|wo three", "daw", "one |three");
        check("|ab", "rx", "|xb");
        check("|abc", "2rx", "x|xc");
        check("|aBc", "~~", "Ab|c");
        check("|one\n  two", "J", "one| two");
        check("|a\nb", ">>", "    |a\nb");
    }

    #[test]
    fn yank_and_put() {
        check("|one two", "ywP", "one| one two");
        check("|one\ntwo", "yyp", "one\n|one\ntwo");
        check("|one\ntwo", "yyP", "|one\none\ntwo");
        check("|one\ntwo", "jyyp", "one\ntwo\n|two");
        check("|one two", "\"ayw$\"ap", "one twoone| ");
        check("|abc", "xp", "b|ac");
        check("o|ne\ntwo", "ddp", "two\n|one");
    }

    #[test]
    fn undo_redo_and_repeat() {
        check("|one two", "cwbig<esc>u", "|one two");
        check("|one two", "cwbig<esc>u<c-r>", "big| two");
        check("|a b c d", "dw..", "|d");
        check("|a b c d", "dw2.", "|d");
        check("|one\ntwo", "Ax<esc>j.", "onex\ntwo|x");
        check("|ab\ncd", "ix<esc>uj.", "ab\n|xcd");
    }

    #[test]
    fn visual_mode() {
        check("|one two", "vey", "|one two");
        check("|one two", "ved", "| two");
        check("|one two", "vlld", "| two");
        check("one |two", "vbd", "|wo");
        check("|one\ntwo\nthree", "Vjd", "|three");
        check("|one\ntwo", "Vy<esc>p", "one\n|one\ntwo");
        check("|one two", "veU", "|ONE two");
        check("a(b|c)d", "vi(d", "a(|)d");
        check("|one two", "vecX<esc>", "|X two");
        check("|one\ntwo", "vjJ", "one| two");
    }

    #[test]
    fn modes_and_pending_keys() {
        let mut state = editor("|one");
        let mut vim = Vim::new();
        run(&mut vim, &mut state, "2d");
        assert_eq!(vim.pending(), "2d");
        assert_eq!(vim.mode(), VimMode::Normal);
        run(&mut vim, &mut state, "<esc>");
        assert_eq!(vim.pending(), "");
        run(&mut vim, &mut state, "v");
        assert_eq!(vim.mode(), VimMode::Visual);
        run(&mut vim, &mut state, "<esc>i");
        assert_eq!(vim.mode(), VimMode::Insert);
        assert!(!vim.block_cursor());
    }

    #[test]
    fn the_command_line() {
        let mut state = editor("|one\ntwo\nthree");
        let mut vim = Vim::new();
        run(&mut vim, &mut state, ":w");
        assert_eq!(vim.command_line(), Some("w"));
        let effects = run(&mut vim, &mut state, "<cr>");
        assert_eq!(effects, vec![VimEffect::Command(VimCommand::Write)]);
        assert_eq!(vim.command_line(), None);
        assert_eq!(
            run(&mut vim, &mut state, ":wq<cr>"),
            vec![VimEffect::Command(VimCommand::WriteQuit)]
        );
        assert_eq!(
            run(&mut vim, &mut state, ":q!<cr>"),
            vec![VimEffect::Command(VimCommand::ForceQuit)]
        );
        run(&mut vim, &mut state, ":3<cr>");
        assert_eq!(state.cursor.line, 2);
        run(&mut vim, &mut state, ":x<bs><esc>");
        assert_eq!(vim.command_line(), None);
    }

    #[test]
    fn read_only_documents_do_not_change() {
        let mut state = editor("|one two");
        state.read_only = true;
        let mut vim = Vim::new();
        run(&mut vim, &mut state, "dwxiab<esc>");
        assert_eq!(state.buffer.to_text(), "one two");
        assert_eq!(vim.mode(), VimMode::Normal);
    }

    #[test]
    fn the_clipboard_register() {
        let mut state = editor("|one two");
        let mut vim = Vim::new();
        assert_eq!(
            run(&mut vim, &mut state, "\"+yw"),
            vec![VimEffect::Clipboard("one ".to_string())]
        );
        for key in keys("\"+P") {
            vim.handle(key, &mut state, Some("X".to_string()));
        }
        assert_eq!(shown(&state), "|Xone two");
    }
}
