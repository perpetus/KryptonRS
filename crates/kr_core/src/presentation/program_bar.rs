//! What the bar over the page says about programs outside of the browser that
//! use it: what one of them asks, and which one works here.

use crate::{
    core::ids::AgentRecordId,
    model::{agent_programs::ProgramConnection, agent_requests::AgentRequest},
    state::agent::AgentState,
};

/// The bar's content. It has a request, a program, or both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProgramBar<'a> {
    /// The oldest question of a program, and how many there are.
    pub request: Option<&'a AgentRequest>,
    pub requests: usize,
    /// The program that asks, or the one that works.
    pub program: Option<&'a ProgramConnection>,
    /// How many others work here too.
    pub others: usize,
}

/// Nothing while no program needs the user or works in this window. `hidden`
/// are the programs whose bar the user put away. Their questions still show.
#[must_use]
pub fn present_program_bar<'a>(
    agent: &'a AgentState,
    hidden: &[AgentRecordId],
) -> Option<ProgramBar<'a>> {
    let request = agent.program_requests().next();
    let asks = request.and_then(|request| request.connection);
    let working = || {
        agent
            .connections()
            .iter()
            .filter(|program| program.works_here() && !hidden.contains(&program.id))
    };
    let program = match asks {
        // A program that asks to connect has nothing to stop yet.
        Some(id) => agent.connections().iter().find(|program| program.id == id),
        None => working().next(),
    };
    if request.is_none() && program.is_none() {
        return None;
    }
    let shown = program.map(|program| program.id);
    Some(ProgramBar {
        request,
        requests: agent.program_requests().count(),
        program,
        others: working().filter(|row| Some(row.id) != shown).count(),
    })
}
