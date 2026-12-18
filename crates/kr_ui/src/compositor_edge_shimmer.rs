//! Command bar edge shimmer inputs from the overlay design tokens.

use gpui::{CompositorEdgeLight, CompositorEdgeShimmer, px};

use crate::tokens::{motion::curves, search::OVERLAY};

/// Resolves the shared overlay style for GPUI's one-shot edge shimmer.
///
/// The popup supplies the resolved card radius and motion-scaled duration
/// separately. Use this style independently of the dictation level effect.
#[must_use]
pub fn command_bar_edge_shimmer_style() -> CompositorEdgeShimmer {
    let mut falloff = [(0.0, 0.0); 6];
    let stops = OVERLAY
        .shimmer_falloff_positions
        .into_iter()
        .zip(OVERLAY.shimmer_falloff_opacity);
    for (destination, stop) in falloff.iter_mut().zip(stops) {
        *destination = stop;
    }
    let ease_in = curves::SHIMMER_EASE_IN;
    let ease_out = curves::SHIMMER_EASE_OUT;
    let duration_ms = OVERLAY.shimmer_duration_ms;
    CompositorEdgeShimmer {
        colors: OVERLAY.shimmer_wave_colors,
        wave_gap: OVERLAY.shimmer_wave_gap,
        falloff,
        share: OVERLAY.shimmer_share,
        corner_blend: px(OVERLAY.shimmer_corner_blend),
        line_width: OVERLAY.shimmer_line_width,
        line: CompositorEdgeLight {
            along: OVERLAY.shimmer_line_along,
            across: OVERLAY.shimmer_line_across,
            opacity: 1.0,
        },
        glow: CompositorEdgeLight {
            along: OVERLAY.shimmer_glow_along,
            across: OVERLAY.shimmer_glow_across,
            opacity: OVERLAY.shimmer_glow_opacity,
        },
        turn: OVERLAY.shimmer_turn,
        start_offset: OVERLAY.shimmer_start_offset,
        fade_in: OVERLAY.shimmer_fade_in_ms / duration_ms,
        midpoint: OVERLAY.shimmer_midpoint_ms / duration_ms,
        sweep_end: OVERLAY.shimmer_sweep_ms / duration_ms,
        fade_out_start: OVERLAY.shimmer_fade_out_start_ms / duration_ms,
        ease_in: [ease_in.x1, ease_in.y1, ease_in.x2, ease_in.y2],
        ease_out: [ease_out.x1, ease_out.y1, ease_out.x2, ease_out.y2],
    }
}
