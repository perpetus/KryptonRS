//! Tab list, Essentials grid, drag visuals, hover card, tab switcher, folders,
//! split view, and Glance view tokens from `design/tokens.json`.

use gpui::{Pixels, Rgba, px};

use crate::color::argb;

/// Essentials audio badge placement (`essentialAudioBadge`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EssentialAudioBadgeTokens {
    pub size: Pixels,
    pub glyph_size: Pixels,
    pub trailing_offset: Pixels,
    pub top_offset: Pixels,
}

/// Default `essentialAudioBadge` tokens.
pub const ESSENTIAL_AUDIO_BADGE: EssentialAudioBadgeTokens = EssentialAudioBadgeTokens {
    size: px(18.0),
    glyph_size: px(12.0),
    trailing_offset: px(10.0),
    top_offset: px(8.0),
};

/// Essentials grid track minima and reflow timing (`essentialsGrid`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EssentialsGridTokens {
    pub paired_fraction: f32,
    pub triple_fraction: f32,
    pub five_fraction: f32,
    pub five_minimum: Pixels,
    pub tab_height_outset: Pixels,
    pub reflow_ms: f32,
}

/// Default `essentialsGrid` tokens.
pub const ESSENTIALS_GRID: EssentialsGridTokens = EssentialsGridTokens {
    paired_fraction: 0.23,
    triple_fraction: 0.3,
    five_fraction: 0.25,
    five_minimum: px(48.0),
    tab_height_outset: px(4.0),
    reflow_ms: 300.0,
};

/// Tab drag indicator, ghost opacity, thresholds, and motion (`tabDrag`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabDragTokens {
    pub indicator_thickness: Pixels,
    pub indicator_radius: Pixels,
    pub indicator_separation: Pixels,
    pub indicator_gap: Pixels,
    pub indicator_mix: f32,
    pub indicator_light: Rgba,
    pub indicator_dark: Rgba,
    pub move_threshold: f32,
    pub folder_threshold: f32,
    pub split_band_fraction: f32,
    /// How long the pointer rests on a tab before the tab offers a split.
    pub split_rest_ms: u64,
    /// How far in and out of a side of the sidebar a drag asks for the Space
    /// there.
    pub space_edge: Pixels,
    /// The most of a narrow sidebar that each side takes for that.
    pub space_edge_share: f32,
    /// How far the pointer comes towards a side before the side counts.
    pub space_approach: Pixels,
    /// How long the pointer rests at a side before the Space changes.
    pub space_rest_ms: u64,
    pub tile_cursor_offset: Pixels,
    /// Side of the dragged tab's icon tile over a split.
    pub split_tile: Pixels,
    /// Room around the dragged tab for its bounce.
    pub ghost_bleed: Pixels,
    pub shift_ms: f32,
    pub ghost_opacity: f32,
    pub edge_scroll: Pixels,
}

/// Default `tabDrag` tokens.
pub const TAB_DRAG: TabDragTokens = TabDragTokens {
    indicator_thickness: px(2.0),
    indicator_radius: px(5.0),
    indicator_separation: px(4.0),
    indicator_gap: px(4.0),
    indicator_mix: 0.5,
    indicator_light: argb(0xD900_0000),
    indicator_dark: argb(0xF2FF_FFFF),
    move_threshold: 0.5,
    folder_threshold: 0.2,
    split_band_fraction: 0.5,
    split_rest_ms: 200,
    space_edge: px(20.0),
    space_edge_share: 0.125,
    space_approach: px(8.0),
    space_rest_ms: 500,
    tile_cursor_offset: px(16.0),
    split_tile: px(36.0),
    ghost_bleed: px(4.0),
    shift_ms: 100.0,
    ghost_opacity: 0.85,
    edge_scroll: px(12.0),
};

/// Tab hover card geometry and timing (`tabHover`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabHoverTokens {
    pub show_delay_minimum_ms: u32,
    pub show_delay_maximum_ms: u32,
    pub show_delay_standard_extra_ms: u32,
    pub reshow_within_ms: u32,
    /// How long the card stays after the pointer left its tab, which it also
    /// does in the gap before the next one.
    pub linger_ms: u32,
    pub slide_ms: f32,
    /// The part of a slide until which a card that turns to another tab keeps
    /// its speed.
    pub slide_turns_until: f32,
    pub enter_ms: f32,
    pub leave_ms: f32,
    pub picture_ms: f32,
    /// How long the last tab's picture stands in for the next one.
    pub picture_wait_ms: f32,
    /// How long a tab's highlight takes to come and go.
    pub highlight_ms: f32,
    pub placeholder_icon_size: Pixels,
    pub width: Pixels,
    pub theme_tint: f32,
    pub padding: Pixels,
    pub border_width: Pixels,
    pub radius: Pixels,
    pub title_size: Pixels,
    pub detail_size: Pixels,
    pub title_gap: Pixels,
    pub thumbnail_aspect_ratio: f32,
    pub footer_padding_inline: Pixels,
    pub footer_padding_block: Pixels,
    pub status_gap: Pixels,
    pub placement_gap: Pixels,
}

/// Default `tabHover` tokens.
pub const TAB_HOVER: TabHoverTokens = TabHoverTokens {
    show_delay_minimum_ms: 300,
    show_delay_maximum_ms: 800,
    show_delay_standard_extra_ms: 500,
    reshow_within_ms: 300,
    linger_ms: 100,
    slide_ms: 200.0,
    slide_turns_until: 0.8,
    enter_ms: 200.0,
    leave_ms: 150.0,
    picture_ms: 200.0,
    picture_wait_ms: 60.0,
    highlight_ms: 200.0,
    placeholder_icon_size: px(64.0),
    width: px(300.0),
    theme_tint: 0.12,
    padding: px(12.0),
    border_width: px(1.0),
    radius: px(10.0),
    title_size: px(13.0),
    detail_size: px(11.0),
    title_gap: px(1.0),
    thumbnail_aspect_ratio: 16.0 / 9.0,
    footer_padding_inline: px(12.0),
    footer_padding_block: px(8.0),
    status_gap: px(4.0),
    placement_gap: px(12.0),
};

/// Dark-mode hover card surface colours (`tabHoverDark`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabHoverDarkPalette {
    pub background: Rgba,
    pub border: Rgba,
    pub thumbnail: Rgba,
}

/// Default `tabHoverDark` palette.
pub const TAB_HOVER_DARK: TabHoverDarkPalette = TabHoverDarkPalette {
    background: argb(0xF517_1717),
    border: argb(0x26FF_FFFF),
    thumbnail: argb(0xE61B_1B1B),
};

/// Ctrl+Tab visual switcher tokens (`tabSwitcher`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabSwitcherTokens {
    pub max_width: Pixels,
    pub margin: Pixels,
    pub padding: Pixels,
    pub gap: Pixels,
    pub card_width: Pixels,
    pub radius: Pixels,
    pub card_radius: Pixels,
    pub card_padding: Pixels,
    pub header_gap: Pixels,
    pub title_height: Pixels,
    pub icon_size: Pixels,
    pub thumbnail_aspect_ratio: f32,
    pub border_width: Pixels,
    pub tint_opacity: f32,
    pub luminosity_opacity: f32,
}

/// Default `tabSwitcher` tokens.
pub const TAB_SWITCHER: TabSwitcherTokens = TabSwitcherTokens {
    max_width: px(1440.0),
    margin: px(24.0),
    padding: px(20.0),
    gap: px(12.0),
    card_width: px(240.0),
    radius: px(18.0),
    card_radius: px(10.0),
    card_padding: px(8.0),
    header_gap: px(16.0),
    title_height: px(28.0),
    icon_size: px(18.0),
    thumbnail_aspect_ratio: 16.0 / 9.0,
    border_width: px(2.0),
    tint_opacity: 0.32,
    luminosity_opacity: 0.18,
};

/// Layered folder icon artwork and motion (`folder`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FolderTokens {
    pub indent: Pixels,
    /// Where the line to the folder's rows starts, from the folder's icon.
    pub guide_x: Pixels,
    /// How far that line turns towards the last row's icon.
    pub guide_turn: Pixels,
    pub size: Pixels,
    pub view_box: f32,
    pub glyph_size: Pixels,
    pub glyph_x: f32,
    pub glyph_y: f32,
    pub stroke_width: Pixels,
    pub shade_opacity: f32,
    pub back_shade_start: f32,
    pub back_shade_end: f32,
    pub front_shade_height: f32,
    pub motion_ms: f32,
    pub open_scale: f32,
    pub open_skew: f32,
    pub back_x: f32,
    pub front_x: f32,
    pub open_y: f32,
    pub black: Rgba,
    pub white: Rgba,
    pub back_light: Rgba,
    pub back_dark: Rgba,
    pub back_accent: f32,
    pub front_light_mix: f32,
    pub front_dark_mix: f32,
    pub stroke_dark: Rgba,
    pub branding_dark: Rgba,
    pub primary_dark_weight: f32,
    pub stroke_dark_mix: f32,
    pub stroke_light_mix: f32,
}

/// Default `folder` tokens.
pub const FOLDER: FolderTokens = FolderTokens {
    indent: px(20.0),
    guide_x: px(12.0),
    guide_turn: px(6.0),
    size: px(28.0),
    view_box: 27.0,
    glyph_size: px(11.0),
    glyph_x: 8.5,
    glyph_y: 10.5,
    stroke_width: px(1.5),
    shade_opacity: 0.1,
    back_shade_start: 5.625,
    back_shade_end: 22.375,
    front_shade_height: 12.75,
    motion_ms: 300.0,
    open_scale: 0.85,
    open_skew: 16.0,
    back_x: -4.0,
    front_x: 8.0,
    open_y: 2.0,
    black: argb(0xFF00_0000),
    white: argb(0xFFFF_FFFF),
    back_light: argb(0xFF80_8080),
    back_dark: argb(0xFFC1_C1C1),
    back_accent: 0.6,
    front_light_mix: 0.7,
    front_dark_mix: 0.4,
    stroke_dark: argb(0xFFEB_EBEB),
    branding_dark: argb(0xFF10_1010),
    primary_dark_weight: 0.2,
    stroke_dark_mix: 0.15,
    stroke_light_mix: 0.5,
};

/// Live Folder editor dialog geometry (`liveFolderEditor`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveFolderEditorTokens {
    pub width: Pixels,
    pub max_height: Pixels,
    pub margin: Pixels,
    pub padding: Pixels,
}

/// Default `liveFolderEditor` tokens.
pub const LIVE_FOLDER_EDITOR: LiveFolderEditorTokens = LiveFolderEditorTokens {
    width: px(360.0),
    max_height: px(620.0),
    margin: px(20.0),
    padding: px(16.0),
};

/// Split-view tab row, chooser, and options popup tokens (`splitView`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitViewTokens {
    pub divider_width: Pixels,
    pub outline_width: Pixels,
    pub outline_light_darken: f32,
    pub row_padding: Pixels,
    pub member_padding: Pixels,
    pub member_content_padding: Pixels,
    pub member_close_min_width: Pixels,
    /// Border of the box around each tab of a split row.
    pub member_border_width: Pixels,
    pub member_border_light: Rgba,
    pub member_border_dark: Rgba,
    /// How much of the accent fills the place a dragged tab would take.
    pub placeholder_fill: f32,
    pub placeholder_content: f32,
    pub member_icon_size: Pixels,
    pub member_gap: Pixels,
    pub chooser_width: Pixels,
    pub chooser_height: Pixels,
    pub snap_columns: usize,
    pub snap_preview_width: Pixels,
    pub snap_preview_height: Pixels,
    pub snap_gap: Pixels,
    pub snap_tile_padding: Pixels,
    pub snap_pane_radius: Pixels,
    pub snap_pane_stroke: Pixels,
    pub chooser_row_height: Pixels,
    pub glance_inset: Pixels,
    pub glance_toolbar_height: Pixels,
    pub motion_ms: f32,
    pub options_width: Pixels,
    pub options_padding: Pixels,
    pub options_page_height: Pixels,
    pub options_title_width: Pixels,
    pub options_columns: usize,
    pub pane_header_width: Pixels,
    pub pane_header_height: Pixels,
}

/// Default `splitView` tokens.
pub const SPLIT_VIEW: SplitViewTokens = SplitViewTokens {
    divider_width: px(4.0),
    outline_width: px(2.0),
    outline_light_darken: 0.2,
    row_padding: px(2.0),
    member_padding: px(2.0),
    member_content_padding: px(4.0),
    member_close_min_width: px(70.0),
    member_border_width: px(1.0),
    member_border_light: argb(0x1A00_0000),
    member_border_dark: argb(0x33FF_FFFF),
    placeholder_fill: 0.4,
    placeholder_content: 0.7,
    member_icon_size: px(14.0),
    member_gap: px(2.0),
    chooser_width: px(480.0),
    chooser_height: px(280.0),
    snap_columns: 4,
    snap_preview_width: px(88.0),
    snap_preview_height: px(48.0),
    snap_gap: px(4.0),
    snap_tile_padding: px(6.0),
    snap_pane_radius: px(2.0),
    snap_pane_stroke: px(1.0),
    chooser_row_height: px(36.0),
    glance_inset: px(24.0),
    glance_toolbar_height: px(36.0),
    motion_ms: 160.0,
    options_width: px(232.0),
    options_padding: px(8.0),
    options_page_height: px(24.0),
    options_title_width: px(180.0),
    options_columns: 2,
    pane_header_width: px(156.0),
    pane_header_height: px(28.0),
};

/// Glance preview card, button chrome, and motion tokens (`glance`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlanceTokens {
    pub width_ratio: f32,
    pub controls_top: Pixels,
    pub controls_padding: Pixels,
    pub button_size: Pixels,
    pub button_gap: Pixels,
    pub icon_size: Pixels,
    pub motion_ms: f32,
    pub controls_ms: f32,
    pub controls_offset: Pixels,
    pub button_motion_ms: f32,
    pub close_speed: f32,
    pub parent_scale: f32,
    pub parent_opacity: f32,
    pub shadow_blur: Pixels,
    pub shadow_offset: Pixels,
    pub shadow_alpha: f32,
    pub button_shadow_blur: Pixels,
    pub button_shadow_alpha: f32,
    pub button_light: Rgba,
    pub button_dark: Rgba,
    pub button_primary_mix: f32,
    pub hover_light: Rgba,
    pub hover_dark: Rgba,
    pub hover_scale: f32,
    pub press_scale: f32,
    pub disabled_opacity: f32,
}

/// Default `glance` tokens.
pub const GLANCE: GlanceTokens = GlanceTokens {
    width_ratio: 0.8,
    controls_top: px(15.0),
    controls_padding: px(12.0),
    button_size: px(34.0),
    button_gap: px(12.0),
    icon_size: px(18.0),
    motion_ms: 350.0,
    controls_ms: 200.0,
    controls_offset: px(20.0),
    button_motion_ms: 50.0,
    close_speed: 1.5,
    parent_scale: 0.97,
    parent_opacity: 0.3,
    shadow_blur: px(8.0),
    shadow_offset: px(3.0),
    shadow_alpha: 0.24,
    button_shadow_blur: px(12.0),
    button_shadow_alpha: 0.07,
    button_light: argb(0xFF18_1818),
    button_dark: argb(0xFFE7_E7E7),
    button_primary_mix: 0.04,
    hover_light: argb(0xFF29_2929),
    hover_dark: argb(0xFFCC_CCCC),
    hover_scale: 1.02,
    press_scale: 0.98,
    disabled_opacity: 0.5,
};

/// Horizontal tab strip geometry, grouping, and flare curve tokens
/// (`horizontalTabs` in `design/tokens.json:220-254`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HorizontalTabsTokens {
    pub tab_standard_width: Pixels,
    pub tab_pinned_width: Pixels,
    pub tab_minimum_active_width: Pixels,
    pub tab_minimum_inactive_width: Pixels,
    pub tab_content_inset: Pixels,
    pub tab_close_minimum_content_width: Pixels,
    pub group_gap: Pixels,
    pub group_padding: Pixels,
    pub group_radius: Pixels,
    pub active_flare: Pixels,
    pub folder_chip_max_width: Pixels,
    pub folder_chevron_size: Pixels,
    pub chevron_gap: Pixels,
    pub compact_address_width: Pixels,
    pub centered_max_width: Pixels,
}

/// Default `horizontalTabs` tokens (`design/tokens.json:222-236`).
pub const HORIZONTAL_TABS: HorizontalTabsTokens = HorizontalTabsTokens {
    tab_standard_width: px(232.0),
    tab_pinned_width: px(40.0),
    tab_minimum_active_width: px(32.0),
    tab_minimum_inactive_width: px(16.0),
    tab_content_inset: px(8.0),
    tab_close_minimum_content_width: px(68.0),
    group_gap: px(6.0),
    group_padding: px(2.0),
    group_radius: px(10.0),
    active_flare: px(8.0),
    folder_chip_max_width: px(180.0),
    folder_chevron_size: px(10.0),
    chevron_gap: px(6.0),
    compact_address_width: px(350.0),
    centered_max_width: px(700.0),
};
