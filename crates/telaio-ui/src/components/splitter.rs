//! [`Splitter`]: a standalone resize handle for an edge no `ResizablePanelGroup` owns, such as an
//! app's side panel, a split view or the line between two stacked panes (telaio#76, from ted).
//!
//! The handle is gpui-kit's, so the divider looks and moves as the design system's: a hairline
//! that answers the pointer with a pill growing as it is hovered, pressed and dragged. What the
//! drag resizes stays with the app, which keeps the width or the share and says whether a drag is
//! going on ([`Splitter::dragging`]).
//!
//! The splitter owns the drag itself. While it is dragging, it listens to the window, in the
//! capture phase, for the moves and the release: the handle's band occludes and follows the
//! pointer, so the button usually comes up over it, where a view's `on_mouse_up` never fires
//! (ted#173). A move without the left button pressed, after a release outside the window, ends the
//! drag too. Every move says where the pointer is from the parent's start, so the app needs no
//! bounds of its own (a window position also counts the shadow around a client decorated window).

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::IntoElement;
use gpui_kit::component::resizable::resize_handle;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::PaletteExt as _;
use crate::metrics::{SPLITTER_LINE_BAND, SPLITTER_LINE_DRAGGED};

/// Where the pointer is during a drag of a [`Splitter`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitterDrag {
    /// The pointer, in window coordinates.
    pub position: Point<Pixels>,
    /// The pointer's distance from the parent's start along the splitter's axis: from its left
    /// edge for `Axis::Horizontal`, from its top edge for `Axis::Vertical`. The new width of the
    /// pane before the line. Below zero or past `length` when the pointer left the parent.
    pub offset: Pixels,
    /// The parent's size along the axis, to turn `offset` into a share.
    pub length: Pixels,
}

impl SplitterDrag {
    /// `offset` as a share of `length`, 0 to 1 inside the parent (not clamped).
    pub fn share(&self) -> f32 {
        if self.length > px(0.0) {
            f32::from(self.offset) / f32::from(self.length)
        } else {
            0.0
        }
    }
}

/// Called when the left button goes down on the handle, with the event (its `click_count` tells a
/// double click).
type PressHandler = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
/// Called on every move while dragging, and once when the drag ends.
type DragHandler = Rc<dyn Fn(&SplitterDrag, &mut Window, &mut App)>;

/// A line its parent can be resized from, placed `at` a distance from the start of a `relative`
/// parent and added as the parent's last child, so the handle is above the panes on both sides.
///
/// `axis` is the direction it resizes in, as gpui-kit's: `Axis::Horizontal` for a vertical line
/// between two panes side by side, `Axis::Vertical` for a horizontal line between two stacked
/// panes.
///
/// ```ignore
/// Splitter::new("explorer-edge", Axis::Horizontal)
///     .at(px(self.width))
///     .dragging(self.resizing)
///     .on_press(cx.listener(|this, _, _, cx| { this.resizing = true; cx.notify(); }))
///     .on_drag(cx.listener(|this, drag: &SplitterDrag, _, cx| {
///         this.width = f32::from(drag.offset).clamp(MIN, MAX);
///         cx.notify();
///     }))
///     .on_release(cx.listener(|this, _, _, cx| { this.resizing = false; cx.notify(); }))
/// ```
#[derive(IntoElement)]
pub struct Splitter {
    id: ElementId,
    axis: Axis,
    at: Length,
    dragging: bool,
    line: bool,
    on_press: Option<PressHandler>,
    on_drag: Option<DragHandler>,
    on_release: Option<DragHandler>,
    children: Vec<AnyElement>,
}

impl Splitter {
    /// A splitter resizing along `axis`, at the start of its parent until [`Splitter::at`].
    /// `id` must be unique on screen: it keys the handle's hover and press state.
    pub fn new(id: impl Into<ElementId>, axis: Axis) -> Self {
        Self {
            id: id.into(),
            axis,
            at: px(0.0).into(),
            dragging: false,
            line: false,
            on_press: None,
            on_drag: None,
            on_release: None,
            children: Vec::new(),
        }
    }

    /// Where the line is, from the parent's left edge (a vertical line) or top edge (a
    /// horizontal one): pixels, or `relative(share)`.
    pub fn at(mut self, at: impl Into<Length>) -> Self {
        self.at = at.into();
        self
    }

    /// Whether a drag of this splitter is going on, as the app keeps it: set it from
    /// [`Splitter::on_press`] and clear it in [`Splitter::on_release`]. Only while it is true the
    /// splitter listens for the moves and the release.
    pub fn dragging(mut self, dragging: bool) -> Self {
        self.dragging = dragging;
        self
    }

    /// Draws the line itself, without the pill: a hairline that takes the accent while it is
    /// dragged. For a line too short for the pill, such as between two columns of a header.
    pub fn line(mut self) -> Self {
        self.line = true;
        self
    }

    /// The left button went down on the handle. The press does not reach the panes behind. A
    /// double click arrives as a second press with `click_count` 2.
    pub fn on_press(
        mut self,
        handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_press = Some(Rc::new(handler));
        self
    }

    /// The pointer moved while dragging, anywhere in the window.
    pub fn on_drag(
        mut self,
        handler: impl Fn(&SplitterDrag, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_drag = Some(Rc::new(handler));
        self
    }

    /// The drag ended, with the pointer where it was: the left button came up anywhere, or a
    /// move arrived without it pressed. Called once per drag.
    pub fn on_release(
        mut self,
        handler: impl Fn(&SplitterDrag, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_release = Some(Rc::new(handler));
        self
    }
}

impl ParentElement for Splitter {
    /// Children go on the line, beside the handle: a label with the share while dragging, say.
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Splitter {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let line = match self.axis {
            Axis::Horizontal => div().absolute().top_0().bottom_0().left(self.at).w(px(0.0)),
            Axis::Vertical => div().absolute().left_0().right_0().top(self.at).h(px(0.0)),
        };
        let on_press = self.on_press;
        let press = move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            if let Some(on_press) = &on_press {
                on_press(event, window, cx);
            }
        };
        let handle = match self.line {
            true => line_handle(self.id, self.axis, self.dragging, cx)
                .on_mouse_down(MouseButton::Left, press)
                .into_any_element(),
            false => resize_handle::<(), Empty>(self.id, self.axis)
                .on_mouse_down(MouseButton::Left, press)
                .into_any_element(),
        };
        let tracker = self
            .dragging
            .then(|| drag_tracker(self.axis, self.on_drag, self.on_release));
        // A layer the size of the parent, with no listeners of its own so it takes no pointer:
        // it gives the tracker the parent's bounds and the line its place.
        div()
            .absolute()
            .inset_0()
            .children(tracker)
            .child(line.child(handle).children(self.children))
    }
}

/// The handle of [`Splitter::line`]: a band that takes the pointer, centered on the line.
fn line_handle(id: ElementId, axis: Axis, dragging: bool, cx: &App) -> Stateful<Div> {
    let palette = cx.palette();
    let (thickness, color) = match dragging {
        true => (SPLITTER_LINE_DRAGGED, palette.accent),
        false => (1.0, palette.border_strong),
    };
    let hovered = palette.fg_subtle;
    let group = SharedString::from(format!("splitter-{id}"));
    let line = div().flex_none().bg(color).when(!dragging, |line| {
        line.group_hover(group.clone(), move |style| style.bg(hovered))
    });
    let band = div()
        .id(id)
        .group(group)
        .absolute()
        .flex()
        .justify_center()
        .occlude();
    let start = px(-SPLITTER_LINE_BAND / 2.0);
    match axis {
        Axis::Horizontal => band
            .top_0()
            .bottom_0()
            .left(start)
            .w(px(SPLITTER_LINE_BAND))
            .cursor(CursorStyle::ResizeLeftRight)
            .child(line.h_full().w(px(thickness))),
        Axis::Vertical => band
            .flex_col()
            .left_0()
            .right_0()
            .top(start)
            .h(px(SPLITTER_LINE_BAND))
            .cursor(CursorStyle::ResizeUpDown)
            .child(line.w_full().h(px(thickness))),
    }
}

/// An element the size of the parent that, while it is painted, listens to the whole window for
/// the moves and the release of a drag, in the capture phase: neither the hover of a view nor a
/// listener that stops the propagation can hide them. Once released, it ignores the events that
/// arrive before the app draws again without it.
fn drag_tracker(
    axis: Axis,
    on_drag: Option<DragHandler>,
    on_release: Option<DragHandler>,
) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let measure = move |position: Point<Pixels>| SplitterDrag {
                position,
                offset: match axis {
                    Axis::Horizontal => position.x - bounds.origin.x,
                    Axis::Vertical => position.y - bounds.origin.y,
                },
                length: match axis {
                    Axis::Horizontal => bounds.size.width,
                    Axis::Vertical => bounds.size.height,
                },
            };
            let ended = Rc::new(Cell::new(false));
            let release = {
                let ended = Rc::clone(&ended);
                Rc::new(
                    move |position: Point<Pixels>, window: &mut Window, cx: &mut App| {
                        if !ended.replace(true)
                            && let Some(on_release) = &on_release
                        {
                            on_release(&measure(position), window, cx);
                        }
                    },
                )
            };
            window.on_mouse_event({
                let release = Rc::clone(&release);
                move |event: &MouseMoveEvent, phase, window, cx| {
                    if !phase.capture() || ended.get() {
                        return;
                    }
                    if event.dragging() {
                        if let Some(on_drag) = &on_drag {
                            on_drag(&measure(event.position), window, cx);
                        }
                    } else {
                        release(event.position, window, cx);
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase.capture() && event.button == MouseButton::Left {
                    release(event.position, window, cx);
                }
            });
        },
    )
    .absolute()
    .size_full()
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        Axis, Context, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
        Pixels, Point, Render, Styled as _, TestAppContext, VisualTestContext, Window, div, point,
        px,
    };

    use super::{Splitter, SplitterDrag};

    /// Where the panes start in the window, as the shadow around a client decorated window.
    const INSET: f32 = 20.;

    /// Two panes side by side, the left one `width` wide, with the splitter on the line, `INSET`
    /// from the window's left edge.
    struct Panes {
        width: f32,
        dragging: bool,
        line: bool,
        releases: usize,
    }

    impl Render for Panes {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let splitter = Splitter::new("panes", Axis::Horizontal);
            let splitter = match self.line {
                true => splitter.line(),
                false => splitter,
            };
            let panes = div()
                .relative()
                .size_full()
                .child(div().w(px(self.width)).h_full())
                // A pane that swallows the release, as an editor or a list may.
                .child(
                    div()
                        .absolute()
                        .left(px(300.))
                        .top_0()
                        .size(px(100.))
                        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                )
                .child(
                    splitter
                        .at(px(self.width))
                        .dragging(self.dragging)
                        .on_press(cx.listener(|this, _, _, cx| {
                            this.dragging = true;
                            cx.notify();
                        }))
                        .on_drag(cx.listener(|this, drag: &SplitterDrag, _, cx| {
                            this.width = f32::from(drag.offset);
                            cx.notify();
                        }))
                        .on_release(cx.listener(|this, _, _, cx| {
                            this.dragging = false;
                            this.releases += 1;
                            cx.notify();
                        })),
                );
            div().size_full().pl(px(INSET)).child(panes)
        }
    }

    fn window(cx: &mut TestAppContext) -> (gpui_kit::Entity<Panes>, &mut VisualTestContext) {
        cx.update(gpui_kit::init);
        let (view, cx) = cx.add_window_view(|_, _| Panes {
            width: 100.,
            dragging: false,
            line: false,
            releases: 0,
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        (view, cx)
    }

    /// The window position `x` pixels from the panes' left edge.
    fn at(x: f32) -> Point<Pixels> {
        point(px(INSET + x), px(50.))
    }

    fn drag_to(cx: &mut VisualTestContext, x: f32) {
        cx.simulate_mouse_down(at(100.), MouseButton::Left, Default::default());
        cx.run_until_parked();
        cx.simulate_mouse_move(at(x), MouseButton::Left, Default::default());
        cx.run_until_parked();
    }

    /// ted#173: the line follows the pointer, so the button comes up over the handle.
    #[gpui_kit::test]
    fn a_release_over_the_handle_ends_the_drag(cx: &mut TestAppContext) {
        let (view, cx) = window(cx);
        drag_to(cx, 180.);
        assert_eq!(view.read_with(cx, |view, _| view.width), 180.);

        cx.simulate_mouse_up(at(180.), MouseButton::Left, Default::default());
        cx.run_until_parked();
        assert!(!view.read_with(cx, |view, _| view.dragging));
        cx.simulate_mouse_move(at(250.), None, Default::default());
        cx.run_until_parked();

        view.read_with(cx, |view, _| {
            assert!(!view.dragging);
            assert_eq!(view.releases, 1);
            assert_eq!(view.width, 180.);
        });
    }

    #[gpui_kit::test]
    fn a_release_over_a_pane_that_stops_it_ends_the_drag(cx: &mut TestAppContext) {
        let (view, cx) = window(cx);
        drag_to(cx, 320.);
        cx.simulate_mouse_move(at(350.), MouseButton::Left, Default::default());
        cx.simulate_mouse_up(at(350.), MouseButton::Left, Default::default());
        cx.run_until_parked();

        view.read_with(cx, |view, _| {
            assert!(!view.dragging);
            assert_eq!(view.releases, 1);
            assert_eq!(view.width, 350.);
        });
    }

    /// The button came up outside the window: the next move arrives without it.
    #[gpui_kit::test]
    fn a_move_without_the_button_ends_the_drag(cx: &mut TestAppContext) {
        let (view, cx) = window(cx);
        drag_to(cx, 150.);
        cx.simulate_mouse_move(at(200.), None, Default::default());
        cx.simulate_mouse_move(at(220.), None, Default::default());
        cx.run_until_parked();

        view.read_with(cx, |view, _| {
            assert!(!view.dragging);
            assert_eq!(view.releases, 1);
            assert_eq!(view.width, 150.);
        });
    }

    #[gpui_kit::test]
    fn moves_after_the_drag_resize_nothing(cx: &mut TestAppContext) {
        let (view, cx) = window(cx);
        cx.simulate_mouse_move(at(180.), MouseButton::Left, Default::default());
        cx.run_until_parked();

        view.read_with(cx, |view, _| {
            assert!(!view.dragging);
            assert_eq!(view.width, 100.);
        });
    }

    #[test]
    fn the_share_is_the_offset_over_the_length() {
        let drag = |offset: f32, length: f32| SplitterDrag {
            position: point(px(0.), px(0.)),
            offset: px(offset),
            length: px(length),
        };
        assert_eq!(drag(50., 200.).share(), 0.25);
        assert_eq!(drag(-10., 200.).share(), -0.05);
        assert_eq!(drag(50., 0.).share(), 0.);
    }

    #[gpui_kit::test]
    fn a_line_drags_as_the_pill_does(cx: &mut TestAppContext) {
        let (view, cx) = window(cx);
        view.update(cx, |view, cx| {
            view.line = true;
            cx.notify();
        });
        cx.run_until_parked();
        drag_to(cx, 160.);
        assert_eq!(view.read_with(cx, |view, _| view.width), 160.);
        cx.simulate_mouse_up(at(160.), MouseButton::Left, Default::default());
        assert!(!view.read_with(cx, |view, _| view.dragging));
    }
}
