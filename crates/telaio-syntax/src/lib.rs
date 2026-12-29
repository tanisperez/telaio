//! Language detection and syntax highlighting: tree-sitter for code, a light highlighter for
//! logs and batch files. No `gpui`; the work is blocking and meant for a background executor, and only the
//! visible range is queried per frame.
//!
//! The flow for a document:
//!
//! 1. [`Language::detect`] from the path, shown in the status bar with [`Language::name`].
//! 2. [`SyntaxTree::parse`] on a background thread with a clone of the buffer (cloning is O(1)).
//! 3. On every frame, [`SyntaxTree::highlights`] for the visible byte range.
//! 4. After edits, take the buffer's changes (`Buffer::track_changes` once, then
//!    `Buffer::take_changes`), call [`SyntaxTree::edited`] to get a tree the editor can paint at
//!    once (its ranges follow the text), and reparse in the background passing that tree as
//!    `previous`.
//!
//! An app can add languages while it runs with [`Language::add`].
//!
//! A Helm template is parsed as YAML and its Go template expressions are painted on top.
//!
//! Logs, batch files and the line based config files have no tree: [`highlight_log_line`] and
//! the highlighters of [`Language::line_highlighter`] work on the text of one line.

mod batch;
mod config;
mod custom;
mod editorconfig;
mod gitignore;
mod grammar;
mod helm;
mod highlight;
mod language;
mod log;
#[cfg(feature = "markdown-preview")]
mod markdown;
mod properties;
mod references;
mod supertypes;
mod symbols;
mod tree;

pub use batch::highlight_batch_line;
pub use config::{ConfigTarget, config_reference_at, config_symbols};
pub use custom::{
    Analysis, Analyzer, CommentDefinition, Completion, Completions, CustomLanguage, HoverText,
    LanguageDefinition, Problem, Services, Severity,
};
pub use editorconfig::highlight_editorconfig_line;
pub use gitignore::highlight_gitignore_line;
pub use highlight::{Highlight, HighlightSpan};
pub use language::{Comment, Language};
pub use log::highlight_log_line;
#[cfg(feature = "markdown-preview")]
pub use markdown::{
    Block, BlockKind, Inline, InlineSpan, InlineStyle, List, ListItem, MarkdownDocument, Table,
    parse_markdown, word_count,
};
pub use properties::{highlight_env_line, highlight_properties_line};
pub use supertypes::Supertype;
pub use symbols::{
    FileSymbols, Import, Reference, ReferenceKind, Symbol, SymbolKind, file_symbols, file_tags,
    has_symbols, has_tags, reference_at,
};
pub use tree::SyntaxTree;
