//! Uploads a small retained sprite strip and runs its discrete playback in
//! Windows Composition on the same device as the owning GPUI window.

use std::{sync::Once, time::Duration};

use gpui::{ImageId, Window};
use kr_ui::{
    compositor_sprite::{CompositorSprite, SpritePlacement, SpriteSheet, SpriteTimeline},
    tokens::library::MEDIA_CONTROLS,
};
use windows::{
    Foundation::{
        Numerics::{Vector2, Vector3},
        TimeSpan,
    },
    UI::Composition::{
        AnimationController, AnimationIterationBehavior, AnimationStopBehavior, CompositionStretch,
        CompositionSurfaceBrush, ContainerVisual, InsetClip, SpriteVisual,
    },
    Win32::{
        Foundation::{E_INVALIDARG, E_POINTER},
        Graphics::{Direct3D11::ID3D11Device, Dxgi::IDXGISwapChain1},
        System::WinRT::Composition::ICompositorInterop,
    },
    core::{Error, IUnknown, Interface as _, Result, h},
};

pub(super) fn create() -> Box<dyn CompositorSprite> {
    Box::new(NativeSprite::default())
}

#[derive(Default)]
struct NativeSprite {
    tree: Option<SpriteTree>,
}

impl CompositorSprite for NativeSprite {
    fn update(
        &mut self,
        window: &Window,
        strip: &SpriteSheet,
        placement: SpritePlacement,
        timeline: SpriteTimeline,
    ) -> std::result::Result<(), String> {
        let composition = window
            .window_composition()
            .ok_or_else(|| "no system compositor for this window".to_owned())?;
        let mut result = Ok(());
        composition
            .update_system_visual_with_device(composition.base_surface(), |visual, device| {
                // SAFETY: GPUI lends both live COM interfaces during this
                // callback. QueryInterface retains the objects when needed.
                let parent = unsafe { IUnknown::from_raw_borrowed(&visual) };
                // SAFETY: The renderer lent this device interface alongside
                // its visual, with the same lifetime.
                let device = unsafe { IUnknown::from_raw_borrowed(&device) };
                result =
                    (|| {
                        let parent = parent.ok_or_else(|| Error::from_hresult(E_POINTER))?;
                        let parent = parent.cast::<ContainerVisual>()?;
                        let device = device.ok_or_else(|| Error::from_hresult(E_POINTER))?;
                        let device = device.cast::<ID3D11Device>()?;
                        if self.tree.as_ref().is_none_or(|tree| {
                            tree.parent != parent || tree.image != strip.image.id
                        }) {
                            self.tree = Some(SpriteTree::new(parent, &device, strip)?);
                        }
                        if let Some(tree) = self.tree.as_mut() {
                            tree.update(placement, window.scale_factor(), timeline)?;
                        }
                        Ok(())
                    })();
                Ok(())
            })
            .map_err(|error| error.to_string())?;
        result.map_err(|error: Error| error.to_string())?;
        static LOGGED: Once = Once::new();
        LOGGED.call_once(|| log::warn!("composition probe: retained playback notes attached"));
        Ok(())
    }

    fn stop(&mut self) {
        if let Some(tree) = self.tree.as_mut() {
            drop(tree.stop());
        }
    }
}

struct SpriteTree {
    parent: ContainerVisual,
    visual: SpriteVisual,
    brush: CompositionSurfaceBrush,
    inset: InsetClip,
    image: ImageId,
    tile: f32,
    scale: f32,
    placement: Option<SpritePlacement>,
    timeline: Option<SpriteTimeline>,
    _swap_chain: IDXGISwapChain1,
}

impl SpriteTree {
    fn new(parent: ContainerVisual, device: &ID3D11Device, strip: &SpriteSheet) -> Result<Self> {
        let compositor = parent.Compositor()?;
        let (swap_chain, tile) = upload(device, strip)?;
        let interop = compositor.cast::<ICompositorInterop>()?;
        // SAFETY: The chain was created for composition on the visual's
        // adapter and uses premultiplied color and flip-sequential buffers.
        let surface = unsafe { interop.CreateCompositionSurfaceForSwapChain(&swap_chain) }?;
        let brush = compositor.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::None)?;
        brush.SetHorizontalAlignmentRatio(0.0)?;
        brush.SetVerticalAlignmentRatio(0.0)?;
        let visual = compositor.CreateSpriteVisual()?;
        let inset = compositor.CreateInsetClip()?;
        visual.SetBrush(&brush)?;
        visual.SetClip(&inset)?;
        visual.SetOpacity(0.0)?;
        visual.SetIsHitTestVisible(false)?;
        visual.SetIsVisible(false)?;
        parent.Children()?.InsertAtTop(&visual)?;
        Ok(Self {
            parent,
            visual,
            brush,
            inset,
            image: strip.image.id,
            tile,
            scale: 1.0,
            placement: None,
            timeline: None,
            _swap_chain: swap_chain,
        })
    }

    fn stop(&mut self) -> Result<()> {
        self.timeline = None;
        self.visual.SetIsVisible(false)?;
        self.brush.StopAnimation(h!("Offset"))?;
        self.visual.StopAnimation(h!("Opacity"))
    }

    fn update(
        &mut self,
        placement: SpritePlacement,
        scale: f32,
        time: SpriteTimeline,
    ) -> Result<()> {
        let clip = placement.bounds.intersect(&placement.clip);
        if clip.is_empty() || time.period.is_zero() {
            return self.stop();
        }
        let bounds = placement.bounds;
        let width = f32::from(bounds.size.width) * scale;
        let height = f32::from(bounds.size.height) * scale;
        let art_size_changed = self.placement.is_none_or(|previous| {
            previous.bounds.size != bounds.size || self.scale.to_bits() != scale.to_bits()
        });
        if self.placement != Some(placement) || art_size_changed {
            self.visual.SetOffset(Vector3::new(
                f32::from(bounds.origin.x) * scale,
                f32::from(bounds.origin.y) * scale,
                0.0,
            ))?;
            self.visual.SetSize(Vector2::new(width, height))?;
            self.brush
                .SetScale(Vector2::new(width / self.tile, height / self.tile))?;
            self.inset
                .SetLeftInset(f32::from(clip.origin.x - bounds.origin.x) * scale)?;
            self.inset
                .SetTopInset(f32::from(clip.origin.y - bounds.origin.y) * scale)?;
            self.inset
                .SetRightInset(f32::from(bounds.right() - clip.right()) * scale)?;
            self.inset
                .SetBottomInset(f32::from(bounds.bottom() - clip.bottom()) * scale)?;
        }
        if art_size_changed
            || self.timeline.is_none_or(|previous| {
                previous.started != time.started || previous.period != time.period
            })
        {
            self.loop_strip(width, time)?;
        }
        if self.timeline != Some(time) {
            self.fade(time)?;
        }
        self.visual.SetIsVisible(true)?;
        self.timeline = Some(time);
        self.placement = Some(placement);
        self.scale = scale;
        Ok(())
    }

    fn loop_strip(&self, width: f32, time: SpriteTimeline) -> Result<()> {
        let compositor = self.visual.Compositor()?;
        let steps = compositor.CreateStepEasingFunctionWithStepCount(1)?;
        steps.SetIsInitialStepSingleFrame(false)?;
        steps.SetIsFinalStepSingleFrame(true)?;
        let anim = compositor.CreateVector2KeyFrameAnimation()?;
        anim.SetDuration(span(time.period)?)?;
        anim.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        let count = u16::try_from(MEDIA_CONTROLS.note_frames)
            .map_err(|_| Error::from_hresult(E_INVALIDARG))?;
        for index in 0..count {
            anim.InsertKeyFrameWithEasingFunction(
                f32::from(index) / f32::from(count),
                Vector2::new(-width * f32::from(index), 0.0),
                &steps,
            )?;
        }
        anim.InsertKeyFrame(1.0, Vector2::new(-width * f32::from(count - 1), 0.0))?;
        self.brush.StartAnimation(h!("Offset"), &anim)?;
        let elapsed = time.started.elapsed().as_secs_f32();
        let period = time.period.as_secs_f32();
        seek(
            &self.brush.TryGetAnimationController(h!("Offset"))?,
            (elapsed % period) / period,
        )
    }

    fn fade(&self, time: SpriteTimeline) -> Result<()> {
        let target = f32::from(u8::from(time.playing));
        let elapsed = time.fade_started.elapsed();
        self.visual.StopAnimation(h!("Opacity"))?;
        if elapsed >= time.fade {
            return self.visual.SetOpacity(target);
        }
        let compositor = self.visual.Compositor()?;
        let curve = compositor
            .CreateCubicBezierEasingFunction(Vector2::new(0.25, 0.1), Vector2::new(0.25, 1.0))?;
        let fade = compositor.CreateScalarKeyFrameAnimation()?;
        fade.InsertKeyFrame(0.0, time.from)?;
        fade.InsertKeyFrameWithEasingFunction(1.0, target, &curve)?;
        fade.SetDuration(span(time.fade)?)?;
        fade.SetStopBehavior(AnimationStopBehavior::SetToFinalValue)?;
        self.visual.SetOpacity(target)?;
        self.visual.StartAnimation(h!("Opacity"), &fade)?;
        seek(
            &self.visual.TryGetAnimationController(h!("Opacity"))?,
            elapsed.as_secs_f32() / time.fade.as_secs_f32(),
        )
    }
}

impl Drop for SpriteTree {
    fn drop(&mut self) {
        drop(self.stop());
        drop(
            self.parent
                .Children()
                .and_then(|children| children.Remove(&self.visual)),
        );
    }
}

fn span(duration: Duration) -> Result<TimeSpan> {
    Ok(TimeSpan {
        duration: i64::try_from((duration.as_nanos() / 100).max(1))
            .map_err(|_| Error::from_hresult(E_INVALIDARG))?,
    })
}

fn seek(controller: &AnimationController, progress: f32) -> Result<()> {
    controller.Pause()?;
    let sought = controller.SetProgress(progress);
    let resumed = controller.Resume();
    sought.and(resumed)
}

fn upload(device: &ID3D11Device, strip: &SpriteSheet) -> Result<(IDXGISwapChain1, f32)> {
    let size = strip.image.size(0);
    let width = u32::try_from(size.width.0).map_err(|_| Error::from_hresult(E_INVALIDARG))?;
    let height = u16::try_from(size.height.0).map_err(|_| Error::from_hresult(E_INVALIDARG))?;
    let frames =
        u32::try_from(MEDIA_CONTROLS.note_frames).map_err(|_| Error::from_hresult(E_INVALIDARG))?;
    if width != u32::from(height) * frames {
        return Err(Error::from_hresult(E_INVALIDARG));
    }
    let chain = crate::composition_bitmap::upload(device, width, u32::from(height), &strip.bgra)?;
    Ok((chain, f32::from(height)))
}
