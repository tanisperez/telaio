//! Plain data behind commit, push, pull, fetch and the branch commands: the operation in flight
//! for the status bar, the commit box's checks, when to fetch on focus, and the last failure with
//! git's raw output. The app runs the commands and stores the results here.

use std::time::{Duration, Instant};

use rust_i18n::t;
use telaio_git::FailureKind;

use crate::state::CommitCounts;

/// The least time between two automatic fetches, so coming back to the window often costs at
/// most one fetch every five minutes.
pub const AUTO_FETCH_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// A git command that talks to the history or the remote, shown in the status bar while it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitOp {
    /// `git commit`, also with `--amend`.
    Commit,
    /// `git push`.
    Push,
    /// `git pull`.
    Pull,
    /// `git fetch`.
    Fetch,
    /// Switching to another branch, with the stash around it.
    Checkout,
    /// Creating, renaming or deleting a branch.
    Branch,
}

impl GitOp {
    /// The status bar's progress text, "Pushing…".
    pub fn progress_label(self) -> String {
        match self {
            GitOp::Commit => t!("telaio_git_ui.sync.committing"),
            GitOp::Push => t!("telaio_git_ui.sync.pushing"),
            GitOp::Pull => t!("telaio_git_ui.sync.pulling"),
            GitOp::Fetch => t!("telaio_git_ui.sync.fetching"),
            GitOp::Checkout => t!("telaio_git_ui.sync.checking_out"),
            GitOp::Branch => t!("telaio_git_ui.sync.branching"),
        }
        .into_owned()
    }
}

/// A failed [`GitOp`], kept so "Show git output" can show what git printed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitFailure {
    /// What was running.
    pub op: GitOp,
    /// Why it failed, as far as git's messages tell.
    pub kind: FailureKind,
    /// Git's own output, verbatim.
    pub output: String,
}

impl GitFailure {
    /// The notification's title, "Push rejected".
    pub fn title(&self) -> String {
        match (self.op, self.kind) {
            (GitOp::Push, FailureKind::Rejected) => t!("telaio_git_ui.failure.push_rejected"),
            (GitOp::Commit, _) => t!("telaio_git_ui.failure.commit"),
            (GitOp::Push, _) => t!("telaio_git_ui.failure.push"),
            (GitOp::Pull, FailureKind::Conflicts) => t!("telaio_git_ui.failure.pull_conflicts"),
            (GitOp::Pull, _) => t!("telaio_git_ui.failure.pull"),
            (GitOp::Fetch, _) => t!("telaio_git_ui.failure.fetch"),
            (GitOp::Checkout, _) => t!("telaio_git_ui.failure.checkout"),
            (GitOp::Branch, _) => t!("telaio_git_ui.failure.branch"),
        }
        .into_owned()
    }

    /// The plain language explanation under the title. `upstream` names the remote branch in
    /// the rejected push message.
    pub fn message(&self, upstream: Option<&str>) -> String {
        match self.kind {
            FailureKind::Rejected => match upstream {
                Some(upstream) => t!("telaio_git_ui.failure.rejected_text", upstream = upstream),
                None => t!("telaio_git_ui.failure.rejected_text_plain"),
            },
            FailureKind::Auth => t!("telaio_git_ui.failure.auth_text"),
            FailureKind::NoAuthor => t!("telaio_git_ui.failure.no_author_text"),
            FailureKind::NothingToCommit => t!("telaio_git_ui.failure.nothing_text"),
            FailureKind::Conflicts => t!("telaio_git_ui.failure.conflicts_text"),
            FailureKind::Network => t!("telaio_git_ui.failure.network_text"),
            FailureKind::Hook => t!("telaio_git_ui.failure.hook_text"),
            FailureKind::NotMerged => t!("telaio_git_ui.failure.not_merged_text"),
            FailureKind::LocalChanges => t!("telaio_git_ui.failure.local_changes_text"),
            FailureKind::Other => t!("telaio_git_ui.failure.other_text"),
        }
        .into_owned()
    }
}

/// The commit box: whether Amend is on and what the next commit includes.
#[derive(Debug, Clone, Default)]
pub struct CommitBox {
    /// The Amend checkbox.
    pub amend: bool,
    /// What the next commit takes, counted after every status or selection change.
    pub counts: CommitCounts,
    /// The checked files that hold secrets ([`crate::state::checked_secrets`]): while there is
    /// one and [`crate::GitConfig::block_secrets`] is on, the commit is blocked.
    pub secrets: Vec<String>,
    /// The checked files with a secret written in their text
    /// ([`crate::state::checked_written_secrets`]): they block the commit like
    /// [`Self::secrets`], until "Commit anyway" ([`Self::commit_anyway`]).
    pub written_secrets: Vec<String>,
    /// "Commit anyway" was chosen for [`Self::written_secrets`]. Cleared when that list
    /// changes, so a new file with a secret stops the commit again.
    pub commit_anyway: bool,
}

/// The sync state of the window: the command in flight and the last failure.
#[derive(Debug, Clone, Default)]
pub struct SyncState {
    /// The command running, shown in the status bar.
    pub running: Option<GitOp>,
    /// The last failure, for "Show git output".
    pub failure: Option<GitFailure>,
    /// When the last fetch started.
    pub last_fetch: Option<Instant>,
}

/// Whether the commit message can be written: something is checked, or Amend is ticked (which
/// may only reword). With nothing to commit the message box stays disabled.
pub fn can_write_message(counts: CommitCounts, amend: bool) -> bool {
    amend || counts.total() > 0
}

/// Whether the commit buttons can run: a message, and something checked (unless amending, which
/// may only reword), with nothing else running.
pub fn can_commit(message: &str, counts: CommitCounts, amend: bool, running: bool) -> bool {
    !running && !message.trim().is_empty() && can_write_message(counts, amend)
}

/// Whether getting the focus back should fetch: the setting is on, the branch tracks a remote,
/// nothing else is running, and the last fetch is old enough.
pub fn auto_fetch_due(
    enabled: bool,
    has_upstream: bool,
    running: bool,
    last: Option<Instant>,
    now: Instant,
) -> bool {
    enabled
        && has_upstream
        && !running
        && last.is_none_or(|last| now.saturating_duration_since(last) >= AUTO_FETCH_INTERVAL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_fetch_waits_five_minutes() {
        let now = Instant::now();
        assert!(auto_fetch_due(true, true, false, None, now));
        assert!(!auto_fetch_due(false, true, false, None, now));
        assert!(!auto_fetch_due(true, false, false, None, now));
        assert!(!auto_fetch_due(true, true, true, None, now));
        let recent = now - Duration::from_secs(60);
        assert!(!auto_fetch_due(true, true, false, Some(recent), now));
        let old = now - AUTO_FETCH_INTERVAL;
        assert!(auto_fetch_due(true, true, false, Some(old), now));
    }

    #[test]
    fn commit_needs_a_message_and_checked_files_unless_amending() {
        let staged = CommitCounts {
            modified: 1,
            new: 0,
        };
        let empty = CommitCounts::default();
        assert!(can_commit("Fix", staged, false, false));
        assert!(!can_commit("  \n", staged, false, false));
        assert!(!can_commit("Fix", empty, false, false));
        assert!(can_commit("Reword", empty, true, false));
        assert!(!can_commit("Fix", staged, false, true));
    }

    #[test]
    fn the_message_needs_something_checked_unless_amending() {
        let staged = CommitCounts {
            modified: 0,
            new: 2,
        };
        assert!(can_write_message(staged, false));
        assert!(!can_write_message(CommitCounts::default(), false));
        assert!(can_write_message(CommitCounts::default(), true));
    }
}
