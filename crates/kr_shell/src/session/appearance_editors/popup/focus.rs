//! Keyboard focus and tooltips shared by the editors' controls.

use std::{cell::RefCell, collections::HashMap};

use gpui::{App, ElementId, FocusHandle, KeyDownEvent, Window};

pub(super) use crate::chrome::tooltip::hover_tooltip as tooltip;

/// Tab stops kept by element id, so focus follows a control across renders.
#[derive(Default)]
pub(super) struct TabStops(RefCell<HashMap<ElementId, FocusHandle>>);

impl TabStops {
    pub(super) fn handle(&self, id: impl Into<ElementId>, cx: &App) -> FocusHandle {
        self.0
            .borrow_mut()
            .entry(id.into())
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }
}

/// Moves focus on Tab, and keeps Enter from going on to the browser.
///
/// Space passes: a text field only receives the character while the key stays
/// unhandled. Buttons keep it themselves with [`keep_space`].
pub(super) fn navigate(event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let modifiers = event.keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform {
        return;
    }
    match event.keystroke.key.as_str() {
        "tab" if modifiers.shift => window.focus_prev(cx),
        "tab" => window.focus_next(cx),
        "enter" => {}
        _ => return,
    }
    cx.stop_propagation();
}

/// Keeps the Space that presses a focused button from going on to the browser.
pub(super) fn keep_space(event: &KeyDownEvent, _: &mut Window, cx: &mut App) {
    if event.keystroke.key == "space" && !event.keystroke.modifiers.modified() {
        cx.stop_propagation();
    }
}
