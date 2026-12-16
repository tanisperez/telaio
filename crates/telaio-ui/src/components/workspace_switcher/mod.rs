//! [`WorkspaceSwitcher`]: the popover of a title bar button that says what is open and lists the
//! recent folders and files to switch to. In ted it is the switcher of the title bar (ted #139).
//! The component reads no file and keeps no list: the app gives it the paths, the labels and the
//! actions, and acts on its [`SwitcherEvent`]s.
//!
//! ```text
//! +----------------------------------------------+
//! | (search) filter                              |  fixed at the top, filters the recents
//! | FOLDER                                       |  where what is open lives, and its actions
//! | ~/dev/ted                                    |
//! | (copy) Copy path                 Ctrl+Alt+C  |
//! |----------------------------------------------|
//! | RECENT FOLDERS                               |  a group: its label and its paths
//! | (check) ted                          Open    |  the open one
//! |         ~/dev                                |
//! | (folder) telaio                        (X)   |  any other: opens on click, X forgets it
//! |----------------------------------------------|
//! | (file) Open file...                  Ctrl+O  |  the footer actions, fixed at the bottom
//! +----------------------------------------------+
//! ```
//!
//! Up and Down move the active row and Enter opens it. Escape clears the filter, then closes.
//! With no text in the filter each group shows its first [`SHOWN_UNFILTERED`] paths; typing
//! searches all of them.
//!
//! ```ignore
//! let switcher = cx.new(|cx| WorkspaceSwitcherState::new(window, cx));
//! switcher.update(cx, |switcher, cx| {
//!     switcher.set_groups(vec![SwitcherGroup::folders("Recent folders", folders)], cx);
//!     switcher.set_footer(vec![SwitcherAction::new("open-folder", IconName::FolderOpen, "Open folder...", "Ctrl+Shift+O")], cx);
//! });
//! cx.subscribe_in(&switcher, window, |this, _, event: &SwitcherEvent, window, cx| { /* ... */ }).detach();
//! // In render:
//! WorkspaceSwitcher::new("switcher", &switcher).trigger(Button::new("open").label("ted"))
//! ```

mod filter;

use std::path::{Path, PathBuf};

use gpui_kit::IntoElement;
use gpui_kit::assets::IconName;
use gpui_kit::base::actions::Cancel;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;

pub use filter::{
    SHOWN_UNFILTERED, SwitcherMatch, display_name, filter, shorten_path, shown_path, step,
};

use crate::components::{SectionLabel, edit_menu_area, no_input_menu};
use crate::metrics::{
    RADIUS_MD, SWITCHER_ACTION_ROW_HEIGHT, SWITCHER_FILTER_HEIGHT, SWITCHER_FILTER_MARGINS,
    SWITCHER_FORGET_SIZE, SWITCHER_ROW_HEIGHT, SWITCHER_SCROLLBAR_GUTTER, SWITCHER_WIDTH,
    SWITCHER_WINDOW_MARGIN,
};
use crate::{Palette, PaletteExt};

/// A one line action of the switcher: an icon, its label and its shortcut. Choosing it closes
/// the switcher and emits [`SwitcherEvent::Action`] with its id.
#[derive(Clone, PartialEq)]
pub struct SwitcherAction {
    pub id: SharedString,
    pub icon: IconName,
    pub label: SharedString,
    pub hint: SharedString,
}

impl SwitcherAction {
    pub fn new(
        id: impl Into<SharedString>,
        icon: IconName,
        label: impl Into<SharedString>,
        hint: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            icon,
            label: label.into(),
            hint: hint.into(),
        }
    }
}

/// Where what is open lives, at the top of the switcher while nothing is typed: a heading, the
/// full path and its actions (Copy path, Show in file manager).
#[derive(Clone, PartialEq)]
pub struct SwitcherLocation {
    pub heading: SharedString,
    pub path: PathBuf,
    pub actions: Vec<SwitcherAction>,
}

/// A group of recents: a label over them, and whether they are folders (their icon, and the path
/// under the name: a folder's own, a file's folder).
#[derive(Clone, PartialEq)]
pub struct SwitcherGroup {
    pub label: SharedString,
    pub folders: bool,
    pub paths: Vec<PathBuf>,
}

impl SwitcherGroup {
    pub fn folders(label: impl Into<SharedString>, paths: Vec<PathBuf>) -> Self {
        Self {
            label: label.into(),
            folders: true,
            paths,
        }
    }

    pub fn files(label: impl Into<SharedString>, paths: Vec<PathBuf>) -> Self {
        Self {
            label: label.into(),
            folders: false,
            paths,
        }
    }
}

/// What the switcher tells the app. It has closed by then, except for `Forget`.
#[derive(Debug, Clone, PartialEq)]
pub enum SwitcherEvent {
    /// A recent was chosen, with a click or with Enter. Never the open one.
    Open(PathBuf),
    /// The X of a recent: the app takes it off its list and gives the switcher the new groups.
    Forget(PathBuf),
    /// An action of the location block or of the footer, by its id.
    Action(SharedString),
}

/// One row of the list as the filter leaves it.
struct Row {
    /// The group it belongs to, an index in the groups.
    group: usize,
    folder: bool,
    path: PathBuf,
    found: SwitcherMatch,
}

/// The switcher's data and its filter. Create it once with [`WorkspaceSwitcherState::new`], keep
/// it, fill it with the setters and render it with [`WorkspaceSwitcher`].
pub struct WorkspaceSwitcherState {
    input: Entity<InputState>,
    open: bool,
    /// The row Enter opens, an index in the filtered list.
    active: Option<usize>,
    scroll: ScrollHandle,
    placeholder: SharedString,
    /// What is open, marked with a check and never opened again.
    current: Option<PathBuf>,
    location: Option<SwitcherLocation>,
    groups: Vec<SwitcherGroup>,
    footer: Vec<SwitcherAction>,
    _input_subscription: Subscription,
}

impl EventEmitter<SwitcherEvent> for WorkspaceSwitcherState {}

impl WorkspaceSwitcherState {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        // Typing filters the recents, and the first one that matches becomes the active row.
        let subscription =
            cx.subscribe(&input, |this: &mut Self, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let typed = !input.read(cx).value().trim().is_empty();
                    this.active = typed.then_some(0);
                    this.scroll.set_offset(point(px(0.0), px(0.0)));
                    cx.notify();
                }
            });
        Self {
            input,
            open: false,
            active: None,
            scroll: ScrollHandle::new(),
            placeholder: SharedString::default(),
            current: None,
            location: None,
            groups: Vec::new(),
            footer: Vec::new(),
            _input_subscription: subscription,
        }
    }

    /// The filter's placeholder (applied each time the switcher opens).
    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>) {
        self.placeholder = placeholder.into();
    }

    /// What is open: its recent row shows a check and does not open again.
    ///
    /// The setters repaint only when the value changes, so the app may call them on every render
    /// of its own to keep the switcher up to date.
    pub fn set_current(&mut self, current: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.current != current {
            self.current = current;
            cx.notify();
        }
    }

    /// The location block at the top, or none.
    pub fn set_location(&mut self, location: Option<SwitcherLocation>, cx: &mut Context<Self>) {
        if self.location != location {
            self.location = location;
            cx.notify();
        }
    }

    /// The groups of recents, in order. Keeps the filter; the active row starts again.
    pub fn set_groups(&mut self, groups: Vec<SwitcherGroup>, cx: &mut Context<Self>) {
        if self.groups != groups {
            self.groups = groups;
            self.active = None;
            cx.notify();
        }
    }

    /// The actions at the bottom, always shown.
    pub fn set_footer(&mut self, footer: Vec<SwitcherAction>, cx: &mut Context<Self>) {
        if self.footer != footer {
            self.footer = footer;
            cx.notify();
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens the switcher at the top, with an empty filter, no active row and the focus in the
    /// filter.
    ///
    /// The popover moves the focus into the filter itself. Focusing it here first would make the
    /// popover remember the filter as the focus to give back, so closing it with Escape after the
    /// app's shortcut opened it left the window with no focus at all (ted #146).
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = self.placeholder.clone();
        self.input.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx);
            input.set_value("", window, cx);
        });
        self.active = None;
        self.scroll.set_offset(point(px(0.0), px(0.0)));
        self.open = true;
        cx.notify();
    }

    /// Closes the switcher. Emits nothing.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.open {
            self.open = false;
            cx.notify();
        }
    }

    /// Opens it when closed and closes it when open, as the app's shortcut.
    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.open {
            true => self.close(cx),
            false => self.open(window, cx),
        }
    }

    fn query(&self, cx: &App) -> SharedString {
        self.input.read(cx).value()
    }

    /// The recents the filter leaves, group after group.
    fn rows(&self, cx: &App) -> Vec<Row> {
        let query = self.query(cx);
        let home = std::env::home_dir();
        self.groups
            .iter()
            .enumerate()
            .flat_map(|(index, group)| {
                filter(&group.paths, group.folders, &query, home.as_deref())
                    .into_iter()
                    .map(move |found| Row {
                        group: index,
                        folder: group.folders,
                        path: group.paths[found.index].clone(),
                        found,
                    })
            })
            .collect()
    }

    /// Closes and tells the app a recent was chosen, unless it is the open one.
    fn choose(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.close(cx);
        if self.current.as_deref() != Some(path.as_path()) {
            cx.emit(SwitcherEvent::Open(path));
        }
    }

    fn action(&mut self, id: SharedString, cx: &mut Context<Self>) {
        self.close(cx);
        cx.emit(SwitcherEvent::Action(id));
    }

    /// Up and Down move the active row and Enter opens it.
    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "up" | "down" => {
                let count = self.rows(cx).len();
                let forward = event.keystroke.key == "down";
                self.active = step(self.active, count, forward);
            }
            "enter" => {
                let rows = self.rows(cx);
                if let Some(row) = self.active.and_then(|active| rows.into_iter().nth(active)) {
                    self.choose(row.path, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The filter: a search icon and the text field. Its border turns to the accent once it has
    /// text.
    fn render_filter(&self, palette: &Palette, cx: &App) -> impl IntoElement {
        let typed = !self.query(cx).is_empty();
        h_flex()
            .h(px(SWITCHER_FILTER_HEIGHT))
            .mx(px(2.0))
            .mt(px(2.0))
            .mb(px(SWITCHER_FILTER_MARGINS - 2.0))
            .px(px(10.0))
            .gap_2()
            .items_center()
            .rounded(px(RADIUS_MD - 1.0))
            .bg(palette.bg)
            .border_1()
            .border_color(if typed {
                palette.accent
            } else {
                palette.border_strong
            })
            .child(
                Icon::new(IconName::Search)
                    .small()
                    .text_color(palette.fg_muted),
            )
            .child(
                edit_menu_area(&self.input).flex_1().child(
                    Input::new(&self.input)
                        .context_menu(no_input_menu())
                        .appearance(false)
                        .p_0(),
                ),
            )
    }

    /// A recent: its name over its path, with what matched the filter in the accent color. The
    /// open one has a check and says so; any other opens on click and has the X that forgets it.
    /// The active row, the one Enter opens, has the hover background and says Enter.
    fn render_row(
        &self,
        index: usize,
        row: &Row,
        home: Option<&Path>,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let selected = self.current.as_deref() == Some(row.path.as_path());
        let active = self.active == Some(index);
        let leading = match (selected, row.folder) {
            (true, _) => Icon::new(IconName::Check)
                .small()
                .text_color(palette.accent_text),
            (false, true) => Icon::new(IconName::Folder)
                .small()
                .text_color(palette.fg_muted),
            (false, false) => Icon::new(IconName::FileText)
                .small()
                .text_color(palette.fg_muted),
        };
        let label = |text: SharedString| {
            div()
                .flex_none()
                .px_2()
                .text_size(px(11.0))
                .text_color(palette.fg_subtle)
                .child(text)
                .into_any_element()
        };
        let trailing = if selected {
            label(t!("telaio.switcher.current").into_owned().into())
        } else if active {
            label(t!("telaio.switcher.enter").into_owned().into())
        } else {
            let (fg, hover, pressed) = (palette.fg, palette.hover, palette.pressed);
            let tooltip = SharedString::from(t!("telaio.switcher.forget").into_owned());
            let path = row.path.clone();
            div()
                .id(("switcher-forget", index))
                .flex_none()
                .size(px(SWITCHER_FORGET_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(RADIUS_MD - 2.0))
                .cursor_pointer()
                .text_color(palette.fg_subtle)
                .hover(move |style| style.bg(hover).text_color(fg))
                .active(move |style| style.bg(pressed).text_color(fg))
                .child(Icon::new(IconName::X).with_size(px(14.0)))
                .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
                .on_click(cx.listener(move |switcher, _, _, cx| {
                    // The row under the button opens the recent on click: keep it out.
                    cx.stop_propagation();
                    switcher.active = None;
                    cx.emit(SwitcherEvent::Forget(path.clone()));
                }))
                .into_any_element()
        };
        let (hover, pressed, accent) = (palette.hover, palette.pressed, palette.accent_text);
        let path = row.path.clone();
        h_flex()
            .id(("switcher-recent", index))
            .h(px(SWITCHER_ROW_HEIGHT))
            .items_center()
            .gap(px(10.0))
            .pl_2()
            .pr_1()
            .rounded(px(RADIUS_MD - 2.0))
            .cursor_pointer()
            .when(selected, |row| row.bg(palette.list_active))
            .when(!selected && active, |row| row.bg(hover))
            .when(!selected, |row| {
                row.hover(move |style| style.bg(hover))
                    .active(move |style| style.bg(pressed))
            })
            .child(leading)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.0))
                    .child(div().truncate().text_color(palette.fg).child(highlighted(
                        &display_name(&row.path),
                        &row.found.name,
                        accent,
                    )))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.5))
                            .text_color(palette.fg_subtle)
                            .child(highlighted(
                                &shown_path(&row.path, row.folder, home),
                                &row.found.path,
                                accent,
                            )),
                    ),
            )
            .child(trailing)
            .on_click(cx.listener(move |switcher, _, _, cx| switcher.choose(path.clone(), cx)))
    }

    /// A one line action: an icon, its label and its shortcut.
    fn render_action(
        &self,
        action: &SwitcherAction,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (hover, pressed) = (palette.hover, palette.pressed);
        let id = action.id.clone();
        h_flex()
            .id(ElementId::Name(
                format!("switcher-action-{}", action.id).into(),
            ))
            .h(px(SWITCHER_ACTION_ROW_HEIGHT))
            .items_center()
            .gap(px(10.0))
            .px_2()
            .rounded(px(RADIUS_MD - 2.0))
            .cursor_pointer()
            .text_color(palette.fg)
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(pressed))
            .child(Icon::new(action.icon).small().text_color(palette.fg_muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(action.label.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.0))
                    .text_color(palette.fg_subtle)
                    .child(action.hint.clone()),
            )
            .on_click(cx.listener(move |switcher, _, _, cx| switcher.action(id.clone(), cx)))
    }
}

impl Render for WorkspaceSwitcherState {
    /// The filter at the top, the actions of the footer at the bottom, and between them the
    /// location block and the groups, which scroll instead of running past the window. While the
    /// filter has text only the recents that match show, and the location block hides.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let query = self.query(cx);
        let filtering = !query.trim().is_empty();
        let rows = self.rows(cx);
        let home = std::env::home_dir();

        let mut column = v_flex().pr(px(SWITCHER_SCROLLBAR_GUTTER));
        // A line between blocks, never after the last one: the footer has its own.
        let mut blocks = 0;
        if let Some(location) = self.location.clone().filter(|_| !filtering) {
            column = column.child(location_heading(&location, &palette));
            for action in &location.actions {
                column = column.child(self.render_action(action, &palette, cx));
            }
            blocks += 1;
        }
        for (group_index, group) in self.groups.iter().enumerate() {
            let shown: Vec<usize> = (0..rows.len())
                .filter(|row| rows[*row].group == group_index)
                .collect();
            if shown.is_empty() {
                continue;
            }
            if blocks > 0 {
                column = column.child(separator(&palette));
            }
            blocks += 1;
            column = column.child(
                div()
                    .px_2()
                    .pt(px(6.0))
                    .pb(px(4.0))
                    .child(SectionLabel::new(group.label.clone())),
            );
            for row in shown {
                let element = self.render_row(row, &rows[row], home.as_deref(), &palette, cx);
                column = column.child(element);
            }
        }
        if filtering && rows.is_empty() {
            column = column.child(
                div()
                    .px_2()
                    .py(px(18.0))
                    .text_center()
                    .text_color(palette.fg_muted)
                    .child(t!("telaio.switcher.no_match", query = query.trim()).into_owned()),
            );
        }
        let mut footer = v_flex().child(separator(&palette));
        for action in &self.footer {
            footer = footer.child(self.render_action(action, &palette, cx));
        }
        let footer_height = self.footer.len() as f32 * SWITCHER_ACTION_ROW_HEIGHT;
        let max_height = window.viewport_size().height
            - px(SWITCHER_WINDOW_MARGIN
                + SWITCHER_FILTER_HEIGHT
                + SWITCHER_FILTER_MARGINS
                + footer_height);
        v_flex()
            .text_sm()
            // Before the filter's own keys: Up, Down and Enter drive the list.
            .capture_key_down(cx.listener(|switcher, event, _, cx| switcher.key(event, cx)))
            // Escape (the popover's Cancel) clears the filter first; with no text it lets the
            // popover close.
            .on_action(cx.listener(|switcher, _: &Cancel, window, cx| {
                if switcher.query(cx).is_empty() {
                    cx.propagate();
                } else {
                    switcher
                        .input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                }
            }))
            .child(self.render_filter(&palette, cx))
            .child(
                div()
                    .relative()
                    .child(
                        div()
                            .id("switcher-list")
                            .max_h(max_height)
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .child(column),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .child(Scrollbar::vertical(&self.scroll)),
                    ),
            )
            .child(footer)
    }
}

/// Keeps the view that renders the switcher up to date: it can be closed from the app or by the
/// user, and the popover reads its open state while rendering.
struct OpenObserver {
    _subscription: Subscription,
}

/// The popover of a [`WorkspaceSwitcherState`] below a trigger, such as gpui-kit's `Button`. A
/// click on the trigger opens and closes it.
#[derive(IntoElement)]
pub struct WorkspaceSwitcher {
    id: ElementId,
    state: Entity<WorkspaceSwitcherState>,
    trigger: Option<Box<dyn FnOnce(Popover) -> Popover>>,
}

impl WorkspaceSwitcher {
    /// A switcher for `state`. `id` must be unique among the elements of the parent view.
    pub fn new(id: impl Into<ElementId>, state: &Entity<WorkspaceSwitcherState>) -> Self {
        Self {
            id: id.into(),
            state: state.clone(),
            trigger: None,
        }
    }

    /// The element that opens the switcher and that the popover is anchored to.
    pub fn trigger<T>(mut self, trigger: T) -> Self
    where
        T: Selectable + IntoElement + 'static,
    {
        self.trigger = Some(Box::new(move |popover| popover.trigger(trigger)));
        self
    }
}

impl RenderOnce for WorkspaceSwitcher {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = self.state;
        let parent = window.current_view();
        let observed = state.clone();
        window.use_keyed_state((self.id.clone(), "observer"), cx, move |_, cx| {
            let mut was_open = observed.read(cx).is_open();
            OpenObserver {
                _subscription: cx.observe(&observed, move |_, state, cx| {
                    let open = state.read(cx).is_open();
                    if open != was_open {
                        was_open = open;
                        let app: &mut App = cx;
                        app.notify(parent);
                    }
                }),
            }
        });
        let (open, focus) = {
            let switcher = state.read(cx);
            (switcher.is_open(), switcher.input.read(cx).focus_handle(cx))
        };
        let changed = state.clone();
        let content = state.clone();
        let popover = Popover::new(self.id)
            .w(px(SWITCHER_WIDTH))
            .p(px(6.0))
            .open(open)
            .track_focus(&focus)
            .on_open_change(move |open, window, cx| {
                changed.update(cx, |switcher, cx| match *open {
                    true => switcher.open(window, cx),
                    false => switcher.close(cx),
                });
            })
            .content(move |_, _, _| content.clone());
        match self.trigger {
            Some(trigger) => trigger(popover),
            None => popover,
        }
    }
}

/// The location block's heading and full path, truncated.
fn location_heading(location: &SwitcherLocation, palette: &Palette) -> impl IntoElement + use<> {
    v_flex()
        .px_2()
        .py(px(6.0))
        .gap(px(3.0))
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.fg_subtle)
                .child(location.heading.clone()),
        )
        .child(
            div()
                .truncate()
                .text_size(px(11.5))
                .text_color(palette.fg_muted)
                .child(location.path.display().to_string()),
        )
}

/// The line between the blocks.
fn separator(palette: &Palette) -> impl IntoElement + use<> {
    div().h(px(1.0)).my(px(5.0)).mx(px(2.0)).bg(palette.border)
}

/// `text` with the chars at `positions` (char indices) in `color`.
fn highlighted(text: &str, positions: &[usize], color: Hsla) -> AnyElement {
    let runs: Vec<(std::ops::Range<usize>, HighlightStyle)> = text
        .char_indices()
        .enumerate()
        .filter(|(char_index, _)| positions.contains(char_index))
        .map(|(_, (start, character))| {
            (
                start..start + character.len_utf8(),
                HighlightStyle {
                    color: Some(color),
                    ..Default::default()
                },
            )
        })
        .collect();
    StyledText::new(text.to_string())
        .with_highlights(runs)
        .into_any_element()
}
