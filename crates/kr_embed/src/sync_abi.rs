//! The browser's report about sync.

#![expect(unsafe_code, reason = "reads the size-checked sync state")]

use std::{ffi::c_void, mem::size_of};

use kr_abi_types::{
    KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_OK, KrShellUI, KrSyncDevice,
    KrSyncDeviceFlags_KR_SYNC_THIS_DEVICE, KrSyncProblem_KR_SYNC_NO_PROBLEM, KrSyncState,
};
use kr_core::{
    core::flags::Flags,
    model::sync::{RecoveryKey, SyncDevice, SyncProblem, SyncState, SyncStatus},
};

use crate::{
    abi_input::{Record, field, owned, records, variant},
    shell::with_result,
    sync_account_abi::read_account,
};

/// Problems in the contract's order, which starts at one.
const PROBLEMS: [SyncProblem; 16] = [
    SyncProblem::FolderMissing,
    SyncProblem::FolderDenied,
    SyncProblem::KeyMistyped,
    SyncProblem::KeyWrong,
    SyncProblem::Removed,
    SyncProblem::Damaged,
    SyncProblem::TooNew,
    SyncProblem::Failed,
    SyncProblem::FilesMissing,
    SyncProblem::Offline,
    SyncProblem::SignInFailed,
    SyncProblem::EmailMistyped,
    SyncProblem::EmailExpired,
    SyncProblem::TooManyTries,
    SyncProblem::PasskeyUnusable,
    SyncProblem::NotApproved,
];

pub(super) fn install(table: &mut KrShellUI) {
    table.set_sync_state = Some(set_sync_state);
}

/// A problem from a newer browser counts as a plain failure.
fn problem(raw: u32) -> Option<SyncProblem> {
    if raw == KrSyncProblem_KR_SYNC_NO_PROBLEM as u32 {
        return None;
    }
    Some(variant(raw - 1, &PROBLEMS).unwrap_or(SyncProblem::Failed))
}

fn read_device(record: &Record<'_, KrSyncDevice>) -> Option<SyncDevice> {
    let id = field!(record, KrSyncDevice, id)?;
    let name = field!(record, KrSyncDevice, name)?;
    let flags = field!(record, KrSyncDevice, flags)?;
    // SAFETY: Both descriptors remain valid for the duration of the ABI call.
    let (id, name) = (unsafe { owned(id) }?, unsafe { owned(name) }?);
    Some(SyncDevice {
        id,
        name,
        this_device: flags & KrSyncDeviceFlags_KR_SYNC_THIS_DEVICE as u32 != 0,
    })
}

fn read_state(record: &Record<'_, KrSyncState>) -> Option<SyncState> {
    let status = variant(
        field!(record, KrSyncState, status)?,
        &[
            SyncStatus::Off,
            SyncStatus::SettingUp,
            SyncStatus::On,
            SyncStatus::Stopped,
        ],
    )?;
    let flags = Flags::from_bits(field!(record, KrSyncState, flags)?);
    let problem = problem(field!(record, KrSyncState, problem)?);
    let items = Flags::from_bits(field!(record, KrSyncState, items)?);
    let folder = field!(record, KrSyncState, folder)?;
    let synced_at_ms = field!(record, KrSyncState, synced_at_ms)?;
    let recovery_key = field!(record, KrSyncState, recovery_key)?;
    // SAFETY: Both descriptors remain valid for the duration of the ABI call.
    let (folder, recovery_key) = (unsafe { owned(folder) }?, unsafe { owned(recovery_key) }?);
    let rows = field!(record, KrSyncState, devices)?;
    let count = field!(record, KrSyncState, device_count)?;
    let stride = field!(record, KrSyncState, device_size)?;
    // SAFETY: The host keeps the device rows readable for this call.
    let rows = unsafe { records(rows, count, stride, size_of::<KrSyncDevice>()) }?;
    let devices = rows
        .map(|row| row.and_then(|row| read_device(&row)))
        .collect::<Option<Vec<_>>>()?;
    let account = match field!(record, KrSyncState, account) {
        Some(account) if !account.is_null() => {
            // SAFETY: The host keeps the account readable for this call.
            let account = unsafe { Record::new(account) }?;
            Some(read_account(&account)?)
        }
        _ => None,
    };
    Some(SyncState {
        status,
        flags,
        problem,
        items,
        folder,
        synced_at_ms: (synced_at_ms > 0).then_some(synced_at_ms),
        recovery_key: RecoveryKey::new(&recovery_key),
        devices,
        account,
    })
}

unsafe extern "C" fn set_sync_state(handle: *mut c_void, input: *const KrSyncState) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the state readable for this call.
        let Some(state) = (unsafe { Record::new(input) }).and_then(|record| read_state(&record))
        else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        if shell
            .try_mutate_session(|store, _| (store.set_sync_state(state.clone()), ()))
            .is_none()
        {
            shell.mutate_session_changes(move |store| store.set_sync_state(state));
        }
        KrResult_KR_OK
    })
}
