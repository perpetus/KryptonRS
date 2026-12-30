//! The window's own material behind chrome that slides over the page.
//!
//! Docked chrome is clear and shows the material that the system draws behind
//! the window. A slide-out bar lies over the page instead, so the platform puts
//! the same material on a layer of the bar's own, beneath what the interface
//! draws. Until that layer has its brush, and where the system can't draw one,
//! the bar stands on an opaque floor.

use std::sync::Arc;

use gpui::{App, CompositorMotion, Context, Global, Pixels, Render, Rgba, Window};
use kr_core::{core::geometry::Rect, presentation::theme::WindowMaterial};
use kr_ui::color::{mix, opaque};

use super::{backdrop::core_color_to_rgba, popup_backdrop::PopupBackdropRectPx};

/// What a slide-out bar asks of its material.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RevealMaterialSpec {
    /// The window's material and its tint.
    pub material: WindowMaterial,
    /// Opaque colour for when the system can't draw the material.
    pub floor: Rgba,
    /// The bar inside its window, in physical pixels.
    pub rect: PopupBackdropRectPx,
    pub scale_factor: f32,
    pub corner_radius_dip: f32,
}

/// A bar's native material, owned by the view that draws the bar.
pub trait RevealMaterialHandle {
    /// Restyles or moves the material.
    fn set_spec(&self, spec: RevealMaterialSpec, cx: &mut App);

    /// Calls back once the material starts or stops showing.
    fn set_on_change(&self, callback: Box<dyn Fn(&mut App)>);

    /// Whether the system draws the material now.
    fn shows(&self, cx: &App) -> bool;

    /// Sets how much of the material shows.
    fn set_opacity(&self, opacity: f32);

    /// Moves the material as `motion` moves the window's own surfaces.
    fn play_slide(&self, motion: &CompositorMotion<'_>) -> bool;

    /// Puts the material back in its place.
    fn stop_slide(&self);
}

/// Attaches a material that shows nothing until its opacity is set.
pub type RevealMaterialInstaller = Arc<
    dyn Fn(&Window, RevealMaterialSpec, &mut App) -> Box<dyn RevealMaterialHandle> + Send + Sync,
>;

struct Installer(RevealMaterialInstaller);

impl Global for Installer {}

/// Registers the platform's material for slide-out bars, once at startup.
pub fn init_reveal_material(installer: RevealMaterialInstaller, cx: &mut App) {
    cx.set_global(Installer(installer));
}

/// Whether the platform can put a material behind a slide-out bar.
pub(crate) fn available(cx: &App) -> bool {
    cx.has_global::<Installer>()
}

/// Where a bar is drawn in its window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BarPlace {
    /// The bar without its shadow, in the window's own coordinates.
    pub bounds: Rect,
    pub radius: Pixels,
    pub opacity: f32,
}

/// What the interface paints beneath a bar's controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum BarFill {
    /// An opaque colour.
    Floor(Rgba),
    /// Nothing: the material shows.
    Clear,
}

/// A slide-out bar's material over its life.
#[derive(Default)]
pub(crate) struct RevealMaterial {
    handle: Option<Box<dyn RevealMaterialHandle>>,
    spec: Option<RevealMaterialSpec>,
    shows: bool,
}

impl RevealMaterial {
    /// Puts the material behind a bar and says what to paint over it. Without
    /// a `material` the bar gives its own up and stands on `overlay`.
    pub(crate) fn place<V: Render>(
        &mut self,
        material: Option<WindowMaterial>,
        overlay: Rgba,
        bar: BarPlace,
        window: &Window,
        cx: &mut Context<V>,
    ) -> BarFill {
        let floor = opaque(overlay);
        let Some(material) = material.filter(|_| available(cx)) else {
            *self = Self::default();
            return BarFill::Floor(floor);
        };
        let tint = core_color_to_rgba(material.tint);
        let scale_factor = window.scale_factor();
        let spec = RevealMaterialSpec {
            material,
            floor: mix(floor, opaque(tint), tint.a),
            rect: device_rect(bar.bounds, scale_factor),
            scale_factor,
            corner_radius_dip: bar.radius.into(),
        };
        if self.spec != Some(spec) {
            self.spec = Some(spec);
            self.apply(spec, window, cx);
        }
        self.shows = self.handle.as_ref().is_some_and(|handle| handle.shows(cx));
        if let Some(handle) = &self.handle {
            handle.set_opacity(if self.shows { bar.opacity } else { 0.0 });
        }
        if self.shows {
            BarFill::Clear
        } else {
            BarFill::Floor(spec.floor)
        }
    }

    fn apply<V: Render>(&mut self, spec: RevealMaterialSpec, window: &Window, cx: &mut Context<V>) {
        if let Some(handle) = &self.handle {
            handle.set_spec(spec, cx);
            return;
        }
        let Some(installer) = cx
            .try_global::<Installer>()
            .map(|installer| Arc::clone(&installer.0))
        else {
            return;
        };
        let handle = installer(window, spec, cx);
        let view = cx.entity().downgrade();
        handle.set_on_change(Box::new(move |cx| {
            drop(view.update(cx, |_, cx| cx.notify()));
        }));
        self.handle = Some(handle);
    }

    /// Whether the system draws the material, as of the last frame.
    pub(crate) const fn shows(&self) -> bool {
        self.shows
    }

    /// Hides the material while its bar isn't drawn.
    pub(crate) fn hide(&self) {
        if let Some(handle) = &self.handle {
            handle.set_opacity(0.0);
        }
    }

    pub(crate) fn play_slide(&self, motion: &CompositorMotion<'_>) {
        if let Some(handle) = self.handle.as_ref().filter(|_| self.shows) {
            // One that stays behind has said so in the log.
            let _moves = handle.play_slide(motion);
        }
    }

    pub(crate) fn stop_slide(&self) {
        if let Some(handle) = &self.handle {
            handle.stop_slide();
        }
    }
}

/// `bounds` on whole physical pixels.
#[expect(
    clippy::cast_possible_truncation,
    reason = "window coordinates are far inside i32 once rounded"
)]
fn device_rect(bounds: Rect, scale_factor: f32) -> PopupBackdropRectPx {
    let snap = |length: f32| (length * scale_factor).round() as i32;
    let (x_px, y_px) = (snap(bounds.x), snap(bounds.y));
    PopupBackdropRectPx {
        x_px,
        y_px,
        width_px: (snap(bounds.right()) - x_px).max(0),
        height_px: (snap(bounds.bottom()) - y_px).max(0),
    }
}
