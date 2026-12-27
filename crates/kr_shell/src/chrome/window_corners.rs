//! The corners of the windows whose frame the system leaves to Krypton.

use gpui::{Corners, Pixels, px};
use kr_core::{core::geometry::Rect, model::window::WindowState};
use kr_ui::Theme;

/// The corners in Krypton's own look.
const KRYPTON_RADIUS: Pixels = px(8.0);
/// How far a surface may end from the window's edge and still touch it.
const EDGE_SLACK: f32 = 0.5;

/// The radius of a window's corners in the look, through the Corners setting.
pub(super) fn window_radius(theme: &Theme) -> Pixels {
    theme.corner(|corners| corners.dialog, KRYPTON_RADIUS)
}

/// The radius the browser window's corners have while it lies free on the
/// desktop. Zero on the systems that round their windows themselves.
#[must_use]
pub fn browser_window_radius(theme: &Theme) -> Pixels {
    if cfg!(target_os = "linux") {
        window_radius(theme)
    } else {
        px(0.0)
    }
}

/// How to round a surface that covers `region` of the browser window, so that
/// it stays inside the window's own corners. `None` when it reaches none.
pub(crate) fn surface_corners(
    window: &WindowState,
    region: Rect,
    radius: Pixels,
) -> Option<Corners<Pixels>> {
    if radius <= px(0.0) || region.is_empty() || !window.shows_corners() {
        return None;
    }
    let client = window.client;
    let left = region.x <= client.x + EDGE_SLACK;
    let top = region.y <= client.y + EDGE_SLACK;
    let right = region.x + region.width >= client.x + client.width - EDGE_SLACK;
    let bottom = region.y + region.height >= client.y + client.height - EDGE_SLACK;
    let round_if = |touches: bool| if touches { radius } else { px(0.0) };
    let corners = Corners {
        top_left: round_if(top && left),
        top_right: round_if(top && right),
        bottom_right: round_if(bottom && right),
        bottom_left: round_if(bottom && left),
    };
    (corners != Corners::default()).then_some(corners)
}
