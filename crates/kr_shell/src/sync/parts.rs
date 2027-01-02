//! What the pieces of the panel are made of: rows, buttons and questions.

use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, Role, SharedString, Window, div};
use kr_core::model::{
    sync::{SYNC_ITEMS, SyncAction, SyncProblem, SyncState},
    ui_text::sync::SyncText,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, FocusStop, SettingsCard, SettingsRow, SettingsSectionView, ToggleSwitch,
    tokens::settings::SETTINGS,
};

use super::{CANCEL_ID, Place, SyncPanel};
use crate::settings::{
    control_style::{SettingsControlFrame as _, SettingsControlStates as _},
    style::SettingsStyle,
};

/// One drawing of the panel.
pub(super) struct Page<'a> {
    pub panel: &'a SyncPanel,
    pub state: &'a SyncState,
    pub style: SettingsStyle,
    pub cx: &'a Context<'a, SyncPanel>,
}

/// A button's words and state.
pub(super) struct Button {
    id: SharedString,
    label: SharedString,
    /// What a screen reader says, when the label needs its row to make sense.
    name: Option<SharedString>,
    enabled: bool,
    accent: bool,
}

impl Button {
    pub(super) fn new(id: impl Into<SharedString>, label: SharedString, enabled: bool) -> Self {
        Self {
            id: id.into(),
            label,
            name: None,
            enabled,
            accent: false,
        }
    }

    pub(super) fn named(mut self, name: SharedString) -> Self {
        self.name = Some(name);
        self
    }

    /// The one thing to do next.
    pub(super) const fn accent(mut self) -> Self {
        self.accent = true;
        self
    }
}

/// `words` says that the key of the data is written as words.
pub(super) fn problem_text(problem: SyncProblem, words: bool) -> SharedString {
    kr_i18n::text(SyncText::problem(problem, words).fluent_id())
}

impl Page<'_> {
    /// Everything the panel shows, top to bottom.
    pub(super) fn sections(&self) -> Vec<AnyElement> {
        if !self.state.available() {
            let notice = self.row(t!("sync-unavailable")).into_any_element();
            return vec![self.card([notice])];
        }
        if self.state.set_up() {
            self.status_sections()
        } else {
            self.setup_sections()
        }
    }

    pub(super) const fn in_setup(&self) -> bool {
        matches!(self.panel.place, Place::Setup(_))
    }

    pub(super) fn row(&self, label: SharedString) -> SettingsRow {
        SettingsRow::new(label, self.style.foreground, self.style.secondary)
    }

    pub(super) fn card(&self, rows: impl IntoIterator<Item = AnyElement>) -> AnyElement {
        SettingsCard::new(self.style.surface, self.style.border)
            .rows(rows)
            .into_any_element()
    }

    pub(super) fn section(
        &self,
        heading: SharedString,
        rows: impl IntoIterator<Item = AnyElement>,
    ) -> AnyElement {
        SettingsSectionView::new(heading, self.style.foreground)
            .child(self.card(rows))
            .into_any_element()
    }

    /// Buttons side by side at the end of a row.
    pub(super) fn buttons(buttons: impl IntoIterator<Item = AnyElement>) -> AnyElement {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(SETTINGS.row_gap)
            .children(buttons)
            .into_any_element()
    }

    pub(super) fn button(
        &self,
        button: Button,
        on_click: impl Fn(&mut SyncPanel, &mut Window, &mut Context<SyncPanel>) + 'static,
    ) -> AnyElement {
        let Button {
            id,
            label,
            name,
            enabled,
            accent,
        } = button;
        let style = &self.style;
        let shape = div()
            .id(id)
            .role(Role::Button)
            .aria_label(name.unwrap_or_else(|| label.clone()))
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .text_size(self.cx.theme().settings_font(SETTINGS.body_size))
            .child(label)
            .map(|shape| {
                if accent {
                    shape
                        .settings_button_shape(style)
                        .bg(style.accent)
                        .text_color(style.accent_ink)
                        .font_weight(FontWeight::SEMIBOLD)
                } else {
                    shape.settings_button(style).text_color(style.foreground)
                }
            });
        if !enabled {
            return shape.opacity(0.45).into_any_element();
        }
        let shape = shape
            .cursor_pointer()
            .map(|shape| {
                if accent {
                    shape
                        .hover(|style| style.opacity(0.92))
                        .active(|style| style.opacity(0.86))
                } else {
                    shape.settings_button_states(style, 0.85)
                }
            })
            .on_click(
                self.cx
                    .listener(move |panel, _, window, cx| on_click(panel, window, cx)),
            );
        FocusStop::new(shape, style.controls.button_radius).into_any_element()
    }

    /// A button that sends one request as it is.
    pub(super) fn request(&self, button: Button, action: SyncAction) -> AnyElement {
        self.button(button, move |panel, _, cx| panel.act(action.clone(), cx))
    }

    /// The open question, in place of the row it is about.
    pub(super) fn question(
        &self,
        [question, help, confirm]: [SharedString; 3],
        action: SyncAction,
    ) -> AnyElement {
        let cancel = self.button(
            Button::new(CANCEL_ID, t!("sync-cancel"), true),
            |panel, window, cx| {
                panel.close_question(window, cx);
            },
        );
        let confirm = self.button(
            Button::new("sync-confirm", confirm, true),
            move |panel, window, cx| panel.answer(action.clone(), window, cx),
        );
        self.row(question)
            .description(help)
            .control(Self::buttons([cancel, confirm]))
            .into_any_element()
    }

    /// The switches for what syncs.
    pub(super) fn items_section(&self) -> AnyElement {
        let enabled = !self.state.services_off();
        let rows = SYNC_ITEMS.map(|item| {
            let [label, help] = SyncText::item(item).map(SyncText::fluent_id);
            let toggle = ToggleSwitch::new(label, kr_i18n::text(label), self.state.items.has(item))
                .enabled(enabled)
                .fill_on(self.style.accent)
                .thumb_on(self.style.accent_ink)
                .border_off(self.style.secondary)
                .thumb_off(self.style.secondary)
                .tab_stop()
                .on_toggle({
                    let panel = self.cx.weak_entity();
                    move |on, _, cx| {
                        drop(panel.update(cx, |panel, cx| panel.set_item(item, on, cx)));
                    }
                });
            self.row(kr_i18n::text(label))
                .description(kr_i18n::text(help))
                .control(toggle)
                .into_any_element()
        });
        self.section(t!("sync-items"), rows)
    }
}
