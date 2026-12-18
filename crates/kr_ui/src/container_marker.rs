//! Tab container indicator stripe (ported from `tab_list_containers.cpp:29-106`).
//!
//! - Vertical tabs: leading edge stripe (`CONTAINERS.marker_edge_width`) clipped
//!   to the tab pill's top-left and bottom-left corner radii.
//! - Horizontal tabs: top stripe (`CONTAINERS.marker_top_height`) inset horizontally
//!   by `corner_radius * CONTAINERS.marker_top_inset_ratio` with
//!   `CONTAINERS.marker_top_radius`.
//! - High Contrast: overrides marker ink to `theme.chrome_ink.text`
//!   (`tab_list_containers.cpp:15-19`).

use gpui::prelude::*;
use gpui::{App, Corners, IntoElement, Pixels, RenderOnce, Rgba, Window, div, px};

use crate::ActiveTheme as _;
use crate::tokens::workspace::CONTAINERS;

/// Orientation of the tab pill carrying a [`ContainerMarker`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContainerMarkerOrientation {
    /// Sidebar / vertical tab: leading-edge vertical bar clipped by the pill corners.
    #[default]
    Vertical,
    /// Top-strip / horizontal tab: inset horizontal bar across the top edge.
    Horizontal,
}

/// Non-interactive container colour marker overlaid inside a tab pill
/// (`ContainerMarker` in `container_marker.hpp` / `tab_list_containers.cpp`).
#[derive(IntoElement)]
pub struct ContainerMarker {
    color: Rgba,
    corners: Corners<Pixels>,
    orientation: ContainerMarkerOrientation,
}

impl ContainerMarker {
    /// Creates a container marker with `color` and tab pill `corners`.
    /// A transparent colour (`a == 0`) renders nothing.
    #[must_use]
    pub fn new(color: Rgba, corners: Corners<Pixels>) -> Self {
        Self {
            color,
            corners,
            orientation: ContainerMarkerOrientation::Vertical,
        }
    }

    /// Sets vertical (leading-edge) or horizontal (top-edge) placement.
    #[must_use]
    pub fn orientation(mut self, orientation: ContainerMarkerOrientation) -> Self {
        self.orientation = orientation;
        self
    }
}

impl RenderOnce for ContainerMarker {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.color.a <= 0.0 {
            return div().into_any_element();
        }
        let theme = cx.theme();
        let ink = if theme.system.high_contrast {
            theme.chrome_ink.text
        } else {
            self.color
        };

        match self.orientation {
            ContainerMarkerOrientation::Vertical => {
                // Full-size corner-clipped wrapper so the leading strip follows the
                // pill's exact top-left and bottom-left radii (`tab_list_containers.cpp:70-86`).
                div()
                    .absolute()
                    .inset_0()
                    .overflow_hidden()
                    .rounded_tl(self.corners.top_left)
                    .rounded_tr(self.corners.top_right)
                    .rounded_br(self.corners.bottom_right)
                    .rounded_bl(self.corners.bottom_left)
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left_0()
                            .w(CONTAINERS.marker_edge_width)
                            .bg(ink),
                    )
                    .into_any_element()
            }
            ContainerMarkerOrientation::Horizontal => {
                let inset_left =
                    px(f32::from(self.corners.top_left) * CONTAINERS.marker_top_inset_ratio);
                let inset_right =
                    px(f32::from(self.corners.top_right) * CONTAINERS.marker_top_inset_ratio);
                div()
                    .absolute()
                    .top_0()
                    .left(inset_left)
                    .right(inset_right)
                    .h(CONTAINERS.marker_top_height)
                    .rounded(CONTAINERS.marker_top_radius)
                    .bg(ink)
                    .into_any_element()
            }
        }
    }
}
