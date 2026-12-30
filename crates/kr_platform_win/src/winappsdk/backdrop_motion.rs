//! Motion for the clipped SystemBackdrop visual, independent of GPUI paint.

use kr_ui::tokens::motion::{PopupEntranceCurve, PopupEntranceMotion};
use windows::{
    Foundation::{
        Numerics::{Vector2, Vector3},
        TimeSpan,
    },
    UI::Composition::{
        AnimationStopBehavior, ContainerVisual, Desktop::DesktopWindowTarget, SpriteVisual,
    },
    Win32::Foundation::E_INVALIDARG,
    Win32::{Foundation::HWND, System::WinRT::Composition::ICompositorDesktopInterop},
    core::{Error, Interface as _, Result, h},
};

pub(super) struct ExitBackdrop {
    source: DesktopWindowTarget,
    target: DesktopWindowTarget,
    content: SpriteVisual,
    wrapper: ContainerVisual,
    detached: bool,
}

impl ExitBackdrop {
    pub(super) fn attach(
        hwnd: HWND,
        source: DesktopWindowTarget,
        content: SpriteVisual,
    ) -> Result<Self> {
        let compositor = content.Compositor()?;
        let interop = compositor.cast::<ICompositorDesktopInterop>()?;
        // SAFETY: the proxy is a live unregistered HWND on the caller's STA.
        let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, false) }?;
        let mut exit = Self {
            source,
            target,
            content,
            wrapper: compositor.CreateLayerVisual()?.cast()?,
            detached: false,
        };
        exit.source.SetRoot(None)?;
        exit.detached = true;
        exit.wrapper.Children()?.InsertAtTop(&exit.content)?;
        exit.target.SetRoot(&exit.wrapper)?;
        Ok(exit)
    }
}

// SAFETY: the lease owns the container and target, and it cannot leave the UI thread.
unsafe impl gpui::PopupExitBackdrop for ExitBackdrop {
    fn composition_container(&self) -> *mut std::ffi::c_void {
        self.wrapper.as_raw()
    }
}

impl Drop for ExitBackdrop {
    fn drop(&mut self) {
        drop(self.target.SetRoot(None));
        if self.detached {
            if let Ok(children) = self.wrapper.Children() {
                drop(children.Remove(&self.content));
            }
            drop(self.source.SetRoot(&self.content));
        }
        drop(self.wrapper.Close());
        drop(self.target.Close());
    }
}

pub(super) struct Target {
    pub(super) visual: SpriteVisual,
    pub(super) origin: (f32, f32),
    pub(super) dpi: f32,
}

impl Target {
    pub(super) fn play(&self, motion: PopupEntranceMotion) -> Result<()> {
        let (x, y) = self.origin;
        let dx = f32::from(motion.from_offset.x) * self.dpi;
        let dy = f32::from(motion.from_offset.y) * self.dpi;
        let end = Vector3::new(x, y, 0.0);
        let full = Vector3::new(1.0, 1.0, 1.0);
        let small = Vector3::new(motion.from_scale, motion.from_scale, 1.0);
        let elapsed = motion.started.elapsed();
        if elapsed >= motion.duration {
            return self.stop();
        }
        let compositor = self.visual.Compositor()?;
        let easing: windows::UI::Composition::CompositionEasingFunction = match motion.curve {
            PopupEntranceCurve::Bezier(curve) => compositor
                .CreateCubicBezierEasingFunction(
                    Vector2::new(curve.x1, curve.y1),
                    Vector2::new(curve.x2, curve.y2),
                )?
                .cast()?,
            PopupEntranceCurve::Spring(..) => compositor.CreateLinearEasingFunction()?.cast()?,
        };
        let duration = TimeSpan {
            duration: i64::try_from((motion.duration.as_nanos() / 100).max(1))
                .map_err(|_| Error::from_hresult(E_INVALIDARG))?,
        };
        self.stop()?;
        self.visual.SetCenterPoint(Vector3::new(
            f32::from(motion.pivot.x) * self.dpi - x,
            f32::from(motion.pivot.y) * self.dpi - y,
            0.0,
        ))?;
        let offset = compositor.CreateVector3KeyFrameAnimation()?;
        let scale = compositor.CreateVector3KeyFrameAnimation()?;
        let fade = compositor.CreateScalarKeyFrameAnimation()?;
        for animation in [&offset, &scale] {
            animation.SetDuration(duration)?;
            animation.SetStopBehavior(AnimationStopBehavior::SetToFinalValue)?;
        }
        fade.SetDuration(duration)?;
        fade.SetStopBehavior(AnimationStopBehavior::SetToFinalValue)?;
        offset.InsertKeyFrame(0.0, Vector3::new(x + dx, y + dy, 0.0))?;
        scale.InsertKeyFrame(0.0, small)?;
        fade.InsertKeyFrame(0.0, 0.0)?;
        const INTERVALS: u16 = 48;
        if let PopupEntranceCurve::Spring(..) = motion.curve {
            for index in 1..INTERVALS {
                let time = f32::from(index) / f32::from(INTERVALS);
                let progress = motion.curve.evaluate(time);
                let remaining = 1.0 - progress;
                offset.InsertKeyFrameWithEasingFunction(
                    time,
                    Vector3::new(x + dx * remaining, y + dy * remaining, 0.0),
                    &easing,
                )?;
                let factor = motion.from_scale + (1.0 - motion.from_scale) * progress;
                scale.InsertKeyFrameWithEasingFunction(
                    time,
                    Vector3::new(factor, factor, 1.0),
                    &easing,
                )?;
                fade.InsertKeyFrameWithEasingFunction(time, progress.clamp(0.0, 1.0), &easing)?;
            }
        }
        offset.InsertKeyFrameWithEasingFunction(1.0, end, &easing)?;
        scale.InsertKeyFrameWithEasingFunction(1.0, full, &easing)?;
        fade.InsertKeyFrameWithEasingFunction(1.0, 1.0, &easing)?;
        self.visual.StartAnimation(h!("Offset"), &offset)?;
        self.visual.StartAnimation(h!("Scale"), &scale)?;
        self.visual.StartAnimation(h!("Opacity"), &fade)?;
        let progress = motion.started.elapsed().as_secs_f32() / motion.duration.as_secs_f32();
        for key in [h!("Offset"), h!("Scale"), h!("Opacity")] {
            let controller = self.visual.TryGetAnimationController(key)?;
            controller.Pause()?;
            let sought = controller.SetProgress(progress.min(1.0));
            let resumed = controller.Resume();
            sought.and(resumed)?;
        }
        Ok(())
    }

    /// Follows a motion of the window's own surfaces. Only its offsets apply.
    pub(super) fn slide(&self, motion: &gpui::CompositorMotion<'_>) -> Result<()> {
        let (x, y) = self.origin;
        let compositor = self.visual.Compositor()?;
        let easing = compositor.CreateLinearEasingFunction()?;
        let offset = compositor.CreateVector3KeyFrameAnimation()?;
        offset.SetDuration(TimeSpan {
            duration: i64::try_from((motion.duration.as_nanos() / 100).max(1))
                .map_err(|_| Error::from_hresult(E_INVALIDARG))?,
        })?;
        offset.SetStopBehavior(AnimationStopBehavior::SetToFinalValue)?;
        for key in motion.keys {
            let at = Vector3::new(
                x + f32::from(key.offset.x) * self.dpi,
                y + f32::from(key.offset.y) * self.dpi,
                0.0,
            );
            offset.InsertKeyFrameWithEasingFunction(key.time, at, &easing)?;
        }
        self.visual.StopAnimation(h!("Offset"))?;
        self.visual.StartAnimation(h!("Offset"), &offset)
    }

    /// Ends a slide in the material's place.
    pub(super) fn rest(&self) -> Result<()> {
        self.visual.StopAnimation(h!("Offset"))?;
        self.visual
            .SetOffset(Vector3::new(self.origin.0, self.origin.1, 0.0))
    }

    pub(super) fn stop(&self) -> Result<()> {
        for key in [h!("Offset"), h!("Scale"), h!("Opacity")] {
            self.visual.StopAnimation(key)?;
        }
        self.visual
            .SetOffset(Vector3::new(self.origin.0, self.origin.1, 0.0))?;
        self.visual.SetScale(Vector3::new(1.0, 1.0, 1.0))?;
        self.visual.SetOpacity(1.0)
    }
}
