//! Rich panel menu rendering (`app_menu.cpp`: App, Security, SiteData, Action).
//!
//! Splits `AppMenuPresenter`'s per-item builders into focused modules so panel
//! layout, tiles, sections, controls, and footers match KryptonUI verbatim
//! without disturbing cascading flyout rendering in `super::rows`.

mod command;
mod controls;
mod footer;
mod section;
mod tiles;

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, FontWeight, ObjectFit, Pixels, Rgba, SharedString, WeakEntity, Window, div,
    img,
};
use kr_core::{
    model::menu::{MenuItem, MenuItemType, MenuKind, MenuTree},
    presentation::menus::shortcut::menu_shortcut_label,
    state::image_store::ImageStore,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, IconRole, IconSurface, IconView, Theme,
    layout_rounding::round_layout,
    tokens::menus::{APP_MENU, MENU_LINE_HEIGHT, SITE_DATA_MENU, TRANSLATION},
};

use crate::{
    ShellSession,
    chrome::{backdrop::core_color_to_rgba, image_cache::StoreImageCache},
    toolbar::ExtensionReorder,
};

use super::rows::{ActionCallback, MenuRowAction, RowBoundsMap, map_icon_role};

/// Panel flavour flags derived from `MenuKind` (`app_menu.cpp`, `geometry.rs:407-409`).
#[derive(Clone, Copy, Debug)]
pub(super) struct PanelFlags {
    pub(super) app: bool,
    pub(super) site_info: bool,
    pub(super) translation: bool,
}

impl PanelFlags {
    pub(super) const fn from_kind(kind: MenuKind) -> Self {
        Self {
            app: matches!(kind, MenuKind::App),
            site_info: matches!(kind, MenuKind::Security),
            translation: matches!(kind, MenuKind::Action),
        }
    }
}

/// Interactive panel target recorded in `AppMenuPresenter::focus_targets_` order.
#[derive(Clone)]
pub(crate) struct PanelFocusTarget {
    pub(crate) activate: MenuRowAction,
}

/// Shared mutable per-render context passed to panel item builders.
pub(super) struct PanelContext<'a> {
    pub(super) tree: &'a MenuTree,
    pub(super) flags: PanelFlags,
    pub(super) shortcut_symbols: bool,
    pub(super) rtl: bool,
    pub(super) image_store: &'a ImageStore,
    pub(super) image_cache: &'a mut StoreImageCache,
    pub(super) on_action: &'a ActionCallback,
    pub(super) session: &'a WeakEntity<ShellSession>,
    pub(super) can_move_extension_action: bool,
    pub(super) extension_reorder: &'a Rc<ExtensionReorder>,
    pub(super) focused_index: Option<usize>,
    pub(super) open_submenu_row: Option<usize>,
    pub(super) row_bounds: &'a RowBoundsMap,
    pub(super) focus_targets: &'a mut Vec<PanelFocusTarget>,
    pub(super) shortcut_buf: String,
    pub(super) theme: &'a Theme,
    /// A 1 DIP panel line rounded to physical pixels like XAML layout.
    pub(super) hairline: Pixels,
}

impl PanelContext<'_> {
    /// Registers an enabled panel control in `FocusFirst` order and returns
    /// `(focus_index, is_focused)`.
    pub(super) fn register_focus_target(
        &mut self,
        enabled: bool,
        activate: MenuRowAction,
    ) -> (Option<usize>, bool) {
        if !enabled {
            return (None, false);
        }
        let idx = self.focus_targets.len();
        self.focus_targets.push(PanelFocusTarget { activate });
        (Some(idx), self.focused_index == Some(idx))
    }

    /// Formats a host shortcut string using the active `ShortcutSymbols` mode.
    pub(super) fn format_shortcut(&mut self, accelerator: &str) -> SharedString {
        let label = menu_shortcut_label(accelerator, self.shortcut_symbols, &mut self.shortcut_buf);
        SharedString::from(label.to_owned())
    }
}

/// Parameters passed from `MenuPopupView::render` into [`render_panel_items`].
pub(crate) struct PanelRenderParams<'a> {
    pub(crate) kind: MenuKind,
    pub(crate) tree: &'a MenuTree,
    pub(crate) level: usize,
    pub(crate) path_len: usize,
    pub(crate) submenu_title: Option<&'a str>,
    pub(crate) shortcut_symbols: bool,
    pub(crate) rtl: bool,
    pub(crate) focused_index: Option<usize>,
    pub(crate) open_submenu_row: Option<usize>,
    pub(crate) row_bounds: &'a RowBoundsMap,
    pub(crate) session: &'a WeakEntity<ShellSession>,
    pub(crate) can_move_extension_action: bool,
    pub(crate) extension_reorder: &'a Rc<ExtensionReorder>,
    pub(crate) focus_targets: &'a mut Vec<PanelFocusTarget>,
    pub(crate) image_store: &'a ImageStore,
    pub(crate) image_cache: &'a mut StoreImageCache,
    pub(crate) on_action: &'a ActionCallback,
}

/// Matches `AppMenuPresenter::SubviewTitle` (`app_menu.cpp:43-47`): translation
/// dropdowns include the field label in `accessible_name`.
pub(super) fn subview_title(item: &MenuItem, translation: bool) -> SharedString {
    if translation
        && let Some(meta) = item.metadata.as_ref()
        && !meta.accessible_name.is_empty()
    {
        return SharedString::from(meta.accessible_name.clone());
    }
    SharedString::from(item.label.clone())
}

/// Renders one panel menu level matching `AppMenuPresenter::Build`
/// (`app_menu.cpp:1006-1094`).
pub(crate) fn render_panel_items(
    params: &mut PanelRenderParams<'_>,
    window: &Window,
    cx: &App,
) -> Vec<AnyElement> {
    let theme = cx.theme();
    let flags = PanelFlags::from_kind(params.kind);
    let items = params
        .tree
        .menus
        .get(params.level)
        .map_or(&[][..], Vec::as_slice);

    params.focus_targets.clear();

    let mut ctx = PanelContext {
        tree: params.tree,
        flags,
        shortcut_symbols: params.shortcut_symbols,
        rtl: params.rtl,
        image_store: params.image_store,
        image_cache: params.image_cache,
        on_action: params.on_action,
        session: params.session,
        can_move_extension_action: params.can_move_extension_action,
        extension_reorder: params.extension_reorder,
        focused_index: params.focused_index,
        open_submenu_row: params.open_submenu_row,
        row_bounds: params.row_bounds,
        focus_targets: params.focus_targets,
        shortcut_buf: String::new(),
        theme,
        hairline: round_layout(APP_MENU.separator_width, window),
    };

    let mut out = Vec::with_capacity(items.len() + 3);
    let site_header = flags.site_info
        && params.path_len == 1
        && items
            .first()
            .is_some_and(|item| item.kind == MenuItemType::Title);

    if site_header && let Some(first) = items.first() {
        out.push(render_site_header(first, ctx.on_action, ctx.theme));
        out.push(render_separator(ctx.theme, ctx.hairline));
    }

    if params.path_len > 1 {
        let back_title = params.submenu_title.unwrap_or("");
        out.push(render_back_button(&mut ctx));
        out.push(render_submenu_title(back_title, ctx.theme));
        out.push(render_separator(ctx.theme, ctx.hairline));
    }

    for (idx, item) in items.iter().enumerate() {
        if site_header && idx == 0 {
            continue;
        }
        if !item.is_visible() {
            continue;
        }
        match item.kind {
            MenuItemType::Separator => out.push(render_separator(ctx.theme, ctx.hairline)),
            MenuItemType::Header | MenuItemType::Controls => {
                out.push(controls::render_controls(item, params.level, idx, &mut ctx));
            }
            MenuItemType::Grid => {
                if let Some(el) = tiles::render_tiles(item, window, &mut ctx) {
                    out.push(el);
                }
            }
            MenuItemType::Section => {
                out.push(section::render_section(item, &mut ctx));
            }
            MenuItemType::Footer => {
                if let Some(els) = footer::render_footer(item, &mut ctx) {
                    out.extend(els);
                }
            }
            MenuItemType::Command
            | MenuItemType::Check
            | MenuItemType::Radio
            | MenuItemType::Submenu
            | MenuItemType::Title
            | MenuItemType::More => {
                out.push(command::render_row(item, params.level, idx, &mut ctx));
            }
        }
    }

    out
}

/// Horizontal hairline divider matching `AppMenuPresenter::Separator` (`app_menu.cpp:199-207`).
///
/// It stretches across the panel inside its margins, and never shrinks: an
/// empty flex item would collapse to nothing in a scrolling panel.
pub(super) fn render_separator(theme: &Theme, hairline: Pixels) -> AnyElement {
    div()
        .flex_none()
        .h(hairline)
        .my(APP_MENU.separator_margin_block)
        .mx(APP_MENU.separator_margin_inline)
        .bg(theme.menu.border)
        .into_any_element()
}

/// Focus outline color used for active keyboard focus on panel buttons.
pub(super) const fn focus_ring_color(theme: &Theme, focused: bool, outlined: bool) -> Rgba {
    if focused {
        theme.palette.text
    } else if outlined {
        theme.menu.border
    } else {
        Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }
    }
}

/// Resolves an item's role icon or glyph/bitmap per `AppMenuPresenter::Command`
/// (`app_menu.cpp:326-356`). Bitmap overrides role icon when loaded.
pub(super) fn resolve_item_icon(
    item: &MenuItem,
    size: Pixels,
    color: Rgba,
    image_store: &ImageStore,
    image_cache: &mut StoreImageCache,
    theme: &Theme,
) -> Option<AnyElement> {
    if let Some(role) = map_icon_role(item.role_icon) {
        if let Some(bitmap) = item
            .icon
            .and_then(|id| image_cache.resolve(id, image_store))
        {
            return Some(
                img(bitmap)
                    .w(size)
                    .h(size)
                    .object_fit(ObjectFit::Contain)
                    .flex_shrink_0()
                    .into_any_element(),
            );
        }
        return Some(
            IconView::new(role)
                .size(size)
                .color(color)
                .surface(IconSurface::Menu)
                .enabled(item.enabled)
                .into_any_element(),
        );
    }
    if !item.glyph.is_empty() {
        let glyph_color = item.glyph_color.map_or(color, core_color_to_rgba);
        return Some(
            div()
                .w(size)
                .h(size)
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .font_family(kr_ui::menu_row::menu_glyph_family(&item.glyph, theme))
                .text_size(size)
                .text_color(glyph_color)
                .child(SharedString::from(item.glyph.clone()))
                .into_any_element(),
        );
    }
    item.icon
        .and_then(|id| image_cache.resolve(id, image_store))
        .map(|bitmap| {
            img(bitmap)
                .w(size)
                .h(size)
                .object_fit(ObjectFit::Contain)
                .flex_shrink_0()
                .into_any_element()
        })
}

/// Renders an item's role icon only (`AppMenuPresenter::RoleIcon`, `app_menu.cpp:209-221`).
pub(super) fn render_role_icon(item: &MenuItem, size: Pixels, theme: &Theme) -> Option<AnyElement> {
    let role = map_icon_role(item.role_icon)?;
    let color = if item.enabled {
        theme.palette.text
    } else {
        theme.palette.menu_disabled
    };
    Some(
        IconView::new(role)
            .size(size)
            .color(color)
            .surface(IconSurface::Menu)
            .enabled(item.enabled)
            .into_any_element(),
    )
}

/// Site-info top header row (`app_menu.cpp:1020-1044`).
fn render_site_header(item: &MenuItem, on_action: &ActionCallback, theme: &Theme) -> AnyElement {
    let title = SharedString::from(item.label.clone());
    let close_label = t!("browser-tools-close-site-information");
    let hover = theme.palette.button_hover;
    let pressed = theme.palette.button_pressed;
    let radius = theme.resolve_radius(APP_MENU.row_radius);
    let on_close = Rc::clone(on_action);

    div()
        .w_full()
        .px(APP_MENU.row_padding_inline)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(SITE_DATA_MENU.gap)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_family(theme.typography.family.clone())
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(theme.scale_font(theme.typography.size))
                .line_height(gpui::relative(MENU_LINE_HEIGHT))
                .text_color(theme.palette.text)
                .child(title),
        )
        .child(
            div()
                .id("panel-site-info-close")
                .role(gpui::Role::Button)
                .aria_label(close_label)
                .w(SITE_DATA_MENU.status_icon_size)
                .h(SITE_DATA_MENU.status_icon_size)
                .flex_shrink_0()
                .rounded(radius)
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .active(move |s| s.bg(pressed))
                .on_click(move |_, window, cx| {
                    on_close(MenuRowAction::Dismiss, window, cx);
                })
                .child(
                    IconView::new(IconRole::Close)
                        .size(APP_MENU.icon_size)
                        .color(theme.palette.text)
                        .surface(IconSurface::Menu),
                ),
        )
        .into_any_element()
}

/// Submenu back button matching `app_menu.cpp:1045-1057`.
fn render_back_button(ctx: &mut PanelContext<'_>) -> AnyElement {
    let label = t!("navigation-back");
    let chevron = if ctx.rtl {
        IconRole::ChevronRight
    } else {
        IconRole::ChevronLeft
    };
    let (_, focused) = ctx.register_focus_target(true, MenuRowAction::NavigateBack);
    let theme = ctx.theme;
    let radius = theme.resolve_radius(APP_MENU.row_radius);
    let hover = theme.palette.button_hover;
    let pressed = theme.palette.button_pressed;
    let border_color = focus_ring_color(theme, focused, false);
    let on_action = Rc::clone(ctx.on_action);

    div()
        .id("panel-submenu-back")
        .role(gpui::Role::Button)
        .aria_label(label.clone())
        .w_full()
        .when(ctx.flags.app, |el| el.min_h(APP_MENU.app_row_min_height))
        .px(APP_MENU.row_padding_inline)
        .py(APP_MENU.row_padding_block)
        .mx(APP_MENU.row_margin_inline)
        .my(APP_MENU.row_margin_block)
        .rounded(radius)
        .border_1()
        .border_color(border_color)
        .flex()
        .flex_row()
        .items_center()
        .gap(APP_MENU.icon_gap)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(pressed))
        .on_click(move |_, window, cx| {
            on_action(MenuRowAction::NavigateBack, window, cx);
        })
        .child(
            IconView::new(chevron)
                .size(APP_MENU.icon_size)
                .color(theme.palette.text)
                .surface(IconSurface::Menu),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_family(theme.typography.family.clone())
                .text_size(theme.scale_font(theme.typography.size_small))
                .text_color(theme.palette.text)
                .when(ctx.flags.app, Styled::truncate)
                .child(label),
        )
        .into_any_element()
}

/// Submenu title below the back button (`app_menu.cpp:1058-1065`).
fn render_submenu_title(title: &str, theme: &Theme) -> AnyElement {
    div()
        .w_full()
        .px(APP_MENU.row_padding_inline)
        .py(APP_MENU.row_padding_block)
        .font_family(theme.typography.family.clone())
        .text_size(theme.scale_font(theme.typography.size))
        .text_color(theme.palette.text)
        .child(SharedString::from(title.to_owned()))
        .into_any_element()
}

/// Shortcut hint element matching `make_shortcut` (`app_menu.cpp:312-323`).
pub(super) fn render_shortcut_hint(text: SharedString, theme: &Theme) -> AnyElement {
    div()
        .flex_shrink_0()
        .font_family(theme.typography.shortcut_family.clone())
        .text_size(theme.scale_font(APP_MENU.shortcut_size))
        .text_color(theme.palette.text_muted)
        .child(text)
        .into_any_element()
}

/// Resolves the outline border width for translation callout/dropdown/footer buttons.
pub(super) fn translation_border_width() -> Pixels {
    TRANSLATION.border_width
}
