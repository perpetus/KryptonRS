//! The search field, and the models under it.

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, Role, SharedString, div};
use kr_core::presentation::model_picker::PickerSource;
use kr_ui::{
    ActiveTheme as _, Icon, IconRole, IconSurface, IconView, tokens::model_picker::MODEL_PICKER,
};

use super::{ModelPicker, Spot, content::Model, keys::Zone};
use crate::assistant::menu_parts::search_row;

impl ModelPicker {
    pub(super) fn render_models(&self, cx: &Context<Self>) -> AnyElement {
        let models = self.content.models.iter().enumerate();
        let rows = models
            .map(|(place, model)| self.render_model(place, model, cx))
            .collect::<Vec<_>>();
        let empty = self.nothing_here(cx);
        let more = self.content.expandable.then(|| self.render_more(cx));
        div()
            .flex_none()
            .w(MODEL_PICKER.models_width)
            .h_full()
            .flex()
            .flex_col()
            .child(self.render_search(cx))
            .child(
                div()
                    .id("model-picker-models")
                    .role(Role::ListBox)
                    .aria_label(kr_i18n::t!("assistant-model"))
                    .flex_1()
                    .min_h_0()
                    .p(MODEL_PICKER.column_padding)
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows)
                    .children(more)
                    .children(empty),
            )
            .into_any_element()
    }

    fn render_search(&self, cx: &Context<Self>) -> Div {
        let field = div()
            .id("model-picker-search-field")
            .capture_any_mouse_down(cx.listener(|picker, _, window, cx| {
                picker.enter(Zone::Models, window, cx);
            }))
            .child(self.search.clone());
        search_row(field, self.zone == Zone::Models, cx)
    }

    fn render_model(&self, place: usize, model: &Model, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let spot = Spot::Model(place);
        let lit = self.lit == Some(spot);
        self.control(spot, Role::ListBoxOption, model.name.clone(), cx)
            .aria_selected(model.current)
            .flex_none()
            .w_full()
            .h(MODEL_PICKER.row_height)
            .px(MODEL_PICKER.row_padding)
            .flex()
            .items_center()
            .gap(MODEL_PICKER.row_gap)
            .child(model.tile.render(MODEL_PICKER.model_tile, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(MODEL_PICKER.row_gap)
                    .child(div().truncate().child(model.name.clone()))
                    .when(model.current, |name| name.child(check(cx))),
            )
            .when(lit || model.favorite, |row| {
                row.child(Self::render_star(place, model, cx))
            })
            .children(model.shortcut.clone().map(|text| {
                div()
                    .flex_none()
                    .px(MODEL_PICKER.key_padding)
                    .rounded(theme.resolve_radius(MODEL_PICKER.key_radius))
                    .bg(theme.palette.button_hover)
                    .text_size(theme.scale_font(theme.typography.size_small))
                    .text_color(theme.search.description)
                    .child(text)
            }))
            .into_any_element()
    }

    /// Keeps the model among the favourites, or takes it out.
    fn render_star(place: usize, model: &Model, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let name = model.name.as_ref();
        let (icon, label, color) = if model.favorite {
            (
                Icon::Standalone("star-filled"),
                kr_i18n::t!("assistant-favorite-remove", model = name),
                theme.accent,
            )
        } else {
            (
                Icon::Role(IconRole::Star),
                kr_i18n::t!("assistant-favorite-add", model = name),
                theme.search.description,
            )
        };
        div()
            .id(("model-picker-star", place))
            .role(Role::Button)
            .aria_label(label)
            .flex_none()
            .p(MODEL_PICKER.key_padding / 2.0)
            .rounded(theme.resolve_radius(MODEL_PICKER.key_radius))
            .hover(|star| star.bg(theme.palette.button_hover))
            .on_click(cx.listener(move |picker, _, _, cx| {
                picker.keep_favorite(place, cx);
                cx.stop_propagation();
            }))
            .child(
                IconView::new(icon)
                    .size(MODEL_PICKER.icon_size)
                    .color(color)
                    .surface(IconSurface::Menu),
            )
            .into_any_element()
    }

    fn render_more(&self, cx: &Context<Self>) -> AnyElement {
        let text = if self.view.expanded {
            kr_i18n::t!("assistant-show-fewer-models")
        } else {
            kr_i18n::t!("assistant-show-more-models")
        };
        self.control(Spot::More, Role::Button, text.clone(), cx)
            .aria_expanded(self.view.expanded)
            .flex_none()
            .w_full()
            .h(MODEL_PICKER.row_height)
            .px(MODEL_PICKER.row_padding)
            .flex()
            .items_center()
            .text_color(cx.theme().search.description)
            .child(text)
            .into_any_element()
    }

    /// Says why the list is empty.
    fn nothing_here(&self, cx: &App) -> Option<AnyElement> {
        if !self.content.models.is_empty() {
            return None;
        }
        let text: SharedString = if self.searching() {
            kr_i18n::t!("assistant-no-models")
        } else if self.view.source == PickerSource::Favorites {
            kr_i18n::t!("assistant-no-favorites")
        } else {
            return None;
        };
        let note = div()
            .id("model-picker-empty")
            .role(Role::Status)
            .aria_label(text.clone())
            .p(MODEL_PICKER.row_padding)
            .text_color(cx.theme().search.description)
            .child(text);
        Some(note.into_any_element())
    }
}

/// The mark of the choice in use.
pub(super) fn check(cx: &App) -> AnyElement {
    div()
        .flex_none()
        .child(
            IconView::new(Icon::Role(IconRole::Check))
                .size(MODEL_PICKER.check_size)
                .color(cx.theme().accent)
                .surface(IconSurface::Menu),
        )
        .into_any_element()
}
