//! The gpui side of the Vim key bindings (ted #163): turning keystrokes into [`VimKey`]s before
//! the key bindings see them, carrying out what [`Vim`] asks, and the command line under the
//! text. The modes and the commands are in `state::vim`.

use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::editor::{EditorEvent, EditorView};
use crate::state::vim::{Vim, VimEffect, VimKey, VimMode};
use telaio_ui::PaletteExt;

/// Height of the command line under the text.
const COMMAND_LINE_HEIGHT: f32 = 26.0;

impl EditorView {
    /// Registers the hook that hands keys to Vim before the key bindings: in normal mode `d`
    /// must not type a `d`, and `Ctrl+R` is redo, not the app's replace.
    pub(crate) fn intercept_vim_keys(cx: &mut Context<Self>) -> Subscription {
        let editor = cx.weak_entity();
        cx.intercept_keystrokes(move |event, window, cx| {
            let Some(editor) = editor.upgrade() else {
                return;
            };
            let handled = editor.update(cx, |editor, cx| {
                editor.vim_keystroke(&event.keystroke, window, cx)
            });
            if handled {
                cx.stop_propagation();
            }
        })
    }

    /// Turns Vim on or off to follow the display settings.
    pub(crate) fn sync_vim(&mut self, cx: &mut Context<Self>) {
        let wanted = self.display(cx).vim;
        if wanted == self.vim.is_some() {
            return;
        }
        if wanted {
            let mut vim = Vim::new();
            vim.reset(&mut self.state);
            self.vim = Some(vim);
        } else {
            self.vim = None;
        }
        cx.emit(EditorEvent::VimChanged);
    }

    /// The Vim mode and the keys typed so far ("2d"), while Vim is on.
    pub fn vim_status(&self) -> Option<(VimMode, String)> {
        self.vim.as_ref().map(|vim| (vim.mode(), vim.pending()))
    }

    /// Whether typed text must not reach the document: Vim is on and not in insert mode.
    pub(crate) fn vim_blocks_typing(&self) -> bool {
        self.vim
            .as_ref()
            .is_some_and(|vim| vim.mode() != VimMode::Insert)
    }

    /// One keystroke while this editor has the focus. Returns whether Vim took it.
    fn vim_keystroke(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.sync_vim(cx);
        if self.vim.is_none() || !self.focus_handle().is_focused(window) {
            return false;
        }
        let Some(key) = vim_key(keystroke) else {
            return false;
        };
        let Some(vim) = self.vim.as_mut() else {
            return false;
        };
        // A selection made with the mouse or by the find bar while in normal mode: its start.
        if vim.mode() == VimMode::Normal
            && self.state.anchor.is_some()
            && vim.command_line().is_none()
        {
            let start = self.state.selection().range().start;
            let position = self.state.buffer.offset_to_position(start);
            self.state.set_cursor(position, false);
        }
        let clipboard = matches!(key, VimKey::Char('p' | 'P'))
            .then(|| cx.read_from_clipboard().and_then(|item| item.text()))
            .flatten();
        let before = (
            vim.mode(),
            vim.pending(),
            vim.command_line().map(str::to_string),
        );
        if vim.mode() == VimMode::Insert && key == VimKey::Escape {
            self.close_completion(cx);
        }
        let Some(vim) = self.vim.as_mut() else {
            return false;
        };
        let outcome = vim.handle(key, &mut self.state, clipboard);
        let after = (
            vim.mode(),
            vim.pending(),
            vim.command_line().map(str::to_string),
        );
        for effect in outcome.effects {
            match effect {
                VimEffect::Command(command) => cx.emit(EditorEvent::VimCommand(command)),
                VimEffect::OpenFind => self.open_find(window, cx),
                VimEffect::FindNext(forward) => {
                    self.find_again(forward, cx);
                }
                VimEffect::Clipboard(text) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }
        }
        if before != after {
            cx.emit(EditorEvent::VimChanged);
        }
        if outcome.handled {
            self.emit_if_changed(cx);
            cx.notify();
        }
        outcome.handled
    }

    /// The command line under the text, while `:` is being typed.
    pub(crate) fn render_vim_command_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let line = self.vim.as_ref()?.command_line()?;
        let palette = cx.palette();
        let mono = cx.theme().mono_font_family.clone();
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(COMMAND_LINE_HEIGHT))
                .flex()
                .items_center()
                .px(px(10.0))
                .bg(palette.surface)
                .border_t_1()
                .border_color(palette.border)
                .font_family(mono)
                .text_size(px(12.5))
                .text_color(palette.fg)
                .child(format!(":{line}"))
                .child(div().w(px(7.0)).h(px(15.0)).bg(palette.accent))
                .into_any_element(),
        )
    }
}

/// The Vim key for a keystroke, or `None` for one Vim leaves to the app: anything with Alt, Cmd
/// or Fn, Ctrl with a key Vim does not use, function and page keys.
pub(crate) fn vim_key(keystroke: &Keystroke) -> Option<VimKey> {
    let modifiers = keystroke.modifiers;
    if modifiers.alt || modifiers.platform || modifiers.function {
        return None;
    }
    let key = keystroke.key.as_str();
    if modifiers.control {
        let mut chars = key.chars();
        return match (chars.next(), chars.next()) {
            (Some(ch @ ('r' | 'd' | 'u' | '[')), None) => Some(VimKey::Ctrl(ch)),
            _ => None,
        };
    }
    Some(match key {
        "escape" => VimKey::Escape,
        "enter" => VimKey::Enter,
        "backspace" => VimKey::Backspace,
        "delete" => VimKey::Delete,
        "tab" if !modifiers.shift => VimKey::Tab,
        "left" => VimKey::Left,
        "right" => VimKey::Right,
        "up" => VimKey::Up,
        "down" => VimKey::Down,
        "home" => VimKey::Home,
        "end" => VimKey::End,
        "space" => VimKey::Char(' '),
        _ => {
            let text = keystroke.key_char.as_deref().unwrap_or(key);
            let mut chars = text.chars();
            match (chars.next(), chars.next()) {
                (Some(ch), None) if !ch.is_control() => VimKey::Char(ch),
                _ => return None,
            }
        }
    })
}
