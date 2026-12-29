//! Which of the module's surfaces has the keyboard, and when the page gets it
//! back.
//!
//! A press on the chrome never moves the keyboard here: the compositor gives it
//! to the browser window as a whole. Only editors, popups and deliberate keyboard
//! navigation take it from the page.

use std::mem::size_of;

use kr_abi_types::{
    KrLinuxKeyFlags_KR_LINUX_KEY_ALT as ALT, KrLinuxKeyFlags_KR_LINUX_KEY_ALT_GRAPH as ALT_GRAPH,
    KrLinuxKeyFlags_KR_LINUX_KEY_CONTROL as CONTROL, KrLinuxKeyFlags_KR_LINUX_KEY_REPEAT as REPEAT,
    KrLinuxKeyFlags_KR_LINUX_KEY_SHIFT as SHIFT, KrLinuxKeyFlags_KR_LINUX_KEY_SUPER as SUPER,
    KrLinuxKeyPress,
};
use kr_core::model::focus_ownership::FocusOwner;

use crate::{
    browser_abi::BrowserCallbacks,
    input::{InputState, SurfaceKind},
    platform::backend::{NativeWindow, runtime},
};

use super::{route, with_frame};

impl InputState {
    pub(super) fn has_keyboard(&self, window: NativeWindow) -> bool {
        runtime::keyboard_window(self.frame) == Some(window)
    }

    pub(super) fn give_keyboard(&self, window: NativeWindow, text: bool) {
        if let NativeWindow::Wayland(surface) = window {
            runtime::keyboard(self.frame, Some(surface), text);
            self.settle_resting_popups();
        }
    }

    pub(super) fn give_page_keyboard(&self) {
        runtime::keyboard(self.frame, None, false);
        self.settle_resting_popups();
    }

    /// Whether `window` is a popup with an active editor. One that rests beside
    /// the page is there to type in.
    pub(super) fn holds_popup_text(&self, window: NativeWindow) -> bool {
        self.popup_rests(window)
            || (self.text_input_active.get()
                && with_frame(self.id, |frame| frame.text_popup) == Some(Some(window)))
    }

    /// An open popup takes the keyboard. The window's own focus doesn't change,
    /// so what had the keyboard is remembered here.
    pub(super) fn popup_opened(&self, window: NativeWindow) {
        self.popup_visibility_changed(window, true);
        let current = runtime::keyboard_window(self.frame);
        with_frame(self.id, |frame| {
            if frame.popups.is_empty() {
                frame.before_popups = current;
            }
            frame.popups.retain(|popup| *popup != window);
            frame.popups.push(window);
        });
        if self.switcher_keys.get() {
            // The page keeps the keyboard, so that the browser offers every key of
            // the switcher, the release that ends it included, in one order.
            return;
        }
        if current.is_none() {
            self.page_target.set(Some(self.frame));
        }
        self.give_keyboard(window, self.holds_popup_text(window));
    }

    /// Passes the keyboard on after a popup closed: to the popup below it, to the
    /// editor behind it, or to the control it was opened from. Otherwise the
    /// closed popup counts as its holder until the generation-checked hand-back
    /// to the page.
    pub(super) fn popup_closed(&self, window: NativeWindow) {
        let (below, before) = with_frame(self.id, |frame| {
            frame.popups.retain(|popup| *popup != window);
            let below = frame.popups.last().copied();
            let before = if below.is_none() {
                frame.before_popups.take()
            } else {
                None
            };
            (below, before)
        })
        .unwrap_or_default();
        // The counters first, so that the owner is the one behind the popups.
        self.popup_visibility_changed(window, false);
        if !self.is_presented() || !self.has_keyboard(window) {
            return;
        }
        if let Some(below) = below {
            self.give_keyboard(below, self.holds_popup_text(below));
        } else if self.text_input_active.get() {
            if let Some(editor) = self.chrome_text_hwnd.get() {
                self.give_keyboard(editor, true);
            }
        } else if self.focus.borrow().owner() == FocusOwner::KeyboardChrome {
            let control = before.filter(|control| {
                route(*control).is_some_and(|route| {
                    route.owner.id == self.id && route.surface == SurfaceKind::Chrome
                })
            });
            if let Some(control) = control {
                self.give_keyboard(control, false);
            } else {
                // The control went away with its bar.
                self.page_target.set(Some(self.frame));
                self.focus.borrow_mut().enter(FocusOwner::Page);
                self.queue_focus_return();
            }
        }
    }

    /// Enters text-editor ownership for an editor in one of the bars.
    pub(crate) fn enter_text_focus(&self, window: Option<NativeWindow>) {
        self.chrome_text_hwnd.set(window);
        if !self.begin_text_focus() {
            return;
        }
        if let Some(window) = window {
            self.give_keyboard(window, true);
        }
    }

    /// Claims text focus for an editor in a popup, which may not be on screen yet.
    pub(crate) fn enter_popup_text_focus(&self, popup: Option<NativeWindow>) {
        self.chrome_text_hwnd.set(None);
        if !self.begin_text_focus() {
            return;
        }
        let popup = popup.filter(|popup| {
            route(*popup).is_some_and(|route| {
                route.owner.id == self.id && route.surface == SurfaceKind::GrabbingPopup
            })
        });
        with_frame(self.id, |frame| frame.text_popup = popup);
        if let Some(popup) = popup {
            self.give_keyboard(popup, true);
        }
    }

    /// Moves the keyboard into the chrome on purpose, for navigation that the
    /// host asked for.
    pub(crate) fn enter_keyboard_chrome(&self, window: Option<NativeWindow>) {
        self.sync_focus_surfaces();
        self.page_target.set(None);
        self.pending.set(None);
        self.pending_popup_focus.set(None);
        self.text_input_active.set(false);
        self.focus.borrow_mut().enter(FocusOwner::KeyboardChrome);
        self.note_keyboard_in_chrome();
        if let Some(window) = window {
            self.give_keyboard(window, false);
        }
    }

    pub(crate) fn focus_glance_prompt(&self, window: NativeWindow) -> bool {
        if !self.is_presented() || self.buttons_down() || self.composing.get() {
            return false;
        }
        self.page_target.set(Some(self.frame));
        self.pending.set(None);
        self.focus.borrow_mut().enter(FocusOwner::KeyboardChrome);
        self.give_keyboard(window, false);
        let focused = self.has_keyboard(window);
        if !focused {
            self.focus.borrow_mut().enter(FocusOwner::Page);
        }
        focused
    }

    pub(crate) fn leave_glance_prompt(&self, window: NativeWindow) -> bool {
        if !self.has_keyboard(window) || self.focus.borrow().owner() != FocusOwner::KeyboardChrome {
            return false;
        }
        self.focus.borrow_mut().enter(FocusOwner::Page);
        // The card still counts as the holder, also once it has closed.
        self.queue_focus_return();
        true
    }

    pub(crate) fn host_focus(&self, target: NativeWindow) -> Option<NativeWindow> {
        (target == self.frame).then_some(target)
    }

    pub(crate) fn resolve_restore_target(&self) -> Option<NativeWindow> {
        self.host_focus(self.page_target.get()?)
    }

    /// Whether the page can have the keyboard back now.
    ///
    /// Unlike on Windows, the pointer may be over the chrome. A press there didn't
    /// take the keyboard, so what holds it is a surface that is done with it, and
    /// a key pressed meanwhile can't be passed on to the page.
    pub(crate) fn can_restore(&self, _target: NativeWindow) -> bool {
        if !self.is_presented() || self.size_move.get() || self.menu_loop.get() {
            return false;
        }
        self.refresh_composing();
        if self.composing.get() || self.buttons_down() {
            return false;
        }
        let allowed = {
            let focus = self.focus.borrow();
            self.ownership_allows_return(&focus, focus.generation())
        };
        allowed && runtime::keyboard_window(self.frame).is_some()
    }

    /// Completes the hand-back after the shared generations are checked.
    pub(crate) fn restore_focus(&self, _target: NativeWindow) {
        self.give_page_keyboard();
        self.note_keyboard_left_chrome();
    }

    pub(crate) fn forward_unhandled_key(
        &self,
        _key: &gpui::Keystroke,
        host: &BrowserCallbacks,
    ) -> bool {
        let Some(press) = runtime::native_host().and_then(|wayland| wayland.current_key_press())
        else {
            return false;
        };
        if self.key_forwarded.replace(true) {
            return false;
        }
        let flags = [
            (press.modifiers.shift, SHIFT),
            (press.modifiers.control, CONTROL),
            (press.modifiers.alt, ALT),
            (press.modifiers.platform, SUPER),
            (press.alt_graph, ALT_GRAPH),
            (press.repeat, REPEAT),
        ]
        .into_iter()
        .filter_map(|(active, flag)| active.then_some(flag))
        .fold(0, |flags, flag| flags | flag);
        let event = KrLinuxKeyPress {
            struct_size: size_of::<KrLinuxKeyPress>(),
            evdev_code: press.evdev_code,
            flags: flags.cast_unsigned(),
            keysym: press.keysym,
        };
        let result = host.unhandled_key(std::ptr::from_ref(&event).cast());
        self.key_forwarded.set(false);
        result
    }
}
