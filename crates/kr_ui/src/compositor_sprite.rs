//! Optional platform compositor for a retained sprite strip.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{App, Bounds, Global, Pixels, RenderImage, Window};

/// Timeline of the sprite and its independent visibility fade.
#[derive(Clone, Copy, PartialEq)]
pub struct SpriteTimeline {
    /// Start stamp of the current sequence.
    pub started: Instant,
    /// Repeating animation period.
    pub period: Duration,
    /// Start stamp of the current visibility transition.
    pub fade_started: Instant,
    /// Opacity at the start of that transition.
    pub from: f32,
    /// Whether to fade in, or fade to zero and stop.
    pub playing: bool,
    /// Duration of either direction of the visibility fade.
    pub fade: Duration,
}

/// A single measured sprite in window client coordinates.
#[derive(Clone, Copy, PartialEq)]
pub struct SpritePlacement {
    /// Logical bounds of one sprite frame.
    pub bounds: Bounds<Pixels>,
    /// Logical clip in window client coordinates.
    pub clip: Bounds<Pixels>,
}

/// Rasterized sprite strip and its premultiplied BGRA upload, prepared off
/// the UI thread to match DXGI composition surfaces.
#[derive(Clone)]
pub struct SpriteSheet {
    /// The source image and its stable identity.
    pub image: Arc<RenderImage>,
    /// Premultiplied BGRA pixels in display order.
    pub bgra: Arc<[u8]>,
}

/// One retained sprite. The owner drops it on UI-thread teardown.
pub trait CompositorSprite {
    /// Uploads changed artwork and applies changed placement and timeline.
    fn update(
        &mut self,
        window: &Window,
        strip: &SpriteSheet,
        placement: SpritePlacement,
        timeline: SpriteTimeline,
    ) -> Result<(), String>;

    /// Stops playback and hides the visual immediately.
    fn stop(&mut self);
}

/// Constructor for one compositor sprite.
pub type CompositorSpriteFactory = fn() -> Box<dyn CompositorSprite>;

struct SpriteFactory(CompositorSpriteFactory);

impl Global for SpriteFactory {}

/// Installs the window platform's sprite factory.
pub fn install_sprite_compositor(factory: CompositorSpriteFactory, cx: &mut App) {
    cx.set_global(SpriteFactory(factory));
}

/// Returns the active platform factory.
#[must_use]
pub fn sprite_compositor(cx: &App) -> Option<CompositorSpriteFactory> {
    cx.try_global::<SpriteFactory>().map(|value| value.0)
}
