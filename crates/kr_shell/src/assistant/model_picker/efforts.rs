//! How much the chosen model reasons before it answers.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Role, Toggled, div};
use kr_ui::{ActiveTheme as _, tokens::model_picker::MODEL_PICKER};

use super::{ModelPicker, Spot, content::Effort, models::check};

impl ModelPicker {
    pub(super) fn render_efforts(&self, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let quiet = theme.search.description;
        let efforts = self.content.efforts.iter().enumerate();
        let rows = efforts
            .map(|(place, effort)| self.render_effort(place, effort, cx))
            .collect::<Vec<_>>();
        let none = rows.is_empty().then(|| {
            div()
                .p(MODEL_PICKER.row_padding)
                .text_color(quiet)
                .child(kr_i18n::t!("assistant-no-efforts"))
        });
        div()
            .flex_none()
            .w(MODEL_PICKER.efforts_width)
            .h_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .h(MODEL_PICKER.heading_height)
                    .mx(MODEL_PICKER.column_padding + MODEL_PICKER.row_padding)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(MODEL_PICKER.row_gap)
                    .border_b_1()
                    .border_color(theme.palette.separator)
                    .text_color(quiet)
                    .child(div().flex_none().child(kr_i18n::t!("assistant-effort")))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(self.content.model_name.clone()),
                    ),
            )
            .child(
                div()
                    .id("model-picker-efforts")
                    .role(Role::RadioGroup)
                    .aria_label(kr_i18n::t!("assistant-effort"))
                    .flex_1()
                    .min_h_0()
                    .p(MODEL_PICKER.column_padding)
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .children(rows)
                    .children(none),
            )
            .into_any_element()
    }

    fn render_effort(&self, place: usize, effort: &Effort, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let toggled = if effort.current {
            Toggled::True
        } else {
            Toggled::False
        };
        self.control(
            Spot::Effort(place),
            Role::RadioButton,
            effort.name.clone(),
            cx,
        )
        .aria_toggled(toggled)
        .flex_none()
        .w_full()
        .h(MODEL_PICKER.row_height)
        .px(MODEL_PICKER.row_padding)
        .flex()
        .items_center()
        .gap(MODEL_PICKER.row_gap)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(effort.name.clone()),
        )
        .when(effort.is_default, |row| {
            row.child(
                div()
                    .flex_none()
                    .text_size(theme.scale_font(theme.typography.size_small))
                    .text_color(theme.search.description)
                    .child(kr_i18n::t!("assistant-effort-default")),
            )
        })
        .when(effort.current, |row| row.child(check(cx)))
        .into_any_element()
    }
}
