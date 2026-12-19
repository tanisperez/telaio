//! The What's new tab: the release notes of the running version, which the app embeds at build
//! time from `release-notes/X.Y.Z.md` (the same file its GitHub release is created from), and
//! when it opens by itself: once after an update, never on a first install nor on a pre-release
//! build.
//!
//! The plain part ([`opens_at_startup`], [`records`], [`link_issues`]) is tested without a window.
//! [`WhatsNewView`] renders the tab: a header with the version and a link to its GitHub release,
//! the notes as Markdown, parsed once when the view is built, and the "Show after an update"
//! checkbox, which the app saves when [`WhatsNewEvent::ShowAfterUpdate`] arrives.
//!
//! The app keeps its `build.rs` that embeds the notes, the setting, and the tab that holds the
//! view.

mod view;

pub use view::{WhatsNewEvent, WhatsNewView};

/// The last version that ran, as the app recorded it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LastSeen {
    /// The app never ran here: no settings, no recent files, no recorded version.
    FirstRun,
    /// The app ran before, but a version too old to record itself.
    Unrecorded,
    /// The last stable version that ran.
    Version(String),
}

/// Whether the What's new tab opens at startup: only for a stable version newer than the last
/// one that ran, with notes to show, when `enabled` (the `show_whats_new` setting) is on.
pub fn opens_at_startup(current: &str, last: &LastSeen, enabled: bool, has_notes: bool) -> bool {
    let Some(current) = stable(current) else {
        return false;
    };
    if !enabled || !has_notes {
        return false;
    }
    match last {
        LastSeen::FirstRun => false,
        LastSeen::Unrecorded => true,
        LastSeen::Version(seen) => stable(seen).is_none_or(|seen| current > seen),
    }
}

/// Whether `current` is recorded as the last version that ran: only stable versions, so a
/// release candidate never hides the notes of the release that follows it.
pub fn records(current: &str) -> bool {
    stable(current).is_some()
}

/// `X.Y.Z` as numbers, `None` for a pre-release (`0.6.0-rc.1`, `0.6.0-dev`) or anything else.
fn stable(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.trim().split('.');
    let mut next = || parts.next()?.parse::<u64>().ok();
    let parsed = (next()?, next()?, next()?);
    parts.next().is_none().then_some(parsed)
}

/// `markdown` with every issue reference (`#123`) turned into a link to it, except inside code
/// and where it is already a link (`[#123](...)`). GitHub sends `/issues/N` of a pull request on
/// to the pull request.
pub fn link_issues(markdown: &str, repository: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut fenced = false;
    for line in markdown.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            out.push_str(line);
            continue;
        }
        if fenced {
            out.push_str(line);
            continue;
        }
        let mut in_code = false;
        let mut previous: Option<char> = None;
        let mut chars = line.char_indices().peekable();
        while let Some((index, character)) = chars.next() {
            if character == '`' {
                in_code = !in_code;
            }
            let starts_reference = character == '#'
                && !in_code
                && !previous.is_some_and(|before| before.is_alphanumeric() || before == '[')
                && chars.peek().is_some_and(|(_, next)| next.is_ascii_digit());
            if starts_reference {
                let digits: String = line[index + 1..]
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                let rest = &line[index + 1 + digits.len()..];
                if !rest.starts_with(|next: char| next.is_alphanumeric()) {
                    out.push_str(&format!("[#{digits}]({repository}/issues/{digits})"));
                    for _ in 0..digits.len() {
                        chars.next();
                    }
                    previous = digits.chars().last();
                    continue;
                }
            }
            out.push(character);
            previous = Some(character);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    const REPO: &str = "https://github.com/tanisperez/app";

    #[test]
    fn opens_only_after_an_update_to_a_stable_version() {
        let seen = |version: &str| LastSeen::Version(version.to_string());
        assert!(opens_at_startup("0.6.0", &seen("0.5.0"), true, true));
        assert!(opens_at_startup("1.0.0", &seen("0.10.3"), true, true));
        assert!(opens_at_startup("0.6.0", &LastSeen::Unrecorded, true, true));
        assert!(
            !opens_at_startup("0.6.0", &seen("0.6.0"), true, true),
            "same version"
        );
        assert!(
            !opens_at_startup("0.5.0", &seen("0.6.0"), true, true),
            "a downgrade"
        );
        assert!(
            !opens_at_startup("0.6.0", &LastSeen::FirstRun, true, true),
            "first install"
        );
        assert!(
            !opens_at_startup("0.6.0", &seen("0.5.0"), false, true),
            "turned off"
        );
        assert!(
            !opens_at_startup("0.6.0", &seen("0.5.0"), true, false),
            "no notes"
        );
        assert!(
            !opens_at_startup("0.6.0-rc.1", &seen("0.5.0"), true, true),
            "an rc"
        );
        assert!(
            !opens_at_startup("0.6.0-dev", &seen("0.5.0"), true, true),
            "a dev build"
        );
        assert!(opens_at_startup("0.6.0", &seen("garbage"), true, true));
    }

    #[test]
    fn only_stable_versions_are_recorded() {
        assert!(records("0.6.0"));
        assert!(!records("0.6.0-rc.2"));
        assert!(!records("0.6.0-dev"));
        assert!(!records("0.6"));
        assert!(!records("0.6.0.1"));
    }

    #[test]
    fn issue_references_become_links() {
        assert_eq!(
            link_issues("- **Log** (#174, #186): history.\n", REPO),
            format!("- **Log** ([#174]({REPO}/issues/174), [#186]({REPO}/issues/186)): history.\n")
        );
        assert_eq!(
            link_issues("Fixed #12.", REPO),
            format!("Fixed [#12]({REPO}/issues/12).")
        );
    }

    #[test]
    fn code_headings_and_links_keep_their_hashes() {
        let text = "### Git\n`#12` and C#1 and #12a and [#7](x)\n```sh\necho #3\n```\n#4\n";
        assert_eq!(
            link_issues(text, REPO),
            format!(
                "### Git\n`#12` and C#1 and #12a and [#7](x)\n```sh\necho #3\n```\n[#4]({REPO}/issues/4)\n"
            )
        );
    }
}
