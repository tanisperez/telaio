//! The git commands that change the repository (discard, revert a block, init) on [`GitModel`]:
//! they run one at a time on the background executor, and the status is read again when each one
//! ends. A failure shows git's own message in a notification.

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use telaio_git::GitError;

use crate::state::RepoState;

use super::{GitEvent, GitModel};

impl GitModel {
    /// Runs `write` on the background executor after the write in flight, if any, then reads the
    /// status again. A failure shows git's own message in a notification.
    pub fn run_write(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        write: impl FnOnce() -> Result<(), GitError> + Send + 'static,
    ) {
        let previous = self.tasks.write.take();
        self.tasks.write = Some(cx.spawn_in(window, async move |this, cx| {
            if let Some(previous) = previous {
                previous.await;
            }
            let result = cx.background_spawn(async move { write() }).await;
            let _ = this.update_in(cx, |model, window, cx| {
                if let Err(error) = result {
                    show_error(&error.to_string(), window, cx);
                }
                model.refresh_status_after_write(cx);
                // A discard or a revert rewrote files that may be open in other tabs.
                cx.emit(GitEvent::FilesWritten);
                cx.notify();
            });
        }));
    }

    /// Runs `git init` in the folder, with [`GitConfig::gitignore`](super::GitConfig::gitignore),
    /// then discovers the new repository.
    pub fn init_repository(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(git), Some(root)) = (self.state.availability.git().cloned(), self.folder.clone())
        else {
            return;
        };
        if !matches!(self.state.repo, RepoState::NotARepo) {
            return;
        }
        let gitignore = self.config.gitignore;
        self.tasks.write = Some(cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn(async move { init_with_gitignore(&git, &root, gitignore) })
                .await;
            let _ = this.update_in(cx, |model, window, cx| {
                match result {
                    Ok(()) => log::info!("initialized a git repository in the folder"),
                    Err(error) => show_error(&error.to_string(), window, cx),
                }
                model.discover(cx);
                cx.notify();
            });
        }));
    }
}

/// `git init` in `root`, plus `gitignore` as its `.gitignore` when it is not empty and the folder
/// has none.
pub fn init_with_gitignore(
    git: &telaio_git::Git,
    root: &std::path::Path,
    gitignore: &str,
) -> Result<(), GitError> {
    git.init(root)?;
    let file = root.join(".gitignore");
    if !gitignore.is_empty() && !file.exists() {
        std::fs::write(&file, gitignore)?;
    }
    Ok(())
}

/// Shows a failed git command: its own message, verbatim, in a notification.
pub fn show_error(message: &str, window: &mut Window, cx: &mut App) {
    log::warn!("git command failed: {message}");
    window.push_notification(
        Notification::error(message.to_string())
            .title(t!("telaio_git_ui.error.title").into_owned()),
        cx,
    );
}
