//! Floating command-bar overlay, search palette, loading progress, and
//! dictation voice-glow tokens from `design/tokens.json`.

use gpui::{Pixels, Rgba, px};

use crate::color::{argb, rgb};

/// Corner radius for a search engine's fallback letter tile.
pub const ENGINE_LETTER_RADIUS: Pixels = px(4.0);
/// Size of the fallback letter relative to the search engine icon.
pub const ENGINE_LETTER_SCALE: f32 = 0.6;

/// Command bar and autocomplete colours (`searchLight` / `searchDark`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SearchPalette {
    pub background: Rgba,
    pub border: Rgba,
    pub input: Rgba,
    pub text: Rgba,
    pub description: Rgba,
    pub url: Rgba,
    pub hover: Rgba,
    pub selected_text: Rgba,
}

impl SearchPalette {
    /// Light-mode search overlay palette.
    pub const LIGHT: Self = Self {
        background: argb(0xFFFF_FFFF),
        border: argb(0x3300_0000),
        input: argb(0xFF00_0000),
        text: argb(0xB300_0000),
        description: argb(0xFF4F_4F4F),
        url: argb(0xFF19_67D2),
        hover: argb(0x0D10_1010),
        selected_text: argb(0xFF10_1010),
    };

    /// Dark-mode search overlay palette.
    pub const DARK: Self = Self {
        background: argb(0xFF18_1818),
        border: argb(0xFF4B_4B4B),
        input: argb(0xFFFF_FFFF),
        text: argb(0xB3FF_FFFF),
        description: argb(0xFFAA_AAAA),
        url: argb(0xFF8A_B4F8),
        hover: argb(0x0DE2_E2E2),
        selected_text: argb(0xFFFF_FFFF),
    };
}

/// Floating command bar and suggestion list tokens (`overlay`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayTokens {
    pub width: Pixels,
    pub width_divisor: f32,
    pub minimum_width_fraction: f32,
    pub minimum_width_rem: f32,
    pub center_minimum_height: Pixels,
    pub top_offset: Pixels,
    pub input_height: Pixels,
    pub input_font_scale: f32,
    pub input_margin: Pixels,
    pub input_padding: Pixels,
    pub border_width: Pixels,
    pub results_padding: Pixels,
    pub results_bottom_margin: Pixels,
    pub results_max_height: Pixels,
    pub row_height: Pixels,
    pub line_height: f32,
    pub row_padding_inline: Pixels,
    pub row_padding_block: Pixels,
    pub row_border_width: Pixels,
    pub row_radius: Pixels,
    pub icon_padding: Pixels,
    pub icon_radius: Pixels,
    pub icon_gap: Pixels,
    pub rich_image_size: Pixels,
    pub description_separator: &'static str,
    pub selection_opacity: f32,
    pub separator_gap: Pixels,
    pub action_gap: Pixels,
    pub action_chip_size: Pixels,
    pub action_chip_radius: Pixels,
    pub action_glyph_size: Pixels,
    pub shimmer_wave_colors: [Rgba; 3],
    pub shimmer_wave_gap: f32,
    pub shimmer_falloff_positions: [f32; 6],
    pub shimmer_falloff_opacity: [f32; 6],
    pub shimmer_share: f32,
    pub shimmer_corner_blend: f32,
    pub shimmer_line_width: Pixels,
    pub shimmer_line_along: Pixels,
    pub shimmer_line_across: Pixels,
    pub shimmer_glow_opacity: f32,
    pub shimmer_glow_along: Pixels,
    pub shimmer_glow_across: Pixels,
    pub shimmer_turn: f32,
    pub shimmer_start_offset: f32,
    pub shimmer_fade_in_ms: f32,
    pub shimmer_midpoint_ms: f32,
    pub shimmer_sweep_ms: f32,
    pub shimmer_fade_out_start_ms: f32,
    pub shimmer_duration_ms: f32,
}

/// Default `overlay` tokens.
pub const OVERLAY: OverlayTokens = OverlayTokens {
    width: px(750.0),
    width_divisor: 1.5,
    minimum_width_fraction: 0.9,
    minimum_width_rem: 62.0,
    center_minimum_height: px(333.0),
    top_offset: px(96.0),
    input_height: px(62.0),
    input_font_scale: 1.15,
    input_margin: px(12.0),
    input_padding: px(3.0),
    border_width: px(0.5),
    results_padding: px(12.0),
    results_bottom_margin: px(10.0),
    results_max_height: px(244.0),
    row_height: px(45.0),
    line_height: 1.2,
    row_padding_inline: px(8.0),
    row_padding_block: px(10.0),
    row_border_width: px(2.0),
    row_radius: px(6.0),
    icon_padding: px(4.0),
    icon_radius: px(4.0),
    icon_gap: px(12.0),
    rich_image_size: px(28.0),
    description_separator: " \u{2013} ",
    selection_opacity: 0.6,
    separator_gap: px(6.0),
    action_gap: px(8.0),
    action_chip_size: px(22.0),
    action_chip_radius: px(4.0),
    action_glyph_size: px(12.0),
    shimmer_wave_colors: [argb(0xFFF4_72B6), argb(0xFFC0_84FC), argb(0xFF38_BDF8)],
    shimmer_wave_gap: 0.045,
    shimmer_falloff_positions: [0.0, 0.15, 0.35, 0.55, 0.75, 1.0],
    shimmer_falloff_opacity: [1.0, 0.85, 0.55, 0.28, 0.1, 0.0],
    shimmer_share: 0.3,
    shimmer_corner_blend: 36.0,
    shimmer_line_width: px(1.5),
    shimmer_line_along: px(150.0),
    shimmer_line_across: px(22.0),
    shimmer_glow_opacity: 0.3,
    shimmer_glow_along: px(120.0),
    shimmer_glow_across: px(16.0),
    shimmer_turn: 0.986,
    shimmer_start_offset: 0.03,
    shimmer_fade_in_ms: 500.0,
    shimmer_midpoint_ms: 1500.0,
    shimmer_sweep_ms: 3750.0,
    shimmer_fade_out_start_ms: 2500.0,
    shimmer_duration_ms: 4000.0,
};

/// Address bar loading progress visual tokens (`loadingProgress`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadingProgressTokens {
    pub enabled: bool,
    pub minimum_progress: f32,
    pub bar_height: Pixels,
    pub line_opacity: f32,
    pub secondary_mix: f32,
    pub dark_foreground_mix: f32,
    pub mask_color: Rgba,
    pub mask_gradient_positions: [f32; 4],
    pub mask_gradient_opacity: [f32; 4],
    pub wave_start: f32,
    pub wave_end: f32,
    pub wave_width: f32,
    pub wave_gradient_positions: [f32; 3],
    pub wave_gradient_opacity: [f32; 3],
    pub highlight_radius_x: f32,
    pub highlight_radius_y: f32,
    pub progress_duration_ms: f32,
    pub fade_duration_ms: f32,
    pub shimmer_duration_ms: f32,
}

/// Default `loadingProgress` tokens.
pub const LOADING_PROGRESS: LoadingProgressTokens = LoadingProgressTokens {
    enabled: true,
    minimum_progress: 0.05,
    bar_height: px(1.0),
    line_opacity: 0.9,
    secondary_mix: 0.4,
    dark_foreground_mix: 0.28,
    mask_color: argb(0xFF00_0000),
    mask_gradient_positions: [0.0, 0.08, 0.35, 1.0],
    mask_gradient_opacity: [0.745_098_05, 0.588_235_3, 0.215_686_28, 0.0],
    wave_start: -0.3,
    wave_end: 1.0,
    wave_width: 0.3,
    wave_gradient_positions: [0.0, 0.5, 1.0],
    wave_gradient_opacity: [0.0, 0.4, 0.0],
    highlight_radius_x: 1.25,
    highlight_radius_y: 1.5,
    progress_duration_ms: 420.0,
    fade_duration_ms: 550.0,
    shimmer_duration_ms: 1500.0,
};

/// Comet-head progress streak tokens (`loadingProgress.streak`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadingStreakTokens {
    pub enabled: bool,
    pub bar_height: Pixels,
    pub shine_height: Pixels,
    pub head_width: Pixels,
    pub shine_white_mix: f32,
    pub gradient_positions: [f32; 4],
    pub head_opacity: [f32; 4],
    pub glow_opacity: [f32; 4],
    pub head_min_opacity: f32,
    pub head_max_opacity: f32,
    pub glow_min_opacity: f32,
    pub glow_max_opacity: f32,
    pub resting_pulse: f32,
    pub glow_extent: Pixels,
    pub glow_overshoot: Pixels,
    pub glow_peak: f32,
    pub glow_mask_positions: [f32; 5],
    pub glow_mask_opacity: [f32; 5],
    pub spark_radius: Pixels,
    pub spark_spread: Pixels,
    pub spark_positions: [f32; 3],
    pub spark_opacity: [f32; 3],
    pub pulse_duration_ms: f32,
    pub exit_duration_ms: f32,
    pub exit_outset: Pixels,
}

/// Default `loadingProgress.streak` tokens.
pub const LOADING_STREAK: LoadingStreakTokens = LoadingStreakTokens {
    enabled: true,
    bar_height: px(1.25),
    shine_height: px(0.5),
    head_width: px(280.0),
    shine_white_mix: 0.36,
    gradient_positions: [0.0, 0.45, 0.82, 1.0],
    head_opacity: [0.0, 0.16, 0.68, 1.0],
    glow_opacity: [0.0, 0.18, 0.68, 1.0],
    head_min_opacity: 0.48,
    head_max_opacity: 0.84,
    glow_min_opacity: 0.5,
    glow_max_opacity: 0.88,
    resting_pulse: 0.5,
    glow_extent: px(16.0),
    glow_overshoot: px(8.0),
    glow_peak: 0.4,
    glow_mask_positions: [0.0, 0.25, 0.5, 0.75, 1.0],
    glow_mask_opacity: [1.0, 0.8, 0.4, 0.12, 0.0],
    spark_radius: px(2.5),
    spark_spread: px(8.0),
    spark_positions: [0.0, 0.3, 1.0],
    spark_opacity: [0.35, 0.18, 0.0],
    pulse_duration_ms: 700.0,
    exit_duration_ms: 320.0,
    exit_outset: px(12.0),
};

/// Address text shimmer tokens (`loadingProgress.textShimmer`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextShimmerTokens {
    pub enabled: bool,
    pub angle: f32,
    pub band_opacity: f32,
    pub gradient_positions: [f32; 12],
    pub gradient_opacity: [f32; 12],
}

/// Default `loadingProgress.textShimmer` tokens.
pub const TEXT_SHIMMER: TextShimmerTokens = TextShimmerTokens {
    enabled: true,
    angle: 120.0,
    band_opacity: 1.0,
    gradient_positions: [
        0.0, 0.08, 0.16, 0.24, 0.32, 0.4, 0.6, 0.68, 0.76, 0.84, 0.92, 1.0,
    ],
    gradient_opacity: [
        0.0, 0.104, 0.352, 0.648, 0.896, 1.0, 1.0, 0.896, 0.648, 0.352, 0.104, 0.0,
    ],
};

/// Dictation microphone glyph (`dictation.glyph`).
pub const DICTATION_GLYPH: &str = "\u{E720}";
/// The ring around the microphone while a voice pack downloads.
pub const DICTATION_RING_STROKE: Pixels = px(2.0);

/// Voice glow theme palette (`dictation.voiceGlow.light` / `.dark`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceGlowThemePalette {
    pub palette: [Rgba; 7],
    pub hue: f32,
    pub brightness: f32,
    pub saturation: f32,
    pub strength: f32,
    pub reach: f32,
    pub spread: f32,
    pub inner_opacity: f32,
    pub stroke_opacity: f32,
    pub bloom_opacity: f32,
    pub bloom_alpha: f32,
    pub core_color: Rgba,
    pub core_width: f32,
    pub core_height: f32,
    pub core_positions: [f32; 3],
    pub core_opacity: [f32; 3],
    pub band_strength: f32,
    pub band_base: f32,
    pub band_colors: [Rgba; 4],
}

impl VoiceGlowThemePalette {
    /// Light-mode dictation glow palette.
    pub const LIGHT: Self = Self {
        palette: [
            rgb(0xFFC915),
            rgb(0x7EC4FF),
            rgb(0xB428E6),
            rgb(0xEB64A0),
            rgb(0xFFB07A),
            rgb(0x9AA0FF),
            rgb(0x7FD9EE),
        ],
        hue: 5.0,
        brightness: 0.95,
        saturation: 1.6,
        strength: 0.8,
        reach: 1.8,
        spread: 0.8,
        inner_opacity: 0.85,
        stroke_opacity: 1.2,
        bloom_opacity: 0.5,
        bloom_alpha: 0.7,
        core_color: rgb(0x000000),
        core_width: 40.0,
        core_height: 30.0,
        core_positions: [0.0, 0.35, 0.7],
        core_opacity: [0.55, 0.22, 0.0],
        band_strength: 1.7,
        band_base: 0.4,
        band_colors: [rgb(0xFF7AB6), rgb(0x7EC4FF), rgb(0x2DFFAB), rgb(0xC58BFF)],
    };

    /// Dark-mode dictation glow palette.
    pub const DARK: Self = Self {
        palette: [
            rgb(0xFF4678),
            rgb(0x3CBEFF),
            rgb(0xAF46FF),
            rgb(0x3CDC82),
            rgb(0xFF9628),
            rgb(0x5A64FF),
            rgb(0x28C8BE),
        ],
        hue: 0.0,
        brightness: 1.15,
        saturation: 1.2,
        strength: 1.0,
        reach: 1.2,
        spread: 1.05,
        inner_opacity: 0.47,
        stroke_opacity: 1.16,
        bloom_opacity: 0.89,
        bloom_alpha: 0.9,
        core_color: rgb(0xFFFFFF),
        core_width: 30.0,
        core_height: 30.0,
        core_positions: [0.0, 0.3, 0.65],
        core_opacity: [0.45, 0.14, 0.0],
        band_strength: 1.55,
        band_base: 0.42,
        band_colors: [rgb(0xFF4650), rgb(0x5AFF96), rgb(0x508CFF), rgb(0xFFFFFF)],
    };
}
