//! Platform boundary for the retained address-loading visual.

use std::time::{Duration, Instant};

use gpui::{App, Bounds, Global, Pixels, Rgba, Window};

/// One compositor scalar, with a start stamp to identify a retarget.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProgressTrack {
    /// Starting value.
    pub from: f32,
    /// Target or static value.
    pub to: f32,
    /// Logical start of the animation, when moving.
    pub started: Option<Instant>,
    /// Motion-policy-scaled duration.
    pub duration: Duration,
}

/// Stops and tracks used by the pill's capsule and comet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProgressVisualSpec {
    /// Progress clip and the position of the light front.
    pub progress: ProgressTrack,
    /// Visibility fade for the entire capsule.
    pub opacity: ProgressTrack,
    /// Shimmer loop identity and period.
    pub wave: Option<(Instant, Duration)>,
    /// Comet pulse loop identity and period.
    pub pulse: Option<(Instant, Duration)>,
    /// Comet's sweep past the end when loading completes.
    pub exit: ProgressTrack,
    /// Base accent for the filled line and comet.
    pub primary: Rgba,
    /// Tint at the leading end of the gradient.
    pub secondary: Rgba,
    /// Moving wave highlight.
    pub foreground: Rgba,
    /// Mirror the entire capsule around its horizontal center.
    pub rtl: bool,
    /// Use the platform's solid accent path.
    pub high_contrast: bool,
}

/// Physical placement derived from the actual address-pill layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProgressPlacement {
    /// Pill in window-relative DIPs.
    pub bounds: Bounds<Pixels>,
    /// Resolved chrome corner radius.
    pub radius: Pixels,
    /// DIPs to physical pixels.
    pub scale: f32,
}

/// Owns an address loading visual for a single UI window.
pub trait ProgressVisual {
    /// Resizes and retargets only the state that changed.
    fn update(
        &mut self,
        window: &Window,
        placement: ProgressPlacement,
        spec: ProgressVisualSpec,
    ) -> Result<(), String>;

    /// Detaches active animations while the pill is hidden.
    fn stop(&mut self);
}

/// Optional platform-provided visual constructor.
pub type ProgressVisualFactory = fn(&Window) -> Box<dyn ProgressVisual>;

struct Factory(ProgressVisualFactory);

impl Global for Factory {}

/// Registers the retained compositor implementation.
pub fn install_progress_compositor(factory: ProgressVisualFactory, cx: &mut App) {
    cx.set_global(Factory(factory));
}

/// Finds the native visual provider, when registered.
#[must_use]
pub fn progress_compositor(cx: &App) -> Option<ProgressVisualFactory> {
    cx.try_global::<Factory>().map(|factory| factory.0)
}
