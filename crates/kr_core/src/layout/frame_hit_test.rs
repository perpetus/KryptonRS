//! Classify client, resize and window move hit regions.

use crate::core::geometry::{Point, Rect};

/// How the window should handle a pointer hit in its frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameHit {
    Client,
    Caption,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// Cached client geometry in DIPs. The window supplies the system resize extents.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameGeometry {
    pub client: Rect,
    pub resize_x: f32,
    pub resize_y: f32,
    pub resizable: bool,
    pub fullscreen: bool,
}

/// Resize edges take priority over window move regions, with corners first.
#[must_use]
pub fn hit_test_frame(frame: &FrameGeometry, point: Point, draggable: &[Rect]) -> FrameHit {
    if frame.fullscreen || !frame.client.contains(point) {
        return FrameHit::Client;
    }
    if frame.resizable {
        let left = point.x < frame.client.x + frame.resize_x;
        let right = point.x >= frame.client.right() - frame.resize_x;
        let top = point.y < frame.client.y + frame.resize_y;
        let bottom = point.y >= frame.client.bottom() - frame.resize_y;
        match (top, bottom, left, right) {
            (true, _, true, _) => return FrameHit::TopLeft,
            (true, _, _, true) => return FrameHit::TopRight,
            (true, _, _, _) => return FrameHit::Top,
            (_, true, true, _) => return FrameHit::BottomLeft,
            (_, true, _, true) => return FrameHit::BottomRight,
            (_, true, _, _) => return FrameHit::Bottom,
            (_, _, true, _) => return FrameHit::Left,
            (_, _, _, true) => return FrameHit::Right,
            _ => {}
        }
    }
    if draggable.iter().any(|region| region.contains(point)) {
        FrameHit::Caption
    } else {
        FrameHit::Client
    }
}
