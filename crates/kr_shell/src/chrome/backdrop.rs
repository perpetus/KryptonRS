//! Window-aligned workspace backdrop combining base colour, off-thread dithered
//! gradient bitmap, and hard-light grain texture (`theme_backdrop.cpp:99-214`).

use gpui::prelude::*;
use gpui::{
    App, Bounds, Entity, ImageSource, IntoElement, ObjectFit, RenderOnce, Rgba, Window, canvas,
    div, img, point, px, size,
};
use kr_core::{
    core::{
        color::Color,
        geometry::{Point, Rect},
    },
    model::workspace_theme::WorkspaceTheme,
    presentation::theme_gradient::{
        ThemeGradient, make_linear_theme_gradient, workspace_theme_gradient,
    },
};
use kr_ui::ActiveTheme as _;

/// Logical asset path served by [`kr_ui::KrAssets`] for the hard-light grain texture.
const GRAIN_TEXTURE_PATH: &str = "textures/grain-bg.png";

use crate::chrome::gradient_renderer::{GradientRequest, GradientSurface};

/// Converts a `kr_core::core::color::Color` (0xAARRGGBB) to a GPUI `Rgba`.
#[must_use]
pub(crate) fn core_color_to_rgba(color: Color) -> Rgba {
    Rgba {
        r: f32::from(color.r()) / 255.0,
        g: f32::from(color.g()) / 255.0,
        b: f32::from(color.b()) / 255.0,
        a: f32::from(color.a()) / 255.0,
    }
}

/// Converts a GPUI `Rgba` to a `kr_core::core::color::Color` (0xAARRGGBB).
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Clamped [0, 1] colour channels round into [0, 255]"
)]
pub(crate) fn rgba_to_core_color(rgba: Rgba) -> Color {
    let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::from_argb(ch(rgba.a), ch(rgba.r), ch(rgba.g), ch(rgba.b))
}

/// Resolves the [`ThemeGradient`] for a workspace theme (or default window
/// gradient when no custom points are set), matching `GradientOf` in
/// `theme_backdrop.cpp:99-109`.
#[must_use]
pub(crate) fn resolve_gradient(
    workspace: Option<&WorkspaceTheme>,
    dark: bool,
    fallback_start: Rgba,
    fallback_end: Rgba,
    client: Rect,
) -> ThemeGradient {
    match workspace {
        Some(theme) if theme.point_count > 0 => workspace_theme_gradient(theme, dark),
        _ => make_linear_theme_gradient(
            rgba_to_core_color(fallback_start),
            rgba_to_core_color(fallback_end),
            client,
        ),
    }
}

/// Updates a surface's [`GradientSurface`] entity for the given client/region
/// bounds (called from layout/state updates, never from prepaint or paint).
pub(crate) fn sync_backdrop_surface(
    surface: &Entity<GradientSurface>,
    gradient: ThemeGradient,
    client: Rect,
    region: Rect,
    scale: f32,
    high_contrast: bool,
    cx: &mut App,
) {
    surface.update(cx, |this, cx| {
        if high_contrast || region.is_empty() || client.is_empty() {
            this.clear();
            return;
        }
        let snap = |offset: f32| (offset * scale + 0.5).floor();
        let pixel_origin = Point {
            x: snap(region.x - client.x),
            y: snap(region.y - client.y),
        };
        this.ensure(
            GradientRequest {
                gradient,
                client,
                region,
                pixel_origin,
                scale,
            },
            cx,
        );
    });
}

/// Retains a hidden compact-reveal surface's cached gradient bitmap when the
/// theme and display scale are unchanged, clearing it otherwise.
pub(crate) fn retain_backdrop_surface(
    surface: &Entity<GradientSurface>,
    gradient: ThemeGradient,
    scale: f32,
    high_contrast: bool,
    cx: &mut App,
) {
    surface.update(cx, |this, _| {
        if high_contrast || scale <= 0.0 || gradient.layers().is_empty() {
            this.clear();
        } else {
            this.retain_for_theme(gradient, scale);
        }
    });
}

/// Draws the workspace gradient base colour, dithered bitmap, and optional
/// grain texture across its parent's bounds (`theme_backdrop.cpp:128-214`).
#[derive(IntoElement)]
pub(crate) struct ThemeBackdropView {
    surface: Entity<GradientSurface>,
    base: Rgba,
    region: Rect,
    client: Rect,
    texture: f32,
}

impl ThemeBackdropView {
    pub(crate) const fn new(
        surface: Entity<GradientSurface>,
        base: Rgba,
        client: Rect,
        region: Rect,
        texture: f32,
    ) -> Self {
        Self {
            surface,
            base,
            region,
            client,
            texture,
        }
    }
}

impl RenderOnce for ThemeBackdropView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let high_contrast = theme.system.high_contrast;
        let bg = if high_contrast {
            theme.palette.window_background
        } else {
            self.base
        };

        let shown = (!high_contrast)
            .then(|| self.surface.read(cx).shown().cloned())
            .flatten();
        let scale = window.scale_factor();
        let snap = |offset: f32| (offset * scale + 0.5).floor();
        let req_origin_x = snap(self.region.x - self.client.x);
        let req_origin_y = snap(self.region.y - self.client.y);
        let req_client = self.client;
        let texture = if high_contrast {
            0.0
        } else {
            self.texture.clamp(0.0, 1.0)
        };

        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .bg(bg)
            .when_some(shown, |el, rendered| {
                el.child(
                    canvas(
                        |_, _, _| {},
                        move |bounds: Bounds<_>, (), window, _| {
                            let cov = rendered.coverage;
                            let dx = (cov.origin.x - req_origin_x) / cov.scale;
                            let dy = (cov.origin.y - req_origin_y) / cov.scale;
                            let img_w = cov.width as f32 / cov.scale;
                            let img_h = cov.height as f32 / cov.scale;
                            // Stretch the last rendered gradient to cover the full
                            // surface while a client or sidebar resize raster is in
                            // flight, avoiding a flat-colour flash along the new edge.
                            let image_bounds = if cov.client != req_client
                                || dx > 0.0
                                || dy > 0.0
                                || px(dx + img_w) < bounds.size.width
                                || px(dy + img_h) < bounds.size.height
                            {
                                bounds
                            } else {
                                Bounds {
                                    origin: point(
                                        bounds.origin.x + px(dx),
                                        bounds.origin.y + px(dy),
                                    ),
                                    size: size(px(img_w), px(img_h)),
                                }
                            };
                            drop(window.paint_image(
                                bounds,
                                image_bounds,
                                gpui::Corners::default(),
                                rendered.image,
                                0,
                                false,
                            ));
                        },
                    )
                    .size_full(),
                )
            })
            .when(texture > 0.0, |el| {
                el.child(
                    img(ImageSource::Resource(gpui::Resource::Embedded(
                        GRAIN_TEXTURE_PATH.into(),
                    )))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Fill)
                    .opacity(texture),
                )
            })
    }
}
