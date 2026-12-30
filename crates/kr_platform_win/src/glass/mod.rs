//! Liquid glass under popups and slide-out chrome.
//!
//! The browser copies the part of its page that lies under the glass into a
//! texture. A thread of its own blurs that copy, bends it through the glass
//! and lights the glass's edge, and hands each surface's picture straight to
//! the compositor. The interface thread only says where glass lies.
//!
//! Where the page has no pixels, such as over the sidebar, the surface's
//! system material shows through, and so it does until the first picture and
//! after any failure.

mod gpu;
mod material;
mod page;
mod scene;
mod visual;
mod window_moves;
mod worker;

pub use material::GlassPreset;
pub use page::{PageCopy, SharedPage};
pub use scene::{PageRequest, RequestPage, register_browser_window, unregister_browser_window};

pub(crate) use material::GlassLook;
pub(crate) use scene::{GlassPlace, GlassSurface, reconcile, supported};

use windows::Win32::Foundation::HWND;
use worker::{Command, FrameId};

/// Takes a shared texture that will hold copies of `frame`'s page. `false`
/// means that the browser may offer it again.
///
/// # Safety
///
/// The handles in `page` are open in this process for the whole call.
#[must_use]
pub unsafe fn open_page(frame: HWND, page: SharedPage) -> bool {
    // SAFETY: Passed on to the caller.
    match unsafe { page::PageHandles::duplicate(page) } {
        Ok(handles) => worker::send(Command::OpenPage(FrameId::of(frame), handles)),
        Err(error) => {
            log::warn!("glass: the page's texture can't be shared: {error}");
            false
        }
    }
}

/// Takes a finished copy. After `true` its release fence will be signalled.
#[must_use]
pub fn take_page(frame: HWND, copy: PageCopy) -> bool {
    worker::send(Command::TakePage(FrameId::of(frame), copy))
}

/// Lets go of a shared texture.
pub fn close_page(frame: HWND, page: u64) {
    worker::send(Command::ClosePage(FrameId::of(frame), page));
}
