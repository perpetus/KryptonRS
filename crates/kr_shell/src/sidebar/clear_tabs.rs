//! The unpinned section divider and its Clear action (`tab_list.cpp:520â€“640`).

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{App, FocusHandle, FontWeight, MouseButton, Role, WeakEntity, Window, div};
use kr_core::presentation::clear_tabs::{tabs_to_clear, unpinned_tabs_idle};
use kr_i18n::t;
use kr_ui::{ActiveTheme as _, IconRole, IconSurface, IconView, tokens::chrome::CLEAR_TABS};

use crate::{
    ShellSession,
    chrome::tooltip::{tooltip_hover, tooltip_leave},
};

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

#[derive(IntoElement)]
pub(super) struct Divider {
    pub(super) sidebar_hovered: bool,
    pub(super) icon_only: bool,
    pub(super) session: WeakEntity<ShellSession>,
}

impl RenderOnce for Divider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let row = div().relative().flex().items_center().size_full();
        let line = || {
            div()
                .h(theme.spacing.separator_thickness)
                .bg(theme.palette.separator)
        };
        if self.icon_only {
            return row.child(line().w_full().mx(theme.spacing.tab_padding));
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
        let idle = revealed
            && self.session.upgrade().is_some_and(|session| {
                let store = session.read(cx).store();
                unpinned_tabs_idle(
                    store.tabs(),
                    store.multi_page(),
                    store.workspaces().active(),
                )
            });
        let click_session = self.session.clone();
        let hover_session = self.session.clone();
        let key_session = self.session;
        let button = div()
            .id("clear-today-tabs-button")
            .role(Role::Button)
            .aria_label(t!("tabs-clear-tabs"))
            .track_focus(&focus)
            .tab_stop(true)
            .flex_none()
            .flex()
            .items_center()
            .gap(CLEAR_TABS.gap)
            .pl(CLEAR_TABS.padding_start)
            .pr(CLEAR_TABS.padding_end)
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
                            window.refresh();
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
            })
            .font_family(theme.typography.family.clone())
            .font_weight(FontWeight::MEDIUM)
            .text_size(theme.scale_font(CLEAR_TABS.font_size))
            .text_color(theme.palette.text)
            .child(t!("tabs-clear-tabs"))
            .when(idle, |el| {
                el.child(
                    IconView::new(IconRole::ArrowDown)
                        .size(CLEAR_TABS.icon_size)
                        .surface(IconSurface::Chrome)
                        .color(theme.palette.text),
                )
            });
        row.child(
            line()
                .flex_1()
                .ml(theme.spacing.tab_padding)
                .mr(CLEAR_TABS.padding_end),
        )
        .child(
            div()
                .when(!revealed, |el| el.absolute().right_0())
                .child(button),
        )
    }
}

fn clear_tabs(session: &WeakEntity<ShellSession>, cx: &mut App) {
    let Some(entity) = session.upgrade() else {
        return;
    };
    cx.defer(move |cx| {
        let shell = entity.read(cx);
        let store = shell.store();
        let mut tabs = Vec::new();
        tabs_to_clear(
            store.tabs(),
            store.multi_page(),
            store.workspaces().active(),
            &mut tabs,
        );
        if tabs.is_empty() {
            return;
        }
        let open_replacement = tabs.len() == store.tabs().tabs().len();
        let browser = Rc::clone(shell.browser());
        if open_replacement {
            browser.new_tab(cx);
        }
        for tab in tabs {
            browser.close_tab(tab, cx);
        }
        entity.update(cx, |shell, cx| {
            let _shown = shell.show_notification(t!("tabs-cleared").to_string(), cx);
        });
    });
}
