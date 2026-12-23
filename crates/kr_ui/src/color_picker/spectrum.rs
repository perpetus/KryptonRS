//! The hue and saturation square: hue runs along it and saturation falls from
//! its top edge. It always shows full value, as WinUI's does.

use gpui::{
    Bounds, Corners, Pixels, Window, fill, linear_color_stop, linear_gradient, point, px, size,
};

use super::hsv::{Hsv, opaque};
use crate::color::argb;

/// Hue is linear in RGB between these six corners.
const SEGMENTS: u8 = 6;

pub(super) fn paint(bounds: Bounds<Pixels>, radius: Pixels, window: &mut Window) {
    let edge = |index: u8| (bounds.size.width * (f32::from(index) / f32::from(SEGMENTS))).round();
    let hue = |index: u8| {
        opaque(
            Hsv {
                h: 60.0 * f32::from(index),
                s: 1.0,
                v: 1.0,
            }
            .rgb(),
        )
    };
    for index in 0..SEGMENTS {
        let (from, to) = (edge(index), edge(index + 1));
        let left = if index == 0 { radius } else { px(0.0) };
        let right = if index + 1 == SEGMENTS {
            radius
        } else {
            px(0.0)
        };
        window.paint_quad(
            fill(
                Bounds::new(
                    point(bounds.origin.x + from, bounds.origin.y),
                    size(to - from, bounds.size.height),
                ),
                linear_gradient(
                    90.0,
                    linear_color_stop(hue(index), 0.0),
                    linear_color_stop(hue(index + 1), 1.0),
                ),
            )
            .corner_radii(Corners {
                top_left: left,
                bottom_left: left,
                top_right: right,
                bottom_right: right,
            }),
        );
    }
    window.paint_quad(
        fill(
            bounds,
            linear_gradient(
                180.0,
                linear_color_stop(argb(0x00FF_FFFF), 0.0),
                linear_color_stop(argb(0xFFFF_FFFF), 1.0),
            ),
        )
        .corner_radii(radius),
    );
}
