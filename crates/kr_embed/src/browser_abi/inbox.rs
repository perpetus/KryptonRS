//! Outbound inbox requests and commands.

#![expect(
    unsafe_code,
    reason = "invokes size-checked C callbacks for inbox previews"
)]

use std::{ffi::c_void, num::NonZeroU32};

use gpui::App;
use kr_abi_types::{
    KrBrowser, KrInboxCommand_KR_INBOX_COMMAND_COMPOSE, KrInboxCommand_KR_INBOX_COMMAND_DISABLE,
    KrInboxCommand_KR_INBOX_COMMAND_ENABLE, KrInboxCommand_KR_INBOX_COMMAND_OPEN_INBOX,
    KrInboxCommand_KR_INBOX_COMMAND_OPEN_MESSAGE, KrInboxCommand_KR_INBOX_COMMAND_REFRESH,
    KrInboxCommand_KR_INBOX_COMMAND_USE_ACCOUNT, KrResult, KrResult_KR_OK, KrStr, KrTabId,
};
use kr_core::{core::ids::TabId, model::inbox::InboxCommand};

use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

use super::{BrowserCallbacks, borrow_str};

type Request = unsafe extern "C" fn(*mut c_void, u32, KrTabId) -> KrResult;
type Cancel = unsafe extern "C" fn(*mut c_void, u32);
type Run = unsafe extern "C" fn(*mut c_void, KrTabId, u32, KrStr) -> KrResult;

pub(super) struct InboxCalls {
    request: Option<Request>,
    cancel: Option<Cancel>,
    run: Option<Run>,
}

impl InboxCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            request: field!(record, KrBrowser, request_inbox_preview).flatten(),
            cancel: field!(record, KrBrowser, cancel_inbox_preview).flatten(),
            run: field!(record, KrBrowser, run_inbox_command).flatten(),
        }
    }
}

impl BrowserCallbacks {
    /// Returns whether the browser took the request and will reply.
    pub(crate) fn request_inbox_preview(
        &self,
        cx: &mut App,
        request: NonZeroU32,
        tab: TabId,
    ) -> bool {
        self.inbox.request.is_some_and(|callback| {
            host_call(cx, || {
                // SAFETY: The host context is live on this UI thread.
                unsafe { callback(self.context, request.get(), tab.get()) }
            }) == KrResult_KR_OK
        })
    }

    pub(crate) fn cancel_inbox_preview(&self, cx: &mut App, request: NonZeroU32) {
        if let Some(callback) = self.inbox.cancel {
            host_call(cx, || {
                // SAFETY: The host context is live on this UI thread.
                unsafe { callback(self.context, request.get()) };
            });
        }
    }

    pub(crate) fn run_inbox_command(&self, cx: &mut App, tab: TabId, command: &InboxCommand) {
        let Some(callback) = self.inbox.run else {
            return;
        };
        let (command, argument) = match command {
            InboxCommand::Enable => (KrInboxCommand_KR_INBOX_COMMAND_ENABLE, ""),
            InboxCommand::Disable => (KrInboxCommand_KR_INBOX_COMMAND_DISABLE, ""),
            InboxCommand::Refresh => (KrInboxCommand_KR_INBOX_COMMAND_REFRESH, ""),
            InboxCommand::OpenInbox => (KrInboxCommand_KR_INBOX_COMMAND_OPEN_INBOX, ""),
            InboxCommand::Compose => (KrInboxCommand_KR_INBOX_COMMAND_COMPOSE, ""),
            InboxCommand::OpenMessage(id) => {
                (KrInboxCommand_KR_INBOX_COMMAND_OPEN_MESSAGE, id.as_str())
            }
            InboxCommand::UseAccount(id) => {
                (KrInboxCommand_KR_INBOX_COMMAND_USE_ACCOUNT, id.as_str())
            }
        };
        let result = host_call(cx, || {
            // SAFETY: The argument's text outlives this call on the UI thread.
            unsafe {
                callback(
                    self.context,
                    tab.get(),
                    command.cast_unsigned(),
                    borrow_str(argument),
                )
            }
        });
        if result != KrResult_KR_OK {
            // The argument can name a message or an address, so it stays out.
            log::warn!("inbox: the browser refused command {command} with {result}");
        }
    }
}
