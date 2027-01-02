//! What `--open` shows of the assistant.

use std::rc::Rc;

use gpui::App;
use kr_core::{
    core::{
        flags::Flags,
        ids::{AgentProviderId, AgentRecordId},
    },
    model::{
        agent::{AgentCommand, ChatRequest, ModelPick},
        agent_programs::{ConnectionFlag, ProgramAccess},
        agent_requests::AgentRequestKind,
    },
};
use kr_shell::AssistantBrowser as _;

use super::{
    INSTALLED_PROGRAM, PROVIDERS,
    chat::{connect_program, offer_card},
};
use crate::fake_browser::FakeBrowser;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AssistantSample {
    NewTab,
    /// The search bar as a chat, on the new tab page.
    Bar,
    /// The search bar as a chat about the page behind it.
    PageBar,
    /// The search bar as a chat that nothing can answer yet.
    Setup,
    /// An empty chat beside the page.
    Panel,
    /// A chat with an answer, beside the page.
    Answer,
    /// The same, filling a tab.
    Tab,
    /// The assistant asks before it presses a button.
    Approval,
    /// The assistant offers to hand the task to a program.
    HandOver,
    /// A program asks to use the browser.
    Connect,
    /// A program uses the browser.
    Connected,
}

impl AssistantSample {
    pub(crate) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "new-tab" => Self::NewTab,
            "chat" => Self::Bar,
            "chat-page" => Self::PageBar,
            "chat-setup" => Self::Setup,
            "chat-panel" => Self::Panel,
            "chat-answer" => Self::Answer,
            "chat-tab" => Self::Tab,
            "chat-approval" => Self::Approval,
            "chat-hand-over" => Self::HandOver,
            "chat-connect" => Self::Connect,
            "chat-connected" => Self::Connected,
            _ => return None,
        })
    }

    pub(crate) fn open(self, browser: &Rc<FakeBrowser>, cx: &mut App) {
        match self {
            Self::NewTab => browser.open_new_tab(cx),
            Self::Bar | Self::PageBar | Self::Setup => self.open_bar(browser, cx),
            Self::Panel => show_panel(browser, cx),
            Self::Tab => {
                browser.assistant_command(AgentCommand::FillTab(true), cx);
                ask(browser, cx);
            }
            Self::Answer | Self::Approval | Self::HandOver | Self::Connect | Self::Connected => {
                show_panel(browser, cx);
                ask(browser, cx);
                self.interrupt(browser, cx);
            }
        }
    }

    fn open_bar(self, browser: &Rc<FakeBrowser>, cx: &mut App) {
        if self == Self::Setup {
            for id in PROVIDERS.into_iter().filter_map(AgentProviderId::from_raw) {
                browser.assistant_command(AgentCommand::Disconnect(id), cx);
            }
        }
        if self != Self::PageBar {
            browser.open_new_tab(cx);
        }
        let browser = Rc::clone(browser);
        // The bar of a new tab opens on a later turn.
        cx.defer(move |cx| {
            browser.update_session(cx, |session, cx| {
                if !session.store().command_bar().open {
                    session.focus_address(true, cx);
                }
                session.open_chat(cx);
            });
        });
    }

    fn interrupt(self, browser: &FakeBrowser, cx: &mut App) {
        let (Some(session), Some(program)) = (browser.session(), AgentRecordId::from_raw(1)) else {
            return;
        };
        match self {
            Self::Approval => {
                browser
                    .assistant
                    .request(AgentRequestKind::Action, &session, cx);
            }
            Self::Connect => {
                browser
                    .assistant
                    .request(AgentRequestKind::Connect, &session, cx);
            }
            Self::HandOver => offer_card(&session, Flags::EMPTY, cx),
            Self::Connected => connect_program(
                &session,
                program,
                ProgramAccess::Reads,
                Flags::from(ConnectionFlag::Working),
                cx,
            ),
            Self::NewTab
            | Self::Bar
            | Self::PageBar
            | Self::Setup
            | Self::Panel
            | Self::Answer
            | Self::Tab => {}
        }
    }
}

fn show_panel(browser: &FakeBrowser, cx: &mut App) {
    browser.update_session(cx, |session, cx| session.show_chat(true, true, cx));
}

fn ask(browser: &FakeBrowser, cx: &mut App) {
    let Some(provider) = AgentProviderId::from_raw(INSTALLED_PROGRAM) else {
        return;
    };
    let request = ChatRequest {
        text: "How does photosynthesis work?".to_owned(),
        pick: ModelPick {
            provider,
            model: "sonnet".to_owned(),
            effort: None,
        },
        pages: Vec::new(),
        new_tab: false,
    };
    browser.assistant_command(AgentCommand::Ask(request), cx);
}
