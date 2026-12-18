//! Color inputs from the design tokens used by shared theme math.

use crate::core::color::Color;

pub const LIGHT_GRADIENT_BASE: Color = Color(0xfff0_f0f4);
pub const DARK_GRADIENT_BASE: Color = Color(0xff17_171a);
pub const GRADIENT_MIX_TOP: f32 = 0.4;
pub const GRADIENT_MIX_BOTTOM: f32 = 0.25;
pub const LIGHT_WORKSPACE_ICON: Color = Color(0xff00_0000);
pub const DARK_WORKSPACE_ICON: Color = Color(0xffff_ffff);

pub const LIGHT_UNDERLAY: Color = Color(0xffff_ffff);
pub const LIGHT_MIN_LAYER_ALPHA: f32 = 0.2;
pub const LIGHT_MAX_LAYER_ALPHA: f32 = 0.88;
pub const TWO_COLOR_ANGLE: f32 = -30.0;
pub const TWO_COLOR_STOPS: [f32; 2] = [0.3, 1.2];
pub const THREE_COLOR_LEFT_CENTER: f32 = 0.0;
pub const THREE_COLOR_LEFT_STOPS: [f32; 2] = [0.1, 0.7];
pub const THREE_COLOR_RIGHT_CENTER: f32 = 0.95;
pub const THREE_COLOR_RIGHT_STOPS: [f32; 2] = [0.0, 0.75];
pub const THREE_COLOR_ANGLE: f32 = -5.0;
pub const THREE_COLOR_STOPS: [f32; 2] = [0.1, 0.8];

pub const MICA_OPACITY: f32 = 0.18;
pub const MICA_ALT_OPACITY: f32 = 0.21;
pub const ACRYLIC_OPACITY: f32 = 0.25;
pub const WINDOW_COLOR_MIX: f32 = 0.45;

/// The theme's neutral window gradient base.
#[must_use]
pub const fn gradient_base(dark: bool) -> Color {
    if dark {
        DARK_GRADIENT_BASE
    } else {
        LIGHT_GRADIENT_BASE
    }
}
