//! The address field's search engine button and its menu of icons.

use gpui::{Pixels, px};

/// Sizes of the button and of the menu it opens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EngineMenuTokens {
    /// How far the button's highlight reaches around the icon.
    pub button_inset: Pixels,
    pub chevron_size: Pixels,
    pub chevron_gap: Pixels,
    pub chevron_opacity: f32,
    /// Between the button and the menu.
    pub menu_gap: Pixels,
    pub cell_size: Pixels,
    pub cell_gap: Pixels,
    pub icon_size: Pixels,
    /// Rows of a column before the next one starts.
    pub rows: usize,
    /// The outline of the current engine.
    pub mark_width: Pixels,
    /// The letter of an engine without an icon, as a share of the icon.
    pub letter_scale: f32,
    pub letter_radius: Pixels,
}

/// Default sizes.
pub const ENGINE_MENU: EngineMenuTokens = EngineMenuTokens {
    button_inset: px(5.0),
    chevron_size: px(8.0),
    chevron_gap: px(1.0),
    chevron_opacity: 0.7,
    menu_gap: px(6.0),
    cell_size: px(36.0),
    cell_gap: px(2.0),
    icon_size: px(20.0),
    rows: 8,
    mark_width: px(1.5),
    letter_scale: 0.6,
    letter_radius: px(4.0),
};
