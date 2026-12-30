//! The Direct3D device of the glass worker and its drawing passes.
//!
//! A surface takes three passes: the page under it is blurred across, then
//! down, and the glass is drawn over the result.

use std::{ffi::c_void, mem::size_of};

use windows::{
    Win32::{
        Foundation::{E_FAIL, HMODULE, LUID},
        Graphics::{
            Direct3D::{
                D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
                D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
            },
            Direct3D11::{
                D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
                D3D11_BUFFER_DESC, D3D11_COMPARISON_NEVER, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_SAMPLER_DESC, D3D11_SDK_VERSION,
                D3D11_TEXTURE_ADDRESS_BORDER, D3D11_TEXTURE_ADDRESS_CLAMP,
                D3D11_TEXTURE_ADDRESS_MODE, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
                D3D11_VIEWPORT, D3D11CreateDevice, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext,
                ID3D11PixelShader, ID3D11RenderTargetView, ID3D11SamplerState,
                ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
            },
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
                IDXGIDevice,
            },
        },
    },
    core::{Error, Interface as _, Result},
};

use super::material::{
    BlurConstants, GlassConstants, GlassGeometry, GlassLook, PagePlacement, blur_kernel,
    blur_spacing,
};

const COVER_VERTEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/glass_cover_vs.cso"));
const BLUR_FRAGMENT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/glass_blur_ps.cso"));
const GLASS_FRAGMENT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/glass_ps.cso"));

/// Textures grow in these steps, so a surface that changes its size as it
/// opens doesn't allocate for each frame.
pub(super) const SIZE_STEP: u32 = 64;

pub(super) fn round_up(length: u32) -> u32 {
    length.max(1).next_multiple_of(SIZE_STEP)
}

/// The page under a browser window.
pub(super) struct Page {
    pub(super) texture: ID3D11Texture2D,
    pub(super) view: ID3D11ShaderResourceView,
    /// What the texture covers, in DIPs of the window's client area.
    pub(super) origin: [f32; 2],
    pub(super) size: [f32; 2],
}

/// A texture that one pass draws and the next one reads.
struct Layer {
    view: ID3D11ShaderResourceView,
    target: ID3D11RenderTargetView,
}

struct Scratch {
    width: u32,
    height: u32,
    across: Layer,
    down: Layer,
}

pub(super) struct Gpu {
    pub(super) device: ID3D11Device,
    pub(super) context: ID3D11DeviceContext,
    cover: ID3D11VertexShader,
    blur: ID3D11PixelShader,
    glass: ID3D11PixelShader,
    blur_constants: ID3D11Buffer,
    glass_constants: ID3D11Buffer,
    border: ID3D11SamplerState,
    clamp: ID3D11SamplerState,
    kernel: (f32, [[f32; 4]; 5]),
    scratch: Option<Scratch>,
}

pub(super) fn required<T>(value: Option<T>) -> Result<T> {
    value.ok_or_else(|| Error::from_hresult(E_FAIL))
}

impl Gpu {
    pub(super) fn new() -> Result<Self> {
        let mut device = None;
        let mut context = None;
        // SAFETY: Both outputs outlive the call, which picks the default adapter.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&raw mut device),
                None,
                Some(&raw mut context),
            )
        }?;
        let device: ID3D11Device = required(device)?;
        let context = required(context)?;
        let mut cover = None;
        // SAFETY: The bytecode is a compiled vertex shader, and the output outlives the call.
        unsafe { device.CreateVertexShader(COVER_VERTEX, None, Some(&raw mut cover)) }?;
        let blur = pixel_shader(&device, BLUR_FRAGMENT)?;
        let glass = pixel_shader(&device, GLASS_FRAGMENT)?;
        Ok(Self {
            cover: required(cover)?,
            blur,
            glass,
            blur_constants: constant_buffer(&device, size_of::<BlurConstants>())?,
            glass_constants: constant_buffer(&device, size_of::<GlassConstants>())?,
            border: sampler(&device, D3D11_TEXTURE_ADDRESS_BORDER)?,
            clamp: sampler(&device, D3D11_TEXTURE_ADDRESS_CLAMP)?,
            kernel: blur_kernel(),
            scratch: None,
            device,
            context,
        })
    }

    /// The adapter as the browser names it: the high and the low half of its LUID.
    pub(super) fn adapter(&self) -> Result<u64> {
        let dxgi = self.device.cast::<IDXGIDevice>()?;
        // SAFETY: The device is live, and the call returns its own adapter.
        let adapter = unsafe { dxgi.GetAdapter() }?;
        // SAFETY: The description is returned by value.
        let LUID { LowPart, HighPart } = unsafe { adapter.GetDesc() }?.AdapterLuid;
        Ok(u64::from(LowPart) | (u64::from(HighPart.cast_unsigned()) << 32))
    }

    /// A texture that holds the browser's copy of a page.
    pub(super) fn page(
        &self,
        width: u32,
        height: u32,
        origin: [f32; 2],
        size: [f32; 2],
    ) -> Result<Page> {
        let texture = self.texture(width, height, D3D11_BIND_SHADER_RESOURCE.0)?;
        let view = self.read_view(&texture)?;
        Ok(Page {
            texture,
            view,
            origin,
            size,
        })
    }

    fn texture(&self, width: u32, height: u32, bind: i32) -> Result<ID3D11Texture2D> {
        let description = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: bind.cast_unsigned(),
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut texture = None;
        // SAFETY: The description is complete, and the output outlives the call.
        unsafe {
            self.device
                .CreateTexture2D(&raw const description, None, Some(&raw mut texture))
        }?;
        required(texture)
    }

    fn read_view(&self, texture: &ID3D11Texture2D) -> Result<ID3D11ShaderResourceView> {
        let mut view = None;
        // SAFETY: The texture belongs to this device and may be read by shaders.
        unsafe {
            self.device
                .CreateShaderResourceView(texture, None, Some(&raw mut view))
        }?;
        required(view)
    }

    pub(super) fn target(&self, texture: &ID3D11Texture2D) -> Result<ID3D11RenderTargetView> {
        let mut target = None;
        // SAFETY: The texture belongs to this device and may be drawn to.
        unsafe {
            self.device
                .CreateRenderTargetView(texture, None, Some(&raw mut target))
        }?;
        required(target)
    }

    fn layer(&self, width: u32, height: u32) -> Result<Layer> {
        let texture = self.texture(
            width,
            height,
            D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0,
        )?;
        Ok(Layer {
            view: self.read_view(&texture)?,
            target: self.target(&texture)?,
        })
    }

    fn scratch(&mut self, width: u32, height: u32) -> Result<&Scratch> {
        let fits = self
            .scratch
            .as_ref()
            .is_some_and(|scratch| scratch.width >= width && scratch.height >= height);
        if !fits {
            let (old_width, old_height) = self
                .scratch
                .take()
                .map_or((0, 0), |old| (old.width, old.height));
            let (width, height) = (
                round_up(width).max(old_width),
                round_up(height).max(old_height),
            );
            self.scratch = Some(Scratch {
                width,
                height,
                across: self.layer(width, height)?,
                down: self.layer(width, height)?,
            });
        }
        self.scratch
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_FAIL))
    }

    /// Lets go of what only drawing needs.
    pub(super) fn trim(&mut self) {
        self.scratch = None;
    }

    /// Draws one surface over `page` into the top left of `target`, which is
    /// `target_size` pixels large and is transparent outside the surface.
    pub(super) fn draw(
        &mut self,
        page: &Page,
        geometry: &GlassGeometry,
        look: GlassLook,
        target: &ID3D11RenderTargetView,
        target_size: (u32, u32),
    ) -> Result<()> {
        let scale = geometry.scale;
        let margin = (look.preset.sampling_margin() * scale).ceil();
        let margin_pixels = pixels(margin);
        let used = (
            geometry.width + 2 * margin_pixels,
            geometry.height + 2 * margin_pixels,
        );
        let context = self.context.clone();
        let kernel = self.kernel;
        let spacing = blur_spacing(look, scale);
        let scratch = self.scratch(used.0, used.1)?;
        let allocated = [scratch.width as f32, scratch.height as f32];
        let used_size = [used.0 as f32, used.1 as f32];
        let (across, down) = (
            (scratch.across.view.clone(), scratch.across.target.clone()),
            (scratch.down.view.clone(), scratch.down.target.clone()),
        );

        self.bind_common(&context);
        let on_page = |length: f32, axis: fn([f32; 2]) -> f32| length / scale / axis(page.size);
        self.blur_pass(
            &context,
            &page.view,
            &across.1,
            used,
            &BlurConstants {
                source_origin: [
                    ((geometry.x - margin) / scale - first(page.origin)) / first(page.size),
                    ((geometry.y - margin) / scale - second(page.origin)) / second(page.size),
                ],
                source_size: [
                    on_page(first(used_size), first),
                    on_page(second(used_size), second),
                ],
                kernel_step: [on_page(spacing, first), 0.0],
                center_weight: kernel.0,
                unused: 0.0,
                // The page's texture is full, and beyond it lies nothing.
                source_minimum: [f32::MIN; 2],
                source_maximum: [f32::MAX; 2],
                pairs: kernel.1,
            },
        );
        let texel = [first(allocated).recip(), second(allocated).recip()];
        let minimum = [first(texel) * 0.5, second(texel) * 0.5];
        let maximum = [
            (first(used_size) - 0.5) * first(texel),
            (second(used_size) - 0.5) * second(texel),
        ];
        self.blur_pass(
            &context,
            &across.0,
            &down.1,
            used,
            &BlurConstants {
                source_origin: [0.0, 0.0],
                source_size: [
                    first(used_size) * first(texel),
                    second(used_size) * second(texel),
                ],
                kernel_step: [0.0, spacing * second(texel)],
                center_weight: kernel.0,
                unused: 0.0,
                source_minimum: minimum,
                source_maximum: maximum,
                pairs: kernel.1,
            },
        );

        let constants = GlassConstants::new(
            look,
            geometry,
            PagePlacement {
                origin: [margin * first(texel), margin * second(texel)],
                texel,
                minimum,
                maximum,
            },
        );
        write_constants(&context, &self.glass_constants, &constants);
        self.pass(
            &context,
            &self.glass,
            &self.clamp,
            &self.glass_constants,
            &down.0,
            target,
            target_size,
        );
        // Neither the page nor the output may stay bound: the next frame
        // writes the one and the compositor reads the other.
        // SAFETY: Unbinding takes empty slots only.
        unsafe { context.PSSetShaderResources(0, Some(&[None])) };
        // SAFETY: As above.
        unsafe { context.OMSetRenderTargets(None, None) };
        Ok(())
    }

    fn bind_common(&self, context: &ID3D11DeviceContext) {
        // SAFETY: The pipeline takes a list of vertices without a buffer.
        unsafe { context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST) };
        // SAFETY: The shader belongs to this context's device.
        unsafe { context.VSSetShader(&self.cover, None) };
    }

    fn blur_pass(
        &self,
        context: &ID3D11DeviceContext,
        source: &ID3D11ShaderResourceView,
        target: &ID3D11RenderTargetView,
        size: (u32, u32),
        constants: &BlurConstants,
    ) {
        write_constants(context, &self.blur_constants, constants);
        self.pass(
            context,
            &self.blur,
            &self.border,
            &self.blur_constants,
            source,
            target,
            size,
        );
    }

    #[expect(
        clippy::too_many_arguments,
        clippy::unused_self,
        reason = "one call holds the whole pipeline state of a pass"
    )]
    fn pass(
        &self,
        context: &ID3D11DeviceContext,
        shader: &ID3D11PixelShader,
        sampler: &ID3D11SamplerState,
        constants: &ID3D11Buffer,
        source: &ID3D11ShaderResourceView,
        target: &ID3D11RenderTargetView,
        size: (u32, u32),
    ) {
        let viewport = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: size.0 as f32,
            Height: size.1 as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        // SAFETY: Unbinds the last pass's source, which may be this pass's target.
        unsafe { context.PSSetShaderResources(0, Some(&[None])) };
        // SAFETY: The target belongs to this context's device.
        unsafe { context.OMSetRenderTargets(Some(&[Some(target.clone())]), None) };
        // SAFETY: The viewport lies inside the target.
        unsafe { context.RSSetViewports(Some(&[viewport])) };
        // SAFETY: All of these belong to this context's device.
        unsafe { context.PSSetShader(shader, None) };
        // SAFETY: As above.
        unsafe { context.PSSetSamplers(0, Some(&[Some(sampler.clone())])) };
        // SAFETY: As above.
        unsafe { context.PSSetConstantBuffers(0, Some(&[Some(constants.clone())])) };
        // SAFETY: As above.
        unsafe { context.PSSetShaderResources(0, Some(&[Some(source.clone())])) };
        // SAFETY: The vertex shader makes the triangle from three vertex numbers.
        unsafe { context.Draw(3, 0) };
    }
}

const fn first(pair: [f32; 2]) -> f32 {
    let [value, _] = pair;
    value
}

const fn second(pair: [f32; 2]) -> f32 {
    let [_, value] = pair;
    value
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a rounded, small and positive length"
)]
const fn pixels(length: f32) -> u32 {
    length as u32
}

fn pixel_shader(device: &ID3D11Device, code: &[u8]) -> Result<ID3D11PixelShader> {
    let mut shader = None;
    // SAFETY: The bytecode is a compiled pixel shader, and the output outlives the call.
    unsafe { device.CreatePixelShader(code, None, Some(&raw mut shader)) }?;
    required(shader)
}

fn constant_buffer(device: &ID3D11Device, size: usize) -> Result<ID3D11Buffer> {
    let description = D3D11_BUFFER_DESC {
        ByteWidth: u32::try_from(size).unwrap_or(0),
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0.cast_unsigned(),
        CPUAccessFlags: 0,
        MiscFlags: 0,
        StructureByteStride: 0,
    };
    let mut buffer = None;
    // SAFETY: The description is complete, and the output outlives the call.
    unsafe { device.CreateBuffer(&raw const description, None, Some(&raw mut buffer)) }?;
    required(buffer)
}

fn write_constants<T: Copy>(context: &ID3D11DeviceContext, buffer: &ID3D11Buffer, value: &T) {
    // SAFETY: The buffer was made for a `T`, and the call copies it.
    unsafe {
        context.UpdateSubresource(
            buffer,
            0,
            None,
            std::ptr::from_ref(value).cast::<c_void>(),
            0,
            0,
        );
    };
}

fn sampler(
    device: &ID3D11Device,
    address: D3D11_TEXTURE_ADDRESS_MODE,
) -> Result<ID3D11SamplerState> {
    let description = D3D11_SAMPLER_DESC {
        Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
        AddressU: address,
        AddressV: address,
        AddressW: address,
        MipLODBias: 0.0,
        MaxAnisotropy: 1,
        ComparisonFunc: D3D11_COMPARISON_NEVER,
        BorderColor: [0.0; 4],
        MinLOD: 0.0,
        MaxLOD: 0.0,
    };
    let mut state = None;
    // SAFETY: The description is complete, and the output outlives the call.
    unsafe { device.CreateSamplerState(&raw const description, Some(&raw mut state)) }?;
    required(state)
}
