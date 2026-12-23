//! WinRT composition visual for the address pill loading capsule.

mod brushes;
mod comet;

use std::time::{Duration, Instant};

use gpui::Window;
use kr_ui::{
    CubicBezier,
    compositor_progress::{ProgressPlacement, ProgressTrack, ProgressVisual, ProgressVisualSpec},
    tokens::{
        motion::curves,
        search::{LOADING_PROGRESS, LOADING_STREAK},
    },
};
use windows::{
    Foundation::{
        Numerics::{Vector2, Vector3},
        TimeSpan,
    },
    UI::Composition::{
        AnimationController, AnimationIterationBehavior, AnimationStopBehavior,
        CompositionAnimation, CompositionEasingFunction, CompositionObject, CompositionPropertySet,
        Compositor, ContainerVisual, RectangleClip, ScalarKeyFrameAnimation,
    },
    Win32::Foundation::E_POINTER,
    core::{HSTRING, IUnknown, Interface, Result, h},
};

pub(crate) use self::brushes::native_color;
use self::{brushes::Capsule, comet::Comet};

pub(super) fn create(_window: &Window) -> Box<dyn ProgressVisual> {
    Box::new(NativeProgress { tree: None })
}

struct NativeProgress {
    tree: Option<ProgressTree>,
}

impl ProgressVisual for NativeProgress {
    fn update(
        &mut self,
        window: &Window,
        placement: ProgressPlacement,
        spec: ProgressVisualSpec,
    ) -> std::result::Result<(), String> {
        let composition = window
            .window_composition()
            .ok_or_else(|| "the window has no composition target".to_owned())?;
        let mut result = Ok(());
        composition
            .update_system_visual_handle(composition.base_surface(), |raw| {
                // SAFETY: GPUI lends the IUnknown of the UI-thread content visual
                // for this callback. QueryInterface takes an owned reference.
                let borrowed = unsafe { IUnknown::from_raw_borrowed(&raw) };
                result = (|| {
                    let parent = borrowed
                        .ok_or_else(|| windows::core::Error::from_hresult(E_POINTER))?
                        .cast::<ContainerVisual>()?;
                    if self.tree.as_ref().is_none_or(|tree| tree.parent != parent) {
                        self.tree = Some(ProgressTree::new(parent)?);
                    }
                    if let Some(tree) = self.tree.as_mut() {
                        tree.update(placement, spec)?;
                    }
                    Ok(())
                })();
                Ok(())
            })
            .map_err(|error| error.to_string())?;
        result.map_err(|error: windows::core::Error| error.to_string())
    }

    fn stop(&mut self) {
        if let Some(tree) = self.tree.as_mut() {
            drop(tree.stop());
        }
    }
}

struct ProgressTree {
    parent: ContainerVisual,
    root: ContainerVisual,
    clip: RectangleClip,
    binder: Binder,
    capsule: Capsule,
    comet: Comet,
    motions: Motions,
    placement: Option<(ProgressPlacement, bool)>,
    spec: Option<ProgressVisualSpec>,
}

impl ProgressTree {
    fn new(parent: ContainerVisual) -> Result<Self> {
        let compositor = parent.Compositor()?;
        let root = compositor.CreateContainerVisual()?;
        let clip = compositor.CreateRectangleClip()?;
        root.SetClip(&clip)?;
        root.SetIsHitTestVisible(false)?;
        root.SetIsVisible(false)?;
        let metrics = compositor.CreatePropertySet()?;
        for (key, value) in [
            (h!("Progress"), 0.0),
            (h!("Wave"), 0.0),
            (h!("Pulse"), LOADING_STREAK.resting_pulse),
            (h!("Exit"), 0.0),
            (h!("Density"), 1.0),
            (h!("Line"), f32::from(LOADING_PROGRESS.bar_height)),
            (h!("WaveStart"), LOADING_PROGRESS.wave_start),
            (
                h!("WaveSpan"),
                LOADING_PROGRESS.wave_end - LOADING_PROGRESS.wave_start,
            ),
            (h!("WaveWidth"), LOADING_PROGRESS.wave_width),
            (h!("RadiusX"), LOADING_PROGRESS.highlight_radius_x),
            (h!("RadiusY"), LOADING_PROGRESS.highlight_radius_y),
        ] {
            metrics.InsertScalar(key, value)?;
        }
        let binder = Binder {
            compositor,
            metrics,
            host: root.cast()?,
        };
        let capsule = Capsule::new(&binder, &root)?;
        let comet = Comet::new(&binder, &root)?;
        let motions = Motions::new(&binder.compositor)?;
        parent.Children()?.InsertAtTop(&root)?;
        Ok(Self {
            parent,
            root,
            clip,
            binder,
            capsule,
            comet,
            motions,
            placement: None,
            spec: None,
        })
    }

    fn update(&mut self, placement: ProgressPlacement, spec: ProgressVisualSpec) -> Result<()> {
        if self.placement != Some((placement, spec.rtl)) {
            self.place(placement, spec.rtl)?;
        }
        let previous = self.spec;
        if previous.is_none_or(|old| {
            old.primary != spec.primary
                || old.secondary != spec.secondary
                || old.foreground != spec.foreground
                || old.high_contrast != spec.high_contrast
                || old.wave.is_some() != spec.wave.is_some()
        }) {
            self.capsule.palette(&self.binder, spec)?;
            self.comet.palette(spec.primary)?;
            self.comet.visible(!spec.high_contrast)?;
        }
        let metrics = &self.binder.metrics;
        if previous.is_none_or(|old| old.progress != spec.progress) {
            self.motions
                .progress
                .apply(metrics, h!("Progress"), spec.progress)?;
        }
        if previous.is_none_or(|old| old.opacity != spec.opacity) {
            self.motions
                .opacity
                .apply(&self.root, h!("Opacity"), spec.opacity)?;
        }
        if previous.is_none_or(|old| old.exit != spec.exit) {
            self.motions.exit.apply(metrics, h!("Exit"), spec.exit)?;
        }
        if previous.is_none_or(|old| old.wave != spec.wave) {
            set_loop(metrics, h!("Wave"), &self.motions.wave, spec.wave, 0.0)?;
        }
        if previous.is_none_or(|old| old.pulse != spec.pulse) {
            set_loop(
                metrics,
                h!("Pulse"),
                &self.motions.pulse,
                spec.pulse,
                LOADING_STREAK.resting_pulse,
            )?;
        }
        self.root.SetIsVisible(true)?;
        self.spec = Some(spec);
        Ok(())
    }

    fn place(&mut self, placement: ProgressPlacement, rtl: bool) -> Result<()> {
        let scale = placement.scale;
        let bounds = placement.bounds;
        let width = f32::from(bounds.size.width) * scale;
        let height = f32::from(bounds.size.height) * scale;
        let corner = f32::from(placement.radius) * scale;
        self.binder.metrics.InsertScalar(h!("Density"), scale)?;
        self.binder
            .metrics
            .InsertScalar(h!("Line"), f32::from(LOADING_PROGRESS.bar_height) * scale)?;
        self.root.SetOffset(Vector3::new(
            f32::from(bounds.origin.x) * scale,
            f32::from(bounds.origin.y) * scale,
            0.0,
        ))?;
        self.root.SetSize(Vector2::new(width, height))?;
        self.root
            .SetCenterPoint(Vector3::new(width * 0.5, 0.0, 0.0))?;
        self.root
            .SetScale(Vector3::new(if rtl { -1.0 } else { 1.0 }, 1.0, 1.0))?;
        self.clip.SetRight(width)?;
        self.clip.SetBottom(height)?;
        let corners = Vector2::new(corner.min(width * 0.5), corner.min(height * 0.5));
        self.clip.SetTopLeftRadius(corners)?;
        self.clip.SetTopRightRadius(corners)?;
        self.clip.SetBottomRightRadius(corners)?;
        self.clip.SetBottomLeftRadius(corners)?;
        self.placement = Some((placement, rtl));
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        self.spec = None;
        self.root.SetIsVisible(false)?;
        let properties = &self.binder.metrics;
        let progress = properties.StopAnimation(h!("Progress"));
        let wave = properties.StopAnimation(h!("Wave"));
        let pulse = properties.StopAnimation(h!("Pulse"));
        let exit = properties.StopAnimation(h!("Exit"));
        let fade = self.root.StopAnimation(h!("Opacity"));
        progress.and(wave).and(pulse).and(exit).and(fade)
    }
}

impl Drop for ProgressTree {
    fn drop(&mut self) {
        drop(self.stop());
        // The gradient expressions read visual size. Break the ownership
        // cycle before releasing the window's content visual.
        drop(
            self.root
                .Children()
                .and_then(|children| children.RemoveAll()),
        );
        drop(
            self.parent
                .Children()
                .and_then(|children| children.Remove(&self.root)),
        );
    }
}

struct Binder {
    compositor: Compositor,
    metrics: CompositionPropertySet,
    host: CompositionObject,
}

impl Binder {
    fn bind(&self, object: &impl Interface, property: &HSTRING, expression: &str) -> Result<()> {
        let animation = self
            .compositor
            .CreateExpressionAnimationWithExpression(&HSTRING::from(expression))?;
        animation.SetReferenceParameter(h!("host"), &self.host)?;
        animation.SetReferenceParameter(h!("m"), &self.metrics)?;
        object
            .cast::<CompositionObject>()?
            .StartAnimation(property, &animation)
    }
}

struct Motions {
    progress: ScalarMotion,
    opacity: ScalarMotion,
    exit: ScalarMotion,
    wave: ScalarKeyFrameAnimation,
    pulse: ScalarKeyFrameAnimation,
}

impl Motions {
    fn new(compositor: &Compositor) -> Result<Self> {
        let wave = compositor.CreateScalarKeyFrameAnimation()?;
        wave.InsertKeyFrame(0.0, 0.0)?;
        wave.InsertKeyFrameWithEasingFunction(1.0, 1.0, &compositor.CreateLinearEasingFunction()?)?;
        wave.SetIterationBehavior(AnimationIterationBehavior::Forever)?;

        let pulse = compositor.CreateScalarKeyFrameAnimation()?;
        let pulse_curve = ease(compositor, curves::LOADING_STREAK_PULSE)?;
        pulse.InsertKeyFrame(0.0, 0.0)?;
        pulse.InsertKeyFrameWithEasingFunction(0.5, 1.0, &pulse_curve)?;
        pulse.InsertKeyFrameWithEasingFunction(1.0, 0.0, &pulse_curve)?;
        pulse.SetIterationBehavior(AnimationIterationBehavior::Forever)?;

        Ok(Self {
            progress: ScalarMotion::new(compositor, curves::LOADING_PROGRESS)?,
            opacity: ScalarMotion::new(compositor, curves::LOADING_FADE)?,
            exit: ScalarMotion::new(compositor, curves::LOADING_STREAK_EXIT)?,
            wave,
            pulse,
        })
    }
}

struct ScalarMotion {
    animation: ScalarKeyFrameAnimation,
    curve: CompositionEasingFunction,
}

impl ScalarMotion {
    fn new(compositor: &Compositor, curve: CubicBezier) -> Result<Self> {
        let animation = compositor.CreateScalarKeyFrameAnimation()?;
        animation.SetStopBehavior(AnimationStopBehavior::SetToFinalValue)?;
        Ok(Self {
            animation,
            curve: ease(compositor, curve)?,
        })
    }

    fn apply<T: ScalarTarget>(
        &self,
        target: &T,
        key: &HSTRING,
        track: ProgressTrack,
    ) -> Result<()> {
        target.stop(key)?;
        let Some(elapsed) = track
            .started
            .map(|start| start.elapsed())
            .filter(|elapsed| *elapsed < track.duration)
        else {
            return target.set(key, track.to);
        };
        target.set(key, track.from)?;
        self.animation.InsertKeyFrame(0.0, track.from)?;
        self.animation
            .InsertKeyFrameWithEasingFunction(1.0, track.to, &self.curve)?;
        self.animation.SetDuration(time_span(track.duration)?)?;
        target.start(key, self.animation.cast()?)?;
        if !elapsed.is_zero() {
            seek(
                &target.controller(key)?,
                elapsed.as_secs_f32() / track.duration.as_secs_f32(),
            )?;
        }
        Ok(())
    }
}

trait ScalarTarget {
    fn set(&self, key: &HSTRING, value: f32) -> Result<()>;
    fn stop(&self, key: &HSTRING) -> Result<()>;
    fn start(&self, key: &HSTRING, animation: CompositionAnimation) -> Result<()>;
    fn controller(&self, key: &HSTRING) -> Result<AnimationController>;
}

impl ScalarTarget for CompositionPropertySet {
    fn set(&self, key: &HSTRING, value: f32) -> Result<()> {
        self.InsertScalar(key, value)
    }
    fn stop(&self, key: &HSTRING) -> Result<()> {
        self.StopAnimation(key)
    }
    fn start(&self, key: &HSTRING, animation: CompositionAnimation) -> Result<()> {
        self.StartAnimation(key, &animation)
    }
    fn controller(&self, key: &HSTRING) -> Result<AnimationController> {
        self.TryGetAnimationController(key)
    }
}

impl ScalarTarget for ContainerVisual {
    fn set(&self, _key: &HSTRING, value: f32) -> Result<()> {
        self.SetOpacity(value)
    }
    fn stop(&self, key: &HSTRING) -> Result<()> {
        self.StopAnimation(key)
    }
    fn start(&self, key: &HSTRING, animation: CompositionAnimation) -> Result<()> {
        self.StartAnimation(key, &animation)
    }
    fn controller(&self, key: &HSTRING) -> Result<AnimationController> {
        self.TryGetAnimationController(key)
    }
}

fn set_loop(
    metrics: &CompositionPropertySet,
    name: &HSTRING,
    animation: &ScalarKeyFrameAnimation,
    timing: Option<(Instant, Duration)>,
    resting: f32,
) -> Result<()> {
    metrics.StopAnimation(name)?;
    if let Some((started, duration)) = timing.filter(|(_, duration)| !duration.is_zero()) {
        animation.SetDuration(time_span(duration)?)?;
        metrics.InsertScalar(name, 0.0)?;
        metrics.StartAnimation(name, animation)?;
        let seconds = duration.as_secs_f32();
        let phase = (started.elapsed().as_secs_f32() % seconds) / seconds;
        seek(&metrics.TryGetAnimationController(name)?, phase)
    } else {
        metrics.InsertScalar(name, resting)
    }
}

fn seek(controller: &AnimationController, progress: f32) -> Result<()> {
    // A late layout or recovered visual resumes the load's original clock.
    controller.Pause()?;
    let sought = controller.SetProgress(progress);
    let resumed = controller.Resume();
    sought.and(resumed)
}

fn ease(compositor: &Compositor, curve: CubicBezier) -> Result<CompositionEasingFunction> {
    compositor
        .CreateCubicBezierEasingFunction(
            Vector2::new(curve.x1, curve.y1),
            Vector2::new(curve.x2, curve.y2),
        )?
        .cast()
}

fn time_span(duration: Duration) -> Result<TimeSpan> {
    let ticks = (duration.as_nanos() / 100).max(1);
    Ok(TimeSpan {
        duration: i64::try_from(ticks).map_err(|_| {
            windows::core::Error::from_hresult(windows::Win32::Foundation::E_INVALIDARG)
        })?,
    })
}
