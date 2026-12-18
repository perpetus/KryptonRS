//! Transient inline browser notification slot (`settings_abi.cpp:52-60`).

#![expect(
    unsafe_code,
    reason = "reads borrowed UTF-8 KrStr notification text from the C ABI"
)]

use std::ffi::c_void;

use kr_abi_types::{KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_OK, KrShellUI, KrStr};

use crate::{abi_input::text, spike::with_result};

pub(super) fn install(table: &mut KrShellUI) {
    table.show_notification = Some(show_notification);
}

extern "C" fn show_notification(handle: *mut c_void, message: KrStr) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the notification string live for this call.
        let Some(value) = (unsafe { text(message) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        if value.is_empty() || value.len() > 4096 {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        }
        #[cfg(feature = "embed-shell")]
        {
            let owned = value.to_owned();
            shell.defer_session(move |session, cx| {
                let _ignored = session.show_notification(owned, cx);
            });
            KrResult_KR_OK
        }
        #[cfg(not(feature = "embed-shell"))]
        {
            let _unused = (shell, value);
            KrResult_KR_OK
        }
    })
}
