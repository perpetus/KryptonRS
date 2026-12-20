//! Settings Keyboard Shortcuts page: symbol display toggle, search filter,
//! key-capture recording, conflict resolution, unassign, reset, and reset-all
//! (`settings_shortcuts.cpp:1-388`).

use std::{collections::HashMap, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Entity, FontWeight, Keystroke, Role, SharedString, Window, div, px,
};
use kr_core::{
    model::{
        appearance::{AppearanceEdit, AppearanceFlag},
        settings::{ShortcutChord, ShortcutResult},
    },
    presentation::settings::pages::{SettingsPanel, settings_text_matches},
};
use kr_ui::{
    ActiveTheme as _, SettingsCard, SettingsSectionView, TextInput, tokens::settings::SETTINGS,
};

use super::{appearance_options::toggle_row, general::AppearanceEditHandler, style::SettingsStyle};

pub(crate) type ShortcutRecordHandler = Rc<dyn Fn(u32, &mut Window, &mut App)>;
pub(crate) type ShortcutActionHandler = Rc<dyn Fn(u32, &mut Window, &mut App)>;
pub(crate) type ShortcutReplaceHandler = Rc<dyn Fn(u32, &mut Window, &mut App)>;
pub(crate) type ShortcutResetAllHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// Per-command conflict / rejection feedback kept on `SettingsView`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ShortcutRowFeedback {
    pub result: Option<ShortcutResult>,
    pub conflict_target: u32,
    pub proposed: Option<ShortcutChord>,
}

/// Interactive state owned by `SettingsView` for the Keyboard Shortcuts page.
#[derive(Default)]
pub(crate) struct ShortcutsUiState {
    pub recording: Option<u32>,
    pub reset_all_error: bool,
    pub feedback: HashMap<u32, ShortcutRowFeedback>,
}

impl ShortcutsUiState {
    pub(crate) fn clear_feedback(&mut self, command: u32) {
        self.feedback.remove(&command);
    }

    pub(crate) fn record_result(
        &mut self,
        command: u32,
        result: ShortcutResult,
        proposed: Option<ShortcutChord>,
        replaceable: bool,
    ) {
        match result {
            ShortcutResult::Ok => {
                self.feedback.remove(&command);
            }
            ShortcutResult::Conflict(conflict_id) => {
                self.feedback.insert(
                    command,
                    ShortcutRowFeedback {
                        result: Some(result),
                        conflict_target: if replaceable { conflict_id } else { 0 },
                        proposed: if replaceable { proposed } else { None },
                    },
                );
            }
            ShortcutResult::Rejected => {
                self.feedback.insert(
                    command,
                    ShortcutRowFeedback {
                        result: Some(result),
                        conflict_target: 0,
                        proposed: None,
                    },
                );
            }
        }
    }
}

/// Callbacks for the Keyboard Shortcuts Settings page.
#[derive(Clone)]
pub(crate) struct ShortcutCallbacks {
    pub search_input: Entity<TextInput>,
    pub on_appearance_edit: AppearanceEditHandler,
    pub on_record: ShortcutRecordHandler,
    pub on_unassign: ShortcutActionHandler,
    pub on_reset: ShortcutActionHandler,
    pub on_replace: ShortcutReplaceHandler,
    pub on_reset_all: ShortcutResetAllHandler,
}

/// Formats a Windows binding string with symbols when `symbols` is enabled.
fn format_binding(binding: &str, symbols: bool) -> String {
    if !symbols || binding.is_empty() {
        return binding.to_owned();
    }
    binding
        .replace("Ctrl+", "⌃")
        .replace("Alt+", "⌥")
        .replace("Shift+", "⇧")
        .replace("Win+", "⌘")
        .replace("Meta+", "⌘")
}

/// Returns `true` when `keystroke` is a bare modifier press.
pub(crate) fn is_modifier_key(key: &str) -> bool {
    matches!(
        key,
        "control" | "alt" | "shift" | "platform" | "function" | "capslock" | "numlock"
    )
}

/// Converts a GPUI [`Keystroke`] into the ABI's Win32 VK code + modifier mask
/// (`1=Ctrl, 2=Alt, 4=Shift, 8=Meta`).
pub(crate) fn keystroke_to_chord(keystroke: &Keystroke) -> Option<ShortcutChord> {
    if is_modifier_key(keystroke.key.as_str()) {
        return None;
    }
    let vk = key_name_to_vk(keystroke.key.as_str())?;
    let mut modifiers = 0u32;
    if keystroke.modifiers.control {
        modifiers |= 1;
    }
    if keystroke.modifiers.alt {
        modifiers |= 2;
    }
    if keystroke.modifiers.shift {
        modifiers |= 4;
    }
    if keystroke.modifiers.platform {
        modifiers |= 8;
    }
    Some(ShortcutChord { key: vk, modifiers })
}

fn key_name_to_vk(key: &str) -> Option<u32> {
    if let [ch] = key.as_bytes() {
        if ch.is_ascii_lowercase() {
            return Some(u32::from(ch.to_ascii_uppercase()));
        }
        if ch.is_ascii_uppercase() || ch.is_ascii_digit() {
            return Some(u32::from(*ch));
        }
    }
    let code = match key {
        "backspace" => 0x08,
        "tab" => 0x09,
        "enter" => 0x0D,
        "pause" => 0x13,
        "escape" => 0x1B,
        "space" => 0x20,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "insert" => 0x2D,
        "delete" => 0x2E,
        "f1" => 0x70,
        "f2" => 0x71,
        "f3" => 0x72,
        "f4" => 0x73,
        "f5" => 0x74,
        "f6" => 0x75,
        "f7" => 0x76,
        "f8" => 0x77,
        "f9" => 0x78,
        "f10" => 0x79,
        "f11" => 0x7A,
        "f12" => 0x7B,
        "f13" => 0x7C,
        "f14" => 0x7D,
        "f15" => 0x7E,
        "f16" => 0x7F,
        "f17" => 0x80,
        "f18" => 0x81,
        "f19" => 0x82,
        "f20" => 0x83,
        "f21" => 0x84,
        "f22" => 0x85,
        "f23" => 0x86,
        "f24" => 0x87,
        ";" => 0xBA,
        "=" | "+" => 0xBB,
        "," => 0xBC,
        "-" => 0xBD,
        "." => 0xBE,
        "/" => 0xBF,
        "`" => 0xC0,
        "[" => 0xDB,
        "\\" => 0xDC,
        "]" => 0xDD,
        "'" => 0xDE,
        _ => return None,
    };
    Some(code)
}

#[derive(Clone, Copy)]
struct ButtonStyle {
    settings: SettingsStyle,
    hover_bg: gpui::Rgba,
    font_size: gpui::Pixels,
}

fn action_button(
    id: impl Into<gpui::ElementId>,
    label: SharedString,
    aria: SharedString,
    enabled: bool,
    btn: ButtonStyle,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let style = btn.settings;
    let hover_bg = btn.hover_bg;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(aria)
        .min_h(SETTINGS.button_min_height)
        .px(SETTINGS.button_padding_inline)
        .py(SETTINGS.button_padding_block)
        .rounded(style.card_radius)
        .border(SETTINGS.border_width)
        .border_color(style.border)
        .bg(style.surface)
        .flex()
        .items_center()
        .text_size(btn.font_size)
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

/// Renders the Keyboard Shortcuts Settings page.
pub(crate) fn render_shortcuts(
    panel: &SettingsPanel<'_>,
    ui_state: &ShortcutsUiState,
    query: &str,
    can_edit: bool,
    style: SettingsStyle,
    cb: &ShortcutCallbacks,
    cx: &App,
) -> Vec<AnyElement> {
    let theme = cx.theme();
    let hover_bg = theme.palette.button_hover;
    let desc_size = theme.scale_font(SETTINGS.description_size);
    let body_size = theme.scale_font(SETTINGS.body_size);
    let mut sections: Vec<AnyElement> = Vec::new();
    let symbols = panel.appearance.flags.has(AppearanceFlag::ShortcutSymbols);

    // 1. Symbol display toggle
    let on_edit = Rc::clone(&cb.on_appearance_edit);
    let symbols_row = toggle_row(
        "settings-shortcut-symbols",
        "shortcuts-shortcut-symbols",
        Some("shortcuts-shortcut-symbols-help"),
        symbols,
        panel.state.appearance_editable,
        px(0.0),
        style,
        move |on, window, cx| on_edit(AppearanceEdit::ShortcutSymbols(on), window, cx),
    );
    sections.push(
        SettingsCard::new(style.surface, style.border)
            .rows(vec![symbols_row])
            .into_any_element(),
    );

    // 2. Filter input + Reset all button
    let commands = &panel.browser.shortcuts;
    let reset_all_enabled = can_edit && !commands.is_empty();
    let btn_style = ButtonStyle {
        settings: style,
        hover_bg,
        font_size: desc_size,
    };
    let on_reset_all = Rc::clone(&cb.on_reset_all);
    let reset_all_label = kr_i18n::t!("shortcuts-shortcut-reset-all");
    sections.push(
        div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(SETTINGS.row_gap)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h(SETTINGS.button_min_height)
                    .px(px(8.0))
                    .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
                    .border(SETTINGS.border_width)
                    .border_color(style.border)
                    .bg(style.surface)
                    .flex()
                    .items_center()
                    .child(cb.search_input.clone()),
            )
            .child(action_button(
                "shortcuts-reset-all",
                reset_all_label.clone(),
                reset_all_label,
                reset_all_enabled,
                btn_style,
                move |window, cx| on_reset_all(window, cx),
            ))
            .into_any_element(),
    );

    if ui_state.reset_all_error {
        sections.push(
            div()
                .w_full()
                .text_size(desc_size)
                .text_color(style.foreground)
                .child(kr_i18n::t!("shortcuts-shortcut-rejected"))
                .into_any_element(),
        );
    }

    // 3. Group matching commands
    let trimmed = query.trim();
    let mut groups: Vec<String> = Vec::new();
    for cmd in commands {
        let group_matches = settings_text_matches(&cmd.group, trimmed);
        let row_matches = group_matches
            || settings_text_matches(&cmd.label, trimmed)
            || settings_text_matches(&cmd.binding, trimmed);
        if row_matches && !groups.iter().any(|g| g == &cmd.group) {
            groups.push(cmd.group.clone());
        }
    }

    if groups.is_empty() {
        sections.push(
            div()
                .w_full()
                .px(SETTINGS.row_inset)
                .py(px(8.0))
                .text_size(desc_size)
                .text_color(style.secondary)
                .child(kr_i18n::t!("shortcuts-shortcut-no-results"))
                .into_any_element(),
        );
        return sections;
    }

    let unassign_label = kr_i18n::t!("shortcuts-shortcut-unassign");
    let reset_label = kr_i18n::t!("shortcuts-shortcut-reset");
    let replace_label = kr_i18n::t!("shortcuts-shortcut-replace");
    let record_label = kr_i18n::t!("shortcuts-shortcut-record");
    let unassigned_label = kr_i18n::t!("shortcuts-shortcut-unassigned");
    let defaults_label = kr_i18n::t!("shortcuts-shortcut-defaults");
    let conflict_prefix = kr_i18n::t!("shortcuts-shortcut-conflict");
    let rejected_label = kr_i18n::t!("shortcuts-shortcut-rejected");

    for group in groups {
        let group_matches = settings_text_matches(&group, trimmed);
        let cards: Vec<AnyElement> = commands
            .iter()
            .filter(|cmd| {
                cmd.group == group
                    && (group_matches
                        || settings_text_matches(&cmd.label, trimmed)
                        || settings_text_matches(&cmd.binding, trimmed))
            })
            .map(|cmd| {
                let id = cmd.id;
                let recording = ui_state.recording == Some(id);
                let display_binding = if recording {
                    record_label.clone()
                } else if cmd.binding.is_empty() {
                    unassigned_label.clone()
                } else {
                    SharedString::from(format_binding(&cmd.binding, symbols))
                };
                let label_text = SharedString::from(cmd.label.clone());
                let on_record = Rc::clone(&cb.on_record);
                let binding_btn = div()
                    .id(("shortcut-bind", id))
                    .role(Role::Button)
                    .aria_label(SharedString::from(format!(
                        "{}, {}",
                        cmd.label, display_binding
                    )))
                    .w_full()
                    .min_h(SETTINGS.button_min_height)
                    .px(SETTINGS.button_padding_inline)
                    .py(SETTINGS.button_padding_block)
                    .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
                    .border(SETTINGS.border_width)
                    .border_color(if recording {
                        style.accent
                    } else {
                        style.border
                    })
                    .bg(style.surface)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(SETTINGS.heading_gap)
                    .when(!can_edit, |el| el.opacity(0.45))
                    .when(can_edit, |el| {
                        el.cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .active(|s| s.opacity(0.86))
                            .on_click(move |_: &ClickEvent, window, cx| {
                                on_record(id, window, cx);
                            })
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(body_size)
                            .text_color(style.foreground)
                            .child(label_text),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(desc_size)
                            .font_weight(if recording {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if recording {
                                style.accent
                            } else if cmd.binding.is_empty() {
                                style.secondary
                            } else {
                                style.foreground
                            })
                            .child(display_binding),
                    );

                let feedback = ui_state.feedback.get(&id).copied().unwrap_or_default();
                let problem_text = match feedback.result {
                    Some(ShortcutResult::Rejected) => Some(rejected_label.clone()),
                    Some(ShortcutResult::Conflict(conflict_id)) => {
                        let conflict_name = commands
                            .iter()
                            .find(|other| other.id == conflict_id)
                            .map(|other| other.label.as_str());
                        if let Some(name) = conflict_name {
                            Some(SharedString::from(format!("{conflict_prefix} {name}")))
                        } else {
                            Some(conflict_prefix.clone())
                        }
                    }
                    _ => None,
                };

                let on_unassign = Rc::clone(&cb.on_unassign);
                let on_reset = Rc::clone(&cb.on_reset);
                let mut actions = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(SETTINGS.heading_gap)
                    .child(action_button(
                        ("shortcut-unassign", id),
                        unassign_label.clone(),
                        SharedString::from(format!("{unassign_label}: {}", cmd.label)),
                        can_edit && !cmd.binding.is_empty(),
                        btn_style,
                        move |window, cx| on_unassign(id, window, cx),
                    ))
                    .child(action_button(
                        ("shortcut-reset", id),
                        reset_label.clone(),
                        SharedString::from(format!("{reset_label}: {}", cmd.label)),
                        can_edit,
                        btn_style,
                        move |window, cx| on_reset(id, window, cx),
                    ));
                if feedback.conflict_target != 0 {
                    let on_replace = Rc::clone(&cb.on_replace);
                    actions = actions.child(action_button(
                        ("shortcut-replace", id),
                        replace_label.clone(),
                        SharedString::from(format!("{replace_label}: {}", cmd.label)),
                        can_edit,
                        btn_style,
                        move |window, cx| on_replace(id, window, cx),
                    ));
                }

                let mut body = div()
                    .w_full()
                    .p(SETTINGS.row_inset)
                    .flex()
                    .flex_col()
                    .gap(SETTINGS.heading_gap)
                    .child(binding_btn);
                if !cmd.defaults.is_empty() {
                    let formatted: Vec<String> = cmd
                        .defaults
                        .iter()
                        .map(|d| format_binding(d, symbols))
                        .collect();
                    let joined = formatted.join(", ");
                    body = body.child(
                        div()
                            .text_size(desc_size)
                            .text_color(style.secondary)
                            .child(SharedString::from(format!("{defaults_label}: {joined}"))),
                    );
                }
                if let Some(problem) = problem_text {
                    body = body.child(
                        div()
                            .text_size(desc_size)
                            .text_color(style.foreground)
                            .child(problem),
                    );
                }
                body = body.child(actions);

                SettingsCard::new(style.surface, style.border)
                    .row(body)
                    .into_any_element()
            })
            .collect();

        sections.push(
            SettingsSectionView::new(SharedString::from(group), style.foreground)
                .children(cards)
                .into_any_element(),
        );
    }

    sections
}
