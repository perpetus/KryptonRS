//! The unpinned section divider and its Clear action (`tab_list.cpp:520â€“640`).

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{
    App, Context, Entity, FocusHandle, MouseButton, Render, Role, StyleRefinement, Subscription,
    WeakEntity, Window, div,
};
use kr_core::presentation::clear_tabs::unpinned_tabs_idle;
use kr_i18n::t;
use kr_ui::{ActiveTheme as _, tokens::chrome::CLEAR_TABS};

use crate::{
    DirtySignal, ShellSession,
    chrome::tooltip::{tooltip_hover, tooltip_leave},
    session::TabDetails,
};

use super::row_faces::{StillDivider, clear_label, line};

struct Interaction {
    focus: FocusHandle,
    hovered: Cell<bool>,
    fade: Cell<Fade>,
}

#[derive(Clone, Copy, Default)]
struct Fade {
    from: f32,
    target: f32,
    started: Option<Instant>,
}

impl Fade {
    fn sample(self, now: Instant, duration: Duration) -> (f32, bool) {
        let Some(started) = self.started.filter(|_| !duration.is_zero()) else {
            return (self.target, false);
        };
        let progress =
            (now.duration_since(started).as_secs_f32() / duration.as_secs_f32()).min(1.0);
        (
            self.from + (self.target - self.from) * progress,
            progress < 1.0,
        )
    }
}

/// The row is a view of its own, so the pointer coming into the sidebar fades
/// the button in without drawing the rest of the sidebar again.
pub(super) struct ClearTabsRow {
    session: WeakEntity<ShellSession>,
    sidebar_hovered: bool,
    /// Notes the button as it is drawn, for a copy of the row.
    shown: Rc<Cell<StillDivider>>,
    _subscriptions: [Subscription; 2],
}

impl ClearTabsRow {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        shown: Rc<Cell<StillDivider>>,
        signal: &Entity<DirtySignal>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = [
            cx.observe(signal, |this, _, cx| this.follow_tabs(cx)),
            // Any tab can start to play sound, also one scrolled out of view.
            cx.subscribe(signal, |this, _, _: &TabDetails, cx| this.follow_tabs(cx)),
        ];
        Self {
            session,
            sidebar_hovered: false,
            shown,
            _subscriptions: subscriptions,
        }
    }

    /// Draws the button again once its arrow no longer matches the tabs.
    fn follow_tabs(&self, cx: &mut Context<Self>) {
        let shown = self.shown.get();
        if shown.icon_only != self.icon_only(cx)
            || shown.clear.is_some_and(|idle| idle != self.tabs_idle(cx))
        {
            cx.notify();
        }
    }

    fn icon_only(&self, cx: &App) -> bool {
        self.session
            .upgrade()
            .is_some_and(|session| session.read(cx).sidebar_layout().sidebar_icon_only)
    }

    fn tabs_idle(&self, cx: &App) -> bool {
        self.session.upgrade().is_some_and(|session| {
            let store = session.read(cx).store();
            unpinned_tabs_idle(
                store.tabs(),
                store.multi_page(),
                store.workspaces().active(),
            )
        })
    }

    /// The row, which fills the height the sidebar gives it.
    pub(super) fn placed(row: Entity<Self>) -> impl IntoElement {
        row.cached(StyleRefinement::default().size_full())
    }

    pub(super) fn sidebar_hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if self.sidebar_hovered != hovered {
            self.sidebar_hovered = hovered;
            cx.notify();
        }
    }
}

impl Render for ClearTabsRow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity_id();
        let theme = cx.theme().clone();
        let row = div().relative().flex().items_center().size_full();
        if self.icon_only(cx) {
            self.shown.set(StillDivider {
                clear: None,
                icon_only: true,
            });
            return row.child(line(&theme).w_full().mx(theme.spacing.tab_padding));
        }
        let interaction = window.use_keyed_state("clear-today-tabs", cx, |_, cx| {
            Rc::new(Interaction {
                focus: cx.focus_handle(),
                hovered: Cell::new(false),
                fade: Cell::new(Fade::default()),
            })
        });
        let interaction = Rc::clone(interaction.read(cx));
        let focus = interaction.focus.clone();
        let focused = focus.is_focused(window);
        let revealed = self.sidebar_hovered || focused;
        let target = if focused || (revealed && interaction.hovered.get()) {
            1.0
        } else if revealed {
            CLEAR_TABS.sidebar_hover_opacity
        } else {
            0.0
        };
        let duration = if theme.animations_enabled(cx) {
            theme.duration(CLEAR_TABS.fade_ms)
        } else {
            Duration::ZERO
        };
        let mut fade = interaction.fade.get();
        let now = Instant::now();
        if (fade.target - target).abs() > f32::EPSILON {
            fade = Fade {
                from: fade.sample(now, duration).0,
                target,
                started: Some(now),
            };
            interaction.fade.set(fade);
        }
        let (opacity, running) = fade.sample(now, duration);
        if running {
            window.request_animation_frame();
        }
        let idle = revealed && self.tabs_idle(cx);
        self.shown.set(StillDivider {
            clear: revealed.then_some(idle),
            icon_only: false,
        });
        let click_session = self.session.clone();
        let hover_session = self.session.clone();
        let key_session = self.session.clone();
        let button = div()
            .id("clear-today-tabs-button")
            .role(Role::Button)
            .aria_label(t!("tabs-clear-tabs"))
            .track_focus(&focus)
            .tab_stop(true)
            .opacity(opacity)
            .on_key_down(move |event, _, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    clear_tabs(&key_session, cx);
                    cx.stop_propagation();
                }
            })
            .when(revealed, |el| {
                el.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_hover(move |&hovered, window, cx| {
                        if interaction.hovered.replace(hovered) != hovered {
                            cx.notify(view);
                        }
                        let id = "clear-today-tabs-button".into();
                        if hovered {
                            if let Some(session) = hover_session.upgrade() {
                                let host = Rc::clone(session.read(cx).host());
                                tooltip_hover(id, t!("tabs-clear-tabs-help"), host, window, cx);
                            }
                        } else {
                            tooltip_leave(&id, cx);
                        }
                    })
                    .on_click(move |_, _, cx| clear_tabs(&click_session, cx))
            });
        row.child(
            line(&theme)
                .flex_1()
                .ml(theme.spacing.tab_padding)
                .mr(CLEAR_TABS.padding_end),
        )
        .child(
            div()
                .when(!revealed, |el| el.absolute().right_0())
                .child(clear_label(button, idle, &theme)),
        )
    }
}

fn clear_tabs(session: &WeakEntity<ShellSession>, cx: &mut App) {
    let Some(session) = session.upgrade() else {
        return;
    };
    cx.defer(move |cx| session.update(cx, ShellSession::clear_tabs));
}
