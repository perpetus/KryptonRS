//! Address load indicator visibility and colors.

use crate::core::color::{Color, mix};
use crate::layout::shell_layout::ShellLayout;
use crate::metrics::loading_progress as metrics;
use crate::model::{
    loading_progress::{LoadPhase, LoadingProgressState, is_progress_page},
    workspace_theme::WorkspaceTheme,
};
use crate::presentation::chrome_layout::address_chrome_visible;
use crate::state::{command_bar::CommandBarState, loading_state::NavigationState};

/// Current color inputs from the toolbar theme.
#[derive(Clone, Copy, Debug)]
pub struct LoadingProgressTheme<'a> {
    pub accent: Color,
    pub text: Color,
    pub dark: bool,
    pub workspace: Option<&'a WorkspaceTheme>,
}

/// The address strip's progress, visibility and paint colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadingProgress<'a> {
    pub state: &'a LoadingProgressState,
    pub visible: bool,
    pub primary: Color,
    pub secondary: Color,
    pub foreground: Color,
}

/// Use the workspace's final gradient point when present and remove the
/// indicator while the address editor has focus or is open.
#[must_use]
pub fn present_loading_progress<'a>(
    navigation: &'a NavigationState,
    bar: &CommandBarState,
    layout: &ShellLayout,
    theme: LoadingProgressTheme<'_>,
) -> LoadingProgress<'a> {
    let state = navigation.progress();
    let foreground = theme.text.with_alpha(255);
    let mut primary = theme.accent;
    let mut secondary = if let Some(workspace) = theme.workspace
        && workspace.point_count > 1
        && let Some(point) = workspace.points.get(workspace.point_count - 1)
    {
        point.color
    } else if primary.a() != 0 {
        mix(primary, foreground, metrics::SECONDARY_MIX)
    } else {
        Color::default()
    };
    if theme.dark {
        if primary.a() != 0 {
            primary = mix(primary, foreground, metrics::DARK_FOREGROUND_MIX);
        }
        if secondary.a() != 0 {
            secondary = mix(secondary, foreground, metrics::DARK_FOREGROUND_MIX);
        }
    }
    LoadingProgress {
        state,
        visible: metrics::ENABLED
            && state.enabled
            && state.phase != LoadPhase::Idle
            && !navigation.address_focused()
            && !bar.open
            && is_progress_page(&navigation.nav().full_url)
            && address_chrome_visible(layout),
        primary,
        secondary,
        foreground,
    }
}
