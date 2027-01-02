use std::num::NonZeroU32;

use crate::{
    core::{
        geometry::Rect,
        result::{Error, ErrorCode, Result},
    },
    model::{
        address::{AddressKeyword, AddressSelection, address_text_length},
        appearance::{NewTabBehavior, selected_new_tab_behavior},
        containers::ContainerChoice,
        layout::{TabLayout, ToolbarLayout, browser_layout_of, tab_layout_of},
        suggestions::Suggestion,
        window::{AnchorTarget, WindowFlag},
    },
    state::{
        command_bar::CommandBarState,
        store::{
            Changes, Dirty, Store, change,
            command_bar::{
                AddressEffects, AddressQuery, FocusAddressPlan, LauncherAction, LauncherEffect,
                NativeFocusEffect,
            },
        },
    },
};

/// A deferred new-tab address request. The host may activate one tab before it runs.
#[derive(Clone, Copy, Debug)]
pub struct AutomaticAddressFocus {
    tab_generation: u64,
    open_serial: u32,
    native_focus_serial: u64,
    input_generation: u64,
}

impl Store {
    /// Current command-bar interaction and suggestion request.
    #[must_use]
    pub const fn command_bar(&self) -> &CommandBarState {
        &self.command_bar
    }

    /// Whether the browser's focus request can open an address interaction
    /// (`shell.cpp:360-363`).
    #[must_use]
    pub const fn can_focus_address(&self) -> bool {
        !self.onboarding.open
            && self.workspace_editor.sidebar_creation.is_none()
            && self.workspace_editor.pending_space_draft.is_none()
    }

    pub(super) fn is_quick_address_only(&self) -> bool {
        self.window.window.flags.has(WindowFlag::Quick)
            && self
                .window
                .quick_window()
                .is_some_and(|quick| quick.address_only)
    }

    /// Whether the current new-tab preference needs the deferred focus path.
    #[must_use]
    pub fn defers_address_focus(&self) -> bool {
        !self.is_quick_address_only()
            && selected_new_tab_behavior(self.settings.appearance()) != NewTabBehavior::SearchBar
    }

    fn automatic_address_available(&self) -> bool {
        let flags = self.window.window.flags;
        self.can_focus_address()
            && self.defers_address_focus()
            && !flags.has(WindowFlag::Fullscreen)
            && !flags.has(WindowFlag::TabFullscreen)
    }

    /// Captures state before the browser publishes its new active tab
    /// (`address_controller.cpp:9-42`).
    #[must_use]
    pub fn queue_automatic_address_focus(
        &self,
        input_generation: u64,
    ) -> Option<AutomaticAddressFocus> {
        self.automatic_address_available()
            .then_some(AutomaticAddressFocus {
                tab_generation: self.address_tab_generation,
                open_serial: self.command_bar.open_serial,
                native_focus_serial: self.native_focus_serial,
                input_generation,
            })
    }

    /// Opens an empty address editor if the queued request still owns the interaction
    /// (`address_controller.cpp:25-41`).
    #[must_use]
    pub fn finish_automatic_address_focus(
        &mut self,
        pending: AutomaticAddressFocus,
        eligible_input_generation: Option<u64>,
    ) -> AddressEffects {
        if !self.automatic_address_available()
            || self.tabs.active().is_none()
            || self
                .address_tab_generation
                .wrapping_sub(pending.tab_generation)
                > 1
            || self.native_focus_serial != pending.native_focus_serial
            || self.command_bar.open
            || self.command_bar.open_serial != pending.open_serial
            || self.tab_switcher.open
            || eligible_input_generation != Some(pending.input_generation)
        {
            return AddressEffects::default();
        }
        let changes = self.dismiss_preview();
        if self.on_chat_tab() {
            return self.focus_chat_instead(changes);
        }
        self.command_bar.set_launcher(false);
        self.command_bar
            .open(String::new(), false, eligible_input_generation);
        self.start_with_chat(AddressEffects {
            changes: changes | Dirty::CommandBar.into(),
            notify_address_state: true,
            ..AddressEffects::default()
        })
    }

    /// Handles browser-initiated `focus_address` (`shell.cpp:360-394`).
    #[must_use]
    pub fn focus_address(
        &mut self,
        select_all: bool,
        supports_snapshots: bool,
    ) -> FocusAddressPlan {
        if !self.can_focus_address() {
            return FocusAddressPlan::Immediate(AddressEffects::default());
        }
        if !select_all && self.defers_address_focus() {
            return FocusAddressPlan::Defer;
        }
        if !select_all && self.on_chat_tab() {
            return FocusAddressPlan::Immediate(self.focus_chat_instead(Changes::EMPTY));
        }
        let effects = self.open_focused_address(select_all, supports_snapshots);
        // The user asked for the address when its text is selected.
        FocusAddressPlan::Immediate(if select_all {
            effects
        } else {
            self.start_with_chat(effects)
        })
    }

    /// The browser gives the keyboard to the address of each new tab. In one
    /// that a chat fills, the chat's own field takes it.
    fn focus_chat_instead(&mut self, changes: Changes) -> AddressEffects {
        AddressEffects {
            changes: changes | self.focus_chat(),
            ..AddressEffects::default()
        }
    }

    fn open_focused_address(
        &mut self,
        select_all: bool,
        supports_snapshots: bool,
    ) -> AddressEffects {
        let changes = self.dismiss_switcher()
            | self.dismiss_preview()
            | self
                .close_editors(super::appearance_editors::AppearanceDismissalSource::FocusAddress);
        self.command_bar.set_launcher(false);
        let text = self.navigation.nav().full_url.clone();
        let mut effects = self.open_command_bar_with_query(text, select_all, supports_snapshots);
        effects.changes |= changes;
        effects
    }

    /// Opens the address field over the bar of a page in a split. The browser
    /// made that page the active one just before, so nothing closes the field
    /// again and it can open at once.
    #[must_use]
    pub fn focus_address_at(
        &mut self,
        select_all: bool,
        supports_snapshots: bool,
        anchor: Rect,
    ) -> AddressEffects {
        if !self.can_focus_address() {
            return AddressEffects::default();
        }
        let effects = self.open_focused_address(select_all, supports_snapshots);
        self.command_bar.anchor = Some(anchor).filter(|anchor| !anchor.is_empty());
        effects
    }

    /// Replaces the command-bar text and starts a host suggestion query
    /// (`address_controller.cpp:171-184`).
    #[must_use]
    pub fn set_address_text(&mut self, text: String, select_all: bool) -> AddressEffects {
        let changes = self.dismiss_preview()
            | self.close_editors(
                super::appearance_editors::AppearanceDismissalSource::SetAddressText,
            );
        let mut effects = self.open_command_bar_with_query(text, select_all, true);
        effects.changes |= changes;
        effects
    }

    /// Opens the launcher search bar or falls back to a host new-tab action
    /// (`shell.cpp:522-546`). The tab opens in `container` if the user picked
    /// one, and in the Space's default otherwise.
    #[must_use]
    pub fn open_launcher(
        &mut self,
        container: Option<ContainerChoice>,
        supports_snapshots: bool,
    ) -> LauncherEffect {
        if self.workspace_editor.sidebar_creation.is_some() {
            return LauncherEffect::default();
        }
        let editor_changes =
            self.close_editors(super::appearance_editors::AppearanceDismissalSource::Launcher);
        if selected_new_tab_behavior(self.settings.appearance()) != NewTabBehavior::SearchBar {
            let mut address = self.close_address_effects();
            address.changes |= editor_changes;
            return LauncherEffect {
                address,
                action: LauncherAction::NewTab,
            };
        }
        self.command_bar.set_launcher(true);
        self.command_bar.container = container;
        let mut address =
            self.open_command_bar_with_query(String::new(), false, supports_snapshots);
        address.changes |= editor_changes;
        let address = self.start_with_chat(address);
        LauncherEffect {
            address,
            action: LauncherAction::None,
        }
    }

    /// Closes the address interaction and clears its focus and suggestions
    /// (`address_controller.cpp:106-121`).
    #[must_use]
    pub fn dismiss_address(&mut self) -> AddressEffects {
        self.close_address_effects()
    }

    /// Updates an address edit if it still describes the same request and revision
    /// (`address_controller.cpp:154-169`).
    ///
    /// # Errors
    /// Returns [`ErrorCode::InvalidArgument`] when `text` is invalid UTF-8, contains an embedded
    /// NUL, or places `selection` out of bounds or inside a surrogate pair.
    pub fn set_address_edit(
        &mut self,
        request: Option<NonZeroU32>,
        revision: u64,
        text: String,
        selection: AddressSelection,
        keyword: Option<AddressKeyword>,
    ) -> Result<Changes> {
        if address_text_length(text.as_bytes(), Some(selection)).is_none() {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "invalid address edit selection",
            ));
        }
        let bar = &mut self.command_bar;
        if !bar.open
            || bar.request_id() != request
            || revision != bar.edit_revision
            || bar.selection.composing
        {
            return Ok(Changes::EMPTY);
        }
        let edited = bar.text != text || bar.selection != selection;
        let moved = bar.keyword != keyword;
        if edited {
            bar.show_browser_edit(text, selection);
        }
        bar.keyword = keyword;
        Ok(change(Dirty::CommandBar, edited || moved))
    }

    /// Accepts legacy host suggestions when no generation snapshot owns the request
    /// (`shell.cpp:316-322`).
    #[must_use]
    pub fn set_suggestions(&mut self, request: NonZeroU32, rows: Vec<Suggestion>) -> Changes {
        let bar = &mut self.command_bar;
        change(
            Dirty::CommandBar,
            bar.generation == 0 && bar.set_suggestions(request, rows, 0),
        )
    }

    /// Accepts only newer suggestions for the open address request
    /// (`address_controller.cpp:186-197`).
    #[must_use]
    pub fn set_suggestion_snapshot(
        &mut self,
        request: NonZeroU32,
        generation: u64,
        rows: Vec<Suggestion>,
    ) -> Changes {
        let bar = &mut self.command_bar;
        change(
            Dirty::CommandBar,
            generation > bar.generation && bar.set_suggestions(request, rows, generation),
        )
    }

    /// Applies host-driven suggestion highlight synchronization
    /// (`address_controller.cpp:74-88`).
    ///
    /// # Errors
    /// Returns [`ErrorCode::InvalidArgument`] when `index` exceeds the current suggestion list.
    pub fn set_suggestion_selection(
        &mut self,
        request: Option<NonZeroU32>,
        generation: u64,
        index: Option<usize>,
    ) -> Result<Changes> {
        let bar = &mut self.command_bar;
        if !bar.open || bar.request_id() != request || generation != bar.generation {
            return Ok(Changes::EMPTY);
        }
        if index.is_some_and(|i| i >= bar.suggestions().len()) {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "invalid suggestion selection",
            ));
        }
        bar.set_selection(index);
        bar.record_rendered_selection(request, generation, index);
        Ok(Dirty::CommandBar.into())
    }

    /// Closes the command bar, reveals native chrome and returns the deferred focus serial
    /// (`address_controller.cpp:123-152`).
    ///
    /// # Errors
    /// Returns [`ErrorCode::InvalidArgument`] when `target` is absent from the active shell.
    pub fn focus_native(&mut self, target: AnchorTarget) -> Result<NativeFocusEffect> {
        if !self.has_focus_target(target) {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "unavailable focus target",
            ));
        }
        let mut address = self.close_address_effects();
        // Only Sidebar keeps every control in the sidebar. Its top bar holds just the
        // window buttons, so revealing it would show nothing to focus.
        let flags = self.window.prefs().flags;
        let toolbar = tab_layout_of(flags) != TabLayout::Vertical
            || browser_layout_of(flags) != ToolbarLayout::Single;
        let revealed = !self.window.sidebar_revealed || (toolbar && !self.window.toolbar_revealed);
        self.window.sidebar_revealed = true;
        self.window.toolbar_revealed |= toolbar;
        address.changes |= change(Dirty::Layout, revealed);
        self.native_focus_serial = self.native_focus_serial.wrapping_add(1);
        Ok(NativeFocusEffect {
            address,
            serial: self.native_focus_serial,
            target,
        })
    }

    /// Whether a native focus target still exists in the active chrome.
    #[must_use]
    pub fn has_focus_target(&self, target: AnchorTarget) -> bool {
        match target {
            AnchorTarget::Element(_) => true,
            AnchorTarget::Action(id) => self.actions().iter().any(|row| row.id == id),
            AnchorTarget::Tab(id) => self
                .tabs
                .find(id)
                .is_some_and(|tab| tab.space == self.workspaces.active()),
        }
    }

    fn open_command_bar_with_query(
        &mut self,
        text: String,
        select_all: bool,
        query: bool,
    ) -> AddressEffects {
        let cancel_suggestions = self.command_bar.browser_request_id();
        self.command_bar.open(text.clone(), select_all, None);
        let query_suggestions = query.then(|| {
            let request = self.command_bar.begin_query();
            self.command_bar.set_select_all(select_all);
            AddressQuery { request, text }
        });
        AddressEffects {
            changes: Dirty::CommandBar.into(),
            cancel_suggestions,
            query_suggestions,
            notify_address_state: true,
            ..AddressEffects::default()
        }
    }
}
