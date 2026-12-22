//! [`DocumentTab`] and [`DocumentTabs`]: the strip of open documents above an editor.
//!
//! Custom element, for the same reason as [`super::underline_tabs::UnderlineTabs`]: the active
//! tab's inset accent line needs an explicit `BoxShadow`, and the design's colors (transparent
//! or `bg` background, `fg`/`fg_muted` text) are simplest to pin directly from the palette on a
//! plain `div` row. The dirty dot / hover-reveals-close-`x` behavior uses gpui's `group_hover`,
//! toggling opacity between the two rather than swapping elements.
//!
//! Tabs reorder by dragging, like any editor: dropping a tab on another puts it in that tab's
//! place (an accent line on the side it will land), dropping it on the bar's empty space moves it
//! to the end. The bar only reports the move ([`DocumentTabs::on_reorder`]).
//!
//! When the tabs do not fit, the row scrolls horizontally (the mouse wheel too: gpui turns the
//! vertical wheel into a horizontal scroll on a row that only scrolls on x) and, on the right,
//! outside the scrolled area, the bar shows a left arrow, a right arrow and a button that lists
//! every tab. The suffix stays right after the tabs, outside the scrolled area, so it is always
//! visible: next to the last tab while they fit, at the edge of the visible tabs once they
//! overflow.
//!
//! The strip keeps its scroll state itself, in a keyed entity of the window
//! ([`Window::use_keyed_state`]), so the caller passes nothing but the tabs. Whether the tabs
//! overflow is read from the scroll handle after layout; the bar draws one frame behind a layout
//! change, so a zero sized canvas checks at paint time whether what was drawn still matches and
//! asks for one more frame only when it does not (no timers, and an idle window stays idle).

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::IntoElement;
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use rust_i18n::t;

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::{IconButton, OpenOnClickExt as _};
use crate::PaletteExt;
use crate::metrics::{
    DOCUMENT_TAB_CLOSE_SHIFT, DOCUMENT_TAB_DETAIL_TEXT_SIZE, DOCUMENT_TABS_CONTROLS_WIDTH,
    DOCUMENT_TABS_HEIGHT, DOCUMENT_TABS_SUFFIX_PADDING, RADIUS_SM,
};

/// One open tab.
pub struct DocumentTab {
    icon: Option<Icon>,
    icon_color: Option<Hsla>,
    prefix: Option<Prefix>,
    label: SharedString,
    detail: Option<SharedString>,
    dirty: bool,
    selected: bool,
    tooltip: Option<SharedString>,
    on_click: Option<TabHandler>,
    on_close: Option<TabHandler>,
    context_menu: Option<MenuBuilder>,
    drops: Vec<DropTarget>,
}

/// Builds a tab's right-click menu, when it opens.
type MenuBuilder = Rc<dyn Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu>;

/// Makes a tab take what is dropped on it, lit with the color while it is over it.
type DropTarget = Box<dyn FnOnce(Stateful<Div>, Hsla) -> Stateful<Div>>;

/// A tab click handler, factored out because clippy's `type_complexity` flags the inline form.
type TabHandler = Rc<dyn Fn(&mut Window, &mut App)>;
/// Builds the element before a tab's label, once per render and once for the drag preview.
type Prefix = Rc<dyn Fn() -> AnyElement>;
/// A reorder handler, called with the dragged tab's index and the index it moves to.
type ReorderHandler = Rc<dyn Fn(usize, usize, &mut Window, &mut App)>;

/// The value carried while a tab is dragged, also rendered as the preview under the pointer.
#[derive(Clone)]
struct DraggedTab {
    index: usize,
    prefix: Option<Prefix>,
    label: SharedString,
    detail: Option<SharedString>,
}

impl Render for DraggedTab {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        h_flex()
            .h(px(DOCUMENT_TABS_HEIGHT))
            .items_center()
            .gap(px(6.0))
            .px_3()
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(palette.border_strong)
            .bg(palette.bg)
            .shadow(palette.shadow.clone())
            .opacity(0.9)
            .text_size(px(13.0))
            .text_color(palette.fg)
            .children(self.prefix.as_ref().map(|prefix| prefix()))
            .child(self.label.clone())
            .children(
                self.detail
                    .clone()
                    .map(|detail| tab_detail(detail, palette.fg_subtle)),
            )
    }
}

/// The detail text after a tab's label.
fn tab_detail(detail: SharedString, color: Hsla) -> Div {
    div()
        .text_size(px(DOCUMENT_TAB_DETAIL_TEXT_SIZE))
        .text_color(color)
        .child(detail)
}

impl DocumentTab {
    /// A new tab labeled `label` (a file name, for example).
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            icon: None,
            icon_color: None,
            prefix: None,
            label: label.into(),
            detail: None,
            dirty: false,
            selected: false,
            tooltip: None,
            on_click: None,
            on_close: None,
            context_menu: None,
            drops: Vec::new(),
        }
    }

    /// Sets a leading icon (for example `gauge` for a load test tab).
    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Colors the leading icon, `fg_subtle` by default (the welcome tab's house is `accent_text`).
    pub fn icon_color(mut self, color: Hsla) -> Self {
        self.icon_color = Some(color);
        self
    }

    /// Shows the element `build` returns before the tab's label, after the icon (an app's badge
    /// for the kind of document, for example). It is a builder because the drag preview needs
    /// its own copy of the element.
    pub fn prefix<E: IntoElement>(mut self, build: impl Fn() -> E + 'static) -> Self {
        self.prefix = Some(Rc::new(move || build().into_any_element()));
        self
    }

    /// Shows `detail` after the label in smaller, subtle text, for example what a diff compares
    /// ("Working Tree").
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Marks the tab as having unsaved changes: a filled dot instead of a close `x`, until
    /// hovered.
    pub fn dirty(mut self, dirty: bool) -> Self {
        self.dirty = dirty;
        self
    }

    /// Marks this tab as the active one.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Sets a hover tooltip, for example the full path of the document (the tab's own
    /// label is only its file name).
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// Sets the handler for clicking the tab itself (activates it).
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// The tab's right-click menu, built by `builder` when it opens (Close, Copy path, ...). The
    /// tab is not selected by the right click; the caller's items say which tab they act on.
    pub fn context_menu(
        mut self,
        builder: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> Self {
        self.context_menu = Some(Rc::new(builder));
        self
    }

    /// Takes a `T` dropped on the tab, such as the files of a list. The tab lights up while one
    /// that `accepts` is over it. Called once per type; the tabs of the bar themselves are
    /// [`DocumentTabs::on_reorder`].
    pub fn on_drop_of<T: 'static>(
        mut self,
        accepts: impl Fn(&T, &App) -> bool + 'static,
        handler: impl Fn(&T, &mut Window, &mut App) + 'static,
    ) -> Self {
        let accepts = Rc::new(accepts);
        self.drops.push(Box::new(move |tab, over| {
            let lights = accepts.clone();
            tab.drag_over::<T>(move |style, dragged, _, cx| match lights(dragged, cx) {
                true => style.bg(over),
                false => style,
            })
            .on_drop(move |dragged: &T, window, cx| {
                if accepts(dragged, cx) {
                    cx.stop_propagation();
                    handler(dragged, window, cx);
                }
            })
        }));
        self
    }

    /// Sets the handler for the close button (or the dirty dot, once hovered). A tab without one
    /// cannot be closed: it has no close button, and a middle click does nothing.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }
}

/// How much of the visible width an arrow scrolls, so the last tab seen stays in view.
const PAGE_FRACTION: f32 = 0.9;
/// Layout values closer than this (in pixels) are the same, to ignore rounding noise.
const EPSILON: f32 = 0.5;
/// The most the tab list menu grows, in pixels, before it scrolls.
const LIST_MENU_MAX_HEIGHT: f32 = 320.0;

/// What the strip shows besides the tabs, derived from the scroll handle after layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StripFlags {
    /// The arrows and the list button are visible: the tabs overflow.
    show_controls: bool,
    can_scroll_left: bool,
    can_scroll_right: bool,
}

impl StripFlags {
    /// No controls, as before the first layout.
    const HIDDEN: Self = Self {
        show_controls: false,
        can_scroll_left: false,
        can_scroll_right: false,
    };

    /// The flags for a scrolled area `viewport` wide, scrolled by `offset` (zero or negative),
    /// that can scroll `max` pixels, while the controls (`controls` wide) `were_shown`.
    ///
    /// The controls take room from the scrolled area, so the test is against the room the tabs
    /// have with the controls hidden: `viewport` plus `controls` when they are shown. Testing
    /// the visible viewport instead would flip the controls on and off for tabs that fit only
    /// without them.
    fn new(offset: f32, max: f32, viewport: f32, controls: f32, were_shown: bool) -> Self {
        let content = viewport + max;
        let room = if were_shown {
            viewport + controls
        } else {
            viewport
        };
        let show_controls = content > room + EPSILON;
        Self {
            show_controls,
            can_scroll_left: show_controls && offset < -EPSILON,
            can_scroll_right: show_controls && -offset < max - EPSILON,
        }
    }

    /// The flags `handle` shows now.
    fn measure(handle: &ScrollHandle, were_shown: bool) -> Self {
        Self::new(
            handle.offset().x.into(),
            handle.max_offset().x.into(),
            handle.bounds().size.width.into(),
            DOCUMENT_TABS_CONTROLS_WIDTH,
            were_shown,
        )
    }
}

/// The scroll offset after an arrow click: one page (about the visible width) towards `forward`
/// or back, clamped to the scrollable range. Offsets are zero or negative.
fn paged_offset(offset: f32, max: f32, viewport: f32, forward: bool) -> f32 {
    let page = viewport * PAGE_FRACTION;
    let target = if forward {
        offset - page
    } else {
        offset + page
    };
    target.clamp(-max.max(0.0), 0.0)
}

/// Whether the tab at `index` fits the scrolled area but is partly out of view, measured with
/// this frame's layout.
fn is_cut(handle: &ScrollHandle, index: usize) -> bool {
    let Some(tab) = handle.bounds_for_item(index) else {
        return false;
    };
    let viewport = handle.bounds();
    let offset = handle.offset().x;
    let epsilon = px(EPSILON);
    tab.size.width <= viewport.size.width
        && (tab.left() + offset < viewport.left() - epsilon
            || tab.right() + offset > viewport.right() + epsilon)
}

/// The state the strip keeps between frames.
struct StripState {
    handle: ScrollHandle,
    /// The selected tab at the last render, to scroll to it only when it changes.
    last_selected: Option<usize>,
    /// What the last render drew.
    flags: StripFlags,
    /// Frames left to check that the newly selected tab is fully in view, see
    /// [`REVEAL_FRAMES`].
    reveal_frames: u8,
}

/// How many frames after a selection change the strip checks that the selected tab is fully in
/// view. gpui scrolls to an item with the sizes of the frame before, so a tab scrolled into view
/// right when the arrows appear (and narrow the scrolled area) ends up cut by them. A few frames
/// are enough for the layout to settle; after that the arrows may scroll the tab out of view.
const REVEAL_FRAMES: u8 = 3;

/// The open-tabs bar: one [`DocumentTab`] per open document, plus the caller's own
/// trailing "+" button (added with [`Self::suffix`]).
#[derive(IntoElement)]
pub struct DocumentTabs {
    id: ElementId,
    items: Vec<DocumentTab>,
    suffix: Option<AnyElement>,
    on_reorder: Option<ReorderHandler>,
    selected_bounds: Option<Rc<Cell<Option<Bounds<Pixels>>>>>,
}

impl DocumentTabs {
    /// An empty tab bar; add tabs with [`Self::item`].
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            items: Vec::new(),
            suffix: None,
            on_reorder: None,
            selected_bounds: None,
        }
    }

    /// Appends one tab.
    pub fn item(mut self, item: DocumentTab) -> Self {
        self.items.push(item);
        self
    }

    /// Makes the tabs draggable: `handler` gets the dragged tab's index and the index it moves to
    /// (`usize::MAX` for "the end", when dropped on the bar's empty space).
    pub fn on_reorder(
        mut self,
        handler: impl Fn(usize, usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_reorder = Some(Rc::new(handler));
        self
    }

    /// Keeps the window bounds of the selected tab in `cell`, as the frame lays it out (`None`
    /// with no selected tab): where to show what the keyboard opens on it, such as its context
    /// menu.
    pub fn selected_bounds(mut self, cell: Rc<Cell<Option<Bounds<Pixels>>>>) -> Self {
        self.selected_bounds = Some(cell);
        self
    }

    /// Sets the trailing element after the last tab (a "+" new document button).
    pub fn suffix(mut self, suffix: impl IntoElement) -> Self {
        self.suffix = Some(suffix.into_any_element());
        self
    }
}

impl RenderOnce for DocumentTabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        let on_reorder = self.on_reorder;
        let bar_reorder = on_reorder.clone();

        let state =
            window.use_keyed_state(ElementId::from((self.id.clone(), "state")), cx, |_, _| {
                StripState {
                    handle: ScrollHandle::new(),
                    last_selected: None,
                    flags: StripFlags::HIDDEN,
                    reveal_frames: 0,
                }
            });
        let selected_index = self.items.iter().position(|item| item.selected);
        let (handle, flags) = state.update(cx, |state, _| {
            // Applied by gpui when the row is prepainted, with that frame's tab bounds.
            if selected_index != state.last_selected {
                if let Some(index) = selected_index {
                    state.handle.scroll_to_item(index);
                    state.reveal_frames = REVEAL_FRAMES;
                }
                state.last_selected = selected_index;
            }
            state.flags = StripFlags::measure(&state.handle, state.flags.show_controls);
            (state.handle.clone(), state.flags)
        });
        let selected_bounds = self.selected_bounds;
        if selected_index.is_none()
            && let Some(cell) = &selected_bounds
        {
            cell.set(None);
        }

        // The tab list for the menu: label, whether it is the active one, and its click handler.
        let entries: Vec<_> = self
            .items
            .iter()
            .map(|item| (item.label.clone(), item.selected, item.on_click.clone()))
            .collect();

        let tabs = self.items.into_iter().enumerate().map(|(index, item)| {
            let group = SharedString::from(format!("doc-tab-{index}"));
            let selected = item.selected;
            let dirty = item.dirty;
            let click_handler = item.on_click;
            let close_handler = item.on_close;
            let context_menu = item.context_menu;
            let middle_click_close = close_handler.clone();

            // The selected tab has a fill, and a hover style replaces it.
            let (hover, pressed) = if selected {
                (
                    palette.hover_over(palette.ground),
                    palette.pressed_over(palette.ground),
                )
            } else {
                (palette.hover, palette.pressed)
            };
            let mut tab = h_flex()
                .id(("doc-tab", index))
                .group(group.clone())
                .flex_none()
                .h_full()
                .items_center()
                .gap(px(6.0))
                .pl_3()
                .pr(px(12.0 - DOCUMENT_TAB_CLOSE_SHIFT))
                .border_r_1()
                .border_color(palette.border)
                .cursor_pointer()
                .whitespace_nowrap()
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed))
                .text_size(px(13.0))
                .text_color(if selected {
                    palette.fg
                } else {
                    palette.fg_muted
                })
                .when(selected, |tab| {
                    tab.bg(palette.ground).shadow(vec![
                        BoxShadow::new(px(0.0), px(2.0), palette.accent).inset(),
                    ])
                });
            // Kept while the frame is laid out, so the bounds are this frame's, after a resize
            // or a panel that opened or closed.
            if selected && let Some(cell) = selected_bounds.clone() {
                tab = tab.relative().child(
                    canvas(move |bounds, _, _| cell.set(Some(bounds)), |_, _, _, _| {})
                        .absolute()
                        .inset_0(),
                );
            }
            if let Some(icon) = item.icon {
                let color = item.icon_color.unwrap_or(palette.fg_subtle);
                tab = tab.child(Icon::new(icon).small().text_color(color));
            }
            if let Some(handler) = on_reorder.clone() {
                let dragged = DraggedTab {
                    index,
                    prefix: item.prefix.clone(),
                    label: item.label.clone(),
                    detail: item.detail.clone(),
                };
                let accent = palette.accent;
                tab = tab
                    .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
                    // The line marks where the dragged tab lands: before this tab when it
                    // comes from the right, after it when it comes from the left.
                    .drag_over::<DraggedTab>(move |style, dragged, _, _| {
                        if dragged.index > index {
                            style.border_l_2().border_color(accent)
                        } else if dragged.index < index {
                            style.border_r_2().border_color(accent)
                        } else {
                            style
                        }
                    })
                    .on_drop(move |dragged: &DraggedTab, window, cx| {
                        handler(dragged.index, index, window, cx)
                    });
            }
            for drop in item.drops {
                tab = drop(tab, palette.accent_subtle);
            }
            if let Some(prefix) = item.prefix {
                tab = tab.child(prefix());
            }
            tab = tab.child(item.label);
            if let Some(detail) = item.detail {
                tab = tab.child(tab_detail(detail, palette.fg_subtle));
            }
            if let Some(tooltip) = item.tooltip {
                tab =
                    tab.tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx));
            }
            if let Some(handler) = click_handler {
                tab = tab.on_click(move |_, window, cx| handler(window, cx));
            }
            // A middle click closes the tab, the same as its close button.
            if let Some(handler) = middle_click_close {
                tab = tab.on_mouse_up(MouseButton::Middle, move |_, window, cx| {
                    handler(window, cx)
                });
            }

            // Without a close handler the tab cannot be closed: no button, only the dirty dot.
            let closable = close_handler.is_some();
            let mut end = div()
                .id(("doc-tab-end", index))
                .relative()
                .ml(px(DOCUMENT_TAB_CLOSE_SHIFT))
                .size(px(14.0))
                .flex()
                .items_center()
                .justify_center()
                .when(closable, |end| {
                    end.cursor_pointer()
                        .rounded(px(4.0))
                        .hover(|style| style.bg(palette.hover))
                        .active(|style| style.bg(palette.pressed))
                });
            if dirty {
                end = end
                    .child(
                        div()
                            .size(px(8.0))
                            .rounded_full()
                            .bg(palette.fg_subtle)
                            .when(closable, |dot| {
                                dot.group_hover(group.clone(), |style| style.opacity(0.0))
                            }),
                    )
                    .when(closable, |end| {
                        end.child(
                            div()
                                .absolute()
                                .opacity(0.0)
                                .group_hover(group.clone(), |style| style.opacity(1.0))
                                .child(
                                    Icon::new(IconName::Close)
                                        .small()
                                        .text_color(palette.fg_subtle),
                                ),
                        )
                    });
            } else if closable {
                end = end.child(
                    Icon::new(IconName::Close)
                        .small()
                        .text_color(palette.fg_subtle),
                );
            }
            if let Some(handler) = close_handler {
                end = end.on_click(move |_, window, cx| handler(window, cx));
            }
            let tab = if closable || dirty {
                tab.child(end)
            } else {
                tab
            };
            match context_menu {
                Some(builder) => tab
                    .context_menu(move |menu, window, cx| builder(menu, window, cx))
                    .into_any_element(),
                None => tab.into_any_element(),
            }
        });

        let controls = flags.show_controls.then(|| {
            let page = |forward: bool| {
                let handle = handle.clone();
                move |_: &ClickEvent, window: &mut Window, _: &mut App| {
                    let offset = handle.offset();
                    let x = paged_offset(
                        offset.x.into(),
                        handle.max_offset().x.into(),
                        handle.bounds().size.width.into(),
                        forward,
                    );
                    handle.set_offset(point(px(x), offset.y));
                    // The arrows' enabled state is drawn from the new offset.
                    window.refresh();
                }
            };
            let list = IconButton::new("doc-tabs-list", IconName::ChevronDown)
                .tooltip(t!("telaio.tabs.list"))
                .into_button(cx)
                .open_on_click()
                .dropdown_menu(move |menu, _, _| {
                    let mut menu = menu.scrollable(true).max_h(px(LIST_MENU_MAX_HEIGHT));
                    for (label, selected, handler) in entries.clone() {
                        menu = menu.item(PopupMenuItem::new(label).checked(selected).on_click(
                            move |_, window, cx| {
                                if let Some(handler) = &handler {
                                    handler(window, cx);
                                }
                            },
                        ));
                    }
                    menu
                });
            h_flex()
                .flex_none()
                .w(px(DOCUMENT_TABS_CONTROLS_WIDTH))
                .h_full()
                .items_center()
                .justify_center()
                .gap(px(2.0))
                .border_l_1()
                .border_color(palette.border)
                .child(
                    IconButton::new("doc-tabs-previous", IconName::ChevronLeft)
                        .tooltip(t!("telaio.tabs.previous"))
                        .disabled(!flags.can_scroll_left)
                        .on_click(page(false)),
                )
                .child(
                    IconButton::new("doc-tabs-next", IconName::ChevronRight)
                        .tooltip(t!("telaio.tabs.next"))
                        .disabled(!flags.can_scroll_right)
                        .on_click(page(true)),
                )
                .child(list)
        });

        // Checks after paint that the layout still matches what this render drew.
        let check = canvas(|_, _, _| {}, {
            let state = state.clone();
            let handle = handle.clone();
            move |_, _, window, cx| {
                let drawn = state.read(cx).flags;
                let settled = StripFlags::measure(&handle, drawn.show_controls) == drawn;
                let mut refresh = !settled;
                if state.read(cx).reveal_frames > 0 {
                    let cut = selected_index.is_some_and(|index| is_cut(&handle, index));
                    state.update(cx, |state, _| {
                        if cut {
                            if let Some(index) = selected_index {
                                state.handle.scroll_to_item(index);
                            }
                            state.reveal_frames -= 1;
                        } else if settled {
                            // In view with the arrows this frame drew: done. Until then the
                            // arrows are about to appear and may still cut it.
                            state.reveal_frames = 0;
                        }
                    });
                    refresh |= cut;
                }
                if refresh {
                    window.defer(cx, |window, _| window.refresh());
                }
            }
        })
        .absolute()
        .size_0();

        h_flex()
            .id(self.id)
            .relative()
            .h(px(DOCUMENT_TABS_HEIGHT))
            .bg(palette.chrome)
            .border_b_1()
            .border_color(palette.border)
            .when_some(bar_reorder, |bar, handler| {
                bar.on_drop(move |dragged: &DraggedTab, window, cx| {
                    handler(dragged.index, usize::MAX, window, cx)
                })
            })
            // gpui hands a wheel event to every scrolled element under the pointer. Once the
            // tabs have scrolled it (their listener is inner, so it runs first), stop it here so
            // a scrolled page around the strip does not move as well.
            .when(flags.show_controls, |bar| {
                bar.on_scroll(|_, _, cx| cx.stop_propagation())
            })
            .child(
                h_flex()
                    .id("doc-tabs-scroll")
                    .flex_shrink(1.0)
                    .min_w_0()
                    .h_full()
                    .overflow_x_scroll()
                    .track_scroll(&handle)
                    .children(tabs),
            )
            // While the tabs overflow, the last visible tab is cut and its own border is gone, so
            // the suffix draws one to stay apart from it.
            .children(self.suffix.map(|suffix| {
                h_flex()
                    .flex_none()
                    .h_full()
                    .items_center()
                    .px(px(DOCUMENT_TABS_SUFFIX_PADDING))
                    .when(flags.show_controls, |this| {
                        this.border_l_1().border_color(palette.border)
                    })
                    .child(suffix)
            }))
            .child(div().flex_1())
            .children(controls)
            .child(check)
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::{StripFlags, paged_offset};

    const CONTROLS: f32 = 88.0;

    #[test]
    fn tabs_that_fit_show_no_controls() {
        assert_eq!(
            StripFlags::new(0.0, 0.0, 400.0, CONTROLS, false),
            StripFlags::HIDDEN
        );
    }

    #[test]
    fn overflowing_tabs_show_the_controls_at_their_start() {
        let flags = StripFlags::new(0.0, 120.0, 400.0, CONTROLS, false);
        assert!(flags.show_controls);
        assert!(!flags.can_scroll_left);
        assert!(flags.can_scroll_right);
    }

    #[test]
    fn the_arrows_follow_the_offset() {
        let middle = StripFlags::new(-60.0, 120.0, 312.0, CONTROLS, true);
        assert!(middle.can_scroll_left && middle.can_scroll_right);
        let end = StripFlags::new(-120.0, 120.0, 312.0, CONTROLS, true);
        assert!(end.can_scroll_left && !end.can_scroll_right);
    }

    #[test]
    fn tabs_that_fit_only_without_the_controls_do_not_flip_them() {
        // 450 px of tabs in a 480 px strip: they fit, and with the controls shown the viewport
        // is 392 and the content 450, which must not keep the controls on.
        assert!(!StripFlags::new(0.0, 58.0, 392.0, CONTROLS, true).show_controls);
        // And 450 px of tabs in a 420 px strip overflow, hidden or shown.
        assert!(StripFlags::new(0.0, 30.0, 420.0, CONTROLS, false).show_controls);
        assert!(StripFlags::new(0.0, 118.0, 332.0, CONTROLS, true).show_controls);
    }

    #[test]
    fn rounding_noise_is_not_an_overflow() {
        assert!(!StripFlags::new(0.0, 0.2, 400.0, CONTROLS, false).show_controls);
    }

    #[test]
    fn a_page_is_about_the_visible_width() {
        assert_eq!(paged_offset(0.0, 1000.0, 400.0, true), -360.0);
        assert_eq!(paged_offset(-360.0, 1000.0, 400.0, false), 0.0);
    }

    #[test]
    fn a_page_stops_at_both_ends() {
        assert_eq!(paged_offset(-300.0, 400.0, 400.0, true), -400.0);
        assert_eq!(paged_offset(-100.0, 400.0, 400.0, false), 0.0);
        assert_eq!(paged_offset(0.0, 0.0, 400.0, true), 0.0);
    }
}

#[cfg(test)]
mod drop_tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::{
        AppContext as _, Context, Empty, InteractiveElement as _, IntoElement, MouseButton,
        ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, TestAppContext,
        Window, div, point, px,
    };

    use super::{DocumentTab, DocumentTabs};

    struct File(&'static str);

    struct Page {
        taken: Rc<RefCell<Vec<&'static str>>>,
        accepts: bool,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (taken, accepts) = (self.taken.clone(), self.accepts);
            div()
                .size_full()
                .child(
                    DocumentTabs::new("tabs").item(DocumentTab::new("A long name").on_drop_of(
                        move |_: &File, _| accepts,
                        move |file: &File, _, _| taken.borrow_mut().push(file.0),
                    )),
                )
                .child(
                    div()
                        .id("file")
                        .size(px(100.))
                        .on_drag(File("notes.md"), |_, _, _, cx| cx.new(|_| Empty)),
                )
        }
    }

    fn dropped(cx: &mut TestAppContext, accepts: bool) -> Vec<&'static str> {
        cx.update(gpui_kit::init);
        let taken = Rc::new(RefCell::new(Vec::new()));
        let page = taken.clone();
        let (_, cx) = cx.add_window_view(move |_, _| Page {
            taken: page,
            accepts,
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let (file, tab) = (point(px(20.), px(90.)), point(px(20.), px(10.)));
        cx.simulate_mouse_down(file, MouseButton::Left, Default::default());
        for position in [point(px(30.), px(80.)), tab] {
            cx.simulate_mouse_move(position, MouseButton::Left, Default::default());
            cx.run_until_parked();
        }
        cx.simulate_mouse_up(tab, MouseButton::Left, Default::default());
        cx.run_until_parked();
        taken.take()
    }

    #[gpui_kit::test]
    fn a_tab_takes_what_it_accepts(cx: &mut TestAppContext) {
        assert_eq!(dropped(cx, true), ["notes.md"]);
    }

    #[gpui_kit::test]
    fn a_tab_leaves_what_it_does_not(cx: &mut TestAppContext) {
        assert!(dropped(cx, false).is_empty());
    }
}
