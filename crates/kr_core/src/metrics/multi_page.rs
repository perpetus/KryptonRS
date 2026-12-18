//! Color and contrast values used by the shared split and Glance rules.

use crate::core::color::Color;

pub(crate) const OUTLINE_LIGHT_DARKEN: f32 = 0.2;
pub(crate) const BUTTON_LIGHT: Color = Color(0xFF18_1818);
pub(crate) const BUTTON_DARK: Color = Color(0xFFE7_E7E7);
pub(crate) const HOVER_LIGHT: Color = Color(0xFF29_2929);
pub(crate) const HOVER_DARK: Color = Color(0xFFCC_CCCC);
pub(crate) const CARD_SHADOW: Color = Color(0x2900_0000);
pub(crate) const BUTTON_PRIMARY_MIX: f32 = 0.04;
pub(crate) const SHADOW_ALPHA: f32 = 0.24;
pub(crate) const BUTTON_SHADOW_ALPHA: f32 = 0.07;
