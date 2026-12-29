//! The translation and voice packs on the Languages page.

mod translation;
mod voice;

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, ClickEvent, ElementId, Role, SharedString, Window, div};
use kr_core::{
    model::local_models::{
        LocalModelCommand, LocalModelFlag, LocalModelKind, LocalModelRow, LocalModelsState,
    },
    presentation::settings::local_models::{ModelChoices, ModelStatus},
};
use kr_ui::{ActiveTheme as _, ComboBox, ComboBoxItem, tokens::settings::SETTINGS};

use super::control_style::{SettingsControlFrame as _, SettingsControlStates as _};
use super::general::DropdownToggleHandler;
use super::style::SettingsStyle;

pub(crate) type LocalModelCommandHandler =
    Rc<dyn Fn(LocalModelKind, u32, LocalModelCommand, &mut Window, &mut App)>;
/// Hears the pack that a dropdown now points at.
pub(crate) type LocalModelChoiceHandler = Rc<dyn Fn(LocalModelKind, u32, &mut Window, &mut App)>;

/// What the two sections need besides the browser's list.
pub(crate) struct LocalModelsPage<'a> {
    pub state: &'a LocalModelsState,
    pub choices: ModelChoices,
    pub can_manage: bool,
    pub style: SettingsStyle,
    pub open_dropdown: Option<&'a SharedString>,
    pub on_toggle_dropdown: &'a DropdownToggleHandler,
    pub on_command: &'a LocalModelCommandHandler,
    pub on_choice: &'a LocalModelChoiceHandler,
}

/// Translation, then voice typing.
pub(crate) fn render_local_models(page: &LocalModelsPage<'_>, cx: &App) -> Vec<AnyElement> {
    let mut sections: Vec<AnyElement> = Vec::new();
    if page.state.checking {
        sections.push(
            div()
                .text_size(cx.theme().settings_font(SETTINGS.description_size))
                .text_color(page.style.secondary)
                .child(kr_i18n::t!("settings-model-checking"))
                .into_any_element(),
        );
    }
    sections.extend(translation::render(page, cx));
    sections.extend(voice::render(page, cx));
    sections
}

impl LocalModelsPage<'_> {
    /// A dropdown of packs. Picking one only points the button at it.
    fn dropdown(
        &self,
        id: &'static str,
        label: SharedString,
        kind: LocalModelKind,
        items: impl IntoIterator<Item = (u32, SharedString)>,
        chosen: u32,
    ) -> ComboBox {
        let (packs, items): (Vec<u32>, Vec<ComboBoxItem>) = items
            .into_iter()
            .map(|(pack, label)| (pack, ComboBoxItem::option(label)))
            .unzip();
        let id = SharedString::new_static(id);
        let on_toggle = Rc::clone(self.on_toggle_dropdown);
        let on_choice = Rc::clone(self.on_choice);
        let toggled = id.clone();
        ComboBox::new(id.clone(), label, items)
            .selected(packs.iter().position(|pack| *pack == chosen))
            .open(self.open_dropdown == Some(&id))
            .surface_color(self.style.surface)
            .border_color(self.style.border)
            .text_color(self.style.foreground)
            .secondary_color(self.style.secondary)
            .on_toggle_open(move |next, window, cx| {
                on_toggle(next.then(|| toggled.clone()), window, cx);
            })
            .on_select(move |index, window, cx| {
                if let Some(pack) = packs.get(index) {
                    on_choice(kind, *pack, window, cx);
                }
            })
    }

    /// The one button that fits the pack: Download, Use or Remove.
    fn button(&self, row: &LocalModelRow, cx: &App) -> Option<AnyElement> {
        let (command, flag, label) = match row.status() {
            ModelStatus::Downloading(_) => return None,
            ModelStatus::Missing | ModelStatus::Failed(_) => (
                LocalModelCommand::Download,
                LocalModelFlag::CanDownload,
                kr_i18n::t!("settings-model-download"),
            ),
            ModelStatus::Downloaded if row.flags.has(LocalModelFlag::CanSelect) => (
                LocalModelCommand::Select,
                LocalModelFlag::CanSelect,
                kr_i18n::t!("settings-model-use"),
            ),
            ModelStatus::InUse | ModelStatus::Downloaded => return self.remove_button(row, cx),
        };
        Some(self.command_button(row, command, flag, label, cx))
    }

    fn remove_button(&self, row: &LocalModelRow, cx: &App) -> Option<AnyElement> {
        row.flags.has(LocalModelFlag::Installed).then(|| {
            self.command_button(
                row,
                LocalModelCommand::Remove,
                LocalModelFlag::CanRemove,
                kr_i18n::t!("settings-model-remove"),
                cx,
            )
        })
    }

    fn command_button(
        &self,
        row: &LocalModelRow,
        command: LocalModelCommand,
        flag: LocalModelFlag,
        label: SharedString,
        cx: &App,
    ) -> AnyElement {
        let enabled = self.can_manage && row.flags.has(flag);
        let on_command = Rc::clone(self.on_command);
        let (kind, id, style) = (row.kind, row.id, self.style);
        let name = match command {
            LocalModelCommand::Download => "download",
            LocalModelCommand::Remove => "remove",
            LocalModelCommand::Select => "use",
        };
        div()
            .id(ElementId::from((
                ElementId::from((name, id)),
                match kind {
                    LocalModelKind::Translation => "translation-pack",
                    LocalModelKind::Voice => "voice-pack",
                },
            )))
            .role(Role::Button)
            .aria_label(label.clone())
            .settings_button(&style)
            .flex()
            .items_center()
            .text_size(cx.theme().settings_font(SETTINGS.description_size))
            .text_color(style.foreground)
            .when(!enabled, |button| button.opacity(0.45))
            .when(enabled, |button| {
                button
                    .cursor_pointer()
                    .settings_button_states(&style, 0.86)
                    .on_click(move |_: &ClickEvent, window, cx| {
                        on_command(kind, id, command, window, cx);
                    })
            })
            .child(label)
            .into_any_element()
    }
}

/// Where a pack stands, with the size of one that isn't here.
fn status_text(row: &LocalModelRow) -> SharedString {
    match row.status() {
        ModelStatus::InUse => kr_i18n::t!("settings-model-in-use"),
        ModelStatus::Downloaded => kr_i18n::t!("settings-model-downloaded"),
        ModelStatus::Downloading(percent) => {
            kr_i18n::t!("settings-model-downloading-percent", percent = percent)
        }
        ModelStatus::Failed(error) => SharedString::from(error.to_owned()),
        ModelStatus::Missing => kr_i18n::t!(
            "settings-model-download-size",
            size = format_bytes(row.download_bytes)
        ),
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
