//! First-run prompts, draft layout and artwork selection.

use crate::core::{
    geometry::{Point, Rect},
    ids::SearchEngineId,
};
use crate::layout::shell_layout::ShellLayout;
use crate::metrics::theme_presets::{ThemePreset, theme_preset_page};
use crate::model::{
    browser_services::SearchEngine,
    layout::LayoutFlag,
    onboarding::{ImportPhase, ImportSource, OnboardingStep},
    privacy_features::PrivacyFeatureFlag,
    settings::LayoutChoice,
    ui_text::onboarding::OnboardingText,
    workspace_theme::WorkspaceTheme,
};
use crate::presentation::{
    onboarding::{
        geometry::{
            ReadyTarget, color_field_position, ghost_layout, onboarding_color_field,
            onboarding_ready_target,
        },
        icons::{OnboardingImage, import_source_image, search_engine_image},
        steps::{OnboardingFlow, OnboardingRail, onboarding_copy},
    },
    privacy_features::{PrivacyFeatureRow, PrivacyFeatureRows, PrivacyFeatures},
    settings::layout::{LayoutOption, layout_option_available, selected_layout},
};
use crate::state::window::WindowChromeState;

pub mod geometry;
pub mod icons;
pub mod steps;

/// The effective layout and temporary chrome shown while choosing a shape.
#[derive(Debug)]
pub struct OnboardingShape {
    pub layout: LayoutChoice,
    pub sidebar_right: bool,
    pub side_available: bool,
    pub ghost: Option<ShellLayout>,
}

/// The active workspace color draft and its page-area controls.
#[derive(Debug)]
pub struct OnboardingColor<'a> {
    pub theme: Option<&'a WorkspaceTheme>,
    pub presets: &'static [ThemePreset],
    pub first_preset: usize,
    pub field: Rect,
    pub point: Point,
}

/// The open first-run flow. The state supplies interaction serials, drafts and landings.
#[derive(Debug)]
pub struct Onboarding<'a> {
    pub flow: OnboardingFlow<'a>,
    pub rail: OnboardingRail,
    pub title: OnboardingText<'static>,
    pub body: OnboardingText<'static>,
    pub can_go_back: bool,
    pub shape: OnboardingShape,
    pub color: OnboardingColor<'a>,
    pub import_status: Option<OnboardingText<'a>>,
    pub engine: Option<SearchEngineId>,
    pub privacy: PrivacyFeatures<'a>,
    pub privacy_restart: bool,
    pub ready_target: ReadyTarget,
}

impl<'a> Onboarding<'a> {
    /// Filter the common privacy ordering to just the features offered in onboarding.
    pub fn privacy_rows(&self) -> impl Iterator<Item = PrivacyFeatureRow<'_>> {
        self.privacy
            .rows()
            .filter(|row| row.value.flags.has(PrivacyFeatureFlag::Onboarding))
    }

    /// Import sources with the host and bundled artwork choices.
    pub fn import_sources(
        &self,
    ) -> impl ExactSizeIterator<Item = (&'a ImportSource, OnboardingImage)> {
        self.flow
            .state
            .import_sources()
            .iter()
            .map(|source| (source, import_source_image(source.icon, &source.name)))
    }

    /// Search providers with the host and bundled artwork choices.
    pub fn search_engines(
        &self,
    ) -> impl ExactSizeIterator<Item = (&'a SearchEngine, OnboardingImage)> {
        self.flow.services.engines().iter().map(|engine| {
            (
                engine,
                search_engine_image(engine.icon, &engine.keyword, &engine.name),
            )
        })
    }
}

/// Borrow the displayed flow and derive client geometry for its current prompt.
#[must_use]
pub fn present_onboarding<'a>(
    flow: OnboardingFlow<'a>,
    privacy_rows: &'a PrivacyFeatureRows,
    chrome: &WindowChromeState,
    layout: &ShellLayout,
    workspace: Option<&'a WorkspaceTheme>,
) -> Option<Onboarding<'a>> {
    let state = flow.state;
    if !state.open {
        return None;
    }
    let [title, body] = onboarding_copy(state.step);
    let prefs = chrome.prefs();
    let field = onboarding_color_field(chrome.window.client, layout);
    // The first light and first dark pages contain the solid presets.
    let (first_preset, presets) = theme_preset_page(if chrome.theme.dark { 2 } else { 0 });
    let point = workspace
        .filter(|theme| theme.point_count > 0)
        .map_or(Point { x: 0.5, y: 0.5 }, |theme| theme.points[0].position);
    let source_name = state
        .import
        .source
        .or(state.draft.import_source)
        .and_then(|id| state.find_import_source(id))
        .map_or("", |source| source.name.as_str());
    let import_status = match (state.import_requested, state.import.phase) {
        (true, _) | (_, ImportPhase::Running) => Some(OnboardingText::OnboardingImporting {
            source: source_name,
        }),
        (false, ImportPhase::Succeeded) => Some(OnboardingText::OnboardingImported {
            source: source_name,
        }),
        (false, ImportPhase::Failed) => Some(OnboardingText::OnboardingImportFailed {
            source: source_name,
        }),
        (false, ImportPhase::Idle) => None,
    };
    let privacy = privacy_rows.present(flow.privacy);
    let privacy_restart = privacy.rows().any(|row| {
        row.value.flags.has(PrivacyFeatureFlag::Onboarding)
            && row.value.flags.has(PrivacyFeatureFlag::RestartPending)
    });
    Some(Onboarding {
        flow,
        rail: flow.rail(),
        title,
        body,
        can_go_back: state.step != OnboardingStep::Ignition && !state.finishing,
        shape: OnboardingShape {
            layout: selected_layout(prefs),
            sidebar_right: prefs.flags.has(LayoutFlag::SidebarRight),
            side_available: layout_option_available(prefs, LayoutOption::SidebarRight),
            ghost: state
                .ghost
                .as_ref()
                .map(|prefs| ghost_layout(&chrome.window, prefs, chrome.native_titlebar)),
        },
        color: OnboardingColor {
            theme: workspace,
            presets,
            first_preset,
            field,
            point: color_field_position(field, point),
        },
        import_status,
        engine: state
            .draft
            .engine
            .or_else(|| flow.services.default_engine()),
        privacy,
        privacy_restart,
        ready_target: onboarding_ready_target(state, chrome.window.client),
    })
}
