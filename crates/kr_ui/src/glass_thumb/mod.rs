//! Switches and sliders whose thumb turns to glass while it is held.
//!
//! A thumb at rest is a plain capsule. Held, it grows, clears and bends the
//! track beneath it. The motion runs in a view of its own, so the page around
//! a control is not drawn again for it, and nothing runs once it settles.

mod image;
mod lens;
mod slider;
mod switch;

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use gpui::{
    App, Bounds, BoxShadow, ContentMask, Corners, ImageFrame, Pixels, RenderImage, Rgba, Window,
    fill, point, px, size,
};

use self::{
    image::{Capsule, Color, Scene},
    lens::Lens,
};
use crate::{
    ActiveTheme as _,
    spring::{Clock, Spring},
    tokens::glass_controls::{GlassThumb, HOLD_SPRING, LENS_SPRING},
};

pub use slider::GlassSlider;
pub(crate) use switch::{GlassSwitch, SwitchColors};

/// Closest a spring comes to its target before it counts as there.
const SETTLED: f32 = 0.002;
/// How many sigmas of shadow a picture keeps around the thumb.
const SHADOW_REACH: f32 = 2.5;

/// The motion of one thumb between resting and being held.
#[derive(Clone, Copy, Debug)]
struct Grip {
    held: Spring,
    strength: Spring,
}

impl Grip {
    const fn rest(thumb: &GlassThumb, clock: Clock) -> Self {
        Self {
            held: Spring::rest(0.0, clock.now),
            strength: Spring::rest(thumb.rest_strength, clock.now),
        }
    }

    fn hold(&mut self, held: bool, thumb: &GlassThumb, clock: Clock) {
        let (hold, strength) = if held {
            (1.0, thumb.held_strength)
        } else {
            (0.0, thumb.rest_strength)
        };
        self.held.retarget(hold, HOLD_SPRING, clock);
        self.strength.retarget(strength, LENS_SPRING, clock);
    }

    /// Whether another frame is due. The lens of an opaque thumb cannot be
    /// seen, so it does not keep a released control drawing.
    fn moving(&self, clock: Clock) -> bool {
        self.held.moving(clock.now, SETTLED)
            || self.held.target() > 0.0 && self.strength.moving(clock.now, SETTLED)
    }

    fn pose(&self, clock: Clock) -> Pose {
        let held = if self.moving(clock) {
            self.held.value(clock.now)
        } else {
            self.held.target()
        };
        Pose {
            held,
            strength: self.strength.value(clock.now),
        }
    }
}

/// One frame of a thumb.
#[derive(Clone, Copy, Debug)]
struct Pose {
    held: f32,
    strength: f32,
}

/// A control's parts in device pixels from its own top left corner.
#[derive(Clone, Copy, Debug)]
struct Parts {
    track: Capsule,
    track_color: Rgba,
    fill: Option<(Capsule, Rgba)>,
    /// The thumb at rest, on whole pixels when it stands still.
    thumb: Capsule,
    thumb_color: Rgba,
}

/// The picture shown last, freed when the next one takes its place.
type LastPicture = Rc<RefCell<Option<Arc<RenderImage>>>>;

/// Draws a control at `origin`.
fn paint(
    parts: &Parts,
    pose: Pose,
    (thumb, lens): (&GlassThumb, &Lens),
    origin: gpui::Point<Pixels>,
    last: &LastPicture,
    window: &mut Window,
) {
    let scale = window.scale_factor();
    let place = |x: f32, y: f32, width: f32, height: f32| {
        Bounds::new(
            origin + point(px(x / scale), px(y / scale)),
            size(px(width / scale), px(height / scale)),
        )
    };
    let bounds = |shape: Capsule| {
        let (half_x, half_y) = shape.half;
        place(
            shape.center.0 - half_x,
            shape.center.1 - half_y,
            2.0 * half_x,
            2.0 * half_y,
        )
    };
    let flat = |shape: Capsule, color: Rgba, window: &mut Window| {
        let bounds = bounds(shape);
        window.paint_quad(fill(bounds, color).corner_radii(bounds.size.height / 2.0));
    };
    let track = |window: &mut Window| {
        flat(parts.track, parts.track_color, window);
        if let Some((shape, color)) = parts.fill {
            flat(shape, color, window);
        }
    };

    let grown = 1.0 + (thumb.held_scale / thumb.rest_scale - 1.0) * pose.held;
    let half = (parts.thumb.half.0 * grown, parts.thumb.half.1 * grown);
    let unit = 2.0 * half.1 / thumb.height;
    let picture = (pose.held.abs() > SETTLED).then(|| {
        let reach = SHADOW_REACH * thumb.shadow_blur * unit;
        let drop = thumb.shadow_offset * unit;
        let (x, y) = parts.thumb.center;
        let left = (x - half.0 - reach).floor();
        let top = (y - half.1 - reach + drop).floor();
        let width = (x + half.0 + reach).ceil() - left;
        let height = (y + half.1 + reach + drop).ceil() - top;
        (left, top, width, height)
    });

    let Some((left, top, width, height)) = picture else {
        free(last, window);
        track(window);
        let bounds = bounds(parts.thumb);
        let radii = Corners::all(bounds.size.height / 2.0);
        window.paint_drop_shadows(
            bounds,
            radii,
            &[BoxShadow {
                color: gpui::black().opacity(thumb.shadow_opacity),
                offset: point(px(0.0), px(thumb.shadow_offset * unit / scale)),
                blur_radius: px(thumb.shadow_blur * unit / scale),
                spread_radius: px(0.0),
                inset: false,
            }],
        );
        window.paint_quad(fill(bounds, parts.thumb_color).corner_radii(radii));
        return;
    };

    // The picture carries the track beneath the thumb, so the track itself is
    // drawn only on either side of it.
    let (track_left, track_right) = (
        parts.track.center.0 - parts.track.half.0,
        parts.track.center.0 + parts.track.half.0,
    );
    let mut side = |from: f32, to: f32| {
        if to > from {
            let bounds = place(from, top, to - from, height);
            window.with_content_mask(Some(ContentMask { bounds }), |window| track(window));
        }
    };
    side(track_left, left);
    side(left + width, track_right);

    let moved = |shape: Capsule| Capsule {
        center: (shape.center.0 - left, shape.center.1 - top),
        ..shape
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "whole pixels of a control no larger than a window"
    )]
    let (columns, rows) = (width.max(1.0) as u32, height.max(1.0) as u32);
    let scene = Scene {
        width: columns as usize,
        height: rows as usize,
        track: moved(parts.track),
        track_color: premultiplied(parts.track_color),
        fill: parts
            .fill
            .map(|(shape, color)| (moved(shape), premultiplied(color))),
        thumb: Capsule {
            center: moved(parts.thumb).center,
            half,
        },
        thumb_color: premultiplied(parts.thumb_color),
        solid: (1.0 + (thumb.held_solid - 1.0) * pose.held).clamp(0.0, 1.0),
        held: pose.held.clamp(0.0, 1.0),
        strength: pose.strength,
        unit,
    };
    let pixels = image::draw(&scene, thumb, lens);
    let Ok(frame) = ImageFrame::from_bgra(columns, rows, pixels, Duration::ZERO) else {
        return;
    };
    let image = Arc::new(RenderImage::from_frames([frame]));
    let bounds = place(left, top, width, height);
    if let Err(error) = window.paint_image(
        bounds,
        bounds,
        Corners::default(),
        Arc::clone(&image),
        0,
        false,
    ) {
        log::debug!("a glass thumb was not drawn: {error}");
    }
    free(last, window);
    last.replace(Some(image));
}

fn free(last: &LastPicture, window: &mut Window) {
    if let Some(image) = last.take()
        && let Err(error) = window.drop_image(image)
    {
        log::debug!("a glass thumb's last picture was not freed: {error}");
    }
}

const fn premultiplied(color: Rgba) -> Color {
    let Rgba { r, g, b, a } = color;
    [r * a, g * a, b * a, a]
}

fn clock(cx: &App) -> Clock {
    let theme = cx.theme();
    Clock {
        now: std::time::Instant::now(),
        speed: theme.customization.motion_speed.scale(),
        animate: theme.animations_enabled(cx),
    }
}

/// The nearest whole pixel to a length, at least one.
fn whole(length: Pixels, scale: f32) -> f32 {
    (f32::from(length) * scale).round().max(1.0)
}

/// The nearest length that leaves whole, equal pixels on both sides within
/// `outer`.
fn centred(length: f32, outer: f32) -> f32 {
    2.0f32.mul_add(-((outer - length) / 2.0).round(), outer)
}

/// `area`'s top left corner on a whole pixel, and its size in pixels.
fn pixels_of(area: Bounds<Pixels>, scale: f32) -> (gpui::Point<Pixels>, f32, f32) {
    let snap = |length: Pixels| px((f32::from(length) * scale).round() / scale);
    (
        point(snap(area.origin.x), snap(area.origin.y)),
        (f32::from(area.size.width) * scale).round(),
        (f32::from(area.size.height) * scale).round(),
    )
}
