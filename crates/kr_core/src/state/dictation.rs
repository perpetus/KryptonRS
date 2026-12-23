//! The voice dictation request that owns the address edit
//! (`dictation_controller.cpp`).

use std::{fmt, num::NonZeroU32};

/// What the browser reported for a dictation request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DictationPhase {
    Idle,
    Listening,
    NeedsModel,
    Error,
}

/// One dictation request and the edit it writes into.
///
/// Recognised text replaces the selection the request started with, so the
/// text around that selection stays here until the request ends.
#[derive(Default)]
pub struct DictationState {
    request: Option<NonZeroU32>,
    last_request: u32,
    /// The request waits for the address field to gain focus.
    pub(super) pending_focus: bool,
    pub(super) edit_request: Option<NonZeroU32>,
    pub(super) edit_revision: u64,
    pub(super) prefix: String,
    pub(super) suffix: String,
    /// UTF-16 length of the text recognised so far.
    pub(super) heard: u32,
}

/// Leaves out the user's words, so no log can pick them up.
impl fmt::Debug for DictationState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DictationState")
            .field("request", &self.request)
            .field("pending_focus", &self.pending_focus)
            .finish_non_exhaustive()
    }
}

impl DictationState {
    /// The running request, if any.
    #[must_use]
    pub const fn request(&self) -> Option<NonZeroU32> {
        self.request
    }

    /// Starts a request that waits for address focus. Identifiers are never
    /// zero and never repeat until they wrap.
    pub(super) fn arm(&mut self) {
        let next = NonZeroU32::new(self.last_request.wrapping_add(1)).unwrap_or(NonZeroU32::MIN);
        self.last_request = next.get();
        self.request = Some(next);
        self.pending_focus = true;
    }

    /// Ends the request and forgets its text. Returns the request to stop.
    pub(super) fn finish(&mut self) -> Option<NonZeroU32> {
        self.pending_focus = false;
        self.edit_request = None;
        self.edit_revision = 0;
        self.heard = 0;
        self.prefix = String::new();
        self.suffix = String::new();
        self.request.take()
    }
}
