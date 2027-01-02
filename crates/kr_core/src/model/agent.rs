//! The assistant's providers, models and chats, as the browser publishes them.

use crate::{
    core::{
        flags::{Flag, Flags},
        ids::{AgentProviderId, AgentRecordId, TabId},
    },
    model::{
        agent_permissions::PermissionLevel, agent_programs::ProgramAction,
        agent_requests::AgentDecision,
    },
};

/// Whether the assistant can be used in this window. The browser reports `Off`
/// where it's turned off, and in private and guest windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum AgentAvailability {
    #[default]
    Off = 0,
    Installing = 1,
    Ready = 2,
    Unavailable = 3,
}

/// What the chat on screen is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum AgentStatus {
    #[default]
    Idle = 0,
    Starting = 1,
    Running = 2,
    Waiting = 3,
    Stopped = 4,
    Failed = 5,
}

impl AgentStatus {
    /// Whether an answer is on its way.
    #[must_use]
    pub const fn busy(self) -> bool {
        matches!(self, Self::Starting | Self::Running)
    }

    /// Whether the chat has an answer to finish, which may wait for the user.
    #[must_use]
    pub const fn live(self) -> bool {
        matches!(self, Self::Starting | Self::Running | Self::Waiting)
    }
}

/// What the browser says about the assistant in this profile, and what the user
/// turned on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum AgentOption {
    /// Chats are kept.
    History = 1 << 0,
    /// A chat is ready to be placed in the window.
    Transcript = 1 << 2,
    /// It's a saved one, to read only.
    SavedTranscript = 1 << 3,
    /// The assistant's parts are checked after their download.
    Verifying = 1 << 5,
    /// Offers what to ask next.
    SuggestsPrompts = 1 << 6,
    /// Offers a hand-over by itself.
    SuggestsHandOver = 1 << 7,
    /// Programs on this computer can ask to use the browser.
    AcceptsPrograms = 1 << 8,
    /// The next new tab starts with a chat.
    NewTabChat = 1 << 9,
}

impl Flag for AgentOption {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// When answers come with cards, drawings and pictures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum VisualAnswers {
    #[default]
    Automatic = 0,
    OnRequest = 1,
    Off = 2,
}

/// How far connecting a provider is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AgentSetup {
    #[default]
    None,
    /// 0 to 100, once the browser knows.
    Downloading(Option<u8>),
    Unpacking,
    /// The user signs in, in a tab.
    SigningIn,
    Failed(SetupProblem),
}

impl AgentSetup {
    /// Whether the user waits for it.
    #[must_use]
    pub const fn running(self) -> bool {
        matches!(
            self,
            Self::Downloading(_) | Self::Unpacking | Self::SigningIn
        )
    }
}

/// Why a provider couldn't be connected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum SetupProblem {
    #[default]
    Other = 0,
    Offline = 1,
    NoSpace = 2,
    /// The download isn't what the provider published.
    NotVerified = 3,
    TimedOut = 4,
    /// The account can't be used in other programs.
    NotEligible = 5,
}

/// What the browser knows about a provider on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum AgentProviderFlag {
    Installed = 1 << 0,
    SignedIn = 1 << 1,
    CanSignIn = 1 << 2,
    Sandboxed = 1 << 3,
    WebAccess = 1 << 4,
    /// The user allowed it to answer.
    Consented = 1 << 5,
    Default = 1 << 6,
}

impl Flag for AgentProviderFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// One effort level of a model, under the name its provider uses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentChoice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// A model of the account's own list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentModel {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    /// Empty for a model without effort levels.
    pub efforts: Vec<AgentChoice>,
    /// The user keeps it among the favourites.
    pub favorite: bool,
}

impl AgentModel {
    /// The level with `id`, or the one the provider starts with.
    #[must_use]
    pub fn effort(&self, id: Option<&str>) -> Option<&AgentChoice> {
        id.and_then(|id| self.efforts.iter().find(|effort| effort.id == id))
            .or_else(|| self.efforts.iter().find(|effort| effort.is_default))
            .or_else(|| self.efforts.first())
    }
}

/// A program or service that answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentProvider {
    pub id: AgentProviderId,
    pub flags: Flags<AgentProviderFlag>,
    pub order: u32,
    pub name: String,
    /// The provider's mark, such as `openai`. Empty for none.
    pub icon: String,
    pub detail: String,
    /// Why it can't be used yet. Empty when it can.
    pub status: String,
    pub models: Vec<AgentModel>,
    /// What connecting it downloads first, or zero.
    pub download_bytes: u64,
    pub setup: AgentSetup,
}

/// What a provider's picture is made of: its logo, or letters of its name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderMark {
    pub icon: String,
    pub name: String,
    pub order: u32,
}

impl AgentProvider {
    #[must_use]
    pub fn mark(&self) -> ProviderMark {
        ProviderMark {
            icon: self.icon.clone(),
            name: self.name.clone(),
            order: self.order,
        }
    }

    /// Whether a question can go to it right away.
    #[must_use]
    pub fn ready(&self) -> bool {
        self.connected() && !self.models.is_empty()
    }

    /// Whether the user connected it and its program hasn't answered yet. The
    /// browser counts it as signed out until then, and it has no models.
    #[must_use]
    pub fn being_checked(&self) -> bool {
        self.flags.has(AgentProviderFlag::Consented)
            && self.flags.has(AgentProviderFlag::Installed)
            && self.models.is_empty()
    }

    /// Whether the user connected it, and it can still be reached.
    #[must_use]
    pub fn connected(&self) -> bool {
        self.flags.has(AgentProviderFlag::Consented)
            && self.flags.has(AgentProviderFlag::Installed)
            && (self.flags.has(AgentProviderFlag::SignedIn)
                || !self.flags.has(AgentProviderFlag::CanSignIn))
    }

    /// The model with `id`, or the one the provider starts with.
    #[must_use]
    pub fn model(&self, id: Option<&str>) -> Option<&AgentModel> {
        id.and_then(|id| self.models.iter().find(|model| model.id == id))
            .or_else(|| self.models.iter().find(|model| model.is_default))
            .or_else(|| self.models.first())
    }
}

/// A saved chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentChat {
    pub id: AgentRecordId,
    pub title: String,
    pub detail: String,
    /// Unix milliseconds.
    pub updated: i64,
}

/// The provider, model and effort for the next question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelPick {
    pub provider: AgentProviderId,
    pub model: String,
    pub effort: Option<String>,
}

/// A question the user sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatRequest {
    pub text: String,
    pub pick: ModelPick,
    /// The tabs that come along.
    pub pages: Vec<TabId>,
    /// The bar was opened for a new tab.
    pub new_tab: bool,
}

/// A message in the shown chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatMessage {
    pub text: String,
    /// The text is an [`AgentSuggestion`].
    pub suggested: bool,
    /// What answers from this message on.
    pub pick: ModelPick,
    /// The tabs that come along.
    pub pages: Vec<TabId>,
}

/// The days that a chat can be kept. Zero keeps it for good.
pub const CHAT_LIFETIMES: [u32; 5] = [0, 1, 7, 30, 90];

/// What the interface asks the browser's assistant for. What comes of it
/// arrives as changed records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentCommand {
    /// A chat field opened, and a question may follow.
    Prepare,
    /// Asks every provider again what it offers.
    RefreshProviders,
    /// Starts a chat. It fills a new tab page, and stands beside another page.
    Ask(ChatRequest),
    Send(ChatMessage),
    /// Goes on with a saved chat.
    Resume {
        chat: AgentRecordId,
        message: ChatMessage,
    },
    /// Ends the answer that is on its way.
    Stop,
    /// Opens a saved chat.
    Open(AgentRecordId),
    /// Closes the shown chat.
    Close,
    /// Gives the shown chat a tab of its own, or puts it beside the page.
    FillTab(bool),
    /// Downloads what the provider needs, lets the user sign in to it, and
    /// allows it to answer.
    Connect(AgentProviderId),
    CancelConnect(AgentProviderId),
    /// Takes back what `Connect` allowed. The account stays signed in.
    Disconnect(AgentProviderId),
    /// Remembers the model for the next questions in this profile.
    SetNextModel(ModelPick),
    KeepFavorite {
        provider: AgentProviderId,
        model: String,
        keep: bool,
    },
    SetPermissionLevel(PermissionLevel),
    /// Asks what the search engine suggests for the text of a chat field. No
    /// text ends it.
    SuggestSearches(String),
    /// Remembers the width of the chat beside a page, or forgets it.
    SetChatWidth(Option<u32>),
    SetVisualAnswers(VisualAnswers),
    SetPromptSuggestions(bool),
    SetHandOverSuggestions(bool),
    SetProgramAccess(bool),
    SetHistory(bool),
    /// One of [`CHAT_LIFETIMES`].
    SetDeleteAfter(u32),
    DeleteChat(AgentRecordId),
    DeleteChats,
    Answer(AgentRecordId, AgentDecision),
    Program(ProgramAction),
}

/// What an answer would show besides text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum AgentVisual {
    StudyCards = 1,
    Quiz = 2,
    Timeline = 3,
    Compare = 4,
    Steps = 5,
    Gallery = 6,
    Chart = 7,
    Drawing = 8,
    Diagram = 9,
    Facts = 10,
    Weather = 11,
}

/// Something to ask next in the shown chat. It can repeat what a page said, so
/// it never counts as the user's own words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentSuggestion {
    /// Sent word for word.
    pub text: String,
    pub visual: Option<AgentVisual>,
}

/// A question that Krypton offers in an empty chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReadyQuestion {
    SummarizePage,
    StudyCards,
}

/// What a row under the chat field does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChatRow {
    /// Asks the row's own text.
    Ask(ReadyQuestion),
    /// Asks the row's own text, which the search engine suggested.
    Suggested,
    /// Opens a saved chat.
    Open(AgentRecordId),
    /// Searches the web for the text.
    Search,
    /// Connects a provider, and keeps the question.
    Connect(AgentProviderId),
    /// Stops connecting it.
    CancelConnect(AgentProviderId),
}
