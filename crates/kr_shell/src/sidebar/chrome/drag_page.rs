//! A tab dragged from the sidebar over the page.
use gpui::{Context, Window};
use kr_ui::ActiveTheme;

use super::SidebarChrome;
use crate::sidebar::tab_drag::page_join::list_origin;

impl SidebarChrome {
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
                        this.relist(cx);
                        this.follow_split(cx);
                    } else {
                        this.return_drag_to_source(window, cx);
                    }
                    cx.notify();
                });
        if dropped {
            self.escape_subscription = None;
            self.autoscroll_active = false;
            let theme = cx.theme().clone();
            let animate = theme.animations_enabled(cx);
            self.favorites.end_drag(false, &theme, animate);
            cx.notify();
        }
        dropped
    }
}
