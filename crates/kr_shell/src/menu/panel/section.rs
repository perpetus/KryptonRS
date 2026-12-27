//! Panel `Section` header builder (`app_menu.cpp:905-944`).

use gpui::prelude::*;
use gpui::{AnyElement, FontWeight, SharedString, div, px};
use kr_core::model::menu::MenuItem;
use kr_ui::tokens::menus::{APP_MENU, SITE_DATA_MENU};

use super::{
    PanelContext,
    command::{CommandOptions, render_command},
    render_role_icon,
};

/// Renders `MenuItemType::Section` (`app_menu.cpp:905-944`).
pub(super) fn render_section(item: &MenuItem, ctx: &mut PanelContext<'_>) -> AnyElement {
    let theme = ctx.theme;
    let title = div()
        .min_w_0()
        .font_family(theme.typography.family.clone())
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(theme.scale_font(theme.typography.size_small))
        .text_color(theme.palette.text)
        .child(SharedString::from(item.label.clone()));

    let heading = if let Some(icon) = render_role_icon(item, APP_MENU.icon_size, theme) {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(theme.sizes.app_menu.icon_gap)
            .child(icon)
            .child(title)
    } else {
        div().flex_1().min_w_0().child(title)
    };

    let mut row = div()
        .w_full()
        .pt(SITE_DATA_MENU.section_gap)
        .pb(SITE_DATA_MENU.gap)
        .flex()
        .flex_row()
        .items_center()
        .child(heading);

    if let Some(sub_idx) = item.submenu
        && let Some(children) = ctx.tree.menus.get(sub_idx)
    {
        for (c_idx, child) in children.iter().enumerate() {
            if !child.is_visible() {
                continue;
            }
            let opts = CommandOptions {
                compact: true,
                padding_inline_override: Some(SITE_DATA_MENU.section_padding),
                padding_block_override: Some(px(0.0)),
                fg_override: Some(theme.palette.text_muted),
                ..CommandOptions::default()
            };
            row = row.child(render_command(
                ("panel-section-action", (sub_idx << 8) | c_idx),
                child,
                opts,
                false,
                ctx,
            ));
        }
    }

    row.into_any_element()
}
