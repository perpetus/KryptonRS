//! Keys that act on the window while the page has the keyboard: the tab
//! switcher's, and those for the Glance card.
//!
//! The compositor sends every key of a browser window to the browser, so the
//! browser offers these before the page gets them.

use std::rc::Rc;

use kr_abi_types::{
    KrLinuxKeyFlags_KR_LINUX_KEY_ALT as ALT, KrLinuxKeyFlags_KR_LINUX_KEY_CONTROL as CONTROL,
    KrLinuxKeyFlags_KR_LINUX_KEY_SHIFT as SHIFT, KrLinuxWindowKey_KR_LINUX_WINDOW_KEY_CONTROL,
    KrLinuxWindowKey_KR_LINUX_WINDOW_KEY_DOWN, KrLinuxWindowKey_KR_LINUX_WINDOW_KEY_ENTER,
    KrLinuxWindowKey_KR_LINUX_WINDOW_KEY_ESCAPE, KrLinuxWindowKey_KR_LINUX_WINDOW_KEY_F6,
    KrLinuxWindowKey_KR_LINUX_WINDOW_KEY_LEFT, KrLinuxWindowKey_KR_LINUX_WINDOW_KEY_RIGHT,
    KrLinuxWindowKey_KR_LINUX_WINDOW_KEY_TAB, KrLinuxWindowKey_KR_LINUX_WINDOW_KEY_UP,
};
use kr_core::model::focus_ownership::FocusOwner;

use crate::{input::InputState, registry::ShellId, shell::input_actions};

use super::keys::shows_glance_prompt;

#[derive(Clone, Copy, PartialEq, Eq)]
enum WindowKey {
    Control,
    Tab,
    Enter,
    Escape,
    F6,
    Left,
    Right,
    Up,
    Down,
}

impl WindowKey {
    fn from_abi(key: u32) -> Option<Self> {
        [
            (KrLinuxWindowKey_KR_LINUX_WINDOW_KEY_CONTROL, Self::Control),
            (KrLinuxWindowKey_KR_LINUX_WINDOW_KEY_TAB, Self::Tab),
            (KrLinuxWindowKey_KR_LINUX_WINDOW_KEY_ENTER, Self::Enter),
            (KrLinuxWindowKey_KR_LINUX_WINDOW_KEY_ESCAPE, Self::Escape),
            (KrLinuxWindowKey_KR_LINUX_WINDOW_KEY_F6, Self::F6),
            (KrLinuxWindowKey_KR_LINUX_WINDOW_KEY_LEFT, Self::Left),
            (KrLinuxWindowKey_KR_LINUX_WINDOW_KEY_RIGHT, Self::Right),
            (KrLinuxWindowKey_KR_LINUX_WINDOW_KEY_UP, Self::Up),
            (KrLinuxWindowKey_KR_LINUX_WINDOW_KEY_DOWN, Self::Down),
        ]
        .into_iter()
        .find_map(|(value, name)| (value.cast_unsigned() == key).then_some(name))
    }
}

/// Takes a key that the browser offers to one of the window's shells. Returns
/// whether the page must not get it. Only the shell on screen uses one.
pub(crate) fn window_key(owner: &Rc<InputState>, key: u32, flags: u32, pressed: bool) -> bool {
    let Some(key) = WindowKey::from_abi(key).filter(|_| owner.is_presented()) else {
        return false;
    };
    owner.refresh_composing();
    let held = |flag: i32| flags & flag.cast_unsigned() != 0;
    if pressed && key == WindowKey::Tab && held(CONTROL) && !held(ALT) {
        return step_switcher(owner, held(SHIFT));
    }
    if owner.switcher_open() {
        return switcher_key(owner, key, pressed);
    }
    let plain = !held(CONTROL) && !held(ALT);
    pressed
        && plain
        && matches!(key, WindowKey::Escape | WindowKey::F6)
        && glance_key(owner, key == WindowKey::Escape)
}

/// Opens the tab switcher, or moves its selection.
pub(super) fn step_switcher(owner: &Rc<InputState>, back: bool) -> bool {
    if owner.composing.get()
        || owner.buttons_down()
        || !(owner.switcher_open() || owner.can_open_switcher())
    {
        return false;
    }
    owner.switcher_keys.set(true);
    input_actions::move_tab_switcher_from_input(owner.id, if back { -1 } else { 1 });
    true
}

fn switcher_key(owner: &InputState, key: WindowKey, pressed: bool) -> bool {
    let id = owner.id;
    match (key, pressed) {
        (WindowKey::Control, false) | (WindowKey::Enter, true) => {
            owner.switcher_keys.set(false);
            owner.queue_focus_return();
            input_actions::accept_tab_switcher_from_input(id);
        }
        (WindowKey::Escape | WindowKey::F6, true) => {
            owner.switcher_keys.set(false);
            owner.queue_focus_return();
            input_actions::dismiss_tab_switcher_from_input(id);
        }
        (WindowKey::Left, true) => input_actions::move_tab_switcher_from_input(id, -1),
        (WindowKey::Right, true) => input_actions::move_tab_switcher_from_input(id, 1),
        (WindowKey::Up, true) => {
            input_actions::move_tab_switcher_from_input(id, -switcher_row(id));
        }
        (WindowKey::Down, true) => {
            input_actions::move_tab_switcher_from_input(id, switcher_row(id));
        }
        (WindowKey::Control | WindowKey::Tab, true)
        | (
            WindowKey::Tab
            | WindowKey::Enter
            | WindowKey::Escape
            | WindowKey::F6
            | WindowKey::Left
            | WindowKey::Right
            | WindowKey::Up
            | WindowKey::Down,
            false,
        ) => return false,
    }
    true
}

fn switcher_row(id: ShellId) -> i32 {
    i32::try_from(input_actions::switcher_columns_for_input(id).max(1)).unwrap_or(i32::MAX)
}

fn glance_key(owner: &InputState, dismiss: bool) -> bool {
    if owner.composing.get()
        || owner.menu_loop.get()
        || owner.size_move.get()
        || owner.buttons_down()
        || !shows_glance_prompt(owner)
    {
        return false;
    }
    owner.sync_focus_surfaces();
    owner.focus.borrow().owner() != FocusOwner::Transient
        && input_actions::try_glance_prompt_key(owner.id, dismiss)
}

impl InputState {
    fn switcher_open(&self) -> bool {
        self.switcher_keys.get()
            || self.snapshot.try_borrow().is_ok_and(|slot| {
                slot.as_ref()
                    .and_then(|snapshot| snapshot.try_borrow().ok())
                    .is_some_and(|snapshot| snapshot.switcher_open)
            })
    }
}
