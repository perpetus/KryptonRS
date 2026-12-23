//! Library panel motion, rail and footer values that differ from the shared
//! Library tokens.

use gpui::{Pixels, Rgba, SpringConfig, px};

use crate::color::argb;
use crate::tokens::motion::CubicBezier;

/// Opens, closes and follows the panel's slide.
pub const PANEL_SPRING: SpringConfig = SpringConfig::new(720.0, 47.0, 1.2);
/// Remaining travel, in DIPs, below which the slide stops.
pub const PANEL_REST: f32 = 0.5;
/// Width change between sections while the panel stays open.
pub const PANEL_WIDTH_MS: f32 = 300.0;
pub const PANEL_WIDTH_CURVE: CubicBezier = CubicBezier::new(0.36, 0.06, 0.0, 0.94);
/// Ease-in-out for section fades and pressed tabs.
pub const PANEL_EASE: CubicBezier = CubicBezier::new(0.42, 0.0, 0.58, 1.0);
/// The sidebar fades and shrinks this many times faster than the panel moves.
pub const SIDEBAR_FADE_RATE: f32 = 3.0;
pub const SIDEBAR_FADE_SCALE: f32 = 0.04;
/// How long a closed Library keeps its sections before they are dropped.
pub const PANEL_IDLE_SECS: u64 = 30;

/// Rail and footer details.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LibraryRailTokens {
    /// Client height below which tabs lose their block margin.
    pub compact_height: Pixels,
    pub tab_rail_gap: Pixels,
    pub tab_press_ms: f32,
    pub outline_alpha: f32,
    pub hidden_opacity: f32,
    pub toggle_size: Pixels,
    pub toggle_icon: Pixels,
    pub toggle_offset: Pixels,
    pub toggle_border_alpha: f32,
    pub toggle_shadow_offset: Pixels,
    pub toggle_shadow_blur: Pixels,
    pub toggle_shadow: Rgba,
    pub toggle_light: Rgba,
    pub toggle_dark: Rgba,
    pub toggle_light_hover: Rgba,
    pub toggle_dark_hover: Rgba,
    pub ring_width: Pixels,
    pub ring_shadow_blur: Pixels,
    pub ring_shadow_spread: Pixels,
    pub ring_shadow: Rgba,
}

/// Default rail values.
pub const LIBRARY_RAIL: LibraryRailTokens = LibraryRailTokens {
    compact_height: px(700.0),
    tab_rail_gap: px(8.0),
    tab_press_ms: 100.0,
    outline_alpha: 0.35,
    hidden_opacity: 0.45,
    toggle_size: px(18.0),
    toggle_icon: px(9.0),
    toggle_offset: px(-6.0),
    toggle_border_alpha: 0.15,
    toggle_shadow_offset: px(1.0),
    toggle_shadow_blur: px(4.0),
    toggle_shadow: argb(0x4000_0000),
    toggle_light: argb(0xFFFF_FFFF),
    toggle_dark: argb(0xFF38_3838),
    toggle_light_hover: argb(0xFFF1_F1F1),
    toggle_dark_hover: argb(0xFF4A_4A4A),
    ring_width: px(3.0),
    ring_shadow_blur: px(6.0),
    ring_shadow_spread: px(2.0),
    ring_shadow: argb(0x1A00_0000),
};

/// Search field, filter panel and list rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LibraryListTokens {
    pub control_height: Pixels,
    pub control_padding: Pixels,
    pub control_gap: Pixels,
    pub control_radius: Pixels,
    pub control_icon: Pixels,
    pub search_icon_opacity: f32,
    pub button_icon_opacity: f32,
    pub placeholder_opacity: f32,
    pub disabled_opacity: f32,
    pub header_fade_ms: f32,
    pub filter_ms: f32,
    pub filter_group_top: Pixels,
    pub filter_group_bottom: Pixels,
    pub filter_heading_scale: f32,
    pub filter_heading_opacity: f32,
    pub filter_options_bottom: Pixels,
    pub chip_padding_block: Pixels,
    pub chip_padding_inline: Pixels,
    pub chip_active_alpha: f32,
    pub done_padding_block: Pixels,
    pub debounce_ms: u64,
    pub list_padding: Pixels,
    pub scrolled_line_alpha: f32,
    pub row_padding_block: Pixels,
    pub row_hover_alpha: f32,
    pub row_text_gap: Pixels,
    pub row_subtitle_size: Pixels,
    pub row_subtitle_opacity: f32,
    pub row_icon_radius: Pixels,
    pub download_icon_size: Pixels,
    pub download_icon_radius: Pixels,
    pub download_pending_scale: f32,
    pub ring_size: Pixels,
    pub ring_stroke: Pixels,
    pub ring_spin_ms: f32,
    pub ring_spin_portion: f32,
    pub paused_opacity: f32,
    pub heading_top: Pixels,
    pub heading_inline: Pixels,
    pub heading_bottom: Pixels,
    pub empty_padding: Pixels,
}

/// Default list values.
pub const LIBRARY_LIST: LibraryListTokens = LibraryListTokens {
    control_height: px(36.0),
    control_padding: px(12.0),
    control_gap: px(8.0),
    control_radius: px(12.0),
    control_icon: px(16.0),
    search_icon_opacity: 0.5,
    button_icon_opacity: 0.8,
    placeholder_opacity: 0.5,
    disabled_opacity: 0.4,
    header_fade_ms: 280.0,
    filter_ms: 300.0,
    filter_group_top: px(16.0),
    filter_group_bottom: px(10.0),
    filter_heading_scale: 0.93,
    filter_heading_opacity: 0.85,
    filter_options_bottom: px(6.0),
    chip_padding_block: px(9.0),
    chip_padding_inline: px(14.0),
    chip_active_alpha: 0.2,
    done_padding_block: px(8.0),
    debounce_ms: 250,
    list_padding: px(10.0),
    scrolled_line_alpha: 0.15,
    row_padding_block: px(10.0),
    row_hover_alpha: 0.1,
    row_text_gap: px(2.0),
    row_subtitle_size: px(12.0),
    row_subtitle_opacity: 0.6,
    row_icon_radius: px(4.0),
    download_icon_size: px(22.0),
    download_icon_radius: px(5.0),
    download_pending_scale: 0.8,
    ring_size: px(34.0),
    ring_stroke: px(3.0),
    ring_spin_ms: 1000.0,
    ring_spin_portion: 0.25,
    paused_opacity: 0.5,
    heading_top: px(10.0),
    heading_inline: px(8.0),
    heading_bottom: px(5.0),
    empty_padding: px(24.0),
};

/// Boost rows, routes and their form, and the media grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LibraryDetailTokens {
    pub boost_radius: Pixels,
    pub boost_padding: Pixels,
    pub boost_padding_start: Pixels,
    pub boost_box: Pixels,
    pub boost_box_radius: Pixels,
    pub boost_box_border: Pixels,
    pub boost_box_fill: Rgba,
    pub boost_shadow_blur: Pixels,
    pub boost_shadow_spread: Pixels,
    pub boost_disabled_opacity: f32,
    pub boost_strike: Pixels,
    pub boost_strike_length: f32,
    pub boost_strike_light: Rgba,
    pub boost_strike_dark: Rgba,
    pub route_line_gap: Pixels,
    pub route_item_gap: Pixels,
    pub route_icon_opacity: f32,
    pub route_glyph_size: Pixels,
    pub form_gap: Pixels,
    pub form_chip_inline: Pixels,
    pub form_buttons_top: Pixels,
    pub form_chevron: Pixels,
    pub form_chevron_opacity: f32,
    pub invalid_ring: Rgba,
    pub media_columns: usize,
    pub thumb_shadow_offset: Pixels,
    pub thumb_shadow_blur: Pixels,
    pub thumb_shadow: Rgba,
    pub play_fill: Rgba,
    pub play_ink: Rgba,
    pub skeleton_inset: f32,
    pub skeleton_radius: f32,
}

/// Default detail values.
pub const LIBRARY_DETAIL: LibraryDetailTokens = LibraryDetailTokens {
    boost_radius: px(18.0),
    boost_padding: px(12.0),
    boost_padding_start: px(4.0),
    boost_box: px(46.0),
    boost_box_radius: px(12.0),
    boost_box_border: px(3.0),
    boost_box_fill: argb(0x99FF_FFFF),
    boost_shadow_blur: px(6.0),
    boost_shadow_spread: px(1.0),
    boost_disabled_opacity: 0.5,
    boost_strike: px(4.0),
    boost_strike_length: 1.35,
    boost_strike_light: argb(0xCCFF_FFFF),
    boost_strike_dark: argb(0x80FF_FFFF),
    route_line_gap: px(3.0),
    route_item_gap: px(4.0),
    route_icon_opacity: 0.65,
    route_glyph_size: px(12.0),
    form_gap: px(6.0),
    form_chip_inline: px(8.0),
    form_buttons_top: px(14.0),
    form_chevron: px(12.0),
    form_chevron_opacity: 0.6,
    invalid_ring: argb(0xA6F0_4B4B),
    media_columns: 2,
    thumb_shadow_offset: px(2.0),
    thumb_shadow_blur: px(10.0),
    thumb_shadow: argb(0x4000_0000),
    play_fill: argb(0x8000_0000),
    play_ink: argb(0xFFFF_FFFF),
    skeleton_inset: 6.0 / 122.0,
    skeleton_radius: 16.0 / 122.0,
};
