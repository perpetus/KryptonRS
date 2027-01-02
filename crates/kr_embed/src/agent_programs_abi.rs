//! The hand-over card and the programs that use the browser.

#![expect(
    unsafe_code,
    reason = "reads size-prefixed program records and their ABI strings"
)]

use std::{ffi::c_void, mem::size_of};

use kr_abi_types::{
    KrAgentConnection, KrAgentHandOver, KrAgentProgram, KrAgentRecordId, KrResult,
    KrResult_KR_ERR_INVALID_ARGUMENT, KrShellUI,
};
use kr_core::{
    core::{flags::Flags, ids::AgentRecordId},
    model::agent_programs::{AgentProgram, HandOver, ProgramAccess, ProgramConnection},
};

use crate::{
    abi_input::{Record, field, owned, records, variant},
    catalog_abi::publish,
    shell::with_result,
};

pub(super) fn install(table: &mut KrShellUI) {
    table.set_agent_hand_over = Some(set_agent_hand_over);
    table.upsert_agent_connection = Some(upsert_agent_connection);
    table.remove_agent_connection = Some(remove_agent_connection);
    table.set_agent_programs = Some(set_agent_programs);
}

fn read_program(record: &Record<'_, KrAgentProgram>) -> Option<AgentProgram> {
    // SAFETY: The caller keeps every string in the record readable.
    let copy = |value| unsafe { owned(value) };
    Some(AgentProgram {
        id: AgentRecordId::from_raw(field!(record, KrAgentProgram, id)?)?,
        name: copy(field!(record, KrAgentProgram, name)?)?,
        icon: copy(field!(record, KrAgentProgram, icon)?)?,
        path: copy(field!(record, KrAgentProgram, path)?)?,
        flags: Flags::from_bits(field!(record, KrAgentProgram, flags).unwrap_or_default()),
        access: match field!(record, KrAgentProgram, access) {
            Some(access) => variant(access, &ProgramAccess::ALL)?,
            None => ProgramAccess::default(),
        },
        signer: match field!(record, KrAgentProgram, signer) {
            Some(signer) => copy(signer)?,
            None => String::new(),
        },
    })
}

fn read_card(record: &Record<'_, KrAgentHandOver>) -> Option<HandOver> {
    // SAFETY: The caller keeps every string in the record readable.
    let copy = |value| unsafe { owned(value) };
    // SAFETY: The caller keeps the programs readable.
    let programs = unsafe {
        records(
            field!(record, KrAgentHandOver, programs)?,
            field!(record, KrAgentHandOver, program_count)?,
            field!(record, KrAgentHandOver, program_size)?,
            size_of::<KrAgentProgram>(),
        )
    }?;
    Some(HandOver {
        id: AgentRecordId::from_raw(field!(record, KrAgentHandOver, id)?)?,
        flags: Flags::from_bits(field!(record, KrAgentHandOver, flags)?),
        program: AgentRecordId::from_raw(field!(record, KrAgentHandOver, program)?),
        reason: copy(field!(record, KrAgentHandOver, reason)?)?,
        task: copy(field!(record, KrAgentHandOver, task)?)?,
        folder: copy(field!(record, KrAgentHandOver, folder)?)?,
        programs: programs
            .map(|row| read_program(&row?))
            .collect::<Option<_>>()?,
    })
}

unsafe extern "C" fn set_agent_hand_over(
    handle: *mut c_void,
    input: *const KrAgentHandOver,
) -> KrResult {
    with_result(handle, |shell| {
        if input.is_null() {
            return publish(shell, |store| Ok(store.set_hand_over(None)));
        }
        // SAFETY: The host keeps the card readable for this call.
        let Some(card) = (unsafe { Record::new(input) }).and_then(|record| read_card(&record))
        else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| Ok(store.set_hand_over(Some(card))))
    })
}

fn read_connection(record: &Record<'_, KrAgentConnection>) -> Option<ProgramConnection> {
    // SAFETY: The caller keeps every string in the record readable.
    let copy = |value| unsafe { owned(value) };
    Some(ProgramConnection {
        id: AgentRecordId::from_raw(field!(record, KrAgentConnection, id)?)?,
        flags: Flags::from_bits(field!(record, KrAgentConnection, flags)?),
        access: variant(
            field!(record, KrAgentConnection, access)?,
            &ProgramAccess::ALL,
        )?,
        name: copy(field!(record, KrAgentConnection, name)?)?,
        icon: copy(field!(record, KrAgentConnection, icon)?)?,
        path: copy(field!(record, KrAgentConnection, path)?)?,
        activity: match field!(record, KrAgentConnection, activity) {
            Some(activity) => copy(activity)?,
            None => String::new(),
        },
    })
}

unsafe extern "C" fn set_agent_programs(
    handle: *mut c_void,
    rows: *const KrAgentProgram,
    count: usize,
    stride: usize,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the rows readable for this call.
        let rows = unsafe { records(rows, count, stride, size_of::<KrAgentProgram>()) };
        let programs = rows.and_then(|rows| {
            rows.map(|row| read_program(&row?))
                .collect::<Option<Vec<_>>>()
        });
        let Some(programs) = programs else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| Ok(store.set_agent_programs(programs)))
    })
}

unsafe extern "C" fn upsert_agent_connection(
    handle: *mut c_void,
    input: *const KrAgentConnection,
) -> KrResult {
    with_result(handle, |shell| {
        // SAFETY: The host keeps the connection readable for this call.
        let Some(program) =
            (unsafe { Record::new(input) }).and_then(|record| read_connection(&record))
        else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| {
            Ok(store.upsert_program_connection(program))
        })
    })
}

unsafe extern "C" fn remove_agent_connection(handle: *mut c_void, id: KrAgentRecordId) -> KrResult {
    with_result(handle, |shell| {
        let Some(id) = AgentRecordId::from_raw(id) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        publish(shell, move |store| Ok(store.remove_program_connection(id)))
    })
}
