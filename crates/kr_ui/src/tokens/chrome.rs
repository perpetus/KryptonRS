//! Shell chrome, spacing, radii, compact reveals, notifications, and toolbar
//! tokens from `design/tokens.json`.

use gpui::{Pixels, Rgba, px};

use crate::color::argb;

/// Core corner radii from `radius` and `spacing` in `design/tokens.json`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radii {
    pub card: Pixels,
    pub tab: Pixels,
    pub pill: Pixels,
    pub favorite: Pixels,
    pub button: Pixels,
    pub overlay: Pixels,
    pub compact_page: Pixels,
    pub minimal_page: Pixels,
    pub compact_reveal: Pixels,
    pub control_resource: Pixels,
    pub overlay_resource: Pixels,
}

impl Radii {
    /// Default Krypton corner radii before `CornerStyle` scaling.
    pub const KRYPTON: Self = Self {
        card: px(10.0),
        tab: px(8.0),
        pill: px(8.0),
        favorite: px(14.0),
        button: px(8.0),
        overlay: px(15.0),
        compact_page: px(6.0),
        minimal_page: px(5.0),
        compact_reveal: px(6.0),
        control_resource: px(4.0),
        overlay_resource: px(8.0),
    };
}

/// View spacing and chrome element sizes from `spacing` in `design/tokens.json`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    pub window_margin: Pixels,
    pub compact_page_margin: Pixels,
    pub minimal_page_margin: Pixels,
    pub sidebar_padding: Pixels,
    pub header_height: Pixels,
    pub single_header_height: Pixels,
    pub toolbar_height: Pixels,
    pub pill_height: Pixels,
    pub field_height: Pixels,
    pub field_padding: Pixels,
    pub urlbar_margin: Pixels,
    pub spring_width: Pixels,
    pub tab_height: Pixels,
    pub tab_gap: Pixels,
    pub tab_inset: Pixels,
    pub tab_padding: Pixels,
    pub new_tab_padding_end: Pixels,
    pub tab_icon_gap: Pixels,
    pub workspace_height: Pixels,
    pub workspace_collapsed_height: Pixels,
    pub workspace_gap: Pixels,
    pub workspace_inset: Pixels,
    pub separator_height: Pixels,
    pub separator_thickness: Pixels,
    pub separator_inset: Pixels,
    pub section_gap: Pixels,
    pub favorite_height: Pixels,
    pub favorite_active_border_width: Pixels,
    pub favorite_gap: Pixels,
    pub favorite_min_fraction: f32,
    pub favorite_columns: usize,
    pub icon_size: Pixels,
    pub action_icon_size: Pixels,
    pub button_size: Pixels,
    pub button_margin: Pixels,
    pub close_button_size: Pixels,
    pub close_glyph_size: Pixels,
    pub drag_strip_height: Pixels,
    pub splitter_width: Pixels,
}

impl Spacing {
    /// Default Krypton view spacing tokens.
    pub const KRYPTON: Self = Self {
        window_margin: px(8.0),
        compact_page_margin: px(4.0),
        minimal_page_margin: px(3.0),
        sidebar_padding: px(5.0),
        header_height: px(38.0),
        single_header_height: px(36.0),
        toolbar_height: px(38.0),
        pill_height: px(36.0),
        field_height: px(32.0),
        field_padding: px(6.0),
        urlbar_margin: px(5.0),
        spring_width: px(112.0),
        tab_height: px(36.0),
        tab_gap: px(2.0),
        tab_inset: px(2.0),
        tab_padding: px(8.0),
        new_tab_padding_end: px(0.0),
        tab_icon_gap: px(8.5),
        workspace_height: px(44.0),
        workspace_collapsed_height: px(38.0),
        workspace_gap: px(5.0),
        workspace_inset: px(3.0),
        separator_height: px(22.0),
        separator_thickness: px(1.0),
        separator_inset: px(4.0),
        section_gap: px(14.0),
        favorite_height: px(46.0),
        favorite_active_border_width: px(1.0),
        favorite_gap: px(4.0),
        favorite_min_fraction: 0.237,
        favorite_columns: 4,
        icon_size: px(16.0),
        action_icon_size: px(20.0),
        button_size: px(28.0),
        button_margin: px(1.0),
        close_button_size: px(24.0),
        close_glyph_size: px(10.0),
        drag_strip_height: px(10.0),
        splitter_width: px(8.0),
    };
}

/// Light-mode custom workspace chrome ink rules (`lightChrome`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightChromeTokens {
    pub underlay: Rgba,
    pub dark_ink: Rgba,
    pub light_ink: Rgba,
    pub min_layer_alpha: f32,
    pub max_layer_alpha: f32,
    pub text_tint: f32,
    pub text_opacity: f32,
    pub muted_opacity: f32,
    pub element_opacity: f32,
    pub essential_selected_hover: Rgba,
}

/// Default `lightChrome` tokens.
pub const LIGHT_CHROME: LightChromeTokens = LightChromeTokens {
    underlay: argb(0xFFFF_FFFF),
    dark_ink: argb(0xFF00_0000),
    light_ink: argb(0xFFFF_FFFF),
    min_layer_alpha: 0.2,
    max_layer_alpha: 0.88,
    text_tint: 0.12,
    text_opacity: 0.9,
    muted_opacity: 0.7,
    element_opacity: 0.08,
    essential_selected_hover: argb(0xCCFF_FFFF),
};

/// Window resize/reveal hover handles (`windowHandles`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowHandleTokens {
    pub thickness: Pixels,
    pub inset: Pixels,
    pub top_hit_height: Pixels,
    pub top_max_width: Pixels,
    pub light: Rgba,
    pub dark: Rgba,
}

/// Default `windowHandles` tokens.
pub const WINDOW_HANDLES: WindowHandleTokens = WindowHandleTokens {
    thickness: px(3.0),
    inset: px(14.0),
    top_hit_height: px(8.0),
    top_max_width: px(96.0),
    light: argb(0xA610_1010),
    dark: argb(0xB3FF_FFFF),
};

/// Caption button geometry and close-button colours (`caption`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaptionTokens {
    pub button_width: Pixels,
    pub glyph_size: Pixels,
    pub close_hover: Rgba,
    pub close_pressed: Rgba,
    pub close_glyph_hover: Rgba,
}

/// Default `caption` tokens.
pub const CAPTION: CaptionTokens = CaptionTokens {
    button_width: px(46.0),
    glyph_size: px(10.0),
    close_hover: argb(0xFFC4_2B1C),
    close_pressed: argb(0xE6C4_2B1C),
    close_glyph_hover: argb(0xFFFF_FFFF),
};

/// Compact reveal surfaces, borders, shadows, and thresholds (`compact`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompactTokens {
    pub sidebar_keep_hover_ms: f32,
    pub single_caption_keep_hover_ms: f32,
    pub caption_height: Pixels,
    pub toolbar_height: Pixels,
    pub top_reveal_trigger: Pixels,
    pub top_hover_leeway: Pixels,
    pub top_hover_leave_ms: f32,
    pub top_window_leave_ms: f32,
    pub top_slide_ms: f32,
    pub edge_distance: Pixels,
    pub edge_leeway: Pixels,
    pub outside_horizontal: Pixels,
    pub outside_vertical: Pixels,
    pub outside_fallback_ms: f32,
    pub sidebar_show_ms: f32,
    pub float_inset: Pixels,
    pub no_padding_float_inset: Pixels,
    pub radius: Pixels,
    pub border: Rgba,
    pub light_border: Rgba,
    pub border_width: Pixels,
    pub shadow_padding: Pixels,
    pub shadow_mask: Rgba,
    pub shadow_blur: Pixels,
    pub shadow_offset: Pixels,
    pub shadow_light: Rgba,
    pub shadow_dark: Rgba,
}

/// Default `compact` tokens.
pub const COMPACT: CompactTokens = CompactTokens {
    sidebar_keep_hover_ms: 150.0,
    single_caption_keep_hover_ms: 200.0,
    caption_height: px(34.0),
    toolbar_height: px(38.0),
    top_reveal_trigger: px(6.0),
    top_hover_leeway: px(8.0),
    top_hover_leave_ms: 150.0,
    top_window_leave_ms: 3000.0,
    top_slide_ms: 200.0,
    edge_distance: px(10.0),
    edge_leeway: px(7.0),
    outside_horizontal: px(200.0),
    outside_vertical: px(100.0),
    outside_fallback_ms: 1000.0,
    sidebar_show_ms: 250.0,
    float_inset: px(8.0),
    no_padding_float_inset: px(10.0),
    radius: px(6.0),
    border: argb(0x26FF_FFFF),
    light_border: argb(0x1210_1010),
    border_width: px(1.0),
    shadow_padding: px(12.0),
    shadow_mask: argb(0xFFFF_FFFF),
    shadow_blur: px(16.0),
    shadow_offset: px(3.0),
    shadow_light: argb(0x2900_0000),
    shadow_dark: argb(0x6600_0000),
};

/// Single-sidebar address bar and Essentials margins (`singleSidebar`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SingleSidebarTokens {
    pub address_outer_padding: Pixels,
    pub address_input_padding: Pixels,
    pub address_radius: Pixels,
    pub extension_text_reserve: Pixels,
    pub essentials_top: Pixels,
    pub essentials_bottom: Pixels,
}

/// Default `singleSidebar` tokens.
pub const SINGLE_SIDEBAR: SingleSidebarTokens = SingleSidebarTokens {
    address_outer_padding: px(1.0),
    address_input_padding: px(4.0),
    address_radius: px(6.0),
    extension_text_reserve: px(55.0),
    essentials_top: px(6.0),
    essentials_bottom: px(2.0),
};

/// Fallback Space symbol used by the narrow sidebar rail
/// (`sidebar.narrow_rail_space_glyph` in `design/tokens.json`).
pub const NARROW_RAIL_SPACE_GLYPH: &str = "\u{E915}";

/// Seamless toolbar ink and contrast targets (`seamlessToolbar`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeamlessToolbarTokens {
    pub light_ink: Rgba,
    pub dark_ink: Rgba,
    pub field_opacity: f32,
    pub min_overlay_opacity: f32,
    pub target_contrast: f32,
}

/// Default `seamlessToolbar` tokens.
pub const SEAMLESS_TOOLBAR: SeamlessToolbarTokens = SeamlessToolbarTokens {
    light_ink: argb(0xFFFF_FFFF),
    dark_ink: argb(0xFF00_0000),
    field_opacity: 0.08,
    min_overlay_opacity: 0.04,
    target_contrast: 4.5,
};

/// Window material tint mixing opacities (`windowMaterial`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowMaterialTokens {
    pub mica_opacity: f32,
    pub acrylic_opacity: f32,
    pub mica_alt_opacity: f32,
    pub color_mix: f32,
}

/// Default `windowMaterial` tokens.
pub const WINDOW_MATERIAL: WindowMaterialTokens = WindowMaterialTokens {
    mica_opacity: 0.18,
    acrylic_opacity: 0.25,
    mica_alt_opacity: 0.21,
    color_mix: 0.45,
};

/// Pinned-tab separator Clear All button tokens (`clearTabs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClearTabsTokens {
    pub font_size: Pixels,
    pub icon_size: Pixels,
    pub gap: Pixels,
    pub padding_start: Pixels,
    pub padding_end: Pixels,
    pub sidebar_hover_opacity: f32,
    pub fade_ms: f32,
}

/// Default `clearTabs` tokens.
pub const CLEAR_TABS: ClearTabsTokens = ClearTabsTokens {
    font_size: px(10.0),
    icon_size: px(10.0),
    gap: px(2.0),
    padding_start: px(8.0),
    padding_end: px(0.0),
    sidebar_hover_opacity: 0.5,
    fade_ms: 150.0,
};

/// Discarded/sleeping tab opacity (`sleepingTab`).
pub const SLEEPING_TAB_OPACITY: f32 = 0.5;

/// Extension action badge tokens (`actionBadge`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActionBadgeTokens {
    pub font_size: Pixels,
    pub min_width: Pixels,
    pub max_width: Pixels,
    pub padding_inline: Pixels,
    pub padding_bottom: Pixels,
    pub radius: Pixels,
    pub offset_top: Pixels,
    pub offset_end: Pixels,
    pub foreground: Rgba,
    pub background: Rgba,
}

/// Default `actionBadge` tokens.
pub const ACTION_BADGE: ActionBadgeTokens = ActionBadgeTokens {
    font_size: px(10.0),
    min_width: px(14.0),
    max_width: px(20.0),
    padding_inline: px(2.0),
    padding_bottom: px(1.0),
    radius: px(2.0),
    offset_top: px(-5.0),
    offset_end: px(-4.0),
    foreground: argb(0xFFFF_FFFF),
    background: argb(0xFFB9_1C1C),
};

/// Address bar navigation and zoom-chip controls (`addressControls`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AddressControlsTokens {
    pub zoom_chip_padding: Pixels,
    pub navigation_disabled_opacity: f32,
}

/// Default `addressControls` tokens.
pub const ADDRESS_CONTROLS: AddressControlsTokens = AddressControlsTokens {
    zoom_chip_padding: px(7.0),
    navigation_disabled_opacity: 0.45,
};

/// Inline toast notification tokens (`notification`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NotificationTokens {
    pub padding: Pixels,
    pub label_margin: Pixels,
    pub height: Pixels,
    pub radius: Pixels,
    pub font_size: Pixels,
    pub margin: Pixels,
    pub duration_ms: f32,
    pub fade_ms: f32,
    pub contrast_border: Pixels,
    pub share_width: Pixels,
}

/// Default `notification` tokens.
pub const NOTIFICATION: NotificationTokens = NotificationTokens {
    padding: px(6.0),
    label_margin: px(4.0),
    height: px(42.0),
    radius: px(14.0),
    font_size: px(14.0),
    margin: px(6.0),
    duration_ms: 2000.0,
    fade_ms: 200.0,
    contrast_border: px(1.0),
    share_width: px(84.0),
};

/// Inline tab rename field geometry (`tabRename`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabRenameTokens {
    pub width: Pixels,
    pub inline_padding: Pixels,
}

/// Default `tabRename` tokens.
pub const TAB_RENAME: TabRenameTokens = TabRenameTokens {
    width: px(260.0),
    inline_padding: px(0.0),
};

/// Icon pack crossfade swap tokens (`iconPacks`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IconPacksTokens {
    pub swap_ms: f32,
    pub swap_scale: f32,
    pub accent_contrast: f32,
    pub tab_close_size: Pixels,
}

/// Default `iconPacks` tokens.
pub const ICON_PACKS: IconPacksTokens = IconPacksTokens {
    swap_ms: 180.0,
    swap_scale: 0.6,
    accent_contrast: 3.0,
    tab_close_size: px(12.0),
};
