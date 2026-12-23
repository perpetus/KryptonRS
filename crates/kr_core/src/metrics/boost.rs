//! Boost defaults from the shared design tokens.

pub const DEFAULT_CONTRAST: f32 = 0.75;
pub const DEFAULT_BRIGHTNESS: f32 = 0.5;
pub const DEFAULT_SATURATION: f32 = 0.5;
pub const INITIAL_HUE: f32 = 0.365_583_33;
pub const INITIAL_SATURATION: f32 = 0.91;
pub const SECONDARY_HUE_DELTA: f32 = 0.152_777_78;
pub const EDITOR_WIDTH: f32 = 184.0;
pub const PADDING: f32 = 16.0;
pub const BODY_PADDING_TOP: f32 = 6.0;
pub const FONT_PANEL_PADDING: f32 = 2.0;
pub const GAP: f32 = 14.0;
pub const HEADER_HEIGHT: f32 = 40.0;
pub const FOOTER_HEIGHT: f32 = 70.0;
pub const PALETTE_SIZE: f32 = 150.0;
pub const PALETTE_PADDING: f32 = 8.0;
pub const ORBIT_SIZE: f32 = 100.0;
pub const FOREGROUND_KNOB: f32 = 24.0;
pub const BACKGROUND_KNOB: f32 = 32.0;
pub const BUTTON_HEIGHT: f32 = 38.0;
/// Inner width of the native color controls flyout.
pub const COLOR_CONTROLS_WIDTH: f32 = 200.0;
/// Width of the native CSS editor.
pub const CODE_WIDTH: f32 = 420.0;
pub const FONT_COLUMNS: usize = 5;
pub const FONT_CELL_HEIGHT: f32 = 26.0;
pub const COLOR_HIT_SLOP: f32 = 3.0;
pub const COLOR_HUE_OFFSET: f32 = 100.0;
pub const PRIMARY_LIGHTNESS: f32 = 0.55;
pub const SECONDARY_LIGHTNESS: f32 = 0.2;
pub const CONTRAST_MIN: f32 = 0.05;
pub const CONTRAST_MAX: f32 = 0.9;
pub const BORDER_WIDTH: f32 = 1.0;
pub const DARK_TEXT: crate::core::color::Color = crate::core::color::Color(0xfff4_f4f4);
pub const LIGHT_TEXT: crate::core::color::Color = crate::core::color::Color(0xff19_1919);
pub const ACCENT: crate::core::color::Color = crate::core::color::Color(0xff51_47ba);
