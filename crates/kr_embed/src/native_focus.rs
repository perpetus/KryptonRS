//! Keyboard focus the host asks for, such as F6 into the toolbar
//! (`Shell::FocusNative`, `address_controller.cpp:123`;
//! `ShellView::FocusNative`, `shell_view.cpp:1663`).

use gpui::{App, AsyncApp};
use kr_core::{model::window::AnchorTarget, state::store::Changes};
use log::Level;

use crate::{
    address_abi, logging,
    registry::ShellId,
    spike::{SHELLS, Shell},
};

impl Shell {
    /// Closes the address bar, reveals hidden compact chrome and focuses
    /// `target` once its surface is on screen.
    pub(super) fn focus_native(&self, target: AnchorTarget) {
        self.mutate_session(
            move |store, _| match store.focus_native(target) {
                Ok(effect) => {
                    let state = address_abi::snapshot_address_state(store, &effect.address);
                    (effect.address.changes, Some((effect.address, state)))
                }
                // The target went away since the host's call.
                Err(_) => (Changes::EMPTY, None),
            },
            move |shell, effects, cx| {
                let Some((address, state)) = effects else {
                    return;
                };
                address_abi::schedule_effects(shell, address, state, cx);
                shell.input_state().request_native_focus(target);
                finish_later(shell.id, cx);
            },
        );
    }
}

/// `SetFocus` calls back into the window procedures, so it runs in a task,
/// where nothing has the application leased.
fn finish_later(id: ShellId, cx: &App) {
    cx.spawn(async move |cx: &mut AsyncApp| finish(id, cx))
        .detach();
}

/// Moves the keyboard to the waiting target if its surface is on screen.
/// Otherwise the surface calls this again when it shows.
pub(super) fn finish(id: ShellId, cx: &mut AsyncApp) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    let input = shell.input_state();
    let Some(target) = input.native_focus_request() else {
        return;
    };
    let surface = shell.snapshot().surface_for_focus_target(target);
    let Some((hwnd, window)) = surface.and_then(|kind| shell.surfaces().shown(kind)) else {
        return;
    };
    input.clear_native_focus_request();
    input.enter_keyboard_chrome(Some(hwnd));
    if let Err(error) = window.update(cx, |root, window, cx| root.focus_target(target, window, cx))
    {
        logging::write(
            Level::Error,
            &format!("embed: focusing a browser control failed: {error:#}"),
        );
    }
}
