//! The browser window becoming active, or another window taking over.

use crate::{input::InputState, platform::backend::runtime, shell::input_actions};

impl InputState {
    /// Follows the activation that the browser reports for this shell's window.
    pub(crate) fn observe_activation(&self, active: bool) {
        if self.active.replace(active) == active {
            return;
        }
        self.note_interaction();
        self.focus.borrow_mut().set_active(active);
        if active {
            self.queue_focus_return();
        } else {
            self.pointer_down.set(false);
            self.sdk_move_size.set(false);
            self.composing.set(false);
            self.last_key.set(None);
            self.key_forwarded.set(false);
            self.reset_focus();
            // The compositor has taken the keyboard from the window. The page
            // has it when the window is active again.
            runtime::keyboard(self.frame, None, false);
            self.note_keyboard_left_chrome();
            if self.switcher_keys.replace(false) {
                input_actions::dismiss_tab_switcher_from_input(self.id);
            }
            if let Some(id) = self.open_menu_id() {
                input_actions::dismiss_menu_from_input(self.id, id);
            }
        }
        self.queue_hover_refresh();
    }
}
