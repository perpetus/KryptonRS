//! Native window command policy.

use super::{
    CommandSpec,
    HookPolicy::{ObserveOnly, Sealed},
};
use crate::model::window::WindowCommand;

pub(super) const fn spec(command: WindowCommand) -> CommandSpec {
    match command {
        WindowCommand::Minimize => super::spec("window.minimize", ObserveOnly),
        WindowCommand::ToggleMaximize => super::spec("window.toggle_maximize", ObserveOnly),
        WindowCommand::Close => super::spec("window.close", Sealed),
    }
}
