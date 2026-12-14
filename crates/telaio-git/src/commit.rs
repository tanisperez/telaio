//! Committing, and adding paths to the `.gitignore`.

use std::fs;

use crate::{GitError, Repo};

/// A file of a commit built from a selection ([`Repo::commit_selection`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitPart {
    /// The file as it is in the work tree: changed, new or deleted. Relative to the root.
    Whole(String),
    /// The file with `text` as its content: some of its changes and not the others. It keeps its
    /// mode in `HEAD`, or is a regular file.
    Content {
        /// The file, relative to the root.
        path: String,
        /// Its content in the commit.
        text: Vec<u8>,
    },
}

impl CommitPart {
    /// The path, relative to the root.
    pub fn path(&self) -> &str {
        match self {
            CommitPart::Whole(path) | CommitPart::Content { path, .. } => path,
        }
    }
}

/// The file under the git directory that holds the index of a commit from a selection.
const SELECTION_INDEX: &str = "telaio-commit-index";

impl Repo {
    /// Commits what is staged (never `-a`) with `message`. With `amend` the last commit is
    /// replaced instead, which also works with nothing staged, to reword it. Works on a branch
    /// with no commits yet. The message is cleaned up like an editor message (comment lines and
    /// extra blank lines stripped) and git never opens an editor.
    pub fn commit(&self, message: &str, amend: bool) -> Result<(), GitError> {
        let mut args = vec!["commit", "--quiet", "--cleanup=strip", "-F", "-"];
        if amend {
            args.push("--amend");
        }
        self.run_with(&args, Some(message.as_bytes()), &[])
            .map(|_| ())
    }

    /// Commits `parts` and nothing else, as IntelliJ does: the commit is built in an index of its
    /// own that starts from `HEAD` (empty on a branch with no commits), so the git index and
    /// whatever it has staged play no part. With `amend` the last commit is replaced, starting
    /// from its tree. Afterwards the git index takes the committed paths as they are in the new
    /// commit, so they do not show as staged, and every other change stays as it was.
    pub fn commit_selection(
        &self,
        parts: &[CommitPart],
        message: &str,
        amend: bool,
    ) -> Result<(), GitError> {
        let index_path = self.run(&["rev-parse", "--git-path", SELECTION_INDEX])?;
        let index_path = String::from_utf8_lossy(&index_path).trim().to_string();
        let env = [("GIT_INDEX_FILE", index_path.as_str())];
        let result = self.build_and_commit(parts, message, amend, &env);
        // Git's own path: relative to the root, or absolute.
        let _ = fs::remove_file(self.root().join(&index_path));
        result?;
        let paths: Vec<String> = parts.iter().map(|part| part.path().to_string()).collect();
        if !paths.is_empty() {
            self.run_with_paths(&["reset", "--quiet"], &paths)?;
        }
        Ok(())
    }

    fn build_and_commit(
        &self,
        parts: &[CommitPart],
        message: &str,
        amend: bool,
        env: &[(&str, &str)],
    ) -> Result<(), GitError> {
        if self.has_head()? {
            self.run_env(&["read-tree", "HEAD"], None, env)?;
        } else {
            self.run_env(&["read-tree", "--empty"], None, env)?;
        }
        let whole: Vec<&str> = parts
            .iter()
            .filter_map(|part| match part {
                CommitPart::Whole(path) => Some(path.as_str()),
                CommitPart::Content { .. } => None,
            })
            .collect();
        if !whole.is_empty() {
            let mut args = vec!["add", "-A", "--"];
            args.extend(whole);
            self.run_env(&args, None, env)?;
        }
        for part in parts {
            let CommitPart::Content { path, text } = part else {
                continue;
            };
            let blob = self.run_with(&["hash-object", "-w", "--stdin"], Some(text), &[])?;
            let blob = String::from_utf8_lossy(&blob).trim().to_string();
            let listed = self.run_env(&["ls-files", "--stage", "--", path], None, env)?;
            let listed = String::from_utf8_lossy(&listed);
            let mode = listed
                .split_whitespace()
                .next()
                .unwrap_or("100644")
                .to_string();
            let info = format!("{mode},{blob},{path}");
            self.run_env(&["update-index", "--add", "--cacheinfo", &info], None, env)?;
        }
        let mut args = vec!["commit", "--quiet", "--cleanup=strip", "-F", "-"];
        if amend {
            args.push("--amend");
        }
        self.run_env(&args, Some(message.as_bytes()), env)
            .map(|_| ())
    }

    /// The full message of `HEAD`, `None` on a branch with no commits.
    pub fn last_commit_message(&self) -> Result<Option<String>, GitError> {
        if !self.has_head()? {
            return Ok(None);
        }
        let output = self.run(&["log", "-1", "--format=%B"])?;
        Ok(Some(
            String::from_utf8_lossy(&output).trim_end().to_string(),
        ))
    }

    /// Adds `path` (relative to the repository root) to the root `.gitignore` as an anchored
    /// pattern (`/path`), creating the file when needed. Does nothing when the same line is
    /// already there. The file is not unstaged, that is up to the caller.
    pub fn add_to_gitignore(&self, path: &str) -> Result<(), GitError> {
        let pattern = format!("/{}", path.trim_start_matches('/'));
        let file = self.root().join(".gitignore");
        let mut content = match fs::read_to_string(&file) {
            Ok(content) => content,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(err) => return Err(err.into()),
        };
        if content.lines().any(|line| line.trim_end() == pattern) {
            return Ok(());
        }
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        content.push_str(&pattern);
        content.push('\n');
        fs::write(file, content)?;
        Ok(())
    }
}
