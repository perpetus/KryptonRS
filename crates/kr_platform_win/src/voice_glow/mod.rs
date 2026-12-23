//! The dictation light as a Windows Composition tree (`voice_glow.cpp`).

mod effect;
mod layers;

use gpui::Window;
use kr_ui::{
    CubicBezier,
    tokens::{
        motion::curves,
        search::VoiceGlowThemePalette,
        voice_glow::{
            ATTACK_MS, BREATHE_MS, FADE_IN_MS, FADE_OUT_MS, FLOW, FLOW_SPAN, HOLD_MS, IDLE_FLOW,
            RELEASE_MS, SURGE_MS, SURGE_SECONDS, WOBBLE_MS,
        },
    },
    voice_glow::{VoiceGlowPlacement, VoiceGlowVisual},
};
use windows::{
    Foundation::{
        Numerics::{Vector2, Vector3},
        TimeSpan,
    },
    UI::Composition::{
        AnimationIterationBehavior, CompositionEasingFunction, Compositor, ContainerVisual,
        RectangleClip, ScalarKeyFrameAnimation,
    },
    Win32::Foundation::E_POINTER,
    core::{Error, HSTRING, IUnknown, Interface as _, Result, h},
};

use self::layers::{INPUTS, Layers};

pub(super) fn create() -> Box<dyn VoiceGlowVisual> {
    Box::new(NativeVoiceGlow::default())
}

#[derive(Default)]
struct NativeVoiceGlow {
    tree: Option<GlowTree>,
}

impl NativeVoiceGlow {
    fn with_tree(
        &mut self,
        action: impl FnOnce(&mut GlowTree) -> Result<()>,
    ) -> std::result::Result<(), String> {
        self.tree
            .as_mut()
            .map_or(Ok(()), action)
            .map_err(|error| error.to_string())
    }
}

impl VoiceGlowVisual for NativeVoiceGlow {
    fn show(
        &mut self,
        window: &Window,
        placement: VoiceGlowPlacement,
        theme: &VoiceGlowThemePalette,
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
                        .ok_or_else(|| Error::from_hresult(E_POINTER))?
                        .cast::<ContainerVisual>()?;
                    if self.tree.as_ref().is_none_or(|tree| tree.parent != parent) {
                        self.tree = Some(GlowTree::new(parent)?);
                    }
                    if let Some(tree) = self.tree.as_mut() {
                        tree.place(placement)?;
                        tree.recolor(theme)?;
                        tree.show()?;
                    }
                    Ok(())
                })();
                Ok(())
            })
            .map_err(|error| error.to_string())?;
        result.map_err(|error: Error| error.to_string())
    }

    fn place(&mut self, placement: VoiceGlowPlacement) -> std::result::Result<(), String> {
        self.with_tree(|tree| tree.place(placement))
    }

    fn recolor(&mut self, theme: &VoiceGlowThemePalette) -> std::result::Result<(), String> {
        self.with_tree(|tree| tree.recolor(theme))
    }

    fn pulse(&mut self, level: f32) -> std::result::Result<(), String> {
        self.with_tree(|tree| tree.pulse(level))
    }

    fn fade_out(&mut self) -> std::result::Result<(), String> {
        self.with_tree(|tree| {
            tree.root
                .StartAnimation(h!("Opacity"), &tree.motions.fade_out)
        })
    }

    fn stop(&mut self) {
        if let Some(tree) = self.tree.as_mut() {
            drop(tree.stop());
        }
    }
}

struct GlowTree {
    parent: ContainerVisual,
    root: ContainerVisual,
    clip: RectangleClip,
    layers: Layers,
    motions: Motions,
    placement: Option<VoiceGlowPlacement>,
    theme: Option<VoiceGlowThemePalette>,
    running: bool,
}

impl GlowTree {
    fn new(parent: ContainerVisual) -> Result<Self> {
        let compositor = parent.Compositor()?;
        let root = compositor.CreateContainerVisual()?;
        let clip = compositor.CreateRectangleClip()?;
        root.SetClip(&clip)?;
        root.SetIsHitTestVisible(false)?;
        root.SetOpacity(0.0)?;
        root.SetIsVisible(false)?;
        let layers = Layers::new(&root)?;
        let motions = Motions::new(&compositor)?;
        parent.Children()?.InsertAtTop(&root)?;
        Ok(Self {
            parent,
            root,
            clip,
            layers,
            motions,
            placement: None,
            theme: None,
            running: false,
        })
    }

    /// The tree works in DIPs, and its root scales them to pixels.
    fn place(&mut self, placement: VoiceGlowPlacement) -> Result<()> {
        if self.placement == Some(placement) {
            return Ok(());
        }
        let VoiceGlowPlacement {
            bounds,
            radius,
            scale,
        } = placement;
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
        self.root.SetOffset(Vector3::new(
            f32::from(bounds.origin.x) * scale,
            f32::from(bounds.origin.y) * scale,
            0.0,
        ))?;
        self.root.SetScale(Vector3::new(scale, scale, 1.0))?;
        self.root.SetSize(Vector2::new(width, height))?;
        self.clip.SetRight(width)?;
        self.clip.SetBottom(height)?;
        let radius = f32::from(radius);
        let corner = Vector2::new(radius.min(width * 0.5), radius.min(height * 0.5));
        self.clip.SetTopLeftRadius(corner)?;
        self.clip.SetTopRightRadius(corner)?;
        self.clip.SetBottomRightRadius(corner)?;
        self.clip.SetBottomLeftRadius(corner)?;
        self.layers.set_radius(radius)?;
        self.placement = Some(placement);
        Ok(())
    }

    fn recolor(&mut self, theme: &VoiceGlowThemePalette) -> Result<()> {
        if self.theme.as_ref() != Some(theme) {
            self.layers.recolor(theme)?;
            self.theme = Some(*theme);
        }
        Ok(())
    }

    fn show(&mut self) -> Result<()> {
        if !self.running {
            // Set first, so a failure part-way still stops what started.
            self.running = true;
            let metrics = &self.layers.metrics;
            for name in INPUTS {
                metrics.InsertScalar(&HSTRING::from(name), 0.0)?;
            }
            self.root.SetOpacity(0.0)?;
            metrics.StartAnimation(h!("Breathe"), &self.motions.breathe)?;
            metrics.StartAnimation(h!("Clock"), &self.motions.clock)?;
            metrics.StartAnimation(h!("Phase"), &self.motions.phase)?;
        }
        self.root.SetIsVisible(true)?;
        self.root
            .StartAnimation(h!("Opacity"), &self.motions.fade_in)
    }

    fn pulse(&self, level: f32) -> Result<()> {
        let peak = level.clamp(0.0, 1.0);
        let metrics = &self.layers.metrics;
        self.motions.level.SetScalarParameter(h!("Peak"), peak)?;
        metrics.StartAnimation(h!("Level"), &self.motions.level)?;
        self.motions
            .surge
            .SetScalarParameter(h!("Distance"), FLOW * peak * SURGE_SECONDS)?;
        metrics.StartAnimation(h!("Surge"), &self.motions.surge)
    }

    fn stop(&mut self) -> Result<()> {
        if !std::mem::take(&mut self.running) {
            return Ok(());
        }
        // Every call runs, so one failure leaves no loop behind.
        let hidden = self.root.SetIsVisible(false);
        let loops = INPUTS.map(|name| self.layers.metrics.StopAnimation(&HSTRING::from(name)));
        let fade = self.root.StopAnimation(h!("Opacity"));
        let reset = self.root.SetOpacity(0.0);
        loops
            .into_iter()
            .fold(hidden, Result::and)
            .and(fade)
            .and(reset)
    }
}

impl Drop for GlowTree {
    fn drop(&mut self) {
        drop(self.stop());
        // The expressions read the root's size. Break that ownership cycle
        // before releasing the window's content visual.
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

struct Motions {
    breathe: ScalarKeyFrameAnimation,
    clock: ScalarKeyFrameAnimation,
    phase: ScalarKeyFrameAnimation,
    level: ScalarKeyFrameAnimation,
    surge: ScalarKeyFrameAnimation,
    fade_in: ScalarKeyFrameAnimation,
    fade_out: ScalarKeyFrameAnimation,
}

impl Motions {
    fn new(compositor: &Compositor) -> Result<Self> {
        let breathe = looped(compositor, BREATHE_MS)?;
        let breath = ease(compositor, curves::VOICE_BREATHE)?;
        breathe.InsertKeyFrame(0.0, 0.0)?;
        breathe.InsertKeyFrameWithEasingFunction(0.5, 1.0, &breath)?;
        breathe.InsertKeyFrameWithEasingFunction(1.0, 0.0, &breath)?;

        let linear = compositor.CreateLinearEasingFunction()?;
        let clock = looped(compositor, WOBBLE_MS)?;
        clock.InsertKeyFrame(0.0, 0.0)?;
        clock.InsertKeyFrameWithEasingFunction(1.0, 1.0, &linear)?;
        let phase = looped(compositor, FLOW_SPAN / IDLE_FLOW * 1000.0)?;
        phase.InsertKeyFrame(0.0, 0.0)?;
        phase.InsertKeyFrameWithEasingFunction(1.0, FLOW_SPAN, &linear)?;

        // One voice pulse: rise to the update's strength, hold through the gap
        // to the next word, then settle. A newer pulse continues from here.
        let total = ATTACK_MS + HOLD_MS + RELEASE_MS;
        let level = compositor.CreateScalarKeyFrameAnimation()?;
        level.SetScalarParameter(h!("Peak"), 0.0)?;
        level.InsertExpressionKeyFrame(0.0, h!("this.StartingValue"))?;
        level.InsertExpressionKeyFrameWithEasingFunction(
            ATTACK_MS / total,
            h!("Max(this.StartingValue, Peak)"),
            &ease(compositor, curves::VOICE_ATTACK)?,
        )?;
        level.InsertExpressionKeyFrame(
            (ATTACK_MS + HOLD_MS) / total,
            h!("Max(this.StartingValue, Peak)"),
        )?;
        level.InsertKeyFrameWithEasingFunction(
            1.0,
            0.0,
            &ease(compositor, curves::VOICE_RELEASE)?,
        )?;
        level.SetDuration(span(total))?;

        let surge = compositor.CreateScalarKeyFrameAnimation()?;
        surge.SetScalarParameter(h!("Distance"), 0.0)?;
        surge.InsertExpressionKeyFrame(0.0, h!("this.StartingValue"))?;
        surge.InsertExpressionKeyFrameWithEasingFunction(
            1.0,
            h!("this.StartingValue + Distance"),
            &ease(compositor, curves::VOICE_SURGE)?,
        )?;
        surge.SetDuration(span(SURGE_MS))?;
        Ok(Self {
            breathe,
            clock,
            phase,
            level,
            surge,
            fade_in: fade(compositor, 1.0, FADE_IN_MS)?,
            fade_out: fade(compositor, 0.0, FADE_OUT_MS)?,
        })
    }
}

fn looped(compositor: &Compositor, milliseconds: f32) -> Result<ScalarKeyFrameAnimation> {
    let animation = compositor.CreateScalarKeyFrameAnimation()?;
    animation.SetDuration(span(milliseconds))?;
    animation.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
    Ok(animation)
}

fn fade(compositor: &Compositor, to: f32, milliseconds: f32) -> Result<ScalarKeyFrameAnimation> {
    let animation = compositor.CreateScalarKeyFrameAnimation()?;
    animation.InsertExpressionKeyFrame(0.0, h!("this.StartingValue"))?;
    animation.InsertKeyFrameWithEasingFunction(1.0, to, &ease(compositor, curves::VOICE_FADE)?)?;
    animation.SetDuration(span(milliseconds))?;
    Ok(animation)
}

fn ease(compositor: &Compositor, curve: CubicBezier) -> Result<CompositionEasingFunction> {
    compositor
        .CreateCubicBezierEasingFunction(
            Vector2::new(curve.x1, curve.y1),
            Vector2::new(curve.x2, curve.y2),
        )?
        .cast()
}

fn span(milliseconds: f32) -> TimeSpan {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "token durations are under a minute"
    )]
    TimeSpan {
        duration: (milliseconds * 10_000.0) as i64,
    }
}
