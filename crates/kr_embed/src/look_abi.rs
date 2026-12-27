//! The stored look, which the browser publishes to each window.
#![expect(
    unsafe_code,
    reason = "reads a size-prefixed record and its borrowed string from the host"
)]

use std::ffi::c_void;

use kr_abi_types::{
    KrInterfaceTheme, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_OK, KrShellUI,
};
use kr_core::model::look::InterfaceLook;

use crate::{
    abi_input::{Record, field, text},
    shell::with_result,
};

pub(super) fn install(table: &mut KrShellUI) {
    table.set_interface_theme = Some(set_interface_theme);
}

unsafe extern "C" fn set_interface_theme(
    handle: *mut c_void,
    input: *const KrInterfaceTheme,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host supplies a readable size-prefixed record.
        let Some(record) = (unsafe { Record::new(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let (Some(look), Some(themes)) = (
            field!(record, KrInterfaceTheme, look),
            field!(record, KrInterfaceTheme, themes),
        ) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        // SAFETY: The host keeps the document live for the call.
        let Some(themes) = (unsafe { text(themes) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        let look = InterfaceLook::from_stored(look);
        let themes = themes.to_owned();
        shell.mutate_session_changes(move |store| store.set_interface_theme(look, &themes));
        KrResult_KR_OK
    })
}
