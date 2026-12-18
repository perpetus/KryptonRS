use crate::core::{
    color::Color,
    flags::{Flag, Flags},
    ids::{ActionId, ImageId},
};

/// Identifies the action's origin or built-in behavior.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum ActionKind {
    #[default]
    Page = 0,
    SiteSetting = 1,
    Extension = 2,
    Pinned = 3,
    Toolbar = 4,
    SiteTools = 5,
    CopyLink = 6,
    Translate = 7,
    Dictation = 8,
    ZoomReset = 9,
}

/// Presentation and interaction flags for an action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ActionFlag {
    Visible = 1 << 0,
    Enabled = 1 << 1,
    Active = 1 << 2,
    Attention = 1 << 3,
    ReorderableExtension = 1 << 4,
}

impl Flag for ActionFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// A browser action with its current icon, badge and progress.
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub id: ActionId,
    pub kind: ActionKind,
    pub flags: Flags<ActionFlag>,
    pub label: String,
    pub tooltip: String,
    pub icon: Option<ImageId>,
    pub glyph: String,
    pub badge: String,
    pub badge_color: Color,
    /// Transparent selects the default text colour.
    pub badge_text_color: Color,
    pub progress: Option<f32>,
}
