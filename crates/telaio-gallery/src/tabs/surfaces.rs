//! The "Surfaces" tab: theme cards, the card and the modals.

use std::rc::Rc;

use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use telaio_ui::components::modal::ConfirmDialog;
use telaio_ui::components::scrollbar::across_overlay;
use telaio_ui::components::{
    Card, DangerButton, GhostButton, IconButton, MODIFIER_KEY, ModalPlacement, PrimaryButton,
    SecondaryButton, SectionLabel, Shortcut, ShortcutGroup, Splitter, SplitterDrag, ThemeCard,
    ThemePicker, framed_dialog, modal_body, modal_footer, modal_header_with_icon,
    modal_header_without_close, open_confirm_dialog, open_shortcuts_dialog, open_tooltip,
};
use telaio_ui::metrics::{MODAL_WIDTH_DEFAULT, SCROLLBAR_GUTTER};
use telaio_ui::{PaletteExt, ThemeChoice};

use crate::gallery::{Gallery, section};

/// What one "Modals" button opens.
#[derive(Clone, Copy)]
struct ModalSpec {
    label: &'static str,
    title: &'static str,
    width: f32,
    height: Option<f32>,
    placement: ModalPlacement,
    closable: bool,
}

/// One modal per placement, a fixed height one whose body scrolls, one whose long title wraps
/// and one without the close button.
const MODALS: [ModalSpec; 6] = [
    ModalSpec {
        label: "Centered",
        title: "Centered modal",
        width: MODAL_WIDTH_DEFAULT,
        height: None,
        placement: ModalPlacement::Centered,
        closable: true,
    },
    ModalSpec {
        label: "Top, default",
        title: "Top modal, a tenth down",
        width: MODAL_WIDTH_DEFAULT,
        height: None,
        placement: ModalPlacement::DEFAULT,
        closable: true,
    },
    ModalSpec {
        label: "Top, 30% (min 80)",
        title: "Top modal, 30% down",
        width: 560.0,
        height: None,
        placement: ModalPlacement::Top {
            fraction: 0.3,
            min: 80.0,
        },
        closable: true,
    },
    ModalSpec {
        label: "Fixed height, scrolling",
        title: "Fixed height modal",
        width: 520.0,
        height: Some(380.0),
        placement: ModalPlacement::Centered,
        closable: true,
    },
    ModalSpec {
        label: "Long title",
        title: "Delete Build caches and Go modules permanently, with every file inside them?",
        width: 420.0,
        height: None,
        placement: ModalPlacement::Centered,
        closable: true,
    },
    ModalSpec {
        label: "No close button",
        title: "Exporting, only Cancel ends it",
        width: MODAL_WIDTH_DEFAULT,
        height: None,
        placement: ModalPlacement::Centered,
        closable: false,
    },
];

/// The cheat sheet's demo: two groups, one long enough to scroll on a short window.
fn sample_shortcuts() -> Vec<ShortcutGroup> {
    vec![
        ShortcutGroup {
            title: "General".into(),
            shortcuts: vec![
                Shortcut::new("Command palette", &[MODIFIER_KEY, "K"]),
                Shortcut::new("Settings", &[MODIFIER_KEY, ","]),
                Shortcut::open_sheet(),
            ],
        },
        ShortcutGroup {
            title: "Navigation".into(),
            shortcuts: vec![
                Shortcut::new("Go back", &["Alt", "\u{2190}"]),
                Shortcut::new("Go forward", &["Alt", "\u{2192}"]),
                Shortcut::new("Up one level", &["Backspace"]),
                Shortcut::new("Close the panel", &["Esc"]),
            ],
        },
    ]
}

impl Gallery {
    /// The sections of the tab, in order.
    pub(crate) fn render_surfaces_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .w_full()
            .gap_6()
            .child(section("Theme picker", self.render_theme_picker(cx)))
            .child(section("Theme cards", self.render_theme_cards(cx)))
            .child(section("Card", self.render_card()))
            .child(section("Splitter", self.render_splitter(cx)))
            .child(section("Horizontal scrollbar", self.render_across(cx)))
            .child(section("Modals", self.render_modals(cx)))
            .child(section("Settings", self.render_settings_demo(cx)))
            .child(section("Feature cards", self.render_feature_cards(cx)))
    }

    /// The Features page of Settings, with two sample features; the second one has a row of its
    /// own while it is on.
    pub(crate) fn render_feature_cards(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        let palette = cx.palette();
        div()
            .max_w(px(560.0))
            .children(telaio_app::features::features_page(
                &self.features,
                "Parts of the app that can be turned off. Off, a feature loads nothing.",
                |feature| match feature {
                    DemoFeature::Index => vec![
                        div()
                            .text_size(px(12.0))
                            .child("Its own settings go here.")
                            .into_any_element(),
                    ],
                    DemoFeature::Minimap => Vec::new(),
                },
                move |feature, on, _, cx| {
                    let _ = weak.update(cx, |gallery, cx| {
                        gallery.features.set(feature, on);
                        cx.notify();
                    });
                },
                &palette,
            ))
    }

    /// Theme picker: a click changes the gallery's color theme, as the toolbar's menu.
    pub(crate) fn render_theme_picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        div().max_w(px(640.0)).child(
            ThemePicker::new("gallery-color-theme", self.sample).on_select(
                move |theme, window, cx| {
                    let _ = weak.update(cx, |this, cx| this.set_sample(theme, window, cx));
                },
            ),
        )
    }

    /// Theme cards: a click changes the theme mode.
    pub(crate) fn render_theme_cards(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .max_w(px(640.0))
            .gap(px(12.0))
            .children(ThemeChoice::ALL.map(|choice| {
                ThemeCard::new(
                    SharedString::from(format!("gallery-theme-{choice:?}")),
                    choice,
                )
                .selected(self.choice == choice)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.set_choice(choice, window, cx);
                }))
            }))
    }

    /// Card: a container with a couple of children.
    pub(crate) fn render_card(&self) -> impl IntoElement {
        Card::new().child(SectionLabel::new("Requests/s")).child(
            div()
                .text_size(px(22.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child("128"),
        )
    }

    /// Splitter: two panes side by side, the right one split in two stacked panes. Drag a line
    /// to resize, double click the vertical one for half and half. The vertical line shows the
    /// share while it is dragged.
    pub(crate) fn render_across(&self, cx: &mut Context<Self>) -> impl IntoElement {
        const STEP: f32 = 20.0;
        const STEPS: usize = 60;
        let palette = cx.palette();
        let (even, odd) = (palette.accent_subtle, palette.border);
        let across = self.across.clone();
        // Painted, as the bytes of a hex viewer: gpui does not know how wide it is.
        let painted = canvas(
            move |bounds, _, _| across.fit(bounds, STEP * STEPS as f32),
            {
                let across = self.across.clone();
                move |bounds, (), window, _| {
                    window.with_content_mask(Some(ContentMask { bounds }), |window| {
                        for step in 0..STEPS {
                            let left = px(step as f32 * STEP - across.left());
                            window.paint_quad(fill(
                                Bounds::new(
                                    bounds.origin + point(left, px(0.0)),
                                    size(px(STEP - 2.0), bounds.size.height - px(SCROLLBAR_GUTTER)),
                                ),
                                if step % 2 == 0 { even } else { odd },
                            ));
                        }
                    });
                }
            },
        )
        .size_full();
        div()
            .relative()
            .w(px(640.0))
            .h(px(60.0))
            .border_1()
            .border_color(palette.border)
            .child(painted)
            .child(across_overlay(&self.across, "gallery-across", &palette))
    }

    pub(crate) fn render_splitter(&self, cx: &mut Context<Self>) -> impl IntoElement {
        const WIDTH: f32 = 640.0;
        const HEIGHT: f32 = 200.0;
        let palette = cx.palette();
        let pane = |label: &'static str| {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(palette.fg_muted)
                .child(label)
        };
        let percent = (self.split_share * 100.0).round() as u32;
        let right = div()
            .relative()
            .h_full()
            .flex_1()
            .flex()
            .flex_col()
            .child(div().h(px(self.split_height)).child(pane("Top")))
            .child(div().flex_1().child(pane("Bottom")))
            .child(
                Splitter::new("gallery-split-rows", Axis::Vertical)
                    .line()
                    .at(px(self.split_height))
                    .dragging(self.split_drag == Some(Axis::Vertical))
                    .on_press(cx.listener(|this, _, _, cx| {
                        this.split_drag = Some(Axis::Vertical);
                        cx.notify();
                    }))
                    .on_drag(cx.listener(|this, drag: &SplitterDrag, _, cx| {
                        this.split_height = f32::from(drag.offset).clamp(40.0, HEIGHT - 40.0);
                        cx.notify();
                    }))
                    .on_release(cx.listener(|this, _, _, cx| {
                        this.split_drag = None;
                        cx.notify();
                    })),
            );
        div()
            .relative()
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .flex()
            .border_1()
            .border_color(palette.border)
            .rounded(px(6.0))
            .overflow_hidden()
            .child(
                div()
                    .h_full()
                    .w(relative(self.split_share))
                    .border_r_1()
                    .border_color(palette.border)
                    .child(pane("Left")),
            )
            .child(right)
            .child(
                Splitter::new("gallery-split-columns", Axis::Horizontal)
                    .at(relative(self.split_share))
                    .dragging(self.split_drag == Some(Axis::Horizontal))
                    .on_press(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        if event.click_count >= 2 {
                            this.split_share = 0.5;
                        } else {
                            this.split_drag = Some(Axis::Horizontal);
                        }
                        cx.notify();
                    }))
                    .on_drag(cx.listener(|this, drag: &SplitterDrag, _, cx| {
                        this.split_share = drag.share().clamp(0.2, 0.8);
                        cx.notify();
                    }))
                    .on_release(cx.listener(|this, _, _, cx| {
                        this.split_drag = None;
                        this.last_action = "Splitter released".into();
                        cx.notify();
                    }))
                    .when(self.split_drag == Some(Axis::Horizontal), |line| {
                        line.child(
                            div()
                                .absolute()
                                .top(relative(0.5))
                                .left(px(8.0))
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(5.0))
                                .bg(palette.raised)
                                .border_1()
                                .border_color(palette.border_strong)
                                .text_size(px(11.0))
                                .text_color(palette.fg_muted)
                                .whitespace_nowrap()
                                .child(format!("{percent} %")),
                        )
                    }),
            )
    }

    /// Modals: one `framed_dialog` per placement, and the confirm dialogs.
    pub(crate) fn render_modals(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut row = h_flex().flex_wrap().gap_2().items_center();
        for (index, spec) in MODALS.into_iter().enumerate() {
            row = row.child(
                SecondaryButton::new(("open-modal", index), spec.label).on_click(cx.listener(
                    move |this, _: &ClickEvent, window, cx| this.open_modal(spec, window, cx),
                )),
            );
        }
        let confirm = |destructive: bool, show_cancel: bool| {
            let weak = cx.weak_entity();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = weak.update(cx, |this, cx| {
                    this.open_confirm(destructive, show_cancel, window, cx);
                });
            }
        };
        row.child(PrimaryButton::new("open-confirm", "Confirm").on_click(confirm(false, true)))
            .child(
                DangerButton::new("open-confirm-danger", "Danger confirm")
                    .on_click(confirm(true, true)),
            )
            .child(
                GhostButton::new("open-alert", "Alert (no Cancel)").on_click(confirm(false, false)),
            )
            .child(
                SecondaryButton::new("open-command-palette", "Command palette")
                    .on_click(|_, window, cx| open_palette_demo(window, cx)),
            )
            .child(
                IconButton::new("open-shortcuts", gpui_kit::assets::IconName::Keyboard)
                    .tooltip(open_tooltip())
                    .on_click(|_, window, cx| {
                        open_shortcuts_dialog(sample_shortcuts(), window, cx)
                    }),
            )
    }

    /// Opens a `framed_dialog` as described by `spec`.
    fn open_modal(&mut self, spec: ModalSpec, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        window.open_dialog(cx, move |dialog, window, _| {
            let weak = weak.clone();
            framed_dialog(
                dialog,
                spec.width,
                spec.height,
                spec.placement,
                window,
                move |_, cx| {
                    let weak = weak.clone();
                    let body = modal_body()
                        .child("The header, the body and the footer of a modal frame.")
                        .when(spec.height.is_some(), |body| {
                            body.children((1..=30).map(|n| format!("Scrolling line {n}")))
                        });
                    v_flex()
                        .flex_1()
                        .min_h_0()
                        .child({
                            let icon = gpui_kit::assets::IconName::AppWindow;
                            let color = cx.palette().accent_text;
                            if spec.closable {
                                modal_header_with_icon(icon, color, spec.title, cx)
                            } else {
                                modal_header_without_close(Some((icon, color)), spec.title, cx)
                            }
                        })
                        .child(
                            div()
                                .id("modal-scroll")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .child(body),
                        )
                        .child(
                            modal_footer(cx)
                                .child(SecondaryButton::new("modal-cancel", "Cancel").on_click(
                                    |_, window, cx| {
                                        window.close_dialog(cx);
                                    },
                                ))
                                .child(PrimaryButton::new("modal-save", "Save").on_click(
                                    move |_, window, cx| {
                                        let _ = weak.update(cx, |this, cx| {
                                            this.record(format!("Saved in {}", spec.label), cx);
                                        });
                                        window.close_dialog(cx);
                                    },
                                )),
                        )
                        .into_any_element()
                },
            )
        });
    }

    /// Opens an `open_confirm_dialog`, destructive or not, with or without a Cancel button.
    fn open_confirm(
        &mut self,
        destructive: bool,
        show_cancel: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.weak_entity();
        let (title, text, confirm_label) = if destructive {
            (
                "Delete everything?",
                "This cannot be undone.\nReally?",
                "Delete",
            )
        } else if show_cancel {
            (
                "Apply the change?",
                "The change is applied right away.",
                "Apply",
            )
        } else {
            ("Heads up", "An alert only has a confirm button.", "Got it")
        };
        open_confirm_dialog(
            window,
            cx,
            ConfirmDialog {
                title: title.into(),
                text: text.into(),
                confirm_label: confirm_label.into(),
                destructive,
                show_cancel,
                icon: None,
                on_confirm: Rc::new(move |_, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.record(format!("Confirmed: {confirm_label}"), cx);
                    });
                }),
            },
        );
    }
}

/// The sample files of the command palette demo.
const PALETTE_FILES: [&str; 6] = [
    "src/main.rs",
    "src/views/root.rs",
    "src/views/status_bar.rs",
    "src/state/settings.rs",
    "docs/command-line.md",
    "README.md",
];

/// The sample actions of the command palette demo: icon, label and shortcut.
const PALETTE_ACTIONS: [(gpui_kit::assets::IconName, &str, Option<&str>); 4] = [
    (
        gpui_kit::assets::IconName::Settings,
        "Open settings",
        Some("Ctrl+,"),
    ),
    (
        gpui_kit::assets::IconName::Keyboard,
        "Keyboard shortcuts",
        Some("F1"),
    ),
    (
        gpui_kit::assets::IconName::ArrowDownToLine,
        "Go to line",
        Some("Ctrl+G"),
    ),
    (
        gpui_kit::assets::IconName::Sparkles,
        "Show what's new",
        None,
    ),
];

/// Opens a `CommandPalette` with a group of files and one of actions, ranked with `fuzzy`, and a
/// hints bar of its own for `@`. A confirmed row only closes it.
fn open_palette_demo(window: &mut Window, cx: &mut App) {
    use gpui_kit::component::command::{CommandGroup, CommandItem};
    use telaio_ui::components::command_palette::fuzzy;
    use telaio_ui::components::{
        CommandPalette, PaletteHints, highlighted, icon_leading, palette_list, palette_row,
    };

    let labels: Vec<String> = PALETTE_ACTIONS
        .iter()
        .map(|(_, label, _)| label.to_string())
        .collect();
    // A query starting with `@` is a mode of its own, with its keys and a note in the hints bar.
    let palette = CommandPalette::new("Search files and actions").hints_with(|handles, cx| {
        match handles.query(cx).starts_with('@') {
            true => PaletteHints::new([("↑↓", "browse"), ("↵", "go"), ("Esc", "back")])
                .note("Delete the @ to search files"),
            false => PaletteHints::standard().note(format!("{} files", PALETTE_FILES.len())),
        }
    });
    palette.open(window, cx, move |handles, _, cx| {
        let query = handles.query(cx);
        let files: Vec<fuzzy::Match> = if query.trim().is_empty() {
            (0..PALETTE_FILES.len())
                .map(|index| fuzzy::Match {
                    index,
                    score: 0,
                    positions: Vec::new(),
                })
                .collect()
        } else {
            fuzzy::rank_paths(&query, PALETTE_FILES, 50)
        };
        let mut file_group = CommandGroup::new().label("Files");
        for found in files {
            let path = PALETTE_FILES[found.index];
            file_group = file_group.item(CommandItem::new().child(move |_, cx| {
                palette_row(
                    icon_leading(gpui_kit::assets::IconName::File, cx),
                    highlighted(path, &found.positions, cx),
                    None,
                    cx,
                )
            }));
        }
        let mut action_group = CommandGroup::new().label("Actions");
        for found in fuzzy::rank_labels(&query, &labels) {
            let (icon, label, shortcut) = PALETTE_ACTIONS[found.index];
            action_group = action_group.item(CommandItem::new().child(move |_, cx| {
                palette_row(
                    icon_leading(icon, cx),
                    highlighted(label, &found.positions, cx),
                    shortcut.map(SharedString::from),
                    cx,
                )
            }));
        }
        palette_list(handles, cx)
            .group(file_group)
            .group(action_group)
            .on_confirm(|_, window, cx| window.close_dialog(cx))
            .into_any_element()
    });
}

/// The sample features of the "Feature cards" section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DemoFeature {
    Minimap,
    Index,
}

impl telaio_app::features::Feature for DemoFeature {
    const ALL: &'static [DemoFeature] = &[DemoFeature::Minimap, DemoFeature::Index];

    fn key(self) -> &'static str {
        match self {
            DemoFeature::Minimap => "minimap",
            DemoFeature::Index => "index",
        }
    }

    fn label(self) -> String {
        match self {
            DemoFeature::Minimap => "Minimap".into(),
            DemoFeature::Index => "Symbol index".into(),
        }
    }

    fn description(self) -> String {
        match self {
            DemoFeature::Minimap => "The whole file in a strip at the right of the editor.".into(),
            DemoFeature::Index => "Indexes the open folder for go to definition.".into(),
        }
    }

    fn cost(self) -> Option<String> {
        (self == DemoFeature::Index).then(|| "Memory".into())
    }

    fn icon(self) -> gpui_kit::assets::IconName {
        match self {
            DemoFeature::Minimap => gpui_kit::assets::IconName::Map,
            DemoFeature::Index => gpui_kit::assets::IconName::MousePointerClick,
        }
    }
}
