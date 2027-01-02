//! The strip between the page and the chat. Dragging it changes the chat's
//! width, and a double click gives the chat its own width again.

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, CursorStyle, DispatchPhase, Entity, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Render, Role, Subscription, Window, canvas, div, px,
};
use kr_core::layout::chat_panel::chat_width_after_drag;
use kr_ui::ActiveTheme as _;

use crate::{
    ChatPart, ShellSession,
    chrome::hover_handle::{HoverHandle, HoverHandleState},
};

#[derive(Clone, Copy)]
struct Drag {
    /// Where the pointer was in the window, and how wide the chat was.
    from: f32,
    width: f32,
    /// The width for the next frame.
    next: Option<f32>,
}

pub(crate) struct ChatEdge {
    session: Entity<ShellSession>,
    drag: Option<Drag>,
    hovered: bool,
    handle: HoverHandleState,
    activation: Option<Subscription>,
    _changes: Subscription,
}

impl ChatEdge {
    pub(super) fn new(session: Entity<ShellSession>, cx: &mut Context<Self>) -> Self {
        let signal = session.read(cx).chat_signal();
        let changes = cx.observe(&signal, |edge: &mut Self, _, cx| {
            if edge.session.read(cx).chat_region(ChatPart::Edge).is_empty() {
                edge.drag = None;
                edge.hovered = false;
                edge.show_handle(cx);
            }
            cx.notify();
        });
        Self {
            session,
            drag: None,
            hovered: false,
            handle: HoverHandleState::default(),
            activation: None,
            _changes: changes,
        }
    }

    /// The strip moves with the chat, so the pointer's place in it says
    /// nothing. This is where the pointer is in the window.
    fn in_window(&self, x: Pixels, cx: &Context<Self>) -> f32 {
        self.session.read(cx).chat_region(ChatPart::Edge).x + f32::from(x)
    }

    fn show_handle(&mut self, cx: &mut Context<Self>) {
        let theme = cx.theme();
        let animate = theme.animations_enabled(cx);
        let duration = theme.duration(theme.motion.fast_ms).as_secs_f32();
        let shown = self.hovered || self.drag.is_some();
        if self.handle.set_shown(shown, animate, duration) {
            cx.notify();
        }
    }

    fn press(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if event.click_count >= 2 {
            self.drag = None;
            self.session
                .update(cx, |session, cx| session.resize_chat(None, true, cx));
        } else {
            self.drag = Some(Drag {
                from: self.in_window(event.position.x, cx),
                width: self.session.read(cx).layout().chat_panel.width,
                next: None,
            });
        }
        self.show_handle(cx);
        cx.notify();
    }

    fn follow(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        let at = self.in_window(event.position.x, cx);
        let layout = self.session.read(cx).layout();
        let Some(drag) = &mut self.drag else {
            return;
        };
        if !event.dragging() {
            self.finish(cx);
            return;
        }
        let width = chat_width_after_drag(&layout, drag.width, at - drag.from);
        // The page lays itself out again with every step, so once per frame is
        // enough.
        if drag.next.replace(width).is_none() {
            let edge = cx.weak_entity();
            window.on_next_frame(move |_, cx| {
                drop(edge.update(cx, |edge, cx| edge.apply(false, cx)));
            });
        }
    }

    fn apply(&mut self, done: bool, cx: &mut Context<Self>) {
        let next = self.drag.as_mut().and_then(|drag| drag.next.take());
        if next.is_none() && !done {
            return;
        }
        self.session.update(cx, |session, cx| {
            let width = next.or_else(|| session.store().chat_panel().width());
            session.resize_chat(width, done, cx);
        });
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        if self.drag.is_some() {
            self.apply(true, cx);
            self.drag = None;
            self.show_handle(cx);
            cx.notify();
        }
    }

    /// Follows the pointer wherever it goes until the button is up.
    fn capture(&self, cx: &Context<Self>) -> Option<AnyElement> {
        self.drag?;
        let (moved, released) = (cx.weak_entity(), cx.weak_entity());
        let listeners = canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        drop(moved.update(cx, |edge, cx| edge.follow(event, window, cx)));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        drop(released.update(cx, Self::finish));
                    }
                });
            },
        );
        Some(listeners.absolute().size_0().into_any_element())
    }
}

impl Render for ChatEdge {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let region = self.session.read(cx).chat_region(ChatPart::Edge);
        if region.is_empty() {
            return div().into_any_element();
        }
        self.activation.get_or_insert_with(|| {
            cx.observe_window_activation(window, |edge, window, cx| {
                if !window.is_window_active() {
                    edge.finish(cx);
                }
            })
        });
        let (opacity, moving) = self.handle.sample();
        if moving {
            let edge = cx.weak_entity();
            window.on_next_frame(move |_, cx| {
                drop(edge.update(cx, |_, cx| cx.notify()));
            });
        }
        div()
            .id("chat-edge")
            .role(Role::Splitter)
            .aria_label(kr_i18n::t!("assistant-resize-chat"))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::ResizeLeftRight)
            .on_hover(cx.listener(|edge, hovered, _, cx| {
                edge.hovered = *hovered;
                edge.show_handle(cx);
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .children(self.capture(cx))
            .child(HoverHandle::vertical(
                px(region.width),
                px(region.height),
                opacity,
            ))
            .into_any_element()
    }
}
