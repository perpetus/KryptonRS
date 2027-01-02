//! Another device that wants to join the synced data.

use gpui::AnyElement;
use kr_core::model::sync::{SyncAction, account::DeviceRequest};
use kr_i18n::t;

use super::parts::{Button, Page};

impl Page<'_> {
    /// Picking the right number proves that the user looks at that device.
    pub(super) fn request_section(&self, request: &DeviceRequest) -> AnyElement {
        let enabled = !self.state.busy();
        let numbers = request.numbers.iter().enumerate().map(|(index, &number)| {
            let label = format!("{number:03}");
            let name = t!("sync-request-number", number = label.clone());
            self.request(
                Button::new(format!("sync-request-{index}"), label.into(), enabled).named(name),
                SyncAction::ApproveDevice {
                    request: request.id.clone(),
                    number,
                },
            )
        });
        let deny = self.request(
            Button::new("sync-request-deny", t!("sync-request-deny"), enabled),
            SyncAction::DenyDevice(request.id.clone()),
        );
        let name = if request.device.is_empty() {
            t!("sync-device-unnamed").to_string()
        } else {
            request.device.clone()
        };
        let row = self
            .row(t!("sync-request-question", name = name))
            .description(t!("sync-request-help"));
        let row = self.with_block(row, Self::buttons(numbers.chain([deny])));
        self.section(t!("sync-request"), [row])
    }
}
