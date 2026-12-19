//! Natural order of names: digit runs compare as numbers, so `file2` sorts before `file10`. Used
//! by the explorers and the Git views of the apps. From ted's explorer.

use std::cmp::Ordering;

/// Compares two strings with their digit runs as numbers: `file2` before `file10`. Everything
/// else compares byte by byte, so callers that want a case insensitive order lowercase both
/// sides first and break ties with a plain comparison. Between equal numbers, the one with fewer
/// leading zeros comes first, so the order stays total. Allocates nothing.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    while let (Some(&ca), Some(&cb)) = (a.first(), b.first()) {
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let (na, rest_a) = split_digits(a);
            let (nb, rest_b) = split_digits(b);
            let (ta, tb) = (strip_zeros(na), strip_zeros(nb));
            let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
            if ord != Ordering::Equal {
                return ord;
            }
            // Same value: fewer leading zeros first, so the order stays total.
            let ord = na.len().cmp(&nb.len());
            if ord != Ordering::Equal {
                return ord;
            }
            (a, b) = (rest_a, rest_b);
        } else {
            if ca != cb {
                return ca.cmp(&cb);
            }
            (a, b) = (&a[1..], &b[1..]);
        }
    }
    a.len().cmp(&b.len())
}

fn split_digits(s: &[u8]) -> (&[u8], &[u8]) {
    let end = s
        .iter()
        .position(|c| !c.is_ascii_digit())
        .unwrap_or(s.len());
    s.split_at(end)
}

fn strip_zeros(s: &[u8]) -> &[u8] {
    let start = s.iter().position(|&c| c != b'0').unwrap_or(s.len());
    &s[start..]
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn sorted(names: &[&str]) -> Vec<String> {
        let mut names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        names.sort_by(|a, b| natural_cmp(a, b));
        names
    }

    #[test]
    fn digit_runs_compare_as_numbers() {
        assert_eq!(
            sorted(&["file10", "file2", "file1", "b", "a"]),
            ["a", "b", "file1", "file2", "file10"]
        );
    }

    #[test]
    fn leading_zeros_keep_a_total_order() {
        assert_eq!(
            sorted(&["file02", "file2", "file1"]),
            ["file1", "file2", "file02"]
        );
        assert_eq!(natural_cmp("007", "7"), Ordering::Greater);
    }

    #[test]
    fn a_prefix_comes_first_and_case_counts() {
        assert_eq!(natural_cmp("main", "main2"), Ordering::Less);
        assert_eq!(natural_cmp("B", "a"), Ordering::Less);
        assert_eq!(natural_cmp("same", "same"), Ordering::Equal);
    }

    #[test]
    fn long_numbers_do_not_overflow() {
        assert_eq!(
            natural_cmp("v99999999999999999999999", "v100000000000000000000000"),
            Ordering::Less
        );
    }
}
