//! The round icon of a row that turns something on or off.
//!
//! Clicking the row flips it, so the icon shows the state: filled with the
//! accent colour while on, a plain pill while off.

use std::cell::Cell;

use gpui::prelude::*;
use gpui::{Animation, AnimationExt as _, AnyElement, App, ElementId, Rgba, Window, div};
use kr_core::model::menu::MenuItem;
use kr_ui::{
    ActiveTheme as _, IconSurface, IconView,
    tokens::{
        menus::{APP_MENU, SITE_DATA_MENU},
        motion::curves,
    },
};

use super::{PanelContext, resolve_item_icon};
use crate::menu::rows::map_icon_role;

/// The two drawings of a state row's icon, one above the other so a change
/// fades between them.
#[derive(IntoElement)]
pub(super) struct StateIcon {
    id: ElementId,
    on: bool,
    /// Dims the filled icon of a row that can't be changed; the row dims the rest.
    dim: bool,
    off_icon: Option<AnyElement>,
    on_icon: Option<AnyElement>,
}

impl StateIcon {
    /// `off_icon` is the row's usual icon.
    pub(super) fn new(
        item: &MenuItem,
        off_icon: Option<AnyElement>,
        ctx: &PanelContext<'_>,
    ) -> Self {
        let ink = ctx.theme.accent_ink();
        let on_icon = match map_icon_role(item.role_icon) {
            // Accent details would vanish on the accent colour.
            Some(role) if item.icon.is_none() => Some(
                IconView::new(role)
                    .size(APP_MENU.icon_size)
                    .color(ink)
                    .two_tone(false)
                    .surface(IconSurface::Menu)
                    .into_any_element(),
            ),
            _ => resolve_item_icon(item, APP_MENU.icon_size, ink, ctx.images, ctx.theme),
        };
        Self {
            id: ("panel-state-icon", item.command_id.cast_unsigned()).into(),
            on: item.checked,
            dim: !item.enabled && item.role_icon.is_some(),
            off_icon,
            on_icon,
        }
    }
}

impl RenderOnce for StateIcon {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let on = self.on;
        // The state a row opens with isn't a change.
        let shown = window.use_keyed_state(self.id.clone(), cx, |_, _| {
            (Cell::new(on), Cell::new(false))
        });
        let (opened_with, changed) = shown.read(cx);
        if on != opened_with.get() {
            changed.set(true);
        }
        let animate = changed.get() && cx.theme().animations_enabled(cx);

        let theme = cx.theme();
        let filled = circle(theme.accent, self.on_icon).absolute().inset_0();
        let filled = if animate {
            filled
                .with_animation(
                    if on { "fill" } else { "clear" },
                    Animation::new(theme.duration(167.0))
                        .with_easing(curves::ICON_PACK_SWAP.easing()),
                    move |el, delta| el.opacity(if on { delta } else { 1.0 - delta }),
                )
                .into_any_element()
        } else {
            filled
                .opacity(if on { 1.0 } else { 0.0 })
                .into_any_element()
        };
        let disabled_opacity = theme.sizes.app_menu.disabled_opacity;

        div()
            .id(self.id)
            .relative()
            .flex_shrink_0()
            .when(self.dim && on, |el| el.opacity(disabled_opacity))
            .child(circle(theme.palette.pill, self.off_icon))
            .child(filled)
    }
}

/// A status row's round icon.
pub(super) fn circle(fill: Rgba, icon: Option<AnyElement>) -> gpui::Div {
    div()
        .size(SITE_DATA_MENU.status_icon_size)
        .flex_shrink_0()
        .rounded(SITE_DATA_MENU.status_icon_size / 2.0)
        .bg(fill)
        .flex()
        .items_center()
        .justify_center()
        .when_some(icon, ParentElement::child)
}
