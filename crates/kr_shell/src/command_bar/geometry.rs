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
    metrics::search_box,
    presentation::{
        address::{CommandBar, CommandBarPlacement},
        start_page::start_page_layout,
    },
};
use kr_ui::{
    PopupShadowDepth, PopupShadowInsets, Theme,
    tokens::{motion::launcher, search::OVERLAY, settings::QUICK_WINDOW},
};

use super::chat_frame::{ChatFrame, Draft};
use crate::chrome::popup_backdrop::PopupBackdropRectPx;

/// What the bar's card is placed by, in the DIPs of the window's client area.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Surroundings {
    pub(crate) client: Rect,
    /// The address field that the bar attaches to.
    pub(crate) anchor: Option<Rect>,
    /// Where the page is, for the bar of a new tab page.
    pub(crate) page: Rect,
    pub(crate) scale_factor: f32,
}

/// Computed command-bar card and expanded popup-window bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CommandBarGeometry {
    pub(crate) attached: bool,
    pub(crate) address_only: bool,
    /// The bar stands on the new tab page, where a drawing of it was.
    pub(crate) in_page: bool,
    pub(crate) corner_radius_dip: f32,
    pub(crate) input_height_dip: f32,
    /// The parts of a chat, which stand in place of the search field.
    pub(crate) chat: Option<ChatFrame>,
    pub(crate) results_height: Pixels,
    pub(crate) plugin_height: f32,
    pub(crate) card_bounds: Rect,
    pub(crate) shadow_insets: PopupShadowInsets,
    pub(crate) launcher_headroom: Pixels,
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
            point(self.shadow_insets.left_dip(), self.top_inset()),
            size(px(self.card_bounds.width), px(self.card_bounds.height)),
        )
    }

    pub(super) const fn floating(&self) -> bool {
        !self.attached && !self.address_only && !self.in_page
    }

    pub(super) fn top_inset(&self) -> Pixels {
        self.shadow_insets.top_dip() + self.launcher_headroom
    }

    /// Computes deterministic card, shadow, and backdrop geometry from `Store`
    /// state so the popup's very first frame matches its final size.
    #[must_use]
    pub(crate) fn compute(
        bar: &CommandBar<'_>,
        around: Surroundings,
        draft: Option<&Draft<'_>>,
        theme: &Theme,
        clipboard_row: bool,
        requested_plugin_height: f32,
    ) -> Option<Self> {
        let Surroundings {
            client,
            anchor: address_anchor,
            page,
            scale_factor,
        } = around;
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

        let page_bar = start_page_layout(page).bar;
        let in_page =
            !address_only && bar.placement == CommandBarPlacement::Page && !page_bar.is_empty();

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

        let corner_radius_dip = f32::from(if address_only {
            theme.corner(|corners| corners.address, QUICK_WINDOW.radius)
        } else if attached {
            theme.resolve_radius(theme.radii.pill)
        } else {
            theme.resolve_radius(theme.radii.overlay)
        });

        let border_w = f32::from(OVERLAY.border_width);
        let input_height_dip = if attached {
            (anchor.height - 2.0 * border_w).max(0.0)
        } else {
            f32::from(OVERLAY.input_height)
        };

        let root_font_size = f32::from(theme.scale_font(theme.typography.size));
        // Where the card is before its rows are known.
        let place = if address_only {
            anchor
        } else if attached {
            compute_attached_search_box_bounds(client, anchor, input_height_dip)
        } else if in_page {
            page_bar
        } else {
            compute_search_box_bounds(client, search_box::CENTER_MINIMUM_HEIGHT, root_font_size)
        };
        let chat = draft.map(|draft| {
            ChatFrame::measure(draft, place.width, input_height_dip, attached, scale, theme)
        });
        let field_height = chat.map_or(input_height_dip, ChatFrame::height);
        let bottom = popup_viewport(client).bottom();

        let divider = f32::from(theme.spacing.separator_thickness + OVERLAY.separator_gap);
        let has_results = result_count(bar, clipboard_row) != 0;
        let measured_input = field_height + if has_results { divider } else { 0.0 };
        let available = if attached {
            (bottom - anchor.y).max(0.0)
        } else if in_page || chat.is_some() {
            // The card stays where it is while the question grows.
            (bottom - place.y).max(0.0)
        } else {
            popup_viewport(client).height
        };
        let plugin_height = if available
            >= measured_input + requested_plugin_height + f32::from(theme.spacing.field_height)
            && !address_only
            && chat.is_none()
        {
            requested_plugin_height
        } else {
            0.0
        };
        let viewport = compute_search_results_max_height(client, measured_input).min(
            (available
                - measured_input
                - plugin_height
                - 2.0 * border_w
                - f32::from(OVERLAY.results_bottom_margin))
            .max(0.0),
        );
        let results_height = if address_only {
            px(0.0)
        } else {
            measure_results(bar, clipboard_row, px(viewport), theme)
        };
        let total_height = 2.0 * border_w
            + field_height
            + plugin_height
            + if results_height > px(0.0) {
                divider + f32::from(results_height + OVERLAY.results_bottom_margin)
            } else {
                0.0
            };
        let card_bounds = if address_only {
            anchor
        } else if attached {
            compute_attached_search_box_bounds(client, anchor, total_height)
        } else if in_page || chat.is_some() {
            Rect {
                height: total_height,
                ..place
            }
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
        // The native popup needs client space above the card even with shadows disabled.
        let launcher_headroom = if attached || in_page {
            px(0.0)
        } else {
            (launcher::DROP - shadow_insets.top_dip()).max(px(0.0))
        };
        let top_dip = f32::from(shadow_insets.top_dip() + launcher_headroom);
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
            y_px: (top_dip * scale).round() as i32,
            width_px: ((card_bounds.width * scale).round() as i32).max(1),
            height_px: ((card_bounds.height * scale).round() as i32).max(1),
        };

        Some(Self {
            attached,
            address_only,
            in_page,
            corner_radius_dip,
            input_height_dip,
            chat,
            results_height,
            plugin_height,
            card_bounds,
            shadow_insets,
            launcher_headroom,
            show_shadows,
            window_bounds,
            backdrop_rect_px,
        })
    }
}

// The WinUI minimum grows for the tallest column plus its padding and border.
pub(super) fn row_height(rich_image: bool, clipboard: bool, theme: &Theme) -> Pixels {
    let artwork = if rich_image {
        OVERLAY.rich_image_size
    } else {
        theme.spacing.icon_size
    };
    let title = theme.scale_font(theme.typography.size) * OVERLAY.line_height;
    let text = if clipboard {
        title + theme.scale_font(theme.typography.size_small) * OVERLAY.line_height
    } else {
        title
    };
    let content = (artwork + OVERLAY.icon_padding * 2.0)
        .max(text)
        .max(OVERLAY.action_chip_size);
    OVERLAY
        .row_height
        .max(content + (OVERLAY.row_padding_block + OVERLAY.row_border_width) * 2.0)
}

fn measure_results(bar: &CommandBar<'_>, clipboard: bool, max: Pixels, theme: &Theme) -> Pixels {
    let prefix = if clipboard {
        row_height(false, true, theme)
    } else {
        px(0.0)
    };
    if bar.waiting {
        return (prefix + row_height(false, false, theme) * f32::from(launcher::PLACEHOLDER_COUNT))
            .min(max);
    }
    bar.suggestions
        .iter()
        .try_fold(prefix, |height, row| {
            let next = height + row_height(row.rich_image && row.icon.is_some(), false, theme);
            (next < max).then_some(next)
        })
        .unwrap_or(max)
        .min(max)
}

pub(super) fn result_count(bar: &CommandBar<'_>, clipboard_row: bool) -> usize {
    if bar.address_only {
        return 0;
    }
    let host_count = if bar.waiting {
        usize::from(launcher::PLACEHOLDER_COUNT)
    } else {
        bar.suggestions.len()
    };
    host_count + usize::from(clipboard_row)
}
