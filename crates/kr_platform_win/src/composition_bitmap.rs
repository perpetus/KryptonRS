//! One-time BGRA uploads for small retained native composition visuals.

use windows::{
    Win32::{
        Foundation::E_INVALIDARG,
        Graphics::{
            Direct3D11::{ID3D11Device, ID3D11Texture2D},
            Dxgi::{
                Common::{
                    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
                },
                DXGI_PRESENT_DO_NOT_WAIT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
                DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice,
                IDXGIFactory2, IDXGISwapChain1,
            },
        },
    },
    core::{Error, Interface as _, Result},
};

pub(super) fn upload(
    device: &ID3D11Device,
    width: u32,
    height: u32,
    bgra: &[u8],
) -> Result<IDXGISwapChain1> {
    let pitch = width
        .checked_mul(4)
        .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
    let expected = usize::try_from(u64::from(pitch) * u64::from(height))
        .map_err(|_| Error::from_hresult(E_INVALIDARG))?;
    if width == 0 || height == 0 || bgra.len() != expected {
        return Err(Error::from_hresult(E_INVALIDARG));
    }
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: width,
        Height: height,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 2,
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
        AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
        ..Default::default()
    };
    let dxgi = device.cast::<IDXGIDevice>()?;
    // SAFETY: The adapter and factory are obtained from the live GPUI device.
    let adapter = unsafe { dxgi.GetAdapter() }?;
    // SAFETY: Querying the adapter for its DXGI factory retains the result.
    let factory = unsafe { adapter.GetParent::<IDXGIFactory2>() }?;
    // SAFETY: The supplied device owns this factory's adapter. The descriptor
    // specifies a composition flip chain without an output restriction.
    let swap_chain =
        unsafe { factory.CreateSwapChainForComposition(device, &raw const desc, None) }?;
    // SAFETY: The new chain has two BGRA buffers, including index zero.
    let texture = unsafe { swap_chain.GetBuffer::<ID3D11Texture2D>(0) }?;
    // SAFETY: GPUI owns the device on this UI thread and no scene is leased.
    let context = unsafe { device.GetImmediateContext() }?;
    // SAFETY: Pitch and total length were checked for this BGRA buffer. D3D
    // copies the bytes before returning and does not retain the pointer.
    unsafe { context.UpdateSubresource(&texture, 0, None, bgra.as_ptr().cast(), pitch, 0) };
    // SAFETY: The upload is queued on the same immediate device context.
    // The first buffer is presented once and then used as retained content.
    unsafe { swap_chain.Present(0, DXGI_PRESENT_DO_NOT_WAIT) }.ok()?;
    Ok(swap_chain)
}
