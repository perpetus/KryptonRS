//! What the browser says about the assistant: its state, providers, saved chats,
//! questions to the user and suggestions.

#![expect(
    unsafe_code,
    reason = "reads size-prefixed assistant records and their ABI strings"
)]

use std::{ffi::c_void, mem::size_of};

use kr_abi_types::{
    KrAgentChoice, KrAgentModel, KrAgentProvider, KrAgentProviderId, KrAgentRecordId,
    KrAgentRequest, KrAgentSession, KrAgentSessionFlags_KR_AGENT_SESSION_ARCHIVED, KrAgentState,
    KrAgentSuggestion, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrShellUI,
};
use kr_core::{
    core::{
        flags::Flags,
        ids::{AgentProviderId, AgentRecordId, PrivacyFeatureId, TabId},
    },
    model::{
        agent::{
            AgentAvailability, AgentChat, AgentChoice, AgentModel, AgentProvider, AgentSetup,
            AgentStatus, AgentSuggestion, AgentVisual, ModelPick, SetupProblem, VisualAnswers,
        },
        agent_permissions::PermissionLevel,
        agent_requests::{AgentRequest, AgentRequestKind},
    },
    state::store::AgentUpdate,
};

use crate::{
    abi_input::{Record, field, owned, records, strings, variant},
    catalog_abi::publish,
    shell::with_result,
};

pub(super) fn install(table: &mut KrShellUI) {
    table.set_agent_state = Some(set_agent_state);
    table.upsert_agent_provider = Some(upsert_agent_provider);
    table.remove_agent_provider = Some(remove_agent_provider);
    table.upsert_agent_session = Some(upsert_agent_session);
    table.remove_agent_session = Some(remove_agent_session);
    table.upsert_agent_request = Some(upsert_agent_request);
    table.remove_agent_request = Some(remove_agent_request);
    table.set_agent_suggestions = Some(set_agent_suggestions);
}

/// The contract counts from 0 to 100 and has -1 for unknown.
fn progress(raw: i32) -> Option<u8> {
    u8::try_from(raw).ok().map(|value| value.min(100))
}

fn read_state(record: &Record<'_, KrAgentState>) -> Option<AgentUpdate> {
    // SAFETY: The caller keeps every string in the record readable.
    let copy = |value| unsafe { owned(value) };
    let next =
        AgentProviderId::from_raw(field!(record, KrAgentState, next_provider).unwrap_or_default())
            .and_then(|provider| {
                let model = copy(field!(record, KrAgentState, next_model)?)?;
                let effort = copy(field!(record, KrAgentState, next_reasoning)?)?;
                Some(ModelPick {
                    provider,
                    model,
                    effort: (!effort.is_empty()).then_some(effort),
                })
            });
    Some(AgentUpdate {
        availability: variant(
            field!(record, KrAgentState, availability)?,
            &[
                AgentAvailability::Off,
                AgentAvailability::Installing,
                AgentAvailability::Ready,
                AgentAvailability::Unavailable,
            ],
        )?,
        status: variant(
            field!(record, KrAgentState, status)?,
            &[
                AgentStatus::Idle,
                AgentStatus::Starting,
                AgentStatus::Running,
                AgentStatus::Waiting,
                AgentStatus::Stopped,
                AgentStatus::Failed,
            ],
        )?,
        progress: progress(field!(record, KrAgentState, component_progress)?),
        switch: PrivacyFeatureId::from_raw(field!(record, KrAgentState, privacy_feature)?),
        delete_after: field!(record, KrAgentState, delete_after_days)?,
        error: copy(field!(record, KrAgentState, error)?)?,
        options: Flags::from_bits(field!(record, KrAgentState, flags)?),
        visual_answers: variant(
            field!(record, KrAgentState, visual_answers).unwrap_or_default(),
            &[
                VisualAnswers::Automatic,
                VisualAnswers::OnRequest,
                VisualAnswers::Off,
            ],
        )
        .unwrap_or_default(),
        // Zero is a browser without levels.
        permission: field!(record, KrAgentState, permission_level)
            .and_then(|level| variant(level.checked_sub(1)?, &PermissionLevel::ALL)),
        title: copy(field!(record, KrAgentState, title)?)?,
        chat: AgentRecordId::from_raw(field!(record, KrAgentState, session)?),
        chat_provider: AgentProviderId::from_raw(field!(record, KrAgentState, provider)?),
        chat_model: copy(field!(record, KrAgentState, model)?)?,
        notice: copy(field!(record, KrAgentState, notice)?)?,
        chat_tab: TabId::from_raw(field!(record, KrAgentState, chat_tab).unwrap_or_default()),
        chat_width: field!(record, KrAgentState, chat_width).filter(|width| *width != 0),
        search_text: field!(record, KrAgentState, search_text)
            .and_then(copy)
            .unwrap_or_default(),
        // SAFETY: The caller keeps the list and its strings readable.
        searches: field!(record, KrAgentState, search_count)
            .zip(field!(record, KrAgentState, searches))
            .and_then(|(count, list)| unsafe { strings(list, count) })
            .unwrap_or_default(),
        next,
    })
}

unsafe extern "C" fn set_agent_state(handle: *mut c_void, input: *const KrAgentState) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the state readable for this call.
        let Some(state) = (unsafe { Record::new(input) }).and_then(|record| read_state(&record))
        else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| Ok(store.set_agent_state(state)))
    })
}

fn read_choice(record: &Record<'_, KrAgentChoice>) -> Option<AgentChoice> {
    // SAFETY: The caller keeps every string in the record readable.
    let copy = |value| unsafe { owned(value) };
    Some(AgentChoice {
        id: copy(field!(record, KrAgentChoice, id)?)?,
        name: copy(field!(record, KrAgentChoice, name)?)?,
        is_default: field!(record, KrAgentChoice, is_default)?,
    })
}

fn read_model(record: &Record<'_, KrAgentModel>) -> Option<AgentModel> {
    // SAFETY: The caller keeps every string in the record readable.
    let copy = |value| unsafe { owned(value) };
    // SAFETY: The caller keeps the levels readable.
    let efforts = unsafe {
        records(
            field!(record, KrAgentModel, reasoning).unwrap_or(std::ptr::null()),
            field!(record, KrAgentModel, reasoning_count).unwrap_or_default(),
            field!(record, KrAgentModel, reasoning_size).unwrap_or_default(),
            size_of::<KrAgentChoice>(),
        )
    }?;
    Some(AgentModel {
        id: copy(field!(record, KrAgentModel, id)?)?,
        name: copy(field!(record, KrAgentModel, name)?)?,
        is_default: field!(record, KrAgentModel, is_default)?,
        efforts: efforts
            .map(|row| read_choice(&row?))
            .collect::<Option<_>>()?,
        favorite: field!(record, KrAgentModel, is_favorite).unwrap_or_default(),
    })
}

/// A state from a newer browser counts as none.
fn read_setup(record: &Record<'_, KrAgentProvider>) -> Option<AgentSetup> {
    let setup = field!(record, KrAgentProvider, setup)?;
    let done = field!(record, KrAgentProvider, setup_progress)?;
    let problem = variant(
        field!(record, KrAgentProvider, setup_error)?,
        &[
            SetupProblem::Other,
            SetupProblem::Offline,
            SetupProblem::NoSpace,
            SetupProblem::NotVerified,
            SetupProblem::TimedOut,
            SetupProblem::NotEligible,
        ],
    )
    .unwrap_or_default();
    variant(
        setup,
        &[
            AgentSetup::None,
            AgentSetup::Downloading(progress(done)),
            AgentSetup::Unpacking,
            AgentSetup::SigningIn,
            AgentSetup::Failed(problem),
        ],
    )
}

fn read_provider(record: &Record<'_, KrAgentProvider>) -> Option<AgentProvider> {
    // SAFETY: The caller keeps every string in the record readable.
    let copy = |value| unsafe { owned(value) };
    let id = AgentProviderId::from_raw(field!(record, KrAgentProvider, id)?)?;
    // SAFETY: The caller keeps the models readable.
    let models = unsafe {
        records(
            field!(record, KrAgentProvider, models)?,
            field!(record, KrAgentProvider, model_count)?,
            field!(record, KrAgentProvider, model_size)?,
            // The levels of a model are an optional tail.
            std::mem::offset_of!(KrAgentModel, reasoning),
        )
    }?;
    Some(AgentProvider {
        id,
        flags: Flags::from_bits(field!(record, KrAgentProvider, flags)?),
        order: field!(record, KrAgentProvider, order)?,
        name: copy(field!(record, KrAgentProvider, name)?)?,
        icon: field!(record, KrAgentProvider, icon)
            .and_then(copy)
            .unwrap_or_default(),
        detail: copy(field!(record, KrAgentProvider, detail)?)?,
        status: copy(field!(record, KrAgentProvider, status)?)?,
        models: models.map(|row| read_model(&row?)).collect::<Option<_>>()?,
        download_bytes: field!(record, KrAgentProvider, download_bytes).unwrap_or_default(),
        setup: read_setup(record).unwrap_or_default(),
    })
}

unsafe extern "C" fn upsert_agent_provider(
    handle: *mut c_void,
    input: *const KrAgentProvider,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the provider readable for this call.
        let Some(provider) =
            (unsafe { Record::new(input) }).and_then(|record| read_provider(&record))
        else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(
            shell,
            move |store| Ok(store.upsert_agent_provider(provider)),
        )
    })
}

unsafe extern "C" fn remove_agent_provider(handle: *mut c_void, id: KrAgentProviderId) -> KrResult {
    with_result(handle, |shell| {
        let Some(id) = AgentProviderId::from_raw(id) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| Ok(store.remove_agent_provider(id)))
    })
}

/// The browser archives chats that weren't used for a while. The interface has
/// no list of those yet, so one that is archived leaves its list.
unsafe extern "C" fn upsert_agent_session(
    handle: *mut c_void,
    input: *const KrAgentSession,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the chat readable for this call.
        let chat = (unsafe { Record::new(input) }).and_then(|record| {
            // SAFETY: The host keeps every string in the record readable.
            let copy = |value| unsafe { owned(value) };
            let archived = KrAgentSessionFlags_KR_AGENT_SESSION_ARCHIVED.cast_unsigned();
            Some((
                field!(record, KrAgentSession, flags)? & archived != 0,
                AgentChat {
                    id: AgentRecordId::from_raw(field!(record, KrAgentSession, id)?)?,
                    title: copy(field!(record, KrAgentSession, title)?)?,
                    detail: copy(field!(record, KrAgentSession, detail)?)?,
                    updated: field!(record, KrAgentSession, updated)?,
                },
            ))
        });
        let Some((archived, chat)) = chat else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| {
            Ok(if archived {
                store.remove_agent_chat(chat.id)
            } else {
                store.upsert_agent_chat(chat)
            })
        })
    })
}

unsafe extern "C" fn remove_agent_session(handle: *mut c_void, id: KrAgentRecordId) -> KrResult {
    with_result(handle, |shell| {
        let Some(id) = AgentRecordId::from_raw(id) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| Ok(store.remove_agent_chat(id)))
    })
}

fn read_request(record: &Record<'_, KrAgentRequest>) -> Option<AgentRequest> {
    // SAFETY: The caller keeps every string in the record readable.
    let copy = |value| unsafe { owned(value) };
    Some(AgentRequest {
        id: AgentRecordId::from_raw(field!(record, KrAgentRequest, id)?)?,
        kind: variant(
            field!(record, KrAgentRequest, kind)?,
            &[
                AgentRequestKind::Action,
                AgentRequestKind::Navigation,
                AgentRequestKind::TakeOver,
                AgentRequestKind::FirstContext,
                AgentRequestKind::SignedInSite,
                AgentRequestKind::Connect,
            ],
        )?,
        flags: Flags::from_bits(field!(record, KrAgentRequest, flags)?),
        title: copy(field!(record, KrAgentRequest, title)?)?,
        detail: copy(field!(record, KrAgentRequest, detail)?)?,
        target: copy(field!(record, KrAgentRequest, target)?)?,
        preview: copy(field!(record, KrAgentRequest, preview)?)?,
        connection: field!(record, KrAgentRequest, connection).and_then(AgentRecordId::from_raw),
    })
}

unsafe extern "C" fn upsert_agent_request(
    handle: *mut c_void,
    input: *const KrAgentRequest,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the request readable for this call.
        let Some(request) =
            (unsafe { Record::new(input) }).and_then(|record| read_request(&record))
        else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| Ok(store.upsert_agent_request(request)))
    })
}

unsafe extern "C" fn remove_agent_request(handle: *mut c_void, id: KrAgentRecordId) -> KrResult {
    with_result(handle, |shell| {
        let Some(id) = AgentRecordId::from_raw(id) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| Ok(store.remove_agent_request(id)))
    })
}

fn read_suggestion(record: &Record<'_, KrAgentSuggestion>) -> Option<AgentSuggestion> {
    let text = field!(record, KrAgentSuggestion, text)?;
    let visual = field!(record, KrAgentSuggestion, visual)?;
    Some(AgentSuggestion {
        // SAFETY: The caller keeps the string readable.
        text: unsafe { owned(text) }?,
        visual: visual.checked_sub(1).and_then(|visual| {
            variant(
                visual,
                &[
                    AgentVisual::StudyCards,
                    AgentVisual::Quiz,
                    AgentVisual::Timeline,
                    AgentVisual::Compare,
                    AgentVisual::Steps,
                    AgentVisual::Gallery,
                    AgentVisual::Chart,
                    AgentVisual::Drawing,
                    AgentVisual::Diagram,
                    AgentVisual::Facts,
                    AgentVisual::Weather,
                ],
            )
        }),
    })
}

unsafe extern "C" fn set_agent_suggestions(
    handle: *mut c_void,
    rows: *const KrAgentSuggestion,
    count: usize,
    stride: usize,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the rows readable for this call.
        let rows = unsafe { records(rows, count, stride, size_of::<KrAgentSuggestion>()) };
        let Some(suggestions) = rows.and_then(|rows| {
            rows.map(|row| read_suggestion(&row?))
                .collect::<Option<_>>()
        }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| {
            Ok(store.set_agent_suggestions(suggestions))
        })
    })
}
