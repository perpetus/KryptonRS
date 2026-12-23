//! What setup draws behind its card: the page area in the window's theme, the
//! circle a colour change spreads in, and the veil over the whole window
//! (`OnboardingBackdrop`, `RenderBackdrops` and `Reveal` in
//! `onboarding_view.cpp`).

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Corners, Div, ImageFrame, ImageSource, ObjectFit, Pixels, RenderImage,
    Rgba, canvas, div, img, point, px, size,
};
use kr_core::core::geometry::{Point, Rect};
use kr_ui::{
    assets::grain_pixels_bgra,
    tokens::{motion::curves, settings::ONBOARDING},
};

use crate::{
    ShellSession,
    chrome::{
        backdrop::{GRAIN_TEXTURE_PATH, core_color_to_rgba, render_gradient_frame},
        gradient_renderer::RenderedGradient,
    },
    host::ChromeSurface,
};

use super::{
    motion::{Clock, Tween},
    style::OnboardingStyle,
};

/// The window's theme as it last finished drawing, for the whole client area.
#[derive(Clone)]
pub(super) struct Backdrop {
    base: Rgba,
    frame: Option<RenderedGradient>,
    texture: f32,
}

impl Backdrop {
    /// The newest theme, and whether its gradient has caught up with it.
    pub(super) fn newest(
        session: &ShellSession,
        style: &OnboardingStyle,
        cx: &App,
    ) -> (Self, bool) {
        if style.high_contrast {
            return (
                Self {
                    base: style.card,
                    frame: None,
                    texture: 0.0,
                },
                true,
            );
        }
        let gradient = session.active_gradient(cx);
        let frame = session
            .backdrop_entity(ChromeSurface::Onboarding)
            .read(cx)
            .shown()
            .cloned();
        let current = gradient.layers().is_empty()
            || frame
                .as_ref()
                .is_some_and(|frame| frame.coverage.gradient == gradient);
        (
            Self {
                base: core_color_to_rgba(gradient.base),
                frame,
                texture: session.workspace_texture().clamp(0.0, 1.0),
            },
            current,
        )
    }

    /// The part of the client-sized backdrop behind `area`, whose element
    /// clips it.
    fn layer(&self, client: Rect, area: Rect) -> Div {
        div()
            .absolute()
            .left(px(client.x - area.x))
            .top(px(client.y - area.y))
            .w(px(client.width))
            .h(px(client.height))
            .bg(self.base)
            .children(
                self.frame
                    .clone()
                    .map(|frame| render_gradient_frame(frame, 1.0, client, 0.0, 0.0)),
            )
            .when(self.texture > 0.0, |layer| {
                layer.child(
                    img(ImageSource::Resource(gpui::Resource::Embedded(
                        GRAIN_TEXTURE_PATH.into(),
                    )))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Fill)
                    .opacity(self.texture),
                )
            })
    }

    /// The backdrop inside a circle, for one spreading from `center`.
    fn circle(&self, client: Rect, area: Rect, center: Point, radius: f32) -> Div {
        let bounds = Rect {
            x: center.x - radius,
            y: center.y - radius,
            width: 2.0 * radius,
            height: 2.0 * radius,
        };
        div()
            .absolute()
            .left(px(bounds.x - area.x))
            .top(px(bounds.y - area.y))
            .w(px(bounds.width))
            .h(px(bounds.height))
            .rounded(px(radius))
            .overflow_hidden()
            .child(self.layer(client, bounds))
    }
}

/// The distance from `from` to the farthest corner of `area`.
fn reach(area: Rect, from: Point) -> f32 {
    let x = (from.x - area.x).max(area.right() - from.x);
    let y = (from.y - area.y).max(area.bottom() - from.y);
    x.hypot(y)
}

/// A new colour spreading over the old one.
struct Reveal {
    origin: Point,
    /// Starts once the new gradient is drawn.
    progress: Option<Tween>,
}

pub(super) struct Page {
    /// What the page shows now. It keeps the old theme under a reveal.
    shown: Option<Backdrop>,
    newest: Option<Backdrop>,
    reveal: Option<Reveal>,
    reveal_serial: u32,
    /// The plain wash over the theme, lifted while the page is the colour field.
    tint: Tween,
    grain: Option<Arc<RenderImage>>,
}

impl Page {
    pub(super) fn new(reveal_serial: u32, now: Instant) -> Self {
        Self {
            shown: None,
            newest: None,
            reveal: None,
            reveal_serial,
            tint: Tween::rest(1.0, now),
            grain: grain_image(),
        }
    }

    /// Takes the newest theme and starts or ends the circle that spreads it.
    pub(super) fn follow(
        &mut self,
        newest: (Backdrop, bool),
        reveal: (u32, Point),
        painting: bool,
        clock: Clock,
        slow_ms: f32,
    ) {
        let (newest, current) = newest;
        let (serial, origin) = reveal;
        if serial != self.reveal_serial {
            self.reveal_serial = serial;
            self.reveal = (clock.animate && serial != 0).then_some(Reveal {
                origin,
                progress: None,
            });
        }
        if let Some(reveal) = &mut self.reveal {
            let progress = match &reveal.progress {
                Some(progress) => Some(*progress),
                None if current => Some(Tween::run(
                    0.0,
                    1.0,
                    slow_ms,
                    0.0,
                    curves::ICON_PACK_SWAP,
                    clock,
                )),
                None => None,
            };
            reveal.progress = progress;
            if progress.is_some_and(|progress| !progress.moving(clock.now)) {
                self.reveal = None;
            }
        }
        if self.reveal.is_none() || self.shown.is_none() {
            self.shown = Some(newest.clone());
        }
        self.newest = Some(newest);
        let wash = if painting { 0.0 } else { 1.0 };
        if (self.tint.target() - wash).abs() > f32::EPSILON {
            self.tint.retarget(
                wash,
                ONBOARDING.content_fade_ms,
                0.0,
                curves::WINUI_TRANSITION,
                clock,
            );
        }
    }

    pub(super) fn moving(&self, now: Instant) -> bool {
        self.tint.moving(now)
            || self
                .reveal
                .as_ref()
                .and_then(|reveal| reveal.progress)
                .is_some_and(|progress| progress.moving(now))
    }

    /// The page area, holding `field` while it is the colour field.
    pub(super) fn element(
        &self,
        client: Rect,
        area: Rect,
        radius: Pixels,
        style: &OnboardingStyle,
        now: Instant,
        field: Option<AnyElement>,
    ) -> Div {
        let circle = self.reveal.as_ref().and_then(|reveal| {
            let radius = reveal.progress?.value(now) * reach(area, reveal.origin);
            let newest = self.newest.as_ref()?;
            (radius > 0.0).then(|| newest.circle(client, area, reveal.origin, radius))
        });
        let tint = self.tint.value(now);
        div()
            .absolute()
            .left(px(area.x - client.x))
            .top(px(area.y - client.y))
            .w(px(area.width.max(0.0)))
            .h(px(area.height.max(0.0)))
            .rounded(radius)
            .overflow_hidden()
            .children(self.shown.as_ref().map(|shown| shown.layer(client, area)))
            .when(tint > 0.0, |page| {
                page.child(div().absolute().inset_0().bg(style.field).opacity(tint))
            })
            .children(circle)
            .when(!style.high_contrast, |page| {
                page.children(self.grain.clone().map(|grain| {
                    grain_layer(grain, point(px(area.x - client.x), px(area.y - client.y)))
                }))
            })
            .children(field)
    }

    /// The cover over the whole window: plain, with the theme blooming out of
    /// `center`.
    pub(super) fn veil(
        &self,
        client: Rect,
        style: &OnboardingStyle,
        bloom: Option<(Point, f32)>,
    ) -> Div {
        let theme = self.newest.as_ref().and_then(|newest| match bloom {
            None => Some(newest.layer(client, client)),
            Some((center, progress)) => {
                let radius = progress * reach(client, center);
                (radius > 0.0).then(|| newest.circle(client, client, center, radius))
            }
        });
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            // The whole theme covers the plain colour, which would only show
            // through it while the veil fades.
            .when(bloom.is_some(), |veil| veil.bg(style.neutral))
            .children(theme)
    }
}

/// The grain, one pixel per DIP, as the scene samples it: with straight alpha.
fn grain_image() -> Option<Arc<RenderImage>> {
    let (pixels, width, height) = grain_pixels_bgra();
    let mut pixels = pixels.to_vec();
    for [blue, green, red, alpha] in pixels.as_chunks_mut::<4>().0 {
        let whole = u16::from((*alpha).max(1));
        for channel in [blue, green, red] {
            let straight = (u16::from(*channel) * 255 + whole / 2) / whole;
            *channel = u8::try_from(straight).unwrap_or(u8::MAX);
        }
    }
    let frame = ImageFrame::from_bgra(width, height, pixels, Duration::ZERO).ok()?;
    Some(Arc::new(RenderImage::from_frames([frame])))
}

/// Tiles the grain from the client origin, `offset` before this element's.
fn grain_layer(grain: Arc<RenderImage>, offset: gpui::Point<Pixels>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let (_, width, height) = grain_pixels_bgra();
            let tile = size(px(width as f32), px(height as f32));
            let first = bounds.origin - offset;
            window.with_element_opacity(Some(ONBOARDING.grain_opacity), |window| {
                let mut y = first.y + tile.height * (offset.y / tile.height).floor();
                while y < bounds.bottom() {
                    let mut x = first.x + tile.width * (offset.x / tile.width).floor();
                    while x < bounds.right() {
                        let at = Bounds::new(point(x, y), tile);
                        if let Err(error) = window.paint_image(
                            at,
                            at,
                            Corners::default(),
                            Arc::clone(&grain),
                            0,
                            false,
                        ) {
                            log::warn!("onboarding: the grain could not be drawn: {error}");
                            return;
                        }
                        x += tile.width;
                    }
                    y += tile.height;
                }
            });
        },
    )
    .absolute()
    .inset_0()
}
