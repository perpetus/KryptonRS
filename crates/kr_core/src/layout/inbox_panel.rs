//! Where the inbox preview panel opens for a hovered tab.

use crate::{core::geometry::Rect, layout::popup_layout::popup_viewport};

/// Which side of its tab the panel opens on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InboxPanelSide {
    /// Beside a sidebar row, centred on it.
    Beside,
    /// From the corner of an Essential.
    Corner,
    /// Below a tab in the horizontal strip.
    Below,
}

/// The most room the panel can take, and where its card sits in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InboxPanelPlacement {
    pub bounds: Rect,
    /// The card is centred on this line, or starts at it.
    pub line: f32,
    pub centered: bool,
}

/// Measures and side of one panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InboxPanelRequest {
    pub anchor: Rect,
    pub side: InboxPanelSide,
    /// The panel opens towards the left of its tab.
    pub leftwards: bool,
    pub width: f32,
    pub max_height: f32,
    /// Space kept from a sidebar row.
    pub gap: f32,
}

/// Places the panel inside the window. Empty bounds mean there is no room.
#[must_use]
pub fn place_inbox_panel(client: Rect, request: &InboxPanelRequest) -> InboxPanelPlacement {
    let room = popup_viewport(client);
    let anchor = request.anchor;
    let width = request.width.min(room.width);
    let height = request.max_height.min(room.height);
    let x = match (request.side, request.leftwards) {
        (InboxPanelSide::Beside, false) => anchor.right() + request.gap,
        (InboxPanelSide::Beside, true) => anchor.x - request.gap - width,
        (InboxPanelSide::Corner, false) => anchor.right(),
        (InboxPanelSide::Corner, true) => anchor.x - width,
        (InboxPanelSide::Below, false) => anchor.x,
        (InboxPanelSide::Below, true) => anchor.right() - width,
    };
    let centered = request.side == InboxPanelSide::Beside;
    let line = if centered {
        anchor.y + anchor.height / 2.0
    } else {
        anchor.bottom()
    };
    let top = if centered { line - height / 2.0 } else { line };
    InboxPanelPlacement {
        bounds: Rect {
            x: x.clamp(room.x, (room.right() - width).max(room.x)),
            y: top.clamp(room.y, (room.bottom() - height).max(room.y)),
            width,
            height,
        },
        line,
        centered,
    }
}

impl InboxPanelPlacement {
    /// The top of a card of `height`, kept inside the bounds.
    #[must_use]
    pub fn card_top(&self, height: f32) -> f32 {
        let top = if self.centered {
            self.line - height / 2.0
        } else {
            self.line
        };
        top.clamp(
            self.bounds.y,
            (self.bounds.bottom() - height).max(self.bounds.y),
        )
    }
}
