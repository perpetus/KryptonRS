//! The look that the interface draws its controls in.

use gpui::Context;
use kr_core::model::look::{InterfaceLook, ResolvedLook};

use super::ShellSession;

impl ShellSession {
    /// Draws the look the profile chose.
    pub fn set_look_choice(&mut self, look: InterfaceLook, cx: &mut Context<Self>) {
        let changes = self.store.set_look_choice(look);
        if !changes.is_empty() {
            self.sync_window_theme(cx);
            self.apply_changes(changes, cx);
        }
    }

    /// Records the look of the desktop the browser runs on.
    pub fn set_system_look(&mut self, look: ResolvedLook, cx: &mut Context<Self>) {
        let changes = self.store.set_system_look(look);
        if !changes.is_empty() {
            self.sync_window_theme(cx);
            self.apply_changes(changes, cx);
        }
    }
}
