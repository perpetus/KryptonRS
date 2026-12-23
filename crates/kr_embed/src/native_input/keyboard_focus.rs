//! The keyboard on the browser's own controls: focus the host asked for that
//! still waits for its surface, and noticing that the page took it back.

use std::cell::Cell;

use kr_core::model::window::AnchorTarget;

use super::{FocusOwner, GetFocus, InputState, SurfaceKind, route};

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
            // SAFETY: Read-only focus query on this UI thread.
            && route(unsafe { GetFocus() }).is_some_and(|route| {
                route.owner.id == self.id && route.surface == Some(SurfaceKind::Chrome)
            })
    }

    /// Whether the page has taken the keyboard back since the last call.
    pub(crate) fn take_keyboard_left(&self) -> bool {
        self.keyboard.left.replace(false)
    }

    pub(super) fn note_keyboard_in_chrome(&self) {
        self.keyboard.in_chrome.set(true);
        self.keyboard.left.set(false);
    }

    /// Focus moved from the browser's own surfaces, a menu included, to the page
    /// or another window.
    pub(super) fn note_keyboard_left_chrome(&self) {
        if self.keyboard.in_chrome.replace(false) {
            self.keyboard.left.set(true);
            self.queue_hover_refresh();
        }
    }
}
