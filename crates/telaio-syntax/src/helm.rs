//! Go template expressions over YAML, for Helm charts (ted #154): the YAML of the file is
//! highlighted by its grammar, and every `{{ ... }}` is painted on top by [`template_spans`], a
//! small scanner with no grammar of its own.
//!
//! Inside an expression: the delimiters (`{{`, `{{-`, `-}}`, `}}`) and the actions (`if`, `else`,
//! `end`, `range`, `with`, `define`, `template`, `block`) are keywords, fields and variables
//! (`.Values.image`, `$name`) properties, other words functions (`include`, `default`,
//! `nindent`), plus strings, numbers, `true`, `false`, `nil` and `/* comments */`.

use std::ops::Range;

use crate::{Highlight, HighlightSpan};

/// The actions of the template language, painted as keywords.
const ACTIONS: [&str; 10] = [
    "if", "else", "end", "range", "with", "define", "template", "block", "break", "continue",
];

/// The expressions of `text` and the spans inside them, with ranges shifted by `offset` (where
/// `text` starts in the document). Each expression comes as its whole range, followed by its
/// spans in order. An expression without its `}}` runs to the end of `text`.
pub(crate) fn template_spans(text: &str, offset: usize) -> Vec<(Range<usize>, Vec<HighlightSpan>)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(found) = text[at..].find("{{") {
        let start = at + found;
        let end = text[start + 2..]
            .find("}}")
            .map_or(text.len(), |close| start + 2 + close + 2);
        let mut spans = Vec::new();
        let mut push = |range: Range<usize>, highlight: Highlight| {
            spans.push(HighlightSpan {
                range: offset + range.start..offset + range.end,
                highlight,
            });
        };
        let open = if bytes.get(start + 2) == Some(&b'-') {
            3
        } else {
            2
        };
        push(start..start + open, Highlight::Keyword);
        let closed = text[..end].ends_with("}}") && end >= start + open + 2;
        let close = if closed {
            if end >= 3 && bytes[end - 3] == b'-' && end - 3 >= start + open {
                3
            } else {
                2
            }
        } else {
            0
        };
        let inner_end = end - close;
        let mut i = start + open;
        while i < inner_end {
            let c = bytes[i];
            if text[i..inner_end].starts_with("/*") {
                let stop = text[i + 2..inner_end]
                    .find("*/")
                    .map_or(inner_end, |found| i + 2 + found + 2);
                push(i..stop, Highlight::Comment);
                i = stop;
            } else if c == b'"' || c == b'`' {
                let mut j = i + 1;
                while j < inner_end && bytes[j] != c {
                    if c == b'"' && bytes[j] == b'\\' {
                        j += 1;
                    }
                    j += 1;
                }
                let stop = (j + 1).min(inner_end);
                push(i..stop, Highlight::String);
                i = stop;
            } else if c.is_ascii_digit() {
                let mut j = i;
                while j < inner_end && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'.') {
                    j += 1;
                }
                push(i..j, Highlight::Number);
                i = j;
            } else if c == b'.' || c == b'$' {
                let mut j = i + 1;
                while j < inner_end && (is_word(bytes[j]) || bytes[j] == b'.') {
                    j += 1;
                }
                push(i..j, Highlight::Property);
                i = j;
            } else if is_word(c) {
                let mut j = i;
                while j < inner_end && is_word(bytes[j]) {
                    j += 1;
                }
                let word = &text[i..j];
                let highlight = if ACTIONS.contains(&word) {
                    Highlight::Keyword
                } else if word == "true" || word == "false" {
                    Highlight::Boolean
                } else if word == "nil" {
                    Highlight::Constant
                } else {
                    Highlight::Function
                };
                push(i..j, highlight);
                i = j;
            } else {
                // Spaces, pipes, parentheses and operators keep the text color. Stepping by the
                // whole character keeps `i` on a char boundary.
                i += text[i..].chars().next().map_or(1, char::len_utf8);
            }
        }
        if close > 0 {
            push(inner_end..end, Highlight::Keyword);
        }
        out.push((offset + start..offset + end, spans));
        at = end;
    }
    out
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Paints `templates` over `base` (sorted, non-overlapping spans): inside each expression only
/// its own spans count. The result is sorted, non-overlapping and clipped to `clip`.
pub(crate) fn overlay(
    base: Vec<HighlightSpan>,
    templates: Vec<(Range<usize>, Vec<HighlightSpan>)>,
    clip: Range<usize>,
) -> Vec<HighlightSpan> {
    if templates.is_empty() {
        return base;
    }
    let mut out: Vec<HighlightSpan> = Vec::new();
    // The YAML spans, with the expressions cut out of them.
    for span in base {
        let mut pieces = vec![span.range.clone()];
        for (expression, _) in &templates {
            pieces = pieces
                .into_iter()
                .flat_map(|piece| {
                    if piece.end <= expression.start || piece.start >= expression.end {
                        return vec![piece];
                    }
                    let mut kept = Vec::new();
                    if piece.start < expression.start {
                        kept.push(piece.start..expression.start);
                    }
                    if piece.end > expression.end {
                        kept.push(expression.end..piece.end);
                    }
                    kept
                })
                .collect();
        }
        out.extend(pieces.into_iter().map(|range| HighlightSpan {
            range,
            highlight: span.highlight,
        }));
    }
    for (_, spans) in templates {
        out.extend(spans);
    }
    let mut clipped: Vec<HighlightSpan> = out
        .into_iter()
        .filter_map(|span| {
            let start = span.range.start.max(clip.start);
            let end = span.range.end.min(clip.end);
            (start < end).then_some(HighlightSpan {
                range: start..end,
                highlight: span.highlight,
            })
        })
        .collect();
    clipped.sort_by_key(|span| span.range.start);
    clipped
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Highlight::*;
    use pretty_assertions::assert_eq;

    fn classes(text: &str) -> Vec<(&str, Highlight)> {
        template_spans(text, 0)
            .into_iter()
            .flat_map(|(_, spans)| spans)
            .map(|span| (&text[span.range], span.highlight))
            .collect()
    }

    #[test]
    fn an_expression_with_trim_markers_a_field_a_function_and_a_number() {
        assert_eq!(
            classes(r#"  labels: {{- include "chart.labels" . | nindent 4 }}"#),
            vec![
                ("{{-", Keyword),
                ("include", Function),
                ("\"chart.labels\"", String),
                (".", Property),
                ("nindent", Function),
                ("4", Number),
                ("}}", Keyword),
            ]
        );
    }

    #[test]
    fn actions_fields_and_closing_trim() {
        assert_eq!(
            classes("{{- if .Values.ingress.enabled -}}"),
            vec![
                ("{{-", Keyword),
                ("if", Keyword),
                (".Values.ingress.enabled", Property),
                ("-}}", Keyword),
            ]
        );
        assert_eq!(
            classes("{{ $name := default true nil }}"),
            vec![
                ("{{", Keyword),
                ("$name", Property),
                ("default", Function),
                ("true", Boolean),
                ("nil", Constant),
                ("}}", Keyword),
            ]
        );
    }

    #[test]
    fn comments_and_unclosed_expressions() {
        assert_eq!(
            classes("{{/* a note */}}"),
            vec![("{{", Keyword), ("/* a note */", Comment), ("}}", Keyword)]
        );
        // Typing a new one: it runs to the end of the text.
        assert_eq!(
            classes("x: {{ .Values"),
            vec![("{{", Keyword), (".Values", Property)]
        );
    }

    #[test]
    fn the_ranges_are_shifted_by_the_offset() {
        let found = template_spans("a {{ x }}", 100);
        assert_eq!(found[0].0, 102..109);
        assert_eq!(found[0].1[1].range, 105..106);
    }

    #[test]
    fn the_overlay_cuts_the_yaml_out_of_the_expressions() {
        let text = "image: \"{{ .Values.tag }}\"";
        let base = vec![
            HighlightSpan {
                range: 0..5,
                highlight: Property,
            },
            HighlightSpan {
                range: 7..text.len(),
                highlight: String,
            },
        ];
        let merged = overlay(base, template_spans(text, 0), 0..text.len());
        let shown: Vec<(&str, Highlight)> = merged
            .iter()
            .map(|span| (&text[span.range.clone()], span.highlight))
            .collect();
        assert_eq!(
            shown,
            vec![
                ("image", Property),
                ("\"", String),
                ("{{", Keyword),
                (".Values.tag", Property),
                ("}}", Keyword),
                ("\"", String),
            ]
        );
    }
}
