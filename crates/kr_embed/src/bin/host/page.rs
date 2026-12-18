//! Render the mock page as a topmost DirectComposition target.

#![expect(
    unsafe_code,
    reason = "Direct3D and DirectComposition bindings require FFI calls"
)]

use std::io;

use windows::{
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::{
                D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
                ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
            },
            DirectComposition::{
                DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget,
            },
            Dxgi::{
                Common::{DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
                CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, DXGI_PRESENT, DXGI_SCALING_STRETCH,
                DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISwapChain1,
            },
        },
    },
    core::Interface as _,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(super) struct Page {
    // Release the target before its device and the swap chain with its content.
    _target: IDCompositionTarget,
    _composition: IDCompositionDevice,
    swap_chain: IDXGISwapChain1,
    context: ID3D11DeviceContext,
    device: ID3D11Device,
    size: (u32, u32),
}

impl Page {
    pub(super) fn new(hwnd: HWND) -> Result<Self> {
        let mut device = None;
        let mut context = None;
        // SAFETY: Both out slots are writable and D3D owns the returned interfaces.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&raw mut device),
                None,
                Some(&raw mut context),
            )
        }?;
        let device = device.ok_or_else(|| io::Error::other("D3D11 did not return a device"))?;
        let context = context.ok_or_else(|| io::Error::other("D3D11 did not return a context"))?;
        let dxgi: IDXGIDevice = device.cast()?;
        // SAFETY: Required DirectX and composition interfaces are initialized on this STA.
        let factory: IDXGIFactory2 = unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)) }?;
        let description = DXGI_SWAP_CHAIN_DESC1 {
            Width: 1,
            Height: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            ..Default::default()
        };
        // SAFETY: The descriptor matches a composition swap chain on this D3D device.
        let swap_chain = unsafe {
            factory.CreateSwapChainForComposition(&device, &raw const description, None)
        }?;
        // SAFETY: The DXGI device is available for the full lifetime of the composition target.
        let composition: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi) }?;
        // SAFETY: The host owns this live page child and its UI thread.
        let target = unsafe { composition.CreateTargetForHwnd(hwnd, true) }?;
        // SAFETY: The visual belongs to this composition device and thread.
        let visual = unsafe { composition.CreateVisual() }?;
        // SAFETY: Associate this composition swap chain with this visual.
        unsafe { visual.SetContent(&swap_chain) }?;
        // SAFETY: The visual and target share the same composition device.
        unsafe { target.SetRoot(&visual) }?;
        // SAFETY: Device setup is complete and can be committed.
        unsafe { composition.Commit() }?;
        let result = Self {
            _target: target,
            _composition: composition,
            swap_chain,
            context,
            device,
            size: (1, 1),
        };
        result.paint()?;
        Ok(result)
    }

    pub(super) fn resize(&mut self, width: i32, height: i32) -> Result<()> {
        let size = (u32::try_from(width.max(1))?, u32::try_from(height.max(1))?);
        if size == self.size {
            return Ok(());
        }
        // SAFETY: Backbuffer and view references are local to paint() and have been released.
        unsafe {
            self.swap_chain.ResizeBuffers(
                2,
                size.0,
                size.1,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_SWAP_CHAIN_FLAG(0),
            )
        }?;
        self.size = size;
        self.paint()
    }

    fn paint(&self) -> Result<()> {
        // SAFETY: This is buffer zero of a live two-buffer swap chain.
        let buffer: ID3D11Texture2D = unsafe { self.swap_chain.GetBuffer(0) }?;
        let mut view = None;
        // SAFETY: The texture belongs to this device and the view out slot is writable.
        unsafe {
            self.device
                .CreateRenderTargetView(&buffer, None, Some(&raw mut view))
        }?;
        let view =
            view.ok_or_else(|| io::Error::other("D3D11 did not return a page render target view"))?;
        // SAFETY: The render view and immediate context share the same device.
        unsafe {
            self.context
                .ClearRenderTargetView(&view, &[0.09, 0.27, 0.48, 1.0]);
        };
        // SAFETY: The clear writes were queued on the swap chain's device before presentation.
        unsafe { self.swap_chain.Present(0, DXGI_PRESENT(0)) }.ok()?;
        Ok(())
    }
}
