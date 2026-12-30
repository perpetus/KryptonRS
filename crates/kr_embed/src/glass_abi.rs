//! Live copies of the page for liquid glass.
//!
//! The browser may call these during the request that asked for a copy, while
//! the app is busy, so they go straight to the glass worker.

#![expect(
    unsafe_code,
    reason = "reads size-prefixed glass records and passes on their handles"
)]

use std::{ffi::c_void, rc::Rc};

use gpui::App;
use kr_abi_types::{
    KrGlassBackdropFrame, KrGlassBackdropResource, KrGlassResourceKind_KR_GLASS_D3D11_BGRA8,
    KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_ERR_PLATFORM, KrResult_KR_OK,
    KrShellUI,
};
use kr_platform_win::glass::{self, PageCopy, SharedPage};

use crate::{
    abi_input::{Record, field, rect},
    browser_abi::BrowserCallbacks,
    platform::NativeWindow,
    shell::with_result,
};

pub(super) fn install(ui: &mut KrShellUI) {
    ui.register_glass_backdrop = Some(register);
    ui.submit_glass_backdrop = Some(submit);
    ui.drop_glass_backdrop = Some(release);
}

/// Lets glass over `frame` ask the browser for the page beneath it.
pub(super) fn share_page(frame: NativeWindow, host: &Rc<BrowserCallbacks>, cx: &mut App) {
    if host.shares_page() {
        let host = Rc::clone(host);
        glass::register_browser_window(
            frame,
            Rc::new(move |request, cx| host.request_glass_backdrop(request, cx)),
            cx,
        );
    }
}

pub(super) fn stop_sharing_page(frame: NativeWindow, cx: &mut App) {
    glass::unregister_browser_window(frame, cx);
}

unsafe extern "C" fn register(
    handle: *mut c_void,
    input: *const KrGlassBackdropResource,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the record readable for this call.
        let Some(page) = (unsafe { read_page(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        // SAFETY: The host keeps the record's handles open for this call.
        result(unsafe { glass::open_page(shell.frame(), page) })
    })
}

unsafe extern "C" fn submit(handle: *mut c_void, input: *const KrGlassBackdropFrame) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the record readable for this call.
        let Some(copy) = (unsafe { read_copy(input) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        result(glass::take_page(shell.frame(), copy))
    })
}

extern "C" fn release(handle: *mut c_void, page: u64) -> KrResult {
    with_result(handle, |shell| {
        glass::close_page(shell.frame(), page);
        KrResult_KR_OK
    })
}

const fn result(taken: bool) -> KrResult {
    if taken {
        KrResult_KR_OK
    } else {
        KrResult_KR_ERR_PLATFORM
    }
}

unsafe fn read_page(input: *const KrGlassBackdropResource) -> Option<SharedPage> {
    // SAFETY: The host supplies a readable size prefix.
    let row = unsafe { Record::new(input) }?;
    let kind = field!(row, KrGlassBackdropResource, kind)?;
    if kind != KrGlassResourceKind_KR_GLASS_D3D11_BGRA8.cast_unsigned() {
        return None;
    }
    let bounds = rect(field!(row, KrGlassBackdropResource, bounds)?)?;
    let page = SharedPage {
        id: field!(row, KrGlassBackdropResource, id)?,
        width: field!(row, KrGlassBackdropResource, width)?,
        height: field!(row, KrGlassBackdropResource, height)?,
        texture: field!(row, KrGlassBackdropResource, texture)?,
        ready_fence: field!(row, KrGlassBackdropResource, ready_fence)?,
        release_fence: field!(row, KrGlassBackdropResource, release_fence)?,
        origin: [bounds.x, bounds.y],
        size: [bounds.width, bounds.height],
    };
    let filled = page.id != 0
        && page.width != 0
        && page.height != 0
        && page.texture != 0
        && page.ready_fence != 0
        && page.release_fence != 0
        && bounds.width > 0.0
        && bounds.height > 0.0;
    filled.then_some(page)
}

unsafe fn read_copy(input: *const KrGlassBackdropFrame) -> Option<PageCopy> {
    // SAFETY: The host supplies a readable size prefix.
    let row = unsafe { Record::new(input) }?;
    Some(PageCopy {
        page: field!(row, KrGlassBackdropFrame, resource_id)?,
        ready_value: field!(row, KrGlassBackdropFrame, ready_value)?,
        release_value: field!(row, KrGlassBackdropFrame, release_value)?,
    })
}
