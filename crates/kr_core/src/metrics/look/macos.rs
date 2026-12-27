use super::ChromeMetrics;

/// A Mac window's toolbar and sidebar, in sizes of our own that also fit a
/// window on another system.
pub static MACOS: ChromeMetrics = ChromeMetrics {
    follows_title_bar: false,
    tab_height: 32.0,
    strip_tab_height: 30.0,
    strip_tab_gap: 5.0,
    toolbar_height: 44.0,
    compact_toolbar_height: 44.0,
    header_height: 44.0,
    single_header_height: 44.0,
    button_size: 30.0,
    button_margin: 1.5,
    caption_button_width: 21.0,
    caption_edge: 8.0,
    captions_leading: true,
    sidebar_padding: 6.0,
    sidebar_default_width: 240.0,
    sidebar_min_width: 172.0,
    card_radius: 10.0,
    compact_page_radius: 8.0,
    minimal_page_radius: 8.0,
};
