//! telaio-app: the application shell every app of the family shares, so a new app starts with it
//! working.
//!
//! - [`AppIdentity`]: the names, ids and version every piece below takes.
//! - [`logging`]: the log file behind the `log` facade, with rotation and a panic hook.
//! - [`cli`]: the version line, help header and footer, exit codes and detaching the window from
//!   the terminal on Windows.
//! - [`language`]: the four UI languages, OS language detection and the `auto` choice.
//! - [`number`]: numbers written with the active language's separators.
//! - [`paths`]: the app's config folder.
//! - [`memory`]: giving large blocks back to the system on Linux.
//! - [`window`]: small helpers to open the main window the same way in every app.
//! - [`about`]: the header of the About pane.
//! - [`features`]: built-in features that can be turned off, and their Settings page.
//! - [`whats_new`]: the What's new tab, from the release notes the app embeds.
//! - `program_icons` (feature `program-icons`): the icon of a running program.
//! - `update` (feature `update`): the in-app updater's entity and status bar item.
//! - `shell_window` (feature `shell-window`, only on Windows): being the file manager that "Show in
//!   folder" finds.
//! - [`plural!`]: the text of a plural key, from the calling crate's translations.
//!
//! The pieces are independent and composable: nothing here owns `main`.
//!
//! The strings of this crate (`locales/telaio_app.yml`) follow the locale the app sets with
//! `rust_i18n::set_locale`.

rust_i18n::i18n!("locales", fallback = "en");

pub mod about;
pub mod cli;
pub mod features;
mod identity;
pub mod language;
mod locale;
pub mod logging;
pub mod memory;
pub mod number;
pub mod paths;
mod plural;
#[cfg(feature = "program-icons")]
pub mod program_icons;
#[cfg(all(windows, feature = "shell-window"))]
pub mod shell_window;
#[cfg(feature = "update")]
pub mod update;
pub mod whats_new;
pub mod window;
mod window_shadow;

pub use identity::AppIdentity;
