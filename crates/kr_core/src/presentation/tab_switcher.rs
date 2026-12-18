//! The switcher's visible page and one-row placement.

use crate::core::{
    flags::Flags,
    geometry::Rect,
    ids::{ImageId, TabId},
};
use crate::metrics::tab_switcher as metrics;
use crate::model::{
    appearance::AppearanceFlag,
    tab_switcher::{TAB_SWITCHER_PAGE_SIZE, TabSwitcherState},
    tabs::TabFlag,
};
use crate::state::tabs::TabsState;

/// Tab data for a single card on the visible switcher page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabSwitcherItem<'a> {
    pub tab: TabId,
    pub title: &'a str,
    pub favicon: Option<ImageId>,
    pub thumbnail: Option<ImageId>,
    pub sleeping: bool,
}

/// The current page. A missing tab retains its slot while browser updates arrive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabSwitcherPage<'a> {
    pub open: bool,
    pub awake_only: bool,
    pub selected: usize,
    pub total: usize,
    pub first: usize,
    items: [Option<TabSwitcherItem<'a>>; TAB_SWITCHER_PAGE_SIZE],
    count: usize,
}

impl<'a> TabSwitcherPage<'a> {
    /// Current items in candidate order, including empty slots.
    #[must_use]
    pub fn items(&self) -> &[Option<TabSwitcherItem<'a>>] {
        self.items.split_at(self.count).0
    }
}

/// Present only the selected page and reuse the browser's thumbnail slots.
#[must_use]
pub fn present_tab_switcher<'a>(
    state: &TabSwitcherState,
    tabs: &'a TabsState,
    appearance: Flags<AppearanceFlag>,
) -> TabSwitcherPage<'a> {
    let mut page = TabSwitcherPage {
        open: state.open,
        awake_only: appearance.has(AppearanceFlag::SwitcherAwakeOnly),
        ..TabSwitcherPage::default()
    };
    if !state.open {
        return page;
    }
    page.total = state.tabs.len();
    page.first = state.selected / TAB_SWITCHER_PAGE_SIZE * TAB_SWITCHER_PAGE_SIZE;
    page.selected = state.selected - page.first;
    let Some(candidates) = state.tabs.get(page.first..) else {
        return page;
    };
    page.count = candidates.len().min(TAB_SWITCHER_PAGE_SIZE);
    for ((&id, preview), slot) in candidates.iter().zip(&state.previews).zip(&mut page.items) {
        if let Some(tab) = tabs.find(id) {
            *slot = Some(TabSwitcherItem {
                tab: id,
                title: &tab.title,
                favicon: tab.favicon,
                thumbnail: preview.thumbnail,
                sleeping: tab.flags.has(TabFlag::Sleeping),
            });
        }
    }
    page
}

/// Outer switcher bounds and thumbnail height, all in client DIPs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabSwitcherMetrics {
    pub bounds: Rect,
    pub columns: usize,
    pub image_height: f32,
}

/// Stay in a single row in narrow windows by shrinking the previews.
#[must_use]
pub fn measure_tab_switcher(client: Rect, count: usize) -> TabSwitcherMetrics {
    let available = client.inset(metrics::MARGIN);
    let columns = count.clamp(1, TAB_SWITCHER_PAGE_SIZE);
    let gaps = (columns - 1) as f32 * metrics::GAP;
    let desired_width = columns as f32 * metrics::CARD_WIDTH + gaps + 2.0 * metrics::PADDING;
    let width = metrics::MAX_WIDTH
        .min(available.width)
        .min(desired_width)
        .max(1.0);
    let tile = ((width - 2.0 * metrics::PADDING - gaps) / columns as f32).max(1.0);
    let card_inset = 2.0 * (metrics::CARD_PADDING + metrics::BORDER_WIDTH);
    let image_height = ((tile - card_inset) / metrics::THUMBNAIL_ASPECT_RATIO)
        .min(
            available.height
                - 2.0 * metrics::PADDING
                - 2.0 * metrics::HEADER_GAP
                - 2.0 * metrics::TITLE_HEIGHT
                - metrics::TITLE_HEIGHT
                - card_inset,
        )
        .max(1.0);
    let height = 2.0 * metrics::PADDING
        + 2.0 * metrics::HEADER_GAP
        + 2.0 * metrics::TITLE_HEIGHT
        + image_height
        + metrics::TITLE_HEIGHT
        + card_inset;
    TabSwitcherMetrics {
        bounds: Rect {
            x: client.x + (client.width - width) / 2.0,
            y: client.y + ((client.height - height) / 2.0).max(0.0),
            width,
            height,
        },
        columns,
        image_height,
    }
}
