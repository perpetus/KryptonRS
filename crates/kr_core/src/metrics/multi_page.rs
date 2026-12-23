//! DIPs, color and contrast used by the shared split and Glance rules.

use crate::core::color::Color;
use crate::model::multi_page::glance::GlanceLayoutSpec;

/// The centered split-pane header extent in `splitView`.
pub const PANE_HEADER_WIDTH: f32 = 156.0;
/// The split-pane header height in `splitView`.
pub const PANE_HEADER_HEIGHT: f32 = 28.0;
/// Inset used by the original Glance layout callback.
pub const GLANCE_INSET: f32 = 24.0;
/// Toolbar height used by the original Glance layout callback.
pub const GLANCE_TOOLBAR_HEIGHT: f32 = 36.0;
/// Dimensions for the centered Glance page and its side controls.
pub const GLANCE_LAYOUT: GlanceLayoutSpec = GlanceLayoutSpec {
    width_ratio: 0.8,
    controls_top: 15.0,
    controls_padding: 12.0,
    button_size: 34.0,
    button_gap: 12.0,
};

/// Host-driven split and Glance motion and layout values.
pub struct HostLayout {
    pub divider_width: f32,
    pub motion_ms: u32,
    pub outline_width: f32,
    pub glance_icon_size: f32,
    pub glance_motion_ms: u32,
    pub glance_controls_ms: u32,
    pub glance_controls_offset: f32,
    pub glance_parent_scale: f32,
    pub glance_parent_opacity: f32,
    pub glance_shadow_blur: f32,
    pub glance_shadow_offset: f32,
    pub glance_button_shadow_blur: f32,
    pub glance_hover_scale: f32,
    pub glance_press_scale: f32,
    pub glance_disabled_opacity: f32,
    pub glance_button_motion_ms: u32,
    pub glance_close_speed: f32,
    pub glance_genie_source_scale_x: f32,
    pub glance_genie_source_scale_y: f32,
    pub glance_genie_neck_scale_x: f32,
    pub glance_genie_neck_scale_y: f32,
    pub glance_genie_bend_degrees: f32,
    pub glance_genie_travel: f32,
    pub glance_genie_first_fraction: f32,
    pub glance_genie_second_fraction: f32,
    pub glance_genie_settle_scale: f32,
    pub glance_genie_source_opacity: f32,
}

/// Values from the `splitView` and `glance` design tokens.
pub const HOST_LAYOUT: HostLayout = HostLayout {
    divider_width: 4.0,
    motion_ms: 160,
    outline_width: 2.0,
    glance_icon_size: 18.0,
    glance_motion_ms: 350,
    glance_controls_ms: 200,
    glance_controls_offset: 20.0,
    glance_parent_scale: 0.97,
    glance_parent_opacity: 0.3,
    glance_shadow_blur: 8.0,
    glance_shadow_offset: 3.0,
    glance_button_shadow_blur: 12.0,
    glance_hover_scale: 1.02,
    glance_press_scale: 0.98,
    glance_disabled_opacity: 0.5,
    glance_button_motion_ms: 50,
    glance_close_speed: 1.5,
    glance_genie_source_scale_x: 0.04,
    glance_genie_source_scale_y: 0.02,
    glance_genie_neck_scale_x: 0.18,
    glance_genie_neck_scale_y: 0.7,
    glance_genie_bend_degrees: 18.0,
    glance_genie_travel: 0.58,
    glance_genie_first_fraction: 0.5,
    glance_genie_second_fraction: 0.3,
    glance_genie_settle_scale: 0.94,
    glance_genie_source_opacity: 0.1,
};

pub(crate) const OUTLINE_LIGHT_DARKEN: f32 = 0.2;
pub(crate) const BUTTON_LIGHT: Color = Color(0xFF18_1818);
pub(crate) const BUTTON_DARK: Color = Color(0xFFE7_E7E7);
pub(crate) const HOVER_LIGHT: Color = Color(0xFF29_2929);
pub(crate) const HOVER_DARK: Color = Color(0xFFCC_CCCC);
pub(crate) const CARD_SHADOW: Color = Color(0x2900_0000);
pub(crate) const BUTTON_PRIMARY_MIX: f32 = 0.04;
pub(crate) const SHADOW_ALPHA: f32 = 0.24;
pub(crate) const BUTTON_SHADOW_ALPHA: f32 = 0.07;
