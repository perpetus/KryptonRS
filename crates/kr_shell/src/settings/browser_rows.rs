//! Shared helpers for browser-owned Settings rows: managed notice, pending
//! indicator, error banner, and hyperlink action rows (`settings_browser.cpp`).

use gpui::prelude::*;
use gpui::{AnyElement, App, ClickEvent, Role, SharedString, Window, div, px};
use kr_core::{
    model::browser_settings::SettingsAction, presentation::settings::text::SettingsLabel,
};
use kr_ui::{ActiveTheme as _, SettingsRow, tokens::settings::SETTINGS};

use super::style::SettingsStyle;

/// Builds a hyperlink-style action row that opens a browser-owned settings page
/// or triggers a host action (`settings_browser.cpp`).
#[expect(
    clippy::too_many_arguments,
    reason = "row descriptor includes id, label, action state, palette, and click callback"
)]
pub(crate) fn action_row(
    id: impl Into<SharedString>,
    label: SettingsLabel,
    description: Option<SettingsLabel>,
    action: SettingsAction,
    enabled: bool,
    pending: bool,
    style: SettingsStyle,
    on_invoke: impl Fn(SettingsAction, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let id_str: SharedString = id.into();
    let title = kr_i18n::text(label.fluent_id());
    let desc = if pending {
        Some(kr_i18n::t!("settings-pending"))
    } else {
        description.map(|d| kr_i18n::text(d.fluent_id()))
    };
    let btn_label = kr_i18n::t!("settings-browser-settings");
    let hover_bg = cx.theme().palette.button_hover;
    let button = div()
        .id(SharedString::from(format!("{id_str}-btn")))
        .role(Role::Button)
        .aria_label(title.clone())
        .flex_none()
        .min_h(SETTINGS.button_min_height)
        .px(SETTINGS.button_padding_inline)
        .py(SETTINGS.button_padding_block)
        .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
        .border(SETTINGS.border_width)
        .border_color(style.border)
        .bg(style.surface)
        .flex()
        .items_center()
        .justify_center()
        .text_size(cx.theme().scale_font(SETTINGS.body_size))
        .text_color(style.foreground)
        .when(!enabled || pending, |el| el.opacity(0.45))
        .when(enabled && !pending, |el| {
            el.cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .active(move |s| s.opacity(0.85))
                .on_click(move |_: &ClickEvent, window, cx| {
                    on_invoke(action, window, cx);
                })
        })
        .child(btn_label);

    SettingsRow::new(title, style.foreground, style.secondary)
        .when_some(desc, SettingsRow::description)
        .control(button)
        .into_any_element()
}

/// Renders the inline error banner shown when the last browser settings edit or
/// action failed (`settings_window.cpp` InfoBar).
pub(crate) fn error_banner(style: SettingsStyle, cx: &App) -> AnyElement {
    let message = kr_i18n::t!("settings-error");
    let border = if style.high_contrast {
        style.border
    } else {
        kr_ui::color::argb(0xFFCC_3333)
    };
    let bg = if style.high_contrast {
        style.surface
    } else if style.dark {
        kr_ui::color::argb(0x33CC_3333)
    } else {
        kr_ui::color::argb(0x1ACC_3333)
    };
    div()
        .w_full()
        .px(SETTINGS.row_inset)
        .py(px(10.0))
        .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
        .border(SETTINGS.border_width)
        .border_color(border)
        .bg(bg)
        .text_size(cx.theme().scale_font(SETTINGS.description_size))
        .text_color(style.foreground)
        .child(message)
        .into_any_element()
}
