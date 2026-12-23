//! Asking for the feed address of a live folder that doesn't exist yet.

use gpui::Context;
use kr_core::{core::ids::SpaceId, model::layout::TabLayout};

use super::ShellSession;
use crate::ChromeSurface;

/// A browser request waiting for the menu that sent it to close.
pub(super) struct PendingFeed {
    space: SpaceId,
    surface: ChromeSurface,
    eligible: Box<dyn Fn() -> bool>,
}

impl PendingFeed {
    pub(super) const fn surface(&self) -> ChromeSurface {
        self.surface
    }
}

impl ShellSession {
    /// Opens the address editor for a new feed folder in `space`, beside the
    /// menu that asked for it. Saving creates the folder; closing the editor
    /// creates nothing.
    pub fn request_feed_folder(
        &mut self,
        space: SpaceId,
        eligible: impl Fn() -> bool + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.store.workspaces().active() != Some(space) {
            return;
        }
        let layout = self.layout;
        let surface = match (layout.tabs == TabLayout::Vertical, layout.sidebar_overlays) {
            (true, true) => ChromeSurface::SidebarReveal,
            (true, false) => ChromeSurface::Sidebar,
            (false, _) if layout.toolbar_overlays => ChromeSurface::ToolbarReveal,
            (false, _) => ChromeSurface::Toolbar,
        };
        self.rename.queue_feed(PendingFeed {
            space,
            surface,
            eligible: Box::new(eligible),
        });
        self.defer_inline_rename(cx);
    }

    pub(super) fn open_pending_feed(&mut self, pending: &PendingFeed, cx: &mut Context<Self>) {
        let anchor = self.store.last_menu_anchor();
        if !self.presented
            || self.has_owning_transient_surface()
            || self.store.workspaces().active() != Some(pending.space)
            || !(pending.eligible)()
        {
            self.recompute_layout(cx);
            return;
        }
        let space = pending.space;
        let editor = self.live_folder_editor(cx);
        self.rename.hold_flyout(pending.surface);
        self.dismiss_tab_preview(true, cx);
        self.recompute_layout(cx);
        cx.defer(move |cx| {
            editor.update(cx, |editor, cx| editor.open_new_feed(space, anchor, cx));
        });
    }
}
