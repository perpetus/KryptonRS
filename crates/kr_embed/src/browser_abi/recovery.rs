//! Outbound request for the whole tab list, after a change that did not fit it.

#![expect(unsafe_code, reason = "invokes a size-checked C callback")]

use gpui::App;
use kr_abi_types::KrBrowser;

use super::{BrowserCallbacks, VoidCallback};
use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

pub(super) struct RecoveryCalls {
    request_tabs: Option<VoidCallback>,
}

impl RecoveryCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            request_tabs: field!(record, KrBrowser, request_tabs).flatten(),
        }
    }
}

impl BrowserCallbacks {
    /// The browser answers later through `set_tabs`.
    pub(crate) fn request_tabs(&self, cx: &mut App) {
        if let Some(callback) = self.recovery.request_tabs {
            host_call(cx, || {
                // SAFETY: The callback belongs to the live browser context.
                unsafe { callback(self.context) };
            });
        }
    }
}
