//! The menu behind the model button: providers, models, reasoning levels and
//! what chats may do.

use gpui::{Pixels, px};

/// Sizes of the menu's columns and rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelPickerTokens {
    /// Between the button and the menu.
    pub menu_gap: Pixels,
    pub providers_width: Pixels,
    pub provider_size: Pixels,
    pub provider_tile: Pixels,
    pub provider_gap: Pixels,
    /// The bar that marks the chosen provider.
    pub mark_width: Pixels,
    pub mark_height: Pixels,
    pub models_width: Pixels,
    pub efforts_width: Pixels,
    /// The search field and the heading beside it.
    pub heading_height: Pixels,
    pub column_padding: Pixels,
    pub row_height: Pixels,
    pub row_padding: Pixels,
    pub row_gap: Pixels,
    pub model_tile: Pixels,
    pub icon_size: Pixels,
    pub check_size: Pixels,
    /// The chip with a model's shortcut.
    pub key_padding: Pixels,
    pub key_radius: Pixels,
    /// Rows that show before a list scrolls.
    pub minimum_rows: usize,
    pub maximum_rows: usize,
    pub footer_height: Pixels,
    pub levels_width: Pixels,
    pub level_height: Pixels,
    pub levels_padding: Pixels,
    /// How visible a provider is that the shown chat can't use.
    pub unavailable_opacity: f32,
}

/// Default sizes.
pub const MODEL_PICKER: ModelPickerTokens = ModelPickerTokens {
    menu_gap: px(6.0),
    providers_width: px(44.0),
    provider_size: px(34.0),
    provider_tile: px(22.0),
    provider_gap: px(4.0),
    mark_width: px(3.0),
    mark_height: px(20.0),
    models_width: px(340.0),
    efforts_width: px(200.0),
    heading_height: px(40.0),
    column_padding: px(8.0),
    row_height: px(36.0),
    row_padding: px(10.0),
    row_gap: px(8.0),
    model_tile: px(18.0),
    icon_size: px(16.0),
    check_size: px(14.0),
    key_padding: px(6.0),
    key_radius: px(5.0),
    minimum_rows: 5,
    maximum_rows: 8,
    footer_height: px(44.0),
    levels_width: px(300.0),
    level_height: px(50.0),
    levels_padding: px(4.0),
    unavailable_opacity: 0.45,
};

/// The logo, or the square with letters, that stands for a provider.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProviderTileTokens {
    pub corner: f32,
    pub letters: f32,
    pub logo: f32,
    /// Backgrounds, as `0xRRGGBB`. White letters are easy to read on each.
    pub colors: [u32; 7],
}

/// The tile before a provider's name in Settings.
pub const PROVIDER_ROW_TILE: Pixels = px(24.0);

/// Shares of the tile's size, and its colors.
pub const PROVIDER_TILE: ProviderTileTokens = ProviderTileTokens {
    corner: 0.28,
    letters: 0.5,
    logo: 0.86,
    colors: [
        0x3B_5FC9, 0x1F_7A5C, 0x7A_4FBF, 0xA8_4B2A, 0x1E_7391, 0xA8_3F6B, 0x5E_6472,
    ],
};
