//! Outbound call that stores the chosen look.

#![expect(
    unsafe_code,
    reason = "invokes a size-checked C callback with a borrowed record"
)]

use std::{ffi::c_void, mem::size_of};

use gpui::App;
use kr_abi_types::{KrBrowser, KrInterfaceTheme, KrResult, KrResult_KR_OK};
use kr_core::model::look::InterfaceLook;

use super::{BrowserCallbacks, borrow_str};
use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

type SetInterfaceTheme = unsafe extern "C" fn(*mut c_void, *const KrInterfaceTheme) -> KrResult;

pub(super) struct LookCalls {
    set_interface_theme: Option<SetInterfaceTheme>,
}

impl LookCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            set_interface_theme: field!(record, KrBrowser, set_interface_theme).flatten(),
        }
    }
}

impl BrowserCallbacks {
    pub(crate) const fn can_edit_look(&self) -> bool {
        self.look.set_interface_theme.is_some()
    }

    pub(crate) fn set_interface_theme(&self, look: InterfaceLook, themes: &str, cx: &mut App) {
        let Some(callback) = self.look.set_interface_theme else {
            return;
        };
        let record = KrInterfaceTheme {
            struct_size: size_of::<KrInterfaceTheme>(),
            look: look as u32,
            reserved: 0,
            themes: borrow_str(themes),
        };
        let result = host_call(cx, || {
            // SAFETY: The host context is live, and copies the record during the call.
            unsafe { callback(self.context, &raw const record) }
        });
        if result != KrResult_KR_OK {
            log::warn!("embed: the browser refused the look (result {result})");
        }
    }
}
