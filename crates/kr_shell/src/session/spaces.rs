//! Changes to the order of Spaces.

use gpui::Context;
use kr_core::{
    command::{CommandOrigin, UiCommand, spaces::SpaceAction},
    core::ids::SpaceId,
};

use super::ShellSession;

impl ShellSession {
    /// Asks the browser to move a Space to `index` among its neighbours.
    pub(crate) fn move_space(&mut self, space: SpaceId, index: usize, cx: &mut Context<Self>) {
        let Some(moved) = self.store.space_drop(space, index) else {
            return;
        };
        self.dispatch(
            UiCommand::Spaces(SpaceAction::Move {
                space: moved.space,
                index: moved.index,
            }),
            CommandOrigin::User,
            cx,
        );
    }
}
