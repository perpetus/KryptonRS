use crate::core::{
    flags::{Flag, Flags},
    geometry::{Point, Rect},
    ids::{ImageId, ImportSourceId, SearchEngineId},
};
use crate::model::window::Element;

/// The current page of first-run onboarding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum OnboardingStep {
    #[default]
    Ignition,
    Shape,
    Color,
    Import,
    Search,
    Privacy,
    DefaultBrowser,
    Ready,
    /// Asked after [`Self::Import`]. Last here because the browser numbers it so.
    Sync,
}

impl Flag for OnboardingStep {
    fn bits(self) -> u32 {
        1 << self as u8
    }
}

/// The number of steps in the first-run flow.
pub const ONBOARDING_STEP_COUNT: usize = OnboardingStep::Sync as usize + 1;

/// Navigation or completion intent for the current onboarding step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum OnboardingAction {
    Next,
    Back,
    Skip,
    Recommended,
    Finish,
}

/// Terminal result reported to the browser.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum OnboardingOutcome {
    #[default]
    Completed,
    Skipped,
    Closed,
}

/// Browser records that can be imported from a user-selected source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum ImportData {
    Bookmarks = 1 << 0,
    History = 1 << 1,
    Passwords = 1 << 2,
    SearchEngines = 1 << 3,
    Autofill = 1 << 4,
    Extensions = 1 << 5,
}

impl Flag for ImportData {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// The number of record types available for import.
pub const IMPORT_DATA_COUNT: usize = 6;
/// All types are selected until the user changes their draft.
pub const ALL_IMPORT_DATA: Flags<ImportData> = Flags::from_bits((1 << IMPORT_DATA_COUNT) - 1);

/// Import source made available by the browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportSource {
    pub id: ImportSourceId,
    pub items: Flags<ImportData>,
    pub order: u32,
    pub name: String,
    pub icon: Option<ImageId>,
}

/// Browser-reported import lifecycle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum ImportPhase {
    #[default]
    Idle,
    Running,
    Succeeded,
    Failed,
}

/// Import progress. An unavailable fraction is indeterminate.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ImportProgress {
    pub source: Option<ImportSourceId>,
    pub phase: ImportPhase,
    pub fraction: Option<f32>,
}

/// Browser surfaces and settings included in this first-run flow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OnboardingCapabilities {
    pub layout: bool,
    pub theme: bool,
    pub import: bool,
    pub search: bool,
    pub privacy: bool,
    pub default_browser: bool,
    pub sync: bool,
}

/// Chrome elements an answer can land on, in window client DIPs.
pub const ONBOARDING_LANDING_ELEMENTS: [Element; 5] = [
    Element::Address,
    Element::SecurityChip,
    Element::Library,
    Element::Sidebar,
    Element::Toolbar,
];

/// An anchor where an onboarding answer can land.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnboardingLanding {
    pub element: Element,
    pub bounds: Rect,
    pub visible: bool,
}

impl Default for OnboardingLanding {
    fn default() -> Self {
        Self {
            element: Element::Address,
            bounds: Rect::default(),
            visible: false,
        }
    }
}

/// One answer in transit from the card to a permanent control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnboardingFlight {
    pub target: Element,
    pub icon: Option<ImageId>,
    pub serial: u32,
}

impl Default for OnboardingFlight {
    fn default() -> Self {
        Self {
            target: Element::Address,
            icon: None,
            serial: 0,
        }
    }
}

/// A theme change spreading from the location where it was made.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OnboardingReveal {
    pub origin: Point,
    pub serial: u32,
}

/// Uncommitted answers. Going back preserves them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnboardingDraft {
    pub import_source: Option<ImportSourceId>,
    pub import_items: Flags<ImportData>,
    pub engine: Option<SearchEngineId>,
    pub make_default: bool,
}

impl Default for OnboardingDraft {
    fn default() -> Self {
        Self {
            import_source: None,
            import_items: ALL_IMPORT_DATA,
            engine: None,
            make_default: false,
        }
    }
}
