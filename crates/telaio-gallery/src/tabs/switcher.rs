//! The workspace switcher demo of the "Actions" tab: a title bar like button showing the open
//! folder, with its location block, eight recent folders and seven recent files under a made up
//! home folder, and the two Open actions. Choosing a recent makes it the open one, and its X takes
//! it off the demo's list.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use telaio_ui::PaletteExt as _;
use telaio_ui::components::{
    SwitcherAction, SwitcherEvent, SwitcherGroup, SwitcherLocation, WorkspaceSwitcher,
    WorkspaceSwitcherState,
};

use crate::gallery::Gallery;

/// The state of the switcher demo: the switcher and the demo's own lists.
pub(crate) struct SwitcherDemo {
    switcher: Entity<WorkspaceSwitcherState>,
    current: PathBuf,
    folders: Vec<PathBuf>,
    files: Vec<PathBuf>,
}

impl SwitcherDemo {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Gallery>) -> Self {
        let folders = [
            "ted", "telaio", "postino", "vano", "nastro", "doc", "site", "notes",
        ]
        .map(|name| PathBuf::from(format!("/home/demo/dev/{name}")))
        .to_vec();
        let files = [
            "notes/todo.md",
            "dev/ted/Cargo.toml",
            ".config/ted/settings.toml",
            "dev/telaio/README.md",
            "dev/postino/AGENTS.md",
            "Downloads/report.csv",
            "dev/vano/src/main.rs",
        ]
        .map(|path| PathBuf::from(format!("/home/demo/{path}")))
        .to_vec();
        let switcher = cx.new(|cx| {
            let mut switcher = WorkspaceSwitcherState::new(window, cx);
            switcher.set_placeholder("Search recent folders and files");
            switcher.set_footer(
                vec![
                    SwitcherAction::new("open-file", IconName::File, "Open file…", "Ctrl+O"),
                    SwitcherAction::new(
                        "open-folder",
                        IconName::FolderOpen,
                        "Open folder…",
                        "Ctrl+Shift+O",
                    ),
                ],
                cx,
            );
            switcher
        });
        cx.subscribe(&switcher, |gallery, _, event: &SwitcherEvent, cx| {
            let demo = &mut gallery.switcher;
            match event {
                SwitcherEvent::Open(path) => {
                    demo.current = path.clone();
                    let text = format!("Switcher: open {}", path.display());
                    gallery.switcher.fill(cx);
                    gallery.record(text, cx);
                }
                SwitcherEvent::Forget(path) => {
                    demo.folders.retain(|folder| folder != path);
                    demo.files.retain(|file| file != path);
                    gallery.switcher.fill(cx);
                    gallery.record(format!("Switcher: forget {}", path.display()), cx);
                }
                SwitcherEvent::Action(id) => gallery.record(format!("Switcher: {id}"), cx),
            }
        })
        .detach();
        let demo = Self {
            switcher,
            current: PathBuf::from("/home/demo/dev/ted"),
            folders,
            files,
        };
        demo.fill(cx);
        demo
    }

    /// Gives the switcher the demo's lists and what is open.
    fn fill(&self, cx: &mut App) {
        let location = SwitcherLocation {
            heading: "Folder".into(),
            path: self.current.clone(),
            actions: vec![
                SwitcherAction::new("copy-path", IconName::Copy, "Copy path", "Ctrl+Alt+C"),
                SwitcherAction::new(
                    "reveal",
                    IconName::FolderSearch,
                    "Show in file manager",
                    "Ctrl+Alt+R",
                ),
            ],
        };
        let groups = vec![
            SwitcherGroup::folders("Recent folders", self.folders.clone()),
            SwitcherGroup::files("Recent files", self.files.clone()),
        ];
        let current = self.current.clone();
        self.switcher.update(cx, |switcher, cx| {
            switcher.set_current(Some(current), cx);
            switcher.set_location(Some(location), cx);
            switcher.set_groups(groups, cx);
        });
    }
}

impl Gallery {
    pub(crate) fn render_switcher(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let name = telaio_ui::components::workspace_switcher::display_name(&self.switcher.current);
        v_flex()
            .gap_3()
            .child(
                h_flex().child(
                    WorkspaceSwitcher::new("gallery-switcher", &self.switcher.switcher).trigger(
                        Button::new("gallery-switcher-trigger")
                            .ghost()
                            .icon(Icon::new(IconName::Folder).small())
                            .label(name)
                            .dropdown_caret(true),
                    ),
                ),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(palette.fg_subtle)
                    .child(
                        "Opens downwards. Type to filter the recents, Up and Down to move, Enter \
                         to open, Escape clears the filter and then closes. The X of a row takes \
                         it off the list; with nothing typed each group shows five.",
                    ),
            )
    }
}
