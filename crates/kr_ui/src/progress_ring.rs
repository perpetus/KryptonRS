//! A round progress stroke, drawn clockwise from the top.

use gpui::prelude::*;
use gpui::{
    App, Bounds, IntoElement, Path, PathBuilder, Pixels, RenderOnce, Rgba, Window, canvas, point,
    px,
};

/// A determinate ring over a full-circle track.
#[derive(IntoElement)]
pub struct ProgressRing {
    pub size: Pixels,
    pub stroke: Pixels,
    pub track: Rgba,
    pub fill: Rgba,
    pub progress: f32,
    /// Where the arc starts, in turns from the top.
    pub turn: f32,
}

impl RenderOnce for ProgressRing {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let Self {
            size,
            stroke,
            track,
            fill,
            progress,
            turn,
        } = self;
        canvas(
            move |bounds, _, _| {
                (
                    arc(bounds, stroke, 0.0, 1.0),
                    arc(bounds, stroke, turn, progress.clamp(0.0, 1.0)),
                )
            },
            move |_, (whole, done), window, _| {
                if let Some(whole) = whole {
                    window.paint_path(whole, track);
                }
                if let Some(done) = done {
                    window.paint_path(done, fill);
                }
            },
        )
        .size(size)
    }
}

/// `portion` of the circle inscribed in `bounds`, inset by half the stroke.
fn arc(bounds: Bounds<Pixels>, stroke: Pixels, turn: f32, portion: f32) -> Option<Path> {
    if portion <= 0.0 {
        return None;
    }
    let radius = (bounds.size.width - stroke) / 2.0;
    let center = bounds.center();
    let radii = point(radius, radius);
    let endpoint = |fraction: f32| {
        let angle = std::f32::consts::TAU * (turn + fraction);
        point(
            center.x + radius * angle.sin(),
            center.y - radius * angle.cos(),
        )
    };
    let mut path = PathBuilder::stroke(stroke);
    path.move_to(endpoint(0.0));
    let first = portion.min(0.5);
    path.arc_to(radii, px(0.0), false, true, endpoint(first));
    if portion > first {
        path.arc_to(radii, px(0.0), false, true, endpoint(portion));
    }
    path.build().ok()
}
