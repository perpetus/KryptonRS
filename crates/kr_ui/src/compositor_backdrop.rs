//! Platform boundary for a retained pair of workspace backdrop bitmaps.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{App, Bounds, Global, Pixels, RenderImage, Size, Window};

/// One opaque backdrop raster and its placement relative to the window.
#[derive(Clone)]
pub struct BackdropBitmap {
    /// Shared raster already rendered for the appropriate display scale.
    pub image: Arc<RenderImage>,
    /// The full raster bounds, including any clipped overscan.
    pub bounds: Bounds<Pixels>,
}

/// A paired backdrop crossfade sharing the transition clock across windows.
#[derive(Clone)]
pub struct BackdropBlend {
    /// Opaque bitmap beneath the transition.
    pub previous: BackdropBitmap,
    /// Bitmap fading in over the previous bitmap.
    pub target: BackdropBitmap,
    /// Content viewport used to clip both bitmaps.
    pub viewport: Size<Pixels>,
    /// Clock shared between steady sidebar and toolbar regions.
    pub started: Instant,
    /// Duration after applying the motion setting.
    pub duration: Duration,
    /// Starting blend fraction, which may be nonzero after a reversal.
    pub from: f32,
}

/// The optional retained backdrop implementation for one window.
pub trait CompositorBackdrop {
    /// Attaches or retargets the two opaque bitmaps under the chrome content.
    fn update(&mut self, window: &Window, blend: &BackdropBlend) -> Result<(), String>;
}

/// Constructor for the platform backdrop.
pub type BackdropFactory = fn() -> Box<dyn CompositorBackdrop>;

struct Factory(BackdropFactory);

impl Global for Factory {}

/// Installs the platform-specific retained backdrop factory.
pub fn install_backdrop_compositor(factory: BackdropFactory, cx: &mut App) {
    cx.set_global(Factory(factory));
}

/// Returns the factory when the platform supports retained transitions.
#[must_use]
pub fn backdrop_compositor(cx: &App) -> Option<BackdropFactory> {
    cx.try_global::<Factory>().map(|factory| factory.0)
}
