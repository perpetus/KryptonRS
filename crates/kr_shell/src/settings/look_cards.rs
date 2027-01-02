//! The Look row at the start of Appearance › Theme: a card for each look, with
//! a small window drawn in it.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, Role, SharedString, div};
use kr_core::{
    model::ui_text::settings::SettingsText, presentation::settings::appearance::SETTINGS_LOOKS,
    state::settings_state::SettingsState,
};
use kr_ui::{
    LookPreview, RadioCard, SettingsRow, Spacing,
    tokens::{look_preview::LOOK_PREVIEW, settings::APPEARANCE_CONTROLS},
};

use super::{appearance_options::AppearanceCallbacks, style::SettingsStyle};
use crate::appearance_sync::theme_look;

/// Renders the row's label over its cards.
pub(crate) fn look_row(
    state: &SettingsState,
    style: SettingsStyle,
    cb: &AppearanceCallbacks,
) -> AnyElement {
    let chosen = state.look_choice();
    let label = kr_i18n::text(SettingsText::InterfaceLook.fluent_id());
    let cards = SETTINGS_LOOKS.map(|(look, text)| {
        let on_look = Rc::clone(&cb.on_look);
        RadioCard::new(
            SharedString::new_static(text.fluent_id()),
            kr_i18n::text(text.fluent_id()),
            look == chosen && !state.using_plugin_look(),
        )
        .height(None)
        .padding(Spacing::KRYPTON.tab_padding)
        .max_width(LOOK_PREVIEW.card_width)
        .surface_color(style.surface)
        .border_color(style.border)
        .selected_border_color(style.accent)
        .text_color(style.foreground)
        .secondary_color(style.secondary)
        .preview(LookPreview::new(
            theme_look(look.resolve(state.system_look())),
            theme_look(state.system_look()),
        ))
        .on_select(move |window, cx| on_look(look, window, cx))
    });
    div()
        .w_full()
        .flex()
        .flex_col()
        .child(
            SettingsRow::new(label.clone(), style.foreground, style.secondary)
                .description(kr_i18n::text(SettingsText::InterfaceLookHelp.fluent_id())),
        )
        .child(
            div()
                .id("settings-look")
                .role(Role::RadioGroup)
                .aria_label(label)
                .w_full()
                .px(style.row_inset)
                .pb(style.row_inset)
                .flex()
                .gap(APPEARANCE_CONTROLS.card_gap)
                .children(cards),
        )
        .into_any_element()
}
