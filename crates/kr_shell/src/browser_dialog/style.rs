//! The interface's dialog look, for the dialogs the browser still draws.

use gpui::Rgba;
use kr_core::model::dialog_style::DialogStyle;
use kr_ui::{
    Appearance, ControlPaint, Theme,
    color::{layer_over, opaque},
    tokens::boost_editor::text_box,
};

use crate::chrome::{backdrop::rgba_to_core_color, content_dialog::DialogLook};

pub(crate) fn dialog_style(theme: &Theme) -> DialogStyle {
    let look = DialogLook::new(theme);
    let dark = theme.appearance == Appearance::Dark;
    let background = opaque(theme.palette.overlay);
    // The browser's dialogs are opaque, so each layer is laid over its own.
    let over = |color: Rgba| layer_over(background, color);
    let paint = theme.button_paint_or(ControlPaint::krypton(
        theme.palette.pill,
        theme.palette.pill,
        theme.palette.overlay_border,
    ));
    let (field, field_border) = if dark {
        (text_box::FILL_DARK, text_box::STROKE_DARK)
    } else {
        (text_box::FILL_LIGHT, text_box::STROKE_LIGHT)
    };
    let button = over(paint.rest);
    let (accent, accent_text) = theme.accent_fill(theme.accent, theme.palette.overlay);
    let color = rgba_to_core_color;
    DialogStyle {
        dark,
        background: color(background),
        text: color(over(theme.palette.text)),
        secondary_text: color(over(theme.palette.text_muted)),
        border: color(over(look.stroke())),
        separator: color(over(look.rule())),
        button: color(button),
        button_hover: color(over(paint.hover)),
        button_border: color(layer_over(button, paint.border)),
        field: color(over(field)),
        field_border: color(over(field_border)),
        accent: color(opaque(accent)),
        accent_text: color(opaque(accent_text)),
        link: color(over(if theme.system.high_contrast {
            theme.palette.text
        } else {
            theme.accent
        })),
        dialog_radius: theme
            .corner(|corners| corners.dialog, theme.radii.overlay_resource)
            .into(),
        button_radius: theme
            .corner(|corners| corners.button, theme.radii.button)
            .into(),
    }
}
