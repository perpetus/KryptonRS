//! The menu's foot: the button that hands the question to another program, and
//! the one for what chats may do by themselves, with the list above it.

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Role, SharedString, Toggled, Window, div};
use kr_core::model::agent_permissions::PermissionLevel;
use kr_ui::{
    ActiveTheme as _, Icon, IconRole, IconSurface, IconView,
    tokens::{engine_menu::ENGINE_MENU, model_picker::MODEL_PICKER},
};

use super::{ModelPicker, Spot, keys::Zone, models::check};
use crate::assistant::permission_text::{level_help, level_name};

const fn level_icon(level: PermissionLevel) -> Icon {
    match level {
        PermissionLevel::ReadOnly => Icon::Role(IconRole::Lock),
        PermissionLevel::AskFirst => Icon::Role(IconRole::Edit),
        PermissionLevel::Auto => Icon::Role(IconRole::ShieldCheckmark),
        PermissionLevel::FullAccess => Icon::Standalone("shield-off"),
    }
}

impl ModelPicker {
    pub(super) fn show_levels(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.levels_open, open) == open {
            return;
        }
        // After a click the keyboard goes back to the search.
        let stay = open || window.last_input_was_keyboard();
        let zone = if stay {
            Zone::Permissions
        } else {
            Zone::Models
        };
        self.enter(zone, window, cx);
        if open {
            let current = self.content.level;
            let place = PermissionLevel::ALL
                .iter()
                .position(|level| Some(*level) == current);
            self.lit = place.map(Spot::Level);
        } else {
            self.lit = None;
        }
        cx.notify();
    }

    pub(super) fn render_footer(&self, level: PermissionLevel, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let name = level_name(level);
        let label = kr_i18n::t!("assistant-permissions-current", level = name.as_ref());
        let button = |spot: Spot, label: SharedString| {
            self.control(spot, Role::Button, label, cx)
                .h(MODEL_PICKER.footer_height - MODEL_PICKER.column_padding * 2.0)
                .px(MODEL_PICKER.row_padding)
                .flex()
                .items_center()
                .gap(MODEL_PICKER.row_gap)
                .text_color(theme.search.description)
        };
        let hand_over = kr_i18n::t!("assistant-hand-over-to");
        div()
            .w_full()
            .h(MODEL_PICKER.footer_height)
            .px(MODEL_PICKER.column_padding)
            .flex()
            .items_center()
            .justify_between()
            .child(
                button(Spot::HandOver, hand_over.clone())
                    .child(
                        IconView::new(Icon::Role(IconRole::Terminal))
                            .size(MODEL_PICKER.icon_size)
                            .color(theme.palette.text)
                            .surface(IconSurface::Menu),
                    )
                    .child(hand_over),
            )
            .child(
                button(Spot::Permissions, label)
                    .aria_expanded(self.levels_open)
                    .child(icon(level, cx))
                    .child(name)
                    .child(
                        IconView::new(Icon::Role(IconRole::ChevronDown))
                            .size(ENGINE_MENU.chevron_size)
                            .color(theme.search.description)
                            .surface(IconSurface::Menu)
                            .rotation(gpui::radians(std::f32::consts::PI)),
                    ),
            )
            .into_any_element()
    }

    /// The list over the menu. A press beside it closes only the list.
    pub(super) fn render_levels(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let current = self.content.level.filter(|_| self.levels_open)?;
        let theme = cx.theme();
        let radius = theme.resolve_radius(theme.sizes.menu.radius);
        let rows = PermissionLevel::ALL
            .iter()
            .enumerate()
            .map(|(place, level)| self.render_level(place, *level, *level == current, cx));
        let list = div()
            .id("model-picker-levels")
            .role(Role::RadioGroup)
            .aria_label(kr_i18n::t!("assistant-permissions"))
            .occlude()
            .absolute()
            .right(MODEL_PICKER.column_padding)
            .bottom(MODEL_PICKER.footer_height)
            .w(MODEL_PICKER.levels_width)
            .p(MODEL_PICKER.levels_padding)
            .flex()
            .flex_col()
            .rounded(radius)
            .border_1()
            .border_color(theme.menu.border)
            .bg(theme.menu.background)
            .shadow_lg()
            .children(rows);
        Some(
            div()
                .id("model-picker-levels-outside")
                .occlude()
                .absolute()
                .inset_0()
                .on_click(cx.listener(|picker, _, window, cx| {
                    picker.show_levels(false, window, cx);
                    cx.stop_propagation();
                }))
                .child(list)
                .into_any_element(),
        )
    }

    fn render_level(
        &self,
        place: usize,
        level: PermissionLevel,
        current: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (name, help): (SharedString, SharedString) = (level_name(level), level_help(level));
        let toggled = if current {
            Toggled::True
        } else {
            Toggled::False
        };
        self.control(Spot::Level(place), Role::RadioButton, name.clone(), cx)
            .aria_toggled(toggled)
            .flex_none()
            .w_full()
            .h(MODEL_PICKER.level_height)
            .px(MODEL_PICKER.row_padding)
            .flex()
            .items_center()
            .gap(MODEL_PICKER.row_padding)
            .child(icon(level, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().truncate().child(name))
                    .child(
                        div()
                            .truncate()
                            .text_size(theme.scale_font(theme.typography.size_small))
                            .text_color(theme.search.description)
                            .child(help),
                    ),
            )
            .when(current, |row| row.child(check(cx)))
            .into_any_element()
    }
}

fn icon(level: PermissionLevel, cx: &App) -> AnyElement {
    div()
        .flex_none()
        .child(
            IconView::new(level_icon(level))
                .size(MODEL_PICKER.icon_size)
                .color(cx.theme().palette.text)
                .surface(IconSurface::Menu),
        )
        .into_any_element()
}
