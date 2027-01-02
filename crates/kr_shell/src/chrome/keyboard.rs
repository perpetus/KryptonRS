//! Keyboard movement between the sidebar's and the toolbar's controls, and out
//! to the page (`ShellView::WireRoot`, `HandleChromeKey`, `FocusNative`).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, ElementId, Entity, FocusHandle, IntoElement, KeyDownEvent, Window, div};
use kr_core::model::window::{AnchorTarget, Element};
use kr_ui::focus_stop;

use crate::ShellSession;

/// What Tab did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabStep {
    /// Another control has the keyboard.
    Moved,
    /// There was no control left in that direction.
    Left,
}

/// Invisible stops before and after a surface's controls. Reaching one means
/// that Tab ran out of controls.
pub(crate) struct SurfaceEdges {
    start: FocusHandle,
    end: FocusHandle,
}

impl SurfaceEdges {
    pub(crate) fn new(cx: &App) -> Self {
        Self {
            start: cx.focus_handle().tab_stop(true),
            end: cx.focus_handle().tab_stop(true),
        }
    }

    /// Draw this before the surface's controls.
    pub(crate) fn start(&self) -> impl IntoElement + use<> {
        div().absolute().size_0().track_focus(&self.start)
    }

    /// Draw this after the surface's controls.
    pub(crate) fn end(&self) -> impl IntoElement + use<> {
        div().absolute().size_0().track_focus(&self.end)
    }

    fn step(&self, back: bool, window: &mut Window, cx: &mut App) -> TabStep {
        let (entry, exit) = if back {
            (&self.end, &self.start)
        } else {
            (&self.start, &self.end)
        };
        // The first step may only reach the edge that Tab comes in by.
        for _ in 0..2 {
            if back {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
            match window.focused(cx) {
                Some(now) if now == *entry => {}
                Some(now) if now != *exit => return TabStep::Moved,
                Some(_) | None => return TabStep::Left,
            }
        }
        TabStep::Left
    }

    /// Moves to the next control between the edges, from the last one back to
    /// the first.
    pub(crate) fn cycle(&self, back: bool, window: &mut Window, cx: &mut App) {
        if self.step(back, window, cx) == TabStep::Left {
            let entry = if back { &self.end } else { &self.start };
            entry.focus(window, cx);
            if back {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
        }
    }

    /// Focuses the surface's first control.
    pub(crate) fn enter(&self, window: &mut Window, cx: &mut App) {
        window.blur(cx);
        if self.step(false, window, cx) == TabStep::Left {
            window.blur(cx);
        }
    }

    /// Handles a key that no control took. Returns whether it is done with.
    pub(crate) fn on_key_down(
        &self,
        event: &KeyDownEvent,
        session: &Entity<ShellSession>,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return false;
        }
        let (typing, renaming) = {
            let session = session.read(cx);
            (session.text_input_focused(), session.inline_rename_active())
        };
        match event.keystroke.key.as_str() {
            "tab" if !renaming => {
                if self.step(modifiers.shift, window, cx) == TabStep::Left {
                    leave_to_page(session, window, cx);
                }
                true
            }
            "escape" if !modifiers.shift && !typing => {
                leave_to_page(session, window, cx);
                true
            }
            // The focused control clicks when the key comes up.
            "enter" | "space" => !typing && window.focused(cx).is_some(),
            _ => false,
        }
    }
}

/// Hands the keyboard to the page (`Shell::OnFocusPageRequested`).
fn leave_to_page(session: &Entity<ShellSession>, window: &mut Window, cx: &mut App) {
    focus_stop::release_focus(window, cx);
    if session.read(cx).chat_typing() {
        session.update(cx, ShellSession::leave_chat_text);
    }
    let browser = Rc::clone(session.read(cx).browser());
    cx.defer(move |cx| browser.focus_page(cx));
}

/// The control the host means by `target`, where one element stands for it.
pub(crate) fn control_id(target: AnchorTarget, sidebar: bool) -> Option<ElementId> {
    let id = match target {
        AnchorTarget::Element(element) => match element {
            Element::Address => "address-pill",
            Element::SecurityChip => "address-security",
            Element::Back => "nav-back",
            Element::Forward => "nav-forward",
            Element::Reload => "nav-reload",
            Element::NewTab if sidebar => "sidebar-new-tab",
            Element::NewTab => "top-chrome-new-tab",
            Element::AppMenu => "header-app-menu",
            Element::SidebarToggle | Element::CompactMode => "header-sidebar-toggle",
            Element::Library if sidebar => "sidebar-library",
            Element::Library => "toolbar-library",
            Element::Create => "sidebar-create",
            Element::Workspace => "sidebar-workspace",
            Element::Sidebar | Element::Toolbar => return None,
        },
        AnchorTarget::Action(id) => return Some(("browser-action", id.get()).into()),
        AnchorTarget::Tab(_) => return None,
    };
    Some(id.into())
}
