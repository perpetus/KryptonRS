//! Closes an extension's popup when the user presses the chrome.

#![expect(unsafe_code, reason = "invokes a size-checked C callback")]

use gpui::App;
use kr_abi_types::KrBrowser;

use super::{BrowserCallbacks, VoidCallback};
use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

pub(super) struct ExtensionPopupCalls {
    dismiss: Option<VoidCallback>,
}

impl ExtensionPopupCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            dismiss: field!(record, KrBrowser, dismiss_extension_popup).flatten(),
        }
    }
}

impl BrowserCallbacks {
    pub(crate) fn dismiss_extension_popup(&self, cx: &mut App) {
        if let Some(callback) = self.extension_popup.dismiss {
            host_call(cx, || {
                // SAFETY: The callback belongs to the live browser context.
                unsafe { callback(self.context) };
            });
        }
    }
}
