//! [`plural!`](crate::plural): the text of a plural key, read from the calling crate's own
//! translation tables.
//!
//! A function in telaio-app could only read telaio-app's tables, because `rust_i18n::t!` looks up
//! the tables of the crate it expands in. The macro expands in the caller, so each app and each
//! telaio crate keeps its own `<key>.one` and `<key>.other` pairs.

/// The translation of the plural keys `<key>.one` and `<key>.other` for `count` (a `usize`), with
/// `count` available in the text as `%{count}`, written as the active language writes numbers
/// (`1,234`). Returns a `String`.
///
/// The calling crate must depend on `rust-i18n` and call `rust_i18n::i18n!`.
///
/// For example, with `files.one: "%{count} file"` and `files.other: "%{count} files"`,
/// `telaio_app::plural!("files", 1234)` gives `1,234 files` in English.
#[macro_export]
macro_rules! plural {
    ($key:expr, $count:expr $(,)?) => {{
        let count: usize = $count;
        let key = $crate::language::plural_key($key, count);
        let count_text = $crate::number::format_integer(count as u64);
        rust_i18n::t!(key.as_str(), count = count_text).to_string()
    }};
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    // telaio-app has no plural key of its own: a missing key reads as itself, which shows the
    // form the macro picked. The count's formatting is `number::format_integer`'s, tested there.
    #[test]
    fn picks_the_one_form_for_exactly_one() {
        assert_eq!(
            crate::plural!("plural_test.none", 1),
            "plural_test.none.one"
        );
        assert_eq!(
            crate::plural!("plural_test.none", 0),
            "plural_test.none.other"
        );
        assert_eq!(
            crate::plural!("plural_test.none", 2),
            "plural_test.none.other"
        );
    }
}
