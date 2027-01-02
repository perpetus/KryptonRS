//! Window-aligned workspace backdrop combining base colour, off-thread dithered
//! gradient bitmap, and hard-light grain texture (`theme_backdrop.cpp:99-214`).

use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    App, Bounds, Corners, Entity, ImageSource, IntoElement, ObjectFit, Pixels, RenderOnce, Rgba,
    WeakEntity, Window, canvas, div, img, point, px, size,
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
use kr_ui::{
    ActiveTheme as _,
    compositor_backdrop::{BackdropBitmap, BackdropBlend},
};

/// Logical asset path served by [`kr_ui::KrAssets`] for the hard-light grain texture.
pub(crate) const GRAIN_TEXTURE_PATH: &str = "textures/grain-bg.png";

use crate::{
    ShellSession,
    chrome::{
        gradient_native,
        gradient_renderer::{GradientCoverage, GradientRequest, GradientSurface, RenderedGradient},
        workspace_backdrop_swipe::SwipeLayer,
    },
};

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
            this.clear(cx);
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
    surface.update(cx, |this, cx| {
        if high_contrast || scale <= 0.0 || gradient.layers().is_empty() {
            this.clear(cx);
        } else {
            this.retain_for_theme(gradient, scale, cx);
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
    retained: bool,
    swipe: Option<SwipeLayer>,
    session: Option<WeakEntity<ShellSession>>,
    corners: Corners<Pixels>,
}

impl ThemeBackdropView {
    pub(crate) fn new(
        surface: Entity<GradientSurface>,
        base: Rgba,
        client: Rect,
        region: Rect,
        texture: f32,
        retained: bool,
    ) -> Self {
        Self {
            surface,
            base,
            region,
            client,
            texture,
            retained,
            swipe: None,
            session: None,
            corners: Corners::default(),
        }
    }

    /// Rounds the corners, for a page that stands on the chrome.
    pub(crate) fn rounded(mut self, corners: Corners<Pixels>) -> Self {
        self.corners = corners;
        self
    }

    /// Adds the neighbouring workspace frame a swipe is fading in.
    pub(crate) fn with_swipe(
        mut self,
        swipe: Option<SwipeLayer>,
        session: WeakEntity<ShellSession>,
    ) -> Self {
        self.swipe = swipe;
        self.session = Some(session);
        self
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

        let surface = self.surface.read(cx);
        let animate = theme.animations_enabled(cx);
        let now = Instant::now();
        let blend = (animate && !high_contrast)
            .then(|| surface.blend(now))
            .flatten();
        let mut frames = [None, None];
        let mut running = false;
        if !high_contrast {
            if let Some((previous, fraction, animated)) = blend {
                frames = [
                    Some((previous.clone(), 1.0)),
                    surface.shown().map(|frame| (frame.clone(), fraction)),
                ];
                running = animated;
            } else if let Some(shown) = surface.shown() {
                frames[0] = Some((shown.clone(), 1.0));
            }
        }
        let scale = window.scale_factor();
        let snap = |offset: f32| (offset * scale + 0.5).floor();
        let req_origin_x = snap(self.region.x - self.client.x);
        let req_origin_y = snap(self.region.y - self.client.y);
        let req_client = self.client;
        let viewport = window.viewport_size();
        // A swipe preview is drawn in the scene over whichever frames show.
        let swipe = self
            .swipe
            .filter(|layer| animate && !high_contrast && (layer.fraction > 0.0 || layer.running));
        let native = if self.retained && running && swipe.is_none() {
            let clock = surface.backdrop_clock();
            if let ([Some((old, _)), Some((new, _))], Some((started, duration, from))) =
                (&frames, clock)
            {
                let bounds = Bounds::new(point(px(0.0), px(0.0)), viewport);
                let bitmap = |frame: &RenderedGradient| BackdropBitmap {
                    image: frame.image.clone(),
                    bounds: image_bounds(
                        frame.coverage,
                        bounds,
                        req_client,
                        req_origin_x,
                        req_origin_y,
                    ),
                };
                gradient_native::retain(
                    self.surface.downgrade(),
                    BackdropBlend {
                        previous: bitmap(old),
                        target: bitmap(new),
                        viewport,
                        started,
                        duration,
                        from,
                    },
                    window,
                    cx,
                )
            } else {
                false
            }
        } else {
            false
        };
        if running && !native {
            window.request_animation_frame();
            let weak = self.surface.downgrade();
            window.on_next_frame(move |_, cx| {
                drop(weak.update(cx, |state, _| {
                    state.discard_completed_blend(Instant::now());
                }));
            });
        }
        if native {
            frames = [None, None];
        }
        let mut texture = if high_contrast {
            0.0
        } else {
            self.texture.clamp(0.0, 1.0)
        };
        let swipe_frame = swipe.map(|layer| {
            let fraction = layer.fraction.clamp(0.0, 1.0);
            texture += (layer.texture.clamp(0.0, 1.0) - texture) * fraction;
            if layer.running {
                window.request_animation_frame();
                if let Some(session) = self.session.clone() {
                    window.on_next_frame(move |_, cx| {
                        drop(session.update(cx, |session, cx| {
                            session.settle_swipe_backdrop(cx);
                        }));
                    });
                }
            }
            (layer.frame, fraction)
        });

        let corners = self.corners;
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .rounded_tl(corners.top_left)
            .rounded_tr(corners.top_right)
            .rounded_bl(corners.bottom_left)
            .rounded_br(corners.bottom_right)
            .when(!native, |el| el.bg(bg))
            .children(
                frames
                    .into_iter()
                    .flatten()
                    .chain(swipe_frame)
                    .filter(|(_, opacity)| *opacity > 0.0)
                    .map(move |(rendered, opacity)| {
                        render_gradient_frame(
                            rendered,
                            opacity,
                            req_client,
                            req_origin_x,
                            req_origin_y,
                            corners,
                        )
                    }),
            )
            .when(texture > 0.0, |el| {
                el.child(
                    img(ImageSource::Resource(gpui::Resource::Embedded(
                        GRAIN_TEXTURE_PATH.into(),
                    )))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded_tl(corners.top_left)
                    .rounded_tr(corners.top_right)
                    .rounded_bl(corners.bottom_left)
                    .rounded_br(corners.bottom_right)
                    .object_fit(ObjectFit::Fill)
                    .opacity(texture),
                )
            })
    }
}

pub(crate) fn render_gradient_frame(
    rendered: RenderedGradient,
    opacity: f32,
    client: Rect,
    req_origin_x: f32,
    req_origin_y: f32,
    corners: Corners<Pixels>,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<_>, (), window, _| {
            let image_bounds = image_bounds(
                rendered.coverage,
                bounds,
                client,
                req_origin_x,
                req_origin_y,
            );
            window.with_element_opacity(Some(opacity), |window| {
                drop(window.paint_image(bounds, image_bounds, corners, rendered.image, 0, false));
            });
        },
    )
    .absolute()
    .inset_0()
}

fn image_bounds(
    cov: GradientCoverage,
    bounds: Bounds<Pixels>,
    client: Rect,
    req_origin_x: f32,
    req_origin_y: f32,
) -> Bounds<Pixels> {
    let dx = (cov.origin.x - req_origin_x) / cov.scale;
    let dy = (cov.origin.y - req_origin_y) / cov.scale;
    let img_w = cov.width as f32 / cov.scale;
    let img_h = cov.height as f32 / cov.scale;
    // Keep the last raster covering the backdrop during a resize.
    if cov.client != client
        || dx > 0.0
        || dy > 0.0
        || px(dx + img_w) < bounds.size.width
        || px(dy + img_h) < bounds.size.height
    {
        bounds
    } else {
        Bounds {
            origin: point(bounds.origin.x + px(dx), bounds.origin.y + px(dy)),
            size: size(px(img_w), px(img_h)),
        }
    }
}
