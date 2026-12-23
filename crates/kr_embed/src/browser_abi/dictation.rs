//! Outbound voice dictation commands.

#![expect(
    unsafe_code,
    reason = "invokes size-checked C callbacks for voice dictation"
)]

use std::{ffi::c_void, num::NonZeroU32};

use gpui::App;
use kr_abi_types::KrBrowser;

use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

use super::BrowserCallbacks;

type Request = unsafe extern "C" fn(*mut c_void, u32);

/// Present only when the browser can both start and stop.
pub(super) struct DictationCalls {
    calls: Option<(Request, Request)>,
}

impl DictationCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            calls: field!(record, KrBrowser, start_dictation)
                .flatten()
                .zip(field!(record, KrBrowser, stop_dictation).flatten()),
        }
    }
}

impl BrowserCallbacks {
    pub(crate) const fn can_dictate(&self) -> bool {
        self.dictation.calls.is_some()
    }

    pub(crate) fn start_dictation(&self, cx: &mut App, request: NonZeroU32) {
        if let Some((start, _)) = self.dictation.calls {
            host_call(cx, || {
                // SAFETY: The host context is live on this UI thread.
                unsafe { start(self.context, request.get()) };
            });
        }
    }

    pub(crate) fn stop_dictation(&self, cx: &mut App, request: NonZeroU32) {
        if let Some((_, stop)) = self.dictation.calls {
            host_call(cx, || {
                // SAFETY: The host context is live on this UI thread.
                unsafe { stop(self.context, request.get()) };
            });
        }
    }
}
