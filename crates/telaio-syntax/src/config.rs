//! Maven POMs, GitLab CI pipelines and JSP pages (ted #177, #178, #180): languages that are XML,
//! YAML and HTML to their grammars, with a little more of their own, written here with small
//! scanners and no grammar:
//!
//! - what is painted over the grammar's colors: `${properties}` in a POM, `$VARIABLES` in a
//!   pipeline, and the scriptlets, directives and EL expressions of a JSP ([`overlay_spans`]);
//! - their definitions, for the outline and go to definition by name ([`config_symbols`]): the
//!   properties, dependencies, plugins and modules of a POM, the stages, jobs, templates, anchors
//!   and variables of a pipeline;
//! - what the name under a cursor points at ([`config_reference_at`]): a name defined somewhere
//!   in the folder, or a file (a module's `pom.xml`, a `local` include, a JSP include).

use std::ops::Range;

use crate::{Highlight, HighlightSpan, Language, Symbol, SymbolKind};

/// The expressions painted over the grammar's colors in `text`, which starts at `offset` of the
/// document: each as its whole range and the spans inside it, in order. Empty for the languages
/// without any.
pub(crate) fn overlay_spans(
    language: Language,
    text: &str,
    offset: usize,
) -> Vec<(Range<usize>, Vec<HighlightSpan>)> {
    match language {
        Language::Maven => properties(text, offset),
        Language::GitLabCi => variables(text, offset),
        Language::Jsp => jsp(text, offset),
        _ => Vec::new(),
    }
}

fn span(range: Range<usize>, offset: usize, highlight: Highlight) -> HighlightSpan {
    HighlightSpan {
        range: offset + range.start..offset + range.end,
        highlight,
    }
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// `${name}` in a POM, as constants.
fn properties(text: &str, offset: usize) -> Vec<(Range<usize>, Vec<HighlightSpan>)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(found) = text[at..].find("${") {
        let start = at + found;
        let Some(close) = text[start..].find('}') else {
            break;
        };
        let end = start + close + 1;
        if !text[start..end].contains('\n') {
            out.push((
                offset + start..offset + end,
                vec![span(start..end, offset, Highlight::Constant)],
            ));
        }
        at = end;
    }
    out
}

/// `$NAME` and `${NAME}` in a pipeline, as constants, wherever they are (scripts, rules).
fn variables(text: &str, offset: usize) -> Vec<(Range<usize>, Vec<HighlightSpan>)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'$' {
            i += 1;
            continue;
        }
        let start = i;
        let end = if bytes.get(i + 1) == Some(&b'{') {
            match text[i..].find('}') {
                Some(close) if !text[i..i + close].contains('\n') => i + close + 1,
                _ => i + 1,
            }
        } else {
            let mut j = i + 1;
            while j < bytes.len() && is_word(bytes[j]) {
                j += 1;
            }
            j
        };
        if end > start + 1 {
            out.push((
                offset + start..offset + end,
                vec![span(start..end, offset, Highlight::Constant)],
            ));
        }
        i = end.max(i + 1);
    }
    out
}

/// The words of Java painted as keywords in a scriptlet.
const JAVA_KEYWORDS: [&str; 40] = [
    "abstract",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "final",
    "finally",
    "float",
    "for",
    "if",
    "implements",
    "import",
    "instanceof",
    "int",
    "interface",
    "long",
    "new",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "try",
    "void",
    "while",
];

/// The words of EL painted as keywords.
const EL_KEYWORDS: [&str; 13] = [
    "and",
    "or",
    "not",
    "eq",
    "ne",
    "lt",
    "gt",
    "le",
    "ge",
    "empty",
    "div",
    "mod",
    "instanceof",
];

/// The scriptlets (`<% %>`, `<%= %>`, `<%! %>`), directives (`<%@ page %>`), comments (`<%-- --%>`)
/// and EL expressions (`${ }`, `#{ }`) of a JSP. An element without its end runs to the end of
/// `text`.
fn jsp(text: &str, offset: usize) -> Vec<(Range<usize>, Vec<HighlightSpan>)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if text[i..].starts_with("<%--") {
            let end = text[i + 4..]
                .find("--%>")
                .map_or(text.len(), |found| i + 4 + found + 4);
            out.push((
                offset + i..offset + end,
                vec![span(i..end, offset, Highlight::Comment)],
            ));
            i = end;
        } else if text[i..].starts_with("<%") {
            let end = text[i + 2..]
                .find("%>")
                .map_or(text.len(), |found| i + 2 + found + 2);
            let directive = text[i..].starts_with("<%@");
            let open = match bytes.get(i + 2) {
                Some(b'@' | b'=' | b'!') => 3,
                _ => 2,
            };
            let inner_end = if text[..end].ends_with("%>") && end >= i + open + 2 {
                end - 2
            } else {
                end
            };
            let mut spans = vec![span(i..i + open, offset, Highlight::Keyword)];
            match directive {
                true => directive_spans(text, i + open..inner_end, offset, &mut spans),
                false => code_spans(
                    text,
                    i + open..inner_end,
                    offset,
                    &JAVA_KEYWORDS,
                    &mut spans,
                ),
            }
            if inner_end < end {
                spans.push(span(inner_end..end, offset, Highlight::Keyword));
            }
            out.push((offset + i..offset + end, spans));
            i = end;
        } else if (bytes[i] == b'$' || bytes[i] == b'#') && bytes.get(i + 1) == Some(&b'{') {
            let end = text[i..]
                .find('}')
                .map_or(text.len(), |found| i + found + 1);
            let inner_end = if text[..end].ends_with('}') {
                end - 1
            } else {
                end
            };
            let mut spans = vec![span(i..i + 2, offset, Highlight::Keyword)];
            code_spans(text, i + 2..inner_end, offset, &EL_KEYWORDS, &mut spans);
            if inner_end < end {
                spans.push(span(inner_end..end, offset, Highlight::Keyword));
            }
            out.push((offset + i..offset + end, spans));
            i = end;
        } else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out
}

/// `page import="a.b.C"`: the directive as a keyword, attribute names as attributes, values as
/// strings.
fn directive_spans(text: &str, range: Range<usize>, offset: usize, spans: &mut Vec<HighlightSpan>) {
    let bytes = text.as_bytes();
    let mut i = range.start;
    let mut first = true;
    while i < range.end {
        let c = bytes[i];
        if c == b'"' || c == b'\'' {
            let stop = text[i + 1..range.end]
                .find(c as char)
                .map_or(range.end, |found| i + 1 + found + 1);
            spans.push(span(i..stop, offset, Highlight::String));
            i = stop;
        } else if is_word(c) {
            let mut j = i;
            while j < range.end && (is_word(bytes[j]) || bytes[j] == b'-' || bytes[j] == b':') {
                j += 1;
            }
            let highlight = match first {
                true => Highlight::Keyword,
                false => Highlight::Attribute,
            };
            first = false;
            spans.push(span(i..j, offset, highlight));
            i = j;
        } else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
}

/// Java in a scriptlet, or an EL expression: keywords, strings, numbers, calls as functions,
/// capitalized names as types and the rest as variables.
fn code_spans(
    text: &str,
    range: Range<usize>,
    offset: usize,
    keywords: &[&str],
    spans: &mut Vec<HighlightSpan>,
) {
    let bytes = text.as_bytes();
    let mut i = range.start;
    while i < range.end {
        let c = bytes[i];
        if text[i..range.end].starts_with("//") {
            let stop = text[i..range.end]
                .find('\n')
                .map_or(range.end, |found| i + found);
            spans.push(span(i..stop, offset, Highlight::Comment));
            i = stop;
        } else if text[i..range.end].starts_with("/*") {
            let stop = text[i + 2..range.end]
                .find("*/")
                .map_or(range.end, |found| i + 2 + found + 2);
            spans.push(span(i..stop, offset, Highlight::Comment));
            i = stop;
        } else if c == b'"' || c == b'\'' {
            let mut j = i + 1;
            while j < range.end && bytes[j] != c {
                if bytes[j] == b'\\' {
                    j += 1;
                }
                j += 1;
            }
            let stop = (j + 1).min(range.end);
            spans.push(span(i..stop, offset, Highlight::String));
            i = stop;
        } else if c.is_ascii_digit() {
            let mut j = i;
            while j < range.end && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'.') {
                j += 1;
            }
            spans.push(span(i..j, offset, Highlight::Number));
            i = j;
        } else if is_word(c) {
            let mut j = i;
            while j < range.end && is_word(bytes[j]) {
                j += 1;
            }
            let word = &text[i..j];
            let next = text[j..range.end].trim_start().as_bytes().first().copied();
            let highlight = if keywords.contains(&word) {
                Highlight::Keyword
            } else if word == "true" || word == "false" {
                Highlight::Boolean
            } else if word == "null" {
                Highlight::Constant
            } else if next == Some(b'(') {
                Highlight::Function
            } else if c.is_ascii_uppercase() {
                Highlight::Type
            } else {
                Highlight::Variable
            };
            spans.push(span(i..j, offset, highlight));
            i = j;
        } else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
}

/// The definitions of a POM or a pipeline, in the order they appear. Empty for other languages.
pub fn config_symbols(language: Language, text: &str) -> Vec<Symbol> {
    match language {
        Language::Maven => pom_symbols(text),
        Language::GitLabCi => pipeline_symbols(text),
        _ => Vec::new(),
    }
}

fn symbol(
    text: &str,
    name: &str,
    range: Range<usize>,
    kind: SymbolKind,
    container: Option<String>,
) -> Symbol {
    Symbol {
        name: name.to_string(),
        kind,
        line: text[..range.start].matches('\n').count(),
        name_range: range,
        container,
        signature: name.to_string(),
    }
}

/// One tag of an XML document, as [`tags`] reads it.
#[derive(Debug)]
struct Tag<'a> {
    name: &'a str,
    /// Byte range of the name.
    name_range: Range<usize>,
    closing: bool,
    self_closing: bool,
    /// Where the tag ends, after its `>`.
    end: usize,
}

/// The tags of an XML document in order, without comments, processing instructions, CDATA and
/// doctypes.
fn tags(text: &str) -> Vec<Tag<'_>> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(found) = text[i..].find('<') {
        let start = i + found;
        let rest = &text[start..];
        let skip_to = |close: &str| {
            rest.find(close)
                .map_or(text.len(), |at| start + at + close.len())
        };
        if rest.starts_with("<!--") {
            i = skip_to("-->");
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            i = skip_to("]]>");
            continue;
        }
        if rest.starts_with("<?") || rest.starts_with("<!") {
            i = skip_to(">");
            continue;
        }
        let closing = bytes.get(start + 1) == Some(&b'/');
        let name_start = start + 1 + usize::from(closing);
        let mut name_end = name_start;
        while name_end < bytes.len()
            && (is_word(bytes[name_end]) || matches!(bytes[name_end], b'-' | b'.' | b':'))
        {
            name_end += 1;
        }
        let end = text[name_end..]
            .find('>')
            .map_or(text.len(), |at| name_end + at + 1);
        if name_end > name_start {
            out.push(Tag {
                name: &text[name_start..name_end],
                name_range: name_start..name_end,
                closing,
                self_closing: text[..end].ends_with("/>"),
                end,
            });
        }
        i = end.max(start + 1);
    }
    out
}

/// The trimmed text between the end of an opening tag and the start of the next tag, with its
/// range.
fn element_text(text: &str, from: usize) -> Option<(&str, Range<usize>)> {
    let until = text[from..].find('<').map_or(text.len(), |at| from + at);
    let raw = &text[from..until];
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let start = from + (raw.len() - raw.trim_start().len());
    Some((trimmed, start..start + trimmed.len()))
}

/// The properties, dependencies, plugins and modules of a POM.
fn pom_symbols(text: &str) -> Vec<Symbol> {
    let mut out = Vec::new();
    let mut stack: Vec<&str> = Vec::new();
    // The groupId and artifactId of the dependency or plugin being read.
    let mut group: Option<String> = None;
    let mut artifact: Option<(String, Range<usize>)> = None;
    for tag in tags(text) {
        if tag.closing {
            if let Some(at) = stack.iter().rposition(|name| *name == tag.name) {
                stack.truncate(at);
            }
            let kind = match tag.name {
                "dependency" => Some(SymbolKind::Dependency),
                "plugin" => Some(SymbolKind::Plugin),
                _ => None,
            };
            if let Some(kind) = kind
                && let Some((name, range)) = artifact.take()
            {
                out.push(symbol(text, &name, range, kind, group.take()));
            }
            continue;
        }
        let parent = stack.last().copied();
        let in_item = matches!(parent, Some("dependency" | "plugin"));
        match (parent, tag.name) {
            (Some("properties"), name) => {
                out.push(symbol(
                    text,
                    name,
                    tag.name_range.clone(),
                    SymbolKind::Variable,
                    None,
                ));
            }
            (Some("modules"), "module") => {
                if let Some((name, range)) = element_text(text, tag.end) {
                    out.push(symbol(text, name, range, SymbolKind::Module, None));
                }
            }
            (_, "groupId") if in_item => {
                group = element_text(text, tag.end).map(|(name, _)| name.to_string());
            }
            (_, "artifactId") if in_item => {
                artifact =
                    element_text(text, tag.end).map(|(name, range)| (name.to_string(), range));
            }
            (_, "dependency" | "plugin") => {
                group = None;
                artifact = None;
            }
            _ => {}
        }
        if !tag.self_closing {
            stack.push(tag.name);
        }
    }
    out
}

/// The keys of the top level of a pipeline that are not jobs.
const PIPELINE_KEYWORDS: [&str; 11] = [
    "stages",
    "variables",
    "default",
    "include",
    "workflow",
    "image",
    "services",
    "before_script",
    "after_script",
    "cache",
    "spec",
];

/// The key of a YAML line (`name:` or `name: value`), with its range in the line, and the value.
fn yaml_key(line: &str) -> Option<(&str, Range<usize>, &str)> {
    let indent = line.len() - line.trim_start().len();
    let rest = &line[indent..];
    if rest.starts_with('#') || rest.starts_with('-') {
        return None;
    }
    let (key, value) = match rest.find(": ") {
        Some(at) => (&rest[..at], &rest[at + 2..]),
        None => (rest.strip_suffix(':')?, ""),
    };
    let quoted = key.trim_matches(|c| c == '"' || c == '\'');
    if quoted.is_empty() || quoted.contains(' ') && !key.starts_with(['"', '\'']) {
        return None;
    }
    let start = indent + key.find(quoted).unwrap_or(0);
    Some((quoted, start..start + quoted.len(), value.trim()))
}

/// The stages, jobs, templates (hidden jobs), anchors and variables of a pipeline.
fn pipeline_symbols(text: &str) -> Vec<Symbol> {
    let mut out = Vec::new();
    let mut section: Option<&str> = None;
    let mut job: Option<usize> = None;
    let mut line_start = 0;
    for line in text.split_inclusive('\n') {
        let start = line_start;
        line_start += line.len();
        let line = line.trim_end_matches(['\n', '\r']);
        let indent = line.len() - line.trim_start().len();
        // Anchors anywhere: `.base: &base`.
        let mut at = 0;
        while let Some(found) = line[at..].find('&') {
            let begin = at + found + 1;
            let end = line[begin..]
                .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.')))
                .map_or(line.len(), |stop| begin + stop);
            let before = line[..at + found].chars().last();
            if end > begin && matches!(before, Some(' ' | '[' | ',') | None) {
                // An anchor shows as `&name`, which tells it from a hidden job.
                let mut anchor = symbol(
                    text,
                    &line[begin..end],
                    start + begin..start + end,
                    SymbolKind::Template,
                    None,
                );
                anchor.signature = format!("&{}", anchor.name);
                out.push(anchor);
            }
            at = end.max(at + found + 1);
        }
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if indent == 0 {
            job = None;
            section = None;
            let Some((key, range, value)) = yaml_key(line) else {
                continue;
            };
            let range = start + range.start..start + range.end;
            if key == "stages" {
                section = Some("stages");
                // `stages: [build, test]`
                if let Some(list) = value.strip_prefix('[') {
                    let base = start + line.len() - value.len() + 1;
                    let mut offset = 0;
                    for item in list.trim_end_matches(']').split(',') {
                        let name = item.trim().trim_matches(|c| c == '"' || c == '\'');
                        if !name.is_empty()
                            && let Some(pos) = item.find(name)
                        {
                            let from = base + offset + pos;
                            out.push(symbol(
                                text,
                                name,
                                from..from + name.len(),
                                SymbolKind::Stage,
                                None,
                            ));
                        }
                        offset += item.len() + 1;
                    }
                }
            } else if key == "variables" {
                section = Some("variables");
            } else if !PIPELINE_KEYWORDS.contains(&key) {
                let kind = match key.starts_with('.') {
                    true => SymbolKind::Template,
                    false => SymbolKind::Job,
                };
                job = Some(out.len());
                out.push(symbol(text, key, range, kind, None));
            }
            continue;
        }
        match section {
            Some("stages") => {
                if let Some(item) = line.trim_start().strip_prefix("- ") {
                    let name = item.trim().trim_matches(|c| c == '"' || c == '\'');
                    if let Some(pos) = line.find(name)
                        && !name.is_empty()
                    {
                        let from = start + pos;
                        out.push(symbol(
                            text,
                            name,
                            from..from + name.len(),
                            SymbolKind::Stage,
                            None,
                        ));
                    }
                }
            }
            Some("variables") => {
                if let Some((key, range, _)) = yaml_key(line) {
                    let range = start + range.start..start + range.end;
                    out.push(symbol(text, key, range, SymbolKind::Variable, None));
                }
            }
            _ => {
                // The stage of a job, shown next to it in the outline.
                if let Some(index) = job
                    && let Some(("stage", _, value)) = yaml_key(line)
                {
                    out[index].container =
                        Some(value.trim_matches(|c| c == '"' || c == '\'').to_string());
                }
            }
        }
    }
    out
}

/// What the name under a cursor points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigTarget {
    /// The name of a class or another type, defined in some file of the folder.
    Type(String),
    /// A definition of that name in the folder: a property, a job, a stage, an anchor, a class.
    Name(String),
    /// A file, by its path as written: relative to the file's folder, or to the root of the
    /// folder when it starts with `/`.
    File(String),
}

/// The name or the path under `offset` of a POM, a pipeline or a JSP, and what it points at.
pub fn config_reference_at(
    language: Language,
    text: &str,
    offset: usize,
) -> Option<(Range<usize>, ConfigTarget)> {
    match language {
        Language::Maven => pom_reference(text, offset),
        Language::GitLabCi => pipeline_reference(text, offset),
        Language::Jsp => jsp_reference(text, offset),
        _ => None,
    }
}

/// The range of the run of chars around `offset` that `keep` accepts.
fn run_at(text: &str, offset: usize, keep: impl Fn(char) -> bool) -> Option<Range<usize>> {
    let offset = offset.min(text.len());
    if !text.is_char_boundary(offset) {
        return None;
    }
    let start = text[..offset]
        .char_indices()
        .rev()
        .take_while(|(_, c)| keep(*c))
        .last()
        .map_or(offset, |(at, _)| at);
    let end = text[offset..]
        .char_indices()
        .find(|(_, c)| !keep(*c))
        .map_or(text.len(), |(at, _)| offset + at);
    (end > start).then_some(start..end)
}

/// `${name}` goes to the property, `<module>` to its `pom.xml`, anything in `<parent>` to the
/// parent POM.
fn pom_reference(text: &str, offset: usize) -> Option<(Range<usize>, ConfigTarget)> {
    let line_start = text[..offset.min(text.len())]
        .rfind('\n')
        .map_or(0, |at| at + 1);
    let line_end = text[offset..]
        .find('\n')
        .map_or(text.len(), |at| offset + at);
    let line = &text[line_start..line_end];
    let column = offset - line_start;
    if let Some(open) = line[..column].rfind("${")
        && let Some(close) = line[open..].find('}')
        && column <= open + close
    {
        let name = &line[open + 2..open + close];
        let range = line_start + open..line_start + open + close + 1;
        return Some((range, ConfigTarget::Name(name.to_string())));
    }
    let mut stack: Vec<&str> = Vec::new();
    let mut parent_path: Option<String> = None;
    let mut in_parent = None;
    for tag in tags(text) {
        if tag.end > offset && in_parent.is_none() {
            break;
        }
        if tag.closing {
            if tag.name == "parent" && in_parent.is_some() {
                let start = in_parent.unwrap_or_default();
                if offset >= start && offset <= tag.end {
                    let path = parent_path.unwrap_or_else(|| "../pom.xml".to_string());
                    let range =
                        run_at(text, offset, |c| !c.is_whitespace() && c != '<' && c != '>')
                            .unwrap_or(offset..offset);
                    return Some((range, ConfigTarget::File(path)));
                }
                in_parent = None;
            }
            if let Some(at) = stack.iter().rposition(|name| *name == tag.name) {
                stack.truncate(at);
            }
            continue;
        }
        if tag.name == "parent" && stack.len() == 1 {
            in_parent = Some(tag.name_range.start);
        }
        if in_parent.is_some() && tag.name == "relativePath" {
            parent_path =
                element_text(text, tag.end).map(|(path, _)| match path.ends_with(".xml") {
                    true => path.to_string(),
                    false => format!("{}/pom.xml", path.trim_end_matches('/')),
                });
        }
        if stack.last() == Some(&"modules")
            && tag.name == "module"
            && let Some((name, range)) = element_text(text, tag.end)
            && range.contains(&offset)
        {
            return Some((range, ConfigTarget::File(format!("{name}/pom.xml"))));
        }
        if !tag.self_closing {
            stack.push(tag.name);
        }
    }
    None
}

/// A word in a value (`extends`, `needs`, `stage`, `!reference`, an `*alias`) goes to its
/// definition; a `local` include to its file.
fn pipeline_reference(text: &str, offset: usize) -> Option<(Range<usize>, ConfigTarget)> {
    let line_start = text[..offset.min(text.len())]
        .rfind('\n')
        .map_or(0, |at| at + 1);
    let line_end = text[offset..]
        .find('\n')
        .map_or(text.len(), |at| offset + at);
    let line = &text[line_start..line_end];
    let trimmed = line.trim_start().trim_start_matches("- ").trim_start();
    if let Some(path) = trimmed.strip_prefix("local:") {
        let path = path.trim().trim_matches(|c| c == '"' || c == '\'');
        let from = line_start + line.find(path)?;
        let range = from..from + path.len();
        return range
            .contains(&offset)
            .then(|| (range.clone(), ConfigTarget::File(path.to_string())));
    }
    let range = run_at(text, offset, |c| {
        c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '*')
    })?;
    let word = &text[range.clone()];
    // A key is a definition, not a reference.
    if text[range.end..line_end].trim_start().starts_with(':') {
        return None;
    }
    let name = word.trim_start_matches('*');
    if name.is_empty() {
        return None;
    }
    let start = range.start + (word.len() - name.len());
    Some((start..range.end, ConfigTarget::Name(name.to_string())))
}

/// `file="..."` of an include directive and `page="..."` of `<jsp:include>` go to the file; a
/// class name in an import or a scriptlet goes to its class.
fn jsp_reference(text: &str, offset: usize) -> Option<(Range<usize>, ConfigTarget)> {
    let quoted = run_at(text, offset, |c| c != '"' && c != '\n');
    if let Some(range) = quoted.clone()
        && text[..range.start].ends_with('"')
    {
        let before = text[..range.start - 1].trim_end();
        let before = before.strip_suffix('=').map(str::trim_end);
        if let Some(before) = before
            && (before.ends_with("file") || before.ends_with("page"))
        {
            let path = &text[range.clone()];
            if !path.contains("${") && !path.contains("<%") {
                return Some((range, ConfigTarget::File(path.to_string())));
            }
        }
    }
    let range = run_at(text, offset, |c| c.is_alphanumeric() || c == '_')?;
    let word = &text[range.clone()];
    if !word.chars().next().is_some_and(char::is_uppercase) {
        return None;
    }
    Some((range, ConfigTarget::Name(word.to_string())))
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn names(symbols: &[Symbol]) -> Vec<(String, SymbolKind, Option<String>)> {
        symbols
            .iter()
            .map(|symbol| (symbol.name.clone(), symbol.kind, symbol.container.clone()))
            .collect()
    }

    const POM: &str = r#"<?xml version="1.0"?>
<project>
  <parent>
    <groupId>codes.tanis</groupId>
    <artifactId>shop-parent</artifactId>
  </parent>
  <artifactId>orders</artifactId>
  <modules>
    <module>core</module>
  </modules>
  <properties>
    <spring.version>6.2.1</spring.version>
  </properties>
  <dependencies>
    <!-- <dependency><artifactId>old</artifactId></dependency> -->
    <dependency>
      <groupId>org.springframework</groupId>
      <artifactId>spring-context</artifactId>
      <version>${spring.version}</version>
    </dependency>
  </dependencies>
  <build><plugins><plugin><artifactId>maven-jar-plugin</artifactId></plugin></plugins></build>
</project>
"#;

    #[test]
    fn a_pom_has_its_properties_dependencies_plugins_and_modules() {
        assert_eq!(
            names(&config_symbols(Language::Maven, POM)),
            vec![
                ("core".into(), SymbolKind::Module, None),
                ("spring.version".into(), SymbolKind::Variable, None),
                (
                    "spring-context".into(),
                    SymbolKind::Dependency,
                    Some("org.springframework".into())
                ),
                ("maven-jar-plugin".into(), SymbolKind::Plugin, None),
            ]
        );
        let property = config_symbols(Language::Maven, POM)[1].clone();
        assert_eq!(&POM[property.name_range], "spring.version");
        assert_eq!(property.line, 11);
    }

    #[test]
    fn a_pom_points_at_properties_modules_and_the_parent() {
        let at = |needle: &str| POM.find(needle).expect("needle") + 3;
        assert_eq!(
            config_reference_at(Language::Maven, POM, at("${spring.version}")).map(|r| r.1),
            Some(ConfigTarget::Name("spring.version".into()))
        );
        assert_eq!(
            config_reference_at(Language::Maven, POM, at("core</module>")).map(|r| r.1),
            Some(ConfigTarget::File("core/pom.xml".into()))
        );
        assert_eq!(
            config_reference_at(Language::Maven, POM, at("shop-parent")).map(|r| r.1),
            Some(ConfigTarget::File("../pom.xml".into()))
        );
        assert_eq!(
            config_reference_at(Language::Maven, POM, at("orders</")),
            None
        );
    }

    const PIPELINE: &str = "stages: [build, test]\n\nvariables:\n  MAVEN_OPTS: \"-Xmx1g\"\n\ninclude:\n  - local: ci/deploy.gitlab-ci.yml\n\n.build-base: &build\n  image: maven\n\nunit-tests:\n  extends: .build-base\n  stage: test\n  needs: [compile]\n  script: mvn -B verify $MAVEN_OPTS\n  <<: *build\n";

    #[test]
    fn a_pipeline_has_its_stages_jobs_templates_anchors_and_variables() {
        assert_eq!(
            names(&config_symbols(Language::GitLabCi, PIPELINE)),
            vec![
                ("build".into(), SymbolKind::Stage, None),
                ("test".into(), SymbolKind::Stage, None),
                ("MAVEN_OPTS".into(), SymbolKind::Variable, None),
                ("build".into(), SymbolKind::Template, None),
                (".build-base".into(), SymbolKind::Template, None),
                ("unit-tests".into(), SymbolKind::Job, Some("test".into())),
            ]
        );
        let test = config_symbols(Language::GitLabCi, PIPELINE)[1].clone();
        assert_eq!(&PIPELINE[test.name_range], "test");
    }

    #[test]
    fn a_pipeline_points_at_jobs_stages_anchors_and_includes() {
        let at = |needle: &str| PIPELINE.rfind(needle).expect("needle") + 1;
        let target =
            |offset| config_reference_at(Language::GitLabCi, PIPELINE, offset).map(|r| r.1);
        assert_eq!(
            target(at(".build-base\n")),
            Some(ConfigTarget::Name(".build-base".into()))
        );
        assert_eq!(
            target(at("test\n  needs")),
            Some(ConfigTarget::Name("test".into()))
        );
        assert_eq!(
            target(at("compile")),
            Some(ConfigTarget::Name("compile".into()))
        );
        assert_eq!(
            target(at("*build")),
            Some(ConfigTarget::Name("build".into()))
        );
        assert_eq!(
            target(at("ci/deploy")),
            Some(ConfigTarget::File("ci/deploy.gitlab-ci.yml".into()))
        );
        // A key is not a reference.
        assert_eq!(target(at("unit-tests:")), None);
    }

    #[test]
    fn jsp_points_at_includes_and_classes() {
        let page = "<%@ page import=\"codes.tanis.Order\" %>\n<%@ include file=\"header.jspf\" %>\n<% Order order = new Order(); %>\n<jsp:include page=\"/WEB-INF/footer.jsp\"/>\n";
        let at = |needle: &str| page.find(needle).expect("needle") + 2;
        let target = |offset| config_reference_at(Language::Jsp, page, offset).map(|r| r.1);
        assert_eq!(
            target(at("header")),
            Some(ConfigTarget::File("header.jspf".into()))
        );
        assert_eq!(
            target(at("/WEB-INF")),
            Some(ConfigTarget::File("/WEB-INF/footer.jsp".into()))
        );
        assert_eq!(
            target(at("Order order")),
            Some(ConfigTarget::Name("Order".into()))
        );
        assert_eq!(
            target(at("Order\"")),
            Some(ConfigTarget::Name("Order".into()))
        );
        assert_eq!(target(at("order =")), None);
    }

    #[test]
    fn overlays_paint_properties_variables_and_scriptlets() {
        let classes = |language, text: &str| -> Vec<(String, Highlight)> {
            overlay_spans(language, text, 0)
                .into_iter()
                .flat_map(|(_, spans)| spans)
                .map(|span| (text[span.range].to_string(), span.highlight))
                .collect()
        };
        assert_eq!(
            classes(Language::Maven, "<v>${spring.version}</v>"),
            vec![("${spring.version}".into(), Highlight::Constant)]
        );
        assert_eq!(
            classes(
                Language::GitLabCi,
                "script: echo $CI_COMMIT_BRANCH ${HOME} $"
            ),
            vec![
                ("$CI_COMMIT_BRANCH".into(), Highlight::Constant),
                ("${HOME}".into(), Highlight::Constant)
            ]
        );
        let jsp = classes(
            Language::Jsp,
            "<%-- c --%><%= user.getName() %>${cart.total}",
        );
        assert_eq!(jsp[0], ("<%-- c --%>".into(), Highlight::Comment));
        assert!(jsp.contains(&("<%=".into(), Highlight::Keyword)));
        assert!(jsp.contains(&("getName".into(), Highlight::Function)));
        assert!(jsp.contains(&("cart".into(), Highlight::Variable)));
        assert!(jsp.contains(&("%>".into(), Highlight::Keyword)));
    }
}
