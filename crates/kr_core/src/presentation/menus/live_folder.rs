//! Provider-specific live-folder fields and browser status handling.

use crate::core::geometry::Rect;
use crate::metrics::live_folder as tokens;
use crate::model::{
    folder::{Folder, LiveFolderProvider},
    ui_text::folders::FoldersText,
};

const DEFAULT_GITHUB_SOURCE: &str = "assignee:@me";

/// The two GitHub providers share search syntax.
#[must_use]
pub const fn is_github_live_folder(provider: LiveFolderProvider) -> bool {
    matches!(
        provider,
        LiveFolderProvider::PullRequests | LiveFolderProvider::Issues
    )
}

/// Recognize the signed-out marker sent by the browser.
#[must_use]
pub fn live_folder_needs_sign_in(folder: &Folder) -> bool {
    is_github_live_folder(folder.live_kind) && folder.live_status == "Not signed in to GitHub."
}

/// A provider can suggest a localized name when the browser still holds its default folder name.
#[must_use]
pub fn live_folder_default_name(folder: &Folder) -> Option<FoldersText> {
    if folder.name != "Folder" {
        return None;
    }
    Some(match folder.live_kind {
        LiveFolderProvider::PullRequests => FoldersText::LiveFolderPullRequestsMenu,
        LiveFolderProvider::Issues => FoldersText::LiveFolderIssuesMenu,
        LiveFolderProvider::Rss => FoldersText::LiveFolderRssMenu,
        LiveFolderProvider::Off => return None,
    })
}

/// Feedback sent by the browser and whether the view should emphasize it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveFolderFeedback<'a> {
    pub text: &'a str,
    pub warning: bool,
}

/// Ordinary progress markers display without a warning. A current feed needs no status line.
#[must_use]
pub fn present_live_folder_feedback(folder: &Folder) -> Option<LiveFolderFeedback<'_>> {
    let text = folder.live_status.as_str();
    if folder.live_kind == LiveFolderProvider::Off || text == "Up to date." || text.is_empty() {
        return None;
    }
    let ordinary = matches!(
        text,
        "Refreshing..." | "Not refreshed yet." | "No feed entries."
    ) || text.starts_with("No matching ");
    Some(LiveFolderFeedback {
        text,
        warning: !ordinary,
    })
}

/// Shared filter UI options and the provider query they submit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveFolderFilter {
    pub label: FoldersText,
    pub source: &'static str,
    pub pulls_only: bool,
}

/// GitHub filters in source order.
pub const LIVE_FOLDER_GITHUB_FILTERS: [LiveFolderFilter; 4] = [
    LiveFolderFilter {
        label: FoldersText::LiveFolderAssigned,
        source: DEFAULT_GITHUB_SOURCE,
        pulls_only: false,
    },
    LiveFolderFilter {
        label: FoldersText::LiveFolderCreated,
        source: "author:@me",
        pulls_only: false,
    },
    LiveFolderFilter {
        label: FoldersText::LiveFolderReviewRequested,
        source: "user-review-requested:@me",
        pulls_only: true,
    },
    LiveFolderFilter {
        label: FoldersText::LiveFolderInvolving,
        source: "involves:@me",
        pulls_only: false,
    },
];

/// The editor draft uses the existing source only for compatible providers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveFolderDraft<'a> {
    pub provider: LiveFolderProvider,
    pub source: &'a str,
    pub interval_minutes: u32,
    pub max_items: u32,
}

/// Keep an existing query between the two GitHub providers and reset it when changing input type.
#[must_use]
pub fn present_live_folder_draft(
    folder: &Folder,
    preset: Option<LiveFolderProvider>,
) -> LiveFolderDraft<'_> {
    let current = folder.live_kind;
    let selected = preset.unwrap_or(current);
    let github = is_github_live_folder(selected);
    LiveFolderDraft {
        provider: selected,
        source: if selected == current || (github && is_github_live_folder(current)) {
            &folder.live_source
        } else if github {
            DEFAULT_GITHUB_SOURCE
        } else {
            ""
        },
        interval_minutes: folder.live_interval_minutes,
        max_items: folder.live_max_items,
    }
}

/// Which input and helper text to show for the selected provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveFolderFields {
    pub enabled: bool,
    pub source_label: FoldersText,
    pub source_hint: FoldersText,
}

/// Feed URLs and provider query filters use separate labels and hints.
#[must_use]
pub const fn present_live_folder_fields(provider: LiveFolderProvider) -> LiveFolderFields {
    use FoldersText as Text;
    let (source_label, source_hint) = if matches!(provider, LiveFolderProvider::Rss) {
        (Text::LiveFolderFeedUrl, Text::LiveFolderFeedHint)
    } else {
        (Text::LiveFolderGitHubFilters, Text::LiveFolderGitHubHint)
    };
    LiveFolderFields {
        enabled: !matches!(provider, LiveFolderProvider::Off),
        source_label,
        source_hint,
    }
}

/// Native editor dimensions within the owner's monitor work area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveFolderEditorMetrics {
    pub width: f32,
    pub max_height: f32,
}

/// Keep an oversized editor within the usable monitor area.
#[must_use]
pub const fn measure_live_folder_editor(work_area: Rect) -> LiveFolderEditorMetrics {
    let available = work_area.inset(tokens::MARGIN + tokens::PADDING + tokens::MENU_BORDER_WIDTH);
    LiveFolderEditorMetrics {
        width: tokens::WIDTH.min(available.width).max(1.0),
        max_height: tokens::MAX_HEIGHT.min(available.height).max(1.0),
    }
}
