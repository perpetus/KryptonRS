//! Where the mark and the search bar are on the new tab page.

use crate::{
    core::geometry::Rect,
    metrics::{search_box, start_page as metrics},
};

/// Places of one new tab page, in the coordinates of its region.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StartPageLayout {
    /// Empty where the page is too low for it.
    pub mark: Rect,
    /// The bar while nothing is listed under it.
    pub bar: Rect,
}

/// Both the page and the open bar's own window use these places, so the bar
/// doesn't move when it opens.
#[must_use]
pub fn start_page_layout(region: Rect) -> StartPageLayout {
    if region.is_empty() {
        return StartPageLayout::default();
    }
    let bar_height = search_box::INPUT_HEIGHT + 2.0 * search_box::BORDER_WIDTH;
    let width = (region.width - 2.0 * metrics::SIDE_MARGIN).clamp(0.0, metrics::BAR_WIDTH);
    let shows_mark = region.height >= metrics::MARK_MINIMUM_HEIGHT;
    let above = if shows_mark {
        metrics::MARK_SIZE + metrics::MARK_GAP
    } else {
        0.0
    };
    let group = above + bar_height;
    let top = region.y + (region.height * metrics::CENTER - group / 2.0).max(0.0);
    let middle = region.x + region.width / 2.0;
    StartPageLayout {
        mark: if shows_mark {
            Rect {
                x: (middle - metrics::MARK_SIZE / 2.0).round(),
                y: top.round(),
                width: metrics::MARK_SIZE,
                height: metrics::MARK_SIZE,
            }
        } else {
            Rect::default()
        },
        bar: Rect {
            x: (middle - width / 2.0).round(),
            y: (top + above).round(),
            width,
            height: bar_height,
        },
    }
}
