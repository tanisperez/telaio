//! The in-app updater's window side, over `telaio-update` (feature `update`): [`Updater`], an
//! entity with the state of the checks that runs them on the background executor, and
//! [`title_bar_button`], the notice of a pending update in the title bar. [`status_item`] is the
//! older, discreet notice of the status bar.
//!
//! The automatic checks are the first [`flow::STARTUP_DELAY`] after startup, then one every
//! [`flow::RECHECK_INTERVAL`] while the window stays open and nothing was found: one timer, so an
//! idle window stays idle. Nothing installs without the user's click on the status bar item, and
//! restarting with unsaved changes asks first.
//!
//! The app keeps its `<APP>_UPDATER` build flag (only the app crate can read it with
//! `option_env!`), its `check_updates` setting and the Settings rows. It observes the entity to
//! repaint.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Icon, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use telaio_ui::components::{ConfirmDialog, NoticeButton, open_confirm_dialog, rich_menu_width};
use telaio_ui::{Palette, PaletteExt as _};
use telaio_update::flow::{
    self, CheckOutcome, InstallOutcome, ManualUpdate, ReadyUpdate, UpdateEnv, UpdateState,
};
use telaio_update::{Platform, UpdaterConfig};

pub use telaio_update::flow::CheckStatus;

/// What an app tells the updater about itself, as a `const`.
#[derive(Debug, Clone, Copy)]
pub struct UpdaterSetup {
    /// Where its releases are.
    pub config: UpdaterConfig,
    /// `option_env!("<APP>_UPDATER")`: only a build made with `github` has an updater.
    pub build_flag: Option<&'static str>,
    /// The command that installs the app on Linux and, run again, updates it.
    pub install_command: &'static str,
}

/// The updater of one window.
pub struct Updater {
    setup: &'static UpdaterSetup,
    enabled: bool,
    env: UpdateEnv,
    state: UpdateState,
    check_setting: bool,
    /// The automatic checks, dropped (cancelled) when the setting goes off.
    checks: Option<Task<()>>,
}

impl Updater {
    /// The updater of `setup`, with the app's `check_updates` setting. Reads where the executable
    /// is, once, and schedules the automatic checks when the setting is on.
    pub fn new(setup: &'static UpdaterSetup, check_setting: bool, cx: &mut Context<Self>) -> Self {
        let exe = std::env::current_exe().ok();
        let enabled = flow::updater_enabled(setup.build_flag)
            && !flow::is_package_managed(Platform::current(), exe.as_deref(), flow::is_sandboxed());
        let env = if enabled {
            UpdateEnv::detect(&setup.config)
        } else {
            UpdateEnv::default()
        };
        let mut updater = Self {
            setup,
            enabled,
            env,
            state: UpdateState::default(),
            check_setting,
            checks: None,
        };
        updater.schedule_checks(cx);
        updater
    }

    /// Whether this build has an updater: built with the flag, on a platform `telaio-update`
    /// knows, and not a Linux copy owned by a package manager. Cheap.
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// The update found, if any.
    pub fn ready(&self) -> Option<&ReadyUpdate> {
        self.state.ready()
    }

    /// Whether a check is running, failed or found nothing, for Settings.
    pub fn status(&self) -> CheckStatus {
        self.state.status()
    }

    /// How this copy was installed.
    pub fn env(&self) -> UpdateEnv {
        self.env
    }

    /// How this copy gets a new version when it downloads nothing.
    pub fn manual_update(&self) -> ManualUpdate {
        flow::manual_update(Platform::current(), self.env.install_script)
    }

    /// The running version.
    pub fn current_version(&self) -> &'static str {
        self.setup.config.version
    }

    /// Follows the app's `check_updates` setting: on, the automatic checks start; off, they stop.
    pub fn set_check_setting(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.check_setting == on {
            return;
        }
        self.check_setting = on;
        if on {
            self.schedule_checks(cx);
        } else {
            self.checks = None;
        }
    }

    fn schedule_checks(&mut self, cx: &mut Context<Self>) {
        if self.checks.is_some() || !flow::should_check_at_startup(self.enabled, self.check_setting)
        {
            return;
        }
        let Some(platform) = Platform::current() else {
            return;
        };
        let config = self.setup.config;
        let portable = self.env.portable;
        self.checks = Some(cx.spawn(async move |this, cx| {
            let mut delay = flow::STARTUP_DELAY;
            loop {
                cx.background_executor().timer(delay).await;
                delay = flow::RECHECK_INTERVAL;
                // A manual check may have found one meanwhile.
                let start = this.update(cx, |updater, cx| {
                    let start = updater.state.ready().is_none() && updater.state.begin_check();
                    if start {
                        cx.notify();
                    }
                    start
                });
                match start {
                    Ok(true) => {}
                    Ok(false) => continue,
                    // The window is gone.
                    Err(_) => return,
                }
                let result = cx
                    .background_spawn(async move {
                        flow::check_and_download(&config, platform, portable)
                    })
                    .await;
                let found = this.update(cx, |updater, cx| {
                    match result {
                        Ok(outcome) => updater.state.finish_check(&outcome),
                        Err(error) => {
                            updater.state.fail_check();
                            log::warn!("update check failed: {error}");
                        }
                    }
                    cx.notify();
                    updater.state.ready().is_some()
                });
                if found.unwrap_or(true) {
                    return;
                }
            }
        }));
    }

    /// "Check for updates", from the app's command palette or Settings: checks whatever the
    /// setting says and reports the result in a notification. With an update already ready it
    /// checks anyway, since a newer version may have come out since.
    pub fn check_manually(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(platform) = Platform::current().filter(|_| self.enabled) else {
            window.push_notification(
                Notification::info(
                    t!(
                        "telaio_app.update.unavailable",
                        app = self.setup.config.app_name
                    )
                    .into_owned(),
                ),
                cx,
            );
            return;
        };
        let had_ready = self.state.ready().is_some();
        if !had_ready && !self.state.begin_check() {
            return;
        }
        window.push_notification(
            Notification::info(t!("telaio_app.update.checking").into_owned()),
            cx,
        );
        cx.notify();
        let config = self.setup.config;
        let portable = self.env.portable;
        let manual = self.manual_update();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn(
                    async move { flow::check_and_download(&config, platform, portable) },
                )
                .await;
            let _ = this.update_in(cx, |updater, window, cx| {
                let notification = match result {
                    Ok(outcome) => {
                        let replaced = flow::keep_latest(&mut updater.state, &outcome);
                        if !had_ready {
                            updater.state.finish_check(&outcome);
                        }
                        match outcome {
                            CheckOutcome::Ready(ready) if had_ready && !replaced => {
                                Notification::info(ready_text(&ready, manual, true))
                            }
                            CheckOutcome::UpToDate => Notification::success(
                                t!(
                                    "telaio_app.update.up_to_date",
                                    app = config.app_name,
                                    version = config.version
                                )
                                .into_owned(),
                            ),
                            CheckOutcome::Ready(ready) => {
                                Notification::info(ready_text(&ready, manual, false))
                            }
                        }
                    }
                    Err(error) => {
                        if !had_ready {
                            updater.state.fail_check();
                        }
                        log::warn!("update check failed: {error}");
                        Notification::error(
                            t!("telaio_app.update.check_failed", error = error.to_string())
                                .into_owned(),
                        )
                    }
                };
                window.push_notification(notification, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Copies the install command for a copy the install script put in a system folder, which
    /// updates by running it again.
    pub fn copy_install_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let command = self.setup.install_command;
        cx.write_to_clipboard(ClipboardItem::new_string(command.to_string()));
        window.push_notification(
            Notification::info(
                t!(
                    "telaio_app.update.command_copied",
                    app = self.setup.config.app_name,
                    command = command
                )
                .into_owned(),
            ),
            cx,
        );
    }

    /// The status bar's "restart" click: confirms first when `unsaved` (a tab has unsaved
    /// changes), then installs and quits.
    pub fn request_restart(&mut self, unsaved: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.ready().is_none() {
            return;
        }
        if !unsaved {
            self.install(window, cx);
            return;
        }
        let weak = cx.weak_entity();
        open_confirm_dialog(
            window,
            cx,
            ConfirmDialog {
                title: t!("telaio_app.update.confirm.title").into(),
                text: t!(
                    "telaio_app.update.confirm.text",
                    app = self.setup.config.app_name
                )
                .into(),
                confirm_label: t!("telaio_app.update.confirm.restart").into(),
                destructive: true,
                icon: None,
                show_cancel: true,
                on_confirm: Rc::new(move |window, cx| {
                    let _ = weak.update(cx, |updater, cx| updater.install(window, cx));
                }),
            },
        );
    }

    /// Installs the ready update on the background executor, the latest one if a newer version
    /// came out since it was downloaded, then quits (the installer or the swap script takes
    /// over) or explains why it could not.
    fn install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(platform) = Platform::current() else {
            return;
        };
        let Some(ready) = self.state.begin_install() else {
            return;
        };
        let exe = std::env::current_exe().unwrap_or_default();
        let config = self.setup.config;
        let portable = self.env.portable;
        cx.spawn_in(window, async move |this, cx| {
            let (ready, outcome) = cx
                .background_spawn(async move {
                    let ready = flow::latest_ready(&config, platform, portable, ready);
                    log::info!("installing update {}", ready.version);
                    let outcome = flow::start_install(&config, platform, &ready, &exe);
                    (ready, outcome)
                })
                .await;
            let _ = this.update_in(cx, |updater, window, cx| {
                updater.finish_install(outcome, &ready, window, cx);
            });
        })
        .detach();
    }

    fn finish_install(
        &mut self,
        outcome: InstallOutcome,
        ready: &ReadyUpdate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            InstallOutcome::Quit => cx.quit(),
            InstallOutcome::Fallback => {
                self.state.fail_install();
                log::warn!("update {} cannot be installed in place", ready.version);
                cx.open_url(&ready.notes_url);
                window.push_notification(
                    Notification::warning(t!("telaio_app.update.fallback").into_owned()),
                    cx,
                );
            }
            InstallOutcome::Failed(error) => {
                self.state.fail_install();
                log::warn!("installing update {} failed: {error}", ready.version);
                window.push_notification(
                    Notification::error(
                        t!("telaio_app.update.install_failed", error = error).into_owned(),
                    ),
                    cx,
                );
                cx.notify();
            }
        }
    }
}

/// The notification for `ready`: what to do by hand for a copy that downloads nothing, or that it
/// is downloaded and waits for a restart (`already`: it was ready before this check).
fn ready_text(ready: &ReadyUpdate, manual: ManualUpdate, already: bool) -> String {
    let version = ready.version.as_str();
    if ready.is_manual_download() {
        return match manual {
            ManualUpdate::PortableZip => {
                t!("telaio_app.update.available_manual", version = version)
            }
            ManualUpdate::Download => t!("telaio_app.update.available_linux", version = version),
            ManualUpdate::InstallScript => {
                t!("telaio_app.update.available_script", version = version)
            }
        }
        .into_owned();
    }
    if already {
        t!("telaio_app.update.already_ready", version = version).into_owned()
    } else {
        t!("telaio_app.update.found", version = version).into_owned()
    }
}

/// The status bar item of `updater`: "Update X ready, restart" with the release notes, or, for a
/// copy that downloads nothing, "Update X available" with what to do. `None` while no update was
/// found. `unsaved` says whether restarting would lose changes, so the click asks first. Built
/// from the stored update, no work beyond a few small clones.
pub fn status_item(
    updater: &Entity<Updater>,
    unsaved: bool,
    palette: &Palette,
    cx: &App,
) -> Option<AnyElement> {
    let read = updater.read(cx);
    let ready = read.ready()?;
    let version = ready.version.as_str();
    let notes_url = ready.notes_url.clone();
    let weak = updater.downgrade();
    if ready.is_manual_download() {
        let manual = read.manual_update();
        let label = if manual == ManualUpdate::InstallScript {
            t!(
                "telaio_app.update.status.available_script",
                version = version
            )
        } else {
            t!("telaio_app.update.status.available", version = version)
        };
        return Some(
            h_flex()
                .id("status-bar-update-download")
                .items_center()
                .gap(px(6.0))
                .cursor_pointer()
                .text_color(palette.accent_text)
                .hover(|style| style.underline())
                .child(Icon::new(IconName::Download).small())
                .child(label.into_owned())
                .on_click(move |_, window, cx| {
                    if manual == ManualUpdate::InstallScript {
                        let _ =
                            weak.update(cx, |updater, cx| updater.copy_install_command(window, cx));
                    } else {
                        cx.open_url(&notes_url);
                    }
                })
                .into_any_element(),
        );
    }
    Some(
        h_flex()
            .items_center()
            .gap(px(12.0))
            .child(
                h_flex()
                    .id("status-bar-update-restart")
                    .items_center()
                    .gap(px(6.0))
                    .cursor_pointer()
                    .text_color(palette.accent_text)
                    .hover(|style| style.underline())
                    .child(Icon::new(IconName::RefreshCw).small())
                    .child(t!("telaio_app.update.status.ready", version = version).into_owned())
                    .on_click(move |_, window, cx| {
                        let _ = weak.update(cx, |updater, cx| {
                            updater.request_restart(unsaved, window, cx)
                        });
                    }),
            )
            .child(
                div()
                    .id("status-bar-update-notes")
                    .cursor_pointer()
                    .hover(|style| style.underline())
                    .child(t!("telaio_app.update.status.notes").into_owned())
                    .on_click(move |_, _, cx| cx.open_url(&notes_url)),
            )
            .into_any_element(),
    )
}

/// Width of the menu of [`title_bar_button`].
const MENU_WIDTH: f32 = 290.0;

/// The pending update as an accent button for the right of the title bar, which pulses when it
/// appears (ted #213). "Update to X" opens a menu with Restart now and Release notes; for a copy
/// that downloads nothing, "Version X" opens the download or copies the install command. `None`
/// while no update was found.
///
/// `after_restart` is the line under the menu's title, what the restart keeps (the folder that is
/// open), and `unsaved` tells whether restarting would lose changes, so it asks first.
pub fn title_bar_button(
    updater: &Entity<Updater>,
    unsaved: bool,
    after_restart: Option<SharedString>,
    cx: &App,
) -> Option<NoticeButton> {
    let read = updater.read(cx);
    let ready = read.ready()?;
    let version = ready.version.as_str();
    let id = format!("title-bar-update-{version}");
    let notes_url = ready.notes_url.clone();
    let weak = updater.downgrade();
    if ready.is_manual_download() {
        let script = read.manual_update() == ManualUpdate::InstallScript;
        let tooltip = if script {
            t!("telaio_app.update.button.copy_command")
        } else {
            t!("telaio_app.update.button.download")
        };
        return Some(
            NoticeButton::new(
                id,
                t!("telaio_app.update.button.available", version = version),
            )
            .icon(IconName::Download)
            .tooltip(tooltip)
            .on_click(move |window, cx| {
                if script {
                    let _ = weak.update(cx, |updater, cx| updater.copy_install_command(window, cx));
                } else {
                    cx.open_url(&notes_url);
                }
            }),
        );
    }
    let title = SharedString::from(t!(
        "telaio_app.update.button.title",
        app = read.setup.config.app_name,
        version = version
    ));
    Some(
        NoticeButton::new(id, t!("telaio_app.update.button.ready", version = version))
            .icon(IconName::RefreshCw)
            .menu(move |menu, _, _| {
                let (weak, notes_url) = (weak.clone(), notes_url.clone());
                let (title, detail) = (title.clone(), after_restart.clone());
                rich_menu_width(menu, MENU_WIDTH)
                    .item(
                        PopupMenuItem::element(move |_, cx| {
                            let palette = cx.palette();
                            v_flex()
                                .py(px(4.0))
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(palette.fg)
                                        .child(title.clone()),
                                )
                                .children(detail.clone().map(|detail| {
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(palette.fg_muted)
                                        .child(detail)
                                }))
                        })
                        .disabled(true),
                    )
                    .separator()
                    .item(
                        PopupMenuItem::new(t!("telaio_app.update.button.restart")).on_click(
                            move |_, window, cx| {
                                let _ = weak.update(cx, |updater, cx| {
                                    updater.request_restart(unsaved, window, cx)
                                });
                            },
                        ),
                    )
                    .item(
                        PopupMenuItem::new(t!("telaio_app.update.status.notes"))
                            .on_click(move |_, _, cx| cx.open_url(&notes_url)),
                    )
            }),
    )
}
