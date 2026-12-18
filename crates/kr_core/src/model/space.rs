use crate::core::{
    color::Color,
    ids::{ProfileId, SpaceId},
};

/// A saved workspace or a draft awaiting a browser-assigned ID.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Space {
    pub id: Option<SpaceId>,
    pub name: String,
    pub glyph: String,
    pub color: Color,
}

/// A persistent profile. Several spaces can share one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileChoice {
    pub id: ProfileId,
    pub name: String,
    /// This profile owns the current window's spaces.
    pub current: bool,
}

/// Whether the profile attached to a space can be used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum SpaceProfileStatus {
    #[default]
    Ready,
    Missing,
    Unavailable,
}

/// Links a space to the profile that contains its tabs and folders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpaceProfile {
    pub space: SpaceId,
    pub profile: Option<ProfileId>,
    pub status: SpaceProfileStatus,
    /// Remaining tabs or folders prevent changing the profile.
    pub in_use: bool,
}
