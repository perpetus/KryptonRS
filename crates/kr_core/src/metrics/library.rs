//! Library values used by shared layout, selection and color rules.

use crate::core::color::Color;

pub const SIDE_WIDTH: f32 = 110.0;
pub const CONTENT_WIDTH: f32 = 308.0;
pub const MAX_CLIENT_FRACTION: f32 = 0.95;
pub const HEADER_PADDING_TOP: f32 = 12.0;
pub const ROW_HEIGHT: f32 = 44.0;
pub const SPACE_CARD_WIDTH: f32 = 242.0;
pub const SPACE_CARD_GAP: f32 = 24.0;
pub const SPACE_CARD_PADDING: f32 = 25.0;
pub const SPACE_ADD_SIZE: f32 = 26.0;
pub const MAX_STACK_DOWNLOADS: usize = 4;
pub const MAX_MEDIA_CARDS: usize = 3;
pub const HIDDEN_POSITION_SECONDS: f64 = 900_000.0;
pub const MEDIA_CARD_PRIMARY_MIX: f32 = 0.05;
pub const MEDIA_CARD_OUTLINE_DARK: Color = Color(0x1aff_ffff);
pub const OPT_IN_LIGHT: Color = Color(0xfffa_fafa);
pub const OPT_IN_DARK: Color = Color(0xff1c_1c1c);
pub const OPT_IN_BORDER_LIGHT: Color = Color(0x0f00_0000);
pub const OPT_IN_BORDER_DARK: Color = Color(0x0fff_ffff);
pub const ACCENT_LIGHT: [f32; 2] = [0.35, 0.6];
pub const ACCENT_DARK: [f32; 2] = [0.55, 0.7];
pub const ICON_LIGHT: [f32; 2] = [0.35, 0.6];
pub const ICON_DARK: [f32; 2] = [0.7, 0.85];
pub const ICON_FILL_MIX: f32 = 0.6;
pub const PILL_ALPHA: f32 = 0.07;
pub const PILL_HOVER_ALPHA: f32 = 0.12;
pub const TAB_HOVER_ALPHA: f32 = 0.05;
pub const TAB_ACTIVE_ALPHA: f32 = 0.1;
