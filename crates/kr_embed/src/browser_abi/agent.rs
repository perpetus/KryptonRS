//! Outbound `KrBrowser` calls for the assistant (`browser_abi.rs` submodule).

#![expect(
    unsafe_code,
    reason = "invokes size-checked C callbacks for the assistant"
)]

use std::{ffi::c_void, mem::size_of, ptr::null};

use gpui::App;
use kr_abi_types::{
    self as abi, KrAgentCommand, KrAgentCommandKind, KrAgentProgramAction,
    KrAgentProgramActionKind, KrAgentRecordId, KrBrowser, KrResult, KrResult_KR_ERR_UNSUPPORTED,
    KrTabId,
};
use kr_core::{
    core::{ids::AgentProviderId, result::Result as CoreResult},
    model::{
        agent::{AgentCommand, ChatMessage, ModelPick},
        agent_programs::{ProgramAccess, ProgramAction},
        agent_requests::AgentDecision,
    },
};

use crate::{
    abi_input::{Record, field},
    reentrancy::host_call,
};

use super::{BrowserCallbacks, borrow_str, map_kr_result};

type Command = unsafe extern "C" fn(*mut c_void, *const KrAgentCommand) -> KrResult;
type Respond = unsafe extern "C" fn(*mut c_void, KrAgentRecordId, u32) -> KrResult;
type Program = unsafe extern "C" fn(*mut c_void, *const KrAgentProgramAction) -> KrResult;

#[derive(Default)]
pub(super) struct AgentCalls {
    command: Option<Command>,
    respond: Option<Respond>,
    program: Option<Program>,
}

impl AgentCalls {
    pub(super) fn read(record: &Record<'_, KrBrowser>) -> Self {
        Self {
            command: field!(record, KrBrowser, agent_command).flatten(),
            respond: field!(record, KrBrowser, agent_request_response).flatten(),
            program: field!(record, KrBrowser, agent_program_action).flatten(),
        }
    }
}

fn plain(kind: KrAgentCommandKind) -> KrAgentCommand {
    let empty = borrow_str("");
    KrAgentCommand {
        struct_size: size_of::<KrAgentCommand>(),
        kind: kind.cast_unsigned(),
        flags: 0,
        id: 0,
        provider: 0,
        value: 0,
        text: empty,
        model: empty,
        name: empty,
        description: empty,
        providers: null(),
        provider_count: 0,
        reasoning: empty,
        context_tabs: null(),
        context_tab_count: 0,
    }
}

fn with_value(kind: KrAgentCommandKind, value: impl Into<u64>) -> KrAgentCommand {
    KrAgentCommand {
        value: value.into(),
        ..plain(kind)
    }
}

fn with_provider(kind: KrAgentCommandKind, provider: AgentProviderId) -> KrAgentCommand {
    KrAgentCommand {
        provider: provider.get(),
        ..plain(kind)
    }
}

/// The tabs that come along with a question.
fn pages(command: &AgentCommand) -> Vec<KrTabId> {
    let pages = if let AgentCommand::Ask(request) = command {
        request.pages.as_slice()
    } else if let AgentCommand::Send(message) | AgentCommand::Resume { message, .. } = command {
        message.pages.as_slice()
    } else {
        &[]
    };
    pages.iter().map(|tab| tab.get()).collect()
}

/// The strings stay borrowed from `message`, and the tabs from `pages`.
fn with_message(
    kind: KrAgentCommandKind,
    message: &ChatMessage,
    pages: &[KrTabId],
) -> KrAgentCommand {
    KrAgentCommand {
        text: borrow_str(&message.text),
        flags: if message.suggested {
            abi::KrAgentStartFlags_KR_AGENT_START_SUGGESTED.cast_unsigned()
        } else {
            0
        },
        context_tabs: first(pages),
        context_tab_count: pages.len(),
        ..with_pick(kind, &message.pick)
    }
}

const fn first(pages: &[KrTabId]) -> *const KrTabId {
    if pages.is_empty() {
        null()
    } else {
        pages.as_ptr()
    }
}

/// The strings stay borrowed from `pick`.
fn with_pick(kind: KrAgentCommandKind, pick: &ModelPick) -> KrAgentCommand {
    KrAgentCommand {
        model: borrow_str(&pick.model),
        reasoning: borrow_str(pick.effort.as_deref().unwrap_or_default()),
        ..with_provider(kind, pick.provider)
    }
}

fn program_action(action: &ProgramAction) -> KrAgentProgramAction {
    let base = |kind: KrAgentProgramActionKind, id: KrAgentRecordId| KrAgentProgramAction {
        struct_size: size_of::<KrAgentProgramAction>(),
        kind: kind.cast_unsigned(),
        access: ProgramAccess::Reads as u32,
        id,
        program: 0,
        task: borrow_str(""),
    };
    match action {
        ProgramAction::Offer(draft) => KrAgentProgramAction {
            task: borrow_str(draft),
            ..base(abi::KrAgentProgramActionKind_KR_AGENT_PROGRAM_OFFER, 0)
        },
        ProgramAction::List => base(abi::KrAgentProgramActionKind_KR_AGENT_PROGRAM_LIST, 0),
        ProgramAction::AddTools(program) => KrAgentProgramAction {
            program: program.get(),
            ..base(abi::KrAgentProgramActionKind_KR_AGENT_PROGRAM_ADD_TOOLS, 0)
        },
        ProgramAction::RemoveTools(program) => KrAgentProgramAction {
            program: program.get(),
            ..base(
                abi::KrAgentProgramActionKind_KR_AGENT_PROGRAM_REMOVE_TOOLS,
                0,
            )
        },
        ProgramAction::Forget(program) => KrAgentProgramAction {
            program: program.get(),
            ..base(abi::KrAgentProgramActionKind_KR_AGENT_PROGRAM_FORGET, 0)
        },
        ProgramAction::SetAccess(program, access) => KrAgentProgramAction {
            program: program.get(),
            access: *access as u32,
            ..base(abi::KrAgentProgramActionKind_KR_AGENT_PROGRAM_SET_ACCESS, 0)
        },
        ProgramAction::SetConnectionAccess(connection, access) => KrAgentProgramAction {
            access: *access as u32,
            ..base(
                abi::KrAgentProgramActionKind_KR_AGENT_PROGRAM_SET_ACCESS,
                connection.get(),
            )
        },
        ProgramAction::CopySetup => {
            base(abi::KrAgentProgramActionKind_KR_AGENT_PROGRAM_COPY_SETUP, 0)
        }
        ProgramAction::Start {
            card,
            program,
            access,
            task,
        } => KrAgentProgramAction {
            access: *access as u32,
            program: program.get(),
            task: borrow_str(task),
            ..base(
                abi::KrAgentProgramActionKind_KR_AGENT_PROGRAM_START,
                card.get(),
            )
        },
        ProgramAction::Stay(card) => base(
            abi::KrAgentProgramActionKind_KR_AGENT_PROGRAM_STAY,
            card.get(),
        ),
        ProgramAction::ChooseFolder(card) => base(
            abi::KrAgentProgramActionKind_KR_AGENT_PROGRAM_CHOOSE_FOLDER,
            card.get(),
        ),
        ProgramAction::Disconnect(program) => base(
            abi::KrAgentProgramActionKind_KR_AGENT_PROGRAM_DISCONNECT,
            program.get(),
        ),
    }
}

impl BrowserCallbacks {
    pub(crate) fn assistant_command(&self, command: &AgentCommand, cx: &mut App) -> CoreResult {
        // Has to outlive the call that borrows it.
        let pages = pages(command);
        let request = match command {
            AgentCommand::Prepare => plain(abi::KrAgentCommandKind_KR_AGENT_COMMAND_PREPARE),
            AgentCommand::RefreshProviders => {
                plain(abi::KrAgentCommandKind_KR_AGENT_COMMAND_REFRESH_PROVIDERS)
            }
            AgentCommand::Ask(request) => KrAgentCommand {
                text: borrow_str(&request.text),
                flags: if request.new_tab {
                    abi::KrAgentStartFlags_KR_AGENT_START_IN_NEW_TAB.cast_unsigned()
                } else {
                    0
                },
                context_tabs: first(&pages),
                context_tab_count: pages.len(),
                ..with_pick(abi::KrAgentCommandKind_KR_AGENT_COMMAND_ASK, &request.pick)
            },
            AgentCommand::Send(message) => with_message(
                abi::KrAgentCommandKind_KR_AGENT_COMMAND_SEND,
                message,
                &pages,
            ),
            AgentCommand::Resume { chat, message } => KrAgentCommand {
                id: chat.get(),
                ..with_message(
                    abi::KrAgentCommandKind_KR_AGENT_COMMAND_RESUME_SESSION,
                    message,
                    &pages,
                )
            },
            AgentCommand::FillTab(on) => {
                with_value(abi::KrAgentCommandKind_KR_AGENT_COMMAND_SET_SURFACE, *on)
            }
            AgentCommand::Stop => plain(abi::KrAgentCommandKind_KR_AGENT_COMMAND_STOP),
            AgentCommand::Open(chat) => KrAgentCommand {
                id: chat.get(),
                ..plain(abi::KrAgentCommandKind_KR_AGENT_COMMAND_OPEN_SESSION)
            },
            AgentCommand::Close => plain(abi::KrAgentCommandKind_KR_AGENT_COMMAND_NEW_SESSION),
            AgentCommand::Connect(provider) => {
                with_provider(abi::KrAgentCommandKind_KR_AGENT_COMMAND_CONNECT, *provider)
            }
            AgentCommand::CancelConnect(provider) => with_provider(
                abi::KrAgentCommandKind_KR_AGENT_COMMAND_CANCEL_CONNECT,
                *provider,
            ),
            // Its value of zero takes the consent back.
            AgentCommand::Disconnect(provider) => with_provider(
                abi::KrAgentCommandKind_KR_AGENT_COMMAND_SET_CONSENT,
                *provider,
            ),
            AgentCommand::SetNextModel(pick) => with_pick(
                abi::KrAgentCommandKind_KR_AGENT_COMMAND_SET_NEXT_MODEL,
                pick,
            ),
            AgentCommand::KeepFavorite {
                provider,
                model,
                keep,
            } => KrAgentCommand {
                provider: provider.get(),
                model: borrow_str(model),
                ..with_value(
                    abi::KrAgentCommandKind_KR_AGENT_COMMAND_SET_FAVORITE_MODEL,
                    *keep,
                )
            },
            AgentCommand::SetPermissionLevel(level) => with_value(
                abi::KrAgentCommandKind_KR_AGENT_COMMAND_SET_PERMISSION_LEVEL,
                *level as u32,
            ),
            AgentCommand::SetChatWidth(width) => with_value(
                abi::KrAgentCommandKind_KR_AGENT_COMMAND_SET_CHAT_WIDTH,
                width.unwrap_or_default(),
            ),
            AgentCommand::SuggestSearches(text) => KrAgentCommand {
                text: borrow_str(text),
                ..plain(abi::KrAgentCommandKind_KR_AGENT_COMMAND_SUGGEST_SEARCHES)
            },
            AgentCommand::SetVisualAnswers(when) => with_value(
                abi::KrAgentCommandKind_KR_AGENT_COMMAND_SET_VISUAL_ANSWERS,
                *when as u32,
            ),
            AgentCommand::SetPromptSuggestions(on) => with_value(
                abi::KrAgentCommandKind_KR_AGENT_COMMAND_SET_PROMPT_SUGGESTIONS,
                *on,
            ),
            AgentCommand::SetHandOverSuggestions(on) => with_value(
                abi::KrAgentCommandKind_KR_AGENT_COMMAND_SET_HAND_OVER_SUGGESTIONS,
                *on,
            ),
            AgentCommand::SetProgramAccess(on) => with_value(
                abi::KrAgentCommandKind_KR_AGENT_COMMAND_SET_PROGRAM_ACCESS,
                *on,
            ),
            AgentCommand::SetHistory(on) => {
                with_value(abi::KrAgentCommandKind_KR_AGENT_COMMAND_SET_HISTORY, *on)
            }
            AgentCommand::SetDeleteAfter(days) => with_value(
                abi::KrAgentCommandKind_KR_AGENT_COMMAND_SET_DELETE_AFTER,
                *days,
            ),
            AgentCommand::DeleteChat(chat) => KrAgentCommand {
                id: chat.get(),
                ..plain(abi::KrAgentCommandKind_KR_AGENT_COMMAND_DELETE_SESSION)
            },
            AgentCommand::DeleteChats => {
                plain(abi::KrAgentCommandKind_KR_AGENT_COMMAND_DELETE_HISTORY)
            }
            AgentCommand::Answer(request, decision) => {
                return self.answer_agent_request(request.get(), *decision, cx);
            }
            AgentCommand::Program(action) => return self.agent_program_action(action, cx),
        };
        let result = self
            .agent
            .command
            .map_or(KrResult_KR_ERR_UNSUPPORTED, |send| {
                host_call(cx, || {
                    // SAFETY: This size-checked slot belongs to the live browser context on its
                    // UI thread, and the browser copies the borrowed command before it returns.
                    unsafe { send(self.context, &raw const request) }
                })
            });
        finish(result)
    }

    fn answer_agent_request(
        &self,
        request: KrAgentRecordId,
        decision: AgentDecision,
        cx: &mut App,
    ) -> CoreResult {
        let result = self
            .agent
            .respond
            .map_or(KrResult_KR_ERR_UNSUPPORTED, |respond| {
                host_call(cx, || {
                    // SAFETY: This size-checked slot belongs to the live browser context on its
                    // UI thread.
                    unsafe { respond(self.context, request, decision as u32) }
                })
            });
        finish(result)
    }

    fn agent_program_action(&self, action: &ProgramAction, cx: &mut App) -> CoreResult {
        let request = program_action(action);
        let result = self
            .agent
            .program
            .map_or(KrResult_KR_ERR_UNSUPPORTED, |act| {
                host_call(cx, || {
                    // SAFETY: This size-checked slot belongs to the live browser context on its
                    // UI thread, and the browser copies the borrowed action before it returns.
                    unsafe { act(self.context, &raw const request) }
                })
            });
        finish(result)
    }
}

fn finish(result: KrResult) -> CoreResult {
    map_kr_result(
        result,
        "Assistant unavailable",
        "Assistant request rejected",
    )
}
