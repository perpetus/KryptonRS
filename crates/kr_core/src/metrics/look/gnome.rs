use super::ChromeMetrics;

/// Header bars, rows and radii of GNOME's application style.
pub static GNOME: ChromeMetrics = ChromeMetrics {
    follows_title_bar: false,
    tab_height: 36.0,
    strip_tab_height: 34.0,
    strip_tab_gap: 6.0,
    toolbar_height: 46.0,
    compact_toolbar_height: 46.0,
    header_height: 46.0,
    single_header_height: 46.0,
    button_size: 34.0,
    button_margin: 1.5,
    caption_button_width: 34.0,
    caption_edge: 6.0,
    captions_leading: false,
    sidebar_padding: 4.0,
    sidebar_default_width: 240.0,
    sidebar_min_width: 184.0,
    card_radius: 12.0,
    compact_page_radius: 9.0,
    minimal_page_radius: 9.0,
};
