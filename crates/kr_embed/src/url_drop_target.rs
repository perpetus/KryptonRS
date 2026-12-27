//! External URL drop handler for sidebar and toolbar surfaces plus the
//! `url_drag_changed` ABI slot (`url_drop_target.cpp:1-106`,
//! `shell_view.cpp:2883-2899`, `abi_bridge.cpp:1046-1051`).
//!
//! Hooks into GPUI's existing `IDropTarget` registration via
//! `Window::set_external_text_drop_handler` (patch `0018`) instead of calling
//! `RegisterDragDrop` a second time, avoiding `DRAGDROP_E_ALREADYREGISTERED`
//! while preserving GPUI's file drop support.

use std::ffi::c_void;

use gpui::{ExternalTextDropEvent, Window};
use kr_abi_types::KrShellUI;
use kr_core::{core::geometry::Point, model::url_drop::is_dropped_web_url};

use crate::{
    platform::{self, NativeWindow},
    registry::ShellId,
    shell::with_shell,
};

pub(super) fn install(table: &mut KrShellUI) {
    table.url_drag_changed = Some(url_drag_changed_abi);
}

extern "C" fn url_drag_changed_abi(handle: *mut c_void, x: f32, y: f32, active: bool) -> bool {
    with_shell(handle, false, |shell| {
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        shell.update_url_drag(Point { x, y }, active)
    })
}

/// Installs the URL drop fallback on a hosted chrome surface window.
pub(super) fn attach(window: &Window, frame: NativeWindow, shell_id: ShellId) {
    window.set_external_text_drop_handler(Some(Box::new(move |event| match event {
        ExternalTextDropEvent::Entered { x, y } | ExternalTextDropEvent::Over { x, y } => {
            let point = platform::drop_point(frame, x, y);
            crate::shell::with_live(shell_id, |live| {
                let _accepted = live.update_url_drag(point, true);
            });
            true
        }
        ExternalTextDropEvent::Left => {
            crate::shell::with_live(shell_id, |live| {
                let _accepted = live.update_url_drag(Point::default(), false);
            });
            false
        }
        ExternalTextDropEvent::Dropped { candidates } => {
            let url = candidates
                .iter()
                .find(|candidate| is_dropped_web_url(candidate))
                .cloned();
            if let Some(url) = url {
                crate::shell::with_live(shell_id, |live| {
                    let _accepted = live.update_url_drag(Point::default(), false);
                    live.drop_url(url);
                });
                true
            } else {
                crate::shell::with_live(shell_id, |live| {
                    let _accepted = live.update_url_drag(Point::default(), false);
                });
                false
            }
        }
    })));
}
