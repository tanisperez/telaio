//! The Git integration shared by the apps, in the IntelliJ style of ted: a commit panel whose
//! checks per file and per block choose what the next commit takes (never the git index), push,
//! pull and fetch, the branch menu and the change marks of the editor's gutter.
//!
//! The plain state, with no gpui and tested on its own: [`state`] (git's availability, the
//! repository, the panel's rows), [`selection`] (what the next commit takes), [`sync`] (the
//! command in flight and the last failure), [`branches`] (the branch menu's groups) and
//! [`gutter`] (the marks of a file's diff). Moved from ted (telaio #77) so Postino gets the same
//! integration.
//!
//! On top of it, the gpui side (telaio #79): [`GitModel`], an entity that runs every git command
//! on the background executor and tells the app what changed with [`GitEvent`]s, and
//! [`GitPanel`], the commit panel, [`DiffView`], the comparer of a changed file (side by side or
//! in one column, with a check per block), and [`HistoryView`], the log with its graph, a
//! commit's files and their diff. The views ask the app's [`GitHost`] what only the app knows. An
//! app holds one model per window, gives it the folder and a [`GitConfig`] from its settings,
//! and calls [`bind_keys`] once at startup.
//!
//! Strings come from `locales/telaio_git_ui.yml` and follow the app's `rust_i18n::set_locale`.

rust_i18n::i18n!("locales", fallback = "en");

use gpui_kit::{App, KeyBinding, actions};

pub mod branch_menu;
pub mod branches;
pub mod diff_view;
pub mod gutter;
pub mod history_view;
pub mod layout;
mod locale;
pub mod message;
pub mod model;
pub mod panel;
pub mod selection;
pub mod settings_page;
pub mod state;
pub mod sync;

pub use branch_menu::{BranchMenu, BranchMenuShortcuts};
pub use diff_view::DiffView;
pub use history_view::HistoryView;
pub use layout::HistoryLayout;
pub use model::{
    CheckoutChoice, CheckoutTarget, GitConfig, GitEvent, GitModel, WrittenSecretCheck,
    init_with_gitignore,
};
pub use panel::{CustomDiffMode, GitHost, GitPanel, INSTALL_GIT_URL, letter_color};
pub use settings_page::{GitSettings, GitSettingsEvent};

actions!(
    telaio_git_ui,
    [
        /// Commits from the panel's message (`Ctrl+Enter`, `Cmd+Enter` on macOS), or commits
        /// and pushes, as [`GitConfig::enter_pushes`] says.
        CommitFromMessage,
        /// The comparer's next change (`F7`), past the last one the next file.
        NextDiffChange,
        /// The comparer's previous change (`Shift+F7`).
        PreviousDiffChange,
        /// Opens the compared file in the editor at the current change (`F4`).
        OpenDiffFile,
        /// Checks or unchecks the current change for the next commit (`Space`).
        ToggleDiffCheck
    ]
);

/// The key context of the comparer, where its keys work.
pub const DIFF_KEY_CONTEXT: &str = "GitDiff";

/// Binds the panel's and the comparer's keys. Call once at startup, after the app's own bindings, so this one
/// runs first inside the commit message.
pub fn bind_keys(cx: &mut App) {
    let commit_keys = if cfg!(target_os = "macos") {
        "cmd-enter"
    } else {
        "ctrl-enter"
    };
    cx.bind_keys([
        KeyBinding::new(
            commit_keys,
            CommitFromMessage,
            Some("CommitMessage > Input"),
        ),
        KeyBinding::new("f7", NextDiffChange, Some(DIFF_KEY_CONTEXT)),
        KeyBinding::new("shift-f7", PreviousDiffChange, Some(DIFF_KEY_CONTEXT)),
        KeyBinding::new("f4", OpenDiffFile, Some(DIFF_KEY_CONTEXT)),
        KeyBinding::new("space", ToggleDiffCheck, Some("GitDiff && !Editor")),
    ]);
}
