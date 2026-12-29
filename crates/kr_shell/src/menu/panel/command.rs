//! Panel `Command` and `Row` builders (`app_menu.cpp:250-576`).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, ElementId, FontWeight, Pixels, Rgba, Role, SharedString, Toggled, div, px};
use kr_core::model::menu::{MenuItem, MenuItemType};
use kr_ui::{
    IconRole, IconSurface, IconView,
    tokens::menus::{APP_MENU, SITE_DATA_MENU, TRANSLATION},
};

use super::{
    PanelContext, focus_ring_color, render_role_icon, render_shortcut_hint, resolve_item_icon,
    state_icon::{StateIcon, circle},
    subview_title, translation_border_width,
};
use crate::{
    menu::{
        cascade::SubmenuTarget,
        rows::{MenuRowAction, wrap_measured_row},
    },
    toolbar::ExtensionReorder,
};

/// Options controlling one `AppMenuPresenter::Command` button.
pub(super) struct CommandOptions {
    pub(super) compact: bool,
    pub(super) show_shortcut: bool,
    pub(super) icon_only: bool,
    /// Draws the label without the item's icon, on one line that shortens when
    /// the row is too narrow.
    pub(super) label_only: bool,
    /// Shows whether the item is on with its round icon instead of a check
    /// mark; the whole row flips it.
    pub(super) state_icon: bool,
    pub(super) tile_icon: Option<AnyElement>,
    pub(super) bg_override: Option<Rgba>,
    pub(super) fg_override: Option<Rgba>,
    pub(super) height_override: Option<Pixels>,
    pub(super) padding_inline_override: Option<Pixels>,
    pub(super) padding_block_override: Option<Pixels>,
    pub(super) margin_override: Option<(Pixels, Pixels)>,
    pub(super) radius_override: Option<Pixels>,
    pub(super) outlined: bool,
    pub(super) semibold_label: bool,
    pub(super) flex_grow: bool,
    pub(super) icon_size_override: Option<Pixels>,
    pub(super) custom_action: Option<MenuRowAction>,
    pub(super) suppress_click_reorder: Option<Rc<ExtensionReorder>>,
    pub(super) dragging: bool,
}

impl Default for CommandOptions {
    fn default() -> Self {
        Self {
            compact: false,
            show_shortcut: true,
            icon_only: false,
            label_only: false,
            state_icon: false,
            tile_icon: None,
            bg_override: None,
            fg_override: None,
            height_override: None,
            padding_inline_override: None,
            padding_block_override: None,
            margin_override: None,
            radius_override: None,
            outlined: false,
            semibold_label: false,
            flex_grow: false,
            icon_size_override: None,
            custom_action: None,
            suppress_click_reorder: None,
            dragging: false,
        }
    }
}

/// Renders a panel `Row` (`app_menu.cpp:523-576`), including translation
/// captions and submenu chevrons/outlines.
pub(super) fn render_row(
    item: &MenuItem,
    level: usize,
    idx: usize,
    ctx: &mut PanelContext<'_>,
) -> AnyElement {
    if ctx.flags.translation && item.kind == MenuItemType::Title && item.glyph.is_empty() {
        return render_translation_caption(item, ctx);
    }

    let is_submenu = item.kind == MenuItemType::Submenu && item.submenu.is_some();
    let opts = CommandOptions {
        outlined: ctx.flags.translation && is_submenu,
        ..CommandOptions::default()
    };
    render_command(
        ("panel-row", (level << 16) | idx),
        item,
        opts,
        is_submenu,
        ctx,
    )
}

/// Non-interactive caption above translation dropdowns (`app_menu.cpp:524-549`).
fn render_translation_caption(item: &MenuItem, ctx: &PanelContext<'_>) -> AnyElement {
    let caption = div()
        .min_w_0()
        .font_family(ctx.theme.typography.family.clone())
        .text_size(ctx.theme.scale_font(ctx.theme.typography.size_small))
        .text_color(ctx.theme.palette.text)
        .child(SharedString::from(item.label.clone()));

    let wrapper = div()
        .w_full()
        .px(ctx.theme.sizes.app_menu.row_margin_inline)
        .pt(TRANSLATION.caption_gap_before)
        .pb(TRANSLATION.caption_gap_after);

    if let Some(icon) = render_role_icon(item, APP_MENU.icon_size, ctx.theme) {
        wrapper
            .flex()
            .flex_row()
            .items_center()
            .gap(ctx.theme.sizes.app_menu.icon_gap)
            .child(icon)
            .child(caption)
            .into_any_element()
    } else {
        wrapper.child(caption).into_any_element()
    }
}

/// Renders one `AppMenuPresenter::Command` button (`app_menu.cpp:250-521`).
pub(super) fn render_command(
    id: impl Into<ElementId>,
    item: &MenuItem,
    opts: CommandOptions,
    show_submenu_chevron: bool,
    ctx: &mut PanelContext<'_>,
) -> AnyElement {
    let theme = ctx.theme;
    let enabled = item.enabled && item.kind != MenuItemType::Title;
    let cascade_row = ctx.flags.app && !opts.compact;
    let row_idx = ctx.focus_targets.len();
    let target = if cascade_row && enabled && item.kind == MenuItemType::Submenu {
        item.submenu.map(|level| SubmenuTarget::Browser { level })
    } else {
        None
    };
    let activate = opts.custom_action.unwrap_or_else(|| {
        if let Some(target) = target {
            return MenuRowAction::OpenSubmenu { row_idx, target };
        }
        if let Some(sub_level) = item.submenu {
            MenuRowAction::NavigateSubmenu {
                level: sub_level,
                title: subview_title(item, ctx.flags.translation),
            }
        } else {
            MenuRowAction::Command {
                command_id: item.command_id,
                keep_open: item.keep_open,
            }
        }
    });
    let (index, focused) = ctx.register_focus_target(enabled, activate.clone());
    let submenu_open = index.is_some_and(|index| ctx.open_submenu_row == Some(index));

    let ink = opts.fg_override.unwrap_or_else(|| {
        if !item.enabled && item.role_icon.is_some() {
            theme.palette.menu_disabled
        } else {
            theme.palette.text
        }
    });
    let icon_size = opts.icon_size_override.unwrap_or(APP_MENU.icon_size);
    let icon = if opts.label_only {
        None
    } else {
        opts.tile_icon
            .or_else(|| resolve_item_icon(item, icon_size, ink, ctx.images, theme))
    };

    let secondary = item
        .metadata
        .as_ref()
        .map_or("", |meta| meta.secondary_label.as_str());
    let status = !opts.compact && item.kind != MenuItemType::Title && !secondary.is_empty();
    let callout = !opts.compact
        && ctx.flags.translation
        && item.kind == MenuItemType::Title
        && icon.is_some();
    let flush = !opts.compact && ctx.flags.translation && icon.is_none();

    let pad_inline = opts.padding_inline_override.unwrap_or(if callout {
        TRANSLATION.callout_padding
    } else if status {
        px(0.0)
    } else if opts.compact {
        APP_MENU.control_padding_inline
    } else {
        theme.sizes.app_menu.row_padding_inline
    });
    let pad_block = opts.padding_block_override.unwrap_or(if callout {
        TRANSLATION.callout_padding
    } else if status {
        SITE_DATA_MENU.section_padding
    } else if opts.compact {
        APP_MENU.control_padding_block
    } else {
        theme.sizes.app_menu.row_padding_block
    });
    let (margin_inline, margin_block) = opts.margin_override.unwrap_or(if callout {
        (
            theme.sizes.app_menu.row_margin_inline,
            TRANSLATION.callout_gap,
        )
    } else if status || opts.compact {
        (px(0.0), px(0.0))
    } else {
        (
            theme.sizes.app_menu.row_margin_inline,
            theme.sizes.app_menu.row_margin_block,
        )
    });
    let radius = theme.resolve_radius(opts.radius_override.unwrap_or(if callout {
        TRANSLATION.callout_radius
    } else {
        theme.sizes.app_menu.row_radius
    }));
    let outlined = opts.outlined || callout;
    let border_w = if focused {
        px(1.0)
    } else if outlined {
        translation_border_width()
    } else {
        px(1.0)
    };
    let border_color = focus_ring_color(theme, focused, outlined);
    let bg = opts.bg_override;
    let hover = theme.palette.button_hover;
    let pressed = theme.palette.button_pressed;
    let opacity = if item.enabled || item.role_icon.is_some() {
        1.0
    } else {
        theme.sizes.app_menu.disabled_opacity
    };

    let is_app = ctx.flags.app;
    let shortcut_text = if !opts.show_shortcut {
        None
    } else if let Some(text) = item.minor_text() {
        Some(SharedString::from(text.to_owned()))
    } else {
        (!item.accelerator.is_empty()).then(|| ctx.format_shortcut(&item.accelerator))
    };

    let make_label = |semibold: bool| {
        div()
            .min_w_0()
            .font_family(theme.typography.family.clone())
            .text_size(theme.scale_font(theme.typography.size_small))
            .text_color(ink)
            .when(semibold, |el| el.font_weight(FontWeight::SEMIBOLD))
            .when(is_app || opts.label_only, Styled::truncate)
            .child(SharedString::from(item.label.clone()))
    };

    let content: AnyElement = if opts.compact {
        let mut inner: AnyElement = if let Some(icon_el) = icon {
            if !opts.icon_only && item.role_icon.is_some() && !item.label.is_empty() {
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(theme.sizes.app_menu.icon_gap)
                    .child(icon_el)
                    .child(make_label(opts.semibold_label))
                    .into_any_element()
            } else {
                icon_el
            }
        } else {
            make_label(opts.semibold_label).into_any_element()
        };

        if item.checked {
            inner = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme.sizes.app_menu.icon_gap)
                .child(inner)
                .child(
                    IconView::new(IconRole::Check)
                        .size(APP_MENU.icon_size)
                        .color(theme.palette.text)
                        .surface(IconSurface::Menu),
                )
                .into_any_element();
        }

        if let Some(shortcut) = shortcut_text {
            inner = div()
                .flex()
                .flex_col()
                .items_center()
                .gap(APP_MENU.shortcut_stack_gap)
                .child(inner)
                .child(render_shortcut_hint(shortcut, theme))
                .into_any_element();
        }
        inner
    } else {
        let icon_col_w = if (ctx.flags.site_info && item.kind == MenuItemType::Title) || flush {
            px(0.0)
        } else if status {
            SITE_DATA_MENU.status_icon_size
        } else {
            APP_MENU.icon_size
        };
        let col_gap = if callout {
            TRANSLATION.callout_icon_gap
        } else if flush {
            px(0.0)
        } else {
            theme.sizes.app_menu.icon_gap
        };

        let mut row = div().w_full().flex().flex_row().items_center().gap(col_gap);

        if icon_col_w > px(0.0) {
            let slot = if opts.state_icon {
                StateIcon::new(item, icon, ctx).into_any_element()
            } else if status {
                circle(theme.palette.pill, icon).into_any_element()
            } else {
                div()
                    .w(APP_MENU.icon_size)
                    .h(APP_MENU.icon_size)
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(callout, Styled::self_start)
                    .when_some(icon, ParentElement::child)
                    .into_any_element()
            };
            row = row.child(slot);
        }

        let show_secondary = ctx.flags.site_info || callout || !secondary.is_empty();
        if show_secondary {
            row = row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(make_label(callout || opts.semibold_label))
                    .when(!secondary.is_empty(), |col| {
                        col.child(
                            div()
                                .min_w_0()
                                .when(callout, |el| el.pt(TRANSLATION.callout_detail_gap))
                                .font_family(theme.typography.family.clone())
                                .text_size(theme.scale_font(theme.typography.size_small))
                                .text_color(theme.palette.text_muted)
                                .child(SharedString::from(secondary.to_owned())),
                        )
                    }),
            );
        } else {
            row = row.child(make_label(opts.semibold_label).flex_1());
        }

        if let Some(shortcut) = shortcut_text {
            row = row.child(render_shortcut_hint(shortcut, theme));
        }

        if show_submenu_chevron {
            let chevron = if ctx.flags.translation {
                IconRole::ChevronDown
            } else {
                IconRole::ChevronRight
            };
            row = row.child(
                div().flex_shrink_0().child(
                    IconView::new(chevron)
                        .size(APP_MENU.icon_size)
                        .color(theme.palette.text_muted)
                        .surface(IconSurface::Menu),
                ),
            );
        } else if item.checked && !opts.state_icon {
            row = row.child(
                div().flex_shrink_0().child(
                    IconView::new(IconRole::Check)
                        .size(APP_MENU.icon_size)
                        .color(theme.palette.text)
                        .surface(IconSurface::Menu),
                ),
            );
        }
        row.into_any_element()
    };

    let aria_label = SharedString::from(
        item.metadata
            .as_ref()
            .filter(|meta| !meta.accessible_name.is_empty())
            .map_or_else(|| item.label.clone(), |meta| meta.accessible_name.clone()),
    );
    let on_action = Rc::clone(ctx.on_action);
    let on_hover = Rc::clone(ctx.on_action);
    let suppress_click_reorder = opts.suppress_click_reorder;
    let interactive = enabled && !opts.dragging;

    let row = div()
        .id(id)
        .map(|el| {
            if opts.state_icon {
                el.role(Role::Switch).aria_toggled(if item.checked {
                    Toggled::True
                } else {
                    Toggled::False
                })
            } else {
                el.role(Role::Button)
            }
        })
        .aria_label(aria_label)
        .when(opts.flex_grow, |el| el.flex_1().min_w_0())
        .when(opts.label_only, Styled::min_w_0)
        .when(!opts.compact && !opts.flex_grow, Styled::self_stretch)
        .when(ctx.flags.app && opts.height_override.is_none(), |el| {
            el.min_h(theme.sizes.app_menu.app_row_min_height)
        })
        .when_some(opts.height_override, Styled::h)
        .px(pad_inline)
        .py(pad_block)
        .mx(margin_inline)
        .my(margin_block)
        .rounded(radius)
        .border(border_w)
        .border_color(border_color)
        .when_some(bg, Styled::bg)
        .when(submenu_open, |el| el.bg(hover))
        .opacity(opacity)
        .flex()
        .items_center()
        .when(opts.compact, Styled::justify_center)
        .when(interactive, |el| {
            el.cursor_pointer()
                .hover(move |s| s.bg(hover))
                .active(move |s| s.bg(pressed))
        })
        .when(cascade_row, |row| {
            row.on_hover(move |&hovered, window, cx| {
                on_hover(
                    MenuRowAction::HoverRow {
                        row_idx: index.unwrap_or(usize::MAX),
                        target,
                        hovered,
                    },
                    window,
                    cx,
                );
            })
        })
        .when(enabled, |el| {
            el.on_click(move |_, window, cx| {
                if suppress_click_reorder
                    .as_ref()
                    .is_some_and(|reorder| reorder.suppresses_click())
                {
                    return;
                }
                on_action(activate.clone(), window, cx);
            })
        })
        .child(content)
        .into_any_element();
    if cascade_row && let Some(index) = index {
        wrap_measured_row(index, ctx.row_bounds, row)
    } else {
        row
    }
}
