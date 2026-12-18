//! [`DataTable`], [`DataColumn`] and [`DataCell`]: a read-only table with a header row, for
//! results (in Postino, the load test per-request table and the run comparison).
//!
//! A plain `div` layout colored from [`crate::Palette`], like [`super::KeyValueTable`], since
//! there is no gpui-kit table widget with this look. Rows are given as plain values and the table
//! builds exactly the rows it is given, so an app with a long list passes only the visible ones.
//!
//! Below its least width (the columns' widths, gaps and padding) the table scrolls sideways
//! inside its card instead of pushing the page wider; the wheel keeps scrolling vertically.
//!
//! A column opts in to sorting with [`DataColumn::sortable`]: its header then shows a neutral
//! up-down icon, or an arrow when the table's [`DataTable::sort`] names it, and a click calls the
//! app's `on_sort` with the column index. The table never sorts anything itself: the app orders
//! its rows and tells the table which column is the sorted one.
//!
//! [`VirtualDataTable`] is the same table for lists that do not fit in memory as elements, up to
//! millions of rows: it asks the app for the rows of the visible range only. It can also select a
//! row, answer a click on one, drop its card ([`VirtualDataTable::frameless`]) to fill a pane, and
//! let the user resize its fixed columns from the header (ted #197): a
//! [`DataColumn::resizable`] column gets a handle on its edge next to its neighbour; dragging it
//! calls the app's [`VirtualDataTable::on_resize`] with the new width, the release says when to
//! save the widths, and a double click asks the app to fit the column to its content. The widths
//! stay with the app, as the sort does.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::IntoElement;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarAxis};
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::key_value_table::SortOrder;
use super::scrollbar::overlay;
use crate::fonts::MONO_FAMILY;
use crate::metrics::{
    DATA_TABLE_COL_GAP, DATA_TABLE_FLEX_MIN_WIDTH, DATA_TABLE_NUMERIC_COL_WIDTH,
    DATA_TABLE_PADDING_X, DATA_TABLE_ROW_HEIGHT, RADIUS_LG, TABLE_SORT_ICON_SIZE,
    VIRTUAL_TABLE_COL_GAP, VIRTUAL_TABLE_HEADER_HEIGHT, VIRTUAL_TABLE_PADDING_X,
    VIRTUAL_TABLE_ROW_HEIGHT, VIRTUAL_TABLE_TEXT_SIZE,
};
use crate::{Palette, PaletteExt};

/// The text size of the header row.
const HEADER_TEXT_SIZE: f32 = 11.5;
/// The text size of the body rows.
const BODY_TEXT_SIZE: f32 = 12.5;
/// Space between a sortable header's label and its icon.
const SORT_ICON_GAP: f32 = 4.0;
/// Opacity of the neutral sort icon of a column that is not the sorted one.
const NEUTRAL_SORT_ICON_OPACITY: f32 = 0.5;
/// Opacity of the rule under each body row, over the card.
const ROW_RULE_OPACITY: f32 = 0.55;
/// The width of the band a column's edge is dragged from, centered on the gap.
const RESIZE_HANDLE_WIDTH: f32 = 8.0;
/// The least width a dragged column keeps.
const RESIZE_MIN_WIDTH: f32 = 40.0;
/// The height of the mark of a column's edge in the header.
const RESIZE_MARK_HEIGHT: f32 = 14.0;

/// The sizes one flavor of table is laid out with.
#[derive(Debug, Clone, Copy)]
struct Look {
    header_height: f32,
    row_height: f32,
    padding_x: f32,
    gap: f32,
    body_text: f32,
    /// The least width of a flexible column.
    flex_min: f32,
}

/// The look of [`DataTable`].
const TABLE_LOOK: Look = Look {
    header_height: DATA_TABLE_ROW_HEIGHT,
    row_height: DATA_TABLE_ROW_HEIGHT,
    padding_x: DATA_TABLE_PADDING_X,
    gap: DATA_TABLE_COL_GAP,
    body_text: BODY_TEXT_SIZE,
    flex_min: DATA_TABLE_FLEX_MIN_WIDTH,
};

/// The look of [`VirtualDataTable`]: tighter, and its flexible columns shrink to nothing (the
/// table does not scroll sideways, its cells truncate).
const VIRTUAL_LOOK: Look = Look {
    header_height: VIRTUAL_TABLE_HEADER_HEIGHT,
    row_height: VIRTUAL_TABLE_ROW_HEIGHT,
    padding_x: VIRTUAL_TABLE_PADDING_X,
    gap: VIRTUAL_TABLE_COL_GAP,
    body_text: VIRTUAL_TABLE_TEXT_SIZE,
    flex_min: DATA_TABLE_FLEX_MIN_WIDTH,
};

/// A header click handler, called with the index of the column to sort by.
type SortHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;
/// Called as a column's edge is dragged, released or double clicked.
type ResizeHandler = Rc<dyn Fn(ColumnResize, &mut Window, &mut App)>;
/// Called with the index of the row clicked.
type RowClickHandler = Rc<dyn Fn(usize, &ClickEvent, &mut Window, &mut App)>;

/// A change to a column's width from the header of a [`VirtualDataTable`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColumnResize {
    /// The column's edge is being dragged: its new width, never under the least width.
    Drag { column: usize, width: f32 },
    /// The drag ended: the time to save the widths.
    End { column: usize },
    /// The edge was double clicked: the app fits the column to its content.
    Fit { column: usize },
}

/// The drag of a column's edge going on: the column, where the pointer and the width started, and
/// which way the width grows (a column right of the flexible one grows as its left edge moves
/// left).
#[derive(Debug, Clone, Copy)]
struct ColumnDrag {
    column: usize,
    start_x: Pixels,
    start_width: f32,
    sign: f32,
}
/// The column a table is sorted by, with its direction.
pub type DataSort = (usize, SortOrder);

/// How a column's cells are aligned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DataAlign {
    /// Text starts at the left edge (names).
    #[default]
    Left,
    /// Text ends at the right edge (numbers).
    Right,
}

/// How wide a column is.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Width {
    /// Takes the space left over, but never less than [`DATA_TABLE_FLEX_MIN_WIDTH`].
    Flex,
    /// A fixed number of pixels.
    Fixed(f32),
}

/// A column of a [`DataTable`] or [`VirtualDataTable`]: its header label, its width, its
/// alignment and whether its header sorts.
#[derive(Debug, Clone)]
pub struct DataColumn {
    label: SharedString,
    width: Width,
    align: DataAlign,
    sortable: bool,
    resizable: bool,
}

impl DataColumn {
    /// A flexible, left aligned column headed `label`.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            width: Width::Flex,
            align: DataAlign::Left,
            sortable: false,
            resizable: false,
        }
    }

    /// A numeric column: right aligned, [`DATA_TABLE_NUMERIC_COL_WIDTH`] wide.
    pub fn numeric(label: impl Into<SharedString>) -> Self {
        Self::new(label)
            .width(DATA_TABLE_NUMERIC_COL_WIDTH)
            .align(DataAlign::Right)
    }

    /// Gives the column a fixed width in pixels instead of sharing the leftover space.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Width::Fixed(width);
        self
    }

    /// Sets how the cells and the header are aligned.
    pub fn align(mut self, align: DataAlign) -> Self {
        self.align = align;
        self
    }

    /// Makes the header sortable: it shows a neutral up-down icon (an arrow while it is the sorted
    /// column) and, when the table has an `on_sort` handler, turns `fg` on hover and calls the
    /// handler on click.
    pub fn sortable(mut self) -> Self {
        self.sortable = true;
        self
    }

    /// Lets a fixed column of a [`VirtualDataTable`] be resized from the header, see
    /// [`VirtualDataTable::on_resize`]. A flexible column is never resized: it takes what the
    /// others leave.
    pub fn resizable(mut self) -> Self {
        self.resizable = true;
        self
    }

    /// The fixed width, when the column has one.
    fn fixed_width(&self) -> Option<f32> {
        match self.width {
            Width::Fixed(width) => Some(width),
            Width::Flex => None,
        }
    }
}

/// The column the edge between columns `left` and `left + 1` resizes, if any, and whether its
/// handle sits on that column's left edge. Left of the flexible column an edge resizes the column
/// before it; right of it, the column after it, so the flexible column takes up the difference and
/// every column has one handle at most.
fn edge_owner(columns: &[DataColumn], left: usize) -> Option<(usize, bool)> {
    columns.get(left + 1)?;
    let after_flex = columns[..=left]
        .iter()
        .any(|column| column.fixed_width().is_none());
    let (column, on_left) = if after_flex {
        (left + 1, true)
    } else {
        (left, false)
    };
    let owner = &columns[column];
    (owner.resizable && owner.fixed_width().is_some()).then_some((column, on_left))
}

/// The width a drag gives a column that was `start` wide, the pointer having moved `moved` and the
/// width growing with `sign`.
fn dragged_width(start: f32, moved: f32, sign: f32) -> f32 {
    (start + sign * moved).max(RESIZE_MIN_WIDTH)
}

/// A cell's content: plain text or a caller-supplied element (a badge next to a name).
enum Content {
    Text(SharedString),
    Element(AnyElement),
}

/// One cell of a [`DataTable`] row.
pub struct DataCell {
    content: Content,
    color: Option<Hsla>,
}

impl DataCell {
    /// A cell showing `text`, truncated when it does not fit.
    pub fn text(text: impl Into<SharedString>) -> Self {
        Self {
            content: Content::Text(text.into()),
            color: None,
        }
    }

    /// A cell showing `element` as given.
    pub fn element(element: impl IntoElement) -> Self {
        Self {
            content: Content::Element(element.into_any_element()),
            color: None,
        }
    }

    /// Colors the cell's text, for example a warning or a delta tone; the default is the text
    /// color of the table.
    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }
}

impl<T: Into<SharedString>> From<T> for DataCell {
    fn from(text: T) -> Self {
        Self::text(text)
    }
}

/// The least width of a table with `columns`: the padding on both sides, the fixed widths, the
/// least width of the flexible columns and the gaps between them.
fn min_width(columns: &[DataColumn], look: Look) -> f32 {
    let widths: f32 = columns
        .iter()
        .map(|column| match column.width {
            Width::Flex => look.flex_min,
            Width::Fixed(width) => width,
        })
        .sum();
    let gaps = columns.len().saturating_sub(1) as f32 * look.gap;
    2.0 * look.padding_x + widths + gaps
}

/// A read-only table in a bordered `raised` card: an optional header row in `fg_subtle`, then one
/// row per [`Self::row`], each line separated by a `border` rule, and an optional totals row
/// ([`Self::total_row`]). Cells are 12.5 px, and the whole table can be set in the monospace font
/// with [`Self::mono`].
#[derive(IntoElement)]
pub struct DataTable {
    id: ElementId,
    columns: Vec<DataColumn>,
    rows: Vec<Vec<DataCell>>,
    total: Option<Vec<DataCell>>,
    header: bool,
    mono: bool,
    sort: Option<DataSort>,
    on_sort: Option<SortHandler>,
}

impl DataTable {
    /// A table with no columns, to give the scrolling area `id`.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            columns: Vec::new(),
            rows: Vec::new(),
            total: None,
            header: true,
            mono: false,
            sort: None,
            on_sort: None,
        }
    }

    /// Adds a column.
    pub fn column(mut self, column: DataColumn) -> Self {
        self.columns.push(column);
        self
    }

    /// Adds a row of cells, one per column in order; a plain `&str` or `String` becomes a text
    /// cell. Missing cells are left empty and extra ones are ignored.
    pub fn row<C: Into<DataCell>>(mut self, cells: impl IntoIterator<Item = C>) -> Self {
        self.rows.push(cells.into_iter().map(Into::into).collect());
        self
    }

    /// Sets the totals row, after every other row: semibold, on a `hover` tint, below a
    /// `border_strong` rule. Like [`Self::row`], one cell per column.
    pub fn total_row<C: Into<DataCell>>(mut self, cells: impl IntoIterator<Item = C>) -> Self {
        self.total = Some(cells.into_iter().map(Into::into).collect());
        self
    }

    /// Shows or hides the header row (shown by default).
    pub fn header(mut self, header: bool) -> Self {
        self.header = header;
        self
    }

    /// Sets the whole table in the monospace font, so numbers line up.
    pub fn mono(mut self, mono: bool) -> Self {
        self.mono = mono;
        self
    }

    /// Names the column (by index) the rows are sorted by, and the direction: its header shows an
    /// arrow and the label turns `fg`. `None` (the default) leaves every sortable header neutral.
    pub fn sort(mut self, sort: Option<DataSort>) -> Self {
        self.sort = sort;
        self
    }

    /// Called with the column index when the header of a [`DataColumn::sortable`] column is
    /// clicked. The app reorders its rows and passes the new [`Self::sort`].
    pub fn on_sort(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_sort = Some(Rc::new(handler));
        self
    }
}

/// A row laid out over `columns`: `cells` in order, with the column widths and alignment.
fn line(
    columns: &[DataColumn],
    cells: Vec<Option<AnyElement>>,
    look: Look,
    height: f32,
    text_size: f32,
) -> Div {
    line_with(columns, cells, Vec::new(), look, height, text_size)
}

/// [`line`], with `extras` placed in the cell of the same index over its content (the handles of
/// the header).
fn line_with(
    columns: &[DataColumn],
    cells: Vec<Option<AnyElement>>,
    extras: Vec<Option<AnyElement>>,
    look: Look,
    height: f32,
    text_size: f32,
) -> Div {
    let mut extras = extras.into_iter();
    // `w_full`: a virtualized row is laid out on its own, and would otherwise be as wide as
    // its content, giving the flex column a different width on every row.
    let mut row = h_flex()
        .w_full()
        .h(px(height))
        .items_center()
        .gap(px(look.gap))
        .px(px(look.padding_x))
        .text_size(px(text_size));
    for (column, cell) in columns.iter().zip(cells) {
        let mut slot = div();
        slot = match column.width {
            Width::Flex => slot.flex_1().min_w(px(look.flex_min)).overflow_hidden(),
            Width::Fixed(width) => slot.flex_none().w(px(width)),
        };
        if column.align == DataAlign::Right {
            slot = slot.text_right();
        }
        if let Some(element) = cell {
            slot = slot.child(element);
        }
        if let Some(Some(extra)) = extras.next() {
            slot = slot.relative().child(extra);
        }
        row = row.child(slot);
    }
    row
}

/// The header cells of `columns`: the plain label, or for a sortable column the label and its
/// sort icon, clickable when `on_sort` is set.
fn header_cells(
    columns: &[DataColumn],
    sort: Option<DataSort>,
    on_sort: Option<&SortHandler>,
    palette: &Palette,
) -> Vec<Option<AnyElement>> {
    columns
        .iter()
        .enumerate()
        .map(|(index, column)| {
            if !column.sortable {
                // Truncated like the body's cells, so a narrow flexible column never wraps it.
                return Some(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(column.label.clone())
                        .into_any_element(),
                );
            }
            let sorted = sort.and_then(|(sorted, order)| (sorted == index).then_some(order));
            Some(sortable_header(
                index,
                column,
                sorted,
                on_sort.cloned(),
                palette,
            ))
        })
        .collect()
}

/// The header of a sortable column: the label (in `fg` while it is the sorted one) followed by an
/// 11 px arrow, or by the neutral up-down icon at half opacity. With a handler it is clickable and
/// the label turns `fg` on hover.
fn sortable_header(
    index: usize,
    column: &DataColumn,
    sorted: Option<SortOrder>,
    on_sort: Option<SortHandler>,
    palette: &Palette,
) -> AnyElement {
    let size = px(TABLE_SORT_ICON_SIZE);
    let icon = match sorted {
        Some(SortOrder::Ascending) => {
            Icon::new(gpui_kit::assets::IconName::ArrowUp).with_size(size)
        }
        Some(SortOrder::Descending) => {
            Icon::new(gpui_kit::assets::IconName::ArrowDown).with_size(size)
        }
        None => Icon::new(gpui_kit::assets::IconName::ChevronsUpDown)
            .with_size(size)
            .opacity(NEUTRAL_SORT_ICON_OPACITY),
    };
    let fg = palette.fg;
    h_flex()
        .id(("sort", index))
        .items_center()
        .gap(px(SORT_ICON_GAP))
        .when(column.align == DataAlign::Right, |cell| cell.justify_end())
        .when(sorted.is_some(), |cell| cell.text_color(fg))
        .child(div().min_w_0().truncate().child(column.label.clone()))
        .child(icon)
        .when_some(on_sort, |cell, handler| {
            cell.cursor_pointer()
                .hover(move |style| style.text_color(fg))
                .on_click(move |_, window, cx| handler(index, window, cx))
        })
        .into_any_element()
}

/// The elements of one body row's `cells`, padded with empty cells up to `columns` entries.
fn body_cells(cells: Vec<DataCell>, columns: usize) -> Vec<Option<AnyElement>> {
    let mut cells: Vec<Option<AnyElement>> = cells
        .into_iter()
        .map(|cell| {
            let element = match cell.content {
                Content::Text(text) => div().min_w_0().truncate().child(text).into_any_element(),
                Content::Element(element) => element,
            };
            let element = match cell.color {
                Some(color) => div().text_color(color).child(element).into_any_element(),
                None => element,
            };
            Some(element)
        })
        .collect();
    cells.resize_with(columns, || None);
    cells
}

impl RenderOnce for DataTable {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        let Self {
            id,
            columns,
            rows,
            total,
            header,
            mono,
            sort,
            on_sort,
        } = self;
        let table_min_width = min_width(&columns, TABLE_LOOK);

        let header_row = header.then(|| {
            let cells = header_cells(&columns, sort, on_sort.as_ref(), &palette);
            line(
                &columns,
                cells,
                TABLE_LOOK,
                TABLE_LOOK.header_height,
                HEADER_TEXT_SIZE,
            )
            .border_b_1()
            .border_color(palette.border)
            .text_color(palette.fg_subtle)
            .font_weight(FontWeight::MEDIUM)
        });

        // The card's border closes the last row: a border of its own would poke out past the
        // rounded corners, since `overflow_hidden` clips to a plain rectangle.
        let last = rows.len().saturating_sub(1);
        let total_row = total.map(|cells| {
            let cells = body_cells(cells, columns.len());
            line(
                &columns,
                cells,
                TABLE_LOOK,
                TABLE_LOOK.row_height,
                TABLE_LOOK.body_text,
            )
            .border_t_1()
            .border_color(palette.border_strong)
            .bg(palette.hover)
            .font_weight(FontWeight::SEMIBOLD)
        });
        let body = rows.into_iter().enumerate().map(|(index, cells)| {
            let cells = body_cells(cells, columns.len());
            line(
                &columns,
                cells,
                TABLE_LOOK,
                TABLE_LOOK.row_height,
                TABLE_LOOK.body_text,
            )
            // The totals row draws its own, stronger rule above it.
            .when(index < last, |row| row.border_b_1())
            .border_color(palette.border)
        });

        // A plain gpui scroll area, not gpui-kit's `overflow_x_scrollbar`, which turns the vertical
        // wheel into a sideways scroll: a page scrolled with the wheel would stop scrolling, and
        // the table would slide sideways instead, as soon as the table came under the pointer.
        // Keyed by the table's id, so every table keeps its own scroll position.
        let handle = window
            .use_keyed_state(ElementId::from((id.clone(), "columns")), cx, |_, _| {
                ScrollHandle::new()
            })
            .read(cx)
            .clone();
        let sideways = div().absolute().inset_0().child(
            Scrollbar::new(&handle)
                .axis(ScrollbarAxis::Horizontal)
                .id((id.clone(), "scrollbar")),
        );

        v_flex()
            .relative()
            .border_1()
            .border_color(palette.border)
            .rounded(px(RADIUS_LG))
            .bg(palette.raised)
            .overflow_hidden()
            .when(mono, |this| this.font_family(MONO_FAMILY))
            .child(
                div()
                    .id(id)
                    .w_full()
                    // A row, as gpui-kit's scroll area was: the table keeps its natural width and
                    // scrolls when it is wider than the card, instead of wrapping its headers.
                    .flex()
                    .flex_row()
                    .restrict_scroll_to_axis()
                    .overflow_x_scroll()
                    .track_scroll(&handle)
                    .child(
                        v_flex()
                            .min_w(px(table_min_width))
                            .children(header_row)
                            .children(body)
                            .children(total_row),
                    ),
            )
            .child(sideways)
    }
}

/// A callback producing the cells of the rows in a range, one `Vec<DataCell>` per row.
type RowsFn = Rc<dyn Fn(Range<usize>, &mut Window, &mut App) -> Vec<Vec<DataCell>>>;
/// A callback giving the background of a row by its index.
type RowBackgroundFn = Rc<dyn Fn(usize) -> Option<Hsla>>;

/// [`DataTable`] for lists too long to hold as elements: a fixed header over a body that is a gpui
/// `uniform_list`, so only the visible rows are built, from the app's callback. It costs the same
/// with 10 rows or 1,000,000: the table only needs the row count, never the rows themselves.
///
/// It fills the space its parent gives it (the parent must have a definite height, for example a
/// flex column child with `flex_1().min_h_0()`), with the header fixed on top and a vertical
/// scrollbar. Flexible columns shrink and their cells truncate down to their least width; below
/// the table's least width the header and the rows scroll sideways together, like [`DataTable`].
///
/// ```ignore
/// VirtualDataTable::new("requests", rows.len(), move |range, _window, _cx| {
///     range.map(|ix| vec![DataCell::text(rows[ix].id.to_string()), DataCell::text(rows[ix].url.clone())])
///         .collect()
/// })
/// .column(DataColumn::numeric("#").sortable())
/// .column(DataColumn::new("URL").sortable())
/// .sort(Some((0, SortOrder::Ascending)))
/// .on_sort(|column, _window, cx| { /* reorder, then notify */ })
/// .row_background(|ix| errors.contains(&ix).then_some(danger_tint))
/// .empty_message("No request matches the filters")
/// .mono(true)
/// ```
#[derive(IntoElement)]
pub struct VirtualDataTable {
    id: ElementId,
    columns: Vec<DataColumn>,
    row_count: usize,
    rows: RowsFn,
    mono: bool,
    sort: Option<DataSort>,
    on_sort: Option<SortHandler>,
    row_background: Option<RowBackgroundFn>,
    scroll_handle: Option<UniformListScrollHandle>,
    empty_message: Option<SharedString>,
    selected: Option<usize>,
    on_row_click: Option<RowClickHandler>,
    on_resize: Option<ResizeHandler>,
    frameless: bool,
}

impl VirtualDataTable {
    /// A table of `row_count` rows with no columns yet. `rows` is called with the range of rows
    /// that are on screen (a few dozen, never the whole list) and returns their cells in order,
    /// one `Vec<DataCell>` per row; missing cells are left empty, extra ones ignored. It may be
    /// called again on every frame, so it must be cheap (index into the app's data, no sorting).
    pub fn new(
        id: impl Into<ElementId>,
        row_count: usize,
        rows: impl Fn(Range<usize>, &mut Window, &mut App) -> Vec<Vec<DataCell>> + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            columns: Vec::new(),
            row_count,
            rows: Rc::new(rows),
            mono: false,
            sort: None,
            on_sort: None,
            row_background: None,
            scroll_handle: None,
            empty_message: None,
            selected: None,
            on_row_click: None,
            on_resize: None,
            frameless: false,
        }
    }

    /// Adds a column.
    pub fn column(mut self, column: DataColumn) -> Self {
        self.columns.push(column);
        self
    }

    /// Sets the body rows (not the header) in the monospace font, so numbers line up.
    pub fn mono(mut self, mono: bool) -> Self {
        self.mono = mono;
        self
    }

    /// Names the sorted column and its direction, see [`DataTable::sort`].
    pub fn sort(mut self, sort: Option<DataSort>) -> Self {
        self.sort = sort;
        self
    }

    /// Called with the column index when a sortable header is clicked, see
    /// [`DataTable::on_sort`].
    pub fn on_sort(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_sort = Some(Rc::new(handler));
        self
    }

    /// A background for some rows, by row index (a tinted error row). `None` leaves a row on the
    /// card. Called once per visible row on every frame. Hovering a row layers the hover fill over
    /// its background.
    pub fn row_background(mut self, background: impl Fn(usize) -> Option<Hsla> + 'static) -> Self {
        self.row_background = Some(Rc::new(background));
        self
    }

    /// Uses the app's scroll handle, so it can move the list (`scroll_to_item(0,
    /// ScrollStrategy::Top)` when the filters change). Without one the table keeps its own.
    pub fn track_scroll(mut self, handle: &UniformListScrollHandle) -> Self {
        self.scroll_handle = Some(handle.clone());
        self
    }

    /// The message centered in the body when `row_count` is 0, in `fg_subtle`. Without one an
    /// empty table shows only its header.
    pub fn empty_message(mut self, message: impl Into<SharedString>) -> Self {
        self.empty_message = Some(message.into());
        self
    }

    /// Paints row `index` as the selected one, in `list_active`, over any `row_background`.
    pub fn selected(mut self, index: Option<usize>) -> Self {
        self.selected = index;
        self
    }

    /// Called with the row's index when a row is clicked; the rows then show the pointer.
    pub fn on_row_click(
        mut self,
        handler: impl Fn(usize, &ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_row_click = Some(Rc::new(handler));
        self
    }

    /// Called as the user drags the edge of a [`DataColumn::resizable`] column in the header
    /// ([`ColumnResize::Drag`] with its new width, then [`ColumnResize::End`]), or double clicks
    /// it ([`ColumnResize::Fit`]). The app keeps the widths and gives them back as the columns'
    /// [`DataColumn::width`]. Without a handler no edge can be dragged.
    pub fn on_resize(
        mut self,
        handler: impl Fn(ColumnResize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_resize = Some(Rc::new(handler));
        self
    }

    /// Drops the card (its border, corners, background and the rules between rows), for a table
    /// that fills a pane of its own.
    pub fn frameless(mut self, frameless: bool) -> Self {
        self.frameless = frameless;
        self
    }
}

/// The handles of the header's resizable edges, one per cell (most of them `None`). Pressing one
/// starts a drag in `drag`, a double click asks the app to fit the column.
fn resize_handles(
    columns: &[DataColumn],
    look: Look,
    drag: &Entity<Option<ColumnDrag>>,
    dragging: Option<usize>,
    on_resize: &ResizeHandler,
    palette: &Palette,
) -> Vec<Option<AnyElement>> {
    let mut handles: Vec<Option<AnyElement>> = columns.iter().map(|_| None).collect();
    for left in 0..columns.len().saturating_sub(1) {
        let Some((column, on_left)) = edge_owner(columns, left) else {
            continue;
        };
        let start_width = columns[column].fixed_width().unwrap_or(RESIZE_MIN_WIDTH);
        let offset = px(-(look.gap + RESIZE_HANDLE_WIDTH) / 2.0);
        let active = dragging == Some(column);
        let (mark, accent) = (palette.border, palette.accent);
        let drag = drag.clone();
        let on_resize = Rc::clone(on_resize);
        let handle = div()
            .id(("column-resize", column))
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(RESIZE_HANDLE_WIDTH))
            .when(on_left, |handle| handle.left(offset))
            .when(!on_left, |handle| handle.right(offset))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::ResizeLeftRight)
            .group("resize")
            .child(
                div()
                    .w(px(1.0))
                    .h(px(RESIZE_MARK_HEIGHT))
                    .bg(if active { accent } else { mark })
                    .group_hover("resize", move |style| style.bg(accent).w(px(2.0))),
            )
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                cx.stop_propagation();
                if event.click_count >= 2 {
                    on_resize(ColumnResize::Fit { column }, window, cx);
                    return;
                }
                let sign = if on_left { -1.0 } else { 1.0 };
                drag.update(cx, |drag, cx| {
                    *drag = Some(ColumnDrag {
                        column,
                        start_x: event.position.x,
                        start_width,
                        sign,
                    });
                    cx.notify();
                });
            });
        handles[column] = Some(handle.into_any_element());
    }
    handles
}

/// While a column's edge is dragged, listens to the whole window in the capture phase for the
/// moves and the release, as [`super::Splitter`] does, and shows the resize cursor everywhere.
fn column_drag_tracker(
    state: ColumnDrag,
    drag: Entity<Option<ColumnDrag>>,
    on_resize: ResizeHandler,
) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            window.set_window_cursor_style(CursorStyle::ResizeLeftRight);
            let ended = Rc::new(Cell::new(false));
            let release = {
                let (ended, drag, on_resize) =
                    (Rc::clone(&ended), drag.clone(), Rc::clone(&on_resize));
                Rc::new(move |window: &mut Window, cx: &mut App| {
                    if ended.replace(true) {
                        return;
                    }
                    drag.update(cx, |drag, cx| {
                        *drag = None;
                        cx.notify();
                    });
                    on_resize(
                        ColumnResize::End {
                            column: state.column,
                        },
                        window,
                        cx,
                    );
                })
            };
            window.on_mouse_event({
                let (ended, release, on_resize) = (
                    Rc::clone(&ended),
                    Rc::clone(&release),
                    Rc::clone(&on_resize),
                );
                move |event: &MouseMoveEvent, phase, window, cx| {
                    if !phase.capture() || ended.get() {
                        return;
                    }
                    if event.dragging() {
                        let moved = f32::from(event.position.x - state.start_x);
                        let width = dragged_width(state.start_width, moved, state.sign);
                        on_resize(
                            ColumnResize::Drag {
                                column: state.column,
                                width,
                            },
                            window,
                            cx,
                        );
                    } else {
                        release(window, cx);
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase.capture() && event.button == MouseButton::Left {
                    release(window, cx);
                }
            });
        },
    )
    .absolute()
    .size_full()
}

impl RenderOnce for VirtualDataTable {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        let Self {
            id,
            columns,
            row_count,
            rows,
            mono,
            sort,
            on_sort,
            row_background,
            scroll_handle,
            empty_message,
            selected,
            on_row_click,
            on_resize,
            frameless,
        } = self;
        let look = VIRTUAL_LOOK;
        let drag =
            window.use_keyed_state((id.clone(), "column-drag"), cx, |_, _| None::<ColumnDrag>);
        let dragging = drag.read(cx).map(|state| state.column);
        let handles = match &on_resize {
            Some(on_resize) => resize_handles(&columns, look, &drag, dragging, on_resize, &palette),
            None => Vec::new(),
        };
        let tracker = match (*drag.read(cx), &on_resize) {
            (Some(state), Some(on_resize)) => Some(column_drag_tracker(
                state,
                drag.clone(),
                Rc::clone(on_resize),
            )),
            _ => None,
        };
        let table_min_width = min_width(&columns, look);

        // Keyed by the table's id, like the scroll state of the plain table.
        let handle = scroll_handle.unwrap_or_else(|| {
            window
                .use_keyed_state(id.clone(), cx, |_, _| UniformListScrollHandle::new())
                .read(cx)
                .clone()
        });

        let header_row = line_with(
            &columns,
            header_cells(&columns, sort, on_sort.as_ref(), &palette),
            handles,
            look,
            look.header_height,
            HEADER_TEXT_SIZE,
        )
        .id((id.clone(), "header"))
        .flex_none()
        .border_b_1()
        .border_color(palette.border)
        .text_color(palette.fg_subtle)
        .font_weight(FontWeight::MEDIUM);

        let body = if row_count == 0 {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p(px(40.0))
                .text_center()
                .text_color(palette.fg_subtle)
                .children(empty_message)
                .into_any_element()
        } else {
            let rule = palette.border.opacity(ROW_RULE_OPACITY);
            let (hover, active) = (palette.hover, palette.list_active);
            let columns = Rc::new(columns);
            let tabular = FontFeatures(Arc::new(vec![("tnum".to_string(), 1)]));
            let list = uniform_list((id.clone(), "rows"), row_count, move |range, window, cx| {
                let start = range.start;
                rows(range, window, cx)
                    .into_iter()
                    .enumerate()
                    .map(|(offset, cells)| {
                        let index = start + offset;
                        let background = row_background.as_ref().and_then(|f| f(index));
                        let background = match selected == Some(index) {
                            true => Some(background.map_or(active, |color| color.blend(active))),
                            false => background,
                        };
                        let hover = background.map_or(hover, |color| color.blend(hover));
                        let on_row_click = on_row_click.clone();
                        line(
                            &columns,
                            body_cells(cells, columns.len()),
                            look,
                            look.row_height,
                            look.body_text,
                        )
                        .id(("row", index))
                        .when(!frameless, |row| row.border_b_1().border_color(rule))
                        .font_features(tabular.clone())
                        .when(mono, |row| row.font_family(MONO_FAMILY))
                        .when_some(background, |row, color| row.bg(color))
                        .hover(move |style| style.bg(hover))
                        .when_some(on_row_click, |row, handler| {
                            row.cursor_pointer().on_click(move |event, window, cx| {
                                handler(index, event, window, cx)
                            })
                        })
                    })
                    .collect()
            })
            .track_scroll(&handle)
            .size_full();
            div().flex_1().min_h_0().child(list).into_any_element()
        };
        // A plain gpui scroll area, not gpui-kit's `overflow_x_scrollbar`, which turns the vertical
        // wheel into a sideways scroll and so would scroll both ways at once over the rows.
        let columns_id = ElementId::from((id.clone(), "columns"));
        let columns_handle = window
            .use_keyed_state(columns_id.clone(), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        let sideways = div().absolute().inset_0().child(
            Scrollbar::new(&columns_handle)
                .axis(ScrollbarAxis::Horizontal)
                .id((id.clone(), "columns-scrollbar")),
        );
        // Over the visible body, not inside the sideways scroll, so it stays in view.
        let scrollbar = (row_count > 0).then(|| {
            overlay(&handle, Some((id.clone(), "scrollbar").into()), &palette)
                .top(px(look.header_height + 1.0))
        });

        v_flex()
            .relative()
            .size_full()
            .min_h_0()
            .when(!frameless, |table| {
                table
                    .border_1()
                    .border_color(palette.border)
                    .rounded(px(RADIUS_LG))
                    .bg(palette.raised)
            })
            .overflow_hidden()
            .child(
                div()
                    .id(columns_id)
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .restrict_scroll_to_axis()
                    .overflow_x_scroll()
                    .track_scroll(&columns_handle)
                    .child(
                        v_flex()
                            .h_full()
                            .w_full()
                            .min_w(px(table_min_width))
                            .child(header_row)
                            .child(body),
                    ),
            )
            .children(scrollbar)
            .child(sideways)
            .children(tracker)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DATA_TABLE_COL_GAP, DATA_TABLE_FLEX_MIN_WIDTH, DATA_TABLE_NUMERIC_COL_WIDTH,
        DATA_TABLE_PADDING_X, DataAlign, DataColumn, RESIZE_MIN_WIDTH, TABLE_LOOK, VIRTUAL_LOOK,
        Width, dragged_width, edge_owner, min_width,
    };

    #[test]
    fn an_edge_resizes_the_fixed_resizable_column_next_to_it() {
        let columns = [
            DataColumn::new("Message"),
            DataColumn::new("Author").width(150.0).resizable(),
            DataColumn::new("Date").width(110.0),
            DataColumn::new("Id").width(70.0).resizable(),
        ];
        // Right of the flexible Message, each edge drags the left edge of the column after it.
        assert_eq!(edge_owner(&columns, 0), Some((1, true)));
        // Date is not resizable.
        assert_eq!(edge_owner(&columns, 1), None);
        assert_eq!(edge_owner(&columns, 2), Some((3, true)));
        assert_eq!(edge_owner(&columns, 3), None);
        // Left of the flexible column, the edge drags the right edge of the column before it.
        let first = [
            DataColumn::new("#").width(40.0).resizable(),
            DataColumn::new("Name"),
        ];
        assert_eq!(edge_owner(&first, 0), Some((0, false)));
        assert_eq!(
            edge_owner(&[DataColumn::new("A"), DataColumn::new("B")], 0),
            None
        );
    }

    #[test]
    fn a_dragged_width_follows_the_pointer_down_to_the_least_width() {
        assert_eq!(dragged_width(150.0, 30.0, 1.0), 180.0);
        assert_eq!(dragged_width(150.0, 30.0, -1.0), 120.0);
        assert_eq!(dragged_width(150.0, -500.0, 1.0), RESIZE_MIN_WIDTH);
    }

    #[test]
    fn min_width_adds_padding_widths_and_gaps() {
        let columns = [
            DataColumn::new("Name"),
            DataColumn::numeric("Count"),
            DataColumn::new("Other").width(100.0),
        ];
        let expected = 2.0 * DATA_TABLE_PADDING_X
            + DATA_TABLE_FLEX_MIN_WIDTH
            + DATA_TABLE_NUMERIC_COL_WIDTH
            + 100.0
            + 2.0 * DATA_TABLE_COL_GAP;
        assert_eq!(min_width(&columns, TABLE_LOOK), expected);
    }

    #[test]
    fn an_empty_table_is_only_its_padding() {
        assert_eq!(min_width(&[], TABLE_LOOK), 2.0 * DATA_TABLE_PADDING_X);
    }

    #[test]
    fn a_numeric_column_is_right_aligned_and_fixed() {
        let column = DataColumn::numeric("p95");
        assert_eq!(column.align, DataAlign::Right);
        assert_eq!(column.width, Width::Fixed(DATA_TABLE_NUMERIC_COL_WIDTH));
    }

    #[test]
    fn columns_are_not_sortable_until_asked() {
        assert!(!DataColumn::new("Name").sortable);
        assert!(DataColumn::new("Name").sortable().sortable);
    }

    #[test]
    fn the_virtual_look_matches_the_design_column_template() {
        // `84px 92px 56px minmax(0,1fr) 72px 200px 72px`, gap 12, padding 14, except that the
        // flexible column keeps the plain table's least width before the table scrolls sideways.
        let columns = [
            DataColumn::new("#").width(84.0),
            DataColumn::new("t").width(92.0),
            DataColumn::new("VU").width(56.0),
            DataColumn::new("URL"),
            DataColumn::new("status").width(72.0),
            DataColumn::new("latency").width(200.0),
            DataColumn::new("size").width(72.0),
        ];
        assert_eq!(
            min_width(&columns, VIRTUAL_LOOK),
            2.0 * 14.0
                + 84.0
                + 92.0
                + 56.0
                + DATA_TABLE_FLEX_MIN_WIDTH
                + 72.0
                + 200.0
                + 72.0
                + 6.0 * 12.0
        );
    }
}
