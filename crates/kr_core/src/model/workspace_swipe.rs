/// The space reached by an accepted gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceSwipeDirection {
    Previous,
    Next,
}

/// A gesture includes its inertia and ends with completion or cancellation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorkspaceSwipePhase {
    Begin,
    #[default]
    Update,
    End,
    Cancel,
}

/// Motion in DIPs relative to the beginning of the gesture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WorkspaceSwipeInput {
    pub phase: WorkspaceSwipePhase,
    pub horizontal: f32,
    pub vertical: f32,
}

/// Whether the shell should handle the gesture and whether it changes space.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceSwipeResult {
    pub consume: bool,
    pub direction: Option<WorkspaceSwipeDirection>,
}
