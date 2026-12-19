//! Plain helpers of the comparer's header and the history's layout, tested without a window. The
//! diff's own helpers (syntax colors, segments, the block of a row) are telaio-diff's `unified`.

use serde::{Deserialize, Serialize};

/// The item before or after `current` in `items`, with no wrap: the previous or next file.
pub fn neighbour<T>(items: &[T], current: usize, forward: bool) -> Option<&T> {
    if forward {
        items.get(current + 1)
    } else {
        current.checked_sub(1).and_then(|index| items.get(index))
    }
}

/// How much of the diff header fits the width of the diff area (design `ted 0.7.0`, Postino
/// ted #289).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderFit {
    /// Every label, from [`HEADER_FULL_WIDTH`].
    Full,
    /// Previous, Next and Open file as icons with tooltips, and the counter as `3/19`.
    Narrow,
}

/// The area width, in logical pixels, from which the header shows every label. Measured with
/// the Spanish labels, the longest, and a file name of 20 characters.
pub const HEADER_FULL_WIDTH: f32 = 700.0;

/// The header for an area `width` wide.
pub fn header_fit(width: f32) -> HeaderFit {
    if width >= HEADER_FULL_WIDTH {
        HeaderFit::Full
    } else {
        HeaderFit::Narrow
    }
}

/// The history tab as it was left (ted #197), in logical pixels but for the log's share of the
/// height.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryLayout {
    /// The share of the height the log takes, over the message, the files and the diff.
    pub log_share: f32,
    /// The width of the message and the files, left of the diff.
    pub files_width: f32,
    /// The height of the commit's message, over its files.
    pub message_height: f32,
    /// The widths of the log's Author, Date and Id columns.
    pub author_width: f32,
    pub date_width: f32,
    pub id_width: f32,
}

impl Default for HistoryLayout {
    fn default() -> Self {
        HistoryLayout {
            log_share: 0.45,
            files_width: 320.0,
            message_height: 150.0,
            author_width: 150.0,
            date_width: 110.0,
            id_width: 76.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn neighbours_stop_at_the_ends() {
        let items = [1, 2, 3];
        assert_eq!(neighbour(&items, 0, true), Some(&2));
        assert_eq!(neighbour(&items, 2, true), None);
        assert_eq!(neighbour(&items, 0, false), None);
        assert_eq!(neighbour(&items, 2, false), Some(&2));
    }

    #[test]
    fn the_header_drops_labels_when_narrow() {
        assert_eq!(header_fit(1046.0), HeaderFit::Full);
        assert_eq!(header_fit(HEADER_FULL_WIDTH), HeaderFit::Full);
        // The smallest window with the Git panel open leaves 674 px.
        assert_eq!(header_fit(674.0), HeaderFit::Narrow);
    }
}
