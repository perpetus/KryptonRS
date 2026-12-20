//! Address text shine inputs from the chrome design tokens.

use std::{sync::OnceLock, time::Duration};

use gpui::{Bounds, CompositorTextShine, CompositorTextShineStop, Pixels, Rgba};

use crate::tokens::search::{LOADING_PROGRESS, TEXT_SHIMMER};

/// Returns the style for the address field's glyph-only compositor surface.
///
/// Pass its clipped text bounds and full field bounds in window coordinates.
/// The caller supplies the period after applying the motion policy.
#[must_use]
pub fn address_text_shine_style(
    text_bounds: Bounds<Pixels>,
    field_bounds: Bounds<Pixels>,
    foreground: Rgba,
    rtl: bool,
    period: Duration,
) -> Option<CompositorTextShine> {
    if !TEXT_SHIMMER.enabled || period.as_millis() == 0 {
        return None;
    }

    static STOPS: OnceLock<[CompositorTextShineStop; 12]> = OnceLock::new();
    let stops = STOPS.get_or_init(|| {
        let mut stops = [CompositorTextShineStop {
            position: 0.0,
            opacity: 0.0,
        }; 12];
        let values = TEXT_SHIMMER
            .gradient_positions
            .into_iter()
            .zip(TEXT_SHIMMER.gradient_opacity);
        for (stop, (position, opacity)) in stops.iter_mut().zip(values) {
            *stop = CompositorTextShineStop { position, opacity };
        }
        stops
    });
    Some(CompositorTextShine {
        text_bounds,
        field_bounds,
        rtl,
        foreground: Rgba {
            a: 1.0,
            ..foreground
        },
        band_opacity: TEXT_SHIMMER.band_opacity,
        angle_degrees: TEXT_SHIMMER.angle,
        wave_start: LOADING_PROGRESS.wave_start,
        wave_end: LOADING_PROGRESS.wave_end,
        wave_width: LOADING_PROGRESS.wave_width,
        period,
        stops,
    })
}
