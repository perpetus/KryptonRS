//! Exact geometry and shadow-inset maths for the floating and attached
//! command bar (`command_bar.cpp:631-726`, `search_box_layout.cpp`).

use gpui::{Bounds, Pixels, point, px, size};
use kr_core::{
    core::geometry::Rect,
    layout::{
        popup_layout::popup_viewport,
        search_box_layout::{
            compute_attached_search_box_bounds, compute_search_box_bounds,
            compute_search_results_max_height,
        },
    },
    presentation::address::{CommandBar, CommandBarPlacement},
};
use kr_ui::{
    PopupShadowDepth, PopupShadowInsets, Theme,
    tokens::{search::OVERLAY, settings::QUICK_WINDOW},
};

use crate::chrome::popup_backdrop::PopupBackdropRectPx;

/// Computed command-bar card and expanded popup-window bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CommandBarGeometry {
    pub(crate) attached: bool,
    pub(crate) address_only: bool,
    pub(crate) corner_radius_dip: f32,
    pub(crate) input_height_dip: f32,
    pub(crate) bounded_results_dip: f32,
    pub(crate) card_bounds: Rect,
    pub(crate) shadow_insets: PopupShadowInsets,
    pub(crate) show_shadows: bool,
    pub(crate) window_bounds: Rect,
    pub(crate) backdrop_rect_px: PopupBackdropRectPx,
}

impl CommandBarGeometry {
    /// Returns the card's hit-test rectangle in popup-window client DIPs
    /// (excluding transparent outer shadow margins).
    #[must_use]
    pub(crate) fn local_card_bounds(&self) -> Bounds<Pixels> {
        Bounds::new(
            point(self.shadow_insets.left_dip(), self.shadow_insets.top_dip()),
            size(px(self.card_bounds.width), px(self.card_bounds.height)),
        )
    }

    /// Computes deterministic card, shadow, and backdrop geometry from `Store`
    /// state so the popup's very first frame matches its final size.
    #[must_use]
    pub(crate) fn compute(
        bar: &CommandBar<'_>,
        client: Rect,
        address_anchor: Option<Rect>,
        scale_factor: f32,
        theme: &Theme,
        clipboard_row: bool,
    ) -> Option<Self> {
        if !bar.open || client.is_empty() {
            return None;
        }
        let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        let address_only = bar.address_only;
        let anchor_valid = address_anchor.filter(|rect| !rect.is_empty());
        let attached = address_only
            || (bar.placement == CommandBarPlacement::Attached && anchor_valid.is_some());

        let field_margin = f32::from(QUICK_WINDOW.field_margin);
        let launcher_height = client
            .height
            .min(f32::from(QUICK_WINDOW.launcher_field_height));
        let anchor = if address_only {
            Rect {
                x: client.x + field_margin,
                y: client.y + (client.height - launcher_height) / 2.0,
                width: (client.width - 2.0 * field_margin).max(0.0),
                height: launcher_height,
            }
        } else {
            anchor_valid.unwrap_or_default()
        };

        let raw_radius = if address_only {
            QUICK_WINDOW.radius
        } else if attached {
            theme.radii.pill
        } else {
            theme.radii.overlay
        };
        let corner_radius_dip = f32::from(theme.resolve_radius(raw_radius));

        let border_w = f32::from(OVERLAY.border_width);
        let input_height_dip = if attached {
            (anchor.height - 2.0 * border_w).max(0.0)
        } else {
            f32::from(OVERLAY.input_height)
        };

        let result_count = if address_only {
            0
        } else {
            bar.suggestions.len() + usize::from(clipboard_row)
        };
        let has_results = result_count != 0;
        let separator_h = if has_results {
            f32::from(theme.spacing.separator_thickness) + f32::from(OVERLAY.separator_gap)
        } else {
            0.0
        };
        let measured_input = input_height_dip + separator_h;
        let results_viewport = compute_search_results_max_height(client, measured_input);
        let results_bottom_margin = f32::from(OVERLAY.results_bottom_margin);
        let row_height = f32::from(OVERLAY.row_height);

        // Two-pass fixed height: initial estimate places the card inside the
        // viewport so `available` for attached mode yields `bounded_results`,
        // then total height clamps cleanly to the actual list height.
        let initial_results_h = if has_results {
            ((result_count as f32) * row_height).min(results_viewport) + results_bottom_margin
        } else {
            0.0
        };
        let initial_total_h = 2.0 * border_w + measured_input + initial_results_h;
        let root_font_size = f32::from(theme.typography.size);
        let first_bounds = if address_only {
            anchor
        } else if attached {
            compute_attached_search_box_bounds(client, anchor, initial_total_h)
        } else {
            compute_search_box_bounds(client, initial_total_h, root_font_size)
        };

        let available = if address_only {
            first_bounds.height
        } else if attached {
            (popup_viewport(client).bottom() - first_bounds.y).max(0.0)
        } else {
            popup_viewport(client).height
        };
        let bounded_results_dip = if attached {
            results_viewport
                .min((available - measured_input - 2.0 * border_w - results_bottom_margin).max(0.0))
        } else {
            results_viewport
        };
        let actual_results_h = if has_results && bounded_results_dip > 0.0 {
            ((result_count as f32) * row_height).min(bounded_results_dip) + results_bottom_margin
        } else {
            0.0
        };
        let total_height = 2.0 * border_w + measured_input + actual_results_h;
        let card_bounds = if address_only {
            anchor
        } else if attached {
            compute_attached_search_box_bounds(client, anchor, total_height)
        } else {
            compute_search_box_bounds(client, total_height, root_font_size)
        };

        let show_shadows = theme.customization.show_shadows && !theme.system.high_contrast;
        let shadow_insets = if show_shadows {
            PopupShadowInsets::for_depth(PopupShadowDepth::Medium { tier: 0 }, scale)
        } else {
            PopupShadowInsets {
                left_px: 0,
                top_px: 0,
                right_px: 0,
                bottom_px: 0,
                scale_factor: scale.max(0.5),
            }
        };

        let left_dip = f32::from(shadow_insets.left_dip());
        let top_dip = f32::from(shadow_insets.top_dip());
        let right_dip = f32::from(shadow_insets.right_dip());
        let bottom_dip = f32::from(shadow_insets.bottom_dip());
        let window_bounds = Rect {
            x: card_bounds.x - left_dip,
            y: card_bounds.y - top_dip,
            width: card_bounds.width + left_dip + right_dip,
            height: card_bounds.height + top_dip + bottom_dip,
        };
        #[expect(
            clippy::cast_possible_truncation,
            reason = "scaled content card pixel dimensions fit i32"
        )]
        let backdrop_rect_px = PopupBackdropRectPx {
            x_px: shadow_insets.left_px.cast_signed(),
            y_px: shadow_insets.top_px.cast_signed(),
            width_px: ((card_bounds.width * scale).round() as i32).max(1),
            height_px: ((card_bounds.height * scale).round() as i32).max(1),
        };

        Some(Self {
            attached,
            address_only,
            corner_radius_dip,
            input_height_dip,
            bounded_results_dip,
            card_bounds,
            shadow_insets,
            show_shadows,
            window_bounds,
            backdrop_rect_px,
        })
    }
}
