//! Placement of the onboarding card, color field and landing target.

use crate::core::geometry::{Point, Rect};
use crate::layout::{
    search_box_layout::compute_search_box_bounds,
    shell_layout::{ShellLayout, ShellLayoutInput, compute_layout},
};
use crate::metrics::{onboarding as tokens, search_box, typography};
use crate::model::{
    layout::LayoutPrefs,
    look::ResolvedLook,
    onboarding::OnboardingStep,
    window::{Element, NativeTitleBarMetrics, WindowState},
    workspace_theme::clamp_theme_point,
};
use crate::state::onboarding_state::OnboardingState;

/// Rem values use the pinned native body size as the root font.
#[must_use]
pub const fn onboarding_rem(rem: f32) -> f32 {
    rem * typography::BODY_SIZE
}

/// Lay out the proposed chrome with two tabs so Dynamic shows its multi-tab strip.
#[must_use]
pub fn ghost_layout(
    window: &WindowState,
    prefs: &LayoutPrefs,
    titlebar: NativeTitleBarMetrics,
    look: ResolvedLook,
) -> ShellLayout {
    compute_layout(
        window,
        prefs,
        ShellLayoutInput {
            look,
            native_titlebar: titlebar,
            tab_count: 2,
            ..ShellLayoutInput::default()
        },
    )
}

/// Paint in the page region, or the whole client area when the page is absent.
#[must_use]
pub const fn onboarding_color_field(client: Rect, layout: &ShellLayout) -> Rect {
    if layout.card.is_empty() {
        client
    } else {
        layout.card
    }
}

/// Map a window point into the normalized circle inscribed in the color field.
#[must_use]
pub fn color_field_point(field: Rect, client: Point) -> Point {
    let side = field.width.min(field.height);
    if side <= 0.0 || side.is_nan() {
        return Point { x: 0.5, y: 0.5 };
    }
    clamp_theme_point(Point {
        x: 0.5 + (client.x - (field.x + field.width / 2.0)) / side,
        y: 0.5 + (client.y - (field.y + field.height / 2.0)) / side,
    })
}

/// Map a normalized point to a position in the window's client area.
#[must_use]
pub const fn color_field_position(field: Rect, point: Point) -> Point {
    let side = field.width.min(field.height).max(0.0);
    Point {
        x: field.x + field.width / 2.0 + (point.x - 0.5) * side,
        y: field.y + field.height / 2.0 + (point.y - 0.5) * side,
    }
}

/// The first and last cards center on the window. Question cards use the page
/// when it fits them, and the color card stays at the bottom of its region.
#[must_use]
pub const fn place_onboarding_card(
    client: Rect,
    layout: &ShellLayout,
    step: OnboardingStep,
    measured_width: f32,
    measured_height: f32,
) -> Rect {
    let margin = onboarding_rem(tokens::CARD_MARGIN_REM);
    let region = if matches!(step, OnboardingStep::Ignition | OnboardingStep::Ready)
        || layout.card.is_empty()
        || layout.card.width < measured_width + 2.0 * margin
        || layout.card.height < measured_height + 2.0 * margin
    {
        client
    } else {
        layout.card
    };
    let area = region.inset(margin);
    let width = measured_width.clamp(0.0, area.width);
    let height = measured_height.clamp(0.0, area.height);
    Rect {
        x: area.x + (area.width - width) / 2.0,
        y: if matches!(step, OnboardingStep::Color) {
            area.bottom() - height
        } else {
            area.y + (area.height - height) / 2.0
        },
        width,
        height,
    }
}

/// The final card collapses to the address field or the floating editor position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReadyTarget {
    pub bounds: Rect,
    pub radius: f32,
}

/// Prefer the live address anchor and its pill shape whenever it is visible.
#[must_use]
pub fn onboarding_ready_target(state: &OnboardingState, client: Rect) -> ReadyTarget {
    if let Some(address) = state.landing(Element::Address) {
        ReadyTarget {
            bounds: address.bounds,
            radius: tokens::ADDRESS_LANDING_RADIUS,
        }
    } else {
        ReadyTarget {
            bounds: compute_search_box_bounds(
                client,
                search_box::INPUT_HEIGHT + 2.0 * search_box::INPUT_MARGIN,
                typography::BODY_SIZE,
            ),
            radius: tokens::SEARCH_LANDING_RADIUS,
        }
    }
}
