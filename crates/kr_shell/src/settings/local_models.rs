//! Settings Local Models panel (rendered inside the Languages page):
//! translation and voice-typing model catalog with download, remove, and select
//! actions (`settings_browser.cpp:27-484`).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, ClickEvent, FontWeight, Role, SharedString, Window, div};
use kr_core::model::local_models::{
    LocalModelCommand, LocalModelFlag, LocalModelKind, LocalModelRow, LocalModelsState,
    VoiceModelSize,
};
use kr_ui::{
    ActiveTheme as _, SettingsCard, SettingsRow, SettingsSectionView, tokens::settings::SETTINGS,
};

use super::style::SettingsStyle;

pub(crate) type LocalModelCommandHandler =
    Rc<dyn Fn(LocalModelKind, u32, LocalModelCommand, &mut Window, &mut App)>;

const fn voice_size_label_key(size: VoiceModelSize) -> &'static str {
    match size {
        VoiceModelSize::Tiny => "settings-voice-tiny",
        VoiceModelSize::Small => "settings-voice-small",
        VoiceModelSize::Medium => "settings-voice-medium",
    }
}

fn format_bytes(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * MB;
    #[expect(
        clippy::cast_precision_loss,
        reason = "download byte sizes are formatted for human display only"
    )]
    let size = bytes as f64;
    if size >= GB {
        format!("{:.1} GB", size / GB)
    } else if size >= MB {
        format!("{:.0} MB", size / MB)
    } else {
        format!("{} KB", bytes / 1024)
    }
}

fn model_action_button(
    id: impl Into<gpui::ElementId>,
    label: SharedString,
    enabled: bool,
    style: SettingsStyle,
    hover_bg: gpui::Rgba,
    font_size: gpui::Pixels,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .min_h(SETTINGS.button_min_height)
        .px(SETTINGS.button_padding_inline)
        .py(SETTINGS.button_padding_block)
        .rounded(SETTINGS.card_radius)
        .border(SETTINGS.border_width)
        .border_color(style.border)
        .bg(style.surface)
        .flex()
        .items_center()
        .text_size(font_size)
        .text_color(style.foreground)
        .when(!enabled, |el| el.opacity(0.45))
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .active(|s| s.opacity(0.86))
                .on_click(move |_: &ClickEvent, window, cx| {
                    on_click(window, cx);
                })
        })
        .child(label)
        .into_any_element()
}

fn render_model_row(
    row: &LocalModelRow,
    can_manage: bool,
    style: SettingsStyle,
    on_command: &LocalModelCommandHandler,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let hover_bg = theme.palette.button_hover;
    let desc_size = theme.scale_font(SETTINGS.description_size);
    let installed = row.flags.has(LocalModelFlag::Installed);
    let active = row.flags.has(LocalModelFlag::Active);
    let can_download = can_manage && row.flags.has(LocalModelFlag::CanDownload);
    let can_remove = can_manage && row.flags.has(LocalModelFlag::CanRemove);
    let can_select = can_manage && row.flags.has(LocalModelFlag::CanSelect);

    let mut desc_parts: Vec<String> = Vec::new();
    if let Some(voice) = &row.voice {
        desc_parts.push(voice.language_name.clone());
        desc_parts.push(kr_i18n::text(voice_size_label_key(voice.size)).to_string());
    }
    if active {
        desc_parts.push(kr_i18n::t!("settings-model-active-voice").to_string());
    } else if installed {
        desc_parts.push(kr_i18n::t!("settings-model-installed").to_string());
    } else if row.progress > 0 && row.progress < 100 {
        desc_parts.push(format!(
            "{} {}%",
            kr_i18n::t!("settings-model-downloading"),
            row.progress
        ));
    } else {
        desc_parts.push(kr_i18n::t!("settings-model-not-installed").to_string());
    }
    if row.download_bytes > 0 && !installed {
        desc_parts.push(format_bytes(row.download_bytes));
    }
    if !row.error.is_empty() {
        desc_parts.push(row.error.clone());
    }

    let kind = row.kind;
    let id = row.id;
    let mut actions = div().flex().flex_row().gap(SETTINGS.row_gap);
    if can_select && !active {
        let on_cmd = Rc::clone(on_command);
        actions = actions.child(model_action_button(
            ("model-select", id),
            kr_i18n::t!("settings-model-use-voice"),
            true,
            style,
            hover_bg,
            desc_size,
            move |window, cx| on_cmd(kind, id, LocalModelCommand::Select, window, cx),
        ));
    }
    if can_download && !installed {
        let on_cmd = Rc::clone(on_command);
        actions = actions.child(model_action_button(
            ("model-download", id),
            kr_i18n::t!("settings-model-download"),
            true,
            style,
            hover_bg,
            desc_size,
            move |window, cx| on_cmd(kind, id, LocalModelCommand::Download, window, cx),
        ));
    }
    if can_remove && installed {
        let on_cmd = Rc::clone(on_command);
        actions = actions.child(model_action_button(
            ("model-remove", id),
            kr_i18n::t!("settings-model-remove"),
            true,
            style,
            hover_bg,
            desc_size,
            move |window, cx| on_cmd(kind, id, LocalModelCommand::Remove, window, cx),
        ));
    }

    SettingsRow::new(
        SharedString::from(row.name.clone()),
        style.foreground,
        style.secondary,
    )
    .description(SharedString::from(desc_parts.join(" · ")))
    .control(actions)
    .into_any_element()
}

/// Renders the local translation & voice models section for the Languages page.
pub(crate) fn render_local_models(
    state: &LocalModelsState,
    can_manage: bool,
    style: SettingsStyle,
    on_command: &LocalModelCommandHandler,
    cx: &App,
) -> Vec<AnyElement> {
    if !state.checking && state.rows.is_empty() {
        return Vec::new();
    }
    let theme = cx.theme();
    let desc_size = theme.scale_font(SETTINGS.description_size);
    let mut sections: Vec<AnyElement> = Vec::new();

    if state.checking {
        sections.push(
            div()
                .text_size(desc_size)
                .font_weight(FontWeight::NORMAL)
                .text_color(style.secondary)
                .child(kr_i18n::t!("settings-model-checking"))
                .into_any_element(),
        );
    }

    let translation_rows: Vec<AnyElement> = state
        .rows
        .iter()
        .filter(|row| row.kind == LocalModelKind::Translation)
        .map(|row| render_model_row(row, can_manage, style, on_command, cx))
        .collect();
    if !translation_rows.is_empty() {
        sections.push(
            SettingsSectionView::new(kr_i18n::t!("settings-translation-models"), style.foreground)
                .child(SettingsCard::new(style.surface, style.border).rows(translation_rows))
                .into_any_element(),
        );
    }

    let voice_rows: Vec<AnyElement> = state
        .rows
        .iter()
        .filter(|row| row.kind == LocalModelKind::Voice)
        .map(|row| render_model_row(row, can_manage, style, on_command, cx))
        .collect();
    if !voice_rows.is_empty() {
        sections.push(
            SettingsSectionView::new(kr_i18n::t!("settings-voice-models"), style.foreground)
                .child(SettingsCard::new(style.surface, style.border).rows(voice_rows))
                .into_any_element(),
        );
    }

    sections
}
