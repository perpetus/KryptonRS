//! Outbound `KrBrowser` keyboard shortcut callbacks (`browser_abi.rs` submodule).

#![expect(
    unsafe_code,
    reason = "invokes size-checked C callbacks for keyboard shortcut management"
)]

use std::ffi::c_void;

use gpui::App;
use kr_abi_types::{
    KrBrowser, KrShortcutChord, KrShortcutEditResult,
    KrShortcutEditStatus_KR_SHORTCUT_EDIT_CONFLICT, KrShortcutEditStatus_KR_SHORTCUT_EDIT_OK,
};
use kr_core::model::settings::{ShortcutChord, ShortcutResult};

use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

use super::BrowserCallbacks;

type RequestShortcuts = unsafe extern "C" fn(*mut c_void);
type SetShortcut =
    unsafe extern "C" fn(*mut c_void, u32, KrShortcutChord, u32) -> KrShortcutEditResult;
type UnassignShortcut = unsafe extern "C" fn(*mut c_void, u32) -> KrShortcutEditResult;
type ResetShortcut = unsafe extern "C" fn(*mut c_void, u32) -> KrShortcutEditResult;
type SuspendShortcuts = unsafe extern "C" fn(*mut c_void, bool);

pub(super) struct ShortcutCalls {
    request_shortcuts: Option<RequestShortcuts>,
    set_shortcut: Option<SetShortcut>,
    unassign_shortcut: Option<UnassignShortcut>,
    reset_shortcut: Option<ResetShortcut>,
    suspend_shortcuts: Option<SuspendShortcuts>,
}

impl ShortcutCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            request_shortcuts: field!(record, KrBrowser, request_shortcuts).flatten(),
            set_shortcut: field!(record, KrBrowser, set_shortcut).flatten(),
            unassign_shortcut: field!(record, KrBrowser, unassign_shortcut).flatten(),
            reset_shortcut: field!(record, KrBrowser, reset_shortcut).flatten(),
            suspend_shortcuts: field!(record, KrBrowser, suspend_shortcuts).flatten(),
        }
    }
}

fn map_shortcut_result(raw: KrShortcutEditResult) -> ShortcutResult {
    let ok = u32::try_from(KrShortcutEditStatus_KR_SHORTCUT_EDIT_OK).unwrap_or(0);
    let conflict = u32::try_from(KrShortcutEditStatus_KR_SHORTCUT_EDIT_CONFLICT).unwrap_or(1);
    if raw.status == ok {
        ShortcutResult::Ok
    } else if raw.status == conflict {
        ShortcutResult::Conflict(raw.conflicting_id)
    } else {
        ShortcutResult::Rejected
    }
}

impl BrowserCallbacks {
    pub(crate) fn can_edit_shortcuts(&self) -> bool {
        self.shortcuts.request_shortcuts.is_some()
            && self.shortcuts.set_shortcut.is_some()
            && self.shortcuts.unassign_shortcut.is_some()
            && self.shortcuts.reset_shortcut.is_some()
            && self.shortcuts.suspend_shortcuts.is_some()
    }

    pub(crate) fn request_shortcuts(&self, cx: &mut App) {
        if let Some(callback) = self.shortcuts.request_shortcuts {
            host_call(cx, || {
                // SAFETY: This size-checked slot belongs to the live browser context on its UI thread.
                unsafe { callback(self.context) };
            });
        }
    }

    pub(crate) fn set_shortcut(
        &self,
        cx: &mut App,
        command: u32,
        chord: ShortcutChord,
        replace_conflict: u32,
    ) -> ShortcutResult {
        let Some(callback) = self.shortcuts.set_shortcut else {
            return ShortcutResult::Rejected;
        };
        let raw = KrShortcutChord {
            key: chord.key,
            modifiers: chord.modifiers,
        };
        let result = host_call(cx, || {
            // SAFETY: This size-checked slot belongs to the live browser context on its UI thread.
            unsafe { callback(self.context, command, raw, replace_conflict) }
        });
        map_shortcut_result(result)
    }

    pub(crate) fn unassign_shortcut(&self, cx: &mut App, command: u32) -> ShortcutResult {
        let Some(callback) = self.shortcuts.unassign_shortcut else {
            return ShortcutResult::Rejected;
        };
        let result = host_call(cx, || {
            // SAFETY: This size-checked slot belongs to the live browser context on its UI thread.
            unsafe { callback(self.context, command) }
        });
        map_shortcut_result(result)
    }

    pub(crate) fn reset_shortcut(&self, cx: &mut App, command: u32) -> ShortcutResult {
        let Some(callback) = self.shortcuts.reset_shortcut else {
            return ShortcutResult::Rejected;
        };
        let result = host_call(cx, || {
            // SAFETY: This size-checked slot belongs to the live browser context on its UI thread.
            unsafe { callback(self.context, command) }
        });
        map_shortcut_result(result)
    }

    pub(crate) fn suspend_shortcuts(&self, cx: &mut App, suspended: bool) {
        if let Some(callback) = self.shortcuts.suspend_shortcuts {
            host_call(cx, || {
                // SAFETY: This size-checked slot belongs to the live browser context on its UI thread.
                unsafe { callback(self.context, suspended) };
            });
        }
    }
}
