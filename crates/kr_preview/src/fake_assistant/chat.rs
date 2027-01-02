//! The made-up chat on screen: its answers, what to ask next, the questions to
//! the user and the hand-over to a program.

use std::time::Duration;

use gpui::{App, AppContext, AsyncApp, Context, Entity, WeakEntity};
use kr_core::{
    core::{
        flags::Flags,
        ids::{AgentRecordId, TabId},
    },
    model::{
        agent::{
            AgentOption, AgentStatus, AgentSuggestion, AgentVisual, ChatMessage, ChatRequest,
            ModelPick,
        },
        agent_programs::{
            AgentProgram, ConnectionFlag, HandOver, HandOverFlag, ProgramAccess, ProgramAction,
            ProgramConnection, ProgramFlag,
        },
        agent_requests::{AgentRequest, AgentRequestFlag, AgentRequestKind},
    },
    state::store::{Changes, Store},
};
use kr_shell::ShellSession;

use super::{CHATS, FakeAssistant, transcript::FakeTranscript};

const STARTS_FOR: Duration = Duration::from_millis(700);
const WORD: Duration = Duration::from_millis(45);
const PROGRAM_STARTS_FOR: Duration = Duration::from_millis(1600);

/// A chat that isn't one of the saved ones.
const NEW_CHAT: u64 = 100;
const REQUEST: u64 = 1;
const CARD: u64 = 1;
const PROGRAMS: [(u64, &str, &str, &str); 2] = [
    (
        1,
        "Claude Code",
        "claude",
        "C:\\Users\\you\\.local\\bin\\claude.exe",
    ),
    (
        2,
        "Codex",
        "codex",
        "C:\\Users\\you\\AppData\\Local\\Programs\\codex\\codex.exe",
    ),
];

const ANSWER: &str = "Plants turn light, water and carbon dioxide into sugar and oxygen. \
It happens in two steps.\n\n\
The light reactions run in the thylakoids. They split water, let the oxygen go, and store the \
energy in ATP and NADPH.\n\n\
The Calvin cycle runs in the stroma. It spends that energy to build sugar from carbon dioxide.\n\n\
In the browser this text comes from the model, with cards and pictures where they help.";

type SessionHandle = WeakEntity<ShellSession>;

fn record(raw: u64) -> Option<AgentRecordId> {
    AgentRecordId::from_raw(raw)
}

/// Changes the assistant's records in the window.
fn tell(
    session: &SessionHandle,
    cx: &mut impl AppContext,
    change: impl FnOnce(&mut Store) -> Changes,
) {
    drop(session.update(cx, |session, cx| {
        session.update_store(cx, |store| (change(store), ()));
    }));
}

impl FakeAssistant {
    /// Where the answers are drawn.
    pub(crate) fn show_answers_in(&self, transcript: Entity<FakeTranscript>) {
        self.0.transcript.replace(Some(transcript));
    }

    pub(super) fn write(
        &self,
        cx: &mut impl AppContext,
        write: impl FnOnce(&mut FakeTranscript, &mut Context<FakeTranscript>),
    ) {
        let transcript = self.0.transcript.borrow().clone();
        if let Some(transcript) = transcript {
            transcript.update(cx, write);
        }
    }

    /// Starts a chat. It fills `tab`, or stands beside the page.
    pub(super) fn start(
        &self,
        request: &ChatRequest,
        tab: Option<TabId>,
        session: SessionHandle,
        cx: &mut App,
    ) {
        log::info!(
            "preview: a question of {} characters for {}, with {} tabs",
            request.text.chars().count(),
            request.pick.model,
            request.pages.len(),
        );
        {
            let mut state = self.0.state.borrow_mut();
            state.chat = record(NEW_CHAT);
            state.title.clone_from(&request.text);
            state.options.set(AgentOption::Transcript, true);
            state.options.set(AgentOption::SavedTranscript, false);
            state.chat_tab = tab;
        }
        self.write(cx, FakeTranscript::clear);
        self.reply(&request.text, &request.pick, session, cx);
    }

    pub(super) fn send(&self, message: &ChatMessage, session: SessionHandle, cx: &mut App) {
        {
            let mut state = self.0.state.borrow_mut();
            state.options.set(AgentOption::SavedTranscript, false);
        }
        self.reply(&message.text, &message.pick, session, cx);
    }

    fn reply(&self, question: &str, pick: &ModelPick, session: SessionHandle, cx: &mut App) {
        {
            let mut state = self.0.state.borrow_mut();
            state.chat_provider = Some(pick.provider);
            state.chat_model.clone_from(&pick.model);
            state.status = AgentStatus::Starting;
        }
        tell(&session, cx, |store| {
            store.set_agent_suggestions(Vec::new())
        });
        self.write(cx, |transcript, cx| transcript.ask(question, cx));
        let assistant = self.clone();
        let attempt = self.next_attempt();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(STARTS_FOR).await;
            if assistant.0.attempt.get() == attempt {
                assistant.answer(attempt, &session, cx).await;
            }
        })
        .detach();
    }

    /// Writes the answer word by word, unless the user stops it.
    async fn answer(&self, attempt: u32, session: &SessionHandle, cx: &mut AsyncApp) {
        self.set_status(AgentStatus::Running);
        self.publish(session, cx);
        for word in ANSWER.split_inclusive(' ') {
            self.write(cx, |transcript, cx| transcript.answer(word, cx));
            cx.background_executor().timer(WORD).await;
            if self.0.attempt.get() != attempt {
                return;
            }
        }
        self.set_status(AgentStatus::Idle);
        self.publish(session, cx);
        self.suggest(session, cx);
    }

    /// Offers what to ask next, if the user wants that.
    fn suggest(&self, session: &SessionHandle, cx: &mut impl AppContext) {
        if !self
            .0
            .state
            .borrow()
            .options
            .has(AgentOption::SuggestsPrompts)
        {
            return;
        }
        let suggestions = [
            ("Make study cards from this", Some(AgentVisual::StudyCards)),
            (
                "Draw the two steps next to each other",
                Some(AgentVisual::Drawing),
            ),
            ("Why do plants look green?", None),
        ]
        .map(|(text, visual)| AgentSuggestion {
            text: text.to_owned(),
            visual,
        });
        tell(session, cx, |store| {
            store.set_agent_suggestions(suggestions.into())
        });
    }

    /// Ends the answer that is on its way.
    pub(super) fn stop(&self) {
        self.next_attempt();
        self.set_status(AgentStatus::Stopped);
    }

    /// Leaves an empty chat.
    pub(super) fn close_chat(&self, session: &SessionHandle, cx: &mut App) {
        self.next_attempt();
        {
            let mut state = self.0.state.borrow_mut();
            state.status = AgentStatus::Idle;
            state.chat = None;
            state.chat_provider = None;
            state.chat_model.clear();
            state.title.clear();
            state.options.set(AgentOption::Transcript, false);
            state.options.set(AgentOption::SavedTranscript, false);
        }
        self.write(cx, FakeTranscript::clear);
        tell(session, cx, |store| {
            store.set_agent_suggestions(Vec::new())
                | store.set_hand_over(None)
                | record(REQUEST).map_or(Changes::EMPTY, |request| {
                    store.remove_agent_request(request)
                })
        });
    }

    pub(super) fn open_saved(
        &self,
        chat: AgentRecordId,
        tab: Option<TabId>,
        session: &SessionHandle,
        cx: &mut App,
    ) {
        let saved = (1..).zip(CHATS).find(|(id, _)| *id == chat.get());
        let Some((_, (title, _))) = saved else {
            return;
        };
        self.close_chat(session, cx);
        {
            let mut state = self.0.state.borrow_mut();
            state.chat = Some(chat);
            title.clone_into(&mut state.title);
            state.options.set(AgentOption::Transcript, true);
            state.options.set(AgentOption::SavedTranscript, true);
            state.chat_tab = tab;
        }
        self.write(cx, |transcript, cx| {
            transcript.ask(title, cx);
            transcript.answer(ANSWER, cx);
        });
    }

    /// Stops the answer for a question to the user.
    pub(super) fn request(&self, kind: AgentRequestKind, session: &SessionHandle, cx: &mut App) {
        let Some(id) = record(REQUEST) else {
            return;
        };
        let request = if kind == AgentRequestKind::Connect {
            AgentRequest {
                id,
                kind,
                flags: Flags::from(AgentRequestFlag::CanAlwaysAllow),
                title: "Let Claude Code use Krypton?".to_owned(),
                detail: "It can open pages, read them and click. It asks you before it sends, \
                         buys or deletes something."
                    .to_owned(),
                target: PROGRAMS[0].3.to_owned(),
                preview: String::new(),
                connection: record(1),
            }
        } else {
            self.next_attempt();
            self.set_status(AgentStatus::Waiting);
            AgentRequest {
                id,
                kind,
                flags: Flags::from(AgentRequestFlag::Highlighted),
                title: "Press “Reserve seats”?".to_owned(),
                detail: "The button is marked on the page.".to_owned(),
                target: "https://tickets.example.com/checkout".to_owned(),
                preview: "2 seats, 14 March, 19:30, €84.00".to_owned(),
                connection: None,
            }
        };
        tell(session, cx, |store| store.upsert_agent_request(request));
        self.publish(session, cx);
    }

    /// Goes on after the user answered.
    pub(super) fn answered(&self, session: SessionHandle, cx: &App) {
        if self.0.state.borrow().status != AgentStatus::Waiting {
            return;
        }
        let assistant = self.clone();
        let attempt = self.next_attempt();
        cx.spawn(async move |cx| assistant.answer(attempt, &session, cx).await)
            .detach();
    }

    pub(super) fn program(action: &ProgramAction, session: SessionHandle, cx: &mut App) {
        match *action {
            ProgramAction::Offer(_) => offer_card(&session, Flags::EMPTY, cx),
            ProgramAction::Stay(_) => tell(&session, cx, |store| store.set_hand_over(None)),
            ProgramAction::ChooseFolder(_) => log::info!("preview: choose a folder"),
            ProgramAction::List => tell(&session, cx, |store| {
                store.set_agent_programs(programs(Flags::from(ProgramFlag::TakesTools)))
            }),
            ProgramAction::AddTools(_) => tell(&session, cx, |store| {
                let mut flags = Flags::from(ProgramFlag::TakesTools);
                flags.set(ProgramFlag::HasTools, true);
                store.set_agent_programs(programs(flags))
            }),
            ProgramAction::RemoveTools(_) | ProgramAction::Forget(_) => {
                tell(&session, cx, |store| {
                    store.set_agent_programs(programs(Flags::from(ProgramFlag::TakesTools)))
                });
            }
            ProgramAction::SetAccess(..)
            | ProgramAction::SetConnectionAccess(..)
            | ProgramAction::CopySetup => log::info!("preview: {action:?}"),
            ProgramAction::Disconnect(program) => {
                tell(&session, cx, |store| {
                    store.remove_program_connection(program)
                });
            }
            ProgramAction::Start {
                program, access, ..
            } => {
                offer_card(&session, Flags::from(HandOverFlag::Starting), cx);
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(PROGRAM_STARTS_FOR).await;
                    let mut flags = Flags::from(ConnectionFlag::Working);
                    flags.set(ConnectionFlag::HandedOver, true);
                    tell(&session, cx, |store| store.set_hand_over(None));
                    connect_program(&session, program, access, flags, cx);
                })
                .detach();
            }
        }
    }
}

fn programs(flags: Flags<ProgramFlag>) -> Vec<AgentProgram> {
    PROGRAMS
        .into_iter()
        .filter_map(|(id, name, icon, path)| {
            Some(AgentProgram {
                id: record(id)?,
                name: name.to_owned(),
                icon: icon.to_owned(),
                path: path.to_owned(),
                flags,
                access: ProgramAccess::default(),
                signer: String::new(),
            })
        })
        .collect()
}

/// Offers to hand the chat's task to a program.
pub(super) fn offer_card(
    session: &SessionHandle,
    flags: Flags<HandOverFlag>,
    cx: &mut impl AppContext,
) {
    let Some(id) = record(CARD) else {
        return;
    };
    let card = HandOver {
        id,
        flags,
        program: record(1),
        reason: "This takes many steps and changes files on your computer.".to_owned(),
        task: "Go through the 40 invoices in my downloads, enter each one in the accounting site \
               and list what doesn't match."
            .to_owned(),
        folder: "C:\\Users\\you\\Downloads".to_owned(),
        programs: programs(Flags::EMPTY),
    };
    tell(session, cx, |store| store.set_hand_over(Some(card)));
}

pub(super) fn connect_program(
    session: &SessionHandle,
    program: AgentRecordId,
    access: ProgramAccess,
    flags: Flags<ConnectionFlag>,
    cx: &mut impl AppContext,
) {
    let known = PROGRAMS.into_iter().find(|(id, ..)| *id == program.get());
    let Some((_, name, icon, path)) = known else {
        return;
    };
    let connection = ProgramConnection {
        id: program,
        flags,
        access,
        name: name.to_owned(),
        icon: icon.to_owned(),
        path: path.to_owned(),
        activity: "Reading tickets.example.com".to_owned(),
    };
    tell(session, cx, |store| {
        store.upsert_program_connection(connection)
    });
}
