//! Reusable context-menu and app-menu row elements (ported from
//! `menu_item_style.cpp:25-217` and `tokens/menus.rs`).

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    App, ClickEvent, ElementId, IntoElement, ObjectFit, RenderImage, RenderOnce, Rgba, Role,
    SharedString, Window, div, img, px,
};

use crate::ActiveTheme as _;
use crate::color::with_opacity;
use crate::icon::{Icon, IconRole, IconSurface, IconView};
use crate::layout_rounding::round_layout;
use crate::tokens::menus::{CONTEXT_MENU, MenuDensity};

/// Click callback fired when an enabled menu row is activated.
type MenuClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Hover callback fired when the pointer enters or leaves a menu row.
type MenuHoverHandler = Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>;

/// Selects the icon font for a single BMP symbol and the text font for
/// workspace names and emoji, as in the native menu presenter.
#[must_use]
pub fn menu_glyph_family(glyph: &str, theme: &crate::Theme) -> SharedString {
    let mut chars = glyph.chars();
    if matches!(
        (chars.next(), chars.next()),
        (Some('\u{E000}'..='\u{F8FF}'), None)
    ) {
        theme.typography.icon_family.clone()
    } else {
        theme.typography.family.clone()
    }
}

/// Structural variant of a [`MenuRow`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuRowKind {
    /// Ordinary command item (no check placeholder, matching
    /// `menu_item_style.cpp:177-180`).
    #[default]
    Action,
    /// Checkable toggle item reserving the trailing checkmark column
    /// (`menu_item_style.cpp:175-176`).
    Toggle { checked: bool },
    /// Submenu item showing a trailing chevron (`menu_item_style.cpp:173-174`).
    Submenu { open: bool },
}

/// Reusable styled menu item row with optional leading icon, shortcut hint,
/// checkmark / submenu chevron, and full density metrics (`menu_item_style.cpp`).
#[derive(IntoElement)]
pub struct MenuRow {
    id: ElementId,
    label: SharedString,
    icon: Option<Icon>,
    bitmap: Option<Arc<RenderImage>>,
    svg_asset: Option<&'static str>,
    glyph: Option<(SharedString, Option<Rgba>)>,
    reserve_icon_slot: bool,
    shortcut: Option<SharedString>,
    kind: MenuRowKind,
    enabled: bool,
    selected: bool,
    density_override: Option<MenuDensity>,
    on_click: Option<MenuClickHandler>,
    on_hover: Option<MenuHoverHandler>,
}

impl MenuRow {
    /// Creates a menu command row with a stable `id` and localized `label`.
    #[must_use]
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            bitmap: None,
            svg_asset: None,
            glyph: None,
            reserve_icon_slot: false,
            shortcut: None,
            kind: MenuRowKind::Action,
            enabled: true,
            selected: false,
            density_override: None,
            on_click: None,
            on_hover: None,
        }
    }

    /// Adds a leading vector icon (rendered on [`IconSurface::Menu`]).
    #[must_use]
    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Adds a leading raster image icon (for favicons or profile artwork).
    #[must_use]
    pub fn bitmap(mut self, image: Arc<RenderImage>) -> Self {
        self.bitmap = Some(image);
        self
    }

    /// Adds a leading SVG from the application's embedded assets.
    #[must_use]
    pub const fn svg_asset(mut self, path: &'static str) -> Self {
        self.svg_asset = Some(path);
        self
    }

    /// Adds a leading Unicode glyph with an optional override colour.
    #[must_use]
    pub fn glyph(mut self, glyph: impl Into<SharedString>, color: Option<Rgba>) -> Self {
        self.glyph = Some((glyph.into(), color));
        self
    }

    /// Reserves the icon column width even when this row has no icon, so
    /// sibling labels stay aligned (`CheckPlaceholderStates` in
    /// `menu_item_style.cpp:97-108`).
    #[must_use]
    pub fn reserve_icon_slot(mut self, reserve: bool) -> Self {
        self.reserve_icon_slot = reserve;
        self
    }

    /// Displays a right-aligned keyboard accelerator label
    /// (`menu_item_style.cpp:148-166`).
    #[must_use]
    pub fn shortcut(mut self, shortcut: impl Into<SharedString>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    /// Configures this row as a toggle item with `checked` state.
    #[must_use]
    pub fn toggle(mut self, checked: bool) -> Self {
        self.kind = MenuRowKind::Toggle { checked };
        self
    }

    /// Configures this row as a submenu trigger with optional `open` highlight.
    #[must_use]
    pub fn submenu(mut self, open: bool) -> Self {
        self.kind = MenuRowKind::Submenu { open };
        self
    }

    /// Enables or disables the row. Disabled rows use `palette.menu_disabled`
    /// and suppress hover/click/two-tone accents (`menu_item_style.cpp:90-95`).
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Highlights the row as keyboard-focused/selected.
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Overrides the theme's active [`MenuDensity`].
    #[must_use]
    pub fn density(mut self, density: MenuDensity) -> Self {
        self.density_override = Some(density);
        self
    }

    /// Registers the click handler (invoked only while enabled).
    #[must_use]
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    /// Registers a pointer-hover handler (`true` on enter, `false` on leave).
    #[must_use]
    pub fn on_hover(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for MenuRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Icons keep the ink they are given, so a look that turns it over on
        // the highlight draws the row again when the pointer enters.
        let hover =
            cx.theme().menu_highlight().ink.map(|_| {
                window.use_keyed_state((self.id.clone(), "menu-row-hover"), cx, |_, _| false)
            });
        let hovered = hover.as_ref().is_some_and(|hover| *hover.read(cx));
        let theme = cx.theme();
        let density = self
            .density_override
            .unwrap_or(theme.customization.menu_density);
        let metrics = theme.menu_metrics_at(density);
        let highlight = theme.menu_highlight();
        let row_radius = theme.resolve_radius(theme.sizes.app_menu.row_radius);
        let submenu_open = matches!(self.kind, MenuRowKind::Submenu { open: true });
        let highlighted = (submenu_open || self.selected) && self.enabled;
        let highlight_ink = highlight
            .ink
            .filter(|_| highlighted || (hovered && self.enabled));
        let ink = if let Some(ink) = highlight_ink {
            ink
        } else if self.enabled {
            theme.palette.text
        } else {
            theme.palette.menu_disabled
        };
        let shortcut_family = theme.typography.shortcut_family.clone();
        let shortcut_color = if self.enabled {
            with_opacity(ink, ink.a * theme.sizes.app_menu.accelerator_opacity)
        } else {
            theme.palette.menu_disabled
        };
        let font_size = theme.scale_font(metrics.font_size);
        let show_icon_slot = self.icon.is_some()
            || self.bitmap.is_some()
            || self.svg_asset.is_some()
            || self.glyph.is_some()
            || self.reserve_icon_slot;

        div()
            .id(self.id)
            .role(Role::MenuItem)
            .aria_label(self.label.clone())
            .self_stretch()
            .h(metrics.row_height(font_size))
            .flex_none()
            .mx(metrics.row_margin_inline)
            .my(metrics.row_margin_block)
            .px(metrics.row_padding_inline)
            .pt(metrics.row_padding_top)
            .pb(metrics.row_padding_bottom)
            .rounded(row_radius)
            .flex()
            .flex_row()
            .items_center()
            .font_family(theme.typography.family.clone())
            .text_size(font_size)
            .text_color(ink)
            .when_some(highlight.outline, |el, _| {
                el.border_1()
                    .border_color(gpui::transparent_black())
                    .px(metrics.row_padding_inline - px(1.0))
            })
            .when(highlighted, |el| {
                el.bg(highlight.hover)
                    .when_some(highlight.outline, Styled::border_color)
            })
            .when(self.enabled, |el| {
                el.hover(move |style| {
                    let style = style.bg(highlight.hover);
                    match highlight.outline {
                        Some(outline) => style.border_color(outline),
                        None => style,
                    }
                })
                .active(move |style| style.bg(highlight.pressed))
            })
            .when(self.enabled, |el| {
                el.when_some(self.on_click, |el, handler| el.on_click(handler))
            })
            .map(|el| match (self.on_hover, hover) {
                (None, None) => el,
                (Some(handler), None) => el.on_hover(handler),
                (handler, Some(hover)) => el.on_hover(move |over, window, cx| {
                    hover.update(cx, |hovered, cx| {
                        *hovered = *over;
                        cx.notify();
                    });
                    if let Some(handler) = &handler {
                        handler(over, window, cx);
                    }
                }),
            })
            .when(show_icon_slot, |el| {
                el.child(
                    div()
                        .flex_none()
                        .size(metrics.icon_size)
                        .mr(metrics.icon_gap)
                        .flex()
                        .items_center()
                        .justify_center()
                        .when_some(self.bitmap, |slot, image| {
                            slot.child(
                                img(image)
                                    .size(metrics.icon_size)
                                    .object_fit(ObjectFit::Contain)
                                    .when(!self.enabled, |el| {
                                        el.opacity(theme.sizes.app_menu.disabled_opacity)
                                    }),
                            )
                        })
                        .when_some(self.svg_asset, |slot, path| {
                            slot.child(
                                gpui::svg()
                                    .path(path)
                                    .size(metrics.icon_size)
                                    .text_color(ink),
                            )
                        })
                        .when_some(self.glyph, |slot, (glyph, color)| {
                            slot.child(
                                div()
                                    .font_family(menu_glyph_family(&glyph, theme))
                                    .text_size(metrics.icon_size)
                                    .text_color(if self.enabled {
                                        color.unwrap_or(ink)
                                    } else {
                                        ink
                                    })
                                    .child(glyph),
                            )
                        })
                        .when_some(self.icon, |slot, icon| {
                            slot.child(
                                IconView::new(icon)
                                    .size(metrics.icon_size)
                                    .color(ink)
                                    .surface(IconSurface::Menu)
                                    .enabled(self.enabled),
                            )
                        }),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(self.label),
            )
            .when_some(self.shortcut, |el, shortcut| {
                el.child(
                    div()
                        .flex_none()
                        .ml(CONTEXT_MENU.shortcut_leading_gap)
                        .mr(CONTEXT_MENU.shortcut_trailing_gap)
                        .font_family(shortcut_family)
                        .text_size(font_size)
                        .text_color(shortcut_color)
                        .child(shortcut),
                )
            })
            .when_some(
                match self.kind {
                    MenuRowKind::Action => None,
                    MenuRowKind::Toggle { checked } => {
                        Some((IconRole::Check, metrics.icon_gap, checked))
                    }
                    MenuRowKind::Submenu { .. } => {
                        Some((IconRole::ChevronRight, CONTEXT_MENU.submenu_arrow_gap, true))
                    }
                },
                |el, (role, gap, visible)| {
                    el.child(
                        div()
                            .flex_none()
                            .ml(gap)
                            .size(metrics.icon_size)
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(!visible, |mark| mark.opacity(0.0))
                            .child(
                                IconView::new(role)
                                    .size(metrics.icon_size)
                                    .color(ink)
                                    .surface(IconSurface::Menu)
                                    .enabled(self.enabled)
                                    .two_tone(false),
                            ),
                    )
                },
            )
    }
}

/// Horizontal hairline divider between menu groups
/// (`SetMenuSeparatorResources` in `menu_item_style.cpp:37-42`).
#[derive(IntoElement)]
pub struct MenuSeparator {
    density_override: Option<MenuDensity>,
}

impl MenuSeparator {
    /// Creates a menu separator using the theme's active [`MenuDensity`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            density_override: None,
        }
    }

    /// Overrides the theme's active [`MenuDensity`].
    #[must_use]
    pub const fn density(mut self, density: MenuDensity) -> Self {
        self.density_override = Some(density);
        self
    }
}

impl Default for MenuSeparator {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOnce for MenuSeparator {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let metrics = theme.menu_metrics_at(
            self.density_override
                .unwrap_or(theme.customization.menu_density),
        );
        div()
            .flex_none()
            .w_full()
            .px(metrics.separator_padding_inline)
            .py(metrics.separator_padding_block)
            .child(
                div()
                    .w_full()
                    .h(round_layout(px(1.0), window))
                    .bg(theme.menu.separator),
            )
    }
}

/// Non-interactive muted section label inside a menu.
#[derive(IntoElement)]
pub struct MenuSectionHeader {
    label: SharedString,
    density_override: Option<MenuDensity>,
}

impl MenuSectionHeader {
    /// Creates a section heading with localized `label`.
    #[must_use]
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            density_override: None,
        }
    }

    /// Overrides the theme's active [`MenuDensity`].
    #[must_use]
    pub const fn density(mut self, density: MenuDensity) -> Self {
        self.density_override = Some(density);
        self
    }
}

impl RenderOnce for MenuSectionHeader {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let metrics = theme.menu_metrics_at(
            self.density_override
                .unwrap_or(theme.customization.menu_density),
        );
        div()
            .w_full()
            .px(metrics.row_padding_inline)
            .pt(px(6.0))
            .pb(px(2.0))
            .font_family(theme.typography.family.clone())
            .text_size(theme.scale_font(theme.typography.size_small))
            .text_color(theme.palette.text_muted)
            .child(self.label)
    }
}
