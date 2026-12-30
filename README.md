# telaio

[![Latest release](https://img.shields.io/github/v/release/tanisperez/telaio)](https://github.com/tanisperez/telaio/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/tanisperez/telaio/ci.yml?branch=main&label=CI)](https://github.com/tanisperez/telaio/actions/workflows/ci.yml)
[![License](https://img.shields.io/github/license/tanisperez/telaio)](LICENSE)
[![gpui-kit](https://img.shields.io/badge/gpui--kit-1.0.0-blue)](https://crates.io/crates/gpui-kit/1.0.0)
[![Rust](https://img.shields.io/badge/rust-stable%20%C2%B7%20edition%202024-orange)](rust-toolchain.toml)

telaio (Italian word for a frame, a chassis or a loom) is a rapid application development kit
for native desktop apps in Rust, on top of [`gpui-kit`](https://crates.io/crates/gpui-kit), built
to be used together with AI coding agents. A new app gets a design system, standard components,
an application shell and an in-app updater that already work, and writes only its own domain.

It powers [Postino](https://github.com/tanisperez/postino) (an HTTP client), ted (a
text editor), Vano (a disk analyzer), Tanis Terminal, Latexo (a system monitor) and Hórreo (a file
explorer), which share one look and one way of being built.

| Crate | What it gives an app |
| --- | --- |
| [`telaio-ui`](#telaio-ui) | The design system (palette tokens, theme, metrics, Geist fonts) and the standard components |
| [`telaio-app`](#telaio-app) | The application shell: logging, command line pieces, languages, numbers, paths, window bootstrap, About header, What's new, features that can be turned off, the in-app updater |
| [`telaio-update`](#telaio-update) | The in-app updater for macOS, Windows and Linux script installs, and new version notices for other Linux copies, from GitHub releases |
| [`telaio-editor`](#telaio-editor) | The text editor: a rope buffer painted by its own element (only the visible lines), syntax colors, folding, soft wrap, minimap, gutter marks, find and replace, Go to line and a right-click menu the app fills |
| [`telaio-text`](#telaio-editor) and [`telaio-syntax`](#telaio-editor) | The editor's buffer and undo history, and its language detection and tree-sitter highlighting, with no `gpui` |
| [`telaio-diff`](#telaio-diff) | A side by side comparer: two editors, the blocks that differ joined by a strip with a revert button per block, scrolling together |
| [`telaio-git-ui`](#telaio-git-ui) | The Git integration of ted: the commit panel's rows and the selection of the next commit (per file and per block, never the git index), sync, the branch menu and the gutter marks, the Git model entity, the commit panel, the comparer, the history, the branch menu and the settings page |
| [`telaio-git`](#telaio-git) | A git client that drives the `git` executable: status, staging, diffs, commit, push, pull, fetch, branches, stash, log, the commit graph and shallow clones |
| `telaio-gallery` | Not a dependency: every component in every state, under every sample palette ([Gallery](#gallery)) |

All of them are released together, with one version and one tag. Each crate is independent: an
app takes only what it needs, and `telaio-update`, `telaio-git`, `telaio-text` and `telaio-syntax`
have no `gpui` at all.

**How an app is built with it**, from idea to release, is written down for AI agents (and people)
in the shared rules that every app's `AGENTS.md` imports (`~/.claude/rust/RULES.md` in the author's
dotfiles): design first in Claude Design on top of telaio's design system, then the same stack,
layout, configuration, translations, logging, releases, packaging and CI in every app, with
Postino as the reference implementation.

## telaio-ui

- **Palette**: `Tokens` is the list of color values of one theme mode, which each app passes as
  data (`Tokens::DEFAULT_LIGHT` and `Tokens::DEFAULT_DARK` are Postino's). `Palette` holds them
  parsed, plus the derived values (`hover`, `pressed`, `list_active`, `accent_hover`, ...) and
  `Tone`. Components read it with `cx.palette()`.
- **Theme**: `ThemeFamily` builds the gpui-kit theme JSON from the tokens and the fonts;
  `telaio_ui::install` loads it at startup and `telaio_ui::apply` swaps it live.
  `ThemeChoice::apply` sets the mode. On Linux the theme rounds the window's four corners
  (`window.radius`, 10 px, KDE's Breeze radius on Wayland), except where it is maximized or
  tiled: an element with a background that touches a corner rounds it with
  `telaio_app::window::content_corner_radii`, the window's radius less the frame border, so it
  stays concentric with the border. There too, the border of the window has its own color, lighter than
  the inner lines, and `telaio_app::window::init` deepens its shadow. Windows and macOS draw the
  frame themselves.
- **Syntax colors**: the code editors' colors come from the app, never from telaio. A
  `SyntaxTheme` per mode maps tree-sitter captures (`keyword`, `comment`, `string`, `tag`, ...)
  to a `SyntaxStyle` (color, optional italic), set with `ThemeFamily::syntax(light, dark)`.
  Captures it leaves out show in the text color. The installed palettes carry them too, so a
  view that colors code outside the editor (a JSON sample) reads
  `cx.palette().syntax_color("string")`.
- **Metrics**: control heights, the radius scale and component sizes (`telaio_ui::metrics`).
- **Fonts**: Geist and Geist Mono, bundled (SIL Open Font License 1.1). The font files are public
  constants (`fonts::GEIST_REGULAR`, ..., and `fonts::ALL`), for an app that embeds them elsewhere
  (a PDF export). `fonts::font_options` builds the list of a Settings font picker: the bundled
  family first, the installed ones once, and the current one when it is no longer installed.
- **Components**: `PrimaryButton`, `SecondaryButton`, `GhostButton`, `DangerButton`,
  `NeutralButtonExt`, `IconButton` (`tint` gives it a color of its own, for run and stop), `CloseButton` (the ghost X), modals (`framed_dialog`, `modal_header`,
  `modal_header_with_icon`, `modal_header_without_close`, `modal_body`, `modal_footer`,
  `modal_hints`, `open_confirm_dialog`),
  `KeyCap`, `SegmentedControl`, `select_trigger`, `MenuTrigger` (`open_on_click()` on a
  `Button`, so its `dropdown_menu` or popover opens on release, not on press), `StatusBadge`,
  `ThemeCard`, `ThemePicker` (a card per color theme, `ColorTheme`), `HoverInput` (the "Contrast" inputs: hover, focus halo, error and disabled
  states, `input_halo` for a container that draws an input's border), `text_field`,
  `text_field_with_error`, `TextArea` (multi line plain text),
  `CodeEditor` (gpui-component's `Editor` in the app's box), `InlineMessage`, `NoticeBar` (the strip
  under the title bar about what is open, with its actions and a close button), `title_button`,
  `vertical_divider` and `no_drag` (the controls of a title bar), `Card`,
  `ScrollbarOverlay`, `across_overlay` (the same at the bottom, with `PaintedAcross` as the handle of
  what is painted and not laid out), `ProgressBar`, `Slider` (one value on a track, from a `SliderState` the app
  keeps), `Splitter` (a standalone resize handle for an edge no `ResizablePanelGroup` owns: it
  places the line and tracks the whole drag, the app keeps the size), `NumberStepper` (minus, readout and plus in one bordered box, as tall as a
  select), `SearchableSelect` (a select with an
  optional search box, from a `select_state` the app creates once; an option may carry a
  `ColorPreview` chip, as tterm's color themes), `SearchableMenu` (a popover with a
  search box, action buttons, grouped rows with a badge, a toggle and a submenu, and a create row,
  driven by a `SearchableMenuState` the app creates once; Postino's branch menu), `WorkspaceSwitcher`
  (the popover of a title bar button with a fixed filter, where what is open lives, groups of recent
  folders and files with an X to forget each, and footer actions, driven by a
  `WorkspaceSwitcherState`; ted's switcher), `SectionLabel`, the Settings
  dialog pieces (`settings_dialog`, `SettingsLayout` with its `SettingsCategory` list,
  `LabeledRow`, `SectionHeading`, `settings_section`, `FontPreview` with the app's sample lines), `UnderlineTabs`, `DocumentTabs`,
  `KeyValueTable`, `EditableTable`, `DataTable` (with sortable headers and a totals row), `VirtualDataTable` (the same
  table over a virtualized body, for lists of any length), `TimeSeriesChart` (several series over
  one x axis, with hover tooltip, range selection, axis titles and point labels), `Chip`, rich popup menu rows
  (`menu_choice_item`, `menu_described_item`, `menu_toggle_item`, `menu_shortcut_item`),
  the standard context menu of document tabs (`tab_close_items` with `CloseScope` and
  `close_targets`, `path_items`, `open_unsaved_dialog`),
  the right-click menus (`MenuEntries`, below), `EmptyState`, `TreeRow` (with optional
  indent guides and a label color for a file tree), `switch_halo`, `checkbox_halo`,
  `radio_halo`, `labelled_checkbox`, `labelled_radio` and the keyboard shortcuts cheat sheet
  (`open_shortcuts_dialog`, with the app's own `ShortcutGroup` list).
- **Command palette** (`components::command_palette`): `CommandPalette` opens the `Ctrl K`
  palette at the top of the window, with its search field and the navigate, open and close hints
  (or, with `hints_with`, the keys and the note of each mode, as `PaletteHints`), and calls the app's render with its `PaletteHandles`; the app ranks its rows with
  `command_palette::fuzzy` (`rank_paths` for thousands of files with no allocation per path,
  `rank_labels` for the actions, on one scale) and builds its groups on `palette_list`, drawing
  each row with `palette_row`, `icon_leading` and `highlighted`.
- **Strings**: the components' own labels (Close, Cancel, Light, ...) are in
  `crates/telaio-ui/locales/telaio.yml`, in English, Spanish, Galician and Italian. They follow the
  locale the app sets with `rust_i18n::set_locale`.
- `telaio_ui::VERSION` and `telaio_ui::REPOSITORY`, for the app's About screen.

**Right-click menus.** Every menu is gpui-component's `PopupMenu` with telaio's style, on every
platform, and the app fills it in code with `MenuEntries`: items with an action (its shortcut
shows) or a handler, maybe with an icon, separators and submenus. An entry that never applies in a place is left out;
one that depends on the moment is disabled. Separators at the start, at the end or next to another
one are dropped.

```rust
div().context_menu(move |menu, window, cx| {
    MenuEntries::new()
        .action(t!("app.rename"), Box::new(Rename))
        .separator()
        .submenu(t!("app.color"), MenuEntries::new().handler("Blue", |_, _| {}))
        .render(menu, window, cx)
})
```

Text gets the standard entries from `edit_entries` (Undo, Redo, Cut, Copy, Paste, Select all;
Copy and Select all when read only). gpui-kit's `Input`, `Textarea` and `Editor` only take a
`NativeMenu`, which macOS and Windows draw themselves, so a field opens telaio's menu from a box
around it, `edit_menu_area`, and the field itself gets `no_input_menu()`:

```rust
edit_menu_area(&state)
    .flex_1()
    .child(Input::new(&state).context_menu(no_input_menu()))
```

`edit_menu_area_with(&state, |entries, edit, window, cx| ...)` adds the place's own entries.
For any other box, `MenuArea::new(id, builder)` is `context_menu` with the menu always in the
interface's font: gpui-component draws a context menu inside its element, so in a monospace cell
it would inherit the monospace font.
`text_field`, `TextArea`, `CodeEditor` and `EditableTable` already do it. A field inside a popover,
such as the searchable menu's search box, gets only `no_input_menu()`: a menu would take the
focus from the popover and close it.

Domain widgets stay in each app (Postino's method badge and URL bar, Nastro's skins, Vano's
treemap), and so do domain colors, as an extension trait on `Palette`.

At startup, after `gpui_kit::init` and before opening a window:

```rust
let family = telaio_ui::ThemeFamily::new("Postino"); // .tokens(..), .syntax(..), .fonts(..)
telaio_ui::install(cx, &family);
```

and in the window, `telaio_ui::ThemeChoice::System.apply(Some(window), cx)`. After a settings
change, `telaio_ui::apply(cx, &family)` followed by the same `ThemeChoice::apply`.

## telaio-app

The application shell every app shares, as small independent pieces (nothing in it owns `main`).
Everything takes an `AppIdentity`, a `const` with the display name, the lowercase name used in
folders and file names, the app id, the version, the environment variable prefix and the
repository URL.

- `logging`: the file logger behind `log` (per OS folder, 5 MB rotation, 10 files, a panic hook),
  `LogLevel`, the `<PREFIX>_LOG` override, and third party crates capped at Warn. The app's crates
  (target prefix = the identity's lowercase name), `gpui*` and `telaio*` log at the full level.
- `cli`: the `<App> X.Y.Z` version line, the help header and footer, the exit codes and
  `detach_from_console`: on Windows the apps are console subsystem binaries (shells wait for
  them, pipes and exit codes work) with `consoleAllocationPolicy` `detached` in their manifest,
  and the window relaunches itself detached from the terminal. Parsing stays in each app, which
  adds its own commands.
- `language`: `Language` (en, es, gl, it), `LanguageChoice` (auto or one of them), OS language
  detection with `sys-locale`, `resolve` and `apply`. The app's translations stay in the app.
- `number`: integers and decimals written with ICU's separators for the active language.
- `paths`: `config_dir`, the OS config folder of the app.
- `memory`: `give_back_large_blocks`, for an app that reads files of many megabytes. Called first
  thing in `main`, it makes glibc give the blocks of 256 KB or more back to the system when they are
  freed, instead of keeping those of up to 32 MB. Ollada went from about 350 MB to 39 MB of anonymous
  memory after passing eight photos of 24 MP. It does not lower the peak while reading, and other
  systems do nothing.
- `window`: `application` (with `AllAssets`), `init`, `options` (client decorations on Linux, the
  app id, a size capped to the display) and `follow_system_appearance`.
- `about`: `header`, the top of an About pane (logo, name, version, platform, telaio version,
  release notes and GitHub buttons). `header_with_logo` draws the app's icon, and
  `header_with_notes` lets the release notes button open the app's What's new tab.
- `whats_new`: the What's new tab. `opens_at_startup` and `records` decide when it opens by itself
  (once after an update to a stable version, never on a first install), `link_issues` turns
  `#123` into links, and `WhatsNewView` renders the notes the app embeds from
  `release-notes/X.Y.Z.md` with its `build.rs`, emitting `WhatsNewEvent::ShowAfterUpdate`.
- `program_icons` (feature `program-icons`): the icon of a running program. `ProgramIcons::load`
  reads the installed applications of Linux (desktop entries and the icon theme of the desktop), and
  `find` gives the icon of a `Program`, already drawn at the size asked for; on Windows it reads the
  one inside the `.exe`. It blocks: run it in the background. A program without an icon gives
  `None`, and the app chooses what goes in its place.
- `shell_window` (feature `shell-window`, only on Windows): for a file manager. `answer` registers a
  hidden window for a folder in `IShellWindows` during some seconds, and gives each file that
  another application shows with "Show in folder". It blocks: run it on a thread of its own.
- `plural!`: the text of a `<key>.one` / `<key>.other` pair for a count, read from the calling
  crate's own translations, with the count written as the language writes numbers.
- `features`: built-in features that can be turned off. The app's enum implements `Feature` (key,
  default, name, description, cost, icon) and `FeatureRegistry` (its `FeatureHooks`: enable,
  disable, reconfigure, folder opened, file saved); `Features` holds the switches of the
  `[features.<key>]` tables the app reads and writes; `toggle`, `apply_changes`, `folder_opened`
  and `file_saved` run the hooks; `features_page` and `feature_card` draw the Features page of
  Settings.

```rust
const IDENTITY: telaio_app::AppIdentity = telaio_app::AppIdentity {
    name: "Postino",
    slug: "postino",
    app_id: "codes.tanis.postino",
    version: env!("CARGO_PKG_VERSION"),
    env_prefix: "POSTINO",
    repository: "https://github.com/tanisperez/postino",
};

let env_level = std::env::var(telaio_app::logging::env_var(&IDENTITY)).ok();
let level = telaio_app::logging::startup_level(settings.log_level, env_level.as_deref());
telaio_app::logging::init(&IDENTITY, level.to_filter());
```

## telaio-update

The in-app updater (no `gpui`, plain blocking logic, run it on a background executor). It reads
`latest.json` from `https://github.com/<owner>/<repo>/releases/latest/download/`, compares the
version with `semver`, downloads the asset and verifies its SHA-256, trusting the OS certificate
store. On macOS it unpacks the `.app.tar.gz` next to the bundle and swaps it after the app quits;
on Windows it runs the Inno Setup installer silently. A Windows copy without `unins000.exe` next
to the exe is portable and only gets a link to the release page. On Linux x86_64, a copy the
app's install script installed in a prefix the user can write (`<prefix>/bin/<app>` with
`<prefix>/share/<app>/installed-files`, see `install::linux_script_prefix`) downloads the release
tarball and installs it by running the `install.sh` the tarball ships in its top folder, as
`bash install.sh --tarball <file> --prefix <prefix>`, then restarts. Any other Linux copy only
announces the new version (`flow::announces_only`): the tarball unpacked by hand, an AppImage, or
a script install under a prefix that needs root. A package managed copy shows nothing
(`flow::is_package_managed` is `true` under `/usr`, `/bin`, `/app`, `/snap` or in a Flatpak or
Snap sandbox, where the package manager owns updates). The manifest needs a `linux-x86_64` entry,
the tarball, for either. Everything app
specific is an `UpdaterConfig`, and the `flow` module has the decisions an app would otherwise copy (the build
gate, `UpdateState`, `check_and_download`, `start_install`, `keep_latest` and `latest_ready` for a
copy left open across two releases, `UpdateEnv` and `ManualUpdate`).

The window side is telaio-app's `update` module, behind its `update` feature so an app that does
not update itself does not build an HTTP client: `Updater`, an entity built from an
`UpdaterSetup` const (the config, the `<APP>_UPDATER` build flag and the install command) that
runs the automatic checks (10 s after startup, then daily while nothing is found), the manual
check with its notifications, the restart confirmation and the install; and `status_item`, the
status bar's "ready, restart" or "available" item. The app keeps the setting and the Settings
rows, and observes the entity to repaint.

```rust
use telaio_update::{Platform, UpdaterConfig, flow};

const UPDATER: UpdaterConfig = UpdaterConfig {
    owner: "tanisperez",
    repo: "postino",
    app_name: "Postino",
    dir_name: "postino", // its folders: share/postino, the download cache
    url_env: "POSTINO_UPDATE_URL", // overrides the manifest URL, to test between pre-releases
    version: env!("CARGO_PKG_VERSION"),
};

// The feature exists only in builds made with POSTINO_UPDATER=github.
if flow::updater_enabled(option_env!("POSTINO_UPDATER")) {
    // On a background executor, 10 s after startup (`flow::STARTUP_DELAY`):
    let platform = Platform::current().expect("checked by updater_enabled");
    let outcome = flow::check_and_download(&UPDATER, platform, false); // false: not portable
}
```

## telaio-editor

The text editor of ted, moved here for Postino (Postino #258). It never uses gpui-kit's
`InputState`: `telaio-text` keeps the text in a rope with its undo history, and the editor's own
gpui element lays out and paints only the visible lines, so a 100 MB log costs about its size in
memory and scrolls as fast as a small file. Highlighting runs off the main thread, one
tree-sitter parse at a time, and only the visible range is queried per frame; documents above
`DEFAULT_HIGHLIGHT_MAX_BYTES` (4 MB) show as plain text, since a full parse of a 15 MB JSON
peaked at 473 MB. `telaio_text::load_file` reads a file into a buffer in one read, telling
binary files, UTF-8 with a BOM and text that is not valid UTF-8 (shown read only) apart.

```rust
// At startup, after gpui_kit::init:
telaio_editor::init(cx); // the key bindings of the editor, its find bar and Go to line

let body = cx.new(|cx| {
    let mut view = EditorView::new(EditorState::with_text(&text, Language::Json), cx);
    // The user's settings (the global), without the minimap.
    view.adjust_display(|display| EditorDisplay { minimap: false, ..display }, cx);
    view.set_context_menu(|entries, edit, _, _| {
        entries.section(MenuEntries::new().action(t!("app.format"), Box::new(Format)))
    });
    view
});
// Later: body.update(cx, |view, cx| view.set_text(&new_text, cx)), view.text(), set_read_only.
```

- **Extras per editor**: `EditorDisplay` turns the line numbers, the current line, the minimap,
  soft wrap by default, folding, the find bar and Go to line on or off, and marks the occurrences
  of the selected word in an `OccurrenceColor` (`EditorView::occurrence_count` gives their count),
  and sets the height of a line (`LineHeight`: compact, normal or relaxed). The app sets the default
  of every editor with `cx.set_global`; one editor changes a few fields of it with
  `adjust_display`, which follows later changes of the global, or takes a fixed display of its own
  with `set_display`.
- **Vim**: `EditorDisplay::vim` gives the editor Vim key bindings (normal, insert, visual and
  visual line modes, motions, operators, text objects, registers, `.` and the `:` command line,
  see `state::vim`). The app shows `EditorView::vim_status` (the mode and the keys typed so far)
  when `EditorEvent::VimChanged` arrives, and carries out `EditorEvent::VimCommand` (`:w`, `:q`).
- **Menu**: `set_context_menu` gets the standard entries and the editor's `EditState` and returns
  the whole menu; `line_entries` adds Duplicate line and Delete line.
- **Gutter icons**: `set_gutter_icons_column` keeps a column at the left of the gutter (without
  it, there is one only while there are icons) and `set_gutter_icons` puts an arrow down (implemented below) or up (implements one above), a play
  button (the line runs something) or a stop one on lines, with a tooltip. They follow the edits,
  `gutter_icons` says where they are now, `replace_gutter_icons` changes only the ones of some
  kinds, and a click sends `EditorEvent::GutterIcon`.
- **Gutter marks**: `EditorState::git_marks` takes the marks (added, modified, deleted lines) the
  app computes, from git or anything else.
- **Languages**: `telaio-syntax` has every grammar but JSON behind a Cargo feature of its name
  (`rust`, `javascript`, `typescript`, `html` for HTML, `xml` for XML (with only `html`, XML uses the HTML grammar), `markdown`, `bash`, `python`,
  ...), so an app builds only the grammars it highlights; `all-languages` turns them all on and
  `markdown-preview` adds the Markdown preview parser. A language whose grammar is off shows as
  plain text. `Language::add` adds one while the app runs: its names, comment and extensions, the
  grammar of a built-in language, and an `Analyzer` that gives colors over it and links for go to
  definition. It reads the whole text on the thread of the parse. It can also give the errors and
  warnings of the text, which the editor underlines, complete it, and explain what is under the
  pointer. The editor asks in the background and drops an answer that comes late.
- **Strings**: `crates/telaio-editor/locales/telaio_editor.yml` (keys `telaio_editor.*`).

## telaio-diff

The side by side comparer of ted's diff tab (ted #144), in the style of IntelliJ's. The left side
is read only, the right one can be edited, and both are telaio editors, so they paint only their
visible lines. The blocks are computed in memory with `similar` on the background executor after
every edit, so they follow every keystroke. Between the sides a strip joins each block's lines
with a band and a `»` that puts the block of the right side back as on the left, as one edit that
can be undone. The strip can be dragged to share the width (a double click halves it again), and a
column of marks at the right shows every block of the file.

```rust
let compare = cx.new(|cx| {
    CompareView::new(index_text, Some(WorkSide { buffer, bom, read_only, path, modified }),
        language, max_bytes, labels, EditorView::new, cx)
});
cx.subscribe(&compare, |this, compare, event: &CompareEvent, cx| match event {
    CompareEvent::Reverted { clean: true } => { /* save compare.read(cx).right() */ }
    _ => {}
}).detach();
// Later: compare.update(cx, |view, cx| view.refresh(new_base, new_work, cx)), set_current.
```

It reads no file and runs no git: the app gives both texts, every label (`CompareLabels`) and how
to build an editor (its menu and display), and saves the right side itself.

## telaio-git-ui

The Git integration of ted, moved here so every app gets the same one (telaio #77, #79). It builds
on `telaio-git`, which runs git, and holds what the apps showed on top of it. The plain state,
tested without a window:

- `state`: git's availability, the repository of the open folder with its status, the rows of the
  commit panel (`change_rows`, a tree or a flat list), the explorer's status letters and the
  counts of the next commit.
- `selection`: what the next commit takes, as in IntelliJ: a check per file and per block of
  changes, kept apart from the git index. The app commits it with `Repo::commit_selection`.
- `sync`: the command in flight, the last failure with git's output and its message, and when to
  commit or fetch.
- `branches`: the branch menu's groups (Recent, Local, one per remote) and relative times.
- `gutter`: the editor's change marks from a file's diff.

```rust
let rows = change_rows(&status, repo.prefix(), &collapsed, flat, &selection);
let counts = commit_counts(&status, repo.prefix(), &selection);
let ready = can_commit(message, counts, amend, running);
```

On top of it, the gpui side:

- `GitModel`: one entity per window with the state above, the commit message and every git
  command (status, the `.git` watcher, commit, push, pull, fetch, checkout with an automatic
  stash, branches, discard, init), each on the background executor, one write at a time. It tells
  the app what changed with `GitEvent`s (status, explorer marks, ignored folders, branches, `HEAD`
  moved, files written, selection).
- `GitPanel`: the commit panel (the tree of changes with their checks, the toolbar, the empty
  states and the commit box) over a `GitModel`. A checked secret file (`GitConfig::secret_suffixes`)
  shows a banner with Uncheck and Add to .gitignore and blocks the commit.
- `DiffView`: the comparer of a changed file or of a commit's file, in one column or side by side
  (telaio-diff), or in the app's own mode for the files that have one (`GitHost::custom_diff_mode`
  and `custom_diff_view`, Postino's Request view), with a check per block for the next commit, `F7`/`Shift+F7` through the changes
  and on to the next file, and `F4` to open the file.
- `BranchMenu`: the status bar's branch menu (telaio's searchable menu): Pull, Push, Fetch, New
  branch and History, the branches by group with a submenu each, and "Create branch" from the
  search text. The app renders its `menu()` with its own trigger and passes its shortcuts.
- `GitSettings`: the Git page of the Settings modal (the executable and what was detected, the
  automatic fetch, the pull strategy, the confirmations before pushing and discarding, what
  Ctrl+Enter does, the block on secret files for an app that has them, the commit author). It
  edits the model's `GitConfig` and reports `GitSettingsEvent::Changed` for the app to save and
  `Detect` to detect git again; the app adds its own sections after `GitSettings::sections`.
- `HistoryView`: the log with its graph, a search, a commit's message, its files and their diff;
  its panes and columns are a `HistoryLayout` the app keeps.

What only the app knows (its tabs, its Settings, its editors with their menu, saving a file, its
file and folder icons, where the history's layout is kept) the views ask the app's `GitHost`.

```rust
let git = cx.new(|cx| GitModel::new(config, window, cx));
cx.subscribe_in(&git, window, |app, _, event, window, cx| app.git_event(*event, window, cx))
    .detach();
let panel = cx.new(|cx| GitPanel::new(git.clone(), Rc::new(MyHost(cx.weak_entity())), cx));
git.update(cx, |git, cx| git.detect(cx));
```

The app gives the model its folder (`set_folder`) and its settings (`GitConfig`: the executable,
the automatic fetch, the pull strategy, the confirmations, the stash prefix, the secret files),
and calls `telaio_git_ui::bind_keys`
once at startup for the commit message's `Ctrl+Enter` and the comparer's keys. Strings: `crates/telaio-git-ui/locales/telaio_git_ui.yml` (keys `telaio_git_ui.*`).

## telaio-git

The git client extracted from Postino (no `gpui`, plain blocking logic, run it on a background
executor). Git always runs as a child process, never as a library, with a fixed environment:
English messages, no terminal prompts, no optional locks and unquoted paths. Paths in the results
are relative to the repository root and use `/` on every platform. Only the logic is shared: each
app keeps its own Git views.

```rust
use telaio_git::{Executable, detect};

// On a background executor:
let git = detect(&Executable::Auto)?; // the git on the PATH, at least `MIN_VERSION`
if let Some(repo) = git.discover(&folder)? {
    let status = repo.status()?; // branch, ahead and behind, and one entry per changed file
}
```

On Windows it also runs the git of a WSL distribution, through `wsl.exe`, so a project kept in
WSL is read by its own Linux git (fast, with the Linux configuration and SSH keys) and Git for
Windows is not needed. Pass the folder the app opened to `detect_for`:

```rust
use telaio_git::{Executable, detect_for};

// `folder` is `\\wsl.localhost\Ubuntu-24.04\home\me\repo`: the git of Ubuntu-24.04.
let git = detect_for(&Executable::Auto, Some(&folder))?;
assert_eq!(git.wsl_distro(), Some("Ubuntu-24.04"));
```

A path inside WSL given as the executable (`\\wsl.localhost\Ubuntu-24.04\usr\bin\git`) works
too. `Repo::root()` stays the Windows path, so the app reads files as usual. A git found for one
distribution is tied to it: detect again when the folder moves to another one (compare
`git.wsl_distro()` with `wsl_location(&folder)`).

Starting `wsl.exe` costs far more than a git command, so the commands do not start one each: they
go to a long-lived `wsl.exe` running a small shell loop in the distribution, one per command
running at the same time, and only the first command pays the start. Setting
`TELAIO_GIT_WSL_SESSION=0` goes back to one `wsl.exe` per command, to compare or as a fallback.

To read the files of a repository without keeping it, `git.clone_shallow(url, branch, &dir)`
clones only the last commit of one branch (`None`: the default branch) into a new folder.

Nothing app specific is kept: the automatic stash of "stash and check out" takes the app's prefix
(`auto_stash_message("postino-auto:", branch)`), and rules such as Postino's secret files stay in
the app.

## Gallery

```sh
make gallery
```

Opens every component in every state, with a switcher for the theme mode, the sample palettes
(Postino and Vano's three accents), the language and the font size. The components are grouped in tabs (Actions, Inputs, Navigation,
Data, Editors, Charts, Feedback, Surfaces), each one scrolling on its own.

Optional environment variables set the startup state, for scripted screenshots (each is ignored
when unset or invalid):

- `TELAIO_THEME=system|light|dark`
- `TELAIO_PALETTE=blue_moon|indigo|graphite`
- `TELAIO_LANG=en|es|gl|it`
- `TELAIO_TAB=actions|inputs|navigation|data|editors|charts|feedback|surfaces`

## Using it from an app

Depend on a tag, never on a branch or a path. Cargo takes several packages from one git
repository, all at the same tag:

```toml
[workspace.dependencies]
telaio-ui = { git = "https://github.com/tanisperez/telaio", tag = "v0.38.0" }
telaio-app = { git = "https://github.com/tanisperez/telaio", tag = "v0.38.0" }
telaio-update = { git = "https://github.com/tanisperez/telaio", tag = "v0.38.0" }
telaio-git = { git = "https://github.com/tanisperez/telaio", tag = "v0.38.0" }
telaio-editor = { git = "https://github.com/tanisperez/telaio", tag = "v0.38.0" }
telaio-diff = { git = "https://github.com/tanisperez/telaio", tag = "v0.38.0" }
telaio-git-ui = { git = "https://github.com/tanisperez/telaio", tag = "v0.38.0" }
telaio-syntax = { git = "https://github.com/tanisperez/telaio", tag = "v0.38.0", features = ["javascript"] }
```

telaio pins `gpui-kit` to the exact version the apps use, and its other dependencies use the same
version requirements as the apps. In every app, `cargo tree -d --depth 0 | grep gpui` must stay
empty.

## Changing telaio and an app together

Point the app at the local checkout with a `[patch]` section in the app's root `Cargo.toml`, so
each iteration needs no tag:

```toml
[patch."https://github.com/tanisperez/telaio"]
telaio-ui = { path = "../telaio/crates/telaio-ui" }
telaio-app = { path = "../telaio/crates/telaio-app" }
telaio-update = { path = "../telaio/crates/telaio-update" }
telaio-git = { path = "../telaio/crates/telaio-git" }
telaio-editor = { path = "../telaio/crates/telaio-editor" }
telaio-diff = { path = "../telaio/crates/telaio-diff" }
telaio-git-ui = { path = "../telaio/crates/telaio-git-ui" }
telaio-syntax = { path = "../telaio/crates/telaio-syntax" }
telaio-text = { path = "../telaio/crates/telaio-text" }
```

Never commit that section: it breaks CI and every other checkout. When the change is ready,
release telaio and bump the tag in the app.

## Releasing

The work of a version is tracked by its GitHub milestone (`gh issue list --milestone X.Y.Z`).

1. Every issue of the milestone closed; update `version` in `[workspace.package]` of `Cargo.toml`
   (it is `telaio_ui::VERSION`, which the apps show in their About screen) and run
   `make format lint test`.
2. Commit, tag `vX.Y.Z` and push the tag. CI runs fmt, clippy, the tests and the duplicate gpui
   check on it.
3. Create the GitHub release with English notes: what changes, which milestone issues went in,
   and every breaking change of the public API.
4. Each app bumps its `tag = "vX.Y.Z"` when it chooses.

Upgrading `gpui-kit` is always a new telaio release, and every app upgrades both together.

## License

Apache-2.0, see `LICENSE` and `NOTICE`.
