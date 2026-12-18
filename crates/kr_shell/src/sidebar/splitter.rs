//! Draggable sidebar resize splitter with hover pill indicator
//! (ported from `sidebar_splitter.cpp:9-130`).

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    App, Context, CursorStyle, DispatchPhase, Entity, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Render, Role, Subscription, WeakEntity, Window, WindowId,
    canvas, div, px,
};
use kr_core::{
    layout::shell_layout::{ShellLayout, sidebar_width_after_drag},
    model::layout::SidebarToggle,
};
use kr_i18n::t;
use kr_ui::ActiveTheme as _;

use crate::{
    Browser, DirtySignal, ShellSession,
    chrome::hover_handle::{HoverHandle, HoverHandleState},
};

/// Pointer-captured sidebar resize handle (`SidebarSplitter` in `sidebar_splitter.cpp`).
///
/// Works on both docked and compact-revealed sidebars (`sidebar_splitter.cpp:111-116`).
pub(crate) struct SidebarSplitter {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    layout: ShellLayout,
    hovered: bool,
    dragging: bool,
    splitter_dragging: Rc<Cell<bool>>,
    suppress_hover: bool,
    drag_start_x: Pixels,
    drag_start_width: f32,
    drag_on_right: bool,
    last_requested_width: Option<f32>,
    handle: HoverHandleState,
    activation_subscription: Option<(WindowId, Subscription)>,
    _signal_subscription: Subscription,
}

impl SidebarSplitter {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        signal: &Entity<DirtySignal>,
        splitter_dragging: Rc<Cell<bool>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.observe(signal, |this, _, cx| {
            let Some(session_entity) = this.session.upgrade() else {
                return;
            };
            let next = session_entity.read(cx).layout();
            this.apply_layout(&next, cx);
        });
        Self {
            session,
            browser,
            layout: ShellLayout::default(),
            hovered: false,
            dragging: false,
            splitter_dragging,
            suppress_hover: false,
            drag_start_x: px(0.0),
            drag_start_width: 0.0,
            drag_on_right: false,
            last_requested_width: None,
            handle: HoverHandleState::default(),
            activation_subscription: None,
            _signal_subscription: subscription,
        }
    }

    /// Updates cached layout geometry (`SidebarSplitter::SetLayout`,
    /// `sidebar_splitter.cpp:118-129`).
    fn apply_layout(&mut self, layout: &ShellLayout, cx: &mut Context<Self>) {
        if self.layout == *layout {
            return;
        }
        let prev_compact = self.layout.compact_mode;
        let prev_tabs = self.layout.tabs;
        let prev_overlays = self.layout.sidebar_overlays;
        self.layout = *layout;
        self.last_requested_width = None;
        if !self.resizable()
            || prev_compact != layout.compact_mode
            || prev_tabs != layout.tabs
            || (prev_overlays && !layout.sidebar_overlays)
        {
            self.cancel_interaction(cx);
        }
        cx.notify();
    }

    /// Whether the sidebar can currently be resized (`sidebar_splitter.cpp:113-116`).
    #[must_use]
    pub(crate) const fn resizable(&self) -> bool {
        self.layout.sidebar_visible
            && !self.layout.sidebar_icon_only
            && !self.layout.sidebar_creating_space
    }

    fn cancel_interaction(&mut self, cx: &mut Context<Self>) {
        let was_dragging = self.dragging || self.splitter_dragging.get();
        self.dragging = false;
        self.splitter_dragging.set(false);
        self.last_requested_width = None;
        self.suppress_hover = false;
        self.hovered = false;
        self.handle.set_shown(false, false, 0.0);
        if was_dragging {
            self.sync_reveal_after_drag(cx);
        }
        cx.notify();
    }

    fn sync_reveal_after_drag(&self, cx: &mut Context<Self>) {
        let session = self.session.clone();
        cx.defer(move |cx| {
            if let Some(session) = session.upgrade() {
                session.update(cx, ShellSession::recompute_layout_after_drag);
            }
        });
    }

    fn refresh_handle(&mut self, cx: &mut Context<Self>) {
        let theme = cx.theme();
        let animate = theme.animations_enabled(cx);
        let duration = theme.duration(theme.motion.fast_ms).as_secs_f32();
        let show = self.resizable() && (self.dragging || (self.hovered && !self.suppress_hover));
        if self.handle.set_shown(show, animate, duration) {
            cx.notify();
        }
    }

    fn request(&self, cx: &mut Context<Self>, call: impl FnOnce(&dyn Browser, &mut App) + 'static) {
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| call(browser.as_ref(), cx));
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.resizable() {
            return;
        }
        if event.click_count >= 2 {
            let was_dragging = self.dragging || self.splitter_dragging.get();
            self.dragging = false;
            self.splitter_dragging.set(false);
            self.suppress_hover = true;
            self.refresh_handle(cx);
            if was_dragging {
                self.sync_reveal_after_drag(cx);
            }
            cx.notify();
            self.request(cx, |browser, cx| {
                browser.toggle_sidebar(SidebarToggle::Collapse, cx);
            });
            cx.stop_propagation();
            return;
        }
        self.dragging = true;
        self.splitter_dragging.set(true);
        self.last_requested_width = None;
        self.suppress_hover = false;
        self.drag_start_x = event.position.x;
        self.drag_start_width = self.layout.sidebar_width;
        self.drag_on_right = self.layout.sidebar_on_right;
        self.refresh_handle(cx);
        cx.notify();
        cx.stop_propagation();
    }

    fn on_drag_mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.dragging {
            return;
        }
        if !event.dragging() {
            self.finish_drag(cx);
            return;
        }
        let delta: f32 = (event.position.x - self.drag_start_x).into();
        let next_width = sidebar_width_after_drag(self.drag_start_width, delta, self.drag_on_right);
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let Some(prefs) = session.read(cx).store().sidebar_resize_prefs(next_width) else {
            return;
        };
        let requested = prefs.sidebar_width.unwrap_or(next_width);
        if self
            .last_requested_width
            .is_some_and(|prev| prev.to_bits() == requested.to_bits())
        {
            return;
        }
        self.last_requested_width = Some(requested);
        self.request(cx, move |browser, cx| {
            browser.resize_sidebar(requested, cx);
        });
    }

    fn finish_drag(&mut self, cx: &mut Context<Self>) {
        if !self.dragging {
            return;
        }
        self.dragging = false;
        self.splitter_dragging.set(false);
        self.last_requested_width = None;
        self.suppress_hover = true;
        self.refresh_handle(cx);
        self.sync_reveal_after_drag(cx);
        cx.notify();
    }

    fn on_drag_mouse_up(&mut self, _event: &MouseUpEvent, cx: &mut Context<Self>) {
        self.finish_drag(cx);
    }

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "GPUI on_hover listener callback signature"
    )]
    fn on_hover(&mut self, hovered: &bool, _window: &mut Window, cx: &mut Context<Self>) {
        self.hovered = *hovered;
        if !self.hovered {
            self.suppress_hover = false;
        }
        self.refresh_handle(cx);
    }
}

impl Render for SidebarSplitter {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let window_id = window.window_handle().window_id();
        if self
            .activation_subscription
            .as_ref()
            .is_none_or(|(id, _)| *id != window_id)
        {
            let sub = cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() && (this.dragging || this.splitter_dragging.get()) {
                    this.cancel_interaction(cx);
                }
            });
            self.activation_subscription = Some((window_id, sub));
        }

        if !self.resizable() {
            return div().into_any_element();
        }

        let (opacity, animating) = self.handle.sample();
        if animating {
            let weak = cx.entity().downgrade();
            window.on_next_frame(move |_, cx| {
                drop(weak.update(cx, |_, cx| cx.notify()));
            });
        }

        let drag_capture = self.dragging.then(|| {
            let weak = cx.entity().downgrade();
            let move_weak = weak.clone();
            let up_weak = weak;
            // Register window-wide move and release listeners in paint only while
            // dragging: `div::on_mouse_move` is hover-gated (`div.rs:302-311`) and
            // `div::on_drag` applies a 2 px threshold (`div.rs:51, 3165`). Win32
            // `SetCapture` (`gpui_platform_windows/src/events.rs:548`) delivers
            // pointer moves outside the window as well.
            canvas(
                |_, _, _| (),
                move |_, (), window, _| {
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _window, cx| {
                        if phase == DispatchPhase::Capture {
                            drop(
                                move_weak.update(cx, |this, cx| this.on_drag_mouse_move(event, cx)),
                            );
                        }
                    });
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, _window, cx| {
                        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                            drop(up_weak.update(cx, |this, cx| this.on_drag_mouse_up(event, cx)));
                        }
                    });
                },
            )
            .absolute()
            .size_0()
        });

        let theme = cx.theme();
        let width = theme.spacing.splitter_width;
        let zone_height = px(self.layout.sidebar.height.max(0.0));
        let on_right = self.layout.sidebar_on_right;

        div()
            .id("sidebar-splitter")
            .role(Role::Splitter)
            .aria_label(t!("sidebar-resize-sidebar"))
            .absolute()
            .top_0()
            .bottom_0()
            .when(on_right, Styled::left_0)
            .when(!on_right, Styled::right_0)
            .w(width)
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::ResizeLeftRight)
            .on_hover(cx.listener(Self::on_hover))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .children(drag_capture)
            .child(HoverHandle::vertical(width, zone_height, opacity))
            .into_any_element()
    }
}
