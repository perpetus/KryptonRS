//! Outbound Quick window commands.

#![expect(
    unsafe_code,
    reason = "invokes size-checked C callbacks for Quick windows"
)]

use std::ffi::c_void;

use gpui::App;
use kr_abi_types::{KrBrowser, KrDownloadId};
use kr_core::core::ids::DownloadId;

use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

use super::BrowserCallbacks;

type Promote = unsafe extern "C" fn(*mut c_void);
type DismissNotice = unsafe extern "C" fn(*mut c_void, KrDownloadId);

pub(super) struct QuickWindowCalls {
    promote: Option<Promote>,
    dismiss_notice: Option<DismissNotice>,
}

impl QuickWindowCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            promote: field!(record, KrBrowser, promote_quick_window).flatten(),
            dismiss_notice: field!(record, KrBrowser, dismiss_quick_window_notice).flatten(),
        }
    }
}

impl BrowserCallbacks {
    pub(crate) const fn can_promote_quick_window(&self) -> bool {
        self.quick_window.promote.is_some()
    }

    pub(crate) const fn can_dismiss_quick_window_notice(&self) -> bool {
        self.quick_window.dismiss_notice.is_some()
    }

    /// Moves the page into the main window's Space. The browser closes this
    /// window once its only tab has left.
    pub(crate) fn promote_quick_window(&self, cx: &mut App) {
        if let Some(callback) = self.quick_window.promote {
            host_call(cx, || {
                // SAFETY: The host context is live on this UI thread.
                unsafe { callback(self.context) };
            });
        }
    }

    /// Dismisses a finished or running download's card, or the introduction
    /// when there is no download.
    pub(crate) fn dismiss_quick_window_notice(&self, cx: &mut App, download: Option<DownloadId>) {
        if let Some(callback) = self.quick_window.dismiss_notice {
            host_call(cx, || {
                // SAFETY: The host context is live on this UI thread.
                unsafe { callback(self.context, download.map_or(0, DownloadId::get)) };
            });
        }
    }
}
