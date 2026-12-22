//! The "Navigation" tab: underline tabs, document tabs and tree rows.

use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use telaio_ui::PaletteExt as _;

use std::rc::Rc;

use gpui_kit::component::menu::PopupMenu;
use telaio_ui::components::{
    CheckState, DocumentTab, DocumentTabs, IconButton, PathItems, SecondaryButton, TabMenuTarget,
    TreeRow, TriCheckbox, UnderlineTabItem, UnderlineTabs, close_targets, open_unsaved_dialog,
    path_items, tab_close_items,
};
use telaio_ui::metrics::RADIUS_LG;

use crate::gallery::{DemoTabs, Gallery, section, visible_nodes};

impl Gallery {
    /// The sections of the tab, in order.
    pub(crate) fn render_navigation_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .w_full()
            .gap_6()
            .child(section("Underline tabs", self.render_underline_tabs(cx)))
            .child(section("Document tabs", self.render_document_tabs(cx)))
            .child(section("Tree row", self.render_tree_rows(None, cx)))
            .child(section(
                "Tree row with indent guides, as a file tree",
                self.render_guided_tree_rows(cx),
            ))
            .child(section(
                "Tree row, neutral selection (unfocused, focused)",
                h_flex()
                    .gap_4()
                    .child(self.render_tree_rows(Some(false), cx))
                    .child(self.render_tree_rows(Some(true), cx)),
            ))
            .child(section(
                "Tree row with a checkbox, a detail, a hover action and a suffix",
                self.render_checked_tree_rows(cx),
            ))
    }

    /// Underline tabs: counts, a colored count, and a suffix.
    pub(crate) fn render_underline_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let names = ["Params", "Headers", "Body", "Tests", "Pre-request"];
        let tabs = names.into_iter().enumerate().fold(
            UnderlineTabs::new("gallery-underline-tabs"),
            |tabs, (index, name)| {
                let mut item = UnderlineTabItem::new(name)
                    .selected(self.underline_tab == index)
                    .on_click(Self::act(cx, move |this, _, cx| {
                        this.underline_tab = index;
                        this.record(format!("Tab {name}"), cx);
                    }));
                if name == "Headers" {
                    item = item.count("2");
                }
                if name == "Tests" {
                    item = item.count("3/3").count_color(palette.success);
                }
                tabs.item(item)
            },
        );
        tabs.suffix(
            div()
                .text_size(px(12.0))
                .text_color(palette.fg_subtle)
                .child("suffix"),
        )
    }

    /// Document tabs: a few tabs that fit, and twenty in a fixed width strip that overflows.
    pub(crate) fn render_document_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let caption = |text: &'static str| {
            div()
                .text_size(px(12.0))
                .text_color(palette.fg_muted)
                .child(text)
        };
        v_flex()
            .gap_3()
            .child(caption(
                "Fits: select, close, drag to reorder, middle click closes. \
                 The first two tabs have a prefix, the third a detail.",
            ))
            .child(
                self.document_tabs_demo(cx, "gallery-doc-tabs-few", &self.few_tabs, |this| {
                    &mut this.few_tabs
                }),
            )
            .child(caption(
                "Overflows (560 px wide): wheel, arrows and the tab list; \
                 adding or selecting a tab scrolls it into view.",
            ))
            .child(div().w(px(560.0)).child(self.document_tabs_demo(
                cx,
                "gallery-doc-tabs-many",
                &self.many_tabs,
                |this| &mut this.many_tabs,
            )))
            .child(caption(
                "Drag this file onto a tab: every one but the selected takes it.",
            ))
            .child(
                div()
                    .id("gallery-demo-file")
                    .flex_none()
                    .w(px(120.0))
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(telaio_ui::metrics::RADIUS_SM))
                    .border_1()
                    .border_color(palette.border_strong)
                    .cursor_pointer()
                    .child("notes.md")
                    .on_drag(DemoFile("notes.md"), |file, _, _, cx| {
                        let name = file.0;
                        cx.new(|_| DemoFile(name))
                    }),
            )
            .child(caption(
                "Without a close handler: no close button, only the dirty dot (Postino's welcome \
                 tab, the only one while no workspace is open).",
            ))
            .child(
                div().w(px(560.0)).child(
                    DocumentTabs::new("gallery-doc-tabs-fixed")
                        .item(
                            DocumentTab::new("Welcome")
                                .icon(gpui_kit::assets::IconName::House)
                                .icon_color(palette.accent_text)
                                .selected(true),
                        )
                        .item(DocumentTab::new("Draft").dirty(true)),
                ),
            )
    }

    /// One document tabs demo with its "toggle dirty" button. `state` is what `field` picks.
    fn document_tabs_demo(
        &self,
        cx: &mut Context<Self>,
        id: &'static str,
        state: &DemoTabs,
        field: fn(&mut Self) -> &mut DemoTabs,
    ) -> impl IntoElement {
        let palette = cx.palette();
        let dirty: Rc<[bool]> = state.tabs.iter().map(|tab| tab.dirty).collect();
        let names: Rc<[SharedString]> = state
            .tabs
            .iter()
            .map(|tab| SharedString::from(tab.name.clone()))
            .collect();
        let bar = state
            .tabs
            .iter()
            .enumerate()
            .fold(DocumentTabs::new(id), |bar, (index, tab)| {
                let mut item = DocumentTab::new(tab.name.clone())
                    .selected(state.selected == index)
                    .dirty(tab.dirty)
                    .tooltip(format!("workspace/{}", tab.name))
                    .on_click(Self::act(cx, move |this, _, cx| {
                        field(this).selected = index;
                        cx.notify();
                    }))
                    .on_close(Self::act(cx, move |this, _, cx| {
                        field(this).close(index);
                        cx.notify();
                    }))
                    // The selected tab does not take the file, as the folder it comes from.
                    .on_drop_of(
                        {
                            let selected = state.selected == index;
                            move |_: &DemoFile, _| !selected
                        },
                        {
                            let (weak, name) = (cx.weak_entity(), tab.name.clone());
                            move |file: &DemoFile, _, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.record(format!("Dropped {} on {name}", file.0), cx);
                                });
                            }
                        },
                    )
                    // The standard right-click menu: the Close items and the path items.
                    .context_menu({
                        let (dirty, names) = (dirty.clone(), names.clone());
                        let weak = cx.weak_entity();
                        move |menu, _, _| {
                            demo_tab_menu(menu, index, &dirty, &names, weak.clone(), field)
                        }
                    });
                if let Some(detail) = tab.detail {
                    item = item.detail(detail);
                }
                if tab.prefixed {
                    let color = palette.success;
                    item = item.prefix(move || {
                        div()
                            .text_size(px(10.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color)
                            .child("GET")
                    });
                }
                bar.item(item)
            });
        let bar = bar
            .on_reorder({
                let weak = cx.weak_entity();
                move |from, to, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        field(this).reorder(from, to);
                        cx.notify();
                    });
                }
            })
            .suffix(
                IconButton::new((id, 0usize), IconName::Plus)
                    .tooltip("New tab")
                    .on_click(Self::click(cx, move |this, _, cx| {
                        field(this).add();
                        cx.notify();
                    })),
            );
        v_flex().gap_2().child(bar).child(h_flex().child(
            SecondaryButton::new((id, 1usize), "Toggle dirty on the selected tab").on_click(
                Self::click(cx, move |this, _, cx| {
                    field(this).toggle_dirty();
                    cx.notify();
                }),
            ),
        ))
    }

    /// Tree rows: a small tree whose folders really expand and collapse, with a leading element
    /// on requests, a play button shown on hover, and a selected row.
    /// With `neutral`, the selection of [`TreeRow::neutral_selection`], focused or not.
    pub(crate) fn render_tree_rows(
        &self,
        neutral: Option<bool>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let prefix = match neutral {
            None => "gallery-tree-row",
            Some(false) => "gallery-tree-row-neutral",
            Some(true) => "gallery-tree-row-focused",
        };
        let palette = cx.palette();
        let rows = visible_nodes(&self.tree).into_iter().map(|index| {
            let node = &self.tree[index];
            let mut row = TreeRow::new(("gallery-tree-row", index), node.label)
                .depth(node.depth)
                .selected(self.tree_selected == Some(index));
            if node.folder {
                row = row.folder(node.expanded);
            } else {
                row = row
                    .leading(
                        div()
                            .font_family(telaio_ui::fonts::MONO_FAMILY)
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.success)
                            .child(if index % 2 == 0 { "GET" } else { "POST" }),
                    )
                    .trailing(
                        IconButton::new(
                            (SharedString::from(format!("{prefix}-play")), index),
                            IconName::Play,
                        )
                        .on_click(Self::click(cx, move |this, _, cx| {
                            // Keep the row's own click from selecting it.
                            cx.stop_propagation();
                            let label = this.tree[index].label;
                            this.record(format!("Tree row: play {label}"), cx);
                        })),
                    );
            }
            row.on_click(Self::click(cx, move |this, _, cx| {
                let node = &mut this.tree[index];
                if node.folder {
                    node.expanded = !node.expanded;
                    let (label, expanded) = (node.label, node.expanded);
                    let state = if expanded { "expanded" } else { "collapsed" };
                    this.record(format!("Tree row: {label} {state}"), cx);
                } else {
                    this.tree_selected = Some(index);
                    let label = node.label;
                    this.record(format!("Tree row: selected {label}"), cx);
                }
            }))
        });
        v_flex()
            .w(px(320.0))
            .p_2()
            .gap_px()
            .border_1()
            .border_color(palette.border)
            .rounded(px(RADIUS_LG))
            .bg(palette.surface)
            .children(rows)
    }

    /// Tree rows with indent guides and the neutral, focused selection, as ted's explorer: the
    /// guide of the folder that holds the selected row stands out.
    pub(crate) fn render_guided_tree_rows(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let visible = visible_nodes(&self.tree);
        // The folder of the selected row: its depth, and the rows inside it.
        let parent = self.tree_selected.and_then(|selected| {
            let depth = self.tree[selected].depth.checked_sub(1)?;
            let start = (0..selected).rev().find(|i| self.tree[*i].depth == depth)?;
            let end = (start + 1..self.tree.len())
                .find(|i| self.tree[*i].depth <= depth)
                .unwrap_or(self.tree.len());
            Some((depth, start + 1..end))
        });
        let rows = visible.into_iter().map(|index| {
            let node = &self.tree[index];
            let active = parent
                .as_ref()
                .filter(|(_, inside)| inside.contains(&index))
                .map(|(depth, _)| *depth);
            let mut row = TreeRow::new(("gallery-guided-tree-row", index), node.label)
                .depth(node.depth)
                .selected(self.tree_selected == Some(index))
                .neutral_selection(true)
                .indent_guides(active);
            // The last row as an entry Git ignores, in `fg_muted` as in ted.
            if node.label == "health check" {
                row = row.label_color(cx.palette().fg_muted);
            }
            if node.folder {
                row = row.folder(node.expanded);
            }
            row.on_click(Self::click(cx, move |this, _, cx| {
                let node = &mut this.tree[index];
                if node.folder {
                    node.expanded = !node.expanded;
                } else {
                    this.tree_selected = Some(index);
                }
                cx.notify();
            }))
        });
        v_flex()
            .w(px(320.0))
            .p_2()
            .border_1()
            .border_color(palette.border)
            .rounded(px(RADIUS_LG))
            .bg(palette.surface)
            .children(rows)
    }

    /// Tree rows as a git panel uses them: a tri-state checkbox in `leading`, a folder `detail`, a
    /// hover action in `trailing` and an always visible suffix (a count on the folder, a status
    /// letter on a file). The folder's box is derived from its files and a click on it sets them
    /// all.
    pub(crate) fn render_checked_tree_rows(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let checks = self.tree_checks;
        let checked = checks.iter().filter(|c| **c == CheckState::Checked).count();
        let folder_state = if checked == checks.len() {
            CheckState::Checked
        } else if checked == 0 {
            CheckState::Unchecked
        } else {
            CheckState::Mixed
        };
        let suffix = |text: &'static str, color| {
            div()
                .w(px(16.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_align(TextAlign::Center)
                .text_color(color)
                .child(text)
        };
        let folder = TreeRow::new("gallery-checked-tree-folder", "src")
            .folder(true)
            .leading(
                TriCheckbox::new("gallery-checked-tree-folder-box", folder_state).on_click(
                    Self::click(cx, move |this, _, cx| {
                        let next = folder_state.toggled();
                        this.tree_checks = [next; 3];
                        this.record("Tree row: folder box clicked", cx);
                    }),
                ),
            )
            .suffix(suffix("3", palette.fg_subtle))
            .on_click(Self::click_record(cx, "Tree row: folder clicked"));
        // The details name a subfolder, as a flat list of changes does; the long one is cut.
        let files = [
            ("main.rs", "M", palette.warning, Some("bin")),
            ("lib.rs", "A", palette.success, None),
            (
                "util.rs",
                "D",
                palette.danger,
                Some("helpers/text/formatting/unicode"),
            ),
        ];
        let rows =
            files
                .into_iter()
                .enumerate()
                .map(|(index, (name, letter, color, detail))| {
                    let row = TreeRow::new(("gallery-checked-tree-file", index), name).depth(1);
                    row.map(|row| match detail {
                        Some(detail) => row.detail(detail),
                        None => row,
                    })
                    .strikethrough(letter == "D")
                    .leading(
                        TriCheckbox::new(("gallery-checked-tree-box", index), checks[index])
                            .on_click(Self::click(cx, move |this, _, cx| {
                                this.tree_checks[index] = this.tree_checks[index].toggled();
                                this.record(format!("Tree row: {name} box clicked"), cx);
                            })),
                    )
                    .trailing(
                        IconButton::new(("gallery-checked-tree-undo", index), IconName::Undo)
                            .on_click(Self::click(cx, move |this, _, cx| {
                                cx.stop_propagation();
                                this.record(format!("Tree row: discard {name}"), cx);
                            })),
                    )
                    .suffix(suffix(letter, color))
                    .on_click(Self::click(cx, move |this, _, cx| {
                        this.record(format!("Tree row: {name} clicked"), cx);
                    }))
                });
        v_flex()
            .w(px(320.0))
            .p_2()
            .gap_px()
            .border_1()
            .border_color(palette.border)
            .rounded(px(RADIUS_LG))
            .bg(palette.surface)
            .child(folder)
            .children(rows)
    }
}

/// The menu of the demo tab at `index`: the Close items, which ask first when some of the tabs
/// they close are dirty, and the path items of a made up file.
fn demo_tab_menu(
    menu: PopupMenu,
    index: usize,
    dirty: &Rc<[bool]>,
    names: &Rc<[SharedString]>,
    weak: WeakEntity<Gallery>,
    field: fn(&mut Gallery) -> &mut DemoTabs,
) -> PopupMenu {
    let target = TabMenuTarget::new(index, dirty);
    let (all_dirty, all_names) = (dirty.clone(), names.clone());
    let menu = tab_close_items(menu, &target, None, move |scope, window, cx| {
        let targets: Rc<[usize]> = close_targets(&all_dirty, index, scope).into();
        let weak = weak.clone();
        let close = move |cx: &mut App| {
            let _ = weak.update(cx, |this, cx| {
                // From the last one, so the indices left are still right.
                for index in targets.iter().rev() {
                    field(this).close(*index);
                }
                cx.notify();
            });
        };
        let unsaved: Vec<SharedString> = close_targets(&all_dirty, index, scope)
            .into_iter()
            .filter(|index| all_dirty[*index])
            .map(|index| all_names[index].clone())
            .collect();
        if unsaved.is_empty() {
            close(cx);
        } else {
            open_unsaved_dialog(window, cx, unsaved, move |_, _, cx| close(cx));
        }
    });
    let name = names.get(index).cloned().unwrap_or_default();
    path_items(
        menu.separator(),
        PathItems::new(format!("/home/user/workspace/{name}"))
            .relative(format!("workspace/{name}")),
    )
}

/// A file to drop on the tabs, and its preview under the pointer.
struct DemoFile(&'static str);

impl Render for DemoFile {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().text_color(cx.palette().fg).child(self.0)
    }
}
