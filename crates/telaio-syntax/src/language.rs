//! The languages the editor highlights and how a path picks one.

use std::path::Path;

use crate::{CustomLanguage, HighlightSpan};

/// The comment syntax of a language, for Ctrl+/.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comment {
    /// A token that comments the rest of the line (`//`, `#`).
    Line(&'static str),
    /// A start and an end token around the commented text (`<!--` and `-->`).
    Block(&'static str, &'static str),
}

/// A language of the editor. `Log` and `PlainText` have no tree-sitter grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    Rust,
    JavaScript,
    Json,
    /// An Avro schema (`.avsc`): JSON with its own name and icon (ted #183).
    Avro,
    Toml,
    Markdown,
    Xml,
    Html,
    Make,
    Shell,
    Python,
    PowerShell,
    Batch,
    Css,
    Yaml,
    /// YAML with Go template expressions, in a Helm chart (ted #154).
    Helm,
    Dockerfile,
    Java,
    Kotlin,
    TypeScript,
    Tsx,
    Sql,
    Properties,
    Env,
    EditorConfig,
    GitIgnore,
    Log,
    /// A Maven `pom.xml`: XML with its own colors and definitions (ted #177).
    Maven,
    /// A `.gitlab-ci.yml`: YAML with its own colors and definitions (ted #178).
    GitLabCi,
    /// JavaServer Pages: HTML with scriptlets, directives and EL expressions (ted #180).
    Jsp,
    PlainText,
    /// A language the app added with [`Language::add`].
    Custom(CustomLanguage),
}

impl Language {
    /// Every built-in language, in the order the language menu of the status bar lists them: plain
    /// text first, then by name. [`Language::all`] has the added ones too.
    pub const ALL: [Language; 31] = [
        Language::PlainText,
        Language::Avro,
        Language::Batch,
        Language::Css,
        Language::Dockerfile,
        Language::EditorConfig,
        Language::Env,
        Language::GitIgnore,
        Language::GitLabCi,
        Language::Helm,
        Language::Html,
        Language::Java,
        Language::JavaScript,
        Language::Json,
        Language::Jsp,
        Language::Kotlin,
        Language::Log,
        Language::Make,
        Language::Markdown,
        Language::Maven,
        Language::PowerShell,
        Language::Properties,
        Language::Python,
        Language::Rust,
        Language::Shell,
        Language::Sql,
        Language::Toml,
        Language::Tsx,
        Language::TypeScript,
        Language::Xml,
        Language::Yaml,
    ];

    /// The language of a file, from its name first and then its extension (case insensitive).
    /// Then the ones the app added. Anything unknown is [`Language::PlainText`].
    pub fn detect(path: &Path) -> Language {
        match Language::detect_built_in(path) {
            Language::PlainText => crate::custom::detect(path).unwrap_or(Language::PlainText),
            language => language,
        }
    }

    fn detect_built_in(path: &Path) -> Language {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            return Language::PlainText;
        };
        match name {
            "Cargo.lock" | "Pipfile" | "poetry.lock" | "uv.lock" => return Language::Toml,
            "Makefile" | "makefile" | "GNUmakefile" => return Language::Make,
            "PKGBUILD" => return Language::Shell,
            ".babelrc" | ".prettierrc" | ".eslintrc" | "composer.lock" => return Language::Json,
            ".editorconfig" => return Language::EditorConfig,
            // The other ignore files use the `.gitignore` syntax.
            ".gitignore" | ".dockerignore" | ".npmignore" | ".prettierignore" | ".eslintignore"
            | ".ignore" => return Language::GitIgnore,
            "pom.xml" => return Language::Maven,
            _ => {}
        }
        // `.gitlab-ci.yml`, and the files a pipeline includes named as it (`deploy.gitlab-ci.yml`).
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".gitlab-ci.yml") || lower.ends_with(".gitlab-ci.yaml") {
            return Language::GitLabCi;
        }
        if is_env_name(name) {
            return Language::Env;
        }
        if is_shell_config_name(name) {
            return Language::Shell;
        }
        if is_dockerfile_name(name) {
            return Language::Dockerfile;
        }
        let Some(extension) = path.extension().and_then(|e| e.to_str()) else {
            return Language::PlainText;
        };
        match extension.to_ascii_lowercase().as_str() {
            "rs" => Language::Rust,
            "js" | "mjs" | "cjs" | "jsx" => Language::JavaScript,
            "json" | "jsonc" | "geojson" | "webmanifest" => Language::Json,
            "avsc" => Language::Avro,
            "toml" => Language::Toml,
            "md" | "markdown" | "mdown" => Language::Markdown,
            "xml" | "svg" | "xsd" | "xsl" | "xslt" | "plist" | "csproj" | "xaml" | "rss"
            | "atom" => Language::Xml,
            "html" | "htm" | "xhtml" => Language::Html,
            "jsp" | "jspf" | "jspx" | "tag" => Language::Jsp,
            "mk" | "mak" => Language::Make,
            "sh" | "bash" | "zsh" | "ksh" => Language::Shell,
            "py" | "pyw" | "pyi" => Language::Python,
            "ps1" | "psm1" | "psd1" => Language::PowerShell,
            "bat" | "cmd" => Language::Batch,
            "css" => Language::Css,
            "yaml" | "yml" if is_chart_template(path) => Language::Helm,
            "yaml" | "yml" => Language::Yaml,
            "tpl" => Language::Helm,
            "java" => Language::Java,
            "kt" | "kts" => Language::Kotlin,
            "ts" | "mts" | "cts" => Language::TypeScript,
            "tsx" => Language::Tsx,
            "sql" => Language::Sql,
            "properties" => Language::Properties,
            "dockerfile" | "containerfile" => Language::Dockerfile,
            "log" => Language::Log,
            _ => Language::PlainText,
        }
    }

    /// The language a script names in its first line (`#!/bin/sh`, `#!/usr/bin/env python3`),
    /// for a file whose name says nothing. Reads only that line.
    pub fn from_shebang(first_line: &str) -> Option<Language> {
        let command = first_line.strip_prefix("#!")?.trim();
        let mut words = command.split_whitespace();
        let mut program = words.next()?.rsplit('/').next()?;
        if program == "env" {
            program = words.find(|word| !word.starts_with('-'))?;
        }
        let name = program.trim_end_matches(|ch: char| ch.is_ascii_digit() || ch == '.');
        match name {
            "sh" | "bash" | "zsh" | "ksh" | "dash" | "ash" => Some(Language::Shell),
            "python" => Some(Language::Python),
            _ => None,
        }
    }

    /// Whether it has a [`SyntaxTree`](crate::SyntaxTree): a grammar or, for an added language,
    /// its analyzer (not logs, the languages of
    /// [`Language::line_highlighter`] nor plain text).
    pub fn has_grammar(self) -> bool {
        match self {
            Language::Json | Language::Avro => true,
            Language::Rust => cfg!(feature = "rust"),
            Language::JavaScript => cfg!(feature = "javascript"),
            Language::TypeScript | Language::Tsx => cfg!(feature = "typescript"),
            Language::Toml => cfg!(feature = "toml"),
            Language::Markdown => cfg!(feature = "markdown"),
            Language::Html => cfg!(feature = "html"),
            Language::Xml => cfg!(feature = "xml") || cfg!(feature = "html"),
            Language::Maven => cfg!(feature = "xml"),
            Language::GitLabCi => cfg!(feature = "yaml"),
            Language::Jsp => cfg!(feature = "html"),
            Language::Make => cfg!(feature = "make"),
            Language::Shell => cfg!(feature = "bash"),
            Language::Python => cfg!(feature = "python"),
            Language::PowerShell => cfg!(feature = "powershell"),
            Language::Css => cfg!(feature = "css"),
            Language::Yaml | Language::Helm => cfg!(feature = "yaml"),
            Language::Dockerfile => cfg!(feature = "dockerfile"),
            Language::Java => cfg!(feature = "java"),
            Language::Kotlin => cfg!(feature = "kotlin"),
            Language::Sql => cfg!(feature = "sql"),
            Language::Custom(language) => {
                language.grammar().has_grammar() || language.analyzer().is_some()
            }
            Language::Log
            | Language::PlainText
            | Language::Batch
            | Language::EditorConfig
            | Language::GitIgnore
            | Language::Properties
            | Language::Env => false,
        }
    }

    /// The highlighter of a language colored one line at a time, with no tree: batch files and
    /// the line based config files. Logs have their own, bounded to the start of the line.
    pub fn line_highlighter(self) -> Option<fn(&str) -> Vec<HighlightSpan>> {
        match self {
            Language::Batch => Some(crate::highlight_batch_line),
            Language::EditorConfig => Some(crate::highlight_editorconfig_line),
            Language::GitIgnore => Some(crate::highlight_gitignore_line),
            Language::Properties => Some(crate::highlight_properties_line),
            Language::Env => Some(crate::highlight_env_line),
            _ => None,
        }
    }

    /// How Ctrl+/ comments a line out, `None` for the languages without comments (JSON, logs,
    /// plain text).
    pub fn comment(self) -> Option<Comment> {
        match self {
            Language::Rust
            | Language::JavaScript
            | Language::Java
            | Language::Kotlin
            | Language::TypeScript
            | Language::Tsx => Some(Comment::Line("//")),
            Language::Sql => Some(Comment::Line("--")),
            Language::Toml
            | Language::Make
            | Language::Shell
            | Language::Python
            | Language::PowerShell
            | Language::Yaml
            | Language::Helm
            | Language::GitLabCi
            | Language::Dockerfile
            | Language::EditorConfig
            | Language::GitIgnore
            | Language::Properties
            | Language::Env => Some(Comment::Line("#")),
            Language::Batch => Some(Comment::Line("REM")),
            Language::Markdown | Language::Xml | Language::Html | Language::Maven => {
                Some(Comment::Block("<!--", "-->"))
            }
            Language::Jsp => Some(Comment::Block("<%--", "--%>")),
            Language::Css => Some(Comment::Block("/*", "*/")),
            Language::Json | Language::Avro | Language::Log | Language::PlainText => None,
            Language::Custom(language) => language.comment(),
        }
    }

    /// The usual extensions (`.rs`) or file names (`Dockerfile`) of a language, as the language
    /// menu shows them. A short list, not every one [`Language::detect`] knows.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Language::Rust => &[".rs"],
            Language::JavaScript => &[".js", ".mjs", ".cjs", ".jsx"],
            Language::Json => &[".json"],
            Language::Avro => &[".avsc"],
            Language::Toml => &[".toml"],
            Language::Markdown => &[".md"],
            Language::Xml => &[".xml", ".svg"],
            Language::Maven => &["pom.xml"],
            Language::GitLabCi => &[".gitlab-ci.yml"],
            Language::Jsp => &[".jsp", ".jspf", ".tag"],
            Language::Html => &[".html", ".htm"],
            Language::Make => &["Makefile", ".mk"],
            Language::Shell => &[".sh", ".bash", ".zsh"],
            Language::Python => &[".py"],
            Language::PowerShell => &[".ps1"],
            Language::Batch => &[".bat", ".cmd"],
            Language::Css => &[".css"],
            Language::Yaml => &[".yml", ".yaml"],
            Language::Helm => &[".tpl"],
            Language::Dockerfile => &["Dockerfile"],
            Language::Java => &[".java"],
            Language::Kotlin => &[".kt", ".kts"],
            Language::TypeScript => &[".ts", ".mts", ".cts"],
            Language::Tsx => &[".tsx"],
            Language::Sql => &[".sql"],
            Language::Properties => &[".properties"],
            Language::Env => &[".env", ".env.local"],
            Language::EditorConfig => &[".editorconfig"],
            Language::GitIgnore => &[".gitignore"],
            Language::Log => &[".log"],
            Language::PlainText => &[".txt"],
            Language::Custom(language) => language.listed(),
        }
    }

    /// The label of the status bar.
    pub fn name(self) -> &'static str {
        match self {
            Language::Rust => "Rust",
            Language::JavaScript => "JavaScript",
            Language::Json => "JSON",
            Language::Avro => "Avro",
            Language::Toml => "TOML",
            Language::Markdown => "Markdown",
            Language::Xml => "XML",
            Language::Maven => "Maven POM",
            Language::GitLabCi => "GitLab CI",
            Language::Jsp => "JSP",
            Language::Html => "HTML",
            Language::Make => "Makefile",
            Language::Shell => "Shell",
            Language::Python => "Python",
            Language::PowerShell => "PowerShell",
            Language::Batch => "Batch",
            Language::Css => "CSS",
            Language::Yaml => "YAML",
            Language::Helm => "Helm",
            Language::Dockerfile => "Dockerfile",
            Language::Java => "Java",
            Language::Kotlin => "Kotlin",
            Language::TypeScript => "TypeScript",
            Language::Tsx => "TSX",
            Language::Sql => "SQL",
            Language::Properties => "Properties",
            Language::Env => "Env",
            Language::EditorConfig => "EditorConfig",
            Language::GitIgnore => "Gitignore",
            Language::Log => "Log",
            Language::PlainText => "Plain text",
            Language::Custom(language) => language.name(),
        }
    }
}

/// A YAML file under the `templates` folder of a Helm chart: a folder above it named `templates`
/// whose parent holds `Chart.yaml`. Looks at the disk, a few `stat`s at most.
fn is_chart_template(path: &Path) -> bool {
    path.ancestors()
        .skip(1)
        .filter(|dir| dir.file_name().is_some_and(|name| name == "templates"))
        .any(|templates| {
            templates
                .parent()
                .is_some_and(|chart| chart.join("Chart.yaml").is_file())
        })
}

/// The startup files of the shells, with their dot (`.zshrc`) or without it, as a dotfiles repository
/// keeps them (`zshrc`).
fn is_shell_config_name(name: &str) -> bool {
    matches!(
        name.strip_prefix('.').unwrap_or(name),
        "bashrc"
            | "bash_profile"
            | "bash_logout"
            | "bash_aliases"
            | "zshrc"
            | "zshenv"
            | "zprofile"
            | "zlogin"
            | "zlogout"
    ) || name == ".profile"
}

/// An env file: `.env`, `.env.local` and the other `.env.<variant>`, or `<name>.env`.
fn is_env_name(name: &str) -> bool {
    name == ".env" || name.starts_with(".env.") || (name.ends_with(".env") && name.len() > 4)
}

/// `Dockerfile` or `Containerfile`, alone or followed by a variant (`Dockerfile.dev`), in any case.
fn is_dockerfile_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    stem.eq_ignore_ascii_case("dockerfile") || stem.eq_ignore_ascii_case("containerfile")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_extension_is_detected_as_its_language() {
        for language in Language::ALL {
            assert!(!language.extensions().is_empty(), "{language:?}");
            for listed in language.extensions() {
                // `.rs` is an extension, `.gitignore` and `Dockerfile` whole names.
                let as_name = Language::detect(Path::new(listed));
                let as_extension = Language::detect(Path::new(&format!("file{listed}")));
                assert!(
                    as_name == language || as_extension == language,
                    "{listed} is not detected as {language:?}"
                );
            }
        }
    }

    #[test]
    fn yaml_in_the_templates_of_a_chart_is_helm() {
        let dir = std::env::temp_dir().join(format!("telaio-helm-{}", std::process::id()));
        let templates = dir.join("chart/templates/sub");
        std::fs::create_dir_all(&templates).ok();
        std::fs::write(dir.join("chart/Chart.yaml"), "name: x\n").ok();
        assert_eq!(
            Language::detect(&dir.join("chart/templates/deployment.yaml")),
            Language::Helm
        );
        assert_eq!(Language::detect(&templates.join("a.yml")), Language::Helm);
        assert_eq!(
            Language::detect(&dir.join("chart/values.yaml")),
            Language::Yaml
        );
        assert_eq!(
            Language::detect(Path::new("/nowhere/templates/x.yaml")),
            Language::Yaml
        );
        assert_eq!(Language::detect(Path::new("_helpers.tpl")), Language::Helm);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn all_lists_every_language_once() {
        let mut names: Vec<&str> = Language::ALL
            .iter()
            .map(|language| language.name())
            .collect();
        assert_eq!(names[0], "Plain text");
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Language::ALL.len());
        // A new variant must be added to ALL too: this match stops compiling until it is
        // handled here, which is the reminder.
        for language in Language::ALL {
            match language {
                Language::Rust
                | Language::JavaScript
                | Language::Json
                | Language::Avro
                | Language::Toml
                | Language::Markdown
                | Language::Xml
                | Language::Html
                | Language::Make
                | Language::Shell
                | Language::Python
                | Language::PowerShell
                | Language::Batch
                | Language::Css
                | Language::Yaml
                | Language::Helm
                | Language::Dockerfile
                | Language::Java
                | Language::Kotlin
                | Language::TypeScript
                | Language::Tsx
                | Language::Sql
                | Language::Properties
                | Language::Env
                | Language::EditorConfig
                | Language::GitIgnore
                | Language::Log
                | Language::Maven
                | Language::GitLabCi
                | Language::Jsp
                | Language::PlainText
                | Language::Custom(_) => {}
            }
        }
    }
}
