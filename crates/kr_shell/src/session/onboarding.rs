//! First-run setup: opening, answers sent to the browser, and the hand-off to
//! the window (`onboarding_controller.cpp`).

use std::rc::Rc;

use gpui::Context;
use kr_core::{
    core::{
        geometry::{Point, Rect},
        ids::{ImportSourceId, SearchEngineId},
        result::{Error, ErrorCode, Result as CoreResult},
    },
    model::{
        layout::LayoutPrefs,
        onboarding::{
            ImportData, OnboardingAction, OnboardingCapabilities, OnboardingOutcome, OnboardingStep,
        },
        settings::LayoutChoice,
        window::Element,
        workspace_theme::ThemeEdit,
    },
    state::{
        onboarding_state::OnboardingState,
        store::{Changes, OnboardingRequest, OnboardingUpdate},
    },
};

use super::ShellSession;
use crate::host::{ChromeSurface, TextInputSurface};

impl ShellSession {
    const ONBOARDING_INPUT: TextInputSurface = TextInputSurface::Chrome(ChromeSurface::Onboarding);

    /// First-run setup, open or not.
    #[must_use]
    pub const fn onboarding(&self) -> &OnboardingState {
        self.store.onboarding()
    }

    /// Where the setup card is going, in window client DIPs. Empty while no
    /// card is on screen.
    #[must_use]
    pub const fn onboarding_card(&self) -> Rect {
        self.onboarding_card
    }

    /// Keeps the strip that moves the window clear of the card.
    pub(crate) fn set_onboarding_card(&mut self, card: Rect, cx: &mut Context<Self>) {
        if self.onboarding_card != card {
            self.onboarding_card = card;
            cx.notify();
        }
    }

    /// Gives setup the keyboard. The window may have lost it to another app
    /// while setup still counts as the text surface, so it is published anew.
    pub(crate) fn focus_onboarding(&mut self, cx: &mut Context<Self>) {
        if self.store.onboarding().open {
            self.claim_text_input(Self::ONBOARDING_INPUT, cx);
        }
    }

    /// Opens setup over the whole window, on `step` or the next one that
    /// applies. An open flow stays where it is.
    pub fn show_onboarding(
        &mut self,
        first_run: bool,
        step: OnboardingStep,
        cx: &mut Context<Self>,
    ) -> CoreResult {
        if !self.browser.can_onboard() {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "the browser cannot record onboarding",
            ));
        }
        if self.store.onboarding().open {
            return Ok(());
        }
        self.close_settings(cx);
        self.finish_theme_editor(cx);
        self.dismiss_boost_editor(cx);
        self.dismiss_library(cx);
        self.cancel_inline_rename(cx);
        self.dismiss_folder_menu(None, cx);
        let opened = self.store.open_onboarding(
            first_run,
            OnboardingCapabilities {
                layout: self.browser.can_edit_layout(),
                theme: self.browser.can_edit_workspace_theme(),
                import: self.browser.can_import(),
                search: self.browser.can_choose_search(),
                privacy: self.browser.can_edit_privacy_features(),
                default_browser: self.browser.can_set_default_browser(),
                sync: self.browser.can_sync(),
            },
        );
        let mut landings = Changes::EMPTY;
        for anchor in self.caption_controls.borrow().host_anchors() {
            landings |= self.store.set_onboarding_landing(*anchor);
        }
        // The catalog is watched for the whole flow, so the privacy step knows
        // whether it has anything to offer before the user reaches it.
        let privacy_was_visible = self.store.privacy_features().visible;
        let privacy = self.store.set_privacy_visible(
            true,
            self.browser.can_edit_privacy_features(),
            self.browser.can_relaunch_browser(),
        );
        self.apply_menu_update(opened, cx);
        self.apply_changes(landings | privacy, cx);
        self.onboarding_card = Rect::default();
        // The window hosting setup is opened from this entity's observers.
        cx.notify();
        let browser = Rc::clone(&self.browser);
        let session = cx.weak_entity();
        let serial = self.store.onboarding().open_serial;
        cx.defer(move |cx| {
            browser.onboarding_visibility_changed(true, cx);
            if !privacy_was_visible {
                browser.privacy_features_visibility_changed(true, cx);
            }
            // The browser may publish its catalogs from those calls, so the
            // first step is resolved after them.
            cx.defer(move |cx| {
                drop(session.update(cx, |session, cx| {
                    if session.store.onboarding().open_serial == serial {
                        let update = session.store.start_onboarding_at(step);
                        session.apply_onboarding(update, cx);
                    }
                }));
            });
        });
        self.watch_sync(cx);
        Ok(())
    }

    fn apply_onboarding(&mut self, update: OnboardingUpdate, cx: &mut Context<Self>) {
        self.apply_changes(update.changes, cx);
        if update.theme.is_none() && update.request.is_none() && update.finished.is_none() {
            return;
        }
        let browser = Rc::clone(&self.browser);
        let session = cx.weak_entity();
        cx.defer(move |cx| {
            if let Some(theme) = update.theme {
                browser.edit_workspace_theme(theme.space, &theme.value, theme.save, cx);
            }
            if let Some(request) = update.request {
                let accepted = match request {
                    OnboardingRequest::Import { source, items, .. } => {
                        browser.start_import(source, items, cx)
                    }
                    OnboardingRequest::Search { engine, .. } => {
                        browser.choose_search_engine(engine, cx)
                    }
                };
                if let Err(error) = &accepted {
                    log::warn!("onboarding: the browser refused an answer: {error}");
                }
                drop(session.update(cx, |session, cx| {
                    let changes = session
                        .store
                        .settle_onboarding_request(request, accepted.is_ok());
                    session.apply_changes(changes, cx);
                }));
            }
            if let Some((outcome, step)) = update.finished {
                browser.onboarding_finished(outcome, step, cx);
            }
        });
    }

    pub(crate) fn run_onboarding_action(
        &mut self,
        action: OnboardingAction,
        cx: &mut Context<Self>,
    ) {
        let update = self.store.run_onboarding_action(action);
        self.apply_onboarding(update, cx);
    }

    pub(crate) fn hover_onboarding_layout(
        &mut self,
        choice: Option<LayoutChoice>,
        cx: &mut Context<Self>,
    ) {
        let changes = self.store.hover_onboarding_layout(choice);
        self.apply_changes(changes, cx);
    }

    pub(crate) fn choose_onboarding_layout(
        &mut self,
        choice: LayoutChoice,
        cx: &mut Context<Self>,
    ) {
        let chosen = self.store.choose_onboarding_layout(choice);
        self.apply_onboarding_layout(chosen, cx);
    }

    pub(crate) fn choose_onboarding_side(&mut self, right: bool, cx: &mut Context<Self>) {
        let chosen = self.store.choose_onboarding_side(right);
        self.apply_onboarding_layout(chosen, cx);
    }

    fn apply_onboarding_layout(
        &mut self,
        chosen: Option<(LayoutPrefs, Changes)>,
        cx: &mut Context<Self>,
    ) {
        let Some((prefs, changes)) = chosen else {
            return;
        };
        self.apply_changes(changes, cx);
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| browser.set_layout_prefs(prefs, cx));
    }

    pub(crate) fn settle_onboarding_morph(&mut self, serial: u32, cx: &mut Context<Self>) {
        let changes = self.store.settle_onboarding_morph(serial);
        self.apply_changes(changes, cx);
    }

    /// Drags the primary colour over the page area.
    pub(crate) fn paint_onboarding_color(&mut self, client: Point, cx: &mut Context<Self>) {
        let layout = self.layout;
        let update = self.store.paint_onboarding_color(client, &layout);
        self.apply_onboarding(update, cx);
    }

    /// Applies a colour control pressed at `origin`, in window client DIPs.
    pub(crate) fn edit_onboarding_theme(
        &mut self,
        edit: ThemeEdit,
        origin: Point,
        cx: &mut Context<Self>,
    ) {
        let update = self.store.edit_onboarding_theme(edit, origin);
        self.apply_onboarding(update, cx);
    }

    pub(crate) fn choose_onboarding_import(
        &mut self,
        source: Option<ImportSourceId>,
        cx: &mut Context<Self>,
    ) {
        let changes = self.store.choose_onboarding_import(source);
        self.apply_changes(changes, cx);
    }

    pub(crate) fn toggle_onboarding_import(
        &mut self,
        item: ImportData,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let changes = self.store.toggle_onboarding_import(item, enabled);
        self.apply_changes(changes, cx);
    }

    pub(crate) fn choose_onboarding_search(
        &mut self,
        engine: SearchEngineId,
        cx: &mut Context<Self>,
    ) {
        let changes = self.store.choose_onboarding_search(engine);
        self.apply_changes(changes, cx);
    }

    /// Asks Windows, through the browser, to make Krypton the default. The
    /// browser publishes the answer once Windows returns it.
    pub(crate) fn request_onboarding_default(&mut self, cx: &mut Context<Self>) {
        let Some(changes) = self.store.begin_onboarding_default() else {
            return;
        };
        self.apply_changes(changes, cx);
        let browser = Rc::clone(&self.browser);
        let session = cx.weak_entity();
        cx.defer(move |cx| {
            if let Err(error) = browser.ask_default_browser(cx) {
                log::warn!("onboarding: the default browser request failed: {error}");
                drop(session.update(cx, |session, cx| {
                    let changes = session.store.reject_onboarding_default();
                    session.apply_changes(changes, cx);
                }));
            }
        });
    }

    /// Marks an accepted privacy choice on the security control.
    pub(super) fn land_onboarding_privacy(&mut self, cx: &mut Context<Self>) {
        let changes = self.store.land_onboarding(Element::SecurityChip, None);
        self.apply_changes(changes, cx);
    }

    /// Ends setup after its last animation. A finished setup leaves the caret in
    /// the address field, where its card went; a skipped one returns to the page.
    pub(crate) fn close_onboarding(&mut self, cx: &mut Context<Self>) {
        let Some((outcome, changes)) = self.store.close_onboarding() else {
            return;
        };
        let privacy_visible = self.store.privacy_features().visible;
        let privacy = if privacy_visible {
            self.store.set_privacy_visible(
                false,
                self.browser.can_edit_privacy_features(),
                self.browser.can_relaunch_browser(),
            )
        } else {
            Changes::EMPTY
        };
        self.apply_changes(changes | privacy, cx);
        self.onboarding_card = Rect::default();
        self.release_text_input(Self::ONBOARDING_INPUT, cx);
        cx.notify();
        let browser = Rc::clone(&self.browser);
        let session = cx.weak_entity();
        cx.defer(move |cx| {
            browser.onboarding_visibility_changed(false, cx);
            if privacy_visible {
                browser.privacy_features_visibility_changed(false, cx);
            }
            if outcome == OnboardingOutcome::Completed {
                drop(session.update(cx, |session, cx| session.focus_address(true, cx)));
            } else {
                browser.focus_page(cx);
            }
        });
        self.watch_sync(cx);
    }
}
