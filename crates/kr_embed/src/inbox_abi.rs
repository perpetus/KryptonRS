//! Mail tabs and inbox previews from the browser, and its tab commands.

#![expect(
    unsafe_code,
    reason = "reads size-prefixed inbox records and their ABI strings"
)]

use std::{ffi::c_void, mem::size_of, num::NonZeroU32};

use kr_abi_types::{
    KrInboxAccount, KrInboxMessage, KrInboxPreview, KrInboxTab, KrResult,
    KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_ERR_UNSUPPORTED, KrResult_KR_OK, KrShellUI,
    KrTabId,
};
use kr_core::{
    core::{flags::Flags, ids::TabId},
    model::{
        inbox::{InboxAccount, InboxMessage, InboxPreview, InboxStatus, InboxTab},
        tabs::TabCommand,
        window::WindowFlag,
    },
};

use crate::{
    abi_input::{Record, field, owned, records, variant},
    catalog_abi::publish,
    spike::with_result,
};

/// Statuses in ABI order.
const STATUSES: [InboxStatus; 5] = [
    InboxStatus::Offer,
    InboxStatus::Loading,
    InboxStatus::Ready,
    InboxStatus::SignIn,
    InboxStatus::Failed,
];

pub(super) fn install(ui: &mut KrShellUI) {
    ui.set_tab_inbox = Some(set_tab_inbox);
    ui.set_inbox_preview = Some(set_inbox_preview);
    ui.run_tab_command = Some(run_tab_command);
}

unsafe extern "C" fn set_tab_inbox(
    handle: *mut c_void,
    tab: KrTabId,
    inbox: *const KrInboxTab,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the record readable for this call.
        let inbox = (unsafe { Record::new(inbox) }).and_then(|record| {
            Some(InboxTab {
                flags: Flags::from_bits(field!(record, KrInboxTab, flags)?),
                unread: field!(record, KrInboxTab, unread_count).unwrap_or_default(),
            })
        });
        let (Some(tab), Some(inbox)) = (TabId::from_raw(tab), inbox) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| store.set_tab_inbox(tab, inbox))
    })
}

unsafe extern "C" fn set_inbox_preview(
    handle: *mut c_void,
    request: u32,
    preview: *const KrInboxPreview,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the preview, its rows and strings readable for this call.
        let preview = unsafe { read_preview(preview) };
        let (Some(request), Some(preview)) = (NonZeroU32::new(request), preview) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| {
            Ok(store.set_inbox_preview(request, preview))
        })
    })
}

/// The caller keeps the record, both arrays and every string readable.
unsafe fn read_preview(preview: *const KrInboxPreview) -> Option<InboxPreview> {
    // SAFETY: The caller supplies a size-prefixed record.
    let record = (unsafe { Record::new(preview) })?;
    // SAFETY: The caller keeps every string in the preview readable.
    let copy = |value| unsafe { owned(value) };
    // SAFETY: The caller keeps the message array readable.
    let rows = unsafe {
        records(
            field!(record, KrInboxPreview, messages)?,
            field!(record, KrInboxPreview, message_count)?,
            field!(record, KrInboxPreview, message_size)?,
            size_of::<KrInboxMessage>(),
        )
    }?;
    let messages = rows
        .map(|row| {
            let row = row?;
            Some(InboxMessage {
                id: copy(field!(row, KrInboxMessage, id)?)?,
                sender: copy(field!(row, KrInboxMessage, sender)?)?,
                subject: copy(field!(row, KrInboxMessage, subject)?)?,
                snippet: copy(field!(row, KrInboxMessage, snippet)?)?,
                time_ms: field!(row, KrInboxMessage, time_ms)?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    // SAFETY: The caller keeps the account array readable.
    let rows = unsafe {
        records(
            field!(record, KrInboxPreview, accounts)?,
            field!(record, KrInboxPreview, account_count)?,
            field!(record, KrInboxPreview, account_size)?,
            size_of::<KrInboxAccount>(),
        )
    }?;
    let accounts = rows
        .map(|row| {
            let row = row?;
            Some(InboxAccount {
                id: copy(field!(row, KrInboxAccount, id)?)?,
                email: copy(field!(row, KrInboxAccount, email)?)?,
                selected: field!(row, KrInboxAccount, selected)?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(InboxPreview {
        tab: TabId::from_raw(field!(record, KrInboxPreview, tab)?)?,
        status: variant(field!(record, KrInboxPreview, status)?, &STATUSES)?,
        provider: copy(field!(record, KrInboxPreview, provider)?)?,
        updated_at_ms: field!(record, KrInboxPreview, updated_at_ms)?,
        messages,
        accounts,
    })
}

extern "C" fn run_tab_command(handle: *mut c_void, command: u32) -> KrResult {
    with_result(handle, |shell| {
        let command = match command {
            1 => TabCommand::Search,
            2 => TabCommand::CleanUp,
            3 => TabCommand::CloseAll,
            _ => return KrResult_KR_ERR_INVALID_ARGUMENT,
        };
        let available = {
            let snapshot = shell.snapshot();
            snapshot.presented && !snapshot.window.flags.has(WindowFlag::Quick)
        };
        if !available {
            return KrResult_KR_ERR_UNSUPPORTED;
        }
        shell.defer_session(move |session, cx| session.run_tab_command(command, cx));
        KrResult_KR_OK
    })
}
