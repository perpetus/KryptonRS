//! Settings Browser icon page: 11 app-icon preview cards in a responsive grid
//! (`settings_browser_icons.cpp:1-298`).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, FontWeight, KeyDownEvent, Pixels, Role, SharedString, div, img, px,
};
use kr_core::{
    model::appearance::{AppearanceEdit, BrowserIcon},
    presentation::settings::pages::SettingsPanel,
};
use kr_ui::{
    ActiveTheme as _,
    tokens::settings::{SETTINGS, SETTINGS_BROWSER_ICON},
};

use super::{appearance_options::AppearanceEditHandler, style::SettingsStyle};

const BROWSER_ICONS: [(BrowserIcon, &str, &str); 11] = [
    (
        BrowserIcon::Default,
        "browser-icons/default.png",
        "settings-browser-icon-default",
    ),
    (
        BrowserIcon::ClassicBlue,
        "browser-icons/classic_blue.png",
        "settings-browser-icon-classic-blue",
    ),
    (
        BrowserIcon::BlackGold,
        "browser-icons/black_gold.png",
        "settings-browser-icon-black-gold",
    ),
    (
        BrowserIcon::IridescentPearl,
        "browser-icons/iridescent_pearl.png",
        "settings-browser-icon-iridescent-pearl",
    ),
    (
        BrowserIcon::NeonPurple,
        "browser-icons/neon_purple.png",
        "settings-browser-icon-neon-purple",
    ),
    (
        BrowserIcon::EmeraldTeal,
        "browser-icons/emerald_teal.png",
        "settings-browser-icon-emerald-teal",
    ),
    (
        BrowserIcon::RubyRed,
        "browser-icons/ruby_red.png",
        "settings-browser-icon-ruby-red",
    ),
    (
        BrowserIcon::SunsetOrange,
        "browser-icons/sunset_orange.png",
        "settings-browser-icon-sunset-orange",
    ),
    (
        BrowserIcon::RosePink,
        "browser-icons/rose_pink.png",
        "settings-browser-icon-rose-pink",
    ),
    (
        BrowserIcon::IcyChrome,
        "browser-icons/icy_chrome.png",
        "settings-browser-icon-icy-chrome",
    ),
    (
        BrowserIcon::CosmicGalaxy,
        "browser-icons/cosmic_galaxy.png",
        "settings-browser-icon-cosmic-galaxy",
    ),
];

/// Computes the responsive column count matching `BrowserIconSettings::Reflow`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "clamped to 1..=max_columns before converting to usize"
)]
fn grid_columns(available_width: Pixels) -> usize {
    let t = SETTINGS_BROWSER_ICON;
    let width = f32::from(available_width).max(0.0);
    let gap = f32::from(t.card_gap);
    let min_w = f32::from(t.card_min_width);
    let max_cols = t.max_columns.max(1);
    let raw = ((width + gap) / (min_w + gap)).floor();
    raw.clamp(1.0, max_cols as f32) as usize
}

/// Renders the Browser icon Settings page (`settings_browser_icons.cpp:210-289`).
pub(crate) fn render_browser_icon(
    panel: &SettingsPanel<'_>,
    available_width: Pixels,
    style: SettingsStyle,
    on_edit: &AppearanceEditHandler,
    cx: &App,
) -> Vec<AnyElement> {
    let t = SETTINGS_BROWSER_ICON;
    let theme = cx.theme();
    let selected = panel.appearance.browser_icon;
    let editable = panel.state.appearance_editable;
    let columns = grid_columns(available_width);
    let hover_bg = theme.palette.button_hover;

    let mut rows: Vec<AnyElement> = Vec::new();
    for chunk in BROWSER_ICONS.chunks(columns) {
        let mut row_items: Vec<AnyElement> = Vec::with_capacity(columns);
        for &(icon, asset_path, label_key) in chunk {
            let is_selected = icon == selected;
            let label = kr_i18n::text(label_key);
            let outline = if is_selected {
                t.selected_border_width
            } else {
                SETTINGS.border_width
            };
            // Padding absorbs the outline thickness difference so card contents
            // never shift when the selection changes.
            let inset = (t.selected_border_width - outline).max(px(0.0));
            let border_color = if is_selected {
                style.accent
            } else {
                style.border
            };
            let on_click_edit = Rc::clone(on_edit);
            let on_key_edit = Rc::clone(on_edit);
            let card = div()
                .id(SharedString::from(format!(
                    "settings-browser-icon-{}",
                    icon as u32
                )))
                .role(Role::RadioButton)
                .aria_label(label.clone())
                .flex_1()
                .min_w_0()
                .min_h(t.card_min_height)
                .rounded(cx.theme().resolve_radius(theme.sizes.settings.card_radius))
                .border(outline)
                .border_color(border_color)
                .p(t.card_padding + inset)
                .bg(style.surface)
                .when(!editable, |el| el.opacity(0.45))
                .when(editable, |el| {
                    el.cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .active(|s| s.opacity(0.86))
                        .on_click(move |_: &ClickEvent, window, cx| {
                            if !is_selected {
                                on_click_edit(AppearanceEdit::BrowserIcon(icon), window, cx);
                            }
                        })
                        .on_key_down(move |event: &KeyDownEvent, window, cx| {
                            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                cx.stop_propagation();
                                if !is_selected {
                                    on_key_edit(AppearanceEdit::BrowserIcon(icon), window, cx);
                                }
                            }
                        })
                })
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(t.label_gap)
                .child(
                    img(asset_path)
                        .size(t.preview_size)
                        .object_fit(gpui::ObjectFit::Contain),
                )
                .child(
                    div()
                        .max_w_full()
                        .text_size(theme.settings_font(SETTINGS.body_size))
                        .font_weight(if is_selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(style.foreground)
                        .text_center()
                        .child(label),
                );
            row_items.push(card.into_any_element());
        }
        // Keep trailing incomplete rows aligned to the column grid.
        while row_items.len() < columns {
            row_items.push(div().flex_1().min_w_0().into_any_element());
        }
        rows.push(
            div()
                .w_full()
                .flex()
                .flex_row()
                .gap(t.card_gap)
                .children(row_items)
                .into_any_element(),
        );
    }

    vec![
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(t.card_gap)
            .children(rows)
            .into_any_element(),
    ]
}
