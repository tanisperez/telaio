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
//! [`GitPanel`], the commit panel, which asks the app's [`GitHost`] what only the app knows. An
//! app holds one model per window, gives it the folder and a [`GitConfig`] from its settings,
//! and calls [`bind_keys`] once at startup.
//!
//! Strings come from `locales/telaio_git_ui.yml` and follow the app's `rust_i18n::set_locale`.

rust_i18n::i18n!("locales", fallback = "en");

use gpui_kit::{App, KeyBinding, actions};

pub mod branches;
pub mod gutter;
mod locale;
pub mod model;
pub mod panel;
pub mod selection;
pub mod state;
pub mod sync;

pub use model::{CheckoutChoice, CheckoutTarget, GitConfig, GitEvent, GitModel};
pub use panel::{GitHost, GitPanel, INSTALL_GIT_URL, letter_color};

actions!(
    telaio_git_ui,
    [
        /// Commits from the panel's message (`Ctrl+Enter`, `Cmd+Enter` on macOS), or commits
        /// and pushes, as [`GitConfig::enter_pushes`] says.
        CommitFromMessage
    ]
);

/// Binds the panel's keys. Call once at startup, after the app's own bindings, so this one
/// runs first inside the commit message.
pub fn bind_keys(cx: &mut App) {
    let commit_keys = if cfg!(target_os = "macos") {
        "cmd-enter"
    } else {
        "ctrl-enter"
    };
    cx.bind_keys([KeyBinding::new(
        commit_keys,
        CommitFromMessage,
        Some("CommitMessage > Input"),
    )]);
}
