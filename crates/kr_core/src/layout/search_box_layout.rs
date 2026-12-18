//! Floating and address-attached search editor geometry.

use crate::core::geometry::Rect;
use crate::layout::popup_layout::popup_viewport;
use crate::metrics::search_box as search;

/// Reserve the scaled input and result margin before limiting the scrolling viewport.
#[must_use]
pub const fn compute_search_results_max_height(client: Rect, measured_input_height: f32) -> f32 {
    let input_height = search::INPUT_HEIGHT.max(measured_input_height);
    let available = popup_viewport(client).height
        - 2.0 * search::BORDER_WIDTH
        - input_height
        - search::RESULTS_BOTTOM_MARGIN;
    available.clamp(0.0, search::RESULTS_MAX_HEIGHT)
}

/// Place the floating editor. Its preferred width respects window and root-font sizing.
#[must_use]
pub const fn compute_search_box_bounds(
    client: Rect,
    measured_height: f32,
    root_font_size: f32,
) -> Rect {
    if client.is_empty() {
        return Rect {
            width: 0.0,
            height: 0.0,
            ..client
        };
    }
    let available = popup_viewport(client);
    let preferred = (client.width / search::WIDTH_DIVISOR).min(search::WIDTH);
    let minimum = (client.width * search::MINIMUM_WIDTH_FRACTION)
        .min(root_font_size.max(0.0) * search::MINIMUM_WIDTH_REM);
    // Content wraps or scrolls when the font-relative minimum exceeds the field limit.
    let width = available
        .width
        .min(search::WIDTH)
        .min(preferred.max(minimum));
    let height = measured_height.clamp(0.0, available.height);
    let centered_height = search::CENTER_MINIMUM_HEIGHT.max(height);
    let y = (client.y + (client.height - centered_height) / 2.0)
        .clamp(available.y, (available.bottom() - height).max(available.y));
    Rect {
        x: client.x + (client.width - width) / 2.0,
        y,
        width,
        height,
    }
}

/// Attach the editor to the measured address field and leave results room below it.
#[must_use]
pub fn compute_attached_search_box_bounds(
    client: Rect,
    address: Rect,
    measured_height: f32,
) -> Rect {
    if client.is_empty() || address.is_empty() {
        return Rect::default();
    }
    // The address field already includes chrome spacing.
    let width = address.width.min(client.width);
    let x = address
        .x
        .clamp(client.x, (client.right() - width).max(client.x));
    let y = address.y.clamp(client.y, client.bottom());
    let height = measured_height.clamp(0.0, client.bottom() - y);
    Rect {
        x,
        y,
        width,
        height,
    }
}
