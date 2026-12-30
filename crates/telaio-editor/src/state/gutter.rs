//! The change marks of the editor's gutter: which lines differ from a base, such as the last
//! commit. The app computes them off the main thread and hands them to the editor
//! ([`EditorState::git_marks`](crate::EditorState::git_marks)); the editor only looks up the
//! marks of its visible lines.

use std::ops::Range;
use std::sync::Arc;

use telaio_text::{Buffer, LineEdit};

/// What changed on a run of lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkKind {
    /// Lines that are new.
    Added,
    /// Lines that replace others.
    Modified,
    /// Lines were removed just before the first line of the mark (its range is empty).
    Deleted,
}

/// A run of lines with the same change, 0 based. A [`MarkKind::Deleted`] mark has an empty range
/// at the line that follows the removed ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GutterMark {
    pub lines: Range<usize>,
    pub kind: MarkKind,
    /// The lines of the base the change replaces, joined by `\n` with no final break: what the
    /// change panel shows and what reverting puts back (ted #150). Empty for
    /// [`MarkKind::Added`].
    pub original: Arc<str>,
}

/// The marks of one buffer, valid while the buffer is still at `version`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitMarks {
    /// The buffer version the marks were computed for: any edit hides them until the next save.
    pub version: u64,
    /// In line order.
    pub marks: Arc<Vec<GutterMark>>,
}

/// What an icon of the gutter stands for: the way between a type or a method and what implements
/// it (ted #218), or a line that runs something (ted #252).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GutterIconKind {
    /// Implemented or overridden below: an arrow down.
    Implemented,
    /// Implements or overrides one above: an arrow up.
    Implements,
    /// The line runs something: a play button.
    Run,
    /// What the line runs is running, and a click stops it: a square.
    Stop,
}

/// An icon of the gutter, on the left of a line's number. A click sends
/// [`EditorEvent::GutterIcon`](crate::EditorEvent::GutterIcon) with its `id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GutterIcon {
    /// 0 based. It follows the edits of the text.
    pub line: usize,
    pub kind: GutterIconKind,
    /// The app's own number for it.
    pub id: usize,
    pub tooltip: Arc<str>,
}

/// Moves `icons` with an edit of the text. One on a line the edit removes goes with it; one on
/// the line the edit starts in stays, unless a break is typed before the line's text: until the
/// app sets them again, a line off.
pub(crate) fn follow_edit(icons: &mut Vec<GutterIcon>, edit: LineEdit) {
    let delta = edit.new_end as isize - edit.old_end as isize;
    icons.retain_mut(|icon| {
        if icon.line <= edit.start {
            return true;
        }
        if icon.line < edit.old_end {
            return false;
        }
        icon.line = icon.line.saturating_add_signed(delta);
        true
    });
}

/// The edit that puts the base's lines of `mark` back in `buffer`: a byte range and its new text.
/// The original lines take the buffer's line ending.
pub fn revert_edit(mark: &GutterMark, buffer: &Buffer) -> (Range<usize>, String) {
    let count = buffer.line_count();
    let len = buffer.len();
    let ending = buffer.line_ending().as_str();
    let start = mark.lines.start.min(count);
    let end = mark.lines.end.min(count);
    let at = |line: usize| {
        if line < count {
            buffer.line_to_byte(line)
        } else {
            len
        }
    };
    let original = mark.original.replace('\n', ending);
    match mark.kind {
        MarkKind::Added if end < count => (at(start)..at(end), String::new()),
        // The last lines of the text: the break before them goes too.
        MarkKind::Added => (at(start).saturating_sub(ending.len())..len, String::new()),
        MarkKind::Deleted if start < count => (at(start)..at(start), original + ending),
        MarkKind::Deleted => (len..len, format!("{ending}{original}")),
        MarkKind::Modified if end < count => (at(start)..at(end), original + ending),
        MarkKind::Modified => (at(start)..len, original),
    }
}

impl GitMarks {
    /// The marks that touch `lines`: a binary search, then only the visible ones.
    pub fn on_lines(&self, lines: Range<usize>) -> impl Iterator<Item = &GutterMark> {
        self.on_lines_indexed(lines).map(|(_, mark)| mark)
    }

    /// As [`Self::on_lines`], with the index of each mark in [`Self::marks`].
    pub fn on_lines_indexed(
        &self,
        lines: Range<usize>,
    ) -> impl Iterator<Item = (usize, &GutterMark)> {
        let first = self
            .marks
            .partition_point(|mark| mark.lines.end.max(mark.lines.start + 1) <= lines.start);
        self.marks[first..]
            .iter()
            .enumerate()
            .map(move |(index, mark)| (first + index, mark))
            .take_while(move |(_, mark)| mark.lines.start < lines.end.max(lines.start + 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn revert(text: &str, lines: Range<usize>, kind: MarkKind, original: &str) -> String {
        let buffer = Buffer::from_text(text);
        let mark = GutterMark {
            lines,
            kind,
            original: original.into(),
        };
        let (range, new) = revert_edit(&mark, &buffer);
        let mut out = text.to_string();
        out.replace_range(range, &new);
        out
    }

    #[test]
    fn reverting_puts_the_base_back() {
        let base = "one\ntwo\nthree\n";
        assert_eq!(
            revert("one\nTWO\nthree\n", 1..2, MarkKind::Modified, "two"),
            base
        );
        assert_eq!(
            revert("one\nnew\ntwo\nthree\n", 1..2, MarkKind::Added, ""),
            base
        );
        assert_eq!(revert("one\nthree\n", 1..1, MarkKind::Deleted, "two"), base);
        // At the end of a text without a final break.
        assert_eq!(
            revert("one\ntwo\nTHREE", 2..3, MarkKind::Modified, "three"),
            "one\ntwo\nthree"
        );
        assert_eq!(
            revert("one\ntwo\nadded", 2..3, MarkKind::Added, ""),
            "one\ntwo"
        );
        assert_eq!(
            revert("one\ntwo", 2..2, MarkKind::Deleted, "three"),
            "one\ntwo\nthree"
        );
        // The text's own line ending.
        assert_eq!(
            revert("one\r\nthree\r\n", 1..1, MarkKind::Deleted, "two\nmore"),
            "one\r\ntwo\r\nmore\r\nthree\r\n"
        );
    }
}
