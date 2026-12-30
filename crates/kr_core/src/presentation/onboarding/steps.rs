//! Availability, navigation and text keys for first-run steps.

use crate::model::{
    browser_services::DefaultBrowserFlag,
    onboarding::{ImportData, ImportPhase, ONBOARDING_STEP_COUNT, OnboardingStep},
    privacy_features::PrivacyFeatureFlag,
    sync::SyncState,
    ui_text::onboarding::OnboardingText,
};
use crate::state::{
    browser_services_state::BrowserServicesState,
    onboarding_state::{OnboardingDirection, OnboardingState},
    privacy_features::PrivacyFeaturesState,
};

/// The steps in the order they are asked. [`OnboardingStep`] itself follows the
/// browser's numbers.
const STEPS: [OnboardingStep; ONBOARDING_STEP_COUNT] = [
    OnboardingStep::Ignition,
    OnboardingStep::Shape,
    OnboardingStep::Color,
    OnboardingStep::Import,
    OnboardingStep::Sync,
    OnboardingStep::Search,
    OnboardingStep::Privacy,
    OnboardingStep::DefaultBrowser,
    OnboardingStep::Ready,
];
const QUESTION_COUNT: usize = STEPS.len() - 2;

/// The snapshots that govern which onboarding steps apply.
#[derive(Clone, Copy, Debug)]
pub struct OnboardingFlow<'a> {
    pub state: &'a OnboardingState,
    pub privacy: &'a PrivacyFeaturesState,
    pub services: &'a BrowserServicesState,
    pub sync: Option<&'a SyncState>,
}

impl OnboardingFlow<'_> {
    /// Some completed steps remain reachable after the browser capability changes.
    #[must_use]
    pub fn available(self, step: OnboardingStep) -> bool {
        let state = self.state;
        let can = state.capabilities;
        let committed = state.committed.has(step);
        match step {
            OnboardingStep::Ignition | OnboardingStep::Ready => true,
            OnboardingStep::Shape => can.layout,
            OnboardingStep::Color => can.theme,
            OnboardingStep::Import => {
                can.import
                    && (committed
                        || !state.import_sources().is_empty()
                        || state.import.phase != ImportPhase::Idle)
            }
            OnboardingStep::Sync => can.sync && self.sync.is_some_and(SyncState::usable),
            OnboardingStep::Search => {
                can.search && !self.services.engines().is_empty() && !self.services.search_managed()
            }
            OnboardingStep::Privacy => {
                can.privacy
                    && self
                        .privacy
                        .features()
                        .iter()
                        .any(|item| item.flags.has(PrivacyFeatureFlag::Onboarding))
            }
            OnboardingStep::DefaultBrowser => {
                let flags = self.services.default_browser;
                can.default_browser
                    && self.services.default_browser_known
                    && (committed
                        || state.default_requested
                        || (flags.has(DefaultBrowserFlag::CanSet)
                            && !flags.has(DefaultBrowserFlag::IsDefault)
                            && !flags.has(DefaultBrowserFlag::Managed)))
            }
        }
    }

    /// Find the next applicable step, stopping at the first or last card.
    #[must_use]
    pub fn next_step(
        self,
        step: OnboardingStep,
        direction: Option<OnboardingDirection>,
    ) -> OnboardingStep {
        let applies = |candidate: &OnboardingStep| self.available(*candidate);
        let found = match direction {
            None => None,
            Some(OnboardingDirection::Forward) => STEPS
                .into_iter()
                .skip_while(|&candidate| candidate != step)
                .skip(1)
                .find(applies),
            Some(OnboardingDirection::Back) => STEPS
                .into_iter()
                .rev()
                .skip_while(|&candidate| candidate != step)
                .skip(1)
                .find(applies),
        };
        found.unwrap_or(step)
    }

    /// Keep the displayed question in the rail even if the capability just changed.
    #[must_use]
    #[expect(
        clippy::indexing_slicing,
        reason = "The rail has one slot for each question in the source flow"
    )]
    pub fn rail(self) -> OnboardingRail {
        let mut rail = OnboardingRail {
            steps: [OnboardingStep::Ignition; QUESTION_COUNT],
            count: 0,
            selected: None,
        };
        for &step in STEPS.iter().skip(1).take(QUESTION_COUNT) {
            if step == self.state.step || self.available(step) {
                if step == self.state.step {
                    rail.selected = Some(rail.count);
                }
                rail.steps[rail.count] = step;
                rail.count += 1;
            }
        }
        rail
    }
}

/// Available questions in flow order. Opening and closing cards are outside the rail.
#[derive(Clone, Copy, Debug)]
pub struct OnboardingRail {
    steps: [OnboardingStep; QUESTION_COUNT],
    count: usize,
    pub selected: Option<usize>,
}

impl OnboardingRail {
    /// Steps included in the progress rail.
    #[must_use]
    pub fn steps(&self) -> &[OnboardingStep] {
        self.steps.split_at(self.count).0
    }

    /// Typed progress text with the number of the current question.
    #[must_use]
    pub fn progress(&self) -> Option<OnboardingText<'static>> {
        Some(OnboardingText::OnboardingStepOf {
            step: u32::try_from(self.selected? + 1).ok()?,
            total: u32::try_from(self.count).ok()?,
        })
    }
}

/// The title and body keys for a question or bookend.
#[must_use]
pub const fn onboarding_copy(step: OnboardingStep) -> [OnboardingText<'static>; 2] {
    use OnboardingText as Text;
    match step {
        OnboardingStep::Ignition => [Text::OnboardingIgnitionTitle, Text::OnboardingIgnitionBody],
        OnboardingStep::Shape => [Text::OnboardingShapeTitle, Text::OnboardingShapeBody],
        OnboardingStep::Color => [Text::OnboardingColorTitle, Text::OnboardingColorBody],
        OnboardingStep::Import => [Text::OnboardingImportTitle, Text::OnboardingImportBody],
        OnboardingStep::Sync => [Text::OnboardingSyncTitle, Text::OnboardingSyncBody],
        OnboardingStep::Search => [Text::OnboardingSearchTitle, Text::OnboardingSearchBody],
        OnboardingStep::Privacy => [Text::OnboardingPrivacyTitle, Text::OnboardingPrivacyBody],
        OnboardingStep::DefaultBrowser => {
            [Text::OnboardingDefaultTitle, Text::OnboardingDefaultBody]
        }
        OnboardingStep::Ready => [Text::OnboardingReadyTitle, Text::OnboardingReadyBody],
    }
}

/// Import categories retain the source's checkbox text.
#[must_use]
pub const fn import_data_text(item: ImportData) -> OnboardingText<'static> {
    use OnboardingText as Text;
    match item {
        ImportData::Bookmarks => Text::OnboardingImportBookmarks,
        ImportData::History => Text::OnboardingImportHistory,
        ImportData::Passwords => Text::OnboardingImportPasswords,
        ImportData::SearchEngines => Text::OnboardingImportSearchEngines,
        ImportData::Autofill => Text::OnboardingImportAutofill,
        ImportData::Extensions => Text::OnboardingImportExtensions,
    }
}
