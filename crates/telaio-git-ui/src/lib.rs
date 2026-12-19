//! The Git integration shared by the apps, in the IntelliJ style of ted: a commit panel whose
//! checks per file and per block choose what the next commit takes (never the git index), push,
//! pull and fetch, the branch menu and the change marks of the editor's gutter.
//!
//! This first part is the plain state, with no gpui: [`state`] (git's availability, the
//! repository, the panel's rows), [`selection`] (what the next commit takes), [`sync`] (the
//! command in flight and the last failure), [`branches`] (the branch menu's groups) and
//! [`gutter`] (the marks of a file's diff). The app runs `telaio-git` on its background executor
//! and stores the results here. Moved from ted (telaio #77) so Postino gets the same integration.
//!
//! Strings come from `locales/telaio_git_ui.yml` and follow the app's `rust_i18n::set_locale`.

rust_i18n::i18n!("locales", fallback = "en");

pub mod branches;
pub mod gutter;
mod locale;
pub mod selection;
pub mod state;
pub mod sync;
