//! What the language of the document does in the editor, for the ones an app adds with an
//! [`Analyzer`]: the menu to go on writing and the tooltip of its problems and of what is under the
//! pointer. (The underlines are painted with the text.)
//!
//! The analyzer may take its time, so it is always asked in the background, with one question of
//! each kind at a time. What is typed meanwhile only narrows the rows that arrive, and an answer
//! that no longer goes with the text, the cursor or the pointer is dropped.

use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::{ActiveTheme, Icon, IconName, Sizable, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use telaio_syntax::{Analyzer, Completion, HoverText, Problem, Severity};
use telaio_ui::PaletteExt;
use telaio_ui::metrics::RADIUS_LG;

use super::completion::CompletionItem;
use super::editor::EditorView;
use crate::state::editor::word_range;
use crate::state::language::{matching, word_start};

/// How long the pointer rests on a word before the language is asked about it.
const HOVER_DELAY: Duration = Duration::from_millis(350);
/// How much of a line is read around the cursor or the pointer, on each side.
const AROUND: usize = 256;
const TIP_MAX_WIDTH: f32 = 420.0;

/// The questions to the language of one editor and its answers.
#[derive(Default)]
pub(crate) struct LanguageServices {
    /// What is being written, from the first question about it.
    writing: Option<Writing>,
    /// The analyzer is working on a completion. A new question waits for it.
    completing: bool,
    ask_again: bool,
    /// The word under the pointer, and where the pointer is.
    over: Option<Range<usize>>,
    pointer: Point<Pixels>,
    /// Counts the words the pointer has been over: the answer about another one is dropped.
    question: u64,
    hovering: bool,
    /// The question to ask when the one being answered ends.
    next_hover: Option<(u64, usize)>,
    tip: Option<Tip>,
}

struct Writing {
    explicit: bool,
    /// The length of the text and the cursor, to know that only typing has happened since.
    len: usize,
    offset: usize,
    /// Where the text to replace starts, and all the rows for it. `None` until they arrive.
    offered: Option<(usize, Vec<Completion>)>,
}

struct Tip {
    problem: Option<(Range<usize>, Problem)>,
    info: Option<HoverText>,
    position: Point<Pixels>,
}

impl EditorView {
    fn analyzer(&self) -> Option<Arc<dyn Analyzer>> {
        self.state.syntax.analyzer(&self.state.buffer)
    }

    fn cursor_offset(&self) -> usize {
        self.state.buffer.position_to_offset(self.state.cursor)
    }

    /// The start of the text of the line around `offset`, that text, and `offset` in it.
    fn text_around(&self, offset: usize) -> (usize, String, usize) {
        let buffer = &self.state.buffer;
        let line = buffer.byte_to_line(offset);
        let (start, len) = (buffer.line_to_byte(line), buffer.line_len(line));
        let rope = buffer.rope();
        let from = rope.floor_char_boundary(offset.saturating_sub(AROUND).max(start));
        let to = rope.floor_char_boundary((offset + AROUND).min(start + len));
        let to = to.max(offset);
        (from, buffer.text_in(from..to), offset - from)
    }

    /// Whether the language offers how to go on writing here.
    pub(crate) fn language_completes(&self) -> bool {
        self.analyzer()
            .is_some_and(|analyzer| analyzer.services().completes)
    }

    /// After typing `text`, with no completion of the app.
    pub(crate) fn language_typed(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(analyzer) = self.analyzer() else {
            return;
        };
        let services = analyzer.services();
        if !services.completes {
            return;
        }
        if self.state.read_only || !self.state.others.is_empty() {
            self.close_completion(cx);
            return;
        }
        let offset = self.cursor_offset();
        let len = self.state.buffer.len();
        let (_, around, at) = self.text_around(offset);
        let before = &around[..at];
        let word = &before[word_start(before)..];
        let in_word = !text.is_empty() && word.ends_with(text);
        if in_word
            && let Some(writing) = &mut self.language.writing
            && writing.offset + text.len() == offset
            && writing.len + text.len() == len
        {
            (writing.offset, writing.len) = (offset, len);
            self.show_offered(cx);
            return;
        }
        let starts = in_word && !word.starts_with(|c: char| c.is_numeric());
        let triggered = |trigger: &String| !trigger.is_empty() && before.ends_with(trigger);
        if starts || services.triggers.iter().any(triggered) {
            self.ask_completion(false, cx);
        } else {
            self.close_completion(cx);
        }
    }

    /// After an edit that is not typing: the open menu follows Backspace, and closes with the
    /// rest.
    pub(crate) fn language_edited(&mut self, cx: &mut Context<Self>) {
        let (offset, len) = (self.cursor_offset(), self.state.buffer.len());
        let open = self.completion.is_some();
        if let Some(writing) = &mut self.language.writing
            && open
            && let Some((start, _)) = writing.offered
            && offset < writing.offset
            && writing.offset - offset == writing.len.saturating_sub(len)
            && (offset > start || (writing.explicit && offset == start))
        {
            (writing.offset, writing.len) = (offset, len);
            self.show_offered(cx);
            return;
        }
        self.close_completion(cx);
    }

    /// Forgets what was being written: an answer on its way is dropped.
    pub(crate) fn stop_completion(&mut self) {
        self.language.writing = None;
        self.language.ask_again = false;
    }

    /// Asks the language how to go on from the cursor.
    pub(crate) fn ask_completion(&mut self, explicit: bool, cx: &mut Context<Self>) {
        let Some(analyzer) = self.analyzer() else {
            return;
        };
        if self.completion.take().is_some() {
            cx.notify();
        }
        let offset = self.cursor_offset();
        self.language.writing = Some(Writing {
            explicit,
            len: self.state.buffer.len(),
            offset,
            offered: None,
        });
        if self.language.completing {
            self.language.ask_again = true;
            return;
        }
        self.language.completing = true;
        self.language.ask_again = false;
        let buffer = self.state.buffer.clone();
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_spawn(async move { analyzer.complete(&buffer.to_text(), offset) })
                .await;
            let _ = this.update(cx, |editor, cx| {
                editor.language.completing = false;
                if std::mem::take(&mut editor.language.ask_again) {
                    let explicit = editor.language.writing.as_ref().map(|w| w.explicit);
                    if let Some(explicit) = explicit {
                        editor.ask_completion(explicit, cx);
                    }
                    return;
                }
                if editor.language.writing.is_none() {
                    return;
                }
                // What is before the offset asked for has not changed since.
                let (from, around, at) = editor.text_around(offset);
                let line = editor.state.buffer.byte_to_line(offset);
                let line_start = editor.state.buffer.line_to_byte(line);
                let start = answer
                    .start
                    .filter(|start| (line_start..=offset).contains(start))
                    .filter(|start| editor.state.buffer.rope().is_char_boundary(*start))
                    .unwrap_or_else(|| from + word_start(&around[..at]));
                if let Some(writing) = &mut editor.language.writing {
                    writing.offered = Some((start, answer.items));
                }
                editor.show_offered(cx);
            });
        })
        .detach();
    }

    /// Opens the menu with the rows that go with what is written so far.
    fn show_offered(&mut self, cx: &mut Context<Self>) {
        let Some(writing) = &self.language.writing else {
            return;
        };
        let Some((start, items)) = &writing.offered else {
            return;
        };
        let replace = *start..writing.offset;
        let typed = self.state.buffer.text_in(replace.clone());
        let some = |text: &String| (!text.is_empty()).then(|| SharedString::from(text.clone()));
        let rows = matching(items, &typed)
            .into_iter()
            .map(|item| CompletionItem {
                label: item.label.clone().into(),
                detail: some(&item.detail),
                documentation: some(&item.documentation),
                replace: replace.clone(),
                insert: item.insert.clone(),
            })
            .collect();
        let explicit = writing.explicit;
        self.hide_tip();
        self.set_completion_rows(rows, explicit, cx);
    }

    /// Whether the open menu is the language's, for an editor that may have lost the focus while
    /// it answered.
    pub(crate) fn offers_language(&self) -> bool {
        self.language.writing.is_some()
    }

    /// Hides the tooltip of the text, the app's or the language's.
    pub(crate) fn hide_tip(&mut self) {
        self.hover = None;
        self.language.tip = None;
        self.language.over = None;
        self.language.next_hover = None;
        self.language.question += 1;
    }

    /// Updates the language's tooltip for the pointer at `offset` (`None`: not over the text).
    /// Whether to repaint.
    pub(crate) fn update_language_tip(
        &mut self,
        offset: Option<usize>,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.language.pointer = position;
        if let (Some(over), Some(offset)) = (&self.language.over, offset)
            && over.contains(&offset)
        {
            return false;
        }
        let analyzer = offset.and_then(|_| self.analyzer());
        let (Some(offset), Some(analyzer), None) = (offset, analyzer, &self.completion) else {
            let shown = self.language.tip.is_some();
            if shown || self.language.over.is_some() {
                self.hide_tip();
            }
            return shown;
        };
        let (from, around, at) = self.text_around(offset);
        let (start, end) = word_range(&around, at);
        let has_word = !around[start..end].trim().is_empty() && at < end;
        self.language.over = Some(from + start..from + end);
        self.language.question += 1;
        let before = self.language.tip.take();
        let problem = (self.state.syntax.problems(offset..offset + 1))
            .into_iter()
            .next()
            .map(|(range, problem)| (range, problem.clone()));
        let had = before.is_some();
        self.language.tip = problem.map(|problem| {
            // Along the same problem it stays where it was.
            let position = before
                .filter(|tip| tip.problem.as_ref() == Some(&problem))
                .map_or(position, |tip| tip.position);
            Tip {
                problem: Some(problem),
                info: None,
                position,
            }
        });
        if has_word && analyzer.services().hovers {
            let question = self.language.question;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(HOVER_DELAY).await;
                let _ = this.update(cx, |editor, cx| editor.ask_hover(question, offset, cx));
            })
            .detach();
        }
        had || self.language.tip.is_some()
    }

    fn ask_hover(&mut self, question: u64, offset: usize, cx: &mut Context<Self>) {
        if question != self.language.question {
            return;
        }
        if self.language.hovering {
            self.language.next_hover = Some((question, offset));
            return;
        }
        let Some(analyzer) = self.analyzer() else {
            return;
        };
        self.language.hovering = true;
        let buffer = self.state.buffer.clone();
        cx.spawn(async move |this, cx| {
            let info = cx
                .background_spawn(async move { analyzer.hover(&buffer.to_text(), offset) })
                .await
                .filter(|info| !info.title.is_empty() || !info.text.is_empty());
            let _ = this.update(cx, |editor, cx| {
                editor.language.hovering = false;
                if let Some((question, offset)) = editor.language.next_hover.take() {
                    editor.ask_hover(question, offset, cx);
                }
                if question != editor.language.question || info.is_none() {
                    return;
                }
                let position = editor.language.pointer;
                let tip = editor.language.tip.get_or_insert(Tip {
                    problem: None,
                    info: None,
                    position,
                });
                tip.info = info;
                cx.notify();
            });
        })
        .detach();
    }

    /// The language's tooltip and where it goes.
    pub(crate) fn render_language_tip(&self, cx: &App) -> Option<(AnyElement, Point<Pixels>)> {
        let tip = self.language.tip.as_ref()?;
        let palette = cx.palette();
        let problem = tip.problem.as_ref().map(|(_, problem)| {
            let color = match problem.severity {
                Severity::Error => palette.danger,
                Severity::Warning => palette.warning,
            };
            h_flex()
                .items_start()
                .gap_2()
                .child(
                    div()
                        .flex_none()
                        .pt(px(2.0))
                        .child(Icon::new(IconName::CircleAlert).small().text_color(color)),
                )
                .child(div().min_w_0().child(problem.message.clone()))
        });
        let info = tip.info.as_ref().map(|info| {
            v_flex()
                .gap_1()
                .when(tip.problem.is_some(), |info| {
                    info.pt_2().border_t_1().border_color(palette.border)
                })
                .when(!info.title.is_empty(), |this| {
                    this.child(
                        div()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs()
                            .child(info.title.clone()),
                    )
                })
                .when(!info.text.is_empty(), |this| {
                    this.child(div().text_color(palette.fg_muted).child(info.text.clone()))
                })
        });
        let panel = v_flex()
            .max_w(px(TIP_MAX_WIDTH))
            .px(px(11.0))
            .py(px(9.0))
            .gap_2()
            .bg(palette.overlay)
            .border_1()
            .border_color(palette.border)
            .rounded(px(RADIUS_LG))
            .shadow(palette.shadow.clone())
            .text_sm()
            .text_color(palette.fg)
            .children(problem)
            .children(info);
        Some((panel.into_any_element(), tip.position))
    }
}
