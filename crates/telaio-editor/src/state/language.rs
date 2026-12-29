//! The plain part of what the language of the document answers ([`telaio_syntax::Analyzer`]): the
//! word being written, and the rows of the autocompletion menu that go with it.

use telaio_syntax::Completion;

/// Whether `c` is part of a word.
pub fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Where the word at the end of `text` starts. The length of `text` with no word there.
pub fn word_start(text: &str) -> usize {
    text.char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(text.len(), |(index, _)| index)
}

/// The rows that go with `typed`, in any case: first the ones that start with it, then the ones
/// that have it somewhere, each group in the order given. None when the only one is already
/// written.
pub fn matching<'a>(items: &'a [Completion], typed: &str) -> Vec<&'a Completion> {
    let wanted = typed.to_lowercase();
    let (mut found, mut inside) = (Vec::new(), Vec::new());
    for item in items {
        let label = item.label.to_lowercase();
        if label.starts_with(&wanted) {
            found.push(item);
        } else if label.contains(&wanted) {
            inside.push(item);
        }
    }
    found.append(&mut inside);
    match found[..] {
        [only] if only.insert == typed => Vec::new(),
        _ => found,
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn a_word_ends_at_the_cursor() {
        assert_eq!(word_start("a = SU"), 4);
        assert_eq!(word_start("año_1"), 0);
        assert_eq!(word_start("a."), 2);
        assert_eq!(word_start(""), 0);
    }

    #[test]
    fn rows_go_with_what_is_typed() {
        let items = ["CONSUMO", "SUMA", "SUBSTR", "PUT"].map(|label| Completion {
            label: label.into(),
            insert: label.into(),
            ..Completion::default()
        });
        let labels = |typed: &str| -> Vec<&str> {
            (matching(&items, typed).into_iter())
                .map(|item| item.label.as_str())
                .collect()
        };
        assert_eq!(labels(""), ["CONSUMO", "SUMA", "SUBSTR", "PUT"]);
        assert_eq!(labels("su"), ["SUMA", "SUBSTR", "CONSUMO"]);
        assert_eq!(labels("put"), ["PUT"]);
        assert!(labels("PUT").is_empty());
        assert!(labels("x").is_empty());
    }
}
