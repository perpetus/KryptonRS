//! The composition visual that shows a surface's glass.
//!
//! It lies in a visual that belongs to the surface's owner, which clips it,
//! moves it and takes it along when a popup closes.

use windows::{
    Foundation::{
        Numerics::{Vector2, Vector3},
        TimeSpan,
    },
    UI::Composition::{
        AnimationStopBehavior, CompositionStretch, CompositionSurfaceBrush, ContainerVisual,
        SpriteVisual,
    },
    Win32::{Graphics::Dxgi::IDXGISwapChain1, System::WinRT::Composition::ICompositorInterop},
    core::{Interface as _, Result, h},
};

/// How long the glass takes to replace the material beneath it, in 100 ns.
const FADE_IN: TimeSpan = TimeSpan {
    duration: 120 * 10_000,
};

#[derive(Default)]
pub(super) struct GlassVisual {
    chain: Option<IDXGISwapChain1>,
    /// The worker has drawn into the chain.
    drawn: bool,
    mounted: Option<Mounted>,
}

struct Mounted {
    parent: ContainerVisual,
    visual: SpriteVisual,
    brush: Option<CompositionSurfaceBrush>,
    shown: bool,
}

impl GlassVisual {
    pub(super) fn set_chain(&mut self, chain: IDXGISwapChain1) -> Result<()> {
        self.chain = Some(chain);
        self.drawn = false;
        self.connect()
    }

    pub(super) fn set_drawn(&mut self) -> Result<()> {
        self.drawn = true;
        self.connect()
    }

    /// Puts the glass on top of what `parent` holds, `offset` from its corner
    /// and `size` large, in pixels.
    pub(super) fn mount(
        &mut self,
        parent: &ContainerVisual,
        offset: (f32, f32),
        size: (u32, u32),
    ) -> Result<()> {
        if self
            .mounted
            .as_ref()
            .is_none_or(|mounted| mounted.parent != *parent)
        {
            self.unmount();
            let visual = parent.Compositor()?.CreateSpriteVisual()?;
            visual.SetIsHitTestVisible(false)?;
            visual.SetOpacity(0.0)?;
            parent.Children()?.InsertAtTop(&visual)?;
            self.mounted = Some(Mounted {
                parent: parent.clone(),
                visual,
                brush: None,
                shown: false,
            });
        }
        if let Some(mounted) = &self.mounted {
            mounted
                .visual
                .SetOffset(Vector3::new(offset.0, offset.1, 0.0))?;
            mounted
                .visual
                .SetSize(Vector2::new(size.0 as f32, size.1 as f32))?;
        }
        self.connect()
    }

    /// Joins the chain and the visual, whichever of the two came last.
    fn connect(&mut self) -> Result<()> {
        let (Some(chain), Some(mounted)) = (&self.chain, &mut self.mounted) else {
            return Ok(());
        };
        if mounted.brush.is_none() {
            let compositor = mounted.visual.Compositor()?;
            let interop = compositor.cast::<ICompositorInterop>()?;
            // SAFETY: The chain is live and made for composition.
            let surface = unsafe { interop.CreateCompositionSurfaceForSwapChain(chain) }?;
            let brush = compositor.CreateSurfaceBrushWithSurface(&surface)?;
            // The buffers grow a frame later than the visual, and what they
            // hold must stay in place meanwhile.
            brush.SetStretch(CompositionStretch::None)?;
            brush.SetHorizontalAlignmentRatio(0.0)?;
            brush.SetVerticalAlignmentRatio(0.0)?;
            mounted.visual.SetBrush(&brush)?;
            mounted.brush = Some(brush);
        }
        if self.drawn && !std::mem::replace(&mut mounted.shown, true) {
            let compositor = mounted.visual.Compositor()?;
            let fade = compositor.CreateScalarKeyFrameAnimation()?;
            fade.SetDuration(FADE_IN)?;
            fade.SetStopBehavior(AnimationStopBehavior::SetToFinalValue)?;
            fade.InsertKeyFrame(0.0, 0.0)?;
            fade.InsertKeyFrameWithEasingFunction(
                1.0,
                1.0,
                &compositor.CreateLinearEasingFunction()?,
            )?;
            mounted.visual.StartAnimation(h!("Opacity"), &fade)?;
        }
        Ok(())
    }

    /// Forgets what the worker drew, and shows the material beneath again.
    pub(super) fn lose(&mut self) {
        self.chain = None;
        self.drawn = false;
        if let Some(mounted) = &mut self.mounted {
            mounted.brush = None;
            mounted.shown = false;
            drop(mounted.visual.StopAnimation(h!("Opacity")));
            drop(mounted.visual.SetOpacity(0.0));
            drop(mounted.visual.SetBrush(None));
        }
    }

    pub(super) fn unmount(&mut self) {
        if let Some(mounted) = self.mounted.take() {
            if let Ok(children) = mounted.parent.Children() {
                drop(children.Remove(&mounted.visual));
            }
            drop(mounted.visual.SetBrush(None));
            drop(mounted.visual.Close());
        }
    }
}
