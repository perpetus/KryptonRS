//! Recognised speech from the browser.

#![expect(
    unsafe_code,
    reason = "reads one size-prefixed record and its ABI strings"
)]

use std::{ffi::c_void, num::NonZeroU32};

use kr_abi_types::{
    KrDictationFlags_KR_DICTATION_FINAL, KrDictationState_KR_DICTATION_ERROR,
    KrDictationState_KR_DICTATION_IDLE, KrDictationState_KR_DICTATION_LISTENING,
    KrDictationState_KR_DICTATION_NEEDS_MODEL, KrDictationUpdate, KrResult,
    KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_OK, KrShellUI,
};
use kr_core::{model::address::address_text_length, state::dictation::DictationPhase};

use crate::{
    abi_input::{Record, field, owned},
    spike::with_result,
};

/// The longest texts the browser may send (`abi_bridge.cpp:1056`).
const MAX_TEXT: usize = 32_768;
const MAX_ERROR: usize = 1024;

struct Update {
    request: Option<NonZeroU32>,
    phase: DictationPhase,
    text: String,
    error: String,
}

pub(super) fn install(ui: &mut KrShellUI) {
    ui.set_dictation = Some(set_dictation);
}

unsafe extern "C" fn set_dictation(
    handle: *mut c_void,
    update: *const KrDictationUpdate,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the record and its strings readable for this call.
        let Some(update) = (unsafe { read_update(update) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        // Request zero never runs, so its replies change nothing.
        if let Some(request) = update.request {
            // The browser may answer from inside `start_dictation`.
            shell.defer_session(move |session, cx| {
                session.set_dictation(request, update.phase, &update.text, update.error, cx);
            });
        }
        KrResult_KR_OK
    })
}

/// The caller keeps the record and both strings readable.
unsafe fn read_update(update: *const KrDictationUpdate) -> Option<Update> {
    // SAFETY: The caller supplies a size-prefixed record.
    let record = (unsafe { Record::new(update) })?;
    let text = field!(record, KrDictationUpdate, text)?;
    let error = field!(record, KrDictationUpdate, error)?;
    if text.size > MAX_TEXT || error.size > MAX_ERROR {
        return None;
    }
    let known = KrDictationFlags_KR_DICTATION_FINAL.cast_unsigned();
    if field!(record, KrDictationUpdate, flags)? & !known != 0 {
        return None;
    }
    // SAFETY: The caller keeps every string in the record readable.
    let text = unsafe { owned(text) }?;
    // SAFETY: As above.
    let error = unsafe { owned(error) }?;
    address_text_length(text.as_bytes(), None)?;
    Some(Update {
        request: NonZeroU32::new(field!(record, KrDictationUpdate, request_id)?),
        phase: phase(field!(record, KrDictationUpdate, state)?)?,
        text,
        error,
    })
}

fn phase(state: u32) -> Option<DictationPhase> {
    [
        (KrDictationState_KR_DICTATION_IDLE, DictationPhase::Idle),
        (
            KrDictationState_KR_DICTATION_LISTENING,
            DictationPhase::Listening,
        ),
        (
            KrDictationState_KR_DICTATION_NEEDS_MODEL,
            DictationPhase::NeedsModel,
        ),
        (KrDictationState_KR_DICTATION_ERROR, DictationPhase::Error),
    ]
    .into_iter()
    .find_map(|(known, phase)| (known.cast_unsigned() == state).then_some(phase))
}
