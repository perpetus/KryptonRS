//! The assistant in the preview's browser: made-up providers, models and chats.
//! Nothing answers, downloads or signs in. A question gets the same prepared
//! answer, and connecting an account goes through its steps, so that both can be
//! seen.

mod chat;
mod samples;
mod transcript;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use gpui::{App, AppContext, Entity, WeakEntity};
use kr_core::{
    core::{
        flags::Flags,
        ids::{AgentProviderId, AgentRecordId, PrivacyFeatureId},
    },
    model::{
        agent::{
            AgentAvailability, AgentChat, AgentChoice, AgentCommand, AgentModel, AgentOption,
            AgentProvider, AgentProviderFlag, AgentSetup, AgentStatus,
        },
        agent_permissions::PermissionLevel,
    },
    state::store::{AgentUpdate, Changes, Store},
};
use kr_shell::{AssistantBrowser, ShellSession};

use crate::{fake_browser::FakeBrowser, fake_settings::ASSISTANT_SWITCH};

pub(crate) use self::{samples::AssistantSample, transcript::FakeTranscript};

const INSTALLED_PROGRAM: u64 = 1;
const ACCOUNT: u64 = 2;
const PROVIDERS: [u64; 2] = [INSTALLED_PROGRAM, ACCOUNT];
const DOWNLOAD_STEP: Duration = Duration::from_millis(60);
const SETUP_STEP: Duration = Duration::from_millis(1800);
/// 30 December 2026, 12:00 UTC.
const SAMPLE_TIME_MS: i64 = 1_798_632_000_000;

const CHATS: [(&str, &str); 3] = [
    ("Photosynthesis for the biology exam", "Yesterday"),
    ("Trains from Vienna to Trieste", "Monday"),
    ("Which laptop has the quieter fan", "Last week"),
];

/// What the made-up browser knows about its assistant.
#[derive(Clone)]
pub(crate) struct FakeAssistant(Rc<Known>);

struct Known {
    state: RefCell<AgentUpdate>,
    providers: RefCell<Vec<AgentProvider>>,
    transcript: RefCell<Option<Entity<FakeTranscript>>>,
    /// Rises with every start and stop of an answer or of connecting an account.
    attempt: Cell<u32>,
}

impl Default for FakeAssistant {
    fn default() -> Self {
        let mut options = Flags::from(AgentOption::History);
        options.set(AgentOption::SuggestsPrompts, true);
        options.set(AgentOption::SuggestsHandOver, true);
        options.set(AgentOption::AcceptsPrograms, true);
        Self(Rc::new(Known {
            state: RefCell::new(AgentUpdate {
                availability: AgentAvailability::Ready,
                switch: PrivacyFeatureId::from_raw(ASSISTANT_SWITCH),
                options,
                permission: Some(PermissionLevel::default()),
                delete_after: 30,
                ..AgentUpdate::default()
            }),
            providers: RefCell::new(
                PROVIDERS
                    .into_iter()
                    .filter_map(|id| provider(id, true))
                    .collect(),
            ),
            transcript: RefCell::default(),
            attempt: Cell::new(0),
        }))
    }
}

impl FakeAssistant {
    /// Publishes everything to a new session.
    pub(crate) fn seed(&self, store: &mut Store) -> Changes {
        let mut changes = self.records(store);
        for ((raw, (title, detail)), age) in (1..).zip(CHATS).zip(0..) {
            let Some(id) = AgentRecordId::from_raw(raw) else {
                continue;
            };
            changes |= store.upsert_agent_chat(AgentChat {
                id,
                title: title.to_owned(),
                detail: detail.to_owned(),
                updated: SAMPLE_TIME_MS - age * 86_400_000,
            });
        }
        changes
    }

    pub(crate) fn records(&self, store: &mut Store) -> Changes {
        let mut changes = store.set_agent_state(self.0.state.borrow().clone());
        for provider in self.0.providers.borrow().iter() {
            changes |= store.upsert_agent_provider(provider.clone());
        }
        changes
    }

    fn publish(&self, session: &WeakEntity<ShellSession>, cx: &mut impl AppContext) {
        drop(session.update(cx, |session, cx| {
            session.update_store(cx, |store| (self.records(store), ()));
        }));
    }

    /// Turns the assistant on or off.
    pub(crate) fn turn(&self, on: bool) {
        self.0.state.borrow_mut().availability = if on {
            AgentAvailability::Ready
        } else {
            AgentAvailability::Off
        };
    }

    fn set_status(&self, status: AgentStatus) {
        self.0.state.borrow_mut().status = status;
    }

    fn set_option(&self, option: AgentOption, on: bool) {
        self.0.state.borrow_mut().options.set(option, on);
    }

    fn set_provider(&self, id: AgentProviderId, connected: bool) {
        let Some(changed) = provider(id.get(), connected) else {
            return;
        };
        let mut providers = self.0.providers.borrow_mut();
        if let Some(row) = providers.iter_mut().find(|row| row.id == id) {
            *row = changed;
        }
    }

    fn set_setup(&self, id: AgentProviderId, setup: AgentSetup) {
        let mut providers = self.0.providers.borrow_mut();
        if let Some(row) = providers.iter_mut().find(|row| row.id == id) {
            row.setup = setup;
        }
    }

    /// Goes through the steps of connecting `id`, unless the user stops it.
    fn connect(&self, id: AgentProviderId, session: WeakEntity<ShellSession>, cx: &App) {
        let attempt = self.next_attempt();
        let assistant = self.clone();
        cx.spawn(async move |cx| {
            let downloads = (0..=100).step_by(2).map(|done| {
                let step = AgentSetup::Downloading(Some(done));
                (step, DOWNLOAD_STEP)
            });
            let steps = downloads.filter(|_| id.get() == ACCOUNT).chain([
                (AgentSetup::Unpacking, SETUP_STEP),
                (AgentSetup::SigningIn, SETUP_STEP),
            ]);
            for (step, time) in steps {
                assistant.set_setup(id, step);
                assistant.publish(&session, cx);
                cx.background_executor().timer(time).await;
                if assistant.0.attempt.get() != attempt {
                    return;
                }
            }
            assistant.set_provider(id, true);
            assistant.publish(&session, cx);
        })
        .detach();
    }

    fn next_attempt(&self) -> u32 {
        let attempt = self.0.attempt.get().wrapping_add(1);
        self.0.attempt.set(attempt);
        attempt
    }
}

fn provider(raw: u64, connected: bool) -> Option<AgentProvider> {
    let id = AgentProviderId::from_raw(raw)?;
    let program = raw == INSTALLED_PROGRAM;
    let mut flags = Flags::<AgentProviderFlag>::default();
    flags.set(AgentProviderFlag::CanSignIn, true);
    flags.set(AgentProviderFlag::Installed, program || connected);
    flags.set(AgentProviderFlag::SignedIn, connected);
    flags.set(AgentProviderFlag::Consented, connected);
    flags.set(AgentProviderFlag::Default, program);
    let models = match (connected, program) {
        (false, _) => Vec::new(),
        (true, true) => vec![
            model("opus", "Opus", &["Low", "Medium", "High", "Max"], false),
            model("sonnet", "Sonnet", &["Low", "Medium", "High"], true),
            model("haiku", "Haiku", &[], false),
        ],
        (true, false) => vec![
            model(
                "sol",
                "GPT-6.2 Sol",
                &["Light", "Standard", "Extended"],
                true,
            ),
            model("mini", "GPT-6.2 mini", &["Light", "Standard"], false),
        ],
    };
    let (name, detail) = if program {
        ("Claude Code", "Installed on this computer")
    } else {
        ("ChatGPT", "Downloads about 200 MB once")
    };
    Some(AgentProvider {
        id,
        flags,
        order: u32::from(!program),
        name: name.to_owned(),
        icon: String::new(),
        detail: detail.to_owned(),
        status: String::new(),
        models,
        download_bytes: if program { 0 } else { 202_600_000 },
        setup: AgentSetup::None,
    })
}

fn model(id: &str, name: &str, efforts: &[&str], is_default: bool) -> AgentModel {
    AgentModel {
        id: id.to_owned(),
        name: name.to_owned(),
        is_default,
        favorite: false,
        efforts: efforts
            .iter()
            .enumerate()
            .map(|(index, name)| AgentChoice {
                id: name.to_lowercase(),
                name: (*name).to_owned(),
                is_default: index == 1,
            })
            .collect(),
    }
}

impl AssistantBrowser for FakeBrowser {
    fn assistant_command(&self, command: AgentCommand, cx: &mut App) {
        let Some(session) = self.session() else {
            return;
        };
        let assistant = &self.assistant;
        match command {
            AgentCommand::Ask(request) => {
                let tab = self.chat_tab(request.new_tab, cx);
                assistant.start(&request, tab, session.clone(), cx);
            }
            AgentCommand::Send(message) | AgentCommand::Resume { message, .. } => {
                assistant.send(&message, session.clone(), cx);
            }
            AgentCommand::Stop => assistant.stop(),
            AgentCommand::Close => assistant.close_chat(&session, cx),
            AgentCommand::Open(chat) => {
                let tab = self.chat_tab(false, cx);
                assistant.open_saved(chat, tab, &session, cx);
            }
            AgentCommand::FillTab(fill) => {
                let tab = if fill { self.chat_tab(true, cx) } else { None };
                assistant.0.state.borrow_mut().chat_tab = tab;
            }
            AgentCommand::Answer(..) => {
                assistant.answered(session, cx);
                return;
            }
            AgentCommand::Program(action) => {
                FakeAssistant::program(&action, session, cx);
                return;
            }
            AgentCommand::Connect(id) => {
                assistant.connect(id, session, cx);
                return;
            }
            AgentCommand::CancelConnect(id) => {
                assistant.next_attempt();
                assistant.set_setup(id, AgentSetup::None);
            }
            AgentCommand::Disconnect(id) => assistant.set_provider(id, false),
            AgentCommand::SetVisualAnswers(when) => {
                assistant.0.state.borrow_mut().visual_answers = when;
            }
            AgentCommand::SetPromptSuggestions(on) => {
                assistant.set_option(AgentOption::SuggestsPrompts, on);
            }
            AgentCommand::SetHandOverSuggestions(on) => {
                assistant.set_option(AgentOption::SuggestsHandOver, on);
            }
            AgentCommand::SetProgramAccess(on) => {
                assistant.set_option(AgentOption::AcceptsPrograms, on);
            }
            AgentCommand::SetHistory(on) => assistant.set_option(AgentOption::History, on),
            AgentCommand::SetDeleteAfter(days) => {
                assistant.0.state.borrow_mut().delete_after = days;
            }
            AgentCommand::DeleteChats => {
                self.update_session(cx, |session, cx| {
                    session.update_store(cx, |store| {
                        let chats = (1..).zip(CHATS).map(|(id, _)| id);
                        let changes = chats
                            .filter_map(AgentRecordId::from_raw)
                            .fold(Changes::EMPTY, |all, id| all | store.remove_agent_chat(id));
                        (changes, ())
                    });
                });
            }
            AgentCommand::SetNextModel(pick) => {
                log::info!(
                    "preview: model {} with effort {:?}",
                    pick.model,
                    pick.effort
                );
                return;
            }
            AgentCommand::SetPermissionLevel(level) => {
                assistant.0.state.borrow_mut().permission = Some(level);
            }
            AgentCommand::Prepare
            | AgentCommand::RefreshProviders
            | AgentCommand::DeleteChat(_)
            | AgentCommand::SetChatWidth(_)
            | AgentCommand::SuggestSearches(_)
            | AgentCommand::KeepFavorite { .. } => return,
        }
        assistant.publish(&session, cx);
    }
}
