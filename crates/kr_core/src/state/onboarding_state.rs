use crate::core::{
    flags::Flags,
    ids::{ImportSourceId, SpaceId},
    result::{Error, ErrorCode, Result},
};
use crate::model::{
    layout::LayoutPrefs,
    onboarding::{
        ALL_IMPORT_DATA, ImportPhase, ImportProgress, ImportSource, ONBOARDING_LANDING_ELEMENTS,
        OnboardingCapabilities, OnboardingDraft, OnboardingFlight, OnboardingLanding,
        OnboardingOutcome, OnboardingReveal, OnboardingStep,
    },
    window::{Anchor, AnchorTarget, Element},
    workspace_theme::WorkspaceTheme,
};

/// Direction of the current change in onboarding step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnboardingDirection {
    #[default]
    Forward,
    Back,
}

/// First-run UI state and the browser snapshots valid for that interaction.
#[derive(Debug, Default)]
pub struct OnboardingState {
    pub default_requested: bool,
    pub revision: u64,
    pub open: bool,
    pub first_run: bool,
    pub step: OnboardingStep,
    pub direction: OnboardingDirection,
    pub open_serial: u32,
    pub step_serial: u32,
    pub capabilities: OnboardingCapabilities,
    pub draft: OnboardingDraft,
    pub ghost: Option<LayoutPrefs>,
    pub chrome_veiled: bool,
    pub morph_serial: u32,
    pub theme_ready: bool,
    pub theme_editing: bool,
    pub theme_edited: bool,
    pub theme_space: Option<SpaceId>,
    pub theme: WorkspaceTheme,
    pub theme_before: WorkspaceTheme,
    pub reveal: OnboardingReveal,
    landings: [OnboardingLanding; ONBOARDING_LANDING_ELEMENTS.len()],
    pub flight: OnboardingFlight,
    import_sources: Vec<ImportSource>,
    pub import: ImportProgress,
    pub import_requested: bool,
    pub committed: Flags<OnboardingStep>,
    pub finishing: bool,
    pub reported: bool,
    pub outcome: OnboardingOutcome,
}

impl OnboardingState {
    /// Forgets the flow. Only its opening serial carries over.
    pub fn reset(&mut self) {
        *self = Self {
            open_serial: self.open_serial,
            ..Self::default()
        };
    }

    /// The browser's available import sources in stable order.
    #[must_use]
    pub fn import_sources(&self) -> &[ImportSource] {
        &self.import_sources
    }

    /// Finds an import source still available to the browser.
    #[must_use]
    pub fn find_import_source(&self, id: ImportSourceId) -> Option<&ImportSource> {
        self.import_sources.iter().find(|item| item.id == id)
    }

    /// Applies a validated source from the browser.
    pub fn upsert_import_source(&mut self, value: ImportSource) -> Result {
        if value.name.is_empty()
            || value.items.is_empty()
            || value.items.bits() & !ALL_IMPORT_DATA.bits() != 0
        {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Invalid import source",
            ));
        }
        if let Some(old) = self
            .import_sources
            .iter_mut()
            .find(|item| item.id == value.id)
        {
            *old = value;
        } else {
            self.import_sources.push(value);
        }
        self.import_sources.sort_by_key(|item| item.order);
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    /// Removes an unavailable source and clears its selection in the draft.
    pub fn remove_import_source(&mut self, id: ImportSourceId) -> Result {
        let index = self
            .import_sources
            .iter()
            .position(|item| item.id == id)
            .ok_or_else(|| Error::new(ErrorCode::NotFound, "Unknown import source"))?;
        self.import_sources.remove(index);
        if self.draft.import_source == Some(id) {
            self.draft.import_source = None;
        }
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    /// Applies browser import progress and clears the pending request latch.
    pub fn set_import_progress(&mut self, mut progress: ImportProgress) -> Result {
        if progress
            .fraction
            .is_some_and(|fraction| !fraction.is_finite() || fraction > 1.0)
            || (progress.phase != ImportPhase::Idle && progress.source.is_none())
        {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Invalid import progress",
            ));
        }
        progress.fraction = progress.fraction.filter(|fraction| *fraction >= 0.0);
        self.import = progress;
        self.import_requested = false;
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    /// Records a chrome anchor while onboarding is open.
    #[expect(
        clippy::indexing_slicing,
        reason = "The landing index is resolved against this same array"
    )]
    pub fn set_landing(&mut self, anchor: Anchor) -> bool {
        if !self.open {
            return false;
        }
        let AnchorTarget::Element(element) = anchor.target else {
            return false;
        };
        let Some(index) = ONBOARDING_LANDING_ELEMENTS
            .iter()
            .position(|&target| target == element)
        else {
            return false;
        };
        let next = OnboardingLanding {
            element,
            bounds: anchor.bounds,
            visible: anchor.visible && !anchor.bounds.is_empty(),
        };
        let changed = self.landings[index] != next;
        self.landings[index] = next;
        changed
    }

    /// Returns a visible landing target for an answer's destination.
    #[must_use]
    pub fn landing(&self, element: Element) -> Option<&OnboardingLanding> {
        self.landings
            .iter()
            .find(|landing| landing.element == element && landing.visible)
    }

    /// All chrome anchors, including those currently hidden.
    #[must_use]
    pub const fn landings(&self) -> &[OnboardingLanding] {
        &self.landings
    }

    /// Switches the full-window preview of the onboarding colour draft.
    pub fn set_theme_editing(&mut self, editing: bool) -> bool {
        let changed = self.theme_editing != editing;
        self.theme_editing = editing;
        changed
    }
}
