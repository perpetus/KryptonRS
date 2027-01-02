//! Tab search: the command bar over this window's open tabs.

use crate::{
    core::ids::TabId,
    model::address::AddressSelection,
    presentation::tab_search::matching_tabs,
    state::{
        command_bar::BarMode,
        store::{
            Changes, Dirty, Store,
            appearance_editors::AppearanceDismissalSource,
            command_bar::{AddressEffects, AddressSubmitAction},
        },
    },
};

impl Store {
    /// Opens the floating command bar on the open tabs, last used first.
    #[must_use]
    pub fn open_tab_search(&mut self) -> AddressEffects {
        if !self.presented || !self.can_focus_address() || self.is_quick_address_only() {
            return AddressEffects::default();
        }
        let changes = self.dismiss_switcher()
            | self.dismiss_preview()
            | self.close_editors(AppearanceDismissalSource::Launcher);
        let cancel_suggestions = self.command_bar.browser_request_id();
        self.command_bar.set_launcher(true);
        self.command_bar.open(String::new(), false, None);
        self.command_bar.mode = BarMode::TabSearch;
        self.publish_tab_matches(false);
        AddressEffects {
            changes: changes | Dirty::CommandBar.into(),
            cancel_suggestions,
            notify_address_state: true,
            ..AddressEffects::default()
        }
    }

    /// Lists the matches again after a listed tab has closed.
    #[must_use]
    pub fn refresh_tab_search(&mut self) -> Changes {
        let stale = self.command_bar.mode == BarMode::TabSearch
            && self
                .command_bar
                .suggestions()
                .iter()
                .filter_map(|row| row.tab)
                .any(|tab| self.tabs.find(tab).is_none());
        if !stale {
            return Changes::EMPTY;
        }
        self.publish_tab_matches(true);
        Dirty::CommandBar.into()
    }

    pub(super) fn edit_tab_search(
        &mut self,
        text: String,
        selection: AddressSelection,
    ) -> AddressEffects {
        let changed = text != self.command_bar.text;
        self.command_bar.set_edit(text, selection, true);
        if changed {
            self.publish_tab_matches(false);
        }
        AddressEffects {
            changes: Dirty::CommandBar.into(),
            stop_dictation: true,
            ..AddressEffects::default()
        }
    }

    /// Selects the chosen tab. Without one the bar stays open.
    pub(super) fn submit_tab_search(&mut self, index: Option<usize>) -> AddressEffects {
        let Some(tab) = index
            .and_then(|index| self.command_bar.suggestions().get(index))
            .and_then(|row| row.tab)
            .filter(|&tab: &TabId| self.tabs.find(tab).is_some())
        else {
            return AddressEffects::default();
        };
        AddressEffects {
            changes: self.close_address(),
            submit: AddressSubmitAction::ActivateTab(tab),
            notify_address_state: true,
            focus_page: true,
            ..AddressEffects::default()
        }
    }

    fn publish_tab_matches(&mut self, keep_selection: bool) {
        let rows = matching_tabs(
            &self.tabs,
            &self.multi_page,
            &self.recent_tabs,
            &self.command_bar.text,
        );
        self.command_bar.set_local_suggestions(rows, keep_selection);
    }
}
