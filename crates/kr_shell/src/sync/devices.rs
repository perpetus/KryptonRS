//! The devices that share the synced data.

use gpui::{AnyElement, SharedString, prelude::*};
use kr_core::model::sync::{SyncAction, SyncDevice, account::SyncMethod};
use kr_i18n::t;

use super::{
    Question,
    parts::{Button, Page},
    remove_id,
};

fn name_of(device: &SyncDevice) -> SharedString {
    if device.name.is_empty() {
        t!("sync-device-unnamed")
    } else {
        device.name.clone().into()
    }
}

impl Page<'_> {
    pub(super) fn devices_section(&self) -> AnyElement {
        let add = self
            .row(t!("sync-device-add"))
            .description(match self.state.method() {
                None => t!("sync-device-add-help"),
                Some(SyncMethod::Words) => t!("sync-device-add-words-help"),
                Some(_) => t!("sync-device-add-online-help"),
            })
            .into_any_element();
        let rows = self
            .state
            .devices
            .iter()
            .map(|device| self.device_row(device))
            .chain([add]);
        self.section(t!("sync-devices"), rows)
    }

    fn device_row(&self, device: &SyncDevice) -> AnyElement {
        let name = name_of(device);
        if device.this_device {
            return self
                .row(name)
                .description(t!("sync-this-device"))
                .into_any_element();
        }
        let question = Question::RemoveDevice(device.id.clone());
        if self.panel.question.as_ref() == Some(&question) {
            return self.question(
                [
                    t!("sync-device-remove-question", name = name.to_string()),
                    t!("sync-device-remove-help"),
                    t!("sync-device-remove"),
                ],
                SyncAction::RemoveDevice(device.id.clone()),
            );
        }
        let remove = self.button(
            Button::new(
                remove_id(&device.id),
                t!("sync-device-remove"),
                self.state.manageable(),
            )
            .named(t!("sync-device-remove-label", name = name.to_string())),
            move |panel, window, cx| panel.ask(question.clone(), window, cx),
        );
        self.row(name).control(remove).into_any_element()
    }
}
