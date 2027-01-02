//! The browser's own ways to open the chat.

#![expect(unsafe_code, reason = "reads a borrowed ABI string")]

use std::ffi::c_void;

use kr_abi_types::{KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_OK, KrShellUI, KrStr};

use crate::{abi_input::owned, shell::with_result};

pub(super) fn install(table: &mut KrShellUI) {
    table.show_agent_panel = Some(show_agent_panel);
    table.suggest_agent_prompt = Some(suggest_agent_prompt);
}

/// Has no effect in a window that offers no chat.
unsafe extern "C" fn show_agent_panel(
    handle: *mut c_void,
    visible: bool,
    focus_composer: bool,
) -> KrResult {
    with_result(handle, |shell| {
        shell.defer_session(move |session, cx| session.show_chat(visible, focus_composer, cx));
        KrResult_KR_OK
    })
}

unsafe extern "C" fn suggest_agent_prompt(handle: *mut c_void, text: KrStr) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the string readable for this call.
        let Some(text) = (unsafe { owned(text) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        shell.defer_session(move |session, cx| session.suggest_question(text, cx));
        KrResult_KR_OK
    })
}
