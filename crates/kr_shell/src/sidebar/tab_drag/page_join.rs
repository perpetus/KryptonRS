//! A dragged tab over the page can join it in a split.
//!
//! The browser draws the tab and its place there, because the tab list can't
//! draw outside itself. Its own picture of the tab hides meanwhile.
use std::rc::Rc;

use gpui::{App, Context, Window, px};
use kr_core::{
    core::geometry::Point,
    model::multi_page::page_drag::{TabPageDrag, TabPageDragPhase},
};

use super::{DropTarget, TabDragState};
use crate::{Browser, ShellSession};

/// Where the tab list's window starts in the browser window.
pub(crate) fn list_origin(session: &ShellSession, window: &Window) -> Point {
    let (x, y) = session.parent_offset_in_frame(
        window.window_handle().window_id(),
        &session.layout(),
        session.window_state().client,
    );
    Point { x, y }
}

#[derive(Default)]
pub(super) struct PageJoin {
    /// Where the tab list starts in the browser window.
    origin: Point,
    /// The browser draws the tab, and a drop would ask it to join the page.
    accepted: bool,
    /// An offer waits for the event to end. It reads the newest pointer.
    queued: bool,
}

impl TabDragState {
    /// Whether the browser draws the dragged tab over a page.
    #[must_use]
    pub(crate) const fn over_page(&self) -> bool {
        self.page_join.accepted
    }

    /// Offers the tab to the page under the pointer, or takes it back once the
    /// pointer is over the tab list again.
    pub(crate) fn offer_to_page<T: 'static>(
        &mut self,
        origin: Point,
        browser: &Rc<dyn Browser>,
        cx: &mut Context<T>,
        access: fn(&mut T) -> &mut Self,
    ) {
        self.page_join.origin = origin;
        if self.page_drag(TabPageDragPhase::Move).is_none() {
            self.leave_page(browser, cx);
            return;
        }
        if std::mem::replace(&mut self.page_join.queued, true) {
            return;
        }
        let browser = Rc::clone(browser);
        let weak = cx.weak_entity();
        cx.defer(move |cx| {
            let offer = weak.update(cx, |view, _| {
                let drag = access(view);
                drag.page_join.queued = false;
                drag.page_drag(TabPageDragPhase::Move)
            });
            let Ok(Some(offer)) = offer else {
                return;
            };
            let accepted = browser.drag_tab_over_page(&offer, cx);
            drop(weak.update(cx, |view, cx| {
                let drag = access(view);
                if std::mem::replace(&mut drag.page_join.accepted, accepted) != accepted {
                    cx.notify();
                }
            }));
        });
    }

    /// Takes the tab back from the page. Every end of a drag other than a drop
    /// on the page comes here.
    pub(crate) fn leave_page(&mut self, browser: &Rc<dyn Browser>, cx: &mut App) {
        if !std::mem::take(&mut self.page_join.accepted) {
            return;
        }
        let Some(tab) = self.dragged_tab() else {
            return;
        };
        let left = TabPageDrag {
            tab,
            phase: TabPageDragPhase::Cancel,
            point: Point::default(),
        };
        let browser = Rc::clone(browser);
        cx.defer(move |cx| {
            browser.drag_tab_over_page(&left, cx);
        });
    }

    /// Lets go of the tab over the page. `ended` then hears whether it joins.
    /// Returns `false` when no page has the tab.
    pub(crate) fn drop_on_page<T: 'static>(
        &mut self,
        browser: &Rc<dyn Browser>,
        window: &Window,
        cx: &mut Context<T>,
        ended: impl FnOnce(&mut T, bool, &Window, &mut Context<T>) + 'static,
    ) -> bool {
        let Some(offer) = self
            .page_drag(TabPageDragPhase::Drop)
            .filter(|_| self.page_join.accepted && self.target == DropTarget::None)
        else {
            return false;
        };
        self.page_join.accepted = false;
        self.hold_ghost_for_drop();
        self.landed = true;
        let browser = Rc::clone(browser);
        let handle = window.window_handle();
        let weak = cx.weak_entity();
        cx.defer(move |cx| {
            let joins = browser.drag_tab_over_page(&offer, cx);
            let told = handle.update(cx, |_, window, cx| {
                weak.update(cx, |view, cx| ended(view, joins, window, cx))
            });
            if let Err(error) = told.and_then(|told| told) {
                log::debug!("tabs: the list closed before its drop ended: {error}");
            }
        });
        true
    }

    /// The drag as the browser sees it. A folder or one tab of a split can't
    /// join a page, and neither can a tab that is over the list.
    fn page_drag(&self, phase: TabPageDragPhase) -> Option<TabPageDrag> {
        if !self.is_dragging() || self.pane.is_some() {
            return None;
        }
        let tab = self.dragged_tab()?;
        let list = self.recorder.borrow().surface_bounds?;
        if list.contains(&self.pointer) {
            return None;
        }
        let point =
            self.pointer + gpui::point(px(self.page_join.origin.x), px(self.page_join.origin.y));
        Some(TabPageDrag {
            tab,
            phase,
            point: Point {
                x: f32::from(point.x),
                y: f32::from(point.y),
            },
        })
    }
}
