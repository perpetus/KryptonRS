//! Panel `Header` and `Controls` row builders (`app_menu.cpp:578-737`).

use gpui::prelude::*;
use gpui::{AnyElement, SharedString, div, px};
use kr_core::model::{
    menu::{MenuItem, MenuItemType},
    menu_metadata::MenuMetadataFlag,
};
use kr_i18n::t;
use kr_ui::{
    IconRole, IconSurface, IconView,
    tokens::menus::{APP_MENU, SITE_DATA_MENU},
};

use super::{
    PanelContext,
    command::{CommandOptions, render_command},
    render_role_icon,
};

/// Renders `MenuItemType::Header` and `MenuItemType::Controls`
/// (`app_menu.cpp:578-737`).
pub(super) fn render_controls(
    item: &MenuItem,
    level: usize,
    idx: usize,
    ctx: &mut PanelContext<'_>,
) -> AnyElement {
    let controls = item
        .submenu
        .and_then(|sub_idx| ctx.tree.menus.get(sub_idx))
        .map_or(&[][..], Vec::as_slice);
    let sub_key = item.submenu.unwrap_or(level);

    // Zoom strip (`app_menu.cpp:585-645`).
    let is_zoom = ctx.flags.app
        && item.kind == MenuItemType::Controls
        && controls.len() == 4
        && controls.get(1).is_some_and(|ctrl| {
            ctrl.keep_open
                && ctrl
                    .metadata
                    .as_ref()
                    .is_some_and(|meta| meta.flags.has(MenuMetadataFlag::Dynamic))
        });
    if is_zoom {
        return render_zoom_strip(item, sub_key, controls, ctx);
    }

    // Label-less navigation strip (`app_menu.cpp:646-668`).
    if item.label.is_empty() && item.submenu.is_some() {
        return render_navigation_strip(sub_key, controls, ctx);
    }

    // Labelled control / header row (`app_menu.cpp:669-737`).
    render_labelled_controls(item, sub_key, idx, controls, ctx)
}

fn render_zoom_strip(
    item: &MenuItem,
    sub_key: usize,
    controls: &[MenuItem],
    ctx: &mut PanelContext<'_>,
) -> AnyElement {
    let theme = ctx.theme;
    let icon = render_role_icon(item, APP_MENU.icon_size, theme).unwrap_or_else(|| {
        IconView::new(IconRole::ZoomIn)
            .size(APP_MENU.icon_size)
            .color(theme.palette.text)
            .surface(IconSurface::Menu)
            .into_any_element()
    });
    let host_label = if item.label.is_empty() {
        item.metadata
            .as_ref()
            .map(|meta| meta.button_row_label.as_str())
            .filter(|label| !label.is_empty())
    } else {
        Some(item.label.as_str())
    };
    let label = host_label.map_or_else(
        || t!("menu-app-menu-zoom"),
        |text| SharedString::from(text.to_owned()),
    );

    let mut row = div()
        .self_stretch()
        .mx(theme.sizes.app_menu.row_margin_inline)
        .flex()
        .flex_row()
        .items_center()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pl(theme.sizes.app_menu.row_padding_inline)
                .flex()
                .flex_row()
                .items_center()
                .gap(theme.sizes.app_menu.icon_gap)
                .child(icon)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(theme.typography.family.clone())
                        .text_size(theme.scale_font(theme.typography.size_small))
                        .text_color(theme.palette.text)
                        .child(label),
                ),
        );

    let sep_margin = (APP_MENU.zoom_fullscreen_gap - ctx.hairline) / 2.0;
    for (c_idx, ctrl) in controls.iter().enumerate() {
        if !ctrl.is_visible() {
            continue;
        }
        if c_idx + 1 == controls.len() {
            row = row.child(
                div()
                    .w(ctx.hairline)
                    .h(theme.sizes.app_menu.app_row_min_height
                        - theme.sizes.app_menu.separator_margin_block * 2.0)
                    .mx(sep_margin)
                    .my(theme.sizes.app_menu.separator_margin_block)
                    .bg(theme.menu.border),
            );
        }
        let opts = CommandOptions {
            compact: true,
            show_shortcut: false,
            padding_inline_override: (c_idx == 1).then_some(APP_MENU.zoom_reset_padding_inline),
            ..CommandOptions::default()
        };
        row = row.child(render_command(
            ("panel-zoom-ctrl", (sub_key << 8) | c_idx),
            ctrl,
            opts,
            false,
            ctx,
        ));
    }

    row.into_any_element()
}

fn render_navigation_strip(
    sub_key: usize,
    controls: &[MenuItem],
    ctx: &mut PanelContext<'_>,
) -> AnyElement {
    let mut row = div().w_full().flex().flex_row().items_center();
    for (c_idx, child) in controls.iter().enumerate() {
        if !child.is_visible() {
            continue;
        }
        let opts = CommandOptions {
            compact: true,
            show_shortcut: false,
            icon_only: true,
            height_override: Some(SITE_DATA_MENU.tile_height),
            padding_inline_override: Some(px(0.0)),
            padding_block_override: Some(px(0.0)),
            icon_size_override: Some(SITE_DATA_MENU.icon_size),
            ..CommandOptions::default()
        };
        row = row.child(
            div()
                .w(SITE_DATA_MENU.tile_width)
                .flex_shrink_0()
                .child(render_command(
                    ("panel-nav-ctrl", (sub_key << 8) | c_idx),
                    child,
                    opts,
                    false,
                    ctx,
                )),
        );
    }
    row.into_any_element()
}

fn render_labelled_controls(
    item: &MenuItem,
    sub_key: usize,
    idx: usize,
    controls: &[MenuItem],
    ctx: &mut PanelContext<'_>,
) -> AnyElement {
    let theme = ctx.theme;
    let is_header = item.kind == MenuItemType::Header;
    let secondary_non_empty = item
        .metadata
        .as_ref()
        .is_some_and(|meta| !meta.secondary_label.is_empty());

    let mut first_control = 0_usize;
    let leading: AnyElement = if item.kind == MenuItemType::Controls
        && secondary_non_empty
        && let Some(first) = controls.first()
        && first.kind == MenuItemType::Check
    {
        let mut toggle = first.clone();
        toggle.label.clone_from(&item.label);
        toggle.glyph.clone_from(&item.glyph);
        if let Some(meta) = item.metadata.as_ref() {
            toggle
                .metadata
                .get_or_insert_with(Default::default)
                .secondary_label
                .clone_from(&meta.secondary_label);
        }
        first_control = 1;
        render_command(
            ("panel-ctrl-toggle", (sub_key << 8) | idx),
            &toggle,
            CommandOptions {
                margin_override: Some((px(0.0), px(0.0))),
                flex_grow: true,
                state_icon: true,
                ..CommandOptions::default()
            },
            false,
            ctx,
        )
    } else if let Some(icon) = render_role_icon(item, APP_MENU.icon_size, theme) {
        div()
            .flex_1()
            .min_w_0()
            .px(theme.sizes.app_menu.row_padding_inline)
            .flex()
            .flex_row()
            .items_center()
            .gap(theme.sizes.app_menu.icon_gap)
            .child(icon)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(theme.typography.family.clone())
                    .text_size(theme.scale_font(theme.typography.size_small))
                    .text_color(theme.palette.text)
                    .child(SharedString::from(item.label.clone())),
            )
            .into_any_element()
    } else {
        let pad_left = if item.kind == MenuItemType::Controls {
            theme.sizes.app_menu.row_padding_inline
                + APP_MENU.icon_size
                + theme.sizes.app_menu.icon_gap
        } else {
            theme.sizes.app_menu.row_padding_inline
        };
        div()
            .flex_1()
            .min_w_0()
            .pl(pad_left)
            .pr(theme.sizes.app_menu.row_padding_inline)
            .truncate()
            .font_family(theme.typography.family.clone())
            .text_size(theme.scale_font(theme.typography.size_small))
            .text_color(theme.palette.text)
            .child(SharedString::from(item.label.clone()))
            .into_any_element()
    };

    let mut row = div()
        .w_full()
        .mx(theme.sizes.app_menu.row_margin_inline)
        .my(theme.sizes.app_menu.row_margin_block)
        .flex()
        .flex_row()
        .items_center()
        .child(leading);

    for (c_idx, child) in controls.iter().enumerate().skip(first_control) {
        if !child.is_visible() {
            continue;
        }
        if child.kind == MenuItemType::Separator {
            row = row.child(
                div()
                    .w(ctx.hairline)
                    .h(theme.sizes.app_menu.app_row_min_height
                        - theme.sizes.app_menu.separator_margin_block * 2.0)
                    .mx(theme.sizes.app_menu.separator_margin_inline)
                    .my(theme.sizes.app_menu.separator_margin_block)
                    .bg(theme.menu.border),
            );
        } else {
            let opts = CommandOptions {
                compact: true,
                bg_override: is_header.then_some(theme.palette.pill),
                ..CommandOptions::default()
            };
            row = row.child(render_command(
                ("panel-ctrl", (sub_key << 8) | c_idx),
                child,
                opts,
                false,
                ctx,
            ));
        }
    }

    row.into_any_element()
}
