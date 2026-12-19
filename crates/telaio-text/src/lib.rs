//! The text buffer of telaio's editor (moved from ted): the rope, positions, edits and their
//! undo history, line endings and indentation detection, word boundaries.
//! No IO and no `gpui`, so everything here is unit tested.
//!
//! Every index is a byte offset into the UTF-8 text, as in `ropey` 2. Lines are split on LF; a
//! CRLF line ends with a `\r` that [`Buffer::line`] leaves out.

mod buffer;
mod cleanup;
mod convert;
mod detect;
mod history;
mod load;
mod natural;
mod search;
mod words;

pub use buffer::{Buffer, LineEdit, Position, TextChange};
pub use cleanup::cleanup_edits;
pub use convert::{indent_edits, line_ending_edits, map_offset};
pub use detect::{Indent, LineEnding, SAMPLE_LEN, detect_indent, detect_line_ending};
pub use history::{Edit, EditKind, History, Selection};
pub use load::{FileContent, LoadError, LoadedFile, load_file, load_head};
pub use natural::natural_cmp;
pub use ropey::{Rope, RopeSlice};
pub use search::{QueryError, RegexError, SearchOptions, SearchQuery, preserve_case, regex_error};
pub use words::{next_word_end, previous_word_start};
