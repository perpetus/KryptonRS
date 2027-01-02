//! Which chrome field has the keyboard.

use std::rc::Rc;

use gpui::Context;
use kr_core::model::window::WindowFlag;

use super::ShellSession;
use crate::{ChromeSurface, TextInputSurface};

impl ShellSession {
    pub(crate) const fn text_input_focused(&self) -> bool {
        self.active_text_input.is_some()
    }

    /// Publishes chrome text-input surface ownership through `ShellHost` on
    /// `cx.defer` (never from render or prepaint).
    pub fn publish_text_input(
        &mut self,
        surface: Option<TextInputSurface>,
        cx: &mut Context<Self>,
    ) {
        if self.active_text_input == surface {
            return;
        }
        if self.chat_typing() {
            self.chat_text_left(cx);
        }
        self.active_text_input = surface;
        let host = Rc::clone(&self.host);
        cx.defer(move |_| {
            host.set_text_input(surface);
        });
    }

    /// Takes the keyboard for `surface` even when it already counts as the
    /// text surface: the page or another app may have taken it since.
    pub(super) fn claim_text_input(&mut self, surface: TextInputSurface, cx: &mut Context<Self>) {
        if self.active_text_input == Some(surface) {
            self.active_text_input = None;
        }
        self.publish_text_input(Some(surface), cx);
    }

    /// Releases text-input focus only if `expected` still owns it, preventing
    /// a closing surface from clobbering another active editor.
    pub fn release_text_input(&mut self, expected: TextInputSurface, cx: &mut Context<Self>) {
        if self.active_text_input == Some(expected) {
            self.publish_text_input(None, cx);
        }
    }

    /// Gives the keyboard to the sidebar's Space form while `serial` is still
    /// the open one.
    pub(crate) fn claim_space_creation_text(&mut self, serial: u32, cx: &mut Context<Self>) {
        let editor = self.store.workspace_editor();
        if !editor.open
            || editor.serial != serial
            || editor.sidebar_creation.is_none()
            || !self.layout.sidebar_visible
            || !self.store.window().window.flags.has(WindowFlag::Active)
        {
            return;
        }
        let surface = if self.layout.sidebar_overlays {
            ChromeSurface::SidebarReveal
        } else {
            ChromeSurface::Sidebar
        };
        self.claim_text_input(TextInputSurface::Chrome(surface), cx);
    }

    pub(crate) fn release_space_creation_text(&mut self, cx: &mut Context<Self>) {
        self.release_text_input(TextInputSurface::Chrome(ChromeSurface::Sidebar), cx);
        self.release_text_input(TextInputSurface::Chrome(ChromeSurface::SidebarReveal), cx);
    }

    /// A press on the page takes the keyboard from the Space form. The form
    /// and what was typed in it stay.
    pub fn leave_space_creation_text(&mut self, cx: &mut Context<Self>) {
        self.release_space_creation_text(cx);
        let sidebar = self.sidebar.clone();
        cx.defer(move |cx| {
            sidebar.update(cx, |sidebar, cx| sidebar.leave_space_creation_text(cx));
        });
    }
}
