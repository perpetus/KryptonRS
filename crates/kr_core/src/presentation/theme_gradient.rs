// SPDX-License-Identifier: MPL-2.0
//! Workspace gradient layer ordering and stops in window-client coordinates.

use std::f32::consts::PI;

use crate::core::{
    color::{Color, mix},
    geometry::{Point, Rect},
};
use crate::metrics::{theme as tokens, workspace_theme};
use crate::model::workspace_theme::{MAX_THEME_POINTS, WorkspaceTheme};

/// Direction or center of a layer in window-client coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GradientKind {
    Linear { angle: f32 },
    Radial { center_x: f32 },
}

/// One color fades between the given positions along its gradient geometry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientLayer {
    pub kind: GradientKind,
    pub color: Color,
    pub start: f32,
    pub end: f32,
}

impl GradientLayer {
    const EMPTY: Self = Self::new(GradientKind::Linear { angle: 0.0 }, Color(0), [0.0, 1.0]);

    const fn new(kind: GradientKind, color: Color, [start, end]: [f32; 2]) -> Self {
        Self {
            kind,
            color,
            start,
            end,
        }
    }

    /// The alpha weight contributed at a normalized distance.
    #[must_use]
    pub const fn opacity(self, at: f32) -> f32 {
        1.0 - ((at - self.start) / (self.end - self.start)).clamp(0.0, 1.0)
    }
}

/// An opaque base and up to three ordered color layers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeGradient {
    pub base: Color,
    layers: [GradientLayer; MAX_THEME_POINTS],
    count: usize,
}

impl ThemeGradient {
    const fn solid(base: Color) -> Self {
        Self {
            base,
            layers: [GradientLayer::EMPTY; MAX_THEME_POINTS],
            count: 0,
        }
    }

    /// Ordered layers, drawn over the base in full-client coordinates.
    #[must_use]
    pub fn layers(&self) -> &[GradientLayer] {
        self.layers.split_at(self.count).0
    }
}

/// Match a top-left to bottom-right brush in the full client area.
#[must_use]
pub fn make_linear_theme_gradient(start: Color, end: Color, client: Rect) -> ThemeGradient {
    let mut result = ThemeGradient::solid(end);
    if start != end && !client.is_empty() {
        let angle = client.width.atan2(-client.height) * 180.0 / PI;
        result.layers[0] = GradientLayer::new(GradientKind::Linear { angle }, start, [0.0, 1.0]);
        result.count = 1;
    }
    result
}

/// Build the fixed layer topology for the one-, two-, or three-color dial.
#[must_use]
pub fn make_theme_gradient(base: Color, colors: &[Color], opacity: f32) -> ThemeGradient {
    let mut result = ThemeGradient::solid(base);
    let layer = |kind, color, stops| GradientLayer::new(kind, mix(base, color, opacity), stops);
    match *colors {
        [color] => result.base = mix(base, color, opacity),
        [first, second] => {
            let angle = tokens::TWO_COLOR_ANGLE;
            result.count = 2;
            result.layers = [
                layer(
                    GradientKind::Linear { angle },
                    second,
                    tokens::TWO_COLOR_STOPS,
                ),
                layer(
                    GradientKind::Linear {
                        angle: angle + 180.0,
                    },
                    first,
                    tokens::TWO_COLOR_STOPS,
                ),
                GradientLayer::EMPTY,
            ];
        }
        [first, second, third] => {
            result.count = 3;
            result.layers = [
                layer(
                    GradientKind::Radial {
                        center_x: tokens::THREE_COLOR_LEFT_CENTER,
                    },
                    first,
                    tokens::THREE_COLOR_LEFT_STOPS,
                ),
                layer(
                    GradientKind::Radial {
                        center_x: tokens::THREE_COLOR_RIGHT_CENTER,
                    },
                    second,
                    tokens::THREE_COLOR_RIGHT_STOPS,
                ),
                layer(
                    GradientKind::Linear {
                        angle: tokens::THREE_COLOR_ANGLE,
                    },
                    third,
                    tokens::THREE_COLOR_STOPS,
                ),
            ];
        }
        _ => {}
    }
    result
}

/// Light themes use a white underlay and a squared opacity ramp.
#[must_use]
pub fn light_workspace_alpha(opacity: f32) -> f32 {
    let intensity = ((opacity - workspace_theme::MIN_OPACITY)
        / (workspace_theme::MAX_OPACITY - workspace_theme::MIN_OPACITY))
        .clamp(0.0, 1.0);
    tokens::LIGHT_MIN_LAYER_ALPHA
        + (tokens::LIGHT_MAX_LAYER_ALPHA - tokens::LIGHT_MIN_LAYER_ALPHA) * (intensity * intensity)
}

/// Resolve the active workspace palette while keeping paint layers in the same coordinate space.
#[must_use]
pub fn make_workspace_gradient(colors: &[Color], opacity: f32, dark: bool) -> ThemeGradient {
    if dark || colors.is_empty() {
        make_theme_gradient(tokens::gradient_base(dark), colors, opacity)
    } else {
        make_theme_gradient(
            tokens::LIGHT_UNDERLAY,
            colors,
            light_workspace_alpha(opacity),
        )
    }
}

/// Endpoints of the line to which a linear layer’s stops are relative.
#[must_use]
#[expect(
    clippy::manual_midpoint,
    reason = "The source computes the half extent with this exact arithmetic order"
)]
pub fn gradient_line(angle: f32, client: Rect) -> [Point; 2] {
    let angle = angle * PI / 180.0;
    let dx = angle.sin();
    let dy = -angle.cos();
    let half = (dx.abs() * client.width + dy.abs() * client.height) / 2.0;
    let x = client.x + client.width / 2.0;
    let y = client.y + client.height / 2.0;
    [
        Point {
            x: x - dx * half,
            y: y - dy * half,
        },
        Point {
            x: x + dx * half,
            y: y + dy * half,
        },
    ]
}

/// Center and radius of a radial layer extending to the farthest client corner.
#[must_use]
pub fn gradient_circle(center_x: f32, client: Rect) -> (Point, f32) {
    (
        Point {
            x: client.x + center_x * client.width,
            y: client.y,
        },
        (center_x.max(1.0 - center_x) * client.width).hypot(client.height),
    )
}

/// Sample one window-client point by applying the layers in paint order.
#[must_use]
pub fn sample_theme_gradient(gradient: &ThemeGradient, client: Rect, point: Point) -> Color {
    let mut result = gradient.base;
    if client.is_empty() {
        return result;
    }
    for layer in gradient.layers() {
        let at = match layer.kind {
            GradientKind::Radial { center_x } => {
                let (center, radius) = gradient_circle(center_x, client);
                (point.x - center.x).hypot(point.y - center.y) / radius
            }
            GradientKind::Linear { angle } => {
                let [start, end] = gradient_line(angle, client);
                let dx = end.x - start.x;
                let dy = end.y - start.y;
                ((point.x - start.x) * dx + (point.y - start.y) * dy) / (dx * dx + dy * dy)
            }
        };
        result = mix(result, layer.color, layer.opacity(at));
    }
    result
}

/// Sample a workspace gradient at a normalized point.
#[must_use]
pub fn sample_workspace_theme(theme: &WorkspaceTheme, dark: bool, point: Point) -> Color {
    let gradient = workspace_theme_gradient(theme, dark);
    sample_theme_gradient(
        &gradient,
        Rect {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        point,
    )
}

/// Construct the gradient from the leading active workspace points.
#[must_use]
pub fn workspace_theme_gradient(theme: &WorkspaceTheme, dark: bool) -> ThemeGradient {
    let colors = theme.points.map(|point| point.color);
    make_workspace_gradient(
        colors.get(..theme.point_count).unwrap_or_default(),
        theme.opacity,
        dark,
    )
}
