//! The new tab page: the mark that draws itself, and the search bar under it.

use gpui::prelude::*;
use gpui::{App, Context, Corners, Div, Entity, Render, Subscription, Window, black, div, px};
use kr_core::{
    core::ids::TabId, metrics::start_page::MARK_SIZE, presentation::start_page::start_page_layout,
};
use kr_ui::{ActiveTheme as _, Appearance, Theme, tokens::start_page::START_PAGE};

use super::mark::AnimatedMark;
use crate::{
    ChromeSurface, ShellSession,
    chrome::backdrop::{ThemeBackdropView, core_color_to_rgba},
    command_bar::resting_bar::resting_bar,
};

pub(crate) struct StartPageView {
    session: Entity<ShellSession>,
    mark: Entity<AnimatedMark>,
    /// The tab the mark last drew itself for.
    greeted: Option<TabId>,
    _subscription: Subscription,
}

impl StartPageView {
    pub(crate) fn new(session: Entity<ShellSession>, cx: &mut Context<Self>) -> Self {
        let signal = session.read(cx).start_page_signal();
        let subscription = cx.observe(&signal, |page, _, cx| {
            page.move_mark(cx);
            cx.notify();
        });
        let mut page = Self {
            session,
            mark: cx.new(|_| AnimatedMark::new(px(MARK_SIZE))),
            greeted: None,
            _subscription: subscription,
        };
        page.move_mark(cx);
        page
    }

    /// Lets the mark draw itself once for each new tab, and carry light while
    /// an answer is on its way.
    fn move_mark(&mut self, cx: &mut Context<Self>) {
        let (tab, busy) = {
            let store = self.session.read(cx).store();
            let tab = store.tabs().active().filter(|_| store.draws_start_page());
            (tab, store.agent().status.busy())
        };
        let enters = tab.is_some() && tab != self.greeted;
        if enters {
            self.greeted = tab;
        }
        self.mark.update(cx, |mark, cx| {
            if enters {
                mark.enter(cx);
            }
            mark.set_working(busy && tab.is_some(), cx);
        });
    }
}

/// How much darker the page is than the chrome, which it stands back from.
pub(super) fn page_dim(theme: &Theme) -> f32 {
    if theme.system.high_contrast {
        0.0
    } else if theme.appearance == Appearance::Dark {
        START_PAGE.dim_dark
    } else {
        START_PAGE.dim_light
    }
}

/// The gradient of the Space in the page's place, with nothing on it.
pub(super) fn page_ground(session: &ShellSession, cx: &App) -> Div {
    let theme = cx.theme();
    let layout = session.layout();
    let radius = px(layout.card_radius);
    let top = if layout.seamless_toolbar {
        px(0.0)
    } else {
        radius
    };
    let backdrop = ThemeBackdropView::new(
        session.backdrop_entity(ChromeSurface::StartPage),
        core_color_to_rgba(session.active_gradient(cx).base),
        session.window_state().client,
        layout.card,
        session.workspace_texture(),
        false,
    )
    .rounded(Corners {
        top_left: top,
        top_right: top,
        bottom_left: radius,
        bottom_right: radius,
    });
    let dim = div()
        .absolute()
        .inset_0()
        .rounded_b(radius)
        .rounded_t(top)
        .bg(black().opacity(page_dim(theme)));
    div()
        .size_full()
        .relative()
        .overflow_hidden()
        .rounded_b(radius)
        .rounded_t(top)
        .child(backdrop)
        .child(dim)
}

impl Render for StartPageView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session = self.session.read(cx);
        let layout = session.layout();
        let card = layout.card;
        if card.is_empty() || !session.store().draws_start_page() {
            return div().into_any_element();
        }
        // The open bar has a window of its own, so both take their places from
        // the browser window.
        let places = start_page_layout(card);
        let mark = places.mark.offset(-card.x, -card.y);
        page_ground(session, cx)
            .font_family(cx.theme().typography.family.clone())
            .when(!mark.is_empty(), |page| {
                page.child(
                    div()
                        .absolute()
                        .left(px(mark.x))
                        .top(px(mark.y))
                        .child(self.mark.clone()),
                )
            })
            .child(resting_bar(
                &self.session,
                places.bar.offset(-card.x, -card.y),
                cx,
            ))
            .into_any_element()
    }
}
