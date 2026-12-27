//! The values of each look other than Krypton's own.
//!
//! Sizes that the layout maths also uses are in `kr_core::metrics::look`; the
//! shell copies them into the theme's [`Spacing`](super::chrome::Spacing).

pub mod gnome;
pub mod macos;
pub mod plasma;

use gpui::{Rgba, px};

use super::menus::MenuDensityMetrics;

const CLEAR: Rgba = Rgba {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0.0,
};

/// A menu row of `height` for text of `font` DIPs, laid out like Krypton's.
const fn menu_row(height: f32, inline: f32, font: f32, icon: f32, gap: f32) -> MenuDensityMetrics {
    MenuDensityMetrics {
        row_min_height: px(height),
        row_padding_inline: px(inline),
        row_padding_top: px(3.0),
        row_padding_bottom: px(3.0),
        row_margin_inline: px(0.0),
        row_margin_block: px(0.0),
        font_size: px(font),
        icon_size: px(icon),
        icon_gap: px(gap),
        separator_padding_inline: px(0.0),
        separator_padding_block: px(6.0),
    }
}
