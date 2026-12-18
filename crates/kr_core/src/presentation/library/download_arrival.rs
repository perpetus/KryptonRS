//! The native download-arrival flight from download_arrival.cpp:74–148.

use crate::{
    core::geometry::{Point, Rect},
    layout::shell_layout::ShellLayout,
    metrics::downloads::{
        ARRIVAL_BOTTOM_INSET, ARRIVAL_CLEARANCE_RATIO, ARRIVAL_EASING, ARRIVAL_HEIGHT_RATIO,
        ARRIVAL_MAX_HEIGHT, ARRIVAL_ROTATION_FOLLOW, ARRIVAL_SCALE_END, ARRIVAL_SCALE_PEAK,
        ARRIVAL_SCALE_START, ARRIVAL_SIZE, ARRIVAL_STEPS,
    },
    model::layout::TabLayout,
};

/// One linearly interpolated compositor key at the remapped curve time.
#[derive(Clone, Copy, Debug)]
pub struct DownloadArrivalKey {
    pub time: f32,
    pub offset: Point,
    pub scale: f32,
    pub opacity: f32,
    pub rotation_degrees: f32,
}

/// Starts at the page card and flies to the Library control or its reveal edge.
#[must_use]
pub fn download_arrival_targets(
    client: Rect,
    layout: &ShellLayout,
    library_bounds: Rect,
) -> Option<(Point, Point)> {
    if layout.quick || layout.card.is_empty() || client.is_empty() {
        return None;
    }
    let vertical = layout.tabs == TabLayout::Vertical;
    let visible = if vertical {
        layout.sidebar_visible && !layout.sidebar_icon_only
    } else {
        layout.toolbar_visible
    };
    let to = if visible && !library_bounds.is_empty() {
        center(library_bounds)
    } else if vertical {
        Point {
            x: if layout.sidebar_on_right {
                client.right()
            } else {
                client.x
            },
            y: client.y.max(client.bottom() - ARRIVAL_BOTTOM_INSET),
        }
    } else {
        Point {
            x: center(client).x,
            y: client.y,
        }
    };
    Some((center(layout.card), to))
}

const fn center(rect: Rect) -> Point {
    Point {
        x: rect.x + rect.width / 2.0,
        y: rect.y + rect.height / 2.0,
    }
}

/// Generates original flight keys once per start, in client coordinates.
/// The same key sequence can drive the compositor or a rendering fallback.
pub fn download_arrival_keys(
    client: Rect,
    from: Point,
    to: Point,
) -> impl Iterator<Item = DownloadArrivalKey> {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let above = from.y.min(to.y) - client.y;
    let below = client.bottom() - from.y.max(to.y);
    let direction = if below > above { 1.0 } else { -1.0 };
    let height = direction
        * (dx.hypot(dy) * ARRIVAL_HEIGHT_RATIO)
            .min(ARRIVAL_MAX_HEIGHT)
            .min(above.max(below) * ARRIVAL_CLEARANCE_RATIO);
    let origin_x = from.x - client.x - ARRIVAL_SIZE / 2.0;
    let origin_y = from.y - client.y - ARRIVAL_SIZE / 2.0;
    let mut rotation = 0.0;
    (0..=ARRIVAL_STEPS).map(move |step| {
        let progress = f32::from(step) / f32::from(ARRIVAL_STEPS);
        let remaining = 1.0 - progress;
        let eased = if progress < 0.5 {
            2.0 * progress * progress
        } else {
            1.0 - 2.0 * remaining * remaining
        };
        let arc = 4.0 * eased * (1.0 - eased);
        let scale = if progress < 0.5 {
            lerp(ARRIVAL_SCALE_START, ARRIVAL_SCALE_PEAK, 2.0 * progress)
        } else {
            lerp(ARRIVAL_SCALE_PEAK, ARRIVAL_SCALE_END, 2.0 * progress - 1.0)
        };
        let opacity = if progress < 0.3 {
            0.3 + progress * 2.0
        } else if progress < 0.98 {
            (0.9 + (progress - 0.3) / 6.0).min(1.0)
        } else {
            10.0 * remaining
        };
        if step != 0 {
            let tangent = (dy + 4.0 * height * (1.0 - 2.0 * eased)).atan2(dx);
            rotation = lerp(
                rotation,
                tangent * 180.0 / std::f32::consts::PI,
                ARRIVAL_ROTATION_FOLLOW,
            );
        }
        DownloadArrivalKey {
            time: keyframe_time(step, progress),
            offset: Point {
                x: origin_x + dx * eased,
                y: origin_y + dy * eased + height * arc,
            },
            scale,
            opacity,
            rotation_degrees: rotation,
        }
    })
}

#[expect(
    clippy::float_cmp,
    reason = "the final key has exactly unit progress, as required by std::lerp"
)]
fn lerp(from: f32, to: f32, t: f32) -> f32 {
    // Preserve the monotonic interpolation when rotations change sign.
    if (from <= 0.0 && to >= 0.0) || (from >= 0.0 && to <= 0.0) {
        return t * to + (1.0 - t) * from;
    }
    if t == 1.0 {
        return to;
    }
    let interpolated = from + t * (to - from);
    if (t > 1.0) == (to > from) {
        to.max(interpolated)
    } else {
        to.min(interpolated)
    }
}

fn curve(t: f32, first: f32, second: f32) -> f32 {
    let inv = 1.0 - t;
    3.0 * inv * inv * t * first + 3.0 * inv * t * t * second + t * t * t
}

fn keyframe_time(step: u16, progress: f32) -> f32 {
    if step == 0 || step == ARRIVAL_STEPS {
        return progress;
    }
    let (x1, y1, x2, y2) = ARRIVAL_EASING;
    let mut low = 0.0;
    let mut high = 1.0;
    for _ in 0..16 {
        let mid = f32::midpoint(low, high);
        if curve(mid, y1, y2) < progress {
            low = mid;
        } else {
            high = mid;
        }
    }
    curve(f32::midpoint(low, high), x1, x2)
}
