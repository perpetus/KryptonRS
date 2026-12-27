use super::ChromeMetrics;
use crate::metrics::{compact, sidebar, tabs, toolbar, window};

/// Krypton's own look, built from the shared constants.
pub static WINDOWS: ChromeMetrics = ChromeMetrics {
    follows_title_bar: true,
    tab_height: tabs::HEIGHT,
    strip_tab_height: tabs::HEIGHT,
    strip_tab_gap: tabs::GAP,
    toolbar_height: toolbar::HEIGHT,
    compact_toolbar_height: compact::TOOLBAR_HEIGHT,
    header_height: sidebar::HEADER_HEIGHT,
    single_header_height: sidebar::SINGLE_HEADER_HEIGHT,
    button_size: toolbar::BUTTON_SIZE,
    button_margin: toolbar::BUTTON_MARGIN,
    caption_button_width: window::CAPTION_BUTTON_WIDTH,
    caption_edge: 0.0,
    captions_leading: false,
    sidebar_padding: sidebar::PADDING,
    sidebar_default_width: sidebar::DEFAULT_WIDTH,
    sidebar_min_width: sidebar::MIN_WIDTH,
    card_radius: window::CARD_RADIUS,
    compact_page_radius: window::COMPACT_PAGE_RADIUS,
    minimal_page_radius: window::MINIMAL_PAGE_RADIUS,
};
