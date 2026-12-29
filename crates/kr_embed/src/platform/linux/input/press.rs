//! Pointer events of a browser window, before GPUI's windows or the page act on
//! them.

use std::{num::NonZeroIsize, rc::Rc};

use gpui::MouseButton;
use gpui_platform::{WaylandPointer, WaylandPointerChange};
use kr_core::model::focus_ownership::FocusOwner;

use crate::{
    input::{InputState, PendingMenuDismiss, SurfaceKind},
    platform::backend::{NativeWindow, pointer, window_drag},
    shell::input_actions,
};

use super::{flyout_press, presented_in, route};

/// A press, and what it landed on. `surface` is `None` over the page, and over
/// the empty part of a bar, which belongs to the window.
pub(in super::super) struct Press {
    pub(super) window: NativeWindow,
    pub(super) surface: Option<SurfaceKind>,
    pub(in super::super) pointer: WaylandPointer,
}

/// Follows the pointer over a browser window. `true` keeps a press from the
/// module's own windows.
pub(in super::super) fn pointer_changed(
    toplevel: NonZeroIsize,
    change: WaylandPointerChange,
) -> bool {
    pointer::observe(toplevel);
    let Some(owner) = presented_in(toplevel) else {
        return false;
    };
    let Some(pointer) = pointer::over(owner.frame) else {
        return false;
    };
    let started = crate::stats::ui_stats_enabled().then(std::time::Instant::now);
    let _timing = started.map(|started| crate::stats::InputTiming {
        shell: owner.id,
        started,
        hover: false,
    });
    let window = pointer.surface.map_or(owner.frame, NativeWindow::Wayland);
    let surface = route(window)
        .filter(|route| route.owner.id == owner.id)
        .map(|route| route.surface);
    owner.refresh_composing();
    match change {
        WaylandPointerChange::Pressed(button) => {
            if pointer.surface.is_some() && surface.is_none() {
                // A card that never registered takes its own presses.
                return false;
            }
            press(
                &owner,
                toplevel,
                button,
                &Press {
                    window,
                    surface,
                    pointer,
                },
            )
        }
        WaylandPointerChange::Released(_) | WaylandPointerChange::Left => {
            window_drag::release(toplevel);
            owner.pointer_down.set(false);
            owner.queue_focus_return();
            owner.queue_hover_refresh();
            false
        }
        WaylandPointerChange::Moved => {
            window_drag::pointer_moved(toplevel, &pointer);
            owner.queue_focus_return();
            owner.queue_hover_refresh();
            false
        }
        WaylandPointerChange::Scrolled => {
            scroll(&owner, surface);
            false
        }
    }
}

fn press(
    owner: &Rc<InputState>,
    toplevel: NonZeroIsize,
    button: MouseButton,
    press: &Press,
) -> bool {
    let drags_window =
        press.surface == Some(SurfaceKind::Chrome) && window_drag::moves_window(owner, press);
    let on_chrome = press.surface == Some(SurfaceKind::Chrome);
    let window_press;
    let press = if drags_window {
        // The bar's empty part belongs to the window, as on Windows.
        window_press = Press {
            window: owner.frame,
            surface: None,
            pointer: press.pointer,
        };
        &window_press
    } else {
        press
    };
    if owner.has_visible_grabbing_popup() && flyout_press::dismiss(owner, press) {
        return true;
    }
    // An extension's popup closes on any press on the chrome.
    let popup = owner.extension_popup().filter(|_| on_chrome);
    owner.extension_popup_press.set(popup);
    if popup.is_some() {
        input_actions::dismiss_extension_popup_from_input(owner.id);
    }
    let over_popup = press.surface == Some(SurfaceKind::GrabbingPopup);
    if !over_popup {
        // A press anywhere else dismisses the search bar before anything acts on
        // the press, without using it up.
        if owner.command_bar_open() {
            input_actions::dismiss_command_bar_from_input(owner.id);
        }
        let dismisses =
            owner.library_shown() && input_actions::library_hwnd(owner.id) != Some(press.window);
        owner.library_press.set(dismisses);
        if dismisses {
            input_actions::dismiss_library_from_input(owner.id);
        }
        if owner.switcher_keys.replace(false) {
            input_actions::dismiss_tab_switcher_from_input(owner.id);
        }
        dismiss_folder_menu(owner);
    }
    if drags_window {
        owner.note_interaction();
        dismiss_menu(owner);
        window_drag::press(owner, toplevel, button, &press.pointer);
        return true;
    }
    match press.surface {
        Some(SurfaceKind::Chrome) => press_chrome(owner, press.window),
        None => press_page(owner),
        Some(SurfaceKind::GlancePrompt | SurfaceKind::Notice) => {
            owner.note_interaction();
            owner.queue_hover_refresh();
        }
        Some(SurfaceKind::GrabbingPopup) => {
            owner.note_interaction();
            owner.pointer_down.set(true);
            if owner.popup_rests(press.window) {
                owner.focus_resting_popup(press.window);
            } else if !owner.has_keyboard(press.window) {
                owner.give_keyboard(press.window, owner.holds_popup_text(press.window));
            }
            owner.queue_hover_refresh();
        }
    }
    false
}

fn press_chrome(owner: &InputState, window: NativeWindow) {
    owner.note_interaction();
    owner.pointer_down.set(true);
    let leaves_editor = owner
        .chrome_text_hwnd
        .get()
        .is_some_and(|editor| editor != window);
    if leaves_editor {
        if let Some(rename) = owner.inline_rename_id() {
            input_actions::cancel_inline_rename_from_chrome(owner.id, rename);
        }
        if owner.space_creation_active() {
            input_actions::leave_space_creation_from_input(owner.id);
        }
    }
    owner.pending_popup_focus.set(None);
    // A press inside the focused field's own surface stays with the field.
    if !owner.has_keyboard(window) || owner.focus.borrow().owner() != FocusOwner::Text {
        owner.focus.borrow_mut().enter(FocusOwner::PointerChrome);
    }
    if owner.page_target.get().is_none() {
        owner.page_target.set(Some(owner.frame));
    }
    owner.queue_hover_refresh();
    dismiss_menu(owner);
}

fn press_page(owner: &InputState) {
    owner.note_interaction();
    if owner.text_input_active.get() {
        input_actions::cancel_inline_rename_from_input(owner.id);
    }
    // Also while one of the form's popups has the keyboard: closing it must not
    // take the keyboard back from the page.
    if owner.space_creation_active() {
        input_actions::leave_space_creation_from_input(owner.id);
    }
    dismiss_menu(owner);
    // The press ends any loan before the page sees it.
    owner.focus.borrow_mut().enter(FocusOwner::Page);
    owner.pending.set(None);
    owner.page_target.set(Some(owner.frame));
    owner.give_page_keyboard();
    owner.note_keyboard_left_chrome();
    owner.queue_hover_refresh();
}

fn scroll(owner: &InputState, surface: Option<SurfaceKind>) {
    if surface == Some(SurfaceKind::GrabbingPopup) {
        return;
    }
    dismiss_folder_menu(owner);
    if owner.command_bar_open() {
        input_actions::dismiss_address_edit_menu_from_input(owner.id);
    }
    if let Some(id) = owner.scroll_dismissible_menu_id()
        && !owner.composing.get()
        && !owner.pointer_down.get()
        && !owner.size_move.get()
        && !owner.menu_loop.get()
        && let Some(point) = pointer::cursor_position()
    {
        owner.queue_menu_dismiss(PendingMenuDismiss {
            id,
            scroll: Some((
                owner.interaction.get(),
                owner.focus.borrow().generation(),
                point,
            )),
        });
    }
}

fn dismiss_menu(owner: &InputState) {
    if let Some(id) = owner.open_menu_id() {
        owner.queue_menu_dismiss(PendingMenuDismiss { id, scroll: None });
    }
}

fn dismiss_folder_menu(owner: &InputState) {
    if let Some(serial) = owner.folder_menu_serial()
        && owner.has_visible_grabbing_popup()
    {
        input_actions::dismiss_folder_menu_from_input(owner.id, serial);
    }
}
