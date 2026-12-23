//! The workspace theme editor's colours, shared with setup's colour step.

use gpui::Rgba;
use kr_ui::{Appearance, Theme, tokens::theme_editor::EditorPalette};

/// WinUI's `ControlFillColorDisabled`, which a disabled button shows because
/// the native editor leaves `ButtonBackgroundDisabled` at its default.
const DISABLED_LIGHT: u32 = 0x4DF9_F9F9;
const DISABLED_DARK: u32 = 0x0BFF_FFFF;

/// The fill of a disabled editor button.
#[must_use]
pub(crate) fn disabled_button_fill(appearance: Appearance) -> Rgba {
    gpui::rgba(match appearance {
        Appearance::Dark => DISABLED_DARK,
        Appearance::Light => DISABLED_LIGHT,
    })
}

/// Editor colours; high contrast uses the system colours the native editor
/// falls back to.
#[must_use]
pub(crate) fn editor_colors(theme: &Theme) -> EditorPalette {
    let base = if theme.appearance == Appearance::Dark {
        EditorPalette::DARK
    } else {
        EditorPalette::LIGHT
    };
    if !theme.system.high_contrast {
        return base;
    }
    let foreground = theme.system.foreground.unwrap_or(theme.palette.text);
    let field = theme.system.background.unwrap_or(theme.palette.overlay);
    let selected = theme.system.accent.unwrap_or(theme.palette.selection);
    EditorPalette {
        opacity_track: field,
        board: field,
        dots: foreground,
        foreground,
        hover: selected,
        selection: selected,
        dial_dots: foreground,
        dial_handler: foreground,
        wave: foreground,
        wave_muted: foreground,
        thumb: foreground,
        point_border: foreground,
        ..base
    }
}
