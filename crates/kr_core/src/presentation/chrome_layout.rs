//! Address and toolbar control placement and seamless toolbar contrast.

use crate::core::{
    color::{Color, mix},
    contrast::{contrast, relative_luminance},
};
use crate::layout::shell_layout::ShellLayout;
use crate::metrics::{seamless_toolbar as seamless, sidebar, toolbar};
use crate::model::actions::ActionKind;
use crate::model::layout::ToolbarLayout;

/// In single-toolbar mode, the sidebar carries the browser address controls.
#[must_use]
pub const fn address_chrome_visible(layout: &ShellLayout) -> bool {
    match layout.toolbar_layout {
        ToolbarLayout::Single => layout.sidebar_visible,
        ToolbarLayout::Multiple | ToolbarLayout::Collapsed => layout.toolbar_visible,
    }
}

/// Text and overlay colors for a toolbar joined to the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeamlessToolbarPalette {
    pub dark: bool,
    pub ink: Color,
    pub field: Color,
    pub hover: Color,
    pub pressed: Color,
}

/// Choose the more legible ink and preserve contrast on both the toolbar and field.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Preserve the source conversion of rounded alpha and the whole number of controls that fit"
)]
pub fn page_toolbar_palette(page: Color) -> SeamlessToolbarPalette {
    let page_light = relative_luminance(page);
    let light = seamless::LIGHT_INK;
    let dark = seamless::DARK_INK;
    let light_ink = relative_luminance(light);
    let dark_ink = relative_luminance(dark);
    let dark_bar = contrast(page_light, light_ink) >= contrast(page_light, dark_ink);
    let (ink, ink_light, opposite) = if dark_bar {
        (light, light_ink, dark)
    } else {
        (dark, dark_ink, light)
    };

    // Use the largest token alpha that keeps the ink above the contrast target.
    let safe_overlay = |overlay: Color, base: Color| {
        let mut low = 0;
        let mut high = u16::from(overlay.a());
        let opaque = overlay.with_alpha(255);
        while low < high {
            let mid = (low + high).div_ceil(2);
            let result = mix(base, opaque, f32::from(mid) / 255.0);
            if contrast(relative_luminance(result), ink_light) >= seamless::TARGET_CONTRAST {
                low = mid;
            } else {
                high = mid - 1;
            }
        }
        overlay.with_alpha(low as u8)
    };

    let opacity = |value: f32| (value * 255.0).round() as u8;
    let minimum = opacity(seamless::MIN_OVERLAY_OPACITY);
    let field_fill = ink.with_alpha(minimum.max(opacity(seamless::FIELD_OPACITY)));
    let (hover_fill, pressed_fill) = seamless::button_fills(dark_bar);
    let field = safe_overlay(field_fill, page);
    // An action can sit on the tinted field or directly on the toolbar.
    let field_base = mix(page, ink, f32::from(field.a()) / 255.0);
    let state = |fill| safe_overlay(safe_overlay(fill, page), field_base);
    let hover = state(hover_fill);
    let pressed = state(pressed_fill);
    if field.a().min(hover.a()).min(pressed.a()) >= minimum {
        return SeamlessToolbarPalette {
            dark: dark_bar,
            ink,
            field,
            hover,
            pressed,
        };
    }

    // Near the polarity crossover, the opposite tone increases contrast and
    // keeps the field and both states visible.
    let visible = |fill: Color| opposite.with_alpha(minimum.max(fill.a()));
    SeamlessToolbarPalette {
        dark: dark_bar,
        ink,
        field: visible(field_fill),
        hover: visible(hover_fill),
        pressed: visible(pressed_fill),
    }
}

/// Room to keep for the address field before assigning extension slots.
#[must_use]
pub const fn toolbar_address_reserve() -> f32 {
    2.0 * (toolbar::BUTTON_SIZE + toolbar::FIELD_PADDING + toolbar::URLBAR_MARGIN)
}

const BUTTON_EXTENT: f32 = toolbar::BUTTON_SIZE + 2.0 * toolbar::BUTTON_MARGIN;

/// Number of actual extension actions that fit beside the fixed toolbar controls.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Preserve the source conversion of rounded alpha and the whole number of controls that fit"
)]
pub const fn toolbar_extension_capacity(
    toolbar_width: f32,
    fixed_controls: f32,
    action_count: usize,
) -> usize {
    if !toolbar_width.is_finite() || !fixed_controls.is_finite() || BUTTON_EXTENT <= 0.0 {
        return 0;
    }
    ((toolbar_width - fixed_controls - toolbar_address_reserve()) / BUTTON_EXTENT)
        .clamp(0.0, action_count as f32) as usize
}

/// Reserve a target for the input and one for site information. Other
/// actions overflow into the site-data menu.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Preserve the source conversion of rounded alpha and the whole number of controls that fit"
)]
pub const fn address_action_capacity(field_width: f32, single_sidebar: bool) -> usize {
    if !field_width.is_finite() || BUTTON_EXTENT <= 0.0 {
        return 0;
    }
    let (padding, reserved_text) = if single_sidebar {
        (
            sidebar::ADDRESS_OUTER_PADDING,
            sidebar::EXTENSION_TEXT_RESERVE,
        )
    } else {
        (toolbar::FIELD_PADDING, BUTTON_EXTENT)
    };
    let available = field_width - 2.0 * padding - BUTTON_EXTENT - reserved_text;
    (available / BUTTON_EXTENT) as usize
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActionPriority {
    SiteTools,
    Translate,
    ZoomReset,
    SiteSetting,
    Page,
    Other,
    Hidden,
}

fn priority(kind: ActionKind, single_sidebar: bool) -> ActionPriority {
    match kind {
        ActionKind::SiteTools => ActionPriority::SiteTools,
        ActionKind::Translate => ActionPriority::Translate,
        ActionKind::ZoomReset if single_sidebar => ActionPriority::Hidden,
        ActionKind::ZoomReset => ActionPriority::ZoomReset,
        ActionKind::CopyLink | ActionKind::SiteSetting => ActionPriority::SiteSetting,
        ActionKind::Page => ActionPriority::Page,
        ActionKind::Extension
        | ActionKind::Pinned
        | ActionKind::Toolbar
        | ActionKind::Dictation => ActionPriority::Other,
    }
}

/// Mark address actions in priority order, preserving their original order
/// within each priority. The caller supplies reusable output storage.
pub fn place_address_actions(
    kinds: &[ActionKind],
    capacity: usize,
    visible: &mut [bool],
    single_sidebar: bool,
) {
    visible.fill(false);
    let mandatory = kinds
        .iter()
        .filter(|&&kind| {
            matches!(
                kind,
                ActionKind::SiteTools | ActionKind::CopyLink | ActionKind::Translate
            )
        })
        .count();
    let mut remaining = capacity.max(mandatory);
    for rank in [
        ActionPriority::SiteTools,
        ActionPriority::Translate,
        ActionPriority::ZoomReset,
        ActionPriority::SiteSetting,
        ActionPriority::Page,
        ActionPriority::Other,
    ] {
        if remaining == 0 {
            return;
        }
        for (&kind, slot) in kinds.iter().zip(visible.iter_mut()) {
            if priority(kind, single_sidebar) == rank {
                *slot = true;
                remaining -= 1;
                if remaining == 0 {
                    return;
                }
            }
        }
    }
}
