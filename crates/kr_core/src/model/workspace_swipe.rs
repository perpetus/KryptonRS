/// The space reached by an accepted gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceSwipeDirection {
    Previous,
    Next,
}

/// A gesture ends once the fingers lift, or when something cancels it. Its last
/// position may look ahead, so a short flick still reaches the next space.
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
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WorkspaceSwipeResult {
    pub consume: bool,
    pub direction: Option<WorkspaceSwipeDirection>,
    pub add_progress: Option<f32>,
    pub create: bool,
}
