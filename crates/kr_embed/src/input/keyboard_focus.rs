//! The keyboard on the browser's own controls: focus the host asked for that
//! still waits for its surface, and noticing that the page took it back.

use std::cell::Cell;

use kr_core::model::window::AnchorTarget;

use super::{FocusOwner, InputState};
use crate::platform::input;

/// Focus the host asked for, good until the next key, press or activation.
#[derive(Clone, Copy)]
struct FocusRequest {
    target: AnchorTarget,
    interaction: u64,
}

#[derive(Default)]
pub(super) struct KeyboardFocus {
    request: Cell<Option<FocusRequest>>,
    /// The keyboard has been on a control since the page last had it.
    in_chrome: Cell<bool>,
    /// It has gone back since, and the focus rectangle is still drawn.
    left: Cell<bool>,
    /// The user types in the chat. That stays while another app is active, so
    /// that the chat gets the keyboard back with the window.
    chat: Cell<bool>,
    chat_left: Cell<bool>,
}

impl InputState {
    /// Remembers what the host wants focused until its surface is on screen.
    pub(crate) fn request_native_focus(&self, target: AnchorTarget) {
        self.keyboard.request.set(Some(FocusRequest {
            target,
            interaction: self.interaction.get(),
        }));
    }

    /// The target that still waits. Newer input drops it.
    pub(crate) fn native_focus_request(&self) -> Option<AnchorTarget> {
        let request = self.keyboard.request.get()?;
        if request.interaction != self.interaction.get() || !self.presented.get() {
            self.keyboard.request.set(None);
            return None;
        }
        Some(request.target)
    }

    pub(crate) fn clear_native_focus_request(&self) {
        self.keyboard.request.set(None);
    }

    /// Whether a compact reveal stays open for the keyboard: it is on a control,
    /// or about to be. Ends when focus leaves the controls, or with a press.
    pub(crate) fn keyboard_holds_chrome(&self) -> bool {
        if self.native_focus_request().is_some() {
            return true;
        }
        self.focus.borrow().owner() == FocusOwner::KeyboardChrome
            && input::keyboard_in_chrome(self.id)
    }

    /// Whether the page has taken the keyboard back since the last call.
    pub(crate) fn take_keyboard_left(&self) -> bool {
        self.keyboard.left.replace(false)
    }

    pub(crate) fn note_keyboard_in_chrome(&self) {
        self.keyboard.in_chrome.set(true);
        self.keyboard.left.set(false);
    }

    pub(crate) fn set_chat_typing(&self, typing: bool) {
        self.keyboard.chat.set(typing);
    }

    pub(crate) fn chat_typing(&self) -> bool {
        self.keyboard.chat.get()
    }

    /// Whether the page has taken the keyboard from the chat since the last
    /// call, for example with a change of the tab.
    pub(crate) fn take_chat_left(&self) -> bool {
        self.keyboard.chat_left.replace(false)
            && self.chat_typing()
            && self.active.get()
            && self.window_activation.get() != Some(false)
            && !input::keyboard_in_chrome(self.id)
    }

    /// Focus moved from the browser's own surfaces, a menu included, to the page
    /// or another window.
    pub(crate) fn note_keyboard_left_chrome(&self) {
        if self.chat_typing() && !self.keyboard.chat_left.replace(true) {
            self.queue_hover_refresh();
        }
        if self.keyboard.in_chrome.replace(false) {
            self.keyboard.left.set(true);
            self.queue_hover_refresh();
        }
    }
}
