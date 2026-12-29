use crate::{
    core::ids::DialogId,
    model::browser_dialog::{BrowserDialog, DialogAction},
    state::store::{Changes, Dirty, MenuUpdate, Store, change},
};

impl Store {
    /// Opens or updates one of the browser's dialogs. Opening one closes the
    /// menus and the address bar, like any other question from the browser.
    pub fn show_dialog(&mut self, dialog: BrowserDialog) -> MenuUpdate {
        let Some(opened) = self.dialogs.show(dialog) else {
            return MenuUpdate::default();
        };
        let mut update = MenuUpdate {
            changes: Dirty::Dialogs.into(),
            ..MenuUpdate::default()
        };
        if opened {
            update.closed = self.menus.retire();
            update.changes = update.changes
                | self.close_address()
                | self.dismiss_switcher()
                | self.dismiss_preview();
        }
        update
    }

    #[must_use]
    pub fn dismiss_dialog(&mut self, id: DialogId) -> Changes {
        change(Dirty::Dialogs, self.dialogs.dismiss(id))
    }

    /// Keeps what the user entered until the browser publishes the dialog again.
    #[must_use]
    pub fn enter_dialog_value(&mut self, id: DialogId, action: &DialogAction) -> Changes {
        change(Dirty::Dialogs, self.dialogs.enter(id, action))
    }
}
