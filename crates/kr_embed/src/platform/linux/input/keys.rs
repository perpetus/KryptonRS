//! Keys that one of the module's windows is about to handle.

use gpui::{App, KeystrokeEvent, Window};
use kr_core::model::focus_ownership::FocusOwner;

use crate::{
    input::{InputState, SurfaceKind},
    platform::backend::{NativeWindow, native_handle, runtime},
    shell::input_actions,
};

use super::{ROUTER, Route, route, window_keys::step_switcher};

/// Runs before GPUI resolves the key, inside an application update.
pub(in super::super) fn keystroke(event: &KeystrokeEvent, window: &mut Window, cx: &mut App) {
    let Some(window) = native_handle(window) else {
        return;
    };
    let Some(Route { owner, surface }) = route(window) else {
        return;
    };
    owner.refresh_composing();
    let keystroke = &event.keystroke;
    let modifiers = keystroke.modifiers;
    let key = keystroke.key.as_str();
    let plain = !modifiers.control && !modifiers.alt;
    if plain
        && matches!(key, "escape" | "f6")
        && glance_prompt_key(&owner, window, surface, key == "escape", cx)
    {
        cx.stop_propagation();
        return;
    }
    if plain
        && key == "escape"
        && owner.text_input_active.get()
        && !owner.composing.get()
        && !owner.has_visible_grabbing_popup()
        && owner.inline_rename_id().is_some()
    {
        input_actions::cancel_inline_rename_from_input(owner.id);
        cx.stop_propagation();
        return;
    }
    if modifiers.control
        && !modifiers.alt
        && key == "tab"
        && !owner.has_grabbing_popup()
        && owner.can_open_switcher()
    {
        // The switcher works on the keys that the browser offers for the page.
        runtime::keyboard(owner.frame, None, false);
        owner.note_keyboard_left_chrome();
        owner.reset_focus();
        let _opened = step_switcher(&owner, modifiers.shift);
        cx.stop_propagation();
        return;
    }
    owner.note_interaction();
    owner.library_press.set(false);
    if matches!(key, "tab" | "f6") && surface == SurfaceKind::Chrome {
        owner.sync_focus_surfaces();
        if owner.focus.borrow().owner() != FocusOwner::Transient {
            owner.pending_popup_focus.set(None);
            owner.note_keyboard_in_chrome();
            owner.page_target.set(None);
            owner.focus.borrow_mut().enter(FocusOwner::KeyboardChrome);
        }
    }
}

fn glance_prompt_key(
    owner: &InputState,
    window: NativeWindow,
    surface: SurfaceKind,
    dismiss: bool,
    cx: &App,
) -> bool {
    if owner.composing.get()
        || owner.menu_loop.get()
        || owner.size_move.get()
        || owner.buttons_down()
        || !shows_glance_prompt(owner)
    {
        return false;
    }
    owner.sync_focus_surfaces();
    if owner.focus.borrow().owner() == FocusOwner::Transient {
        return false;
    }
    if !dismiss && surface == SurfaceKind::GlancePrompt {
        return owner.leave_glance_prompt(window);
    }
    input_actions::queue_glance_prompt_key(owner.id, dismiss, cx)
}

/// The card registers while it is on screen.
pub(super) fn shows_glance_prompt(owner: &InputState) -> bool {
    ROUTER.with_borrow(|router| {
        router.surfaces.iter().any(|(_, surface)| {
            surface.kind == SurfaceKind::GlancePrompt
                && surface
                    .owner
                    .upgrade()
                    .is_some_and(|state| state.id == owner.id)
        })
    })
}
