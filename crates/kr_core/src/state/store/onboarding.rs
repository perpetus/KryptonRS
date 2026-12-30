//! First-run setup: its steps, its drafts and what each answer asks of the
//! browser (`onboarding_controller.cpp`).

use crate::{
    core::{
        flags::Flags,
        geometry::Point,
        ids::{ImageId, ImportSourceId, SearchEngineId, SpaceId},
    },
    model::{
        browser_services::DefaultBrowserFlag,
        layout::LayoutPrefs,
        onboarding::{
            ImportData, ImportPhase, OnboardingAction, OnboardingCapabilities, OnboardingOutcome,
            OnboardingStep,
        },
        settings::{LayoutChoice, LayoutEdit},
        window::{Anchor, Element},
        workspace_theme::{ThemeEdit, ThemeScheme, WorkspaceTheme, theme_from_accent},
    },
    presentation::{
        onboarding::{
            geometry::{color_field_point, onboarding_color_field},
            steps::OnboardingFlow,
        },
        settings::layout::{
            LayoutOption, edit_layout, layout_option_available, select_layout, selected_layout,
        },
    },
    state::onboarding_state::OnboardingDirection,
};

use super::{
    Changes, Dirty, MenuUpdate, Store, appearance_editors::AppearanceDismissalSource, change,
};
use crate::layout::shell_layout::ShellLayout;

/// A window theme for the browser to show, and whether to save it.
#[derive(Clone, Debug, PartialEq)]
pub struct OnboardingTheme {
    pub space: Option<SpaceId>,
    pub value: WorkspaceTheme,
    pub save: bool,
}

/// An answer the browser may refuse. Its icon flies to the chrome once it is
/// accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnboardingRequest {
    Import {
        source: ImportSourceId,
        items: Flags<ImportData>,
        icon: Option<ImageId>,
    },
    Search {
        engine: SearchEngineId,
        icon: Option<ImageId>,
    },
}

/// Result of one onboarding step or answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OnboardingUpdate {
    pub changes: Changes,
    pub theme: Option<OnboardingTheme>,
    pub request: Option<OnboardingRequest>,
    /// The flow ended here, with the step it ended on.
    pub finished: Option<(OnboardingOutcome, OnboardingStep)>,
}

impl OnboardingUpdate {
    fn redraw(mut self) -> Self {
        self.changes |= Dirty::Onboarding.into();
        self
    }
}

impl Store {
    /// The state that decides which steps apply.
    #[must_use]
    pub const fn onboarding_flow(&self) -> OnboardingFlow<'_> {
        OnboardingFlow {
            state: &self.onboarding,
            privacy: &self.privacy_features,
            services: &self.browser_services,
            sync: self.sync.as_ref(),
        }
    }

    /// Whether the current step accepts an answer.
    fn answering(&self, step: OnboardingStep) -> bool {
        self.onboarding.open && !self.onboarding.finishing && self.onboarding.step == step
    }

    /// Opens on the first card and closes everything that was over the page.
    /// Import sources from an earlier run are dropped: the browser publishes
    /// them again once it learns that setup is visible.
    #[must_use]
    pub fn open_onboarding(
        &mut self,
        first_run: bool,
        capabilities: OnboardingCapabilities,
    ) -> MenuUpdate {
        if self.onboarding.open {
            return MenuUpdate::default();
        }
        let changes = self.dismiss_switcher()
            | self.dismiss_preview()
            | self.dismiss_split_chooser()
            | self.close_address()
            | self.close_library()
            | self.close_inbox()
            | self.close_editors(AppearanceDismissalSource::Onboarding);
        self.onboarding.reset();
        self.onboarding.open = true;
        self.onboarding.first_run = first_run;
        self.onboarding.open_serial = self.onboarding.open_serial.wrapping_add(1);
        self.onboarding.step_serial = 1;
        self.onboarding.capabilities = capabilities;
        MenuUpdate {
            closed: self.menus.retire(),
            changes: changes | Dirty::Onboarding.into() | Dirty::Layout.into(),
            ..MenuUpdate::default()
        }
    }

    /// Records where a chrome control is, for answers to land on.
    #[must_use]
    pub fn set_onboarding_landing(&mut self, anchor: Anchor) -> Changes {
        change(Dirty::Onboarding, self.onboarding.set_landing(anchor))
    }

    /// Starts on `step`, or on the next one that applies.
    #[must_use]
    pub fn start_onboarding_at(&mut self, step: OnboardingStep) -> OnboardingUpdate {
        if !self.onboarding.open || step == OnboardingStep::Ignition {
            return OnboardingUpdate::default();
        }
        let flow = self.onboarding_flow();
        let step = if flow.available(step) {
            step
        } else {
            flow.next_step(step, Some(OnboardingDirection::Forward))
        };
        self.go_to_onboarding_step(step, OnboardingDirection::Forward)
    }

    /// Runs a card button or key.
    #[must_use]
    pub fn run_onboarding_action(&mut self, action: OnboardingAction) -> OnboardingUpdate {
        if !self.onboarding.open || self.onboarding.finishing {
            return OnboardingUpdate::default();
        }
        let step = self.onboarding.step;
        match action {
            OnboardingAction::Next | OnboardingAction::Finish if step == OnboardingStep::Ready => {
                self.finish_onboarding(OnboardingOutcome::Completed)
            }
            OnboardingAction::Next => {
                let committed = self.commit_onboarding_step();
                let next = self
                    .onboarding_flow()
                    .next_step(step, Some(OnboardingDirection::Forward));
                let moved = self.go_to_onboarding_step(next, OnboardingDirection::Forward);
                OnboardingUpdate {
                    changes: committed.changes | moved.changes,
                    theme: committed.theme.or(moved.theme),
                    request: committed.request,
                    finished: None,
                }
            }
            OnboardingAction::Back => {
                if step == OnboardingStep::Ignition {
                    return OnboardingUpdate::default();
                }
                let previous = self
                    .onboarding_flow()
                    .next_step(step, Some(OnboardingDirection::Back));
                self.leave_for(previous, OnboardingDirection::Back)
            }
            OnboardingAction::Recommended => {
                self.leave_for(OnboardingStep::Ready, OnboardingDirection::Forward)
            }
            OnboardingAction::Skip => self.finish_onboarding(OnboardingOutcome::Skipped),
            OnboardingAction::Finish => OnboardingUpdate::default(),
        }
    }

    /// Leaves the current step without keeping its answer.
    fn leave_for(
        &mut self,
        step: OnboardingStep,
        direction: OnboardingDirection,
    ) -> OnboardingUpdate {
        let left = self.leave_onboarding_color(false);
        let moved = self.go_to_onboarding_step(step, direction);
        OnboardingUpdate {
            changes: left.changes | moved.changes,
            theme: left.theme.or(moved.theme),
            ..OnboardingUpdate::default()
        }
    }

    fn go_to_onboarding_step(
        &mut self,
        step: OnboardingStep,
        direction: OnboardingDirection,
    ) -> OnboardingUpdate {
        let state = &mut self.onboarding;
        if state.step == step {
            return OnboardingUpdate::default();
        }
        state.step = step;
        state.direction = direction;
        state.step_serial = state.step_serial.wrapping_add(1);
        state.ghost = None;
        state.chrome_veiled = false;
        if step == OnboardingStep::Color {
            self.enter_onboarding_color()
        } else {
            OnboardingUpdate::default()
        }
        .redraw()
    }

    /// Starts from the saved theme, or one derived from the Space's colour, and
    /// keeps a draft from an earlier visit.
    fn enter_onboarding_color(&mut self) -> OnboardingUpdate {
        if !self.onboarding.capabilities.theme {
            return OnboardingUpdate::default();
        }
        let space = self.workspaces.active();
        if !self.onboarding.theme_ready || self.onboarding.theme_space != space {
            let current = self.themes.theme_for(space, &self.onboarding).cloned();
            let value = current
                .as_ref()
                .filter(|theme| theme.customized)
                .cloned()
                .unwrap_or_else(|| {
                    let accent = space
                        .and_then(|id| self.workspaces.find(id))
                        .map_or(self.window.theme.accent, |space| space.color);
                    theme_from_accent(
                        accent,
                        current
                            .as_ref()
                            .map_or(ThemeScheme::System, |theme| theme.scheme),
                    )
                });
            let state = &mut self.onboarding;
            state.theme_ready = true;
            state.theme_space = space;
            state.theme = value;
            state.theme_before = current.unwrap_or_default();
            state.theme_edited = false;
        }
        let changed = self.onboarding.set_theme_editing(true);
        OnboardingUpdate {
            changes: change(Dirty::Theme, changed),
            theme: self
                .onboarding
                .theme_edited
                .then(|| self.onboarding_theme(false)),
            ..OnboardingUpdate::default()
        }
    }

    /// Ends the live preview. Leaving without saving puts the browser's theme
    /// back and keeps the draft for a return visit.
    fn leave_onboarding_color(&mut self, save: bool) -> OnboardingUpdate {
        if !self.onboarding.set_theme_editing(false) {
            return OnboardingUpdate::default();
        }
        let mut update = OnboardingUpdate {
            changes: Dirty::Theme.into(),
            ..OnboardingUpdate::default()
        };
        if !self.onboarding.theme_edited {
            return update;
        }
        if save {
            self.onboarding.theme_edited = false;
            self.onboarding.theme_before = self.onboarding.theme.clone();
            let theme = self.onboarding_theme(true);
            // The window keeps the colour until the browser confirms it.
            let _shown = self.themes.set_theme(theme.space, theme.value.clone());
            update.theme = Some(theme);
        } else {
            update.theme = Some(OnboardingTheme {
                space: self.onboarding.theme_space,
                value: self.onboarding.theme_before.clone(),
                save: false,
            });
        }
        update
    }

    fn onboarding_theme(&self, save: bool) -> OnboardingTheme {
        OnboardingTheme {
            space: self.onboarding.theme_space,
            value: self.onboarding.theme.clone(),
            save,
        }
    }

    fn commit_onboarding_step(&mut self) -> OnboardingUpdate {
        let step = self.onboarding.step;
        let mut update = match step {
            OnboardingStep::Color => self.leave_onboarding_color(true),
            OnboardingStep::Import => OnboardingUpdate {
                request: self.commit_onboarding_import(),
                ..OnboardingUpdate::default()
            },
            OnboardingStep::Search => self.commit_onboarding_search(),
            OnboardingStep::Ignition
            | OnboardingStep::Shape
            | OnboardingStep::Sync
            | OnboardingStep::Privacy
            | OnboardingStep::DefaultBrowser
            | OnboardingStep::Ready => OnboardingUpdate::default(),
        };
        self.onboarding.committed |= step.into();
        update.changes |= Dirty::Onboarding.into();
        update
    }

    fn commit_onboarding_import(&mut self) -> Option<OnboardingRequest> {
        let state = &mut self.onboarding;
        let busy = state.import_requested
            || matches!(
                state.import.phase,
                ImportPhase::Running | ImportPhase::Succeeded
            );
        let source = state.find_import_source(state.draft.import_source?)?;
        let (source, items, icon) = (
            source.id,
            state.draft.import_items & source.items,
            source.icon,
        );
        if busy || items.is_empty() {
            return None;
        }
        state.import_requested = true;
        Some(OnboardingRequest::Import {
            source,
            items,
            icon,
        })
    }

    fn commit_onboarding_search(&mut self) -> OnboardingUpdate {
        let current = self.browser_services.default_engine();
        let Some(engine) = self
            .onboarding
            .draft
            .engine
            .or(current)
            .and_then(|id| self.browser_services.find_search_engine(id))
        else {
            return OnboardingUpdate::default();
        };
        let (engine, icon) = (engine.id, engine.icon);
        if current == Some(engine) {
            return OnboardingUpdate {
                changes: self.land_onboarding(Element::Address, icon),
                ..OnboardingUpdate::default()
            };
        }
        OnboardingUpdate {
            request: Some(OnboardingRequest::Search { engine, icon }),
            ..OnboardingUpdate::default()
        }
    }

    /// Applies the browser's answer to a request.
    #[must_use]
    pub fn settle_onboarding_request(
        &mut self,
        request: OnboardingRequest,
        accepted: bool,
    ) -> Changes {
        if !self.onboarding.open {
            return Changes::EMPTY;
        }
        match (request, accepted) {
            (OnboardingRequest::Import { icon, .. }, true) => {
                self.land_onboarding(Element::Library, icon)
            }
            (OnboardingRequest::Import { .. }, false) => {
                self.onboarding.import_requested = false;
                Dirty::Onboarding.into()
            }
            (OnboardingRequest::Search { icon, .. }, true) => {
                self.land_onboarding(Element::Address, icon)
            }
            (OnboardingRequest::Search { .. }, false) => Changes::EMPTY,
        }
    }

    /// Sends an answer's icon to the control that now holds it, if it shows.
    #[must_use]
    pub fn land_onboarding(&mut self, target: Element, icon: Option<ImageId>) -> Changes {
        if !self.onboarding.open || self.onboarding.landing(target).is_none() {
            return Changes::EMPTY;
        }
        let flight = &mut self.onboarding.flight;
        flight.target = target;
        flight.icon = icon;
        flight.serial = flight.serial.wrapping_add(1);
        Dirty::Onboarding.into()
    }

    /// Previews the layout under the pointer or focus.
    #[must_use]
    pub fn hover_onboarding_layout(&mut self, choice: Option<LayoutChoice>) -> Changes {
        if !self.answering(OnboardingStep::Shape) || self.onboarding.chrome_veiled {
            return Changes::EMPTY;
        }
        let prefs = *self.window.prefs();
        let ghost = choice
            .filter(|&choice| choice != selected_layout(&prefs))
            .map(|choice| select_layout(prefs, choice));
        let changed = self.onboarding.ghost != ghost;
        self.onboarding.ghost = ghost;
        change(Dirty::Onboarding, changed)
    }

    /// Chooses a layout. The chrome is veiled while the browser applies it, and
    /// its outline morphs meanwhile.
    #[must_use]
    pub fn choose_onboarding_layout(
        &mut self,
        choice: LayoutChoice,
    ) -> Option<(LayoutPrefs, Changes)> {
        self.morph_onboarding_layout(select_layout(*self.window.prefs(), choice))
    }

    /// Chooses which side the sidebar is on.
    #[must_use]
    pub fn choose_onboarding_side(&mut self, right: bool) -> Option<(LayoutPrefs, Changes)> {
        let prefs = *self.window.prefs();
        if !layout_option_available(&prefs, LayoutOption::SidebarRight) {
            return None;
        }
        self.morph_onboarding_layout(edit_layout(prefs, LayoutEdit::SidebarRight(right)))
    }

    fn morph_onboarding_layout(&mut self, prefs: LayoutPrefs) -> Option<(LayoutPrefs, Changes)> {
        if !self.answering(OnboardingStep::Shape)
            || !self.onboarding.capabilities.layout
            || prefs.flags == self.window.prefs().flags
        {
            return None;
        }
        let state = &mut self.onboarding;
        state.ghost = Some(prefs);
        state.chrome_veiled = true;
        state.morph_serial = state.morph_serial.wrapping_add(1);
        Some((prefs, Dirty::Onboarding.into()))
    }

    /// Shows whatever chrome the browser has confirmed once the outline settles.
    #[must_use]
    pub fn settle_onboarding_morph(&mut self, serial: u32) -> Changes {
        let state = &mut self.onboarding;
        if !state.open || !state.chrome_veiled || state.morph_serial != serial {
            return Changes::EMPTY;
        }
        state.chrome_veiled = false;
        state.ghost = None;
        Dirty::Onboarding.into()
    }

    /// Moves the primary colour to a point of the page area.
    #[must_use]
    pub fn paint_onboarding_color(
        &mut self,
        client: Point,
        layout: &ShellLayout,
    ) -> OnboardingUpdate {
        let field = onboarding_color_field(self.window.window.client, layout);
        self.edit_onboarding_theme(
            ThemeEdit::MovePrimary(color_field_point(field, client)),
            client,
        )
    }

    /// Applies a colour control. A discrete change spreads from `origin`; a drag
    /// just follows the pointer.
    #[must_use]
    pub fn edit_onboarding_theme(&mut self, edit: ThemeEdit, origin: Point) -> OnboardingUpdate {
        if !self.answering(OnboardingStep::Color)
            || matches!(edit, ThemeEdit::PreviousPage | ThemeEdit::NextPage)
            || !self
                .onboarding
                .edit_theme(edit, self.settings.appearance().window_material)
        {
            return OnboardingUpdate::default();
        }
        if !matches!(
            edit,
            ThemeEdit::MovePrimary(_) | ThemeEdit::Opacity(_) | ThemeEdit::Texture(_)
        ) {
            let reveal = &mut self.onboarding.reveal;
            reveal.origin = origin;
            reveal.serial = reveal.serial.wrapping_add(1);
        }
        OnboardingUpdate {
            changes: Dirty::Theme.into(),
            theme: Some(self.onboarding_theme(false)),
            ..OnboardingUpdate::default()
        }
        .redraw()
    }

    /// Drafts an import source, or `None` to start fresh.
    #[must_use]
    pub fn choose_onboarding_import(&mut self, source: Option<ImportSourceId>) -> Changes {
        if !self.answering(OnboardingStep::Import) {
            return Changes::EMPTY;
        }
        if let Some(id) = source {
            let Some(items) = self
                .onboarding
                .find_import_source(id)
                .map(|found| found.items)
            else {
                return Changes::EMPTY;
            };
            self.onboarding.draft.import_items = items;
        }
        self.onboarding.draft.import_source = source;
        Dirty::Onboarding.into()
    }

    /// Includes or leaves out one kind of record from the drafted source.
    #[must_use]
    pub fn toggle_onboarding_import(&mut self, item: ImportData, enabled: bool) -> Changes {
        let offered = self
            .onboarding
            .draft
            .import_source
            .and_then(|id| self.onboarding.find_import_source(id))
            .is_some_and(|source| source.items.has(item));
        let items = &self.onboarding.draft.import_items;
        if !self.answering(OnboardingStep::Import) || !offered || items.has(item) == enabled {
            return Changes::EMPTY;
        }
        self.onboarding.draft.import_items.set(item, enabled);
        Dirty::Onboarding.into()
    }

    /// Drafts a search engine.
    #[must_use]
    pub fn choose_onboarding_search(&mut self, engine: SearchEngineId) -> Changes {
        if !self.answering(OnboardingStep::Search)
            || self.browser_services.find_search_engine(engine).is_none()
            || self.onboarding.draft.engine == Some(engine)
        {
            return Changes::EMPTY;
        }
        self.onboarding.draft.engine = Some(engine);
        Dirty::Onboarding.into()
    }

    /// Asks to become the default browser once. Windows answers later, and the
    /// browser reports the result.
    #[must_use]
    pub fn begin_onboarding_default(&mut self) -> Option<Changes> {
        let flags = self.browser_services.default_browser;
        if !self.answering(OnboardingStep::DefaultBrowser)
            || self.onboarding.default_requested
            || flags.has(DefaultBrowserFlag::IsDefault)
            || flags.has(DefaultBrowserFlag::Managed)
            || !flags.has(DefaultBrowserFlag::CanSet)
        {
            return None;
        }
        let state = &mut self.onboarding;
        state.draft.make_default = true;
        state.default_requested = true;
        state.committed |= OnboardingStep::DefaultBrowser.into();
        Some(Dirty::Onboarding.into())
    }

    /// Releases the request after the browser refused it.
    #[must_use]
    pub fn reject_onboarding_default(&mut self) -> Changes {
        let changed = self.onboarding.default_requested;
        self.onboarding.default_requested = false;
        change(Dirty::Onboarding, changed)
    }

    fn finish_onboarding(&mut self, outcome: OnboardingOutcome) -> OnboardingUpdate {
        let step = self.onboarding.step;
        let mut update = self.leave_onboarding_color(false);
        let state = &mut self.onboarding;
        state.finishing = true;
        state.reported = true;
        state.outcome = outcome;
        state.ghost = None;
        state.chrome_veiled = false;
        update.finished = Some((outcome, step));
        update.redraw()
    }

    /// Ends the flow once its last animation is over. Returns how it ended.
    #[must_use]
    pub fn close_onboarding(&mut self) -> Option<(OnboardingOutcome, Changes)> {
        if !self.onboarding.open || !self.onboarding.finishing {
            return None;
        }
        let outcome = self.onboarding.outcome;
        self.onboarding.reset();
        Some((
            outcome,
            Changes::from(Dirty::Onboarding) | Dirty::Layout.into() | Dirty::Theme.into(),
        ))
    }
}
