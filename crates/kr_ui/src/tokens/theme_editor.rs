//! Workspace theme editor view tokens from `design/tokens.json`
//! (`themeEditor`, `editorLight` and `editorDark`).
//!
//! The editor's width, padding, handle sizes and preset metrics drive layout
//! maths, so they live in `kr_core::metrics::theme_editor`.

use gpui::{Pixels, Rgba, px};

use crate::color::argb;

/// Editor surface corner radius before the user's corner setting.
pub const RADIUS: Pixels = px(8.0);
/// Inset of the board's corners from the surface radius.
pub const BOARD_RADIUS_INSET: Pixels = px(4.0);
/// Distance between the board's dots.
pub const BOARD_DOT_PITCH: f32 = 6.0;
/// Gap between the editor's stacked rows.
pub const ROW_GAP: Pixels = px(10.0);
/// Scheme buttons' inset from the top of the board.
pub const SCHEME_TOP: Pixels = px(15.0);
/// Action buttons' inset from the bottom of the board.
pub const ACTION_BOTTOM: Pixels = px(8.0);
/// Scheme and action button size.
pub const BUTTON_SIZE: Pixels = px(30.0);
/// Gap between scheme or action buttons and between preset rows.
pub const BUTTON_GAP: Pixels = px(5.0);
/// Scheme, action and page icon size.
pub const ICON_SIZE: Pixels = px(18.0);
/// Default button corner radius before the user's corner setting.
pub const BUTTON_RADIUS: Pixels = px(8.0);
/// Opacity of a page button with no page in its direction.
pub const PAGE_BUTTON_DISABLED_OPACITY: f32 = 0.4;
/// Controls card corner radius.
pub const CONTROLS_CARD_RADIUS: Pixels = px(22.0);
/// Controls card padding above the page row.
pub const CONTROLS_CARD_PADDING_TOP: Pixels = px(14.0);
/// Controls card padding below the dials.
pub const CONTROLS_CARD_PADDING_BOTTOM: Pixels = px(4.0);
/// Dial centre diameter as a fraction of the dial.
pub const DIAL_INNER_FRACTION: f32 = 0.6;
/// Texture dial tick count.
pub const DIAL_DOTS: usize = 16;
/// Texture dial tick diameter.
pub const DIAL_DOT_SIZE: f32 = 4.0;
/// Opacity of ticks past the current texture.
pub const DIAL_INACTIVE_OPACITY: f32 = 0.4;
/// Texture dial handle width.
pub const DIAL_HANDLER_WIDTH: f32 = 6.0;
/// Texture dial handle height.
pub const DIAL_HANDLER_HEIGHT: f32 = 8.0;
/// Texture dial handle corner radius before the user's corner setting.
pub const DIAL_HANDLER_RADIUS: f32 = 2.0;
/// Opacity thumb height at the lowest opacity.
pub const THUMB_HEIGHT: f32 = 40.0;
/// Opacity thumb width at the lowest opacity.
pub const THUMB_WIDTH: f32 = 10.0;
/// Thumb growth across the opacity range.
pub const THUMB_GROWTH: f32 = 15.0;
/// Opacity track height.
pub const OPACITY_TRACK_HEIGHT: Pixels = px(16.0);
/// Opacity track's leading inset.
pub const OPACITY_TRACK_INSET_START: Pixels = px(3.0);
/// Opacity track's trailing inset.
pub const OPACITY_TRACK_INSET_END: Pixels = px(5.0);
/// Opacity slider resolution.
pub const OPACITY_STEP: f32 = 0.001;
/// Wave drawing height.
pub const WAVE_HEIGHT: f32 = 70.0;
/// Wave baseline shift.
pub const WAVE_ORIGIN_Y: f32 = -7.605;
/// Height every wave point flattens towards at the lowest opacity.
pub const WAVE_REFERENCE_Y: f32 = 27.3;
/// Wave stroke width.
pub const WAVE_STROKE: f32 = 8.0;
/// Wave outline: an `M` start and cubic `C` segments.
pub const WAVE_PATH: &str = "M 51.373 27.395 C 60.14 -8.503 68.906 -8.503 77.671 27.395 C 86.438 63.293 95.205 63.293 103.971 27.395 C 112.738 -8.503 121.504 -8.503 130.271 27.395 C 139.037 63.293 147.803 63.293 156.57 27.395 C 165.335 -8.503 174.101 -8.503 182.868 27.395 C 191.634 63.293 200.4 63.293 209.167 27.395 C 217.933 -8.503 226.7 -8.503 235.467 27.395 C 244.233 63.293 252.999 63.293 261.765 27.395 C 270.531 -8.503 279.297 -8.503 288.064 27.395 C 296.83 63.293 305.596 63.293 314.363 27.395 C 323.13 -8.503 331.896 -8.503 340.662 27.395 M 314.438 27.395 C 323.204 -8.503 331.97 -8.503 340.737 27.395 C 349.503 63.293 358.27 63.293 367.037 27.395";
/// Hint text size on an empty board.
pub const HINT_SIZE: Pixels = px(12.0);

/// Theme editor colours for one appearance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditorPalette {
    pub controls_card_top: Rgba,
    pub controls_card_bottom: Rgba,
    pub controls_card_border: Rgba,
    pub opacity_track: Rgba,
    pub board: Rgba,
    pub dots: Rgba,
    pub foreground: Rgba,
    pub hover: Rgba,
    pub selection: Rgba,
    pub dial_dots: Rgba,
    pub dial_handler: Rgba,
    pub wave: Rgba,
    pub wave_muted: Rgba,
    pub thumb: Rgba,
    pub point_border: Rgba,
}

impl EditorPalette {
    /// `editorLight`.
    pub const LIGHT: Self = Self {
        controls_card_top: argb(0xB3FF_FFFF),
        controls_card_bottom: argb(0x33FF_FFFF),
        controls_card_border: argb(0x1400_0000),
        opacity_track: argb(0x1A00_0000),
        board: argb(0x0D00_0000),
        dots: argb(0x1A00_0000),
        foreground: argb(0xB300_0000),
        hover: argb(0x1A00_0000),
        selection: argb(0x1A00_0000),
        dial_dots: argb(0x4D00_0000),
        dial_handler: argb(0xFF75_7575),
        wave: argb(0xFF5A_5A5A),
        wave_muted: argb(0x804D_4D4D),
        thumb: argb(0xFF00_0000),
        point_border: argb(0xFFFF_FFFF),
    };

    /// `editorDark`.
    pub const DARK: Self = Self {
        controls_card_top: argb(0x14FF_FFFF),
        controls_card_bottom: argb(0x04FF_FFFF),
        controls_card_border: argb(0x1AFF_FFFF),
        opacity_track: argb(0x1AFF_FFFF),
        board: argb(0x08FF_FFFF),
        dots: argb(0x0DFF_FFFF),
        foreground: argb(0xE6FF_FFFF),
        hover: argb(0x1AFF_FFFF),
        selection: argb(0x1AFF_FFFF),
        dial_dots: argb(0x4DFF_FFFF),
        dial_handler: argb(0xFFD1_D1D1),
        wave: argb(0xFFA1_A1A1),
        wave_muted: argb(0x80A1_A1A1),
        thumb: argb(0xFFFF_FFFF),
        point_border: argb(0xFFFF_FFFF),
    };
}
