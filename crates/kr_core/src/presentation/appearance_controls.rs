//! Appearance control adjustments shared by layout and settings.

use crate::core::result::{Error, ErrorCode, Result};
use crate::metrics::appearance_controls as tokens;
use crate::model::{
    appearance::{AppearanceEdit, AppearancePrefs, WindowMaterialKind},
    appearance_controls::{
        AnimationSpeed, CornerStyle, MAXIMUM_CHROME_OPACITY, MAXIMUM_INTERFACE_FONT,
        MINIMUM_CHROME_OPACITY, MINIMUM_INTERFACE_FONT, RowHeight, clamp_appearance_value,
    },
};

/// Scale the control's normal radius by the selected corner style.
#[must_use]
pub const fn resolve_radius(radius: f32, style: CornerStyle) -> f32 {
    match style {
        CornerStyle::Square => radius * tokens::SQUARE_RADIUS_SCALE,
        CornerStyle::Subtle => radius * tokens::SUBTLE_RADIUS_SCALE,
        CornerStyle::Round => radius * tokens::ROUND_RADIUS_SCALE,
        CornerStyle::Rounded => radius,
    }
}

/// Adjust the regular row height by the density offset in DIPs.
#[must_use]
pub const fn resolve_row_height(height: f32, style: RowHeight) -> f32 {
    match style {
        RowHeight::Compact => height + tokens::COMPACT_ROW_DELTA,
        RowHeight::Spacious => height + tokens::SPACIOUS_ROW_DELTA,
        RowHeight::Regular => height,
    }
}

/// Resolve the multiplier on a transition's regular duration.
#[must_use]
pub const fn resolve_motion_scale(speed: AnimationSpeed) -> f32 {
    match speed {
        AnimationSpeed::Quick => tokens::QUICK_MOTION_SCALE,
        AnimationSpeed::Slow => tokens::SLOW_MOTION_SCALE,
        AnimationSpeed::Standard => 1.0,
    }
}

/// Default opacity displayed by the Acrylic control.
#[must_use]
pub const fn default_chrome_opacity() -> u32 {
    tokens::DEFAULT_OPACITY_PERCENT
}

/// Apply the settings customization edits allowed by the current window.
pub fn edit_appearance_controls(
    mut prefs: AppearancePrefs,
    edit: AppearanceEdit,
) -> Result<AppearancePrefs> {
    let controls = &mut prefs.customization;
    if !controls.available {
        return Err(Error::new(
            ErrorCode::Unsupported,
            "Appearance customization is unavailable",
        ));
    }
    match edit {
        AppearanceEdit::CornerStyle(value) => controls.corners = value,
        AppearanceEdit::RowHeight(value) => controls.rows = value,
        AppearanceEdit::ReduceMotion(value) => controls.reduce_motion = value,
        AppearanceEdit::AnimationSpeed(value) => controls.animation_speed = value,
        AppearanceEdit::InterfaceFontSize(value) => {
            controls.font_size =
                clamp_appearance_value(value, MINIMUM_INTERFACE_FONT, MAXIMUM_INTERFACE_FONT);
        }
        AppearanceEdit::ChromeOpacity(value)
            if prefs.window_material == WindowMaterialKind::Acrylic =>
        {
            controls.opacity =
                clamp_appearance_value(value, MINIMUM_CHROME_OPACITY, MAXIMUM_CHROME_OPACITY);
        }
        AppearanceEdit::ColorScheme(_)
        | AppearanceEdit::MenuMaterial(_)
        | AppearanceEdit::HoverImages(_)
        | AppearanceEdit::HoverMemory(_)
        | AppearanceEdit::IconPack(_)
        | AppearanceEdit::GlassMode(_)
        | AppearanceEdit::SearchBarBehavior(_)
        | AppearanceEdit::SearchBarMenuBackdrop(_)
        | AppearanceEdit::ShowAddressGlow(_)
        | AppearanceEdit::NewTabBehavior(_)
        | AppearanceEdit::SwitcherAwakeOnly(_)
        | AppearanceEdit::GraySleepingTabs(_)
        | AppearanceEdit::ShowShadows(_)
        | AppearanceEdit::WindowMaterial(_)
        | AppearanceEdit::BrowserIcon(_)
        | AppearanceEdit::ShortcutSymbols(_)
        | AppearanceEdit::TwoToneIcons(_)
        | AppearanceEdit::WindowsAccent(_)
        | AppearanceEdit::MenuDensity(_)
        | AppearanceEdit::ShowDefaultContainerMarkers(_)
        | AppearanceEdit::ChromeOpacity(_) => {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Invalid appearance customization",
            ));
        }
    }
    Ok(prefs)
}
