//! Quick window context, after the shell layout selects the quick surface.

use crate::core::geometry::Rect;
use crate::layout::shell_layout::ShellLayout;
use crate::metrics::quick_window as metrics;
use crate::model::{downloads::Download, window::QuickWindowInfo};
use crate::state::{library::LibraryState, window::WindowChromeState, workspaces::WorkspacesState};

/// Browser metadata and download rows available to the quick window.
#[derive(Debug)]
pub struct QuickWindow<'a> {
    pub info: &'a QuickWindowInfo,
    pub workspace_name: &'a str,
    pub downloads: &'a [Download],
}

/// The quick surface receives download notices once the browser supplies its context.
#[must_use]
pub fn present_quick_window<'a>(
    layout: &ShellLayout,
    chrome: &'a WindowChromeState,
    workspaces: &'a WorkspacesState,
    library: &'a LibraryState,
) -> Option<QuickWindow<'a>> {
    if !layout.quick {
        return None;
    }
    let info = chrome.quick_window()?;
    let workspace_name = info
        .space
        .and_then(|space| workspaces.find(space))
        .map_or("", |space| space.name.as_str());
    Some(QuickWindow {
        info,
        workspace_name,
        downloads: library.downloads(),
    })
}

/// Where the cards may go: the page, inset on every side.
#[must_use]
pub fn quick_card_area(layout: &ShellLayout) -> Rect {
    let inset = metrics::OVERLAY_INSET;
    Rect {
        x: layout.card.x + inset,
        y: layout.card.y + inset,
        width: layout.card.width - 2.0 * inset,
        height: layout.card.height - 2.0 * inset,
    }
}

/// The introduction's place in `area`, against its top right corner.
#[must_use]
pub fn place_quick_intro(area: Rect, height: f32) -> Rect {
    let width = metrics::INTRO_WIDTH.min(area.width);
    Rect {
        x: area.right() - width,
        y: area.y,
        width,
        height: height.min(area.height),
    }
}

/// Download cards that fit below the introduction, filling rows from the
/// bottom left up. When some don't fit, the newest ones win.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuickDownloadGrid {
    area: Rect,
    width: f32,
    columns: usize,
    capacity: usize,
}

impl QuickDownloadGrid {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a handful of cards, never negative"
    )]
    #[must_use]
    pub fn new(area: Rect, intro_height: f32) -> Self {
        let gap = metrics::CARD_GAP;
        let taken = if intro_height > 0.0 {
            intro_height + gap
        } else {
            0.0
        };
        let width = metrics::DOWNLOAD_WIDTH.min(area.width).max(1.0);
        let fit = |space: f32, card: f32| ((space + gap) / (card + gap)).max(0.0) as usize;
        let columns = fit(area.width, width).max(1);
        Self {
            area,
            width,
            columns,
            capacity: columns * fit(area.height - taken, metrics::DOWNLOAD_HEIGHT),
        }
    }

    /// The downloads that get a card, in browser order.
    #[must_use]
    pub fn shown<'a>(&self, downloads: &'a [Download]) -> &'a [Download] {
        let hidden = downloads.len().saturating_sub(self.capacity);
        downloads.get(hidden..).unwrap_or_default()
    }

    /// The place of the `index`th shown card.
    #[must_use]
    pub fn place(&self, index: usize) -> Rect {
        let gap = metrics::CARD_GAP;
        let column = (index % self.columns) as f32;
        let row = (index / self.columns) as f32;
        Rect {
            x: self.area.x + column * (self.width + gap),
            y: self.area.bottom()
                - row * (metrics::DOWNLOAD_HEIGHT + gap)
                - metrics::DOWNLOAD_HEIGHT,
            width: self.width,
            height: metrics::DOWNLOAD_HEIGHT,
        }
    }
}
