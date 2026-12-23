//! Routes editor transactions between the views, Store and host.

use std::rc::Rc;

use gpui::{App, AppContext as _, Context};
use kr_core::{
    core::{
        ids::SpaceId,
        result::{Error, ErrorCode, Result},
    },
    model::{
        boost::{BoostDraft, BoostEdit},
        workspace_theme::ThemeEdit,
    },
    state::store::Dirty,
};

use super::ShellSession;
use crate::Browser;

mod popup;
pub(super) use popup::AppearanceHost;

impl ShellSession {
    /// Opens an editor for the requested or active workspace.
    pub fn show_theme_editor(
        &mut self,
        space: Option<SpaceId>,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if !self.browser.can_edit_workspace_theme() || !self.presented() {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "theme editing unavailable",
            ));
        }
        if !self.store.can_open_theme_editor(space) {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "workspace is unavailable",
            ));
        }
        self.finish_theme_editor(cx);
        self.dismiss_boost_editor(cx);
        let update = self.store.open_theme_editor(space)?;
        self.ensure_appearance_host(cx);
        self.apply_menu_update(update, cx);
        Ok(())
    }

    /// Applies one editor change from the current window or a coalesced frame.
    pub fn edit_theme_editor(&mut self, edit: ThemeEdit, cx: &mut Context<Self>) {
        let changes = self.store.edit_theme_draft(edit);
        if changes.has(Dirty::Theme)
            && let Some(editor) = self.store.theme_editor()
        {
            let space = editor.space;
            let generation = editor.generation;
            let value = editor.value.clone();
            let browser = Rc::clone(&self.browser);
            let session = cx.entity().downgrade();
            cx.defer(move |cx| {
                if session.upgrade().is_some_and(|session| {
                    let session = session.read(cx);
                    session.presented()
                        && session.store.theme_editor().is_some_and(|editor| {
                            editor.generation == generation
                                && editor.space == space
                                && editor.value == value
                        })
                }) {
                    browser.edit_workspace_theme(space, &value, false, cx);
                }
            });
        }
        self.apply_changes(changes, cx);
    }

    /// Closes the editor and confirms an edited draft. Every dismissal keeps
    /// the edit, as natively (`Shell::OnThemeEditorDismissed`): Escape, an
    /// outside click and another surface opening all commit it.
    pub fn finish_theme_editor(&mut self, cx: &mut Context<Self>) {
        let (changes, patch) = self.store.finish_theme_draft(true);
        self.apply_changes(changes, cx);
        if let Some((space, value)) = patch {
            let browser = Rc::clone(&self.browser);
            cx.defer(move |cx| browser.edit_workspace_theme(space, &value, true, cx));
        }
    }

    /// Opens a browser draft or resumes it after the native page picker.
    pub fn show_boost_editor(&mut self, value: BoostDraft, cx: &mut Context<Self>) -> Result<()> {
        if !self.browser.can_edit_boost() || !self.presented() {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Boost editing unavailable",
            ));
        }
        let current = self.store.boost_editor();
        let resume = current.open
            && current.picking
            && current.draft.tab == value.tab
            && current.draft.id == value.id
            && current.draft.serial == value.serial
            && current.draft.revision == value.revision;
        // Fresh drafts from the browser carry zero. A picker echoes the
        // nonzero serial issued by this session, including a cancelled pick.
        let incoming_serial = value.serial;
        if incoming_serial != 0 && !resume {
            log::info!(target: "krypton_ui::popup_lifecycle",
                "boost: ignored a draft carrying serial {} that matches no open picker",
                value.serial
            );
            return Ok(());
        }
        if !resume {
            self.dismiss_boost_editor(cx);
            self.finish_theme_editor(cx);
        }
        let update = self.store.open_boost_editor(value)?;
        log::info!(target: "krypton_ui::popup_lifecycle",
            "boost: published serial {} from ABI serial {incoming_serial}, resume={resume}, retiring_menu={:?}",
            self.store.boost_editor().draft.serial,
            update.closed
        );
        self.ensure_appearance_host(cx);
        self.apply_menu_update(update, cx);
        if !resume {
            self.submit_boost(
                BoostEdit::Preview,
                self.store.boost_editor().draft.clone(),
                cx,
            );
        }
        Ok(())
    }

    /// Dispatches through the browser after the view and session leases have ended.
    pub fn submit_boost(&mut self, kind: BoostEdit, value: BoostDraft, cx: &mut Context<Self>) {
        if !self.store.accepts_boost_edit(&value) {
            return;
        }
        let picker = matches!(kind, BoostEdit::Zap | BoostEdit::Focus);
        if picker {
            let changes = self.store.apply_boost_edit(kind, value.clone());
            self.apply_changes(changes, cx);
        }
        let session = cx.entity().downgrade();
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx: &mut App| {
            let Some(session) = session.upgrade() else {
                return;
            };
            if !session.read(cx).store.accepts_boost_edit(&value) {
                return;
            }
            let accepted = browser.edit_boost(kind, &value, cx);
            if kind != BoostEdit::Preview {
                log::info!(target: "krypton_ui::popup_lifecycle", "boost: serial {} host {kind:?} accepted={accepted}", value.serial);
            }
            if picker && !accepted {
                session.update(cx, |session, cx| {
                    let changes = session.store.apply_boost_edit(BoostEdit::Preview, value);
                    session.apply_changes(changes, cx);
                });
            } else if accepted && !picker && kind != BoostEdit::Share {
                session.update(cx, |session, cx| {
                    let changes = session.store.apply_boost_edit(kind, value);
                    session.apply_changes(changes, cx);
                });
            }
        });
    }

    /// Closes the current Boost draft and keeps it, as natively
    /// (`Shell::DismissBoostEditor`): Escape, the close button, an outside
    /// click and another surface opening all commit it. A refused commit
    /// cancels the browser preview instead.
    pub fn dismiss_boost_editor(&mut self, cx: &mut Context<Self>) {
        let editor = self.store.boost_editor();
        if !editor.open {
            return;
        }
        log::info!(target: "krypton_ui::popup_lifecycle", "boost: closing draft {} through commit-on-dismiss",
            editor.draft.serial
        );
        let value = editor.draft.clone();
        let browser = Rc::clone(&self.browser);
        let changes = self
            .store
            .apply_boost_edit(BoostEdit::Commit, value.clone());
        self.apply_changes(changes, cx);
        cx.defer(move |cx| commit_dismissed_boost(&*browser, &value, cx));
    }

    pub(super) fn ensure_appearance_host(&mut self, cx: &mut Context<Self>) {
        if self.appearance_host.is_none() {
            let shell = cx.weak_entity();
            let host = Rc::clone(&self.host);
            let signal = self.editors_signal();
            let appearance = cx.new(|cx| AppearanceHost::new(shell, host, &signal, cx));
            let release = appearance.clone();
            cx.on_release(move |_: &mut Self, cx| release.update(cx, |host, cx| host.destroy(cx)))
                .detach();
            self.appearance_host = Some(appearance);
        }
    }
}

pub(super) fn commit_dismissed_boost(browser: &dyn Browser, value: &BoostDraft, cx: &mut App) {
    let serial = value.serial;
    log::info!(target: "krypton_ui::popup_lifecycle", "boost: serial {serial} sending Commit");
    if browser.edit_boost(BoostEdit::Commit, value, cx) {
        log::info!(target: "krypton_ui::popup_lifecycle", "boost: serial {serial} Commit accepted");
    } else {
        log::info!(target: "krypton_ui::popup_lifecycle", "boost: serial {serial} Commit refused, sending Cancel");
        let accepted = browser.edit_boost(BoostEdit::Cancel, value, cx);
        log::info!(target: "krypton_ui::popup_lifecycle", "boost: serial {serial} Cancel accepted={accepted}");
    }
}
