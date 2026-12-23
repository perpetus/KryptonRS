//! How the page card and the window buttons join a page-coloured toolbar.

use gpui::Context;
use kr_core::layout::page_frame::PageFrame;

use super::ShellSession;

/// The pointer over a window button the system owns the input of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowButtonPointer {
    /// Minimize, maximize or close, in that order.
    pub button: usize,
    pub pressed: bool,
}

impl ShellSession {
    /// How the page card meets the chrome right now.
    #[must_use]
    pub fn page_frame(&self) -> PageFrame {
        self.store.page_frame(self.browser.supports_content_radii())
    }

    /// Shows which of the toolbar's own window buttons the pointer is on.
    pub fn set_window_button_pointer(
        &mut self,
        pointer: Option<WindowButtonPointer>,
        cx: &mut Context<Self>,
    ) {
        if self.window_button_pointer == pointer {
            return;
        }
        self.window_button_pointer = pointer;
        self.toolbar_signal.update(cx, |_, cx| cx.notify());
    }

    #[must_use]
    pub const fn window_button_pointer(&self) -> Option<WindowButtonPointer> {
        self.window_button_pointer
    }
}
