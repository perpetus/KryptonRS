//! The frames and states that Settings buttons and fields share.

use gpui::{StatefulInteractiveElement, Styled, px};
use kr_ui::tokens::settings::SETTINGS;

use super::style::SettingsStyle;

/// The space inside a field, beside its text.
const FIELD_PADDING: f32 = 8.0;

/// Shapes and fills of buttons and fields.
pub(crate) trait SettingsControlFrame: Styled + Sized {
    /// A button's size and corners, without a fill.
    fn settings_button_shape(self, style: &SettingsStyle) -> Self {
        let controls = &style.controls;
        self.min_h(controls.button_min_height)
            .px(controls.button_padding_inline)
            .py(SETTINGS.button_padding_block)
            .rounded(controls.button_radius)
    }

    /// A button with its fill and outline.
    fn settings_button(self, style: &SettingsStyle) -> Self {
        self.settings_button_shape(style)
            .border(SETTINGS.border_width)
            .border_color(style.controls.button_border)
            .bg(style.controls.button_fill)
    }

    /// The frame around a text field.
    fn settings_field(self, style: &SettingsStyle) -> Self {
        let controls = &style.controls;
        self.min_h(controls.button_min_height)
            .px(px(FIELD_PADDING))
            .rounded(controls.field_radius)
            .border(SETTINGS.border_width)
            .border_color(controls.field_border)
            .bg(controls.field_fill)
    }
}

impl<E: Styled> SettingsControlFrame for E {}

/// How buttons answer the pointer.
pub(crate) trait SettingsControlStates: StatefulInteractiveElement + Styled {
    /// The hover and press states of [`SettingsControlFrame::settings_button`].
    /// A look without a fill of its own for a press fades to `pressed_opacity`.
    fn settings_button_states(self, style: &SettingsStyle, pressed_opacity: f32) -> Self {
        let controls = &style.controls;
        self.hover(|button| {
            let button = button.bg(controls.button_hover);
            if controls.button_accent_hover {
                button.border_color(style.accent)
            } else {
                button
            }
        })
        .active(|button| match controls.button_pressed {
            Some(pressed) => button.bg(pressed),
            None => button.opacity(pressed_opacity),
        })
    }
}

impl<E: StatefulInteractiveElement + Styled> SettingsControlStates for E {}
