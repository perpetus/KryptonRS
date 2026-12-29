//! A tab dragged from the strip over the page.
use gpui::{Context, Window};
use kr_ui::ActiveTheme;

use super::HorizontalTabStrip;
use crate::sidebar::tab_drag::page_join::list_origin;

impl HorizontalTabStrip {
    pub(super) fn offer_to_page(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let origin = list_origin(session.read(cx), window);
        self.drag
            .offer_to_page(origin, &self.browser, cx, |this| &mut this.drag);
    }

    /// Ends a drag that let go over a page which can take the tab.
    pub(super) fn drop_on_page(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let dropped =
            self.drag
                .drop_on_page(&self.browser, window, cx, |this, joins, window, cx| {
                    if joins {
                        this.drag.clear();
                    } else {
                        let animate = cx.theme().animations_enabled(cx);
                        this.drag
                            .return_ghost(animate, window, cx, |this| &mut this.drag);
                    }
                    this.follow_split(cx);
                    cx.notify();
                });
        if dropped {
            self.escape_subscription = None;
            cx.notify();
        }
        dropped
    }
}
