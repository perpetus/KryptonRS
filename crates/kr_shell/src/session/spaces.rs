//! Changes to the order of Spaces.

use std::rc::Rc;

use gpui::Context;
use kr_core::core::ids::SpaceId;

use super::ShellSession;

impl ShellSession {
    /// Asks the browser to move a Space to `index` among its neighbours.
    pub(crate) fn move_space(&self, space: SpaceId, index: usize, cx: &mut Context<Self>) {
        let Some(moved) = self.store.space_drop(space, index) else {
            return;
        };
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            if browser.move_space(moved.space, moved.index, cx).is_err() {
                log::warn!("spaces: the browser rejected a move");
            }
        });
    }
}
