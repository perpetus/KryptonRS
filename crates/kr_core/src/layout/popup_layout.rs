//! Shared placement rules for transient anchored surfaces.

use crate::core::geometry::Rect;
use crate::metrics::{popup, window};

/// Requested popup dimensions in DIPs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PopupExtent {
    pub width: f32,
    pub height: f32,
}

/// Space available inside the popup border inset.
#[must_use]
pub const fn popup_viewport(client: Rect) -> Rect {
    if client.is_empty() {
        return Rect {
            width: 0.0,
            height: 0.0,
            ..client
        };
    }
    let margin = window::WINDOW_MARGIN
        .min(client.width / 2.0)
        .min(client.height / 2.0);
    client.inset(margin)
}

/// Show notifications opposite the sidebar, using the right edge by default.
#[must_use]
pub const fn place_notification(
    client: Rect,
    desired: PopupExtent,
    sidebar_on_right: bool,
) -> Rect {
    let margin = popup::NOTIFICATION_MARGIN.min((client.width.min(client.height) / 2.0).max(0.0));
    let width = desired
        .width
        .clamp(0.0, (client.width - 2.0 * margin).max(0.0));
    let height = desired
        .height
        .clamp(0.0, (client.height - 2.0 * margin).max(0.0));
    let x = if sidebar_on_right {
        client.x + margin
    } else {
        client.right() - width - margin
    };
    Rect {
        x,
        y: client.y + margin,
        width,
        height,
    }
}

/// Prefer below the anchor if the popup fits or if there is at least as much room below.
/// Zero room on either side falls back to the full viewport.
#[must_use]
pub fn place_anchored_popup(
    client: Rect,
    anchor: Rect,
    desired: PopupExtent,
    right_aligned: bool,
    allow_anchor_overlap: bool,
) -> Rect {
    let available = popup_viewport(client);
    if available.is_empty() || !desired.width.is_finite() || !desired.height.is_finite() {
        return Rect {
            width: 0.0,
            height: 0.0,
            ..available
        };
    }

    let width = desired.width.clamp(0.0, available.width);
    let below_y = anchor.bottom().clamp(available.y, available.bottom());
    let above_y = anchor.y.clamp(available.y, available.bottom());
    let below = available.bottom() - below_y;
    let above = above_y - available.y;
    let use_below = desired.height <= below || below >= above;
    let side = if use_below { below } else { above };
    let room = if side <= 0.0 || (allow_anchor_overlap && desired.height > side) {
        available.height
    } else {
        side
    };
    let height = desired.height.clamp(0.0, room);
    let left = if right_aligned {
        anchor.right() - width
    } else {
        anchor.x
    };
    let top = if use_below { below_y } else { above_y - height };
    Rect {
        x: left.clamp(available.x, (available.right() - width).max(available.x)),
        y: top.clamp(available.y, (available.bottom() - height).max(available.y)),
        width,
        height,
    }
}

/// Offset site tools toward the inline end by one panel gap.
#[must_use]
pub fn place_site_tools_popup(
    client: Rect,
    anchor: Rect,
    desired: PopupExtent,
    right_to_left: bool,
) -> Rect {
    let gap = if right_to_left {
        -popup::SITE_TOOLS_GAP
    } else {
        popup::SITE_TOOLS_GAP
    };
    place_anchored_popup(
        client,
        anchor.offset(gap, 0.0),
        desired,
        right_to_left,
        false,
    )
}
