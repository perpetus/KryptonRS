use crate::{
    core::{ids::ActionId, result::Result},
    model::{
        actions::{Action, ActionFlag, ActionKind},
        loading_progress::{LoadProgressUpdate, LoadingProgressState},
        navigation::NavState,
    },
    state::store::{Changes, Dirty, Store, change},
};

impl Store {
    /// Active browser actions in host order.
    #[must_use]
    pub fn actions(&self) -> &[Action] {
        &self.window.actions
    }

    /// The extension whose popup is open.
    #[must_use]
    pub fn extension_popup(&self) -> Option<ActionId> {
        self.window
            .actions
            .iter()
            .find(|action| {
                action.kind == ActionKind::Extension && action.flags.has(ActionFlag::Active)
            })
            .map(|action| action.id)
    }

    /// Current active page navigation state from the browser.
    #[must_use]
    pub const fn nav(&self) -> &NavState {
        self.navigation.nav()
    }

    /// Current loading progress snapshot for the active tab.
    #[must_use]
    pub const fn loading_progress(&self) -> &LoadingProgressState {
        self.navigation.progress()
    }

    /// Whether the address editor currently holds input focus.
    #[must_use]
    pub const fn address_focused(&self) -> bool {
        self.navigation.address_focused()
    }

    /// Replaces the browser toolbar-action snapshot.
    #[must_use]
    pub fn set_actions(&mut self, actions: Vec<Action>) -> Changes {
        if self.window.actions == actions {
            return Changes::EMPTY;
        }
        self.window.actions = actions;
        Dirty::Actions.into()
    }

    /// Publishes navigation and synchronizes the load indicator before detailed progress arrives.
    #[must_use]
    pub fn set_nav(&mut self, nav: NavState) -> Changes {
        self.navigation.set_nav(self.tabs.active(), nav);
        Changes::from(Dirty::Nav) | Dirty::Loading.into()
    }

    /// Accepts an incremental navigation-progress sample.
    ///
    /// # Errors
    /// Returns [`ErrorCode::InvalidArgument`](crate::core::result::ErrorCode::InvalidArgument)
    /// when the tab or navigation identifier is missing or `progress` is outside `[0, 1]`.
    pub fn set_load_progress(&mut self, sample: LoadProgressUpdate) -> Result<Changes> {
        let changed = self
            .navigation
            .set_load_progress(self.tabs.active(), sample)?;
        Ok(change(Dirty::Loading, changed))
    }
}
