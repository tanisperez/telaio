//! [`CommandPalette`]: the palette at the top of the window (`Ctrl K`), with a search field, groups
//! of rows ranked as the user types, and the keys to move, open and close at the bottom. A palette
//! with modes (`@` for symbols, say) gives its own keys and a note for each with
//! [`CommandPalette::hints_with`], so there is always one bar of hints.
//!
//! Built on gpui-kit's `Command`, with its own matching turned off (`filterable(false)`): the app
//! ranks its rows with [`fuzzy`] and hands them over already grouped. [`CommandPalette::open`]
//! opens the dialog, creates the field and the list's state, and calls the app's `render` on
//! every repaint with their [`PaletteHandles`]; the app reads the query, builds its groups on
//! [`palette_list`] and maps `on_confirm`'s `IndexPath` back to its own items. The rows are
//! drawn with [`palette_row`], [`icon_leading`] and [`highlighted`], so every app's palette looks
//! the same.
//!
//! ```ignore
//! CommandPalette::new(placeholder).open(window, cx, move |handles, _, cx| {
//!     let query = handles.query(cx);
//!     let ranked = fuzzy::rank_labels(&query, &labels);
//!     let mut group = CommandGroup::new().label("Actions");
//!     for found in &ranked {
//!         let label = labels[found.index].clone();
//!         let positions = found.positions.clone();
//!         group = group.item(CommandItem::new().child(move |_, cx| {
//!             palette_row(icon_leading(IconName::Settings, cx), highlighted(&label, &positions, cx), None, cx)
//!         }));
//!     }
//!     palette_list(handles, cx).group(group).on_confirm(...).into_any_element()
//! });
//! ```

pub mod fuzzy;

use std::rc::Rc;

use gpui_kit::component::command::{Command, CommandState};
use gpui_kit::component::input::{Input, InputEvent, InputState, Position};
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;

use crate::PaletteExt;
use crate::components::{
    MODAL_INNER_RADIUS, ModalPlacement, edit_menu_area, framed_dialog, modal_hints, no_input_menu,
};

/// Width of the palette.
pub const PALETTE_WIDTH: f32 = 560.0;
/// Most height of the list under the search field.
pub const PALETTE_LIST_HEIGHT: f32 = 480.0;
/// Room between the list and the card's bottom edge or the hints bar.
const PALETTE_BOTTOM_PADDING: f32 = 8.0;
/// Height of the search row: `Command`'s own field cannot be resized, so the palette draws one.
const SEARCH_ROW_HEIGHT: f32 = 50.0;
/// Text size of the search field, larger than the UI font: it is the palette's main control.
const SEARCH_TEXT_SIZE: f32 = 15.0;
/// Right margin of a row's shortcut, so the list's scrollbar does not cover it.
const SCROLLBAR_CLEARANCE: f32 = 6.0;
/// Width of the column of a row's leading icon or marker.
pub const LEADING_WIDTH: f32 = 14.0;

/// The field and the list state of an open palette, for the app's `render`.
#[derive(Clone)]
pub struct PaletteHandles {
    /// The list's state: its query and its selection.
    pub command: Entity<CommandState>,
    /// The search field.
    pub input: Entity<InputState>,
    hints: bool,
}

impl PaletteHandles {
    /// What is typed in the search field.
    pub fn query(&self, cx: &App) -> SharedString {
        self.input.read(cx).value()
    }

    /// Replaces the query, as if typed, with the cursor at its end.
    pub fn set_query(&self, query: &str, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| {
            input.set_value(query.to_string(), window, cx)
        });
        let end = query.encode_utf16().count() as u32;
        self.input.update(cx, |input, cx| {
            input.set_cursor_position(Position::new(0, end), window, cx)
        });
    }
}

type QueryHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type CloseHandler = Rc<dyn Fn(&mut Window, &mut App)>;
type HintsHandler = Rc<dyn Fn(&PaletteHandles, &App) -> PaletteHints>;

/// What the hints bar at the bottom of a palette shows: keys with what they do and, at its right,
/// an optional note that is not a key (how many files are indexed, say).
#[derive(Clone, Debug, PartialEq)]
pub struct PaletteHints {
    /// Each key, as written on its keycap, and what it does.
    pub keys: Vec<(SharedString, SharedString)>,
    /// A plain text at the right end of the bar.
    pub note: Option<SharedString>,
}

impl PaletteHints {
    /// The keys of a plain palette: arrows to navigate, Enter to open, Escape to close.
    pub fn standard() -> Self {
        Self::new([
            ("↑↓", t!("telaio.hints.navigate")),
            ("↵", t!("telaio.hints.open")),
            ("Esc", t!("telaio.hints.close")),
        ])
    }

    /// The given keys, with no note.
    pub fn new<K, L>(keys: impl IntoIterator<Item = (K, L)>) -> Self
    where
        K: Into<SharedString>,
        L: Into<SharedString>,
    {
        Self {
            keys: keys
                .into_iter()
                .map(|(key, label)| (key.into(), label.into()))
                .collect(),
            note: None,
        }
    }

    /// Adds `note` at the right end of the bar.
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }
}

/// A command palette to open. See the module documentation.
pub struct CommandPalette {
    placeholder: SharedString,
    query: String,
    hints: bool,
    hints_with: Option<HintsHandler>,
    on_query: Option<QueryHandler>,
    on_close: Option<CloseHandler>,
}

impl CommandPalette {
    /// A palette whose empty search field shows `placeholder`.
    pub fn new(placeholder: impl Into<SharedString>) -> Self {
        Self {
            placeholder: placeholder.into(),
            query: String::new(),
            hints: true,
            hints_with: None,
            on_query: None,
            on_close: None,
        }
    }

    /// Opens with `query` typed, the cursor at its end: `@` for the symbols of a file, say.
    pub fn query(mut self, query: impl Into<String>) -> Self {
        self.query = query.into();
        self
    }

    /// Whether the bar with the keys to move, open and close shows at the bottom. On by default.
    pub fn hints(mut self, hints: bool) -> Self {
        self.hints = hints;
        self
    }

    /// What the hints bar shows, asked on every repaint: the keys and note of the mode the query
    /// is in. Without it the bar shows [`PaletteHints::standard`].
    pub fn hints_with(
        mut self,
        hints: impl Fn(&PaletteHandles, &App) -> PaletteHints + 'static,
    ) -> Self {
        self.hints_with = Some(Rc::new(hints));
        self
    }

    /// Runs on every change of the query, and once at opening with a non empty one: to start a
    /// ranking in the background, say. The list's own query follows the field without it.
    pub fn on_query(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_query = Some(Rc::new(handler));
        self
    }

    /// Runs when the palette closes, by a confirm, Escape or a click outside.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// Opens the palette, with the focus in its field, and returns its handles. `render` builds
    /// the list on every repaint, usually from [`palette_list`]. Does nothing and returns `None`
    /// while another dialog is open, so the shortcut never stacks a second one.
    pub fn open(
        self,
        window: &mut Window,
        cx: &mut App,
        render: impl Fn(&PaletteHandles, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Option<PaletteHandles> {
        if window.has_active_dialog(cx) {
            return None;
        }
        let command = cx.new(|cx| CommandState::new(window, cx));
        let placeholder = self.placeholder.clone();
        let query = self.query.clone();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(query)
        });
        let handles = PaletteHandles {
            command: command.clone(),
            input: input.clone(),
            hints: self.hints,
        };
        if !self.query.is_empty() {
            command.update(cx, |state, cx| {
                state.set_query(SharedString::from(self.query.clone()), window, cx)
            });
            if let Some(on_query) = &self.on_query {
                on_query(&self.query, window, cx);
            }
        }
        // Typing drives the list's query, which resets its selection, and the app's handler.
        let on_query = self.on_query.clone();
        let subscription = window.subscribe(&input, cx, {
            let command = command.clone();
            move |input, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = input.read(cx).value();
                    if let Some(on_query) = &on_query {
                        on_query(&query, window, cx);
                    }
                    command.update(cx, |state, cx| state.set_query(query, window, cx));
                }
            }
        });
        let render = Rc::new(render);
        let on_close = self.on_close.clone();
        let hints_with = self.hints_with.clone();
        let dialog_handles = handles.clone();
        window.open_dialog(cx, move |dialog, window, _cx| {
            // Owned by the dialog, so it ends with it.
            let _ = &subscription;
            let render = render.clone();
            let hints_with = hints_with.clone();
            let handles = dialog_handles.clone();
            // Top anchored, as every well known palette, not centered as Settings.
            let dialog = framed_dialog(
                dialog,
                PALETTE_WIDTH,
                None,
                ModalPlacement::Top {
                    fraction: 0.14,
                    min: 48.0,
                },
                window,
                move |window, cx| {
                    // On a short window the dialog caps the card's height: the list gives up
                    // the room, never the hints bar.
                    v_flex()
                        .flex_1()
                        .min_h_0()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_h_0()
                                .child(render(&handles, window, cx)),
                        )
                        .when(handles.hints, |column| {
                            let hints = match &hints_with {
                                Some(hints_with) => hints_with(&handles, cx),
                                None => PaletteHints::standard(),
                            };
                            column.child(
                                modal_hints(hints.keys, cx).when_some(hints.note, |bar, note| {
                                    bar.child(div().ml_auto().child(note))
                                }),
                            )
                        })
                        .into_any_element()
                },
            );
            match on_close.clone() {
                Some(on_close) => dialog.on_close(move |_, window, cx| on_close(window, cx)),
                None => dialog,
            }
        });
        // After `open_dialog`, which keeps the focus it finds to give it back on close: focusing
        // the field first would make it give the focus back to the field, gone with the dialog.
        let end = self.query.encode_utf16().count() as u32;
        input.update(cx, |state, cx| {
            state.focus(window, cx);
            state.set_cursor_position(Position::new(0, end), window, cx)
        });
        Some(handles)
    }
}

/// The list of an open palette, ready for the app's groups and `on_confirm`: no matching of its
/// own, the search row as its header, "No results" when empty, at most [`PALETTE_LIST_HEIGHT`]
/// tall.
pub fn palette_list(handles: &PaletteHandles, cx: &App) -> Command {
    let palette = cx.palette();
    let input = handles.input.clone();
    let muted = palette.fg_muted;
    // The list paints its own background, down to the card's edge or the hints bar, so no strip
    // of another color shows under it.
    let command = Command::new(&handles.command)
        .bordered(false)
        .filterable(false)
        .searchable(false)
        .bg(palette.modal)
        .rounded_t(px(MODAL_INNER_RADIUS))
        .pb(px(PALETTE_BOTTOM_PADDING))
        .flex_1()
        .min_h_0()
        .max_h(px(PALETTE_LIST_HEIGHT))
        .header(move |_, _, cx| search_row(&input, cx))
        .empty(move |_, _, _| {
            div()
                .py_6()
                .w_full()
                .text_center()
                .text_sm()
                .text_color(muted)
                .child(t!("telaio.select.no_results").into_owned())
        });
    match handles.hints {
        true => command,
        false => command.rounded_b(px(MODAL_INNER_RADIUS)),
    }
}

/// The search row: the icon and a borderless field, inside `Command`'s key context, so Up, Down,
/// Enter and Escape typed in it still move, confirm and cancel.
fn search_row(input: &Entity<InputState>, cx: &App) -> AnyElement {
    h_flex()
        .flex_none()
        .h(px(SEARCH_ROW_HEIGHT))
        .px_4()
        .gap(px(10.0))
        .items_center()
        .child(
            Icon::new(IconName::Search)
                .size(px(15.0))
                .text_color(cx.palette().fg_subtle),
        )
        .child(
            edit_menu_area(input).flex_1().min_w_0().child(
                Input::new(input)
                    .context_menu(no_input_menu())
                    .appearance(false)
                    .text_size(px(SEARCH_TEXT_SIZE))
                    .flex_1()
                    .p_0(),
            ),
        )
        .into_any_element()
}

/// One row of the palette: `leading` (an icon, a badge, a marker), the `label` taking the room
/// left, and the `shortcut` at the right in the mono font.
pub fn palette_row(
    leading: impl IntoElement,
    label: impl IntoElement,
    shortcut: Option<SharedString>,
    cx: &App,
) -> AnyElement {
    let palette = cx.palette();
    let mono = cx.theme().mono_font_family.clone();
    h_flex()
        .w_full()
        .items_center()
        .gap(px(8.0))
        .child(leading)
        .child(div().flex_1().min_w_0().truncate().child(label))
        .children(shortcut.map(|shortcut| {
            div()
                .flex_none()
                .mr(px(SCROLLBAR_CLEARANCE))
                .font_family(mono)
                .text_size(px(10.5))
                .text_color(palette.fg_subtle)
                .child(shortcut)
        }))
        .into_any_element()
}

/// The leading column of an action's row: its icon, small and muted, centered in
/// [`LEADING_WIDTH`].
pub fn icon_leading(icon: impl Into<Icon>, cx: &App) -> AnyElement {
    div()
        .flex_none()
        .w(px(LEADING_WIDTH))
        .flex()
        .justify_center()
        .child(icon.into().small().text_color(cx.palette().fg_muted))
        .into_any_element()
}

/// `text` with the chars at `positions` (char indices, as [`fuzzy`] gives them; those past its
/// end are ignored) in `accent_text`.
pub fn highlighted(text: &str, positions: &[usize], cx: &App) -> AnyElement {
    highlighted_with(text, positions, cx.palette().accent_text)
}

/// [`highlighted`] in `color`.
pub fn highlighted_with(text: &str, positions: &[usize], color: Hsla) -> AnyElement {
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

#[cfg(test)]
mod tests {
    use super::PaletteHints;

    #[test]
    fn hints_keep_their_keys_in_order_and_the_note() {
        let hints = PaletteHints::new([("↑↓", "browse"), ("↵", "go")]).note("12 files");
        assert_eq!(hints.keys.len(), 2);
        assert_eq!(hints.keys[0].0.as_ref(), "↑↓");
        assert_eq!(hints.keys[1].1.as_ref(), "go");
        assert_eq!(hints.note.as_deref(), Some("12 files"));
        assert_eq!(PaletteHints::standard().keys.len(), 3);
        assert_eq!(PaletteHints::standard().note, None);
    }
}
