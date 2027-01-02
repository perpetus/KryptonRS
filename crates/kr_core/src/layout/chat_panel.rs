//! Where a chat is in the window. The browser draws its answers, and the
//! interface what is above and below them.

use crate::{
    core::geometry::Rect,
    layout::shell_layout::ShellLayout,
    metrics::{chat_panel as metrics, window},
};

/// Where this window shows its chat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatPlace {
    #[default]
    Hidden,
    /// Beside the page.
    Docked,
    /// In place of a new tab page.
    Page,
}

/// Takes room from the page for a chat beside it, on the side away from the
/// sidebar. `wanted` is the width that the user gave it. The page keeps the
/// least width it can have, and a window without that much room shows the chat
/// in its place.
pub(super) fn dock_chat(layout: &mut ShellLayout, gap: f32, wanted: Option<f32>) {
    let card = layout.card;
    let width = wanted
        .unwrap_or(metrics::PANEL_WIDTH)
        .max(metrics::MINIMUM_PANEL_WIDTH)
        .min(card.width - gap - window::MINIMUM_PAGE_WIDTH);
    if card.is_empty() || width < metrics::MINIMUM_PANEL_WIDTH {
        layout.chat_page = true;
        return;
    }
    let left = layout.sidebar_on_right;
    layout.chat_panel = Rect {
        x: if left { card.x } else { card.right() - width },
        width,
        ..card
    };
    layout.card = Rect {
        x: if left { card.x + width + gap } else { card.x },
        width: card.width - width - gap,
        ..card
    };
}

/// The strip between the page and the chat beside it, which changes the
/// chat's width. The chat lends it what the gap lacks. Empty without such a
/// chat.
#[must_use]
pub fn chat_edge(layout: &ShellLayout) -> Rect {
    let (page, chat) = (layout.card, layout.chat_panel);
    if page.is_empty() || chat.is_empty() {
        return Rect::default();
    }
    let after = chat.x > page.x;
    let (start, end) = if after {
        (page.right(), chat.x)
    } else {
        (chat.right(), page.x)
    };
    let missing = (metrics::EDGE_WIDTH - (end - start)).max(0.0);
    Rect {
        x: if after { start } else { start - missing },
        width: end - start + missing,
        ..chat
    }
}

/// The chat's width after its edge moved by `delta` from where it was
/// `started` wide. The chat and the page keep the least room they need.
#[must_use]
pub fn chat_width_after_drag(layout: &ShellLayout, started: f32, delta: f32) -> f32 {
    let grows = if layout.chat_panel.x > layout.card.x {
        -delta
    } else {
        delta
    };
    let room = layout.chat_panel.width + layout.card.width - window::MINIMUM_PAGE_WIDTH;
    (started + grows)
        .min(room)
        .max(metrics::MINIMUM_PANEL_WIDTH)
        .round()
}

/// The parts of a chat, from top to bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChatParts {
    /// The title. Without answers it takes their place too.
    pub top: Rect,
    /// Where the browser shows the answers. Empty when there are none.
    pub transcript: Rect,
    /// The question and the cards that wait for the user.
    pub bottom: Rect,
}

/// Divides a chat's `region`, whose lower part needs `footer`.
#[must_use]
pub fn split_chat(region: Rect, footer: f32, transcript: bool) -> ChatParts {
    if region.is_empty() {
        return ChatParts::default();
    }
    let header = metrics::HEADER_HEIGHT;
    let footer = footer
        .min(region.height * metrics::MAXIMUM_FOOTER)
        .min(region.height - header)
        .max(0.0)
        .round();
    let above = region.height - footer;
    let shows = transcript && above - header >= metrics::MINIMUM_TRANSCRIPT;
    let top = if shows { header } else { above };
    ChatParts {
        top: Rect {
            height: top,
            ..region
        },
        transcript: if shows {
            Rect {
                y: region.y + top,
                height: above - top,
                ..region
            }
        } else {
            Rect::default()
        },
        bottom: Rect {
            y: region.y + above,
            height: footer,
            ..region
        },
    }
}
