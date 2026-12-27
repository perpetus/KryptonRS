//! Placement of the Library panel over the sidebar and page.

use crate::{
    core::geometry::Rect, layout::shell_layout::ShellLayout, metrics::library as tokens,
    model::library::LibrarySection,
};

/// The panel's client rectangle and the width of its content beside the rail.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LibraryPanelLayout {
    pub bounds: Rect,
    pub content_width: f32,
    pub on_right: bool,
}

/// Width of the Spaces strip, including its trailing add control.
#[must_use]
pub fn library_spaces_width(count: usize) -> f32 {
    count as f32 * (tokens::SPACE_CARD_WIDTH + tokens::SPACE_CARD_GAP)
        + tokens::SPACE_ADD_SIZE
        + 2.0 * tokens::SPACE_CARD_PADDING
}

/// Places the panel on the sidebar's side. It clears the native captions when
/// they share that side.
#[must_use]
pub fn library_panel_layout(
    layout: &ShellLayout,
    client: Rect,
    section: LibrarySection,
    space_count: usize,
) -> LibraryPanelLayout {
    if client.is_empty() {
        return LibraryPanelLayout::default();
    }
    let content = if section == LibrarySection::Spaces {
        library_spaces_width(space_count).max(tokens::CONTENT_WIDTH)
    } else {
        tokens::CONTENT_WIDTH
    };
    let width = (tokens::SIDE_WIDTH + content)
        .min(client.width * tokens::MAX_CLIENT_FRACTION)
        .max(0.0);
    let on_right = layout.sidebar_on_right;
    let titlebar = layout.native_titlebar;
    let captions = !layout.caption_overlay || layout.caption_visible;
    let top = if layout.captions.shown() {
        // Below the buttons that the interface draws on the panel's side.
        if layout.captions.set.leading == on_right {
            0.0
        } else {
            (layout.captions.bounds.bottom() - client.y).clamp(0.0, client.height)
        }
    } else if on_right && titlebar.enabled && captions {
        titlebar.height.clamp(0.0, client.height)
    } else {
        0.0
    };
    LibraryPanelLayout {
        bounds: Rect {
            x: if on_right {
                client.x + client.width - width
            } else {
                client.x
            },
            y: client.y + top,
            width,
            height: client.height - top,
        },
        content_width: (width - tokens::SIDE_WIDTH).max(0.0),
        on_right,
    }
}
