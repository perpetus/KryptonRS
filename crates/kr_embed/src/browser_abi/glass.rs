//! Outbound call that asks for the part of the page under liquid glass.

#![expect(
    unsafe_code,
    reason = "invokes a size-checked C callback with a borrowed record"
)]

use std::{ffi::c_void, mem::size_of, ptr::null};

use gpui::App;
use kr_abi_types::{KrBrowser, KrGlassBackdropRequest, KrRect};
use kr_platform_win::glass::PageRequest;

use super::BrowserCallbacks;
use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

type RequestGlassBackdrop = unsafe extern "C" fn(*mut c_void, *const KrGlassBackdropRequest);

pub(super) struct GlassCalls {
    request_glass_backdrop: Option<RequestGlassBackdrop>,
}

impl GlassCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            request_glass_backdrop: field!(record, KrBrowser, request_glass_backdrop).flatten(),
        }
    }
}

impl BrowserCallbacks {
    /// Whether the browser can hand over copies of its page.
    pub(crate) const fn shares_page(&self) -> bool {
        self.glass.request_glass_backdrop.is_some()
    }

    pub(crate) fn request_glass_backdrop(&self, request: PageRequest, cx: &mut App) {
        let Some(callback) = self.glass.request_glass_backdrop else {
            return;
        };
        let region = request.area.map(|[x, y, width, height]| KrRect {
            x,
            y,
            width,
            height,
        });
        let record = KrGlassBackdropRequest {
            struct_size: size_of::<KrGlassBackdropRequest>(),
            revision: request.revision,
            regions: region.as_ref().map_or(null(), std::ptr::from_ref),
            region_count: usize::from(region.is_some()),
            scale: request.scale,
            sampling_margin: request.sampling_margin,
            adapter_luid: request.adapter,
        };
        host_call(cx, || {
            // SAFETY: The host context is live, and copies the record during the call.
            unsafe { callback(self.context, &raw const record) }
        });
    }
}
