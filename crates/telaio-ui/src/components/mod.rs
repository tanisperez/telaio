//! The standard components: one file per component, each a `RenderOnce` struct with builder
//! methods (or a function for the smallest ones), reading colors only from [`crate::Palette`]
//! and sizes only from [`crate::metrics`].
//!
//! The `telaio-gallery` binary renders every one of them in every state.

pub mod buttons;
pub mod card;
pub mod chip;
pub mod close_button;
pub mod code_editor;
pub mod command_palette;
pub mod control_halo;
pub mod data_table;
pub mod document_tabs;
pub mod edit_menu;
pub mod editable_table;
pub mod empty_state;
pub mod font_preview;
pub mod hover_input;
pub mod icon_button;
pub mod inline_message;
pub mod key_cap;
pub mod key_value_table;
pub mod menu_entries;
pub mod menu_rows;
pub mod menu_trigger;
pub mod modal;
pub mod notice_bar;
pub mod notice_button;
pub mod number_stepper;
pub mod progress_bar;
pub mod scrollbar;
pub mod searchable_menu;
pub mod searchable_select;
pub mod section_label;
pub mod segmented_control;
pub mod select_trigger;
pub mod settings;
pub mod shortcuts;
pub mod slider;
pub mod splitter;
pub mod status_badge;
pub mod switch_halo;
pub mod tab_menu;
pub mod text_area;
pub mod text_field;
pub mod theme_card;
pub mod theme_picker;
pub mod time_series_chart;
pub mod title_controls;
pub mod tree_row;
pub mod tri_checkbox;
pub mod underline_tabs;
pub mod workspace_switcher;

pub use buttons::{DangerButton, GhostButton, NeutralButtonExt, PrimaryButton, SecondaryButton};
pub use card::Card;
pub use chip::Chip;
pub use close_button::CloseButton;
pub use code_editor::CodeEditor;
pub use command_palette::{
    CommandPalette, PaletteHandles, PaletteHints, highlighted, icon_leading, palette_list,
    palette_row,
};
pub use control_halo::{
    LabelledControl, checkbox_halo, labelled_checkbox, labelled_radio, radio_halo,
};
pub use data_table::{
    ColumnResize, DataAlign, DataCell, DataColumn, DataSort, DataTable, VirtualDataTable,
};
pub use document_tabs::{DocumentTab, DocumentTabs};
pub use edit_menu::{
    EditActions, EditState, edit_entries, edit_menu_area, edit_menu_area_with, input_edit_state,
    no_input_menu,
};
pub use editable_table::{EditableCell, EditableColumn, EditableRow, EditableTable};
pub use empty_state::EmptyState;
pub use font_preview::FontPreview;
pub use hover_input::{HoverInput, input_halo};
pub use icon_button::IconButton;
pub use inline_message::{InlineMessage, InlineMessageKind};
pub use key_cap::KeyCap;
pub use key_value_table::{KeyValueRow, KeyValueTable, SortColumn, SortOrder};
pub use menu_entries::{MenuArea, MenuEntries, MenuEntry, MenuItem};
pub use menu_rows::{
    menu_choice_item, menu_described_item, menu_shortcut_item, menu_toggle_item, rich_menu_width,
};
pub use menu_trigger::{MenuTrigger, OpenOnClickExt};
pub use modal::{
    ConfirmDialog, MODAL_INNER_RADIUS, ModalPlacement, framed_dialog, modal_body, modal_footer,
    modal_header, modal_header_with_icon, modal_header_without_close, modal_hints,
    open_confirm_dialog,
};
pub use notice_bar::NoticeBar;
pub use notice_button::NoticeButton;
pub use number_stepper::NumberStepper;
pub use progress_bar::ProgressBar;
pub use scrollbar::{PaintedAcross, ScrollbarOverlay};
pub use searchable_menu::{
    MenuAction, MenuGroup, MenuHeader, MenuRow, SearchableMenu, SearchableMenuEvent,
    SearchableMenuState, SubmenuEntry, SubmenuItem,
};
pub use searchable_select::{
    ColorPreview, PaddedOptions, SearchableSelect, SelectHandle, SelectOption, on_pick, pick,
    select_state, set_options,
};
pub use section_label::SectionLabel;
pub use segmented_control::{SegmentedControl, SegmentedItem};
pub use select_trigger::{select_label_row, select_trigger};
pub use settings::{
    LabeledRow, SectionHeading, SettingsCategory, SettingsLayout, settings_dialog, settings_section,
};
pub use shortcuts::{
    MODIFIER_KEY, OPEN_SHORTCUTS_KEYSTROKE, Shortcut, ShortcutGroup, open_hint, open_keys,
    open_shortcuts_dialog, open_tooltip,
};
pub use slider::{Slider, SliderEvent, SliderState, SliderValue};
pub use splitter::{Splitter, SplitterDrag};
pub use status_badge::StatusBadge;
pub use switch_halo::switch_halo;
pub use tab_menu::{
    CloseScope, PathItems, TabMenuTarget, UnsavedChoice, close_item, close_targets, copy_path,
    open_unsaved_dialog, path_items, reveal_path, tab_close_items,
};
pub use text_area::TextArea;
pub use text_field::{input_line_height, text_field, text_field_with_error};
pub use theme_card::ThemeCard;
pub use theme_picker::ThemePicker;
pub use time_series_chart::{
    AxisSide, ChartAxis, ChartLabel, ChartSelection, ChartSeries, LabelPlacement, ReferenceLine,
    SeriesStyle, TimeSeriesChart,
};
pub use title_controls::{no_drag, title_button, vertical_divider};
pub use tree_row::TreeRow;
pub use tri_checkbox::{CheckState, TriCheckbox};
pub use underline_tabs::{UnderlineTabItem, UnderlineTabs};
pub use workspace_switcher::{
    SwitcherAction, SwitcherEvent, SwitcherGroup, SwitcherLocation, WorkspaceSwitcher,
    WorkspaceSwitcherState,
};
