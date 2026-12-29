//! Panel `Footer` row builder (`app_menu.cpp:946-1004`).

use gpui::prelude::*;
use gpui::{AnyElement, div, px};
use kr_core::model::menu::MenuItem;
use kr_ui::tokens::menus::{SITE_DATA_MENU, TRANSLATION};

use super::{
    PanelContext,
    command::{CommandOptions, render_command},
};

/// Renders `MenuItemType::Footer` (`app_menu.cpp:946-1004`).
pub(super) fn render_footer(
    item: &MenuItem,
    ctx: &mut PanelContext<'_>,
) -> Option<Vec<AnyElement>> {
    let sub_idx = item.submenu?;
    let children = ctx.tree.menus.get(sub_idx)?;
    let theme = ctx.theme;

    if ctx.flags.translation {
        // Outlined, right-aligned group without divider; last action is SemiBold
        // (`app_menu.cpp:952-975`). The buttons are plain labels: with icons,
        // three of them are wider than the panel.
        let mut group = div()
            .w_full()
            .px(theme.sizes.app_menu.row_margin_inline)
            .pt(SITE_DATA_MENU.section_gap)
            .flex()
            .flex_row()
            .items_center()
            .justify_end()
            .gap(SITE_DATA_MENU.gap);

        let last_idx = children
            .iter()
            .rposition(MenuItem::is_visible)
            .unwrap_or_default();
        for (c_idx, child) in children.iter().enumerate() {
            if !child.is_visible() {
                continue;
            }
            let opts = CommandOptions {
                compact: true,
                height_override: Some(SITE_DATA_MENU.tile_height),
                padding_inline_override: Some(TRANSLATION.button_padding_inline),
                padding_block_override: Some(px(0.0)),
                margin_override: Some((px(0.0), px(0.0))),
                radius_override: Some(SITE_DATA_MENU.radius),
                outlined: true,
                label_only: true,
                semibold_label: c_idx == last_idx,
                ..CommandOptions::default()
            };
            group = group.child(render_command(
                ("panel-footer-tr", (sub_idx << 8) | c_idx),
                child,
                opts,
                false,
                ctx,
            ));
        }
        return Some(vec![group.into_any_element()]);
    }

    // Default panel footer: divider + single row where the first visible child
    // fills available width with icon + label and trailing children are icon-only.
    let separator = div()
        .flex_none()
        .w_full()
        .h(ctx.hairline)
        .mt(SITE_DATA_MENU.section_gap)
        .mb(SITE_DATA_MENU.gap)
        .bg(theme.menu.border)
        .into_any_element();

    let mut row = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(SITE_DATA_MENU.gap);

    let mut column = 0_usize;
    for (c_idx, child) in children.iter().enumerate() {
        if !child.is_visible() {
            continue;
        }
        let trailing = column != 0;
        let opts = CommandOptions {
            compact: trailing,
            show_shortcut: true,
            icon_only: trailing,
            bg_override: Some(theme.palette.pill),
            height_override: Some(SITE_DATA_MENU.tile_height),
            padding_inline_override: Some(SITE_DATA_MENU.gap),
            padding_block_override: Some(px(0.0)),
            margin_override: Some((px(0.0), px(0.0))),
            radius_override: Some(SITE_DATA_MENU.radius),
            flex_grow: !trailing,
            ..CommandOptions::default()
        };
        row = row.child(render_command(
            ("panel-footer-btn", (sub_idx << 8) | c_idx),
            child,
            opts,
            false,
            ctx,
        ));
        column += 1;
    }

    Some(vec![separator, row.into_any_element()])
}
