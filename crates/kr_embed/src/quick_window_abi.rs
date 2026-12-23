//! Quick window metadata from the browser.

#![expect(
    unsafe_code,
    reason = "reads one size-prefixed record and its ABI strings"
)]

use std::ffi::c_void;

use kr_abi_types::{
    KrQuickWindowInfo, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_OK, KrShellUI, KrStr,
};
use kr_core::{core::ids::SpaceId, model::window::QuickWindowInfo};

use crate::{
    abi_input::{Record, field, owned},
    spike::with_result,
};

/// The longest text the browser may send (`abi_bridge.cpp:1131`).
const MAX_TEXT: usize = 4096;

pub(super) fn install(ui: &mut KrShellUI) {
    ui.set_quick_window_info = Some(set_quick_window_info);
}

unsafe extern "C" fn set_quick_window_info(
    handle: *mut c_void,
    info: *const KrQuickWindowInfo,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the record and its strings readable for this call.
        let Some(mut info) = (unsafe { read_info(info) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        info.notices_available = shell.host.can_dismiss_quick_window_notice();
        // Address-only windows use another layout, so this reports its changes
        // through the session rather than as a catalog update.
        shell.mutate_session_changes(move |store| store.set_quick_window(info));
        KrResult_KR_OK
    })
}

/// The caller keeps the record and every string readable.
unsafe fn read_info(info: *const KrQuickWindowInfo) -> Option<QuickWindowInfo> {
    // SAFETY: The caller supplies a size-prefixed record.
    let record = (unsafe { Record::new(info) })?;
    let show_intro = field!(record, KrQuickWindowInfo, show_intro)?;
    let copy = |value: KrStr| {
        if value.size > MAX_TEXT {
            return None;
        }
        // SAFETY: The caller keeps every string in the record readable.
        unsafe { owned(value) }
    };
    // Fields after `show_intro` were appended, so an older browser omits them.
    let copy_appended = |value: Option<KrStr>| value.map_or_else(|| Some(String::new()), copy);
    Some(QuickWindowInfo {
        space: SpaceId::from_raw(field!(record, KrQuickWindowInfo, space)?),
        space_short_name: copy(field!(record, KrQuickWindowInfo, space_short_name)?)?,
        promote_shortcut: copy(field!(record, KrQuickWindowInfo, promote_shortcut)?)?,
        close_shortcut: copy(field!(record, KrQuickWindowInfo, close_shortcut)?)?,
        show_intro,
        notices_available: false,
        profile_name: copy_appended(field!(record, KrQuickWindowInfo, profile_name))?,
        profile_glyph: copy_appended(field!(record, KrQuickWindowInfo, profile_glyph))?,
        address_only: field!(record, KrQuickWindowInfo, address_only).unwrap_or_default(),
    })
}
