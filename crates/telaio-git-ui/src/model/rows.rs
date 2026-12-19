//! The panel's side of [`GitModel`]: folding its rows, the checks of the next commit and
//! discarding changes.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use telaio_ui::components::{ConfirmDialog, open_confirm_dialog};

use crate::state::ChangeRowKind;

use super::{GitEvent, GitModel};

impl GitModel {
    /// Folds or unfolds a group or folder of the panel.
    pub fn toggle_row(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.state.collapsed.remove(&key) {
            self.state.collapsed.insert(key);
        }
        self.rebuild_rows(cx);
    }

    /// Checks `paths` (repository relative) whole for the next commit, or unchecks them.
    pub fn set_commit_checks(&mut self, paths: &[String], on: bool, cx: &mut Context<Self>) {
        self.state.selection.set_whole(paths, on);
        self.rebuild_rows(cx);
        cx.emit(GitEvent::SelectionChanged);
    }

    /// "Add to .gitignore" of the secrets banner: adds each of `paths` (repository relative) to
    /// the root `.gitignore` and unchecks it.
    pub fn ignore_files(
        &mut self,
        paths: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(repo) = self.state.repo().cloned() else {
            return;
        };
        self.set_commit_checks(&paths, false, cx);
        self.run_write(window, cx, move || {
            paths
                .iter()
                .try_for_each(|path| repo.add_to_gitignore(path))
        });
    }

    /// Checks or unchecks blocks `blocks` of `path`, whose blocks have `keys` (the comparer's
    /// checks, ted #151).
    pub fn set_blocks(
        &mut self,
        path: &str,
        untracked: bool,
        keys: &[u64],
        blocks: &[usize],
        on: bool,
        cx: &mut Context<Self>,
    ) {
        for block in blocks {
            self.state
                .selection
                .set_block(path, untracked, keys, *block, on);
        }
        self.rebuild_rows(cx);
        cx.emit(GitEvent::SelectionChanged);
    }

    /// The check of each block of `path`, whose blocks have `keys` now, for the comparer. The
    /// panel's "2 of 3" follows when the count changed.
    pub fn block_checks(
        &mut self,
        path: &str,
        untracked: bool,
        keys: &[u64],
        cx: &mut Context<Self>,
    ) -> Vec<bool> {
        let selection = &mut self.state.selection;
        let before = selection.partial_counts(path);
        let checks = selection.block_checks(path, untracked, keys);
        if selection.partial_counts(path) != before {
            self.rebuild_rows(cx);
        }
        checks
    }

    /// Unfolds every group and folder of the panel, or folds them all.
    pub fn fold_all_rows(&mut self, fold: bool, cx: &mut Context<Self>) {
        if fold {
            let keys: Vec<String> = self
                .state
                .rows
                .iter()
                .filter(|row| !matches!(row.kind, ChangeRowKind::File { .. }))
                .map(|row| row.key.clone())
                .collect();
            self.state.collapsed.extend(keys);
        } else {
            self.state.collapsed.clear();
        }
        self.rebuild_rows(cx);
    }

    /// Lists the panel's files with or without their folders.
    pub fn toggle_flat(&mut self, cx: &mut Context<Self>) {
        self.state.flat = !self.state.flat;
        self.rebuild_rows(cx);
    }

    /// Discards the changes of `paths`, after a confirmation when the setting asks for one.
    pub fn discard_paths(
        &mut self,
        label: String,
        paths: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(repo) = self.state.repo().cloned() else {
            return;
        };
        // An empty path would cover the whole repository.
        if paths.is_empty() || paths.iter().any(|path| path.is_empty()) {
            return;
        }
        if !self.config.confirm_discard {
            self.run_write(window, cx, move || repo.discard(&paths));
            return;
        }
        let weak = cx.weak_entity();
        open_confirm_dialog(
            window,
            cx,
            ConfirmDialog {
                title: t!("telaio_git_ui.discard.title").into(),
                text: t!("telaio_git_ui.discard.text", name = label).into(),
                confirm_label: t!("telaio_git_ui.discard.confirm").into(),
                destructive: true,
                show_cancel: true,
                icon: None,
                on_confirm: Rc::new(move |window, cx| {
                    let repo = repo.clone();
                    let paths = paths.clone();
                    let _ = weak.update(cx, |model, cx| {
                        model.run_write(window, cx, move || repo.discard(&paths));
                    });
                }),
            },
        );
    }
}
