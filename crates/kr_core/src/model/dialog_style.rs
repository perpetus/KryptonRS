//! How the interface draws its dialogs, for the ones the browser draws itself.

use crate::core::color::Color;

/// Opaque colours, and corners in DIPs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialogStyle {
    pub dark: bool,
    pub background: Color,
    pub text: Color,
    pub secondary_text: Color,
    pub border: Color,
    pub separator: Color,
    pub button: Color,
    pub button_hover: Color,
    pub button_border: Color,
    pub field: Color,
    pub field_border: Color,
    /// Prominent buttons, ticked boxes and focus rings.
    pub accent: Color,
    pub accent_text: Color,
    pub link: Color,
    pub dialog_radius: f32,
    pub button_radius: f32,
}
