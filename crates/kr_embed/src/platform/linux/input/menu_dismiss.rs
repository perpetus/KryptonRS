//! Closing the open menu for a press or scroll outside it, after the event has
//! run its course.

use crate::{
    input::{InputState, PendingMenuDismiss, SurfaceKind},
    platform::backend::{pointer, runtime},
    registry::ShellId,
};

use super::{presented, route};

impl InputState {
    pub(super) fn queue_menu_dismiss(&self, pending: PendingMenuDismiss) {
        if !self.is_presented() {
            return;
        }
        // An outside press wins over a scroll before the same delivery.
        if self
            .pending_menu_dismiss
            .get()
            .is_some_and(|earlier| earlier.scroll.is_none() && pending.scroll.is_some())
        {
            return;
        }
        self.pending_menu_dismiss.set(Some(pending));
        if self.menu_dismiss_queued.replace(true) {
            return;
        }
        let id = self.id;
        if !runtime::post(move || deliver(id)) {
            self.menu_dismiss_queued.set(false);
        }
    }
}

fn deliver(id: ShellId) {
    let Some(owner) = presented(id) else {
        return;
    };
    owner.menu_dismiss_queued.set(false);
    let Some(pending) = owner.pending_menu_dismiss.take() else {
        return;
    };
    if owner.open_menu_id() != Some(pending.id) {
        return;
    }
    owner.refresh_composing();
    let current = pending.scroll.is_none_or(|(interaction, generation, _)| {
        interaction == owner.interaction.get()
            && generation == owner.focus.borrow().generation()
            && owner.can_handle_deferred_menu_input()
            && !over_grabbing_popup()
    });
    if current {
        crate::shell::input_actions::dismiss_menu_from_input(id, pending.id);
    }
}

fn over_grabbing_popup() -> bool {
    route(pointer::window_at_pointer())
        .is_some_and(|route| route.surface == SurfaceKind::GrabbingPopup)
}
