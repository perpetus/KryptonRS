use crate::core::ids::TabId;

/// Phase of the active page's load indicator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LoadPhase {
    #[default]
    Idle,
    Loading,
    Complete,
}

/// Browser snapshot for a navigation in the active tab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadProgressUpdate {
    pub tab: Option<TabId>,
    pub navigation_id: u64,
    pub progress: f32,
    pub loading: bool,
    pub enabled: bool,
    pub same_document: bool,
}

/// Active-page progress. Rendering and animation operate on this value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadingProgressState {
    pub tab: Option<TabId>,
    pub session: u64,
    pub progress: f32,
    pub phase: LoadPhase,
    pub enabled: bool,
}

impl Default for LoadingProgressState {
    fn default() -> Self {
        Self {
            tab: None,
            session: 0,
            progress: 0.0,
            phase: LoadPhase::Idle,
            enabled: true,
        }
    }
}

/// The load indicator is eligible for web schemes.
#[must_use]
pub fn is_progress_page(url: &str) -> bool {
    [b"http://".as_slice(), b"https://".as_slice()]
        .into_iter()
        .any(|prefix| {
            url.as_bytes()
                .get(..prefix.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
        })
}
