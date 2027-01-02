//! Outbound `KrBrowser` calls for sync (`browser_abi.rs` submodule).

#![expect(
    unsafe_code,
    reason = "invokes size-checked C callbacks for the sync settings"
)]

use std::{ffi::c_void, mem::size_of};

use gpui::App;
use kr_abi_types::{
    self as abi, KrBrowser, KrResult, KrResult_KR_ERR_UNSUPPORTED, KrSyncAction, KrSyncCommand,
};
use kr_core::{
    core::{flags::Flags, result::Result as CoreResult},
    model::sync::{SyncAction, SyncItem},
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

/// A command and what goes with it.
struct Request<'a> {
    command: KrSyncCommand,
    items: Flags<SyncItem>,
    text: &'a str,
    number: u32,
}

impl<'a> Request<'a> {
    const fn plain(command: KrSyncCommand) -> Self {
        Self {
            command,
            items: Flags::EMPTY,
            text: "",
            number: 0,
        }
    }

    const fn items(command: KrSyncCommand, items: Flags<SyncItem>) -> Self {
        Self {
            items,
            ..Self::plain(command)
        }
    }

    const fn text(command: KrSyncCommand, text: &'a str) -> Self {
        Self {
            text,
            ..Self::plain(command)
        }
    }

    fn of(action: &'a SyncAction) -> Self {
        match action {
            SyncAction::ChooseFolder => Self::plain(abi::KrSyncCommand_KR_SYNC_CHOOSE_FOLDER),
            SyncAction::Create(items) => Self::items(abi::KrSyncCommand_KR_SYNC_CREATE, *items),
            SyncAction::Join { items, key } => Self {
                items: *items,
                ..Self::text(abi::KrSyncCommand_KR_SYNC_JOIN, key.reveal())
            },
            SyncAction::SyncNow => Self::plain(abi::KrSyncCommand_KR_SYNC_NOW),
            SyncAction::TurnOff => Self::plain(abi::KrSyncCommand_KR_SYNC_TURN_OFF),
            SyncAction::SetItems(items) => {
                Self::items(abi::KrSyncCommand_KR_SYNC_SET_ITEMS, *items)
            }
            SyncAction::RemoveDevice(id) => {
                Self::text(abi::KrSyncCommand_KR_SYNC_REMOVE_DEVICE, id)
            }
            SyncAction::NewRecoveryKey => Self::plain(abi::KrSyncCommand_KR_SYNC_NEW_RECOVERY_KEY),
            SyncAction::CopyRecoveryKey => {
                Self::plain(abi::KrSyncCommand_KR_SYNC_COPY_RECOVERY_KEY)
            }
            SyncAction::SaveRecoveryKey => {
                Self::plain(abi::KrSyncCommand_KR_SYNC_SAVE_RECOVERY_KEY)
            }
            SyncAction::HideRecoveryKey => {
                Self::plain(abi::KrSyncCommand_KR_SYNC_HIDE_RECOVERY_KEY)
            }
            SyncAction::OpenFolder => Self::plain(abi::KrSyncCommand_KR_SYNC_OPEN_FOLDER),
            SyncAction::SignInWithPasskey => {
                Self::plain(abi::KrSyncCommand_KR_SYNC_SIGN_IN_PASSKEY)
            }
            SyncAction::SignInWithGoogle => Self::plain(abi::KrSyncCommand_KR_SYNC_SIGN_IN_GOOGLE),
            SyncAction::SignInWithEmail(address) => {
                Self::text(abi::KrSyncCommand_KR_SYNC_SIGN_IN_EMAIL, address.reveal())
            }
            SyncAction::CancelSignIn => Self::plain(abi::KrSyncCommand_KR_SYNC_CANCEL_SIGN_IN),
            SyncAction::CreateOnline(items) => {
                Self::items(abi::KrSyncCommand_KR_SYNC_CREATE_ONLINE, *items)
            }
            SyncAction::JoinWithWords { items, words } => Self {
                items: *items,
                ..Self::text(abi::KrSyncCommand_KR_SYNC_JOIN_WITH_WORDS, words.reveal())
            },
            SyncAction::JoinWithPasskey(items) => {
                Self::items(abi::KrSyncCommand_KR_SYNC_JOIN_WITH_PASSKEY, *items)
            }
            SyncAction::AskDevice(items) => {
                Self::items(abi::KrSyncCommand_KR_SYNC_ASK_DEVICE, *items)
            }
            SyncAction::StopAsking => Self::plain(abi::KrSyncCommand_KR_SYNC_STOP_ASKING),
            SyncAction::AddPasskey => Self::plain(abi::KrSyncCommand_KR_SYNC_ADD_PASSKEY),
            SyncAction::ApproveDevice { request, number } => Self {
                number: *number,
                ..Self::text(abi::KrSyncCommand_KR_SYNC_APPROVE_DEVICE, request)
            },
            SyncAction::DenyDevice(request) => {
                Self::text(abi::KrSyncCommand_KR_SYNC_DENY_DEVICE, request)
            }
            SyncAction::DeleteOnline => Self::plain(abi::KrSyncCommand_KR_SYNC_DELETE_ONLINE),
        }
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
        let Request {
            command,
            items,
            text,
            number,
        } = Request::of(action);
        let Some((_, act)) = self.sync.0 else {
            return map_kr_result(KrResult_KR_ERR_UNSUPPORTED, UNAVAILABLE, UNAVAILABLE);
        };
        let request = KrSyncAction {
            struct_size: size_of::<KrSyncAction>(),
            command: command.cast_unsigned(),
            items: items.bits(),
            text: borrow_str(text),
            number,
            reserved: 0,
        };
        let result = host_call(cx, || {
            // SAFETY: This size-checked slot belongs to the live browser context on its UI
            // thread, and the browser copies the borrowed request before it returns.
            unsafe { act(self.context, &raw const request) }
        });
        map_kr_result(result, UNAVAILABLE, "Sync request rejected")
    }
}
