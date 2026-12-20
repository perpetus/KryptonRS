//! Fades two opaque rasterized workspace backdrops underneath the GPUI scene.

use std::time::{Duration, Instant};

use gpui::{ImageId, Window};
use kr_ui::{
    compositor_backdrop::{BackdropBitmap, BackdropBlend, CompositorBackdrop},
    tokens::motion::critical_spring,
};
use windows::{
    Foundation::{
        Numerics::{Vector2, Vector3},
        TimeSpan,
    },
    UI::Composition::{AnimationStopBehavior, CompositionStretch, ContainerVisual, SpriteVisual},
    Win32::{
        Foundation::{E_INVALIDARG, E_POINTER},
        Graphics::{Direct3D11::ID3D11Device, Dxgi::IDXGISwapChain1},
        System::WinRT::Composition::ICompositorInterop,
    },
    core::{Error, IUnknown, Interface as _, Result, h},
};

pub(super) fn create() -> Box<dyn CompositorBackdrop> {
    Box::new(NativeBackdrop::default())
}

#[derive(Default)]
struct NativeBackdrop {
    tree: Option<GradientTree>,
}

impl CompositorBackdrop for NativeBackdrop {
    fn update(
        &mut self,
        window: &Window,
        blend: &BackdropBlend,
    ) -> std::result::Result<(), String> {
        let composition = window
            .window_composition()
            .ok_or("window has no retained composition")?;
        let mut result = Ok(());
        composition
            .update_system_visual_with_device(composition.base_surface(), |parent, device| {
                // SAFETY: GPUI lends this visual for the duration of the callback.
                let parent = unsafe { IUnknown::from_raw_borrowed(&parent) };
                // SAFETY: GPUI lends the D3D device alongside its visual.
                let device = unsafe { IUnknown::from_raw_borrowed(&device) };
                result = (|| {
                    let parent = parent
                        .ok_or_else(|| Error::from_hresult(E_POINTER))?
                        .cast::<ContainerVisual>()?;
                    let device = device
                        .ok_or_else(|| Error::from_hresult(E_POINTER))?
                        .cast::<ID3D11Device>()?;
                    if self.tree.as_ref().is_none_or(|tree| tree.parent != parent) {
                        self.tree = Some(GradientTree::new(parent)?);
                    }
                    if let Some(tree) = self.tree.as_mut() {
                        tree.update(&device, blend, window.scale_factor())?;
                    }
                    Ok(())
                })();
                Ok(())
            })
            .map_err(|error| error.to_string())?;
        result.map_err(|error: Error| error.to_string())
    }
}

struct GradientTree {
    parent: ContainerVisual,
    root: ContainerVisual,
    previous: Option<BitmapVisual>,
    target: Option<BitmapVisual>,
    timeline: Option<(Instant, Duration, f32)>,
}

impl GradientTree {
    fn new(parent: ContainerVisual) -> Result<Self> {
        let compositor = parent.Compositor()?;
        let root = compositor.CreateContainerVisual()?;
        root.SetIsHitTestVisible(false)?;
        root.SetClip(&compositor.CreateInsetClip()?)?;
        parent.Children()?.InsertAtBottom(&root)?;
        Ok(Self {
            parent,
            root,
            previous: None,
            target: None,
            timeline: None,
        })
    }

    fn update(&mut self, device: &ID3D11Device, blend: &BackdropBlend, scale: f32) -> Result<()> {
        self.root.SetSize(Vector2::new(
            f32::from(blend.viewport.width) * scale,
            f32::from(blend.viewport.height) * scale,
        ))?;
        if self
            .previous
            .as_ref()
            .is_some_and(|old| old.id == blend.target.image.id)
        {
            std::mem::swap(&mut self.previous, &mut self.target);
        }
        let compositor = self.root.Compositor()?;
        let children = self.root.Children()?;
        let order_changed =
            BitmapVisual::ensure(
                &mut self.previous,
                &compositor,
                device,
                &blend.previous,
                scale,
            )? | BitmapVisual::ensure(&mut self.target, &compositor, device, &blend.target, scale)?;
        let old = self
            .previous
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let new = self
            .target
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let timing = (blend.started, blend.duration, blend.from);
        if order_changed || self.timeline != Some(timing) {
            children.RemoveAll()?;
            children.InsertAtTop(&old.visual)?;
            children.InsertAtTop(&new.visual)?;
            old.visual.StopAnimation(h!("Opacity"))?;
            old.visual.SetOpacity(1.0)?;
            new.visual.StopAnimation(h!("Opacity"))?;
            new.visual.SetOpacity(1.0)?;
            let elapsed = blend.started.elapsed();
            if elapsed < blend.duration {
                let fade = compositor.CreateScalarKeyFrameAnimation()?;
                let ease = compositor.CreateLinearEasingFunction()?;
                for index in 0_u16..=32 {
                    let key = f32::from(index) / 32.0;
                    let opacity = blend.from + (1.0 - blend.from) * critical_spring(key);
                    fade.InsertKeyFrameWithEasingFunction(key, opacity, &ease)?;
                }
                fade.SetDuration(TimeSpan {
                    duration: i64::try_from((blend.duration.as_nanos() / 100).max(1))
                        .map_err(|_| Error::from_hresult(E_INVALIDARG))?,
                })?;
                fade.SetStopBehavior(AnimationStopBehavior::SetToFinalValue)?;
                new.visual.StartAnimation(h!("Opacity"), &fade)?;
                let playback = new.visual.TryGetAnimationController(h!("Opacity"))?;
                playback.Pause()?;
                let result =
                    playback.SetProgress(elapsed.as_secs_f32() / blend.duration.as_secs_f32());
                let resumed = playback.Resume();
                result.and(resumed)?;
            }
            self.timeline = Some(timing);
        }
        Ok(())
    }
}

impl Drop for GradientTree {
    fn drop(&mut self) {
        drop(
            self.parent
                .Children()
                .and_then(|children| children.Remove(&self.root)),
        );
    }
}

struct BitmapVisual {
    visual: SpriteVisual,
    id: ImageId,
    _swap_chain: IDXGISwapChain1,
}

impl BitmapVisual {
    fn ensure(
        slot: &mut Option<Self>,
        compositor: &windows::UI::Composition::Compositor,
        device: &ID3D11Device,
        frame: &BackdropBitmap,
        scale: f32,
    ) -> Result<bool> {
        let replaced = slot
            .as_ref()
            .is_none_or(|current| current.id != frame.image.id);
        if replaced {
            let size = frame.image.size(0);
            let width =
                u32::try_from(size.width.0).map_err(|_| Error::from_hresult(E_INVALIDARG))?;
            let height =
                u32::try_from(size.height.0).map_err(|_| Error::from_hresult(E_INVALIDARG))?;
            if u64::from(width) * u64::from(height) > 2_097_152 {
                return Err(Error::from_hresult(E_INVALIDARG));
            }
            let bgra = frame
                .image
                .as_bytes(0)
                .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
            // Workspace gradient rasters are opaque BGRA. Their source and
            // premultiplied pixel values are identical.
            let swap_chain = crate::composition_bitmap::upload(device, width, height, bgra)?;
            let interop = compositor.cast::<ICompositorInterop>()?;
            // SAFETY: The chain matches the visual's adapter and format.
            let surface = unsafe { interop.CreateCompositionSurfaceForSwapChain(&swap_chain) }?;
            let brush = compositor.CreateSurfaceBrushWithSurface(&surface)?;
            brush.SetStretch(CompositionStretch::Fill)?;
            let visual = compositor.CreateSpriteVisual()?;
            visual.SetIsHitTestVisible(false)?;
            visual.SetBrush(&brush)?;
            *slot = Some(Self {
                visual,
                id: frame.image.id,
                _swap_chain: swap_chain,
            });
        }
        if let Some(layer) = slot {
            let bounds = frame.bounds;
            layer.visual.SetOffset(Vector3::new(
                f32::from(bounds.origin.x) * scale,
                f32::from(bounds.origin.y) * scale,
                0.0,
            ))?;
            layer.visual.SetSize(Vector2::new(
                f32::from(bounds.size.width) * scale,
                f32::from(bounds.size.height) * scale,
            ))?;
        }
        Ok(replaced)
    }
}
