# AGENTS.md

Guidance for AI agents working on telaio. See `README.md` for what it is and how apps use it.

## Project

telaio is the rapid application development kit shared by Postino, ted, Vano, Tanis Terminal, Latexo
and Hórreo (desktop apps in Rust on `gpui-kit`; Nastro has not moved to it yet), a workspace of crates released together with one version and one
tag:

- `telaio-ui`: the palette tokens, the gpui-kit theme builder, metrics, fonts and the app
  independent components.
- `telaio-app`: the application shell (logging, command line pieces, languages, numbers, paths,
  window bootstrap, About header).
- `telaio-update`: the in-app updater, no gpui.
- `telaio-git`: the git client (drives the `git` executable), no gpui. Extracted from
  `postino-git` (telaio issue #38).
- `telaio-text`, `telaio-syntax` and `telaio-editor`: the text editor moved from ted (Postino
  #258). The buffer and undo history, language detection and highlighting (no gpui, each grammar
  behind a feature), and the editor view and element.
- `telaio-diff`: the side by side comparer moved from ted's diff tab (ted #144): two editors, the
  blocks between them (`similar`), the strip with a revert per block and the column of marks.
- `telaio-git-ui`: the Git integration of ted (telaio #77 to #80): the commit panel's rows, the
  selection of the next commit, sync, branches and gutter marks, the `GitModel` entity, the
  commit panel (`GitPanel`), the comparer (`DiffView`), the history (`HistoryView`), the branch menu
  (`BranchMenu`) and the settings page (`GitSettings`), with a `GitHost` trait for what only the app
  knows. Used by ted and Postino.
- `telaio-gallery`: the components gallery binary, not published.

It was extracted from Postino (Postino issue #139 and telaio milestone 0.2.0), whose code was the
most developed; when reconciling another app's copy, keep the best version of each. The rules for
building an app with telaio are in `~/.claude/rust/RULES.md` (the author's dotfiles).

## Rules

- Same pin as the apps: `gpui-kit` at the exact version in `Cargo.toml` (1.0.0).
  `cargo tree -d --depth 0 | grep gpui` must stay empty here and in every app.
- No domain code. A component that needs an app concept (an HTTP method, a scan category) takes
  plain values or colors instead; the mapping lives in the app.
- Colors only from `cx.palette()` (`Palette`), sizes only from `metrics`. No color literals in
  components.
- Palettes are data: a new token goes into `Tokens`, both defaults, the theme JSON when gpui-kit
  reads it, and the color themes of `telaio-ui/src/themes.rs` that do not spread the defaults.
- Color themes (ted #200): Blue Moon, Indigo and Graphite, each with the tokens and the syntax
  colors of both modes (`ColorTheme`, `ThemeFamily::color_theme`). Each app picks one in its own
  settings with `ThemePicker` and chooses its own default.
- Strings: never read an app's locale. Labels are passed in, or come from
  `crates/telaio-ui/locales/telaio.yml` (keys `telaio.*`, with `en`, `es`, `gl` and `it` together).
  Tests never call `rust_i18n::set_locale`; use `t!("key", locale = "es")`.
- Performance (from Postino): an idle window does no work. No timers, polling or animations that
  notify while nothing changes, and nothing in a render path that costs in proportion to the
  data size.
- `telaio-update` never depends on `gpui` or on any UI crate, and keeps no app constant: names,
  URLs and environment variables come from `UpdaterConfig`. Its tests never touch the internet
  (a local `tiny_http` server).
- `telaio-git` never depends on `gpui` or on any UI crate, and keeps no app rule or constant
  (Postino's secret files, the automatic stash prefix): they are passed in or stay in the app. Its
  tests run a real `git` in temporary folders, skip themselves when git is missing and never touch
  the network.
- `telaio-text` and `telaio-syntax` never depend on `gpui`. `telaio-editor` reads no file and no
  settings file and runs no git: the app hands it the text, the display options and the gutter
  marks. Its strings are in `crates/telaio-editor/locales/telaio_editor.yml` (keys
  `telaio_editor.*`, four languages). Its tests need the grammars: `make lint` and `make test`
  run with `--all-features`.
- `telaio-git-ui` runs git only through `telaio-git`, and its state modules have no gpui and are
  tested without a window. `GitModel` runs every command on the background executor and tells the
  app what changed by `GitEvent`s; the views ask the app through `GitHost`, never by its type. App
  rules (the stash prefix, the confirmations, the secret files) come in `GitConfig`. Its
  strings are in `crates/telaio-git-ui/locales/telaio_git_ui.yml` (keys `telaio_git_ui.*`, four
  languages).
- `telaio-diff` reads no file, runs no git and has no strings: the app passes every label
  (`CompareLabels`) and saves the right side when it is told a block was reverted.
- `program_icons` (feature `program-icons`) reads files that are not ours, among them the `.exe` of any
  program: every read is checked and limited, and its tests break the file byte by byte.
- Every right-click menu is a `PopupMenu` filled with `MenuEntries`, never a `NativeMenu`: text
  fields go inside an `edit_menu_area` with `no_input_menu()`.
- `telaio-app` keeps no app constant either: names, ids, paths and environment variables come from
  `AppIdentity`. It never reads an app's locale or settings; the app's own translation tables and
  settings structs stay in the app. Its strings are in `crates/telaio-app/locales/telaio_app.yml`
  (keys `telaio_app.*`, `en`, `es`, `gl` and `it` together). Behavior that moved from Postino
  (log format and paths, language detection, number formatting) must not change.
- `unsafe_code` is `deny` for the workspace, not `forbid`, only for three pieces of
  `telaio-app`: on Windows, the console calls of `cli::detach_from_console` and `shell_window`, which
  talks to the shell over COM (behind the `shell-window` feature, only for a file manager); on Linux,
  the `mallopt` call of `memory::give_back_large_blocks`. Do not add other
  `#[allow(unsafe_code)]`.
- Every component change shows up in `telaio-gallery`, in every state.
- A change to the public API is a breaking change for every app: keep it small, and say so in
  the release notes.

## Workflow

- Run `make format`, `make lint` and `make test` before considering a task done.
- Check visual changes in the gallery (`make gallery`) in both modes and with every sample
  palette.
- Commit messages in English. Never `git push` without the user's explicit permission.
- Writing style: never use the em dash in code, comments or docs. Use a comma or a period.
- GPUI evolves quickly: read the pinned `gpui-kit` source instead of relying on memory of its API.
