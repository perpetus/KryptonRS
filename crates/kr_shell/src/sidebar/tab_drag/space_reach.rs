//! A dragged row that rests at a side of the sidebar asks for the Space there.
use std::time::Duration;

use gpui::{Context, Pixels, Task, Window};
use kr_core::core::ids::SpaceId;
use kr_ui::tokens::tabs::TAB_DRAG;

use super::TabDragState;

/// A side of the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    Right,
}

#[derive(Default)]
pub(super) struct SpaceReach {
    /// How far left and right the pointer went since the press.
    span: Option<(Pixels, Pixels)>,
    asked: Option<(SpaceId, Task<()>)>,
}

impl TabDragState {
    /// The side of the sidebar the pointer came to. A drag along a side that
    /// started there stays a reorder.
    pub(crate) fn side_reached(&mut self) -> Option<Side> {
        let x = self.pointer.x;
        let (leftmost, rightmost) = self
            .space_reach
            .span
            .unwrap_or((self.origin.x, self.origin.x));
        let (leftmost, rightmost) = (leftmost.min(x), rightmost.max(x));
        self.space_reach.span = Some((leftmost, rightmost));

        let bounds = self.recorder.borrow().surface_bounds?;
        if self.pointer.y < bounds.top() || self.pointer.y >= bounds.bottom() {
            return None;
        }
        let outside = TAB_DRAG.space_edge;
        let inside = outside.min(bounds.size.width * TAB_DRAG.space_edge_share);
        let near = |depth: Pixels| depth >= -outside && depth <= inside;
        if near(x - bounds.left()) && rightmost - x >= TAB_DRAG.space_approach {
            Some(Side::Left)
        } else if near(bounds.right() - x) && x - leftmost >= TAB_DRAG.space_approach {
            Some(Side::Right)
        } else {
            None
        }
    }

    /// Waits for the pointer to rest where `space` is, then runs `reached`
    /// once. `None` ends the wait.
    pub(crate) fn reach_for<T: 'static>(
        &mut self,
        space: Option<SpaceId>,
        window: &Window,
        cx: &Context<T>,
        access: fn(&mut T) -> &mut Self,
        reached: fn(&mut T, SpaceId, &mut Context<T>),
    ) {
        let asked = self.space_reach.asked.as_ref().map(|(asked, _)| *asked);
        if asked == space {
            return;
        }
        self.space_reach.asked = space.map(|space| {
            let wait = cx.spawn_in(window, async move |weak, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(TAB_DRAG.space_rest_ms))
                    .await;
                drop(weak.update(cx, |view, cx| {
                    let drag = access(view);
                    let current = drag.space_reach.asked.as_ref().map(|(asked, _)| *asked);
                    if drag.is_dragging() && current == Some(space) {
                        reached(view, space, cx);
                    }
                }));
            });
            (space, wait)
        });
    }

    /// The list shows another Space, so the next one needs a wait of its own.
    pub(crate) fn space_changed(&mut self) {
        self.space_reach.asked = None;
    }
}
