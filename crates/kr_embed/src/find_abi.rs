//! The bar that searches the page, as the browser describes it.

#![expect(
    unsafe_code,
    reason = "reads sized find records and borrowed ABI strings"
)]

use std::ffi::c_void;

use kr_abi_types::{
    KrFindBar, KrFindResult_KR_FIND_COUNTED, KrFindResult_KR_FIND_INVALID_PATTERN,
    KrFindResult_KR_FIND_NO_SEARCH, KrFindResult_KR_FIND_NO_SELECTION, KrResult,
    KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_ERR_UNSUPPORTED, KrResult_KR_OK, KrShellUI,
};
use kr_core::{
    core::flags::Flags,
    model::find_bar::{FindBar, FindResult},
};

use crate::{
    abi_input::{Record, field, owned, rect},
    shell::{with_result, with_shell},
};

pub(super) fn install(table: &mut KrShellUI) {
    table.show_find_bar = Some(show_find_bar);
    table.hide_find_bar = Some(hide_find_bar);
}

unsafe extern "C" fn show_find_bar(handle: *mut c_void, input: *const KrFindBar) -> KrResult {
    with_result(handle, |shell| {
        // Without the user's actions the bar could neither search nor close.
        if !shell.host.can_find() {
            return KrResult_KR_ERR_UNSUPPORTED;
        }
        // SAFETY: The host owns the record and its text for the call.
        let Some(bar) = (unsafe { read_bar(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        shell.defer_session(move |session, cx| session.show_find_bar(bar, cx));
        KrResult_KR_OK
    })
}

extern "C" fn hide_find_bar(handle: *mut c_void) {
    with_shell(handle, (), |shell| {
        shell.defer_session(kr_shell::ShellSession::hide_find_bar);
    });
}

unsafe fn read_bar(input: *const KrFindBar) -> Option<FindBar> {
    // SAFETY: The host supplies the readable size prefix.
    let row = unsafe { Record::new(input) }?;
    #[expect(non_upper_case_globals, reason = "generated C names")]
    let result = match i32::try_from(field!(row, KrFindBar, result)?).ok()? {
        KrFindResult_KR_FIND_NO_SEARCH => FindResult::None,
        KrFindResult_KR_FIND_COUNTED => {
            let matches = field!(row, KrFindBar, matches)?;
            FindResult::Counted {
                matches,
                active: field!(row, KrFindBar, active)?.min(matches),
            }
        }
        KrFindResult_KR_FIND_INVALID_PATTERN => FindResult::InvalidPattern,
        KrFindResult_KR_FIND_NO_SELECTION => FindResult::NoSelection,
        _ => return None,
    };
    Some(FindBar {
        area: rect(field!(row, KrFindBar, area)?)?,
        active_match: rect(field!(row, KrFindBar, active_match)?)?,
        // SAFETY: The host keeps the string alive for the call.
        text: unsafe { owned(field!(row, KrFindBar, text)?) }?,
        text_serial: field!(row, KrFindBar, text_serial)?,
        focus_serial: field!(row, KrFindBar, focus_serial)?,
        options: Flags::from_bits(field!(row, KrFindBar, options)?),
        supported: Flags::from_bits(field!(row, KrFindBar, supported)?),
        result,
    })
}
