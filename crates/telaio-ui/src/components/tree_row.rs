//! [`TreeRow`]: one row of a collapsible tree (in Postino, the collections sidebar and the Load
//! tests panel).
//!
//! The row is only the look and the click: the app owns the tree and which folders are open, and
//! renders one `TreeRow` per visible node, flattened with its depth. A folder shows a chevron
//! (down when open, right when closed); a leaf keeps an empty slot of the same width. The
//! content between the chevron and the label (a method badge, a file icon) and the content at the
//! end of the row, shown only while the row is hovered (a play button), are slots.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::IntoElement;
use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::PaletteExt;
use crate::metrics::{
    RADIUS_SM, TREE_ROW_COMPACT_CHEVRON_SIZE, TREE_ROW_COMPACT_HEIGHT, TREE_ROW_COMPACT_INDENT,
    TREE_ROW_DETAIL_TEXT_SIZE, TREE_ROW_HEIGHT, TREE_ROW_ICON_WIDTH, TREE_ROW_INDENT,
    TREE_ROW_LEADING_GAP, TREE_ROW_PADDING_LEFT,
};

/// A click handler, factored out because clippy's `type_complexity` flags the inline form.
type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// How far each level indents a row, compact or not.
fn step(compact: bool) -> f32 {
    if compact {
        TREE_ROW_COMPACT_INDENT
    } else {
        TREE_ROW_INDENT
    }
}

/// The left padding of a row at `depth`.
fn indent(depth: usize, compact: bool) -> f32 {
    TREE_ROW_PADDING_LEFT + depth as f32 * step(compact)
}

/// Where the indent guide of `level` goes in a row: under the chevron of the folder at that
/// level.
fn guide_x(level: usize, compact: bool) -> f32 {
    indent(level, compact) + (TREE_ROW_ICON_WIDTH / 2.0).floor()
}

/// The bold chevron of a compact row, pointing down when `expanded`: Lucide's chevron with a
/// stroke of 3 instead of 2, which no icon of the kit has.
fn bold_chevron_svg(expanded: bool, color: &str) -> String {
    let path = if expanded {
        "m6 9 6 6 6-6"
    } else {
        "m9 18 6-6-6-6"
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="{color}" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><path d="{path}"/></svg>"#
    )
}

thread_local! {
    /// The chevrons made, by direction and color, so gpui's image cache keeps one rasterization
    /// each. An image and not a gpui `svg`, which can only load files from the app's assets.
    static CHEVRONS: RefCell<HashMap<(bool, String), Arc<Image>>> = RefCell::new(HashMap::new());
}

/// The bold chevron as an image `size` px square, in `color`.
fn bold_chevron(expanded: bool, color: Hsla, size: f32) -> Img {
    let rgb = color.to_rgb();
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    let hex = format!("#{:02x}{:02x}{:02x}", byte(rgb.r), byte(rgb.g), byte(rgb.b));
    let image = CHEVRONS.with(|chevrons| {
        chevrons
            .borrow_mut()
            .entry((expanded, hex))
            .or_insert_with_key(|(expanded, hex)| {
                Arc::new(Image::from_bytes(
                    ImageFormat::Svg,
                    bold_chevron_svg(*expanded, hex).into_bytes(),
                ))
            })
            .clone()
    });
    img(image).flex_none().size(px(size))
}

/// One row of a tree: indentation by depth, a chevron on a folder, an optional leading element,
/// the label, an optional detail text after it, an optional trailing element visible on hover, an
/// optional suffix always visible at the very end, and the hover, pressed and selected
/// backgrounds.
///
/// A leaf by default; [`Self::folder`] makes it a folder.
#[derive(IntoElement)]
pub struct TreeRow {
    id: ElementId,
    label: SharedString,
    detail: Option<SharedString>,
    depth: usize,
    folder: Option<bool>,
    selected: bool,
    neutral: Option<bool>,
    strikethrough: bool,
    compact: bool,
    label_color: Option<Hsla>,
    guides: Option<Option<usize>>,
    leading: Option<AnyElement>,
    trailing: Option<AnyElement>,
    suffix: Option<AnyElement>,
    on_click: Option<ClickHandler>,
}

impl TreeRow {
    /// A leaf row at depth 0 showing `label`. `id` must be unique among the rows on screen.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            detail: None,
            depth: 0,
            folder: None,
            selected: false,
            neutral: None,
            strikethrough: false,
            compact: false,
            label_color: None,
            guides: None,
            leading: None,
            trailing: None,
            suffix: None,
            on_click: None,
        }
    }

    /// Shows `detail` right after the label in smaller, subtle text, for example the folder of a
    /// file in a flat list. It gives up its room before the label does.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Indents the row by `depth` levels (the root level is 0).
    pub fn depth(mut self, depth: usize) -> Self {
        self.depth = depth;
        self
    }

    /// Makes the row a folder, with its chevron pointing down when `expanded` and right when not.
    pub fn folder(mut self, expanded: bool) -> Self {
        self.folder = Some(expanded);
        self
    }

    /// Marks the row selected: `list_active` background and `accent_text` label.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Draws the selection in neutral colors instead: the `pressed` fill, kept under the pointer,
    /// and the label in `fg`. With `focused` (the list has the keyboard focus) a 1 px inner ring
    /// in `accent` shows where the keys act. For a file tree, where the indigo label read as a
    /// link (ted #122).
    pub fn neutral_selection(mut self, focused: bool) -> Self {
        self.neutral = Some(focused);
        self
    }

    /// Strikes the label through, in `fg_muted`: an entry that is gone (a deleted file in a
    /// list of changes).
    pub fn strikethrough(mut self, strikethrough: bool) -> Self {
        self.strikethrough = strikethrough;
        self
    }

    /// The look of IntelliJ's project tree, for a file tree (ted #149): 22 px rows, 14 px per
    /// level and a bigger, bold chevron in `fg_muted`.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    /// Paints the label in `color` instead of `fg`, as an entry Git ignores in a file tree (ted
    /// #135, #148, in orange). A selection in the accent colors still paints it in `accent_text`; a neutral one
    /// keeps `color`.
    pub fn label_color(mut self, color: Hsla) -> Self {
        self.label_color = Some(color);
        self
    }

    /// Draws an indent guide for each level above the row: a 1 px line in `border` under the
    /// chevron of each folder it is in, joining the rows of the same folder. The guide at level
    /// `active` (the folder that holds the selection, as in a file tree) is drawn in `fg_subtle`.
    /// A selected row covers them.
    pub fn indent_guides(mut self, active: Option<usize>) -> Self {
        self.guides = Some(active);
        self
    }

    /// Puts `element` between the chevron slot and the label (a method badge, an icon).
    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_any_element());
        self
    }

    /// Puts `element` at the end of the row, visible only while the row is hovered. It takes its
    /// own clicks: call `cx.stop_propagation()` in its handler so the row's click does not fire.
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing = Some(element.into_any_element());
        self
    }

    /// Puts `element` at the very end of the row, after the hover-only [`Self::trailing`] slot,
    /// and always visible (a count, a status letter). It does not take clicks of its own.
    pub fn suffix(mut self, element: impl IntoElement) -> Self {
        self.suffix = Some(element.into_any_element());
        self
    }

    /// Sets the click handler, for the whole row (a folder toggles, a leaf opens).
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for TreeRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        let group = SharedString::from(format!("telaio-tree-row-{}", self.id));

        let mut chevron_slot = div()
            .flex_none()
            .w(px(TREE_ROW_ICON_WIDTH))
            .flex()
            .items_center()
            .justify_center();
        if let Some(expanded) = self.folder {
            let chevron = if expanded {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            };
            chevron_slot = if self.compact {
                chevron_slot.child(bold_chevron(
                    expanded,
                    palette.fg_muted,
                    TREE_ROW_COMPACT_CHEVRON_SIZE,
                ))
            } else {
                chevron_slot.child(Icon::new(chevron).small().text_color(palette.fg_subtle))
            };
        }

        let neutral = self.neutral;
        let label_color = if self.selected && neutral.is_none() {
            palette.accent_text
        } else if self.strikethrough {
            palette.fg_muted
        } else {
            self.label_color.unwrap_or(palette.fg)
        };

        // The selection covers the guides, as an opaque highlight would: a line through its
        // ring reads as a stray mark.
        let compact = self.compact;
        let guides = self.guides.filter(|_| !self.selected).map(|active| {
            // Inside the row's border, which every neutral row has.
            let border = if neutral.is_some() { 1.0 } else { 0.0 };
            (0..self.depth)
                .map(|level| {
                    div()
                        .absolute()
                        .top(px(-border))
                        .bottom(px(-border))
                        .left(px(guide_x(level, compact) - border))
                        .w(px(1.0))
                        .bg(if active == Some(level) {
                            palette.fg_subtle
                        } else {
                            palette.border
                        })
                })
                .collect::<Vec<_>>()
        });

        h_flex()
            .id(self.id)
            .group(group.clone())
            .relative()
            .children(guides.into_iter().flatten())
            .h(px(if compact {
                TREE_ROW_COMPACT_HEIGHT
            } else {
                TREE_ROW_HEIGHT
            }))
            .items_center()
            .gap_1()
            .pl(px(indent(self.depth, compact)))
            .pr(px(4.0))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .map(|this| match (self.selected, neutral) {
                (false, _) => this.hover(|style| style.bg(palette.hover)),
                (true, None) => this
                    .bg(palette.list_active)
                    .hover(|style| style.bg(palette.hover)),
                (true, Some(focused)) => this.bg(palette.pressed).when(focused, |this| {
                    this.border_color(palette.accent.opacity(0.6))
                }),
            })
            // Every neutral row has the ring's room, so the text does not move when it shows.
            .when(neutral.is_some(), |this| {
                this.border_1()
                    .when(!(self.selected && neutral == Some(true)), |this| {
                        this.border_color(transparent_black())
                    })
            })
            .active(|style| style.bg(palette.pressed))
            .child(chevron_slot)
            .children(self.leading.map(|leading| {
                div()
                    .flex_none()
                    .mr(px(TREE_ROW_LEADING_GAP))
                    .child(leading)
            }))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(label_color)
                    .when(self.strikethrough, |label| label.line_through())
                    // With a detail the label keeps its width and the detail takes what is left.
                    .map(|label| match self.detail {
                        Some(_) => label.flex_initial(),
                        None => label.flex_1(),
                    })
                    .child(self.label),
            )
            .children(self.detail.map(|detail| {
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .ml(px(2.0))
                    .text_size(px(TREE_ROW_DETAIL_TEXT_SIZE))
                    .text_color(palette.fg_subtle)
                    .child(detail)
            }))
            .children(self.trailing.map(|trailing| {
                div()
                    .flex_none()
                    .opacity(0.0)
                    .group_hover(group, |style| style.opacity(1.0))
                    .child(trailing)
            }))
            .children(self.suffix.map(|suffix| div().flex_none().child(suffix)))
            .when_some(self.on_click, |this, handler| {
                this.on_click(move |event, window, cx| handler(event, window, cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        TREE_ROW_COMPACT_INDENT, TREE_ROW_ICON_WIDTH, TREE_ROW_INDENT, TREE_ROW_PADDING_LEFT,
        bold_chevron_svg, guide_x, indent,
    };

    #[test]
    fn a_guide_sits_under_the_chevron_of_its_level() {
        assert_eq!(
            guide_x(0, false),
            TREE_ROW_PADDING_LEFT + (TREE_ROW_ICON_WIDTH / 2.0).floor()
        );
        assert_eq!(guide_x(2, false) - guide_x(1, false), TREE_ROW_INDENT);
        assert_eq!(guide_x(2, true) - guide_x(1, true), TREE_ROW_COMPACT_INDENT);
    }

    #[test]
    fn the_root_level_has_only_the_base_padding() {
        assert_eq!(indent(0, false), TREE_ROW_PADDING_LEFT);
        assert_eq!(indent(0, true), TREE_ROW_PADDING_LEFT);
    }

    #[test]
    fn each_level_indents_by_the_same_step() {
        assert_eq!(
            indent(3, false),
            TREE_ROW_PADDING_LEFT + 3.0 * TREE_ROW_INDENT
        );
        assert_eq!(
            indent(3, true),
            TREE_ROW_PADDING_LEFT + 3.0 * TREE_ROW_COMPACT_INDENT
        );
    }

    #[test]
    fn the_bold_chevron_is_thicker_and_points_the_right_way() {
        let open = bold_chevron_svg(true, "#a0a3ae");
        let closed = bold_chevron_svg(false, "#a0a3ae");
        assert!(open.contains(r#"stroke-width="3""#));
        assert!(open.contains(r##"stroke="#a0a3ae""##));
        assert_ne!(open, closed);
    }
}
