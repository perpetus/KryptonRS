//! What the user does in a chat: whether it stands beside the page, the next
//! question, and the card that hands the task to a program.

use crate::{
    core::ids::AgentRecordId,
    model::agent_programs::{HandOver, ProgramAccess},
    state::{agent::ChatDraft, chat_pages::ChatPages},
};

/// The user's choices on a hand-over card. The browser learns them with a
/// click on its button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandOverForm {
    pub card: AgentRecordId,
    pub program: Option<AgentRecordId>,
    pub access: ProgramAccess,
    pub task: ChatDraft,
}

impl HandOverForm {
    pub(crate) fn of(card: &HandOver) -> Self {
        let mut task = ChatDraft::default();
        task.set(card.task.clone());
        let offered = |id: &AgentRecordId| card.programs.iter().any(|program| program.id == *id);
        Self {
            card: card.id,
            program: card
                .program
                .filter(offered)
                .or_else(|| card.programs.first().map(|program| program.id)),
            access: ProgramAccess::default(),
            task,
        }
    }
}

/// The chat of this window, as far as only the interface knows it.
#[derive(Debug, Default)]
pub struct ChatPanel {
    /// The user has it beside the page.
    pub(crate) open: bool,
    /// How wide the user made it, in whole DIPs.
    pub(crate) width: Option<u32>,
    /// The width that the browser last reported.
    pub(crate) saved_width: Option<u32>,
    /// The next question, apart from the one in the search bar.
    pub(crate) question: ChatDraft,
    /// The tabs that come along with it, or with the one in the search bar.
    pub(crate) pages: ChatPages,
    /// Rises when the question's field asks for the keyboard.
    pub(crate) focus: u32,
    pub(crate) hand_over: Option<HandOverForm>,
    /// The suggestions were just turned off, and can come back with one click.
    pub(crate) suggestions_off: bool,
}

impl ChatPanel {
    #[must_use]
    pub const fn open(&self) -> bool {
        self.open
    }

    /// The same as [`Self::width`], for the browser.
    #[must_use]
    pub const fn whole_width(&self) -> Option<u32> {
        self.width
    }

    /// The width that the user gave the chat beside the page.
    #[must_use]
    pub fn width(&self) -> Option<f32> {
        #[expect(
            clippy::cast_precision_loss,
            reason = "a window is at most a few thousand DIPs wide"
        )]
        self.width.map(|width| width as f32)
    }

    #[must_use]
    pub const fn question(&self) -> &ChatDraft {
        &self.question
    }

    #[must_use]
    pub const fn focus(&self) -> u32 {
        self.focus
    }

    #[must_use]
    pub const fn hand_over(&self) -> Option<&HandOverForm> {
        self.hand_over.as_ref()
    }

    #[must_use]
    pub const fn suggestions_off(&self) -> bool {
        self.suggestions_off
    }
}
