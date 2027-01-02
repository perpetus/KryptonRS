//! The hand-over card and the programs that use the browser.

use crate::{
    core::ids::AgentRecordId,
    model::agent_programs::{AgentProgram, HandOver, ProgramConnection},
    state::store::{Changes, Dirty, Store, change},
};

impl Store {
    #[must_use]
    pub fn set_hand_over(&mut self, card: Option<HandOver>) -> Changes {
        let changed = self.agent.hand_over != card;
        self.follow_hand_over(card.as_ref());
        self.agent.hand_over = card;
        change(Dirty::Agent, changed)
    }

    #[must_use]
    pub fn set_agent_programs(&mut self, programs: Vec<AgentProgram>) -> Changes {
        let changed = self.agent.programs != programs;
        self.agent.programs = programs;
        change(Dirty::Agent, changed)
    }

    #[must_use]
    pub fn upsert_program_connection(&mut self, program: ProgramConnection) -> Changes {
        let connections = &mut self.agent.connections;
        match connections.iter_mut().find(|row| row.id == program.id) {
            Some(row) if *row == program => return Changes::EMPTY,
            Some(row) => *row = program,
            None => connections.push(program),
        }
        Dirty::Agent.into()
    }

    #[must_use]
    pub fn remove_program_connection(&mut self, id: AgentRecordId) -> Changes {
        let connections = &mut self.agent.connections;
        let before = connections.len();
        connections.retain(|row| row.id != id);
        let changed = connections.len() != before;
        change(Dirty::Agent, changed)
    }
}
