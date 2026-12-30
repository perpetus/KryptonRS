//! Outbound `KrBrowser` calls for sync (`browser_abi.rs` submodule).

#![expect(
    unsafe_code,
    reason = "invokes size-checked C callbacks for the sync settings"
)]

use std::{ffi::c_void, mem::size_of};

use gpui::App;
use kr_abi_types::{
    KrBrowser, KrResult, KrResult_KR_ERR_UNSUPPORTED, KrSyncAction,
    KrSyncCommand_KR_SYNC_CHOOSE_FOLDER, KrSyncCommand_KR_SYNC_COPY_RECOVERY_KEY,
    KrSyncCommand_KR_SYNC_CREATE, KrSyncCommand_KR_SYNC_HIDE_RECOVERY_KEY,
    KrSyncCommand_KR_SYNC_JOIN, KrSyncCommand_KR_SYNC_NEW_RECOVERY_KEY, KrSyncCommand_KR_SYNC_NOW,
    KrSyncCommand_KR_SYNC_OPEN_FOLDER, KrSyncCommand_KR_SYNC_REMOVE_DEVICE,
    KrSyncCommand_KR_SYNC_SAVE_RECOVERY_KEY, KrSyncCommand_KR_SYNC_SET_ITEMS,
    KrSyncCommand_KR_SYNC_TURN_OFF,
};
use kr_core::{
    core::{flags::Flags, result::Result as CoreResult},
    model::sync::SyncAction,
};

use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

use super::{BrowserCallbacks, borrow_str, map_kr_result};

type ObserveSync = unsafe extern "C" fn(*mut c_void, bool);
type ActOnSync = unsafe extern "C" fn(*mut c_void, *const KrSyncAction) -> KrResult;

/// Both callbacks, or neither: a browser that offers one of them has to offer
/// the other.
pub(super) struct SyncCalls(Option<(ObserveSync, ActOnSync)>);

impl SyncCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self(
            field!(record, KrBrowser, observe_sync)
                .flatten()
                .zip(field!(record, KrBrowser, sync_action).flatten()),
        )
    }
}

impl BrowserCallbacks {
    pub(crate) const fn can_sync(&self) -> bool {
        self.sync.0.is_some()
    }

    pub(crate) fn sync_visibility_changed(&self, visible: bool, cx: &mut App) {
        if let Some((observe, _)) = self.sync.0 {
            host_call(cx, || {
                // SAFETY: This size-checked slot belongs to the live browser context on its UI thread.
                unsafe { observe(self.context, visible) }
            });
        }
    }

    pub(crate) fn sync_action(&self, action: &SyncAction, cx: &mut App) -> CoreResult {
        const UNAVAILABLE: &str = "Sync unavailable";
        let (command, items, text) = match action {
            SyncAction::ChooseFolder => (KrSyncCommand_KR_SYNC_CHOOSE_FOLDER, Flags::EMPTY, ""),
            SyncAction::Create(items) => (KrSyncCommand_KR_SYNC_CREATE, *items, ""),
            SyncAction::Join { items, key } => (KrSyncCommand_KR_SYNC_JOIN, *items, key.reveal()),
            SyncAction::SyncNow => (KrSyncCommand_KR_SYNC_NOW, Flags::EMPTY, ""),
            SyncAction::TurnOff => (KrSyncCommand_KR_SYNC_TURN_OFF, Flags::EMPTY, ""),
            SyncAction::SetItems(items) => (KrSyncCommand_KR_SYNC_SET_ITEMS, *items, ""),
            SyncAction::RemoveDevice(id) => (
                KrSyncCommand_KR_SYNC_REMOVE_DEVICE,
                Flags::EMPTY,
                id.as_str(),
            ),
            SyncAction::NewRecoveryKey => {
                (KrSyncCommand_KR_SYNC_NEW_RECOVERY_KEY, Flags::EMPTY, "")
            }
            SyncAction::CopyRecoveryKey => {
                (KrSyncCommand_KR_SYNC_COPY_RECOVERY_KEY, Flags::EMPTY, "")
            }
            SyncAction::SaveRecoveryKey => {
                (KrSyncCommand_KR_SYNC_SAVE_RECOVERY_KEY, Flags::EMPTY, "")
            }
            SyncAction::HideRecoveryKey => {
                (KrSyncCommand_KR_SYNC_HIDE_RECOVERY_KEY, Flags::EMPTY, "")
            }
            SyncAction::OpenFolder => (KrSyncCommand_KR_SYNC_OPEN_FOLDER, Flags::EMPTY, ""),
        };
        let Some((_, act)) = self.sync.0 else {
            return map_kr_result(KrResult_KR_ERR_UNSUPPORTED, UNAVAILABLE, UNAVAILABLE);
        };
        let request = KrSyncAction {
            struct_size: size_of::<KrSyncAction>(),
            command: command.cast_unsigned(),
            items: items.bits(),
            text: borrow_str(text),
        };
        let result = host_call(cx, || {
            // SAFETY: This size-checked slot belongs to the live browser context on its UI
            // thread, and the browser copies the borrowed request before it returns.
            unsafe { act(self.context, &raw const request) }
        });
        map_kr_result(result, UNAVAILABLE, "Sync request rejected")
    }
}
