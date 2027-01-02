//! The account side of the browser's report about sync.

#![expect(unsafe_code, reason = "reads the size-checked sync account")]

use kr_abi_types::{KrSyncAccount, KrSyncRequest};
use kr_core::{
    core::flags::Flags,
    model::sync::account::{AccountName, DeviceRequest, SignIn, SyncAccount, SyncMethod},
};

use crate::abi_input::{Record, field, owned, variant};

const METHODS: [SyncMethod; 4] = [
    SyncMethod::Passkey,
    SyncMethod::Google,
    SyncMethod::Email,
    SyncMethod::Words,
];

pub(super) fn read_account(record: &Record<'_, KrSyncAccount>) -> Option<SyncAccount> {
    let methods = Flags::from_bits(field!(record, KrSyncAccount, methods)?);
    let method = Flags::<SyncMethod>::from_bits(field!(record, KrSyncAccount, method)?);
    let sign_in = variant(
        field!(record, KrSyncAccount, sign_in)?,
        &[
            SignIn::SignedOut,
            SignIn::PasskeyOpen,
            SignIn::GoogleOpen,
            SignIn::EmailSent,
            SignIn::SignedIn,
            SignIn::DeviceAsked,
        ],
    )?;
    let flags = Flags::from_bits(field!(record, KrSyncAccount, flags)?);
    let number = field!(record, KrSyncAccount, number)?;
    let name = field!(record, KrSyncAccount, name)?;
    // SAFETY: The descriptor remains valid for the duration of the ABI call.
    let name = AccountName::new(&unsafe { owned(name) }?);
    let request = field!(record, KrSyncAccount, request)?;
    let request = if request.is_null() {
        None
    } else {
        // SAFETY: The host keeps the request readable for this call.
        Some(read_request(&unsafe { Record::new(request) }?)?)
    };
    Some(SyncAccount {
        methods,
        method: METHODS.into_iter().find(|known| method.has(*known)),
        sign_in,
        flags,
        number,
        name,
        request,
    })
}

fn read_request(record: &Record<'_, KrSyncRequest>) -> Option<DeviceRequest> {
    let id = field!(record, KrSyncRequest, id)?;
    let device = field!(record, KrSyncRequest, device)?;
    let numbers = field!(record, KrSyncRequest, numbers)?;
    // SAFETY: Both descriptors remain valid for the duration of the ABI call.
    let (id, device) = (unsafe { owned(id) }?, unsafe { owned(device) }?);
    Some(DeviceRequest {
        id,
        device,
        numbers,
    })
}
