//! Motion for the clipped SystemBackdrop visual, independent of GPUI paint.

use kr_ui::tokens::motion::{ANCHORED_POPUP_SCALE, PopupEntranceMotion, curves};
use windows::{
    Foundation::{
        Numerics::{Vector2, Vector3},
        TimeSpan,
    },
    UI::Composition::{AnimationStopBehavior, SpriteVisual},
    Win32::Foundation::E_INVALIDARG,
    core::{Error, Result, h},
};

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
        let small = Vector3::new(ANCHORED_POPUP_SCALE, ANCHORED_POPUP_SCALE, 1.0);
        let elapsed = motion.started.elapsed();
        if elapsed >= motion.duration {
            return self.stop();
        }
        let compositor = self.visual.Compositor()?;
        let curve = curves::TAB_DRAG_SHIFT;
        let easing = compositor.CreateCubicBezierEasingFunction(
            Vector2::new(curve.x1, curve.y1),
            Vector2::new(curve.x2, curve.y2),
        )?;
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
        for (key, from, to) in [
            (h!("Offset"), Vector3::new(x + dx, y + dy, 0.0), end),
            (h!("Scale"), small, full),
        ] {
            let animation = compositor.CreateVector3KeyFrameAnimation()?;
            animation.SetDuration(duration)?;
            animation.SetStopBehavior(AnimationStopBehavior::SetToFinalValue)?;
            animation.InsertKeyFrame(0.0, from)?;
            animation.InsertKeyFrameWithEasingFunction(1.0, to, &easing)?;
            self.visual.StartAnimation(key, &animation)?;
        }
        let fade = compositor.CreateScalarKeyFrameAnimation()?;
        fade.SetDuration(duration)?;
        fade.SetStopBehavior(AnimationStopBehavior::SetToFinalValue)?;
        fade.InsertKeyFrame(0.0, 0.0)?;
        fade.InsertKeyFrameWithEasingFunction(1.0, 1.0, &easing)?;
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
