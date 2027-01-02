//! The strip of providers, with the user's favourites above them.

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Role, SharedString, Toggled, div, px};
use kr_core::presentation::model_picker::PickerSource;
use kr_ui::{
    ActiveTheme as _, Icon, IconRole, IconSurface, IconView, tokens::model_picker::MODEL_PICKER,
};

use super::{ModelPicker, Spot};

fn glyph(icon: Icon, cx: &App) -> AnyElement {
    IconView::new(icon)
        .size(MODEL_PICKER.icon_size)
        .color(cx.theme().palette.text)
        .surface(IconSurface::Menu)
        .into_any_element()
}

impl ModelPicker {
    pub(super) fn render_providers(&self, cx: &Context<Self>) -> AnyElement {
        let searching = self.searching();
        let chosen = |source: PickerSource| !searching && self.view.source == source;
        let providers = self.content.providers.iter().enumerate();
        let rows = providers.map(|(place, row)| {
            let tile = div()
                .when(!row.offered, |tile| {
                    tile.opacity(MODEL_PICKER.unavailable_opacity)
                })
                .child(row.tile.render(MODEL_PICKER.provider_tile, cx));
            self.source(
                Spot::Provider(place),
                row.name.clone(),
                Some(chosen(PickerSource::Provider(row.id))),
                tile.into_any_element(),
                cx,
            )
        });
        let star = Icon::Standalone("star-filled");
        div()
            .flex_none()
            .w(MODEL_PICKER.providers_width)
            .h_full()
            .py(MODEL_PICKER.column_padding)
            .flex()
            .flex_col()
            .items_center()
            .gap(MODEL_PICKER.provider_gap)
            .child(self.source(
                Spot::Favorites,
                kr_i18n::t!("assistant-favorites"),
                Some(chosen(PickerSource::Favorites)),
                glyph(star, cx),
                cx,
            ))
            .child(Self::line(cx).w_full().h(px(1.0)))
            .child(
                div()
                    .id("model-picker-providers")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(MODEL_PICKER.provider_gap)
                    .overflow_y_scroll()
                    .children(rows),
            )
            .child(self.source(
                Spot::AddProvider,
                kr_i18n::t!("assistant-add-provider"),
                None,
                glyph(Icon::Role(IconRole::Add), cx),
                cx,
            ))
            .into_any_element()
    }

    /// One button of the strip. A bar at the strip's edge marks the chosen one.
    fn source(
        &self,
        spot: Spot,
        label: SharedString,
        chosen: Option<bool>,
        content: AnyElement,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let button = self
            .control(spot, Role::Button, label, cx)
            .when_some(chosen, |button, chosen| {
                button.aria_toggled(if chosen {
                    Toggled::True
                } else {
                    Toggled::False
                })
            })
            .size(MODEL_PICKER.provider_size)
            .flex()
            .items_center()
            .justify_center()
            .child(content);
        div()
            .relative()
            .flex_none()
            .w_full()
            .flex()
            .justify_center()
            .child(button)
            .when(chosen == Some(true), |row| {
                row.child(
                    div()
                        .absolute()
                        .right_0()
                        .top((MODEL_PICKER.provider_size - MODEL_PICKER.mark_height) / 2.0)
                        .w(MODEL_PICKER.mark_width)
                        .h(MODEL_PICKER.mark_height)
                        .rounded(MODEL_PICKER.mark_width / 2.0)
                        .bg(theme.accent),
                )
            })
            .into_any_element()
    }
}
