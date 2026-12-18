use crate::core::ids::SpaceId;

/// How a site's URL is matched by a routing rule.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum RoutingMatch {
    Domain,
    #[default]
    Contains,
    Exact,
    Regex,
}

/// The browser owns the saved routing rule. The editor keeps a local draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoutingDraft {
    pub id: u64,
    pub revision: u64,
    pub serial: u32,
    pub pattern: String,
    pub workspace: Option<SpaceId>,
    pub match_kind: RoutingMatch,
    pub enabled: bool,
    pub new_tabs_only: bool,
}

impl Default for RoutingDraft {
    fn default() -> Self {
        Self {
            id: 0,
            revision: 0,
            serial: 0,
            pattern: String::new(),
            workspace: None,
            match_kind: RoutingMatch::Contains,
            enabled: true,
            new_tabs_only: false,
        }
    }
}

/// Tracks the draft and browser rejection while the routing editor is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoutingEditorState {
    pub open: bool,
    pub error: bool,
    pub draft: RoutingDraft,
}
