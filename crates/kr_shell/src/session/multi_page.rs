//! Input and browser intents for split selection, layout options and Glance.

use std::rc::Rc;

use gpui::{App, Context};
use kr_core::{
    core::{
        geometry::Rect,
        ids::TabId,
        result::{Error, ErrorCode, Result},
    },
    model::{
        multi_page::{
            glance::{GlanceIdentity, GlanceState},
            split::{MAX_SPLIT_MEMBERS, SplitEdit, SplitLayout},
        },
        window::WindowFlag,
    },
    presentation::multi_page::present_glance_prompt,
    state::multi_page_state::SplitChooserMode,
};

use crate::{MultiPageCommand, ShellSession};

impl ShellSession {
    /// Shows the split selection dialog, optionally seeded with a host layout.
    pub fn show_split_chooser(
        &mut self,
        layout: Option<SplitLayout>,
        cx: &mut Context<Self>,
    ) -> Result {
        let capabilities = self.browser.multi_page_capabilities();
        if !capabilities.splits
            || layout.is_some_and(|mode| mode.is_snap() && !capabilities.snap_layouts)
        {
            return Err(unavailable());
        }
        let (changes, result) = self.store.open_split_chooser(layout);
        if result.is_ok() {
            self.dismiss_address(cx);
            self.dismiss_tab_preview(true, cx);
        }
        self.apply_changes(changes, cx);
        result
    }

    /// Shows the arrangement popup for a host pane control's client anchor.
    pub fn show_split_options(
        &mut self,
        tab: TabId,
        anchor: Rect,
        cx: &mut Context<Self>,
    ) -> Result {
        if !self.browser.multi_page_capabilities().splits {
            return Err(unavailable());
        }
        let changes = self.store.open_split_options(tab, anchor)?;
        self.dismiss_address(cx);
        self.dismiss_tab_preview(true, cx);
        self.apply_changes(changes, cx);
        Ok(())
    }

    pub(crate) fn dismiss_split_chooser(&mut self, serial: u64, cx: &mut Context<Self>) {
        if self
            .store
            .multi_page()
            .chooser()
            .is_some_and(|chooser| chooser.serial == serial)
        {
            let changes = self.store.dismiss_split_chooser();
            self.apply_changes(changes, cx);
        }
    }

    pub(crate) fn toggle_split_candidate(
        &mut self,
        serial: u64,
        tab: TabId,
        cx: &mut Context<Self>,
    ) {
        let Some(chooser) =
            self.store.multi_page().chooser().filter(|state| {
                state.serial == serial && state.mode == SplitChooserMode::Selection
            })
        else {
            return;
        };
        let picked = chooser.selected().any(|id| id == tab);
        let mut selected = [tab; MAX_SPLIT_MEMBERS];
        let mut count = 0;
        let retained = chooser.selected().filter(|id| *id != tab);
        for (slot, id) in selected.iter_mut().zip(retained) {
            *slot = id;
            count += 1;
        }
        if !picked && let Some(slot) = selected.get_mut(count) {
            *slot = tab;
            count += 1;
        }
        if let Some(selected) = selected.get(..count)
            && let Ok(changes) = self.store.set_split_selection(selected)
        {
            self.apply_changes(changes, cx);
        }
    }

    pub(crate) fn choose_split_layout(
        &mut self,
        serial: u64,
        layout: SplitLayout,
        cx: &mut Context<Self>,
    ) {
        let Some(chooser) = self
            .store
            .multi_page()
            .chooser()
            .filter(|state| state.serial == serial)
        else {
            return;
        };
        if layout.is_snap() && !self.browser.multi_page_capabilities().snap_layouts {
            return;
        }
        match chooser.mode {
            SplitChooserMode::Selection => {
                let changes = self.store.select_split_layout(layout);
                self.apply_changes(changes, cx);
            }
            SplitChooserMode::Layout {
                target,
                group,
                revision,
                ..
            } => {
                if self
                    .store
                    .multi_page()
                    .split_for_tab(target)
                    .is_some_and(|pane| pane.id == group && pane.revision == revision)
                {
                    self.send_split_command(
                        serial,
                        MultiPageCommand::EditSplit {
                            tab: target,
                            group,
                            revision,
                            layout,
                            edit: SplitEdit::Layout(layout),
                        },
                        cx,
                    );
                } else {
                    self.dismiss_split_chooser(serial, cx);
                }
            }
        }
    }

    pub(crate) fn accept_split_chooser(&self, serial: u64, cx: &mut Context<Self>) {
        let pages = self.store.multi_page();
        let Some(chooser) = pages.chooser().filter(|state| {
            state.serial == serial
                && state.mode == SplitChooserMode::Selection
                && state.selected().count() >= 2
        }) else {
            return;
        };
        if chooser.layout.is_snap() && !self.browser.multi_page_capabilities().snap_layouts {
            return;
        }
        let Some(tab) = pages.presented_tab(self.store.tabs().active()) else {
            return;
        };
        let mut members = [None; MAX_SPLIT_MEMBERS];
        for (slot, member) in members.iter_mut().zip(chooser.selected()) {
            *slot = Some(member);
        }
        self.send_split_command(
            serial,
            MultiPageCommand::NewSplit {
                tab,
                members,
                layout: chooser.layout,
            },
            cx,
        );
    }

    fn send_split_command(&self, serial: u64, command: MultiPageCommand, cx: &mut Context<Self>) {
        let Some(expected) = self.store.multi_page().chooser().copied() else {
            return;
        };
        let session = cx.weak_entity();
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            let Some(session) = session.upgrade() else {
                return;
            };
            let live = session.read(cx);
            if !live.presented || live.store.multi_page().chooser() != Some(&expected) {
                return;
            }
            let live_command = match &command {
                MultiPageCommand::NewSplit { tab, members, .. } => {
                    let tabs = live.store.tabs();
                    let pages = live.store.multi_page();
                    pages.presented_tab(tabs.active()) == Some(*tab)
                        && members.iter().flatten().all(|id| tabs.find(*id).is_some())
                }
                MultiPageCommand::EditSplit {
                    tab,
                    group,
                    revision,
                    ..
                } => live
                    .store
                    .multi_page()
                    .split_for_tab(*tab)
                    .is_some_and(|pane| pane.id == *group && pane.revision == *revision),
                MultiPageCommand::CloseGlance { .. }
                | MultiPageCommand::ExpandGlance { .. }
                | MultiPageCommand::SplitGlance { .. }
                | MultiPageCommand::OpenGlance { .. }
                | MultiPageCommand::ChooseSplitLayout { .. }
                | MultiPageCommand::SetSplitLayout { .. } => false,
            };
            if live_command && browser.multi_page_command(&command, cx).is_ok() {
                session.update(cx, |session, cx| session.dismiss_split_chooser(serial, cx));
            }
        });
    }

    /// Reports the identity of the presentable first-use card.
    #[must_use]
    pub fn glance_prompt(&self) -> Option<GlanceState> {
        let flags = self.window_state().flags;
        if !self.presented
            || flags.has(WindowFlag::Fullscreen)
            || flags.has(WindowFlag::TabFullscreen)
            || !self.browser.can_answer_glance_prompt()
        {
            return None;
        }
        let state = present_glance_prompt(self.store.multi_page())?;
        (self.answered_glance != state.identity()).then_some(state)
    }

    /// Answers the live prompt once and dispatches after the card hides.
    pub fn answer_glance_prompt(
        &mut self,
        identity: GlanceIdentity,
        keep: bool,
        cx: &mut Context<Self>,
    ) {
        if self.glance_prompt().and_then(GlanceState::identity) != Some(identity) {
            return;
        }
        self.answered_glance = Some(identity);
        let host = self.multi_page_host.clone();
        let session = cx.weak_entity();
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            host.update(cx, |host, cx| host.hide_prompt(identity, cx));
            if session.upgrade().is_some_and(|session| {
                let session = session.read(cx);
                session.presented
                    && present_glance_prompt(session.store.multi_page())
                        .and_then(GlanceState::identity)
                        == Some(identity)
            }) {
                browser.answer_glance_prompt(keep, cx);
            }
        });
    }

    /// Gives the Glance card keyboard focus after the native host accepts F6.
    pub fn focus_glance_prompt(session: &gpui::Entity<Self>, cx: &mut App) -> bool {
        let host = session.read(cx).multi_page_host.clone();
        host.update(cx, |host, cx| host.focus_prompt(cx))
    }
}

fn unavailable() -> Error {
    Error::new(ErrorCode::Unsupported, "Split controls are unavailable")
}
