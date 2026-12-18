//! Owner-relative Settings placement and row/card measurements.

use crate::core::geometry::Rect;
use crate::metrics::settings as tokens;

/// Center on the owner while keeping the window inside the work area.
#[must_use]
pub fn settings_window_bounds(owner: Rect, work_area: Rect) -> Rect {
    let available = work_area.inset(tokens::WINDOW_MARGIN);
    let width = tokens::WINDOW_WIDTH.min(available.width);
    let height = tokens::WINDOW_HEIGHT.min(available.height);
    Rect {
        x: (owner.x + (owner.width - width) / 2.0)
            .min(available.right() - width)
            .max(available.x),
        y: (owner.y + (owner.height - height) / 2.0)
            .min(available.bottom() - height)
            .max(available.y),
        width,
        height,
    }
}

/// Account for gaps before dividing the available width into cards.
#[must_use]
pub fn settings_card_width(available: f32, gap: f32, columns: usize) -> f32 {
    if columns == 0 || !available.is_finite() {
        return 0.0;
    }
    ((available - gap.max(0.0) * (columns - 1) as f32) / columns as f32).max(0.0)
}

/// Keep the label and control in one row when their measured widths fit.
#[must_use]
pub fn settings_row_fits(available: f32, label: f32, control: f32, gap: f32) -> bool {
    available.is_finite()
        && label.is_finite()
        && control.is_finite()
        && gap.is_finite()
        && available > 0.0
        && label.max(0.0) + control.max(0.0) + gap.max(0.0) <= available
}

/// Choose the maximum number of measured cards that fit, within the item count.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "The layout uses the whole number of cards that fit"
)]
pub fn settings_card_columns(available: f32, measured_minimum: f32, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    if !available.is_finite() || !measured_minimum.is_finite() || measured_minimum <= 0.0 {
        return 1;
    }
    let fitted = (available.max(0.0) / measured_minimum).floor();
    if fitted >= count as f32 {
        count
    } else {
        fitted.max(1.0) as usize
    }
}
