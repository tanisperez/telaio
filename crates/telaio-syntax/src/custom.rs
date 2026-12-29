//! Languages an app adds while it runs, as ted's plugins do (ted #225). One may use the grammar
//! of a built-in language, and an [`Analyzer`] that reads the whole text on the thread of the
//! parse: what it finds is kept with the tree ([`SyntaxTree`]), follows the edits as the tree
//! does, and is only looked up when painting.
//!
//! [`SyntaxTree`]: crate::SyntaxTree

use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, PoisonError, RwLock};

use telaio_text::TextChange;

use crate::{Comment, ConfigTarget, Highlight, HighlightSpan, Language};

/// Reads the text of a custom language. Every method may block: they are called in the background.
pub trait Analyzer: Send + Sync {
    /// The colors, the links and the problems of `text`, a whole document. Called on the thread of
    /// [`SyntaxTree::parse`](crate::SyntaxTree::parse).
    fn analyze(&self, text: &str) -> Analysis;

    /// What else it does. The editor asks for nothing more. Cheap: not in the background.
    fn services(&self) -> Services {
        Services::default()
    }

    /// What can be written at the byte `offset` of `text`.
    fn complete(&self, text: &str, offset: usize) -> Completions {
        let _ = (text, offset);
        Completions::default()
    }

    /// What there is at the byte `offset` of `text`, for a tooltip.
    fn hover(&self, text: &str, offset: usize) -> Option<HoverText> {
        let _ = (text, offset);
        None
    }
}

/// What an [`Analyzer`] does besides [`Analyzer::analyze`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Services {
    pub completes: bool,
    /// Besides the words, what makes the editor ask how to go on when it is typed, as `.`.
    pub triggers: Vec<String>,
    pub hovers: bool,
}

/// The answer of [`Analyzer::complete`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Completions {
    /// Where what they replace starts, before the offset asked for and in its line. Without it, the
    /// word before the offset.
    pub start: Option<usize>,
    /// All of them, in order: the editor leaves the ones that go with what is typed.
    pub items: Vec<Completion>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Completion {
    pub label: String,
    /// A few words at the right. It may be empty.
    pub detail: String,
    /// What it is, under the list. It may be empty.
    pub documentation: String,
    /// What is written.
    pub insert: String,
}

/// The answer of [`Analyzer::hover`]. Any of the two may be empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HoverText {
    /// In the font of the code.
    pub title: String,
    pub text: String,
}

/// Something wrong in the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub severity: Severity,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

/// What an [`Analyzer`] finds. Ranges are in bytes. They are expected in order and without
/// overlaps: the ones that are not, or that do not fit the text, are left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Analysis {
    /// Painted over the grammar's colors. `None` is plain text, and hides them too.
    pub colors: Vec<(Range<usize>, Option<Highlight>)>,
    /// What go to definition follows.
    pub links: Vec<(Range<usize>, ConfigTarget)>,
    /// Underlined, in any order. An empty one takes the character after it, or the one before at the
    /// end of a line.
    pub problems: Vec<(Range<usize>, Problem)>,
}

/// The comment of a [`LanguageDefinition`], as [`Comment`] with owned text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentDefinition {
    Line(String),
    Block(String, String),
}

/// A language to add with [`Language::add`].
#[derive(Clone, Default)]
pub struct LanguageDefinition {
    /// Unique among the custom ones. Not shown.
    pub id: String,
    pub name: String,
    /// Without the dot, in any case.
    pub extensions: Vec<String>,
    /// Whole names, in any case.
    pub file_names: Vec<String>,
    pub comment: Option<CommentDefinition>,
    /// The built-in language whose grammar parses it.
    pub grammar: Option<Language>,
    pub analyzer: Option<Arc<dyn Analyzer>>,
}

/// A language added with [`Language::add`]. Two are the same only if they come from the same call.
#[derive(Clone, Copy)]
pub struct CustomLanguage(&'static Added);

struct Added {
    id: String,
    name: String,
    /// In lowercase.
    extensions: Vec<String>,
    file_names: Vec<String>,
    /// Both, as [`Language::extensions`] lists them.
    listed: Vec<&'static str>,
    comment: Option<Comment>,
    grammar: Language,
}

impl PartialEq for CustomLanguage {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}

impl Eq for CustomLanguage {}

impl Hash for CustomLanguage {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.id.hash(state);
    }
}

impl fmt::Debug for CustomLanguage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.id)
    }
}

type InUse = (CustomLanguage, Option<Arc<dyn Analyzer>>);

/// The ones in use with their analyzers, in the order they were added.
static LANGUAGES: RwLock<Vec<InUse>> = RwLock::new(Vec::new());

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

impl CustomLanguage {
    /// Its id, as it was added.
    pub fn id(self) -> &'static str {
        &self.0.id
    }

    pub(crate) fn name(self) -> &'static str {
        &self.0.name
    }

    pub(crate) fn listed(self) -> &'static [&'static str] {
        &self.0.listed
    }

    pub(crate) fn comment(self) -> Option<Comment> {
        self.0.comment
    }

    /// The language whose grammar it uses, or plain text.
    pub(crate) fn grammar(self) -> Language {
        self.0.grammar
    }

    /// `None` too once the language is removed.
    pub(crate) fn analyzer(self) -> Option<Arc<dyn Analyzer>> {
        let languages = LANGUAGES.read().unwrap_or_else(PoisonError::into_inner);
        let (_, analyzer) = languages.iter().find(|(language, _)| *language == self)?;
        analyzer.clone()
    }
}

impl Language {
    /// Adds a language: from now on [`Language::detect`] and [`Language::all`] know it. A file a
    /// built-in language recognizes stays with it, and an id already in use is replaced.
    ///
    /// Its names stay in memory for as long as the process, so this is for things that happen a
    /// few times, not in a loop.
    pub fn add(definition: LanguageDefinition) -> Language {
        let lower = |names: Vec<String>| -> Vec<String> {
            names.iter().map(|name| name.to_lowercase()).collect()
        };
        let listed = (definition.extensions.iter().map(|name| format!(".{name}")))
            .chain(definition.file_names.iter().cloned())
            .map(leak)
            .collect();
        let added = CustomLanguage(Box::leak(Box::new(Added {
            id: definition.id,
            name: definition.name,
            extensions: lower(definition.extensions),
            file_names: lower(definition.file_names),
            listed,
            comment: definition.comment.map(|comment| match comment {
                CommentDefinition::Line(token) => Comment::Line(leak(token)),
                CommentDefinition::Block(start, end) => Comment::Block(leak(start), leak(end)),
            }),
            grammar: match definition.grammar {
                None | Some(Language::Custom(_)) => Language::PlainText,
                Some(language) => language,
            },
        })));
        let mut languages = LANGUAGES.write().unwrap_or_else(PoisonError::into_inner);
        languages.retain(|(language, _)| language.0.id != added.0.id);
        languages.push((added, definition.analyzer));
        Language::Custom(added)
    }

    /// Removes a language added with [`Language::add`] and lets its analyzer go. A document that
    /// still has it keeps the colors of its grammar until the app gives it another one.
    pub fn remove(self) {
        if let Language::Custom(language) = self {
            LANGUAGES
                .write()
                .unwrap_or_else(PoisonError::into_inner)
                .retain(|(other, _)| *other != language);
        }
    }

    /// Every language, the added ones included: plain text first, then by name.
    pub fn all() -> Vec<Language> {
        let mut all = Language::ALL.to_vec();
        let languages = LANGUAGES.read().unwrap_or_else(PoisonError::into_inner);
        if !languages.is_empty() {
            all.extend(
                languages
                    .iter()
                    .map(|(language, _)| Language::Custom(*language)),
            );
            all[1..].sort_by_cached_key(|language| language.name().to_lowercase());
        }
        all
    }

    /// Whether it was added with [`Language::add`].
    pub fn is_custom(self) -> bool {
        matches!(self, Language::Custom(_))
    }

    /// Who reads the text of a language added with [`Language::add`].
    pub fn analyzer(self) -> Option<Arc<dyn Analyzer>> {
        match self {
            Language::Custom(language) => language.analyzer(),
            _ => None,
        }
    }

    /// The built-in language that parses this one: itself, except for an added one, whose
    /// analyzer is left out. For a fragment of a document, and for the main thread.
    pub fn built_in(self) -> Language {
        match self {
            Language::Custom(language) => language.grammar(),
            language => language,
        }
    }
}

/// The added language of a file no built-in one recognizes: by its whole name first.
pub(crate) fn detect(path: &Path) -> Option<Language> {
    let languages = LANGUAGES.read().unwrap_or_else(PoisonError::into_inner);
    if languages.is_empty() {
        return None;
    }
    let name = path.file_name()?.to_str()?.to_lowercase();
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    let by_name = |(language, _): &&InUse| language.0.file_names.contains(&name);
    let by_extension = |(language, _): &&InUse| {
        extension.is_some_and(|extension| language.0.extensions.iter().any(|e| e == extension))
    };
    (languages.iter().find(by_name))
        .or_else(|| languages.iter().find(by_extension))
        .map(|(language, _)| Language::Custom(*language))
}

/// An [`Analysis`] checked, that follows the edits of its document.
#[derive(Clone, Default)]
pub(crate) struct Analyzed {
    colors: Vec<(Range<usize>, Option<Highlight>)>,
    /// Each range with the index of its target.
    links: Vec<(Range<usize>, usize)>,
    targets: Arc<[ConfigTarget]>,
    /// Each range with the index of its problem.
    problems: Vec<(Range<usize>, usize)>,
    messages: Arc<[Problem]>,
}

impl Analyzed {
    pub fn new(analysis: Analysis, text: &str) -> Self {
        let mut colors = analysis.colors;
        keep_valid(&mut colors, text);
        let mut links = analysis.links;
        keep_valid(&mut links, text);
        let (ranges, targets): (Vec<_>, Vec<_>) = links.into_iter().unzip();
        let mut problems = analysis.problems;
        for (range, _) in &mut problems {
            if range.start == range.end {
                *range = beside(text, range.start);
            }
        }
        problems.sort_by_key(|(range, _)| range.start);
        keep_valid(&mut problems, text);
        let (places, messages): (Vec<_>, Vec<_>) = problems.into_iter().unzip();
        Self {
            colors,
            links: ranges.into_iter().zip(0..).collect(),
            targets: targets.into(),
            problems: places.into_iter().zip(0..).collect(),
            messages: messages.into(),
        }
    }

    /// Moves everything with an edit of the document.
    pub fn edit(&mut self, change: &TextChange) {
        shift(&mut self.colors, change);
        shift(&mut self.links, change);
        shift(&mut self.problems, change);
    }

    /// The problems inside `clip`, in order.
    pub fn problems(
        &self,
        clip: Range<usize>,
    ) -> impl Iterator<Item = (Range<usize>, &Problem)> + '_ {
        let from = (self.problems).partition_point(|(range, _)| range.end <= clip.start);
        self.problems[from..]
            .iter()
            .take_while(move |(range, _)| range.start < clip.end)
            .map(|(range, problem)| (range.clone(), &self.messages[*problem]))
    }

    /// The link at `offset`, its end included.
    pub fn link_at(&self, offset: usize) -> Option<(Range<usize>, ConfigTarget)> {
        let from = self.links.partition_point(|(range, _)| range.end < offset);
        let (range, target) = self.links.get(from)?;
        (range.start <= offset).then(|| (range.clone(), self.targets[*target].clone()))
    }

    /// Paints the colors over `base`, sorted spans without overlaps inside `clip`. Linear.
    pub fn paint(&self, base: Vec<HighlightSpan>, clip: Range<usize>) -> Vec<HighlightSpan> {
        let from = (self.colors).partition_point(|(range, _)| range.end <= clip.start);
        let colors = self.colors[from..]
            .iter()
            .take_while(|(range, _)| range.start < clip.end);
        let mut out = Vec::with_capacity(base.len());
        let mut base = base.into_iter();
        let mut next = base.next();
        for (range, highlight) in colors {
            while let Some(span) = next.take_if(|span| span.range.start < range.end) {
                if span.range.start < range.start {
                    out.push(HighlightSpan {
                        range: span.range.start..span.range.end.min(range.start),
                        highlight: span.highlight,
                    });
                }
                next = if span.range.end > range.end {
                    // What is left of it may be under the next color.
                    Some(HighlightSpan {
                        range: range.end..span.range.end,
                        highlight: span.highlight,
                    })
                } else {
                    base.next()
                };
            }
            let range = range.start.max(clip.start)..range.end.min(clip.end);
            if let Some(highlight) = *highlight {
                out.push(HighlightSpan { range, highlight });
            }
        }
        out.extend(next);
        out.extend(base);
        out
    }
}

/// The character after `offset`, or the one before it at the end of a line.
fn beside(text: &str, offset: usize) -> Range<usize> {
    let Some((before, after)) = text.split_at_checked(offset) else {
        return offset..offset;
    };
    match after.chars().next().filter(|c| !matches!(c, '\n' | '\r')) {
        Some(next) => offset..offset + next.len_utf8(),
        None => {
            let previous = before.chars().next_back().filter(|c| *c != '\n');
            offset - previous.map_or(0, char::len_utf8)..offset
        }
    }
}

/// Leaves out what is empty, overlaps what comes before, or does not fit `text`.
fn keep_valid<T>(items: &mut Vec<(Range<usize>, T)>, text: &str) {
    let mut end = 0;
    items.retain(|(range, _)| {
        let valid = range.start >= end
            && range.start < range.end
            && text.is_char_boundary(range.start)
            && text.is_char_boundary(range.end);
        if valid {
            end = range.end;
        }
        valid
    });
}

/// Moves the ranges with an edit. One that has the edit inside grows or shrinks with it, and one
/// that loses an end to it is cut there.
fn shift<T>(items: &mut Vec<(Range<usize>, T)>, change: &TextChange) {
    let (start, old_end, new_end) = (change.start_byte, change.old_end_byte, change.new_end_byte);
    let first = items.partition_point(|(range, _)| range.end <= start);
    let mut emptied = false;
    for (range, _) in &mut items[first..] {
        if range.start >= old_end {
            range.start = range.start - old_end + new_end;
        } else if range.start > start {
            range.start = new_end;
        }
        range.end = if range.end >= old_end {
            range.end - old_end + new_end
        } else {
            start
        };
        emptied |= range.start >= range.end;
    }
    if emptied {
        items.retain(|(range, _)| range.start < range.end);
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::single_range_in_vec_init)]
mod tests {
    use pretty_assertions::assert_eq;
    use telaio_text::Buffer;

    use super::*;
    use crate::SyntaxTree;

    const MAX: usize = 1024 * 1024;

    /// `<%` to `%>` as plain text with its words as keywords, and each `@word` a link to a type.
    struct Scriptlets;

    impl Analyzer for Scriptlets {
        fn analyze(&self, text: &str) -> Analysis {
            let mut analysis = Analysis::default();
            let mut from = 0;
            while let Some(open) = text[from..].find("<%").map(|at| from + at) {
                let close = text[open..].find("%>").map_or(text.len(), |at| open + at);
                let mut at = open;
                for word in text[open..close].split_inclusive(' ') {
                    let end = at + word.trim_end().len();
                    if let Some(name) = text[at..end].strip_prefix('@') {
                        (analysis.links).push((at..end, ConfigTarget::Type(name.to_string())));
                    }
                    analysis.colors.push((at..end, Some(Highlight::Keyword)));
                    (analysis.colors).push((end..at + word.len(), None));
                    at += word.len();
                }
                from = close;
            }
            analysis
        }
    }

    fn definition(id: &str) -> LanguageDefinition {
        LanguageDefinition {
            id: id.into(),
            name: format!("Name of {id}"),
            extensions: vec![id.to_uppercase()],
            file_names: vec![format!("{id}file")],
            comment: Some(CommentDefinition::Block("<%--".into(), "--%>".into())),
            grammar: Some(Language::Json),
            analyzer: Some(Arc::new(Scriptlets)),
        }
    }

    fn painted(
        tree: &SyntaxTree,
        buffer: &Buffer,
        range: Range<usize>,
    ) -> Vec<(String, Highlight)> {
        let text = buffer.rope().to_string();
        tree.highlights(buffer, range)
            .into_iter()
            .map(|span| (text[span.range].to_string(), span.highlight))
            .collect()
    }

    #[test]
    fn a_language_is_known_until_it_is_removed() {
        let detect = |name: &str| Language::detect(Path::new(name));
        assert_eq!(detect("a.one"), Language::PlainText);
        let one = Language::add(definition("one"));
        assert_eq!(detect("a.one"), one);
        assert_eq!(detect("a.ONE"), one);
        assert_eq!(detect("dir/OneFile"), one);
        assert_eq!(one.name(), "Name of one");
        assert_eq!(one.extensions(), [".ONE", "onefile"]);
        assert_eq!(one.comment(), Some(Comment::Block("<%--", "--%>")));
        assert_eq!(one.built_in(), Language::Json);
        assert!(one.has_grammar());
        assert!(Language::all().contains(&one));
        one.remove();
        assert_eq!(detect("a.one"), Language::PlainText);
        assert!(!Language::all().contains(&one));
    }

    #[test]
    fn problems_are_checked_and_follow_the_edits() {
        struct Wrong;
        impl Analyzer for Wrong {
            fn analyze(&self, _: &str) -> Analysis {
                let problem = |range: Range<usize>, message: &str| {
                    let severity = Severity::Error;
                    let message = message.to_string();
                    (range, Problem { severity, message })
                };
                Analysis {
                    problems: vec![
                        problem(9..9, "end"),
                        problem(0..2, "first"),
                        problem(1..3, "over the first"),
                        problem(4..4, "at the end of a line"),
                        problem(6..7, "half a character"),
                        problem(40..50, "out"),
                    ],
                    ..Analysis::default()
                }
            }
        }
        let mut wrong = definition("wrong");
        wrong.analyzer = Some(Arc::new(Wrong));
        let wrong = Language::add(wrong);
        let mut buffer = Buffer::from_text("abcd\n ñxy");
        buffer.track_changes();
        let tree = SyntaxTree::parse(wrong, &buffer, None, MAX).expect("tree");
        let found = |tree: &SyntaxTree, clip: Range<usize>| -> Vec<(Range<usize>, String)> {
            (tree.problems(clip).into_iter())
                .map(|(range, problem)| (range, problem.message.clone()))
                .collect()
        };
        let all = [
            (0..2, "first"),
            (3..4, "at the end of a line"),
            (9..10, "end"),
        ];
        let all = all.map(|(range, message)| (range, message.to_string()));
        assert_eq!(found(&tree, 0..100), all);
        assert_eq!(found(&tree, 2..5), all[1..2]);
        buffer.insert(0, "--");
        let changes = buffer.take_changes().expect("changes");
        let moved = tree.edited(&changes, buffer.version());
        assert_eq!(found(&moved, 0..100)[1].0, 5..6);
        wrong.remove();
    }

    #[test]
    fn a_built_in_language_keeps_its_files() {
        let mut wants = definition("wants");
        wants.extensions = vec!["rs".into()];
        wants.file_names = vec!["Makefile".into()];
        let wants = Language::add(wants);
        assert_eq!(Language::detect(Path::new("a.rs")), Language::Rust);
        assert_eq!(Language::detect(Path::new("Makefile")), Language::Make);
        wants.remove();
    }

    #[test]
    fn the_same_id_again_takes_its_place() {
        let first = Language::add(definition("again"));
        let second = Language::add(definition("again"));
        assert_ne!(first, second);
        assert_eq!(Language::detect(Path::new("a.again")), second);
        let known = Language::all();
        assert!(known.contains(&second) && !known.contains(&first));
        second.remove();
    }

    #[test]
    fn colors_go_over_the_grammar() {
        let language = Language::add(definition("over"));
        let text = r#"{"a": "x <% if @Foo y %> z"}"#;
        let buffer = Buffer::from_text(text);
        let tree = SyntaxTree::parse(language, &buffer, None, MAX).expect("a tree");
        let expected = [
            ("\"a\"", Highlight::Property),
            ("\"x ", Highlight::String),
            ("<%", Highlight::Keyword),
            ("if", Highlight::Keyword),
            ("@Foo", Highlight::Keyword),
            ("y", Highlight::Keyword),
            ("%> z\"", Highlight::String),
        ]
        .map(|(text, highlight)| (text.to_string(), highlight));
        assert_eq!(painted(&tree, &buffer, 0..text.len()), expected);
        let from = text.find("f @Foo").expect("it is there");
        assert_eq!(
            painted(&tree, &buffer, from..from + 4),
            [
                ("f".to_string(), Highlight::Keyword),
                ("@F".to_string(), Highlight::Keyword)
            ]
        );
        language.remove();
    }

    #[test]
    fn without_a_grammar_only_its_colors() {
        let language = Language::add(LanguageDefinition {
            grammar: None,
            ..definition("bare")
        });
        assert!(language.has_grammar());
        let buffer = Buffer::from_text("a <%b c");
        let tree = SyntaxTree::parse(language, &buffer, None, MAX).expect("a tree");
        assert_eq!(
            painted(&tree, &buffer, 0..7),
            [
                ("<%b".to_string(), Highlight::Keyword),
                ("c".to_string(), Highlight::Keyword)
            ]
        );
        language.remove();
        assert!(!language.has_grammar());
        assert!(SyntaxTree::parse(language, &buffer, None, MAX).is_none());
    }

    #[test]
    fn colors_and_links_follow_the_edits() {
        let language = Language::add(LanguageDefinition {
            grammar: None,
            ..definition("moves")
        });
        let mut buffer = Buffer::from_text("a <% if @Foo b");
        buffer.track_changes();
        let tree = SyntaxTree::parse(language, &buffer, None, MAX).expect("a tree");
        let link = |tree: &SyntaxTree, offset| tree.link_at(offset).map(|(range, _)| range);
        assert_eq!(link(&tree, 8), Some(8..12));
        assert_eq!(link(&tree, 12), Some(8..12));
        assert_eq!(link(&tree, 7), None);
        assert_eq!(
            tree.link_at(10).map(|(_, target)| target),
            Some(ConfigTarget::Type("Foo".into()))
        );
        // Before everything, and then inside the link.
        buffer.replace(0..0, "xyz");
        buffer.replace(13..13, "oo");
        let changes = buffer.take_changes().expect("tracked");
        let tree = tree.edited(&changes, buffer.version());
        assert_eq!(link(&tree, 11), Some(11..17));
        let expected = ["<%", "if", "@Fooo", "b"];
        let got: Vec<String> = painted(&tree, &buffer, 0..buffer.len())
            .into_iter()
            .map(|(text, _)| text)
            .collect();
        assert_eq!(got.len(), expected.len(), "{got:?}");
        assert_eq!(got[..2], expected[..2]);
        language.remove();
    }

    #[test]
    fn moving_the_ranges() {
        let change = |start, old_end, new_end| TextChange {
            start_byte: start,
            old_end_byte: old_end,
            new_end_byte: new_end,
            start_position: (0, start),
            old_end_position: (0, old_end),
            new_end_position: (0, new_end),
        };
        let moved = |change: TextChange| {
            let mut items = vec![(2..4, ()), (6..10, ()), (12..14, ())];
            shift(&mut items, &change);
            items
                .into_iter()
                .map(|(range, ())| range)
                .collect::<Vec<_>>()
        };
        assert_eq!(moved(change(0, 0, 3)), [5..7, 9..13, 15..17]);
        assert_eq!(moved(change(4, 4, 5)), [2..4, 7..11, 13..15]);
        assert_eq!(moved(change(7, 8, 7)), [2..4, 6..9, 11..13]);
        assert_eq!(moved(change(3, 8, 3)), [2..3, 3..5, 7..9]);
        assert_eq!(moved(change(5, 11, 6)), [2..4, 7..9]);
        assert!(moved(change(0, 20, 0)).is_empty());
    }

    #[test]
    fn what_an_analyzer_gets_wrong_is_left_out() {
        let text = "añb";
        let analysis = Analysis {
            colors: vec![
                (0..1, Some(Highlight::Type)),
                (0..1, Some(Highlight::Number)),
                (1..1, Some(Highlight::Type)),
                (1..2, Some(Highlight::Type)),
                (3..4, Some(Highlight::String)),
                (2..3, Some(Highlight::Type)),
                (4..90, Some(Highlight::Type)),
                #[allow(clippy::reversed_empty_ranges)]
                (4..2, Some(Highlight::Type)),
            ],
            links: vec![(0..90, ConfigTarget::Name("a".into()))],
            ..Analysis::default()
        };
        let analyzed = Analyzed::new(analysis, text);
        assert_eq!(
            analyzed.colors,
            [
                (0..1, Some(Highlight::Type)),
                (3..4, Some(Highlight::String))
            ]
        );
        assert!(analyzed.links.is_empty());
    }
}
