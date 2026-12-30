//! Copies of the page that the browser shares with the worker.
//!
//! The browser draws the page under the glass into one texture per area and
//! passes a fence value for each copy. The worker waits for it on the GPU,
//! takes its own copy and signals the browser's second fence, so neither side
//! ever waits on the CPU.

use std::os::windows::io::{AsRawHandle as _, BorrowedHandle, OwnedHandle};

use windows::{
    Win32::{
        Foundation::HANDLE,
        Graphics::Direct3D11::{
            ID3D11Device1, ID3D11Device5, ID3D11DeviceContext4, ID3D11Fence, ID3D11Texture2D,
        },
    },
    core::{Interface as _, Result},
};

use super::gpu::{Gpu, Page, required};

/// A shared texture that holds the page under the glass, as the browser
/// describes it. The handles stay the browser's.
#[derive(Clone, Copy, Debug)]
pub struct SharedPage {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub texture: usize,
    pub ready_fence: usize,
    pub release_fence: usize,
    /// What the texture covers, in DIPs of the browser window's client area.
    pub origin: [f32; 2],
    pub size: [f32; 2],
}

/// One finished copy in a shared texture.
#[derive(Clone, Copy, Debug)]
pub struct PageCopy {
    pub page: u64,
    /// What the ready fence reaches once the copy is complete.
    pub ready_value: u64,
    /// What to signal on the release fence once the texture is free again.
    pub release_value: u64,
}

/// This process's own handles to a shared page.
pub(super) struct PageHandles {
    pub(super) shared: SharedPage,
    texture: OwnedHandle,
    ready: OwnedHandle,
    release: OwnedHandle,
}

impl PageHandles {
    /// # Safety
    ///
    /// The handles in `shared` are open in this process for the whole call.
    pub(super) unsafe fn duplicate(shared: SharedPage) -> std::io::Result<Self> {
        let own = |handle: usize| {
            // SAFETY: The caller keeps the handle open for this call.
            let borrowed =
                unsafe { BorrowedHandle::borrow_raw(std::ptr::without_provenance_mut(handle)) };
            borrowed.try_clone_to_owned()
        };
        Ok(Self {
            shared,
            texture: own(shared.texture)?,
            ready: own(shared.ready_fence)?,
            release: own(shared.release_fence)?,
        })
    }
}

/// A shared page, opened on the worker's device.
pub(super) struct ImportedPage {
    texture: ID3D11Texture2D,
    ready: ID3D11Fence,
    release: ID3D11Fence,
    /// The worker's copy, which stays when the browser draws the next one.
    page: Page,
    /// Whether the worker's copy holds a page yet.
    filled: bool,
    /// The browser gave the texture up. Its last picture may still be on show.
    pub(super) closed: bool,
}

fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

impl ImportedPage {
    pub(super) fn open(gpu: &Gpu, handles: &PageHandles) -> Result<Self> {
        let device = gpu.device.cast::<ID3D11Device1>()?;
        let fences = gpu.device.cast::<ID3D11Device5>()?;
        // SAFETY: The handle is this process's own and names a shared texture.
        let texture = unsafe { device.OpenSharedResource1(raw(&handles.texture)) }?;
        let open = |handle: &OwnedHandle| {
            let mut fence: Option<ID3D11Fence> = None;
            // SAFETY: The handle is this process's own and names a shared fence.
            unsafe { fences.OpenSharedFence(raw(handle), &raw mut fence) }?;
            required(fence)
        };
        let shared = &handles.shared;
        Ok(Self {
            texture,
            ready: open(&handles.ready)?,
            release: open(&handles.release)?,
            page: gpu.page(shared.width, shared.height, shared.origin, shared.size)?,
            filled: false,
            closed: false,
        })
    }

    /// Takes the finished copy and gives the shared texture back.
    pub(super) fn take(&mut self, gpu: &Gpu, copy: PageCopy) -> Result<()> {
        let context = gpu.context.cast::<ID3D11DeviceContext4>()?;
        // SAFETY: The fence is live, and the GPU does the waiting.
        let waited = unsafe { context.Wait(&self.ready, copy.ready_value) };
        if waited.is_ok() {
            // SAFETY: Both textures have the same size and format.
            unsafe { context.CopyResource(&self.page.texture, &self.texture) };
            self.filled = true;
        }
        // The browser waits for this value, so it is signalled in any case.
        // SAFETY: The fence is live.
        unsafe { context.Signal(&self.release, copy.release_value) }?;
        waited
    }

    pub(super) fn page(&self) -> Option<&Page> {
        self.filled.then_some(&self.page)
    }
}
