//! Panel 4-column `Grid` tile builder (`app_menu.cpp:739-903`).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, ElementId, MouseButton, ObjectFit, SharedString, Window, canvas, deferred, div,
    img, px,
};
use kr_core::{
    core::ids::ActionId,
    model::{
        menu::{MenuItem, MenuItemType},
        menu_metadata::MenuMetadataFlag,
    },
};
use kr_ui::{
    IconRole, IconSurface, IconView,
    tokens::{menus::SITE_DATA_MENU, tabs::TAB_DRAG},
};

use super::{
    PanelContext,
    command::{CommandOptions, render_command},
    subview_title,
};
use crate::{chrome::backdrop::core_color_to_rgba, menu::rows::MenuRowAction};

/// Renders `MenuItemType::Grid` (`app_menu.cpp:739-903`).
pub(super) fn render_tiles(
    item: &MenuItem,
    window: &Window,
    ctx: &mut PanelContext<'_>,
) -> Option<AnyElement> {
    let menu = item.submenu?;
    let children = ctx.tree.menus.get(menu)?;
    let columns = SITE_DATA_MENU.columns.max(1);

    // Gate extension reordering on `Browser::can_move_extension_action()` and
    // at least one visible reorderable tile (`app_menu.cpp:753-757`).
    let reorderable_ids: Vec<ActionId> = if ctx.can_move_extension_action {
        children
            .iter()
            .filter(|child| child.is_visible())
            .filter_map(|child| child.reorderable_extension)
            .collect()
    } else {
        Vec::new()
    };
    let reorderable = !reorderable_ids.is_empty();
    if reorderable {
        ctx.extension_reorder.set_tiles(reorderable_ids);
    }

    let mut rows = div()
        .w_full()
        .pb(SITE_DATA_MENU.section_padding)
        .flex()
        .flex_col()
        .gap(SITE_DATA_MENU.gap);

    let mut current_row = div().w_full().flex().flex_row().gap(SITE_DATA_MENU.gap);
    let mut index = 0_usize;

    for (t_idx, child) in children.iter().enumerate() {
        if !child.is_visible() {
            continue;
        }
        if index > 0 && index.is_multiple_of(columns) {
            rows = rows.child(current_row);
            current_row = div().w_full().flex().flex_row().gap(SITE_DATA_MENU.gap);
        }

        let icon = build_tile_icon(child, ctx);
        let tile_el = build_tile_button(child, menu, t_idx, reorderable, icon, window, ctx);
        current_row = current_row.child(
            div()
                .w(SITE_DATA_MENU.tile_width)
                .h(SITE_DATA_MENU.tile_height)
                .flex_shrink_0()
                .child(tile_el),
        );
        index += 1;
    }

    if index == 0 {
        return None;
    }
    rows = rows.child(current_row);
    Some(rows.into_any_element())
}

fn build_tile_icon(child: &MenuItem, ctx: &mut PanelContext<'_>) -> Option<AnyElement> {
    let theme = ctx.theme;
    let ink = if child.enabled {
        theme.palette.text
    } else {
        theme.palette.menu_disabled
    };
    let icon_visual: Option<AnyElement> = if child.glyph.is_empty() {
        let content = child
            .icon
            .and_then(|id| ctx.image_cache.resolve(id, ctx.image_store))
            .map_or_else(
                || {
                    IconView::new(IconRole::PlugPuzzle)
                        .size(SITE_DATA_MENU.icon_size)
                        .color(ink)
                        .surface(IconSurface::Menu)
                        .enabled(child.enabled)
                        .into_any_element()
                },
                |bitmap| {
                    img(bitmap)
                        .w(SITE_DATA_MENU.icon_size)
                        .h(SITE_DATA_MENU.icon_size)
                        .object_fit(ObjectFit::Contain)
                        .into_any_element()
                },
            );
        Some(content)
    } else {
        None
    };

    if child.badge.is_empty() {
        return icon_visual;
    }

    // Wrap tile icon + top-right notification badge (`app_menu.cpp:822-847`).
    let base_icon = icon_visual.unwrap_or_else(|| {
        super::resolve_item_icon(
            child,
            SITE_DATA_MENU.icon_size,
            ink,
            ctx.image_store,
            ctx.image_cache,
            theme,
        )
        .unwrap_or_else(|| div().into_any_element())
    });
    let high_contrast = theme.system.high_contrast;
    let badge_bg = if high_contrast {
        theme.palette.text
    } else if child.badge_color.0 != 0 {
        core_color_to_rgba(child.badge_color)
    } else {
        SITE_DATA_MENU.badge_background
    };
    let badge_fg = if high_contrast {
        theme.menu.background
    } else {
        SITE_DATA_MENU.badge_foreground
    };

    Some(
        div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(base_icon)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .min_w(SITE_DATA_MENU.badge_size)
                    .h(SITE_DATA_MENU.badge_size)
                    .px(SITE_DATA_MENU.section_padding)
                    .rounded(SITE_DATA_MENU.section_padding)
                    .bg(badge_bg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family(theme.typography.family.clone())
                    .text_size(theme.scale_font(SITE_DATA_MENU.badge_font_size))
                    .text_color(badge_fg)
                    .child(SharedString::from(child.badge.clone())),
            )
            .into_any_element(),
    )
}

fn build_tile_button(
    child: &MenuItem,
    menu: usize,
    t_idx: usize,
    reorderable: bool,
    tile_icon: Option<AnyElement>,
    window: &Window,
    ctx: &mut PanelContext<'_>,
) -> AnyElement {
    let reorder_id = reorderable.then_some(child.reorderable_extension).flatten();
    let is_reorderable_ext = reorder_id.is_some() && child.submenu.is_some();

    let visual = reorder_id.map_or_else(Default::default, |id| ctx.extension_reorder.visual(id));
    if visual.animating {
        window.request_animation_frame();
    }

    let elem_id: ElementId = if let Some(action_id) = child.reorderable_extension {
        ("panel-ext-tile", action_id.get()).into()
    } else {
        ("panel-tile", (menu << 8) | t_idx).into()
    };

    let custom_action = if is_reorderable_ext && let Some(action_id) = reorder_id {
        Some(MenuRowAction::ReorderableTileCommand { menu, action_id })
    } else if let Some(sub_level) = child.submenu
        && let Some(commands) = ctx.tree.menus.get(sub_level)
        && child
            .metadata
            .as_ref()
            .is_some_and(|meta| meta.flags.has(MenuMetadataFlag::ActionableSubmenu))
        && let Some(first) = commands.first()
        && first.kind == MenuItemType::Command
    {
        // Actionable submenu runs its first command and closes (`app_menu.cpp:792-805`).
        Some(MenuRowAction::Command {
            command_id: first.command_id,
            keep_open: false,
        })
    } else {
        None
    };

    let opts = CommandOptions {
        compact: true,
        show_shortcut: false,
        icon_only: true,
        tile_icon,
        bg_override: Some(ctx.theme.palette.pill),
        height_override: Some(SITE_DATA_MENU.tile_height),
        padding_inline_override: Some(px(0.0)),
        padding_block_override: Some(px(0.0)),
        radius_override: Some(SITE_DATA_MENU.radius),
        icon_size_override: Some(SITE_DATA_MENU.icon_size),
        custom_action,
        flex_grow: true,
        suppress_click_reorder: reorder_id.map(|_| Rc::clone(ctx.extension_reorder)),
        dragging: visual.dragging,
        ..CommandOptions::default()
    };

    let button = render_command(elem_id, child, opts, false, ctx);
    let right_click_action = if is_reorderable_ext && let Some(action_id) = reorder_id {
        Some(MenuRowAction::ReorderableTileSubmenu { menu, action_id })
    } else {
        child.submenu.map(|level| MenuRowAction::NavigateSubmenu {
            level,
            title: subview_title(child, ctx.flags.translation),
        })
    };

    let (offset_x, offset_y) = visual.offset;
    let mut wrapper = div()
        .relative()
        .size_full()
        .when(offset_x != 0.0 || offset_y != 0.0, |el| {
            el.left(px(offset_x)).top(px(offset_y))
        })
        .when(visual.lifted, |el| el.opacity(TAB_DRAG.ghost_opacity));

    if let Some(action) = right_click_action
        && !visual.dragging
    {
        let on_action = Rc::clone(ctx.on_action);
        wrapper = wrapper.on_mouse_down(MouseButton::Right, move |_, window, cx| {
            on_action(action.clone(), window, cx);
            cx.stop_propagation();
        });
    }

    if let Some(action_id) = reorder_id {
        let prepaint_reorder = Rc::clone(ctx.extension_reorder);
        let paint_reorder = Rc::clone(ctx.extension_reorder);
        let paint_session = ctx.session.clone();
        wrapper = wrapper.child(
            canvas(
                move |bounds, _window, _cx| {
                    prepaint_reorder.note_bounds(action_id, bounds, visual.offset);
                },
                move |_, (), window, _| {
                    if paint_reorder.is_first(action_id) {
                        paint_reorder.paint(&paint_session, window);
                    }
                },
            )
            .absolute()
            .inset_0(),
        );
    }

    let tile = wrapper.child(button);
    if visual.lifted {
        deferred(tile).with_priority(1).into_any_element()
    } else {
        tile.into_any_element()
    }
}
