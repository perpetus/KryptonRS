//! A tab offers a split only once the pointer rests on it, so that a drag along
//! the list passes the rows by.
use std::time::Duration;

use gpui::{Context, Task, Window};
use kr_core::core::ids::TabId;
use kr_ui::tokens::tabs::TAB_DRAG;

use super::TabDragState;

pub(super) struct SplitRest {
    row: TabId,
    rested: bool,
    _wait: Task<()>,
}

impl TabDragState {
    /// Whether the pointer has rested on `row`. The first call for a row starts
    /// one wait, and `refresh` runs when it ends with the pointer still there.
    pub(crate) fn rests_on<T: 'static>(
        &mut self,
        row: Option<TabId>,
        window: &Window,
        cx: &Context<T>,
        access: fn(&mut T) -> &mut Self,
        refresh: fn(&mut T, &Window, &mut Context<T>),
    ) -> bool {
        let Some(row) = row else {
            self.split_rest = None;
            return false;
        };
        if let Some(rest) = self.split_rest.as_ref().filter(|rest| rest.row == row) {
            return rest.rested;
        }
        let wait = cx.spawn_in(window, async move |weak, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(TAB_DRAG.split_rest_ms))
                .await;
            drop(cx.update(|window, cx| {
                drop(weak.update(cx, |view, cx| {
                    let drag = access(view);
                    if !drag.is_dragging() {
                        return;
                    }
                    if let Some(rest) = drag.split_rest.as_mut().filter(|rest| rest.row == row) {
                        rest.rested = true;
                        refresh(view, window, cx);
                    }
                }));
            }));
        });
        self.split_rest = Some(SplitRest {
            row,
            rested: false,
            _wait: wait,
        });
        false
    }
}
