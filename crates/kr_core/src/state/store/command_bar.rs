use std::num::NonZeroU32;

use crate::{
    core::{
        flags::Flags,
        ids::{AgentProviderId, AgentRecordId, TabId},
    },
    model::{
        address::{AddressFlag, AddressSelection, address_text_length},
        address_key::{AddressKey, AddressKeyRoute, AddressModifier, route_address_key},
        agent::ChatRequest,
        containers::ContainerChoice,
        navigation::Disposition,
        window::AnchorTarget,
    },
    state::{
        command_bar::{BarMode, RenderedCommandBar, cyclic_selection},
        store::{Changes, Dirty, Store, change},
    },
};

/// A host autocomplete query issued after an address edit or focus change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressQuery {
    pub request: NonZeroU32,
    pub text: String,
}

/// A suggestion batch and row targeted by host selection or deletion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SuggestionSnapshotTarget {
    pub request: NonZeroU32,
    pub generation: u64,
    pub index: usize,
}

/// Navigation or suggestion acceptance chosen when submitting the command bar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AddressSubmitAction {
    #[default]
    None,
    Navigate {
        text: String,
        disposition: Disposition,
    },
    AcceptSuggestion {
        request: Option<NonZeroU32>,
        index: usize,
        disposition: Disposition,
    },
    AcceptSuggestionSnapshot {
        request: NonZeroU32,
        generation: u64,
        index: usize,
        disposition: Disposition,
    },
    ActivateTab(TabId),
    /// Starts a chat with the assistant.
    Ask(ChatRequest),
    OpenChat(AgentRecordId),
    /// Connects a provider to the assistant. The bar stays open.
    Connect(AgentProviderId),
    /// Stops connecting it. The bar stays open.
    CancelConnect(AgentProviderId),
}

/// Outbound browser actions and view dirtiness after an address or command-bar mutation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddressEffects {
    pub changes: Changes,
    pub cancel_suggestions: Option<NonZeroU32>,
    pub query_suggestions: Option<AddressQuery>,
    pub submit: AddressSubmitAction,
    /// The container of the tab that `submit` opens, if the user picked one.
    pub container: Option<ContainerChoice>,
    pub notify_address_state: bool,
    pub stop_dictation: bool,
    pub focus_page: bool,
}

/// Outbound effects when address input focus changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AddressFocusEffects {
    pub changes: Changes,
    pub notify_address_state: bool,
    pub stop_dictation: bool,
    pub begin_dictation_if_pending: bool,
}

/// Outbound effects after moving command-bar suggestion selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AddressSelectionEffect {
    pub changes: Changes,
    pub select_snapshot: Option<SuggestionSnapshotTarget>,
}

/// Host handling requested for a special key inside the address editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressKeyAction {
    None,
    StopDictation,
    ForwardToBrowser,
}

/// Snapshot of command-bar state formatted for `address_state_changed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddressStateSnapshot<'a> {
    pub flags: Flags<AddressFlag>,
    pub request_id: Option<NonZeroU32>,
    pub text: &'a str,
    pub selection: AddressSelection,
    pub edit_revision: u64,
}

/// Fallback host action when `open_launcher` does not open the search bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LauncherAction {
    #[default]
    None,
    NewTab,
    OpenAgentChatOrNewTab,
}

/// Result of `open_launcher`, combining command-bar effects with tab/chat fallback.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LauncherEffect {
    pub address: AddressEffects,
    pub action: LauncherAction,
}

/// Deferred native focus move validated against `Store::native_focus_serial`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeFocusEffect {
    pub address: AddressEffects,
    pub serial: u64,
    pub target: AnchorTarget,
}

/// Result of `focus_address`, separating deferred new-tab focus from immediate updates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FocusAddressPlan {
    Defer,
    Immediate(AddressEffects),
}

impl Store {
    /// Current command-bar snapshot shaped for `KrBrowser::address_state_changed`.
    #[must_use]
    pub fn address_state(&self) -> AddressStateSnapshot<'_> {
        let bar = &self.command_bar;
        let mut flags = Flags::EMPTY;
        // During a chat, the browser believes that its address field is closed.
        let open = bar.open && bar.mode != BarMode::Chat;
        flags.set(AddressFlag::Open, open);
        flags.set(
            AddressFlag::Focused,
            open && self.navigation.address_focused(),
        );
        flags.set(AddressFlag::NewTab, open && bar.launcher);
        flags.set(AddressFlag::ShowsKeywords, true);
        flags.set(AddressFlag::Keyword, open && bar.keyword.is_some());
        flags.set(AddressFlag::Chat, bar.chatting());
        let reported = bar.open && !bar.mode.stays_local();
        AddressStateSnapshot {
            flags,
            request_id: bar.browser_request_id(),
            text: if reported { &bar.text } else { "" },
            selection: if reported {
                bar.selection
            } else {
                AddressSelection::default()
            },
            edit_revision: bar.edit_revision,
        }
    }

    /// Monotonic serial incremented on each validated native focus request.
    #[must_use]
    pub const fn native_focus_serial(&self) -> u64 {
        self.native_focus_serial
    }

    /// Last suggestion snapshot recorded when the command bar was presented.
    #[must_use]
    pub const fn rendered_command_bar(&self) -> RenderedCommandBar {
        self.command_bar.rendered()
    }

    /// Records the presented suggestion batch so subsequent keyboard and pointer
    /// events act on the rows actually shown (`shell.cpp:1247-1250`).
    pub fn record_presented_command_bar(&mut self) {
        let bar = &mut self.command_bar;
        let request_id = bar.request_id();
        let generation = bar.generation;
        let count = bar.suggestions().len();
        let selected = bar.selected();
        bar.set_rendered(request_id, generation, count, selected);
    }

    /// Tracks address input focus and reports loading/dictation side effects
    /// (`loading_controller.cpp:11-22`).
    #[must_use]
    pub fn set_address_focused(&mut self, focused: bool) -> AddressFocusEffects {
        if !self.navigation.set_address_focused(focused) {
            return AddressFocusEffects::default();
        }
        AddressFocusEffects {
            changes: Changes::from(Dirty::Loading)
                | change(Dirty::CommandBar, self.command_bar.open),
            notify_address_state: true,
            stop_dictation: !focused,
            begin_dictation_if_pending: focused,
        }
    }

    /// Marks the active command-bar open as pointer-triggered (`shell.cpp:759-763`).
    #[must_use]
    pub fn set_command_pointer_origin(&mut self) -> Changes {
        let was = self.command_bar.pointer_open;
        self.command_bar.set_pointer_origin();
        change(Dirty::CommandBar, self.command_bar.pointer_open != was)
    }

    /// Replaces text with the caret at the end (`shell.cpp:765-769`).
    #[must_use]
    pub fn set_command_text(&mut self, text: &str, supports_snapshots: bool) -> AddressEffects {
        let Some(length) = address_text_length(text.as_bytes(), None) else {
            return AddressEffects::default();
        };
        let selection = AddressSelection {
            start: length,
            end: length,
            composing: false,
        };
        self.edit_address(text.to_owned(), selection, supports_snapshots)
    }

    /// Applies a local editor or IME change and issues a suggestion query when needed
    /// (`shell.cpp:771-800`).
    #[must_use]
    pub fn edit_address(
        &mut self,
        text: String,
        selection: AddressSelection,
        supports_snapshots: bool,
    ) -> AddressEffects {
        if !self.command_bar.open
            || address_text_length(text.as_bytes(), Some(selection)).is_none()
            || (text == self.command_bar.text && selection == self.command_bar.selection)
        {
            return AddressEffects::default();
        }
        match self.command_bar.mode {
            BarMode::Address => {}
            BarMode::TabSearch => return self.edit_tab_search(text, selection),
            BarMode::Chat => return AddressEffects::default(),
        }
        let changed = text != self.command_bar.text;
        let committed = self.command_bar.selection.composing && !selection.composing;
        if (changed && !selection.composing) || committed {
            self.command_bar.mark_typed();
        }

        let mut cancel_suggestions = None;
        let mut request_id = self.command_bar.request_id();
        if changed || committed {
            cancel_suggestions = request_id;
            request_id = Some(self.command_bar.set_text(text.clone()));
        }
        self.command_bar.set_edit(text.clone(), selection, true);

        let query_suggestions = if selection.composing || (!changed && !committed) {
            None
        } else if text.is_empty() && !supports_snapshots {
            if let Some(request) = request_id {
                let _accepted = self.command_bar.set_suggestions(request, Vec::new(), 0);
            }
            None
        } else {
            request_id.map(|request| AddressQuery { request, text })
        };

        AddressEffects {
            changes: Dirty::CommandBar.into(),
            cancel_suggestions,
            query_suggestions,
            notify_address_state: true,
            stop_dictation: true,
            ..AddressEffects::default()
        }
    }

    /// Moves selection cyclically across the current or rendered suggestion list
    /// (`shell.cpp:802-826`).
    #[must_use]
    pub fn move_command_selection(
        &mut self,
        delta: i32,
        supports_snapshots: bool,
    ) -> AddressSelectionEffect {
        let bar = &mut self.command_bar;
        if !bar.open || bar.selection.composing {
            return AddressSelectionEffect::default();
        }
        if supports_snapshots && !bar.mode.stays_local() {
            let rendered = bar.rendered();
            let Some(request) = rendered.request_id else {
                return AddressSelectionEffect::default();
            };
            if bar.request_id() != Some(request) || rendered.generation == 0 || rendered.count == 0
            {
                return AddressSelectionEffect::default();
            }
            let Some(next) = cyclic_selection(rendered.selected, rendered.count, delta) else {
                return AddressSelectionEffect::default();
            };
            bar.record_rendered_selection(Some(request), rendered.generation, Some(next));
            if bar.generation == rendered.generation {
                bar.set_selection(Some(next));
            }
            return AddressSelectionEffect {
                changes: Dirty::CommandBar.into(),
                select_snapshot: Some(SuggestionSnapshotTarget {
                    request,
                    generation: rendered.generation,
                    index: next,
                }),
            };
        }
        let prev = bar.selected();
        bar.move_selection(delta);
        AddressSelectionEffect {
            changes: change(Dirty::CommandBar, bar.selected() != prev),
            select_snapshot: None,
        }
    }

    /// Submits the highlighted suggestion or typed address (`shell.cpp:828-841`).
    #[must_use]
    pub fn accept_command(
        &mut self,
        disposition: Disposition,
        supports_snapshots: bool,
    ) -> AddressEffects {
        let bar = &self.command_bar;
        if bar.selection.composing {
            return AddressEffects {
                stop_dictation: true,
                ..AddressEffects::default()
            };
        }
        let (count, selected) = if supports_snapshots && !bar.mode.stays_local() {
            let rendered = bar.rendered();
            (rendered.count, rendered.selected)
        } else {
            (bar.suggestions().len(), bar.selected())
        };
        let suggestion = if count == 0 { None } else { selected };
        let mut effects = self.submit_command(suggestion, disposition, supports_snapshots);
        effects.stop_dictation = true;
        effects
    }

    /// Submits an explicit suggestion row by index (`shell.cpp:843-847`).
    #[must_use]
    pub fn choose_suggestion(
        &mut self,
        index: usize,
        disposition: Disposition,
        supports_snapshots: bool,
    ) -> AddressEffects {
        if self.command_bar.selection.composing {
            return AddressEffects::default();
        }
        self.submit_command(Some(index), disposition, supports_snapshots)
    }

    /// Closes the command bar and produces the navigation or suggestion acceptance
    /// intent before host callbacks execute (`shell.cpp:1028-1066`).
    #[must_use]
    pub fn submit_command(
        &mut self,
        suggestion: Option<usize>,
        disposition: Disposition,
        supports_snapshots: bool,
    ) -> AddressEffects {
        if !self.command_bar.open {
            return AddressEffects::default();
        }
        match self.command_bar.mode {
            BarMode::Address => {}
            BarMode::TabSearch => return self.submit_tab_search(suggestion),
            BarMode::Chat => return self.submit_chat(suggestion, disposition),
        }
        let disposition = self.command_bar.disposition(disposition);
        let request = self.command_bar.request_id();
        let rendered = self.command_bar.rendered();
        let valid_snapshot = |index: usize| -> Option<(NonZeroU32, u64)> {
            let req = request?;
            if Some(req) == rendered.request_id
                && rendered.generation != 0
                && index < rendered.count
            {
                Some((req, rendered.generation))
            } else {
                None
            }
        };
        let submit = if let Some(index) = suggestion {
            if supports_snapshots {
                if let Some((req, generation)) = valid_snapshot(index) {
                    let submit = AddressSubmitAction::AcceptSuggestionSnapshot {
                        request: req,
                        generation,
                        index,
                        disposition,
                    };
                    if self.command_bar.completes(generation, index) {
                        // The browser finishes the text, and the field goes on.
                        return AddressEffects {
                            submit,
                            ..AddressEffects::default()
                        };
                    }
                    submit
                } else if !self.command_bar.text.is_empty() {
                    AddressSubmitAction::Navigate {
                        text: self.command_bar.text.clone(),
                        disposition,
                    }
                } else {
                    AddressSubmitAction::None
                }
            } else if index < self.command_bar.suggestions().len() {
                AddressSubmitAction::AcceptSuggestion {
                    request,
                    index,
                    disposition,
                }
            } else if !self.command_bar.text.is_empty() {
                AddressSubmitAction::Navigate {
                    text: self.command_bar.text.clone(),
                    disposition,
                }
            } else {
                AddressSubmitAction::None
            }
        } else if !self.command_bar.text.is_empty() || self.command_bar.keyword.is_some() {
            // Without words, the browser opens the chosen site itself.
            AddressSubmitAction::Navigate {
                text: self.command_bar.text.clone(),
                disposition,
            }
        } else {
            AddressSubmitAction::None
        };

        let container = self.command_bar.container.take();
        let changes = self.close_address();
        AddressEffects {
            changes,
            cancel_suggestions: request,
            submit,
            container,
            notify_address_state: true,
            focus_page: !self.command_bar.open,
            ..AddressEffects::default()
        }
    }

    /// Validates deleting a snapshot suggestion (`address_controller.cpp:60-72`).
    #[must_use]
    pub fn delete_suggestion(
        &self,
        request: NonZeroU32,
        generation: u64,
        index: usize,
        can_delete: bool,
    ) -> Option<SuggestionSnapshotTarget> {
        let bar = &self.command_bar;
        let rendered = bar.rendered();
        let valid = can_delete
            && bar.open
            && !bar.selection.composing
            && generation != 0
            && bar.request_id() == Some(request)
            && generation == bar.generation
            && rendered.request_id == Some(request)
            && generation == rendered.generation
            && bar.suggestions().get(index).is_some_and(|s| s.deletable);
        valid.then_some(SuggestionSnapshotTarget {
            request,
            generation,
            index,
        })
    }

    /// Determines whether an address-bar key event stops dictation or forwards to
    /// the host (`address_controller.cpp:44-55`).
    #[must_use]
    pub fn address_key_action(
        &self,
        key: AddressKey,
        modifiers: Flags<AddressModifier>,
        dictation_active: bool,
    ) -> AddressKeyAction {
        let bar = &self.command_bar;
        if dictation_active && key == AddressKey::Escape && !bar.selection.composing {
            return AddressKeyAction::StopDictation;
        }
        if bar.open
            && !bar.mode.stays_local()
            && !bar.selection.composing
            && route_address_key(key, modifiers) == AddressKeyRoute::Address
        {
            return AddressKeyAction::ForwardToBrowser;
        }
        AddressKeyAction::None
    }

    pub(super) fn close_address_effects(&mut self) -> AddressEffects {
        if !self.command_bar.open {
            return AddressEffects {
                stop_dictation: true,
                ..AddressEffects::default()
            };
        }
        let cancel_suggestions = self.command_bar.browser_request_id();
        let changes = self.close_address();
        AddressEffects {
            changes,
            cancel_suggestions,
            notify_address_state: true,
            stop_dictation: true,
            ..AddressEffects::default()
        }
    }
}
