//! [`GitSettings`], the "Git" page of the apps' Settings modal, ported from ted and Postino: the
//! git executable (the system's or one picked by hand) with what was detected, the automatic
//! fetch, the pull strategy, the confirmations before pushing and discarding, what Ctrl+Enter
//! does in the commit message, the block on secret files (for an app that has them) and the
//! commit author.
//!
//! The page edits the [`GitModel`]'s [`GitConfig`] and reports each change with a
//! [`GitSettingsEvent`]: the app keeps the values in its own settings file, applies them and,
//! on [`GitSettingsEvent::Detect`], detects git again. An app with settings of its own appends its
//! sections after [`GitSettings::sections`].

use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use telaio_git::{Author, DetectError, Executable, MIN_VERSION, PullMode};
use telaio_ui::components::{
    GhostButton, LabeledRow, SearchableSelect, SecondaryButton, SectionHeading, SegmentedControl,
    SegmentedItem, SelectHandle, SelectOption, on_pick, pick, select_state, set_options,
    switch_halo,
};
use telaio_ui::{Palette, PaletteExt};

use crate::model::{GitConfig, GitModel};
use crate::panel::INSTALL_GIT_URL;
use crate::state::GitAvailability;

/// The option id of the system's git; any other id is the path itself.
const GIT_AUTO_ID: &str = "";

/// Width of the executable select.
const EXECUTABLE_SELECT_WIDTH: f32 = 220.0;

/// What the page reports to the app.
#[derive(Debug, Clone, PartialEq)]
pub enum GitSettingsEvent {
    /// A setting changed: the app saves `GitConfig`'s values in its settings and applies them.
    Changed(GitConfig),
    /// The executable changed or Detect again was pressed: the app detects git again (after
    /// [`Self::Changed`] when both apply).
    Detect,
}

/// The Git page of a Settings modal, made when the modal opens.
pub struct GitSettings {
    git: Entity<GitModel>,
    app_name: SharedString,
    select: SelectHandle,
    _pick: Subscription,
}

impl EventEmitter<GitSettingsEvent> for GitSettings {}

impl GitSettings {
    /// The page over `git`. `app_name` goes into the texts ("ted runs the git installed...").
    pub fn new(
        git: Entity<GitModel>,
        app_name: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let path = executable_path(&git.read(cx).config().executable);
        let select = select_state(
            executable_options(path.as_deref()),
            Some(&executable_id(path.as_deref())),
            false,
            window,
            cx,
        );
        let _pick = on_pick(&select, window, cx, |page, id, window, cx| {
            let path = (id != GIT_AUTO_ID).then(|| PathBuf::from(id));
            page.set_executable(path, window, cx);
        });
        Self {
            git,
            app_name: app_name.into(),
            select,
            _pick,
        }
    }

    /// Shows the model's executable again, after the app changed the settings itself (Reset
    /// to defaults).
    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = executable_path(&self.git.read(cx).config().executable);
        set_options(
            &self.select,
            executable_options(path.as_deref()),
            false,
            window,
            cx,
        );
        pick(&self.select, &executable_id(path.as_deref()), window, cx);
    }

    /// Picks the git executable (`None` for the system's) and asks to detect git again.
    pub fn set_executable(
        &mut self,
        path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if executable_path(&self.git.read(cx).config().executable) == path {
            return;
        }
        set_options(
            &self.select,
            executable_options(path.as_deref()),
            false,
            window,
            cx,
        );
        pick(&self.select, &executable_id(path.as_deref()), window, cx);
        self.change(cx, |config| {
            config.executable = match path {
                Some(path) => Executable::Path(path),
                None => Executable::Auto,
            }
        });
        cx.emit(GitSettingsEvent::Detect);
    }

    /// Changes the model's settings with `edit` and reports them.
    fn change(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut GitConfig)) {
        let mut config = self.git.read(cx).config().clone();
        edit(&mut config);
        self.git.update(cx, |git, _| git.set_config(config.clone()));
        cx.emit(GitSettingsEvent::Changed(config));
        cx.notify();
    }

    /// The page's sections, for the Settings modal's content.
    pub fn sections(page: &Entity<Self>, cx: &App) -> Vec<AnyElement> {
        let this = page.read(cx);
        let git = this.git.read(cx);
        let (config, availability) = (git.config().clone(), git.state.availability.clone());
        let author = git.state.author.clone();
        let palette = cx.palette();
        let mono = cx.theme().mono_font_family.clone();
        let weak = page.downgrade();
        let mut sections = vec![
            executable_section(
                weak.clone(),
                &palette,
                &this.app_name,
                &availability,
                &this.select,
            ),
            sync_section(weak.clone(), &palette, &config),
            changes_section(weak.clone(), &palette, &config),
        ];
        if !config.secret_suffixes.is_empty() {
            sections.push(security_section(weak, &palette, &config));
        }
        sections.push(author_section(author.as_ref(), &palette, mono));
        sections
    }
}

/// The picked executable, `None` for the system's.
fn executable_path(executable: &Executable) -> Option<PathBuf> {
    match executable {
        Executable::Auto => None,
        Executable::Path(path) => Some(path.clone()),
    }
}

/// "System", plus the picked executable when there is one, so the box shows it.
fn executable_options(path: Option<&Path>) -> Vec<SelectOption> {
    let mut options = vec![SelectOption::new(
        GIT_AUTO_ID,
        t!("telaio_git_ui.settings.auto"),
    )];
    if let Some(path) = path {
        let text = path.to_string_lossy().into_owned();
        options.push(SelectOption::new(text.clone(), text));
    }
    options
}

fn executable_id(path: Option<&Path>) -> String {
    path.map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|| GIT_AUTO_ID.to_string())
}

/// "2.30", the oldest git version, for the messages.
fn min_version() -> String {
    format!("{}.{}", MIN_VERSION.major, MIN_VERSION.minor)
}

/// A switch that changes one setting with `edit`.
fn setting_switch(
    id: &'static str,
    checked: bool,
    palette: &Palette,
    weak: WeakEntity<GitSettings>,
    edit: fn(&mut GitConfig, bool),
) -> AnyElement {
    switch_halo(
        SharedString::from(format!("{id}-halo")),
        Switch::new(id).checked(checked).on_click(move |on, _, cx| {
            let on = *on;
            let _ = weak.update(cx, |page, cx| page.change(cx, |config| edit(config, on)));
        }),
        palette,
    )
    .into_any_element()
}

/// "Sync": the automatic fetch and the confirmation before pushing.
fn sync_section(
    weak: WeakEntity<GitSettings>,
    palette: &Palette,
    config: &GitConfig,
) -> AnyElement {
    v_flex()
        .gap(px(14.0))
        .child(SectionHeading::new(t!("telaio_git_ui.settings.sync_title")))
        .child(
            LabeledRow::new(
                t!("telaio_git_ui.settings.fetch"),
                setting_switch(
                    "settings-git-fetch",
                    config.fetch_automatically,
                    palette,
                    weak.clone(),
                    |config, on| config.fetch_automatically = on,
                ),
            )
            .description(t!("telaio_git_ui.settings.fetch_description")),
        )
        .child(
            LabeledRow::new(
                t!("telaio_git_ui.settings.confirm_push"),
                setting_switch(
                    "settings-git-confirm-push",
                    config.confirm_push,
                    palette,
                    weak.clone(),
                    |config, on| config.confirm_push = on,
                ),
            )
            .description(t!("telaio_git_ui.settings.confirm_push_description")),
        )
        .child(
            LabeledRow::new(
                t!("telaio_git_ui.settings.pull"),
                pull_control(weak, config),
            )
            .description(t!("telaio_git_ui.settings.pull_description")),
        )
        .into_any_element()
}

/// Follow git config, Merge or Rebase.
fn pull_control(weak: WeakEntity<GitSettings>, config: &GitConfig) -> SegmentedControl {
    let mut control = SegmentedControl::new("settings-git-pull");
    for (mode, label) in [
        (
            PullMode::FollowConfig,
            t!("telaio_git_ui.settings.pull_follow"),
        ),
        (PullMode::Merge, t!("telaio_git_ui.settings.pull_merge")),
        (PullMode::Rebase, t!("telaio_git_ui.settings.pull_rebase")),
    ] {
        let weak = weak.clone();
        control = control.item(
            SegmentedItem::new(label)
                .selected(mode == config.pull_mode)
                .on_click(move |_, cx| {
                    let _ = weak.update(cx, |page, cx| {
                        page.change(cx, |config| config.pull_mode = mode)
                    });
                }),
        );
    }
    control
}

/// "Security": whether a checked secret file blocks the commit.
fn security_section(
    weak: WeakEntity<GitSettings>,
    palette: &Palette,
    config: &GitConfig,
) -> AnyElement {
    v_flex()
        .gap(px(14.0))
        .child(SectionHeading::new(t!(
            "telaio_git_ui.settings.security_title"
        )))
        .child(
            LabeledRow::new(
                t!("telaio_git_ui.settings.block_secrets"),
                setting_switch(
                    "settings-git-block-secrets",
                    config.block_secrets,
                    palette,
                    weak,
                    |config, on| config.block_secrets = on,
                ),
            )
            .description(t!(
                "telaio_git_ui.settings.block_secrets_description",
                files = config.secret_suffixes.join(", ")
            )),
        )
        .into_any_element()
}

/// "Author": who git commits as, read only.
fn author_section(author: Option<&Author>, palette: &Palette, mono: SharedString) -> AnyElement {
    let value = match author {
        Some(author) => div()
            .font_family(mono)
            .text_size(px(12.0))
            .text_color(palette.fg_muted)
            .child(format!("{} <{}>", author.name, author.email)),
        None => div()
            .text_size(px(12.0))
            .text_color(palette.fg_subtle)
            .child(t!("telaio_git_ui.settings.author_not_configured")),
    };
    v_flex()
        .gap(px(14.0))
        .child(SectionHeading::new(t!(
            "telaio_git_ui.settings.author_title"
        )))
        .child(
            LabeledRow::new(t!("telaio_git_ui.settings.author"), value)
                .description(t!("telaio_git_ui.settings.author_description")),
        )
        .into_any_element()
}

/// "Changes": the confirmation before discarding and what Ctrl+Enter does in the message.
fn changes_section(
    weak: WeakEntity<GitSettings>,
    palette: &Palette,
    config: &GitConfig,
) -> AnyElement {
    let mut action = SegmentedControl::new("settings-git-commit-action");
    for (pushes, label) in [
        (false, t!("telaio_git_ui.settings.action_commit")),
        (true, t!("telaio_git_ui.settings.action_commit_and_push")),
    ] {
        let weak = weak.clone();
        action = action.item(
            SegmentedItem::new(label)
                .selected(pushes == config.enter_pushes)
                .on_click(move |_, cx| {
                    let _ = weak.update(cx, |page, cx| {
                        page.change(cx, |config| config.enter_pushes = pushes)
                    });
                }),
        );
    }
    v_flex()
        .gap(px(14.0))
        .child(SectionHeading::new(t!(
            "telaio_git_ui.settings.changes_title"
        )))
        .child(
            LabeledRow::new(
                t!("telaio_git_ui.settings.confirm_discard"),
                setting_switch(
                    "settings-git-confirm-discard",
                    config.confirm_discard,
                    palette,
                    weak,
                    |config, on| config.confirm_discard = on,
                ),
            )
            .description(t!("telaio_git_ui.settings.confirm_discard_description")),
        )
        .child(
            LabeledRow::new(t!("telaio_git_ui.settings.commit_action"), action)
                .description(t!("telaio_git_ui.settings.commit_action_description")),
        )
        .into_any_element()
}

/// "Executable": the select, Browse and Detect again, and what was found.
fn executable_section(
    weak: WeakEntity<GitSettings>,
    palette: &Palette,
    app_name: &SharedString,
    availability: &GitAvailability,
    select: &SelectHandle,
) -> AnyElement {
    let browse = weak.clone();
    let detect = weak;
    let controls = h_flex()
        .gap(px(8.0))
        .child(
            SearchableSelect::new("settings-git-executable", select).width(EXECUTABLE_SELECT_WIDTH),
        )
        .child(
            SecondaryButton::new("settings-git-browse", t!("telaio_git_ui.settings.browse"))
                .on_click(move |_, window, cx| pick_executable(browse.clone(), window, cx)),
        )
        .child(
            SecondaryButton::new(
                "settings-git-detect",
                t!("telaio_git_ui.settings.detect_again"),
            )
            .icon(Icon::new(IconName::RefreshCw))
            .on_click(move |_, _, cx| {
                let _ = detect.update(cx, |_, cx| cx.emit(GitSettingsEvent::Detect));
            }),
        );
    let (icon, color, text) = match availability {
        GitAvailability::Detecting => (
            IconName::RefreshCw,
            palette.fg_muted,
            t!("telaio_git_ui.settings.detecting").into_owned(),
        ),
        GitAvailability::Ready(git) => (
            IconName::CircleCheck,
            palette.success,
            match git.wsl_distro() {
                Some(distro) => t!(
                    "telaio_git_ui.settings.found_wsl",
                    version = git.version().to_string(),
                    path = git.path().display().to_string(),
                    distro = distro
                ),
                None => t!(
                    "telaio_git_ui.settings.found",
                    version = git.version().to_string(),
                    path = git.path().display().to_string()
                ),
            }
            .into_owned(),
        ),
        GitAvailability::Missing(error) => (
            IconName::TriangleAlert,
            palette.danger,
            detect_error_text(error, app_name),
        ),
    };
    let missing = matches!(availability, GitAvailability::Missing(_));
    let status = h_flex()
        .items_center()
        .gap(px(8.0))
        .text_size(px(12.0))
        .text_color(color)
        .child(Icon::new(icon).small())
        .child(div().min_w_0().child(text));
    v_flex()
        .gap(px(10.0))
        .child(
            SectionHeading::new(t!("telaio_git_ui.settings.title")).description(t!(
                "telaio_git_ui.settings.description",
                app = app_name.as_ref()
            )),
        )
        .child(LabeledRow::new(
            t!("telaio_git_ui.settings.executable"),
            controls,
        ))
        .child(status)
        .when(missing, |section| {
            section.child(
                h_flex().child(
                    GhostButton::new("settings-git-install", t!("telaio_git_ui.settings.install"))
                        .icon(Icon::new(IconName::ExternalLink))
                        .on_click(|_, _, cx| cx.open_url(INSTALL_GIT_URL)),
                ),
            )
        })
        .into_any_element()
}

/// The translated message for a failed detection; `app_name` is the app that needs git.
pub fn detect_error_text(error: &DetectError, app_name: &str) -> String {
    match error {
        DetectError::NotFound => t!("telaio_git_ui.settings.not_found").into_owned(),
        DetectError::XcodeToolsMissing => t!("telaio_git_ui.settings.xcode_missing").into_owned(),
        DetectError::TooOld { version, .. } => t!(
            "telaio_git_ui.settings.too_old",
            version = version.to_string(),
            min = min_version(),
            app = app_name
        )
        .into_owned(),
        DetectError::Failed(message) => {
            t!("telaio_git_ui.settings.failed", error = message.as_str()).into_owned()
        }
    }
}

/// Opens the native file picker and, once a file is picked, makes it the git executable. The
/// window is the one of the click: gpui knows no active window in some compositors.
fn pick_executable(weak: WeakEntity<GitSettings>, window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    let receiver = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: None,
    });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(mut paths))) = receiver.await else {
            return;
        };
        let Some(path) = paths.pop() else {
            return;
        };
        let _ = handle.update(cx, |_, window, cx| {
            let _ = weak.update(cx, |page, cx| page.set_executable(Some(path), window, cx));
        });
    })
    .detach();
}
