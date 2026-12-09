//! The occurrences of the selected word (ted #133): when the selection is one whole word, every
//! other whole-word, case-sensitive match of it in the text is marked, in the text, the minimap
//! and the scrollbar track.
//!
//! Painting searches only the visible lines with [`Occurrences::query`]. The whole text is
//! searched in the background in steps ([`crate::state::find::STEP`]) and handed to
//! [`Occurrences::add`], for the minimap, the scrollbar marks and the count. Only the first
//! [`MAX_KEPT`] are kept and counted: past them the count shows as "at least".

use std::ops::Range;

use gpui_kit::Hsla;
use telaio_text::{Rope, SearchOptions, SearchQuery};

/// The most occurrences kept and counted.
pub const MAX_KEPT: usize = 10_000;
/// The longest word that counts as one, in bytes: a longer selection is not a word to look for.
const MAX_WORD: usize = 256;

/// The color of the occurrences in each mode, as `0xRRGGBB`. The fill behind each one is this
/// color with some transparency; its border and its marks are the color itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OccurrenceColor {
    pub light: u32,
    pub dark: u32,
}

impl OccurrenceColor {
    /// The same color in both modes.
    pub fn both(rgb: u32) -> Self {
        Self {
            light: rgb,
            dark: rgb,
        }
    }

    /// The color for the mode.
    pub fn for_mode(&self, dark: bool) -> Hsla {
        gpui_kit::rgb(if dark { self.dark } else { self.light }).into()
    }
}

/// The occurrences of the word selected in one editor.
#[derive(Debug, Clone, Default)]
pub struct Occurrences {
    /// The buffer version and selection the search below belongs to.
    key: Option<(u64, Range<usize>)>,
    /// The selected word as a whole-word, case-sensitive query; `None` when the selection is not
    /// a word.
    pub query: Option<SearchQuery>,
    /// The word of [`Self::query`].
    word: Option<String>,
    /// The first occurrences, in order, at most [`MAX_KEPT`]. The selection is one of them.
    matches: Vec<Range<usize>>,
    /// The whole text was searched, or [`MAX_KEPT`] were found.
    complete: bool,
    /// Bumped by every new search, so the steps of an older one are dropped.
    pub generation: u64,
    /// The scrollbar marks, cached under (generation, occurrence count, rows).
    marks: Option<((u64, usize, usize), Vec<usize>)>,
}

impl Occurrences {
    /// Looks at the selection `selected` of the text `rope` at `version`. When it changed since
    /// the last call, starts over: returns the new generation and the query to search the whole
    /// text with, or `None` (nothing to search, or the same selection as before).
    pub fn sync(
        &mut self,
        rope: &Rope,
        version: u64,
        selected: Range<usize>,
    ) -> Option<(u64, SearchQuery)> {
        let key = (version, selected.clone());
        if self.key.as_ref() == Some(&key) {
            return None;
        }
        let word = selected_word(rope, selected);
        // The same word selected elsewhere in the same text keeps the occurrences found.
        let same_word = self.key.as_ref().is_some_and(|(old, _)| *old == version)
            && match (&self.query, &word) {
                (Some(_), Some(word)) => self.word.as_deref() == Some(word.as_str()),
                _ => false,
            };
        self.key = Some(key);
        if same_word {
            return None;
        }
        self.clear();
        let word = word?;
        let query = SearchQuery::with_options(
            &word,
            SearchOptions {
                case_sensitive: true,
                whole_word: true,
                regex: false,
            },
        )
        .ok()?;
        self.query = Some(query.clone());
        self.word = Some(word);
        Some((self.generation, query))
    }

    /// Forgets the occurrences, and stops a running search.
    pub fn clear(&mut self) {
        self.query = None;
        self.word = None;
        self.matches.clear();
        self.complete = false;
        self.marks = None;
        self.generation += 1;
    }

    /// Makes the next [`Self::sync`] look at the selection again, as after a setting changed.
    pub fn reset(&mut self) {
        self.key = None;
        self.clear();
    }

    /// The occurrences of one background step of `generation`, and whether it was the last.
    /// Returns whether the search should go on.
    pub fn add(&mut self, generation: u64, matches: Vec<Range<usize>>, done: bool) -> bool {
        if generation != self.generation {
            return false;
        }
        let room = MAX_KEPT.saturating_sub(self.matches.len());
        self.matches.extend(matches.into_iter().take(room));
        self.complete = done || self.matches.len() >= MAX_KEPT;
        !self.complete
    }

    /// The occurrences found so far, in order.
    pub fn matches(&self) -> &[Range<usize>] {
        &self.matches
    }

    /// How many occurrences there are, once the search is done, and whether there are more than
    /// that (the search stopped at [`MAX_KEPT`]). `None` while searching or with no word.
    pub fn count(&self) -> Option<(usize, bool)> {
        (self.query.is_some() && self.complete)
            .then_some((self.matches.len(), self.matches.len() >= MAX_KEPT))
    }

    /// Whether `line_range`, the bytes of some lines, holds an occurrence.
    pub fn any_in(&self, bytes: Range<usize>) -> bool {
        let first = self
            .matches
            .partition_point(|found| found.end <= bytes.start);
        self.matches
            .get(first)
            .is_some_and(|found| found.start < bytes.end)
    }

    /// Which of `rows` rows of the scrollbar show a mark, for a document of `lines` lines whose
    /// line starts `line_of` gives: one per row that holds at least one occurrence, in order.
    pub fn marks(
        &mut self,
        rows: usize,
        lines: usize,
        line_of: impl Fn(usize) -> usize,
    ) -> &[usize] {
        let key = (self.generation, self.matches.len(), rows);
        if self.marks.as_ref().is_none_or(|(cached, _)| *cached != key) {
            let lines = lines.max(1);
            let mut marked: Vec<usize> = Vec::new();
            for found in &self.matches {
                let row = line_of(found.start) * rows / lines;
                if marked.last() != Some(&row) {
                    marked.push(row);
                }
            }
            self.marks = Some((key, marked));
        }
        self.marks.as_ref().map_or(&[], |(_, marked)| marked)
    }
}

/// Whether `c` is part of a word: a letter, a digit or `_`, as the `\b` of the search.
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The word `selected` covers in `rope`: one whole word, letters, digits and `_` only, with no
/// word character right before or after it. `None` for anything else.
pub fn selected_word(rope: &Rope, selected: Range<usize>) -> Option<String> {
    if selected.is_empty() || selected.len() > MAX_WORD || selected.end > rope.len() {
        return None;
    }
    if !rope.is_char_boundary(selected.start) || !rope.is_char_boundary(selected.end) {
        return None;
    }
    let word = rope.slice(selected.clone()).to_string();
    if !word.chars().all(is_word) {
        return None;
    }
    // The character before: at most 4 bytes back, from its first byte.
    let before_start = rope.floor_char_boundary(selected.start.saturating_sub(1));
    let before = rope
        .slice(before_start..selected.start)
        .chars()
        .next()
        .is_some_and(is_word);
    let after = rope
        .slice(selected.end..)
        .chars()
        .next()
        .is_some_and(is_word);
    (!before && !after).then_some(word)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn rope(text: &str) -> Rope {
        Rope::from(text)
    }

    fn range_of(text: &str, word: &str, nth: usize) -> Range<usize> {
        let start = text.match_indices(word).nth(nth).map(|(at, _)| at).unwrap();
        start..start + word.len()
    }

    #[test]
    fn a_whole_word_is_a_word() {
        let text = "let palette = theme.palette();";
        assert_eq!(
            selected_word(&rope(text), range_of(text, "palette", 0)).as_deref(),
            Some("palette")
        );
    }

    #[test]
    fn part_of_a_word_spaces_and_lines_are_not() {
        let text = "my_palette palettes a b\nc";
        let r = rope(text);
        // Inside my_palette.
        assert_eq!(selected_word(&r, range_of(text, "palette", 0)), None);
        // The start of palettes.
        assert_eq!(selected_word(&r, range_of(text, "palette", 1)), None);
        // Two words and a space.
        assert_eq!(selected_word(&r, range_of(text, "a b", 0)), None);
        // Across the line break.
        assert_eq!(selected_word(&r, range_of(text, "b\nc", 0)), None);
        assert_eq!(selected_word(&r, 3..3), None);
    }

    #[test]
    fn unicode_words() {
        let text = "año = año + 1";
        assert_eq!(
            selected_word(&rope(text), range_of(text, "año", 1)).as_deref(),
            Some("año")
        );
    }

    #[test]
    fn sync_starts_a_search_only_when_the_word_changes() {
        let text = "a palette, palette and palettes";
        let r = rope(text);
        let mut occurrences = Occurrences::default();
        let (generation, query) = occurrences
            .sync(&r, 1, range_of(text, "palette", 0))
            .unwrap();
        let mut found = Vec::new();
        query.find_in(&r, 0..r.len(), |range| {
            found.push(range);
            true
        });
        // Whole words, so not inside "palettes".
        assert_eq!(found.len(), 2);
        assert!(!occurrences.add(generation, found, true));
        assert_eq!(occurrences.count(), Some((2, false)));
        // The same selection: nothing to do.
        assert!(
            occurrences
                .sync(&r, 1, range_of(text, "palette", 0))
                .is_none()
        );
        // The same word elsewhere: the occurrences stay.
        assert!(
            occurrences
                .sync(&r, 1, range_of(text, "palette", 1))
                .is_none()
        );
        assert_eq!(occurrences.count(), Some((2, false)));
        // Another word: a new search.
        assert!(occurrences.sync(&r, 1, range_of(text, "and", 0)).is_some());
        assert_eq!(occurrences.count(), None);
        // No word: cleared.
        assert!(occurrences.sync(&r, 1, 0..0).is_none());
        assert!(occurrences.query.is_none());
        assert!(occurrences.matches().is_empty());
    }

    #[test]
    fn an_old_generation_is_dropped_and_the_count_stops_at_the_cap() {
        let r = rope("x");
        let mut occurrences = Occurrences::default();
        let (generation, _) = occurrences.sync(&r, 1, 0..1).unwrap();
        assert!(!occurrences.add(generation + 1, vec![0..1, 2..3], true));
        assert!(occurrences.matches().is_empty());
        let many: Vec<_> = (0..MAX_KEPT + 5).map(|at| at..at + 1).collect();
        assert!(!occurrences.add(generation, many, false));
        assert_eq!(occurrences.count(), Some((MAX_KEPT, true)));
    }

    #[test]
    fn any_in_finds_an_occurrence_in_a_range() {
        let r = rope("x");
        let mut occurrences = Occurrences::default();
        let (generation, _) = occurrences.sync(&r, 1, 0..1).unwrap();
        occurrences.add(generation, vec![10..15, 40..45], true);
        assert!(occurrences.any_in(0..11));
        assert!(!occurrences.any_in(15..40));
        assert!(occurrences.any_in(44..50));
        assert!(!occurrences.any_in(45..100));
    }
}
