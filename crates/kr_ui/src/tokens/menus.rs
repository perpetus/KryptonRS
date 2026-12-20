//! App menu, context menu, menu density, site-info, site-data, and translation
//! panel tokens from `design/tokens.json` and `design/tokens/context-menu.json`.

use gpui::{Pixels, Rgba, px};

use crate::color::argb;

/// Shared menu container geometry (`menu`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuTokens {
    pub border_width: Pixels,
    pub radius: Pixels,
    pub padding: Pixels,
}

/// Default `menu` tokens.
pub const MENU: MenuTokens = MenuTokens {
    border_width: px(1.0),
    radius: px(8.0),
    padding: px(4.0),
};

/// Menu text line height as a multiple of the font size. It matches the
/// natural line spacing of the interface font in XAML menus, about 1.33 em.
/// Popup sizing assumes this value, so menu roots must set it; GPUI's default
/// of about 1.618 em makes rows taller than their measured size.
pub const MENU_LINE_HEIGHT: f32 = 1.35;

/// Horizontal overlap in DIPs between a parent menu flyout and its cascading
/// submenu (`CascadingMenuHelper::m_subMenuOverlapPixels`, `CascadingMenuHelper.h:121`).
pub const SUBMENU_OVERLAP_DIP: Pixels = px(4.0);

/// Default hover delay in milliseconds before opening or closing a cascading
/// submenu (`DefaultMenuShowDelay`, `MenuFlyout_Partial.h:13`,
/// `CascadingMenuHelper.cpp:95, 439, 508`).
pub const SUBMENU_SHOW_DELAY_MS: u64 = 400;

/// Menu surface colours (`menuLight` / `menuDark`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuPalette {
    pub background: Rgba,
    pub border: Rgba,
    /// Flyout separators (`MenuFlyoutSeparatorBackground`, WinUI's
    /// `DividerStrokeColorDefault`).
    pub separator: Rgba,
}

impl MenuPalette {
    /// Light-mode menu palette.
    pub const LIGHT: Self = Self {
        background: argb(0xFFF4_F4F4),
        border: argb(0x1A00_0000),
        separator: argb(0x0F00_0000),
    };

    /// Dark-mode menu palette.
    pub const DARK: Self = Self {
        background: argb(0xFF1F_1F1F),
        border: argb(0x26FF_FFFF),
        separator: argb(0x15FF_FFFF),
    };
}

/// Context-menu density profiles (`design/tokens/context-menu.json`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuDensity {
    Minimal,
    #[default]
    Compact,
    Normal,
}

/// Per-density menu row metrics (`design/tokens/context-menu.json`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuDensityMetrics {
    pub row_min_height: Pixels,
    pub row_padding_inline: Pixels,
    pub row_padding_top: Pixels,
    pub row_padding_bottom: Pixels,
    pub row_margin_inline: Pixels,
    pub row_margin_block: Pixels,
    pub font_size: Pixels,
    pub icon_size: Pixels,
    pub icon_gap: Pixels,
    pub separator_padding_inline: Pixels,
    pub separator_padding_block: Pixels,
}

impl MenuDensityMetrics {
    /// Height of the row itself. The reserved icon and trailing mark share
    /// the text's line box, so the tallest of them controls the row.
    #[must_use]
    pub fn row_height(&self, font_size: Pixels) -> Pixels {
        let content = (font_size * MENU_LINE_HEIGHT).round().max(self.icon_size);
        (content + self.row_padding_top + self.row_padding_bottom).max(self.row_min_height)
    }
}

impl MenuDensity {
    /// Returns the token metrics for this density level.
    #[must_use]
    pub const fn metrics(self) -> MenuDensityMetrics {
        match self {
            Self::Minimal => MenuDensityMetrics {
                row_min_height: px(24.0),
                row_padding_inline: px(10.0),
                row_padding_top: px(4.0),
                row_padding_bottom: px(4.0),
                row_margin_inline: px(0.0),
                row_margin_block: px(0.0),
                font_size: px(12.0),
                icon_size: px(14.0),
                icon_gap: px(7.0),
                separator_padding_inline: px(8.0),
                separator_padding_block: px(3.0),
            },
            Self::Compact => MenuDensityMetrics {
                row_min_height: px(24.0),
                row_padding_inline: px(12.0),
                row_padding_top: px(6.0),
                row_padding_bottom: px(6.0),
                row_margin_inline: px(0.0),
                row_margin_block: px(0.0),
                font_size: px(12.0),
                icon_size: px(16.0),
                icon_gap: px(8.0),
                separator_padding_inline: px(8.0),
                separator_padding_block: px(4.0),
            },
            Self::Normal => MenuDensityMetrics {
                row_min_height: px(32.0),
                row_padding_inline: px(13.0),
                row_padding_top: px(8.0),
                row_padding_bottom: px(9.0),
                row_margin_inline: px(4.0),
                row_margin_block: px(2.0),
                font_size: px(14.0),
                icon_size: px(18.0),
                icon_gap: px(8.0),
                separator_padding_inline: px(8.0),
                separator_padding_block: px(5.0),
            },
        }
    }
}

/// App menu geometry and shortcut typography (`appMenu`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AppMenuTokens {
    pub app_frame_padding: Pixels,
    pub app_row_min_height: Pixels,
    pub zoom_glyph: &'static str,
    pub zoom_reset_padding_inline: Pixels,
    pub zoom_fullscreen_gap: Pixels,
    pub row_padding_inline: Pixels,
    pub row_padding_block: Pixels,
    pub row_margin_inline: Pixels,
    pub row_margin_block: Pixels,
    pub row_radius: Pixels,
    pub icon_size: Pixels,
    pub icon_gap: Pixels,
    pub separator_width: Pixels,
    pub separator_margin_block: Pixels,
    pub separator_margin_inline: Pixels,
    pub control_padding_block: Pixels,
    pub control_padding_inline: Pixels,
    pub accelerator_opacity: f32,
    pub shortcut_family: &'static str,
    pub shortcut_size: Pixels,
    pub shortcut_stack_gap: Pixels,
    pub disabled_opacity: f32,
}

/// Default `appMenu` tokens.
pub const APP_MENU: AppMenuTokens = AppMenuTokens {
    app_frame_padding: px(0.0),
    app_row_min_height: px(32.0),
    zoom_glyph: "\u{E8A3}",
    zoom_reset_padding_inline: px(4.0),
    zoom_fullscreen_gap: px(9.0),
    row_padding_inline: px(14.0),
    row_padding_block: px(8.0),
    row_margin_inline: px(4.0),
    row_margin_block: px(2.0),
    row_radius: px(5.0),
    icon_size: px(16.0),
    icon_gap: px(14.0),
    separator_width: px(1.0),
    separator_margin_block: px(2.0),
    separator_margin_inline: px(1.0),
    control_padding_block: px(8.0),
    control_padding_inline: px(9.0),
    accelerator_opacity: 0.7,
    shortcut_family: "Segoe UI Symbol",
    shortcut_size: px(14.0),
    shortcut_stack_gap: px(3.0),
    disabled_opacity: 0.45,
};

/// Context menu page command row and shortcut spacing (`contextMenu`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContextMenuTokens {
    pub command_cell_min_width: Pixels,
    pub command_cell_min_height: Pixels,
    pub command_cell_padding_inline: Pixels,
    pub command_cell_padding_block: Pixels,
    pub command_icon_gap: Pixels,
    pub command_divider_height: Pixels,
    pub command_divider_width: Pixels,
    pub command_max_width: Pixels,
    pub command_font_size: Pixels,
    pub command_icon_size: Pixels,
    pub command_inset_inline: Pixels,
    pub command_inset_block: Pixels,
    pub submenu_arrow_gap: Pixels,
    pub shortcut_leading_gap: Pixels,
    pub shortcut_trailing_gap: Pixels,
}

/// Default `contextMenu` tokens.
pub const CONTEXT_MENU: ContextMenuTokens = ContextMenuTokens {
    command_cell_min_width: px(62.0),
    command_cell_min_height: px(48.0),
    command_cell_padding_inline: px(5.0),
    command_cell_padding_block: px(4.0),
    command_icon_gap: px(3.0),
    command_divider_height: px(22.0),
    command_divider_width: px(1.0),
    command_max_width: px(440.0),
    command_font_size: px(12.0),
    command_icon_size: px(16.0),
    command_inset_inline: px(8.0),
    command_inset_block: px(4.0),
    submenu_arrow_gap: px(12.0),
    shortcut_leading_gap: px(9.0),
    shortcut_trailing_gap: px(4.0),
};

/// Site information popup minimum width (`siteInfoMenu`).
pub const SITE_INFO_MENU_WIDTH: Pixels = px(320.0);

/// Site data / page action panel geometry (`siteDataMenu`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SiteDataMenuTokens {
    pub columns: usize,
    pub tile_width: Pixels,
    pub tile_height: Pixels,
    pub gap: Pixels,
    pub section_gap: Pixels,
    pub section_padding: Pixels,
    pub radius: Pixels,
    pub panel_radius: Pixels,
    pub border_width: Pixels,
    pub icon_size: Pixels,
    pub status_icon_size: Pixels,
    pub badge_size: Pixels,
    pub badge_font_size: Pixels,
    pub badge_foreground: Rgba,
    pub badge_background: Rgba,
    pub panel_width: Pixels,
}

/// Default `siteDataMenu` tokens.
pub const SITE_DATA_MENU: SiteDataMenuTokens = SiteDataMenuTokens {
    columns: 4,
    tile_width: px(48.0),
    tile_height: px(32.0),
    gap: px(8.0),
    section_gap: px(16.0),
    section_padding: px(4.0),
    radius: px(6.0),
    panel_radius: px(8.0),
    border_width: px(0.0),
    icon_size: px(18.0),
    status_icon_size: px(32.0),
    badge_size: px(12.0),
    badge_font_size: px(9.0),
    badge_foreground: argb(0xFFFF_FFFF),
    badge_background: argb(0xFFB9_1C1C),
    panel_width: px(234.0),
};

/// Translation panel spacing and callout geometry (`translation`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TranslationTokens {
    pub glyph: &'static str,
    pub panel_width: Pixels,
    pub chip_gap: Pixels,
    pub chip_height: Pixels,
    pub chip_min_width: Pixels,
    pub chip_padding: Pixels,
    pub caption_gap_before: Pixels,
    pub caption_gap_after: Pixels,
    pub callout_gap: Pixels,
    pub callout_padding: Pixels,
    pub callout_radius: Pixels,
    pub border_width: Pixels,
    pub callout_icon_gap: Pixels,
    pub callout_detail_gap: Pixels,
    pub button_padding_inline: Pixels,
}

/// Default `translation` tokens.
pub const TRANSLATION: TranslationTokens = TranslationTokens {
    glyph: "\u{F2B7}",
    panel_width: px(376.0),
    chip_gap: px(4.0),
    chip_height: px(20.0),
    chip_min_width: px(20.0),
    chip_padding: px(4.0),
    caption_gap_before: px(8.0),
    caption_gap_after: px(6.0),
    callout_gap: px(8.0),
    callout_padding: px(12.0),
    callout_radius: px(4.0),
    border_width: px(1.0),
    callout_icon_gap: px(5.0),
    callout_detail_gap: px(8.0),
    button_padding_inline: px(16.0),
};
