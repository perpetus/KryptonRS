//! A row dragged to a side of the sidebar goes on to the Space there.

use gpui::{Context, Window};
use kr_core::core::ids::SpaceId;

use super::SidebarChrome;
use crate::sidebar::tab_drag::{DropTarget, space_reach::Side};

impl SidebarChrome {
    /// Asks for the neighbouring Space once the pointer rests at a side.
    pub(super) fn follow_side(&mut self, window: &Window, cx: &Context<Self>) {
        let side = self
            .drag
            .side_reached()
            .filter(|_| !matches!(self.drag.target, DropTarget::Essentials { .. }))
            .filter(|_| !self.drag.over_page());
        let space = side.and_then(|side| self.space_beside(side, cx));
        self.drag.reach_for(
            space,
            window,
            cx,
            |this| &mut this.drag,
            |this, space, cx| {
                this.space_strip
                    .update(cx, |strip, _| strip.slide_to(space));
                crate::session::commands::request(
                    &this.session,
                    kr_core::command::UiCommand::Spaces(
                        kr_core::command::spaces::SpaceAction::Select(space),
                    ),
                    kr_core::command::CommandOrigin::User,
                    cx,
                );
            },
        );
    }

    /// The Space next to the shown one on `side`. A tab never changes its
    /// profile, so a Space with another one doesn't count.
    fn space_beside(&self, side: Side, cx: &Context<Self>) -> Option<SpaceId> {
        if !self.browser.can_switch_space() {
            return None;
        }
        let session = self.session.upgrade()?;
        let store = session.read(cx).store();
        let shown = store.workspaces().active();
        let spaces = store.workspaces().spaces();
        let at = spaces.iter().position(|space| space.id == shown)?;
        let follows = (side == Side::Right) != store.window().right_to_left;
        let beside = if follows {
            at.checked_add(1)
        } else {
            at.checked_sub(1)
        }?;
        let space = spaces.get(beside)?.id;
        let profile = store.container_profile(shown);
        space.filter(|_| profile.is_some() && store.container_profile(space) == profile)
    }

    /// Looks again where the drag is once the rows of its new Space are drawn.
    pub(super) fn settle_drag_in_space(&mut self, window: &Window, cx: &Context<Self>) {
        if !std::mem::take(&mut self.drag_changed_space) || !self.drag.is_dragging() {
            return;
        }
        let weak = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| {
            drop(weak.update(cx, |this, cx| {
                if this.drag.is_dragging() {
                    this.update_drag_target(window, cx);
                    this.follow_side(window, cx);
                    this.drag.move_ghost(window, cx);
                    cx.notify();
                }
            }));
        });
    }
}
