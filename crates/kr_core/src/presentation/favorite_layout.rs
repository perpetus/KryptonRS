//! Sidebar Essential grid column counts.

use crate::layout::shell_layout::ShellLayout;
use crate::metrics::{favorites, look::ChromeMetrics};

/// Width and column count of the current Essentials grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FavoriteGrid {
    pub width: f32,
    pub columns: usize,
}

/// A collapsed icon rail always places its Essentials in one column.
#[must_use]
pub fn present_favorite_grid(layout: &ShellLayout, count: usize) -> FavoriteGrid {
    let metrics = layout.look.metrics();
    let width = (layout.sidebar_width - 2.0 * metrics.sidebar_padding).max(0.0);
    let columns = if layout.sidebar_icon_only {
        usize::from(count != 0)
    } else {
        favorite_columns(width, count, metrics)
    };
    FavoriteGrid { width, columns }
}

/// Keep paired tiles together when there is room for more than one column.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "The layout requires the floored whole number of columns"
)]
pub fn favorite_columns(width: f32, count: usize, metrics: &ChromeMetrics) -> usize {
    if count == 0 {
        return 0;
    }
    if !width.is_finite() || width <= 0.0 {
        return 1;
    }
    let fraction = match count {
        2 | 4 => favorites::PAIRED_FRACTION,
        5 => favorites::FIVE_FRACTION,
        6 | 9 => favorites::TRIPLE_FRACTION,
        _ => favorites::STANDARD_FRACTION,
    };
    let minimum = if count == 5 {
        favorites::FIVE_MINIMUM
    } else {
        metrics.tab_height + favorites::TAB_HEIGHT_OUTSET
    };
    let track = (width * fraction).max(minimum);
    let fit = (((width + favorites::GAP) / (track + favorites::GAP))
        .floor()
        .max(1.0) as usize)
        .min(count);
    if matches!(count, 2 | 4) && fit > 1 {
        fit - fit % 2
    } else {
        fit
    }
}
