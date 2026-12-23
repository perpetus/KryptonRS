use std::num::NonZeroU64;

use crate::core::color::Color;

/// Identifies the current sidebar workspace-creation interaction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpaceCreationState {
    pub interaction: u64,
    pub native_interaction: Option<u64>,
}

/// Pending host draft request created during sidebar workspace creation
/// (`space_creation_controller.cpp:37`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingSpaceDraft {
    pub request: NonZeroU64,
    pub interaction: Option<u64>,
    pub native_interaction: Option<u64>,
}

/// Data the sidebar needs to draw workspace creation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpaceCreationVm {
    pub interaction: u64,
    pub accent: Color,
}
