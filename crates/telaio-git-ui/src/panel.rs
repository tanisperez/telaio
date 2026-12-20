//! The Git panel, shown in place of the explorer, as IntelliJ's Commit window: the folder's
//! changed files as a tree with checkboxes that choose what the next commit takes (not the git
//! index, see [`crate::selection`]), the commit box, and the empty states (git missing, not a
//! repository, no changes). The rows come from [`crate::state::change_rows`], rebuilt by
//! [`GitModel::rebuild_rows`] when the status changes, never in render. They are a
//! `uniform_list`, so thousands of untracked files cost only the rows on screen. What only the
//! app knows (its tabs, its Settings, its file icons) it asks the [`GitHost`].

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use telaio_ui::components::{
    CheckState, EmptyState, GhostButton, IconButton, PrimaryButton, SecondaryButton, SectionLabel,
    TextArea, TreeRow, TriCheckbox,
};

use telaio_editor::{EditorState, EditorView};
use telaio_ui::components::scrollbar::list_overlay;
use telaio_ui::metrics::SCROLLBAR_GUTTER;
use telaio_ui::{Palette, PaletteExt};

use crate::CommitFromMessage;
use crate::locale::plural;
use crate::model::GitModel;
use crate::state::{ChangeGroup, ChangeRow, ChangeRowKind, Check, GitAvailability, RepoState};
use crate::sync::{can_commit, can_write_message};

/// Where git can be downloaded, linked from the panel when it is missing and from the apps'
/// Settings.
pub const INSTALL_GIT_URL: &str = "https://git-scm.com/downloads";

/// The height of the panel's header, the explorer's in the apps.
pub const HEADER_HEIGHT: f32 = 36.0;
/// The padding at the left of the rows.
const LIST_PADDING: f32 = 6.0;
/// The header's buttons and their icons.
const HEADER_BUTTON_SIZE: f32 = 26.0;
const HEADER_ICON_SIZE: f32 = 15.0;
/// The icons of the folders and files of the rows.
pub const ICON_SIZE: f32 = 18.0;

/// Least width of a commit button, enough for the longest "Commit and push…" label: below twice
/// this, the two buttons wrap onto their own rows (Postino #238).
const COMMIT_BUTTON_MIN_WIDTH: f32 = 140.0;

/// The app's own mode of the comparer for some files, next to One column and Side by side: its
/// button's icon and tooltip (telaio #89).
#[derive(Debug, Clone)]
pub struct CustomDiffMode {
    pub icon: IconName,
    pub label: SharedString,
}

/// What only the app knows, asked by the Git views: its tabs and its Settings.
pub trait GitHost {
    /// Shows the diff of a changed file (`repo_path` in the repository, `path` in the folder) in
    /// the diff tab.
    fn open_diff(
        &self,
        repo_path: String,
        path: String,
        letter: char,
        window: &mut Window,
        cx: &mut App,
    );

    /// Shows the history tab.
    fn open_history(&self, window: &mut Window, cx: &mut App);

    /// Shows the change of `repo_path` in commit `oid` in the diff tab, from the history.
    fn open_commit_diff(
        &self,
        oid: String,
        repo_path: String,
        letter: char,
        window: &mut Window,
        cx: &mut App,
    );

    /// Shows the diff of the changed file before or after `repo_path` (`F7` past the last change).
    fn open_neighbour_diff(
        &self,
        repo_path: &str,
        forward: bool,
        window: &mut Window,
        cx: &mut App,
    );

    /// Opens `path` (in the folder) in the editor, at `line` (0 based) when given.
    fn open_file_at(&self, path: &str, line: Option<usize>, window: &mut Window, cx: &mut App);

    /// The comparer was switched to two sides or one column: the app keeps it in its settings and
    /// gives the model the new [`GitConfig`](crate::GitConfig).
    fn set_diff_side_by_side(&self, on: bool, window: &mut Window, cx: &mut App);

    /// Saves the file of `editor`, the comparer's right side, after a block was reverted.
    fn save_editor(&self, editor: Entity<EditorView>, window: &mut Window, cx: &mut App);

    /// Builds one of the comparer's editors, with the app's menu and display settings. A plain
    /// editor by default.
    fn new_editor(&self, state: EditorState, cx: &mut Context<EditorView>) -> EditorView {
        EditorView::new(state, cx)
    }

    /// The history's panes or columns were resized: the app keeps `layout` for the next history
    /// tab. Nothing by default.
    fn history_layout_changed(&self, layout: crate::HistoryLayout, cx: &mut App) {
        let _ = (layout, cx);
    }

    /// The app's own mode of the comparer for the change of `repo_path` (Postino's Request view
    /// of a `.postino` file), `None` for a file without one. None by default.
    fn custom_diff_mode(&self, repo_path: &str) -> Option<CustomDiffMode> {
        let _ = repo_path;
        None
    }

    /// The view of that mode for the change of `repo_path` in `commit`, or between `HEAD` and the
    /// work tree when `None`. Asked when the mode shows and again after every read of the file:
    /// the app may give the same view, brought up to date, or a new one.
    fn custom_diff_view(
        &self,
        repo: &telaio_git::Repo,
        repo_path: &str,
        commit: Option<&str>,
        cx: &mut App,
    ) -> Option<AnyView> {
        let _ = (repo, repo_path, commit, cx);
        None
    }

    /// The comparer was switched to the app's own mode, or away from it: the app keeps it in its
    /// settings and gives the model the new [`GitConfig`](crate::GitConfig). Nothing by default.
    fn set_diff_custom_view(&self, on: bool, window: &mut Window, cx: &mut App) {
        let _ = (on, window, cx);
    }

    /// Opens Settings on its Git category.
    fn open_settings(&self, window: &mut Window, cx: &mut App);

    /// The label of the button that fixes the files with a secret written in them
    /// ([`crate::GitConfig::written_secret`]), such as Postino's "Move to variables". `None`, the
    /// default: no button.
    fn fix_written_secrets_label(&self) -> Option<SharedString> {
        None
    }

    /// Fixes the files `paths` (repository relative) with a secret written in them, the button
    /// of [`Self::fix_written_secrets_label`].
    fn fix_written_secrets(&self, paths: Vec<String>, window: &mut Window, cx: &mut App) {
        let _ = (paths, window, cx);
    }

    /// The file of the active tab when it is a diff of the work tree, by its path in the
    /// repository: the panel marks its row.
    fn active_diff_path(&self, cx: &App) -> Option<String>;

    /// The icon of the file at `path` (relative to the open folder, `/` separated), [`ICON_SIZE`]
    /// high: an app may show something else there (Postino, a request's method). A plain file
    /// icon by default.
    fn file_icon(&self, path: &str, cx: &App) -> AnyElement {
        let _ = path;
        Icon::new(IconName::File)
            .size(px(ICON_SIZE))
            .text_color(cx.palette().fg_muted)
            .into_any_element()
    }

    /// The icon of a folder, `open` or closed, [`ICON_SIZE`] square. A folder icon in the
    /// accent's text color by default.
    fn folder_icon(&self, open: bool, cx: &App) -> AnyElement {
        Icon::new(if open {
            IconName::FolderOpen
        } else {
            IconName::FolderClosed
        })
        .size(px(ICON_SIZE))
        .text_color(cx.palette().accent_text)
        .into_any_element()
    }
}

/// The Git panel: the changed files with their checks, the toolbar, the empty states and the
/// commit box, over a [`GitModel`].
pub struct GitPanel {
    git: Entity<GitModel>,
    host: Rc<dyn GitHost>,
    scroll: UniformListScrollHandle,
}

impl GitPanel {
    pub fn new(git: Entity<GitModel>, host: Rc<dyn GitHost>, cx: &mut Context<Self>) -> Self {
        cx.observe(&git, |_, _, cx| cx.notify()).detach();
        Self {
            git,
            host,
            scroll: UniformListScrollHandle::new(),
        }
    }

    /// Brings the row at `index` into sight.
    pub fn scroll_to(&self, index: usize) {
        self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
    }

    /// The header's buttons: refresh, discard every change, list or tree, and the history.
    fn render_git_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let (rows, flat) = {
            let git = &self.git.read(cx).state;
            (git.rows.clone(), git.flat)
        };
        let all_paths: Vec<String> = rows
            .iter()
            .filter(|row| matches!(row.kind, ChangeRowKind::Group(_)))
            .flat_map(|row| row.repo_paths.iter().cloned())
            .collect();
        // The toolbar's diff opens the first changed file.
        let first_file = rows.iter().find_map(|row| match row.kind {
            ChangeRowKind::File { letter, .. } => {
                Some((row.repo_paths.first()?.clone(), row.path.clone(), letter))
            }
            _ => None,
        });
        let (grouping_icon, grouping_tooltip) = if flat {
            (
                IconName::ListTree,
                t!("telaio_git_ui.panel.group_by_folder"),
            )
        } else {
            (IconName::List, t!("telaio_git_ui.panel.show_as_list"))
        };
        h_flex()
            .gap(px(2.0))
            .child(
                IconButton::new("git-refresh", IconName::RefreshCw)
                    .icon_size(HEADER_ICON_SIZE)
                    .box_size(HEADER_BUTTON_SIZE)
                    .tooltip(t!("telaio_git_ui.panel.refresh"))
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.git.update(cx, |git, cx| git.refresh_status(cx))
                    })),
            )
            .child(
                IconButton::new("git-discard-all", IconName::Undo2)
                    .icon_size(HEADER_ICON_SIZE)
                    .box_size(HEADER_BUTTON_SIZE)
                    .tooltip(t!("telaio_git_ui.panel.discard_all"))
                    .disabled(all_paths.is_empty())
                    .on_click(cx.listener(move |view, _, window, cx| {
                        let label = t!("telaio_git_ui.panel.all_changes").into_owned();
                        let paths = all_paths.clone();
                        view.git
                            .update(cx, |git, cx| git.discard_paths(label, paths, window, cx));
                    })),
            )
            .child(
                IconButton::new("git-show-diff", IconName::GitCompare)
                    .icon_size(HEADER_ICON_SIZE)
                    .box_size(HEADER_BUTTON_SIZE)
                    .tooltip(t!("telaio_git_ui.panel.show_diff"))
                    .disabled(first_file.is_none())
                    .on_click(cx.listener(move |view, _, window, cx| {
                        if let Some((repo_path, path, letter)) = first_file.clone() {
                            view.host.open_diff(repo_path, path, letter, window, cx);
                        }
                    })),
            )
            .child(
                IconButton::new("git-history", IconName::GitGraph)
                    .icon_size(HEADER_ICON_SIZE)
                    .box_size(HEADER_BUTTON_SIZE)
                    .tooltip(t!("telaio_git_ui.panel.history"))
                    .on_click(
                        cx.listener(|view, _, window, cx| view.host.open_history(window, cx)),
                    ),
            )
            .child(
                IconButton::new("git-grouping", grouping_icon)
                    .icon_size(HEADER_ICON_SIZE)
                    .box_size(HEADER_BUTTON_SIZE)
                    .tooltip(grouping_tooltip)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.git.update(cx, |git, cx| git.toggle_flat(cx))
                    })),
            )
            .child(
                IconButton::new("git-expand-all", IconName::ChevronsUpDown)
                    .icon_size(HEADER_ICON_SIZE)
                    .box_size(HEADER_BUTTON_SIZE)
                    .tooltip(t!("telaio_git_ui.panel.expand_all"))
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.git.update(cx, |git, cx| git.fold_all_rows(false, cx))
                    })),
            )
            .child(
                IconButton::new("git-collapse-all", IconName::ChevronsDownUp)
                    .icon_size(HEADER_ICON_SIZE)
                    .box_size(HEADER_BUTTON_SIZE)
                    .tooltip(t!("telaio_git_ui.panel.collapse_all"))
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.git.update(cx, |git, cx| git.fold_all_rows(true, cx))
                    })),
            )
            .into_any_element()
    }

    /// Renders the Git panel.
    fn render_git_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.palette();
        let header = h_flex()
            .h(px(HEADER_HEIGHT))
            .flex_none()
            .px_3()
            .items_center()
            .justify_between()
            .child(SectionLabel::new(t!("telaio_git_ui.panel.title")))
            .children(
                self.git
                    .read(cx)
                    .state
                    .repo()
                    .is_some()
                    .then(|| self.render_git_toolbar(cx)),
            );
        v_flex()
            .id("git-panel")
            .size_full()
            .bg(palette.surface)
            .child(header)
            .child(self.render_git_body(&palette, cx))
            .children(self.render_commit_box(&palette, cx))
            .into_any_element()
    }

    fn render_git_body(&self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        // Cheap clones (`Arc`s), so the model is not borrowed while the listeners are made.
        let (availability, repo, rows) = {
            let git = &self.git.read(cx).state;
            (git.availability.clone(), git.repo.clone(), git.rows.clone())
        };
        match &availability {
            GitAvailability::Detecting => return div().flex_1().into_any_element(),
            GitAvailability::Missing(_) => return render_git_missing(palette, cx),
            GitAvailability::Ready(_) => {}
        }
        match &repo {
            RepoState::Unknown | RepoState::Repo { status: None, .. } => {
                div().flex_1().into_any_element()
            }
            RepoState::NotARepo => panel_empty(
                EmptyState::new(t!("telaio_git_ui.empty.not_a_repo"))
                    .icon(Icon::new(IconName::GitBranch))
                    .description(t!("telaio_git_ui.empty.not_a_repo_text"))
                    .action(
                        PrimaryButton::new("git-init", t!("telaio_git_ui.empty.init"))
                            .icon(Icon::new(IconName::Plus))
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.git
                                    .update(cx, |git, cx| git.init_repository(window, cx))
                            })),
                    ),
            ),
            RepoState::Untrusted(directory) => panel_empty(
                EmptyState::new(t!("telaio_git_ui.empty.untrusted"))
                    .icon(Icon::new(IconName::ShieldAlert))
                    .description(t!(
                        "telaio_git_ui.empty.untrusted_text",
                        directory = directory.as_str()
                    ))
                    .action(
                        PrimaryButton::new("git-trust", t!("telaio_git_ui.empty.trust"))
                            .icon(Icon::new(IconName::ShieldCheck))
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.git.update(cx, |git, cx| git.trust_directory(cx))
                            })),
                    ),
            ),
            RepoState::Error(message) => panel_empty(
                EmptyState::new(t!("telaio_git_ui.empty.error"))
                    .icon(Icon::new(IconName::CircleAlert))
                    .description(message.clone()),
            ),
            RepoState::Repo {
                status: Some(status),
                ..
            } => {
                if rows.is_empty() {
                    let description = if status.ahead > 0 {
                        plural("telaio_git_ui.empty.ahead", status.ahead as usize)
                    } else {
                        t!("telaio_git_ui.empty.clean").into_owned()
                    };
                    return v_flex()
                        .flex_1()
                        .min_h_0()
                        .child(panel_empty(
                            EmptyState::new(t!("telaio_git_ui.empty.no_changes"))
                                .icon(Icon::new(IconName::CircleCheck))
                                .description(description),
                        ))
                        .into_any_element();
                }
                // The file of the active diff tab, marked as the active tab is (ted #194).
                let active = self.host.active_diff_path(cx);
                let rows = uniform_list(
                    "git-panel-rows",
                    rows.len(),
                    cx.processor(move |view, range: std::ops::Range<usize>, _window, cx| {
                        let palette = cx.palette();
                        let rows = view.git.read(cx).state.rows.clone();
                        let host = view.host.clone();
                        range
                            .filter_map(|index| rows.get(index).map(|row| (index, row)))
                            // In a block, which takes the list's width: a row alone would only
                            // be as wide as its content, with its status letter right after it.
                            .map(|(index, row)| {
                                div()
                                    .w_full()
                                    .child(render_change_row(
                                        index,
                                        row,
                                        active.as_deref(),
                                        &palette,
                                        host.as_ref(),
                                        cx,
                                    ))
                                    .into_any_element()
                            })
                            .collect()
                    }),
                )
                .track_scroll(&self.scroll)
                .size_full()
                .pl(px(LIST_PADDING))
                .pr(px(SCROLLBAR_GUTTER))
                .pb_2();
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(rows)
                            .child(list_overlay(&self.scroll, "git-panel-scrollbar", palette)),
                    )
                    .into_any_element()
            }
        }
    }
}

impl GitPanel {
    /// The commit box under the rows: the message, Amend, the summary line and the two commit
    /// buttons.
    fn render_commit_box(&self, palette: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let model = self.git.read(cx);
        let git = &model.state;
        git.status()?;
        let running = git.sync.running.is_some();
        let counts = git.commit.counts;
        let amend = git.commit.amend;
        let commit_input = model.commit_input.clone();
        let message = commit_input.read(cx).value();
        let blocked = model.secrets_block();
        let secrets = git.commit.secrets.clone();
        let written_block = model.written_secrets_block();
        let written = git.commit.written_secrets.clone();
        let enabled = can_commit(&message, counts, amend, running) && !blocked;

        let message_box = div()
            .key_context("CommitMessage")
            .on_action(cx.listener(|view, _: &CommitFromMessage, window, cx| {
                let push = view.git.read(cx).config().enter_pushes;
                view.git.update(cx, |git, cx| git.commit(push, window, cx));
            }))
            .child(TextArea::new(&commit_input).disabled(!can_write_message(counts, amend)));
        let amend_box = TriCheckbox::new(
            "git-amend",
            if amend {
                CheckState::Checked
            } else {
                CheckState::Unchecked
            },
        )
        .label(t!("telaio_git_ui.commit.amend"))
        .disabled(running)
        .on_click(cx.listener(|view, _, window, cx| {
            view.git.update(cx, |git, cx| git.toggle_amend(window, cx))
        }));
        // What goes in, as IntelliJ counts it: "1 modified, 1 new".
        let mut parts = Vec::new();
        if counts.modified > 0 {
            parts.push(plural("telaio_git_ui.commit.modified", counts.modified));
        }
        if counts.new > 0 {
            parts.push(plural("telaio_git_ui.commit.new", counts.new));
        }
        let summary = div()
            .text_size(px(12.0))
            .text_color(palette.fg_subtle)
            .child(parts.join(", "));
        let commit = PrimaryButton::new("git-commit", t!("telaio_git_ui.commit.commit"))
            .icon(Icon::new(IconName::GitCommitHorizontal))
            .full_width()
            .disabled(!enabled)
            .on_click(cx.listener(|view, _, window, cx| {
                view.git.update(cx, |git, cx| git.commit(false, window, cx))
            }));
        let commit_and_push = SecondaryButton::new(
            "git-commit-push",
            t!("telaio_git_ui.commit.commit_and_push"),
        )
        .icon(Icon::new(IconName::ArrowUp))
        .full_width()
        .disabled(!enabled)
        .on_click(cx.listener(|view, _, window, cx| {
            view.git.update(cx, |git, cx| git.commit(true, window, cx))
        }));
        Some(
            v_flex()
                .flex_none()
                .gap(px(8.0))
                .p(px(10.0))
                .border_t_1()
                .border_color(palette.border)
                .child(message_box)
                .when(blocked && !secrets.is_empty(), |column| {
                    column.child(render_secrets_banner(&self.git, secrets, palette))
                })
                .when(written_block, |column| {
                    column.child(render_written_secrets_banner(
                        &self.git,
                        &self.host,
                        written,
                        palette,
                        cx.theme().mono_font_family.clone(),
                    ))
                })
                .child(
                    h_flex()
                        .flex_wrap()
                        .items_center()
                        .gap_x(px(14.0))
                        .gap_y(px(4.0))
                        .text_size(px(12.0))
                        .text_color(palette.fg_muted)
                        .child(div().flex_1().child(amend_box))
                        .child(summary),
                )
                // The two buttons always have the same width: halves of the row when both labels
                // fit, one under the other at full width on a narrow panel, so no label is cut.
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap(px(6.0))
                        .child(commit_button_slot().child(commit))
                        .child(commit_button_slot().child(commit_and_push)),
                )
                .into_any_element(),
        )
    }
}

/// The checked files have a secret written in their text, so the commit stops until they are
/// fixed (the host's button), unchecked, or "Commit anyway" (Postino #324, design 2c).
fn render_written_secrets_banner(
    git: &Entity<GitModel>,
    host: &Rc<dyn GitHost>,
    paths: Vec<String>,
    palette: &Palette,
    mono: SharedString,
) -> AnyElement {
    let text = plural("telaio_git_ui.written_secrets.text", paths.len());
    let list = v_flex()
        .pl(px(22.0))
        .gap(px(2.0))
        .font_family(mono)
        .text_size(px(12.0))
        .text_color(palette.fg_muted)
        .children(
            paths
                .iter()
                .take(6)
                .map(|path| div().truncate().child(path.clone())),
        )
        .when(paths.len() > 6, |list| {
            list.child(t!(
                "telaio_git_ui.written_secrets.more",
                count = paths.len() - 6
            ))
        });
    let mut buttons = h_flex().flex_wrap().gap(px(8.0)).pl(px(22.0));
    if let Some(label) = host.fix_written_secrets_label() {
        let (host, paths) = (host.clone(), paths.clone());
        buttons = buttons.child(
            SecondaryButton::new("git-written-secrets-fix", label)
                .on_click(move |_, window, cx| host.fix_written_secrets(paths.clone(), window, cx)),
        );
    }
    let anyway = {
        let git = git.clone();
        GhostButton::new(
            "git-written-secrets-anyway",
            t!("telaio_git_ui.written_secrets.anyway"),
        )
        .on_click(move |_, _, cx| git.update(cx, |git, cx| git.commit_anyway(cx)))
    };
    v_flex()
        .p(px(10.0))
        .gap(px(8.0))
        .rounded(px(8.0))
        .bg(palette.warning.opacity(0.10))
        .border_1()
        .border_color(palette.warning.opacity(0.35))
        .child(
            h_flex()
                .items_start()
                .gap(px(8.0))
                .child(
                    Icon::new(IconName::TriangleAlert)
                        .small()
                        .text_color(palette.warning),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.5))
                        .text_color(palette.fg)
                        .child(text),
                ),
        )
        .child(list)
        .child(buttons.child(anyway))
        .into_any_element()
}

/// The checked files hold secrets, so the commit is blocked until they are unchecked or ignored
/// (Postino's design 6d).
fn render_secrets_banner(
    git: &Entity<GitModel>,
    secrets: Vec<String>,
    palette: &Palette,
) -> AnyElement {
    let names = secrets
        .iter()
        .map(|path| path.rsplit('/').next().unwrap_or(path))
        .collect::<Vec<_>>()
        .join(", ");
    let text = plural("telaio_git_ui.secrets.text", secrets.len()).replace("%{files}", &names);
    let uncheck = {
        let (git, paths) = (git.clone(), secrets.clone());
        SecondaryButton::new("git-secrets-uncheck", t!("telaio_git_ui.secrets.uncheck")).on_click(
            move |_, _, cx| {
                git.update(cx, |git, cx| git.set_commit_checks(&paths, false, cx));
            },
        )
    };
    let ignore = {
        let git = git.clone();
        GhostButton::new("git-secrets-ignore", t!("telaio_git_ui.secrets.ignore")).on_click(
            move |_, window, cx| {
                let paths = secrets.clone();
                git.update(cx, |git, cx| git.ignore_files(paths, window, cx));
            },
        )
    };
    v_flex()
        .p(px(10.0))
        .gap(px(8.0))
        .rounded(px(8.0))
        .bg(palette.danger.opacity(0.10))
        .border_1()
        .border_color(palette.danger.opacity(0.35))
        .child(
            h_flex()
                .items_start()
                .gap(px(8.0))
                .child(
                    Icon::new(IconName::ShieldAlert)
                        .small()
                        .text_color(palette.danger),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.5))
                        .text_color(palette.fg)
                        .child(text),
                ),
        )
        .child(
            h_flex()
                .flex_wrap()
                .gap(px(6.0))
                .child(uncheck)
                .child(ignore),
        )
        .into_any_element()
}

/// The box of one of the commit buttons: it grows from [`COMMIT_BUTTON_MIN_WIDTH`], so both
/// share a row equally or each fills its own.
fn commit_button_slot() -> Div {
    div()
        .flex_grow(1.0)
        .flex_basis(px(COMMIT_BUTTON_MIN_WIDTH))
        .min_w(px(COMMIT_BUTTON_MIN_WIDTH))
}

/// Git is not installed, too old or failed to run.
fn render_git_missing(palette: &Palette, cx: &mut Context<GitPanel>) -> AnyElement {
    panel_empty(
        EmptyState::new(t!("telaio_git_ui.empty.missing"))
            .icon(Icon::new(IconName::CircleAlert))
            .description(t!("telaio_git_ui.empty.missing_text"))
            .action(
                v_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        SecondaryButton::new(
                            "git-open-settings",
                            t!("telaio_git_ui.empty.open_settings"),
                        )
                        .icon(Icon::new(IconName::Settings))
                        .on_click(
                            cx.listener(|view, _, window, cx| view.host.open_settings(window, cx)),
                        ),
                    )
                    .child(
                        div()
                            .id("git-install-link")
                            .text_size(px(12.0))
                            .text_color(palette.accent_text)
                            .cursor_pointer()
                            .hover(|style| style.underline())
                            .child(t!("telaio_git_ui.empty.install"))
                            .on_click(|_, _, cx| cx.open_url(INSTALL_GIT_URL)),
                    ),
            ),
    )
}

/// An empty state laid out inside the panel, with side padding so its text wraps.
fn panel_empty(state: EmptyState) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .px(px(16.0))
        .child(state)
        .into_any_element()
}

/// The status letter's color: modified amber, added and untracked green, deleted and conflicts
/// red, renamed blue. For the apps' explorers too.
pub fn letter_color(letter: char, palette: &Palette) -> Hsla {
    match letter {
        'A' | 'U' => palette.success,
        'D' | '!' => palette.danger,
        'R' => palette.info,
        _ => palette.warning,
    }
}

/// The checkbox state of a [`Check`].
fn check_state(check: Check) -> CheckState {
    match check {
        Check::On => CheckState::Checked,
        Check::Off => CheckState::Unchecked,
        Check::Partial => CheckState::Mixed,
    }
}

/// One row of the panel: a group header, a folder or a file.
fn render_change_row(
    index: usize,
    row: &ChangeRow,
    active: Option<&str>,
    palette: &Palette,
    host: &dyn GitHost,
    cx: &mut Context<GitPanel>,
) -> AnyElement {
    let check = row.check;
    let paths = row.repo_paths.clone();
    let checkbox = {
        let paths = paths.clone();
        // Checked turns off; unchecked or in part checks everything under the row.
        TriCheckbox::new(("git-check", index), check_state(check)).on_click(cx.listener(
            move |view, _, _, cx| {
                cx.stop_propagation();
                view.git.update(cx, |git, cx| {
                    git.set_commit_checks(&paths, check != Check::On, cx)
                });
            },
        ))
    };
    let discard_label = match &row.kind {
        ChangeRowKind::Group(_) => t!("telaio_git_ui.panel.all_changes").into_owned(),
        _ => row.path.clone(),
    };
    let discard = IconButton::new(("git-discard", index), IconName::Undo2)
        .box_size(22.0)
        .tooltip(t!("telaio_git_ui.panel.discard"))
        .on_click(cx.listener(move |view, _, window, cx| {
            cx.stop_propagation();
            let (label, paths) = (discard_label.clone(), paths.clone());
            view.git
                .update(cx, |git, cx| git.discard_paths(label, paths, window, cx));
        }));
    let mono = cx.theme().mono_font_family.clone();
    let count = |count: usize| {
        div()
            .font_family(mono.clone())
            .text_size(px(11.0))
            .text_color(palette.fg_subtle)
            .child(telaio_app::number::format_integer(count as u64))
    };

    match &row.kind {
        ChangeRowKind::Group(group) => {
            let label = match group {
                ChangeGroup::Changes => t!("telaio_git_ui.panel.changes"),
                ChangeGroup::Unversioned => t!("telaio_git_ui.panel.unversioned"),
            };
            let key = row.key.clone();
            TreeRow::new(("git-row", index), label)
                .folder(row.expanded)
                .leading(checkbox)
                .trailing(discard)
                .suffix(count(row.count))
                .on_click(cx.listener(move |view, _, _, cx| {
                    let key = key.clone();
                    view.git.update(cx, |git, cx| git.toggle_row(key, cx))
                }))
                .into_any_element()
        }
        ChangeRowKind::Folder => {
            let key = row.key.clone();
            TreeRow::new(("git-row", index), row.label.clone())
                .depth(row.depth)
                .folder(row.expanded)
                .leading(
                    h_flex()
                        .gap(px(6.0))
                        .items_center()
                        .child(checkbox)
                        .child(host.folder_icon(row.expanded, cx)),
                )
                .trailing(discard)
                .suffix(count(row.count))
                .on_click(cx.listener(move |view, _, _, cx| {
                    let key = key.clone();
                    view.git.update(cx, |git, cx| git.toggle_row(key, cx))
                }))
                .into_any_element()
        }
        ChangeRowKind::File { letter, deleted } => {
            let letter_element = div()
                .w(px(12.0))
                .font_family(mono.clone())
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(letter_color(*letter, palette))
                .child(letter.to_string());
            // The app's icon for the file's type, as in its explorer.
            let leading = h_flex()
                .gap(px(6.0))
                .items_center()
                .child(checkbox)
                .child(host.file_icon(&row.path, cx));
            // In part: "2 of 3 changes", in italics.
            let suffix = h_flex()
                .gap(px(8.0))
                .items_center()
                .children(row.partial.map(|(chosen, total)| {
                    div()
                        .italic()
                        .text_size(px(11.5))
                        .text_color(palette.fg_subtle)
                        .whitespace_nowrap()
                        .child(t!(
                            "telaio_git_ui.panel.partial",
                            chosen = chosen,
                            total = total
                        ))
                }))
                .child(letter_element);
            let path = row.path.clone();
            let repo_path = row.repo_paths.first().cloned().unwrap_or_default();
            let selected = active == Some(repo_path.as_str());
            let (letter, deleted) = (*letter, *deleted);
            // A flat list (depth 1) names the folder each file is in.
            let folder = (row.depth == 1)
                .then(|| {
                    row.path
                        .rsplit_once('/')
                        .map(|(folder, _)| folder.to_string())
                })
                .flatten();
            TreeRow::new(("git-row", index), row.label.clone())
                .depth(row.depth)
                .when_some(folder, |row, folder| row.detail(folder))
                .selected(selected)
                .strikethrough(deleted)
                .leading(leading)
                .trailing(discard)
                .suffix(suffix)
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.host
                        .open_diff(repo_path.clone(), path.clone(), letter, window, cx);
                }))
                .into_any_element()
        }
    }
}

impl Render for GitPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_git_panel(cx)
    }
}
