//! Windows message and focus hooks, key matching, and native input dispatch.
#![expect(unsafe_code, reason = "Win32 input integration on the host UI thread")]

use super::{Route, flyout_press, glance_prompt, route, route_move};
use crate::browser_abi::BrowserCallbacks;
use crate::input::{InputState, PendingMenuDismiss, SurfaceKind};
use kr_core::model::focus_ownership::FocusOwner;
use std::{cell::Cell, ffi::c_void, io, num::NonZeroIsize};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::Threading::GetCurrentThreadId,
        UI::{
            Controls::WM_MOUSELEAVE,
            Input::KeyboardAndMouse::{
                GetCapture, GetFocus, GetKeyState, GetKeyboardState, MAPVK_VK_TO_CHAR,
                MapVirtualKeyW, ToUnicode, VIRTUAL_KEY, VK_APPS, VK_BACK, VK_BROWSER_BACK,
                VK_BROWSER_FORWARD, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1,
                VK_F6, VK_F24, VK_HOME, VK_INSERT, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LWIN,
                VK_MENU, VK_NEXT, VK_PACKET, VK_PRIOR, VK_PROCESSKEY, VK_R, VK_RCONTROL, VK_RETURN,
                VK_RIGHT, VK_RMENU, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
            },
            WindowsAndMessaging::{
                CallNextHookEx, GA_ROOT, GW_OWNER, GetAncestor, GetMessageTime, GetWindow,
                HCBT_SETFOCUS, HHOOK, IsChild, IsWindowVisible, MSG, PM_REMOVE,
                RegisterWindowMessageW, SetWindowsHookExW, WH_CBT, WH_GETMESSAGE, WM_KEYDOWN,
                WM_KEYUP, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDBLCLK,
                WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL,
                WM_NCLBUTTONDOWN, WM_NCMBUTTONDOWN, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE,
                WM_NCPOINTERDOWN, WM_NCRBUTTONDOWN, WM_NCXBUTTONDOWN, WM_NULL,
                WM_POINTERCAPTURECHANGED, WM_POINTERDOWN, WM_POINTERHWHEEL, WM_POINTERUP,
                WM_POINTERWHEEL, WM_RBUTTONDBLCLK, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN,
                WM_SYSKEYUP, WM_XBUTTONDBLCLK, WM_XBUTTONDOWN, WM_XBUTTONUP, WindowFromPoint,
            },
        },
    },
    core::w,
};

/// `WM_IME_STARTCOMPOSITION` from `WinUser.h` (`shell_view.cpp:1230`).
pub(crate) const WM_IME_STARTCOMPOSITION: u32 = 0x010D;

/// `WM_IME_ENDCOMPOSITION` from `WinUser.h` (`shell_view.cpp:1320`).
pub(crate) const WM_IME_ENDCOMPOSITION: u32 = 0x010E;

pub(crate) struct HookPair {
    pub(crate) removed: Hook,
    pub(crate) focus: Hook,
    pub(crate) return_message: u32,
    pub(crate) hover_message: u32,
    pub(crate) menu_dismiss_message: u32,
    pub(crate) popup_focus_message: u32,
}

pub(crate) struct Hook(pub(crate) HHOOK);

impl HookPair {
    pub(crate) fn install() -> gpui::Result<Self> {
        // SAFETY: All three calls act on the calling UI sequence or register a static name.
        let thread = unsafe { GetCurrentThreadId() };
        // SAFETY: The module is resident, and this hook is scoped to its current thread.
        let removed =
            Hook(unsafe { SetWindowsHookExW(WH_GETMESSAGE, Some(removed_message), None, thread) }?);
        // SAFETY: The module is resident, and this hook is scoped to its current thread.
        let focus = Hook(unsafe { SetWindowsHookExW(WH_CBT, Some(focus_changed), None, thread) }?);
        // SAFETY: The message name is a static, terminated UTF-16 string.
        let return_message = unsafe { RegisterWindowMessageW(w!("Krypton.Embed.ReturnPageFocus")) };
        if return_message == 0 {
            return Err(io::Error::last_os_error().into());
        }
        // SAFETY: The message name is a static, terminated UTF-16 string.
        let hover_message = unsafe { RegisterWindowMessageW(w!("Krypton.Embed.HoverRefresh")) };
        if hover_message == 0 {
            return Err(io::Error::last_os_error().into());
        }
        let menu_dismiss_message = {
            // SAFETY: The message name is a static, terminated UTF-16 string.
            let msg = unsafe { RegisterWindowMessageW(w!("Krypton.Embed.DismissMenu")) };
            if msg == 0 {
                return Err(io::Error::last_os_error().into());
            }
            msg
        };
        let popup_focus_message = {
            // SAFETY: The message name is a static, terminated UTF-16 string.
            let msg = unsafe { RegisterWindowMessageW(w!("Krypton.Embed.FinishPopupFocus")) };
            if msg == 0 {
                return Err(io::Error::last_os_error().into());
            }
            msg
        };
        Ok(Self {
            removed,
            focus,
            return_message,
            hover_message,
            menu_dismiss_message,
            popup_focus_message,
        })
    }
}

pub(crate) struct ResetBool<'a>(pub(crate) &'a Cell<bool>);

enum InputEvent {
    Press,
    NcPress,
    Navigate,
    ImeStart,
    ImeEnd,
    Interaction,
    PointerMove,
    PointerRelease,
    PointerLeave,
    Wheel,
}

pub(crate) fn keystroke_matches_msg(keystroke: &gpui::Keystroke, msg: &MSG) -> bool {
    const FN_KEYS: [&str; 24] = [
        "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12", "f13", "f14",
        "f15", "f16", "f17", "f18", "f19", "f20", "f21", "f22", "f23", "f24",
    ];
    let Ok(vk_code) = u16::try_from(msg.wParam.0 & 0xFFFF) else {
        return false;
    };
    let vk = VIRTUAL_KEY(vk_code);
    let immutable = match vk {
        VK_SPACE => Some("space"),
        VK_BACK => Some("backspace"),
        VK_RETURN => Some("enter"),
        VK_TAB => Some("tab"),
        VK_UP => Some("up"),
        VK_DOWN => Some("down"),
        VK_RIGHT => Some("right"),
        VK_LEFT => Some("left"),
        VK_HOME => Some("home"),
        VK_END => Some("end"),
        VK_PRIOR => Some("pageup"),
        VK_NEXT => Some("pagedown"),
        VK_BROWSER_BACK => Some("back"),
        VK_BROWSER_FORWARD => Some("forward"),
        VK_ESCAPE => Some("escape"),
        VK_INSERT => Some("insert"),
        VK_DELETE => Some("delete"),
        VK_APPS => Some("menu"),
        _ if (VK_F1.0..=VK_F24.0).contains(&vk_code) => {
            FN_KEYS.get(usize::from(vk_code - VK_F1.0)).copied()
        }
        _ => None,
    };
    if let Some(expected) = immutable {
        return keystroke.key == expected;
    }

    // GPUI maps non-immutable VKs with `MapVirtualKeyW(MAPVK_VK_TO_CHAR)`
    // lowercased, or `ToUnicode` when Shift changes a digit/OEM character
    // (`gpui_platform_windows/src/keyboard.rs:148-172`).
    // SAFETY: Pure virtual-key translation query.
    let mapped = unsafe { MapVirtualKeyW(u32::from(vk_code), MAPVK_VK_TO_CHAR) } & 0xFFFF;
    if let Some(ch) = char::from_u32(mapped) {
        let mut buf = [0u8; 4];
        let unshifted = ch.to_ascii_lowercase().encode_utf8(&mut buf);
        if *keystroke.key == *unshifted {
            return true;
        }
    }

    let Ok(scan_code) = u32::try_from((msg.lParam.0 >> 16) & 0xFF) else {
        return false;
    };
    let mut keyboard_state = [0u8; 256];
    // SAFETY: `keyboard_state` is a writable 256-byte Win32 key state array.
    if unsafe { GetKeyboardState(&mut keyboard_state) }.is_ok()
        && keyboard_state
            .get(usize::from(VK_SHIFT.0))
            .is_some_and(|state| (state & 0x80) != 0)
    {
        for modifier in [
            VK_CONTROL,
            VK_LCONTROL,
            VK_RCONTROL,
            VK_MENU,
            VK_LMENU,
            VK_RMENU,
            VK_LWIN,
            VK_RWIN,
        ] {
            if let Some(slot) = keyboard_state.get_mut(usize::from(modifier.0)) {
                *slot = 0;
            }
        }
        let mut utf16 = [0u16; 8];
        // SAFETY: Valid VK, scan code, keyboard state, and writable UTF-16 buffer.
        let count = unsafe {
            ToUnicode(
                u32::from(vk_code),
                scan_code,
                Some(&keyboard_state),
                &mut utf16,
                0x4,
            )
        };
        if let Some(len) = usize::try_from(count)
            .ok()
            .filter(|n| *n > 0 && *n <= utf16.len())
            && let Some(slice) = utf16.get(..len)
            && let Ok(text) = String::from_utf16(slice)
            && keystroke.key == text
        {
            return true;
        }
    }
    false
}

pub(crate) fn dispatch_removed(message: &mut MSG) {
    let event = match message.message {
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN | WM_LBUTTONDBLCLK
        | WM_RBUTTONDBLCLK | WM_MBUTTONDBLCLK | WM_XBUTTONDBLCLK | WM_POINTERDOWN => {
            InputEvent::Press
        }
        WM_KEYDOWN | WM_SYSKEYDOWN
            if message.wParam.0 == usize::from(VK_TAB.0)
                || message.wParam.0 == usize::from(VK_F6.0) =>
        {
            InputEvent::Navigate
        }
        WM_IME_STARTCOMPOSITION => InputEvent::ImeStart,
        WM_IME_ENDCOMPOSITION => InputEvent::ImeEnd,
        WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN | WM_NCMBUTTONDOWN | WM_NCXBUTTONDOWN
        | WM_NCPOINTERDOWN => InputEvent::NcPress,
        WM_KEYDOWN | WM_SYSKEYDOWN => InputEvent::Interaction,
        WM_LBUTTONUP
        | WM_RBUTTONUP
        | WM_MBUTTONUP
        | WM_XBUTTONUP
        | WM_POINTERUP
        | WM_POINTERCAPTURECHANGED => InputEvent::PointerRelease,
        WM_MOUSEMOVE | WM_NCMOUSEMOVE => InputEvent::PointerMove,
        WM_MOUSELEAVE | WM_NCMOUSELEAVE => InputEvent::PointerLeave,
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL | WM_POINTERWHEEL | WM_POINTERHWHEEL => InputEvent::Wheel,
        _ => return,
    };
    let started = crate::stats::ui_stats_enabled().then(std::time::Instant::now);
    let routed = if matches!(event, InputEvent::PointerMove) {
        route_move(message.hwnd)
    } else {
        route(message.hwnd)
    };
    let Some(Route { owner, surface }) = routed else {
        return;
    };
    let _timing = started.map(|started| crate::stats::InputTiming {
        shell: owner.id,
        started,
        hover: false,
    });
    let is_key_down = matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN);
    if is_key_down {
        owner.record_key_down(*message);
        owner.library_press.set(false);
    }
    if matches!(event, InputEvent::Press | InputEvent::NcPress)
        && owner.has_visible_grabbing_popup()
        && flyout_press::dismiss(&owner, message, surface == Some(SurfaceKind::Chrome))
    {
        message.message = WM_NULL;
        return;
    }
    // A press anywhere but the search bar or a popup over it dismisses the
    // search bar before the press is dispatched, without consuming it
    // (`shell_view.cpp:1327-1336, 2637-2644`).
    if matches!(event, InputEvent::Press | InputEvent::NcPress)
        && surface != Some(SurfaceKind::GrabbingPopup)
        && owner.command_bar_open()
    {
        crate::shell::input_actions::dismiss_command_bar_from_input(owner.id);
    }
    // An extension's popup closes on any press on the chrome.
    if matches!(event, InputEvent::Press | InputEvent::NcPress) {
        let on_chrome = surface == Some(SurfaceKind::Chrome)
            || (matches!(event, InputEvent::NcPress) && message.hwnd == owner.frame);
        let popup = owner.extension_popup().filter(|_| on_chrome);
        owner.extension_popup_press.set(popup);
        if popup.is_some() {
            crate::shell::input_actions::dismiss_extension_popup_from_input(owner.id);
        }
    }
    // The Library closes the same way. Its own window routes as a chrome
    // surface, so the press is told apart by HWND (`shell_view.cpp:1400`).
    if matches!(event, InputEvent::Press | InputEvent::NcPress)
        && surface != Some(SurfaceKind::GrabbingPopup)
    {
        let dismisses = owner.library_shown()
            && crate::shell::input_actions::library_hwnd(owner.id) != Some(message.hwnd);
        owner.library_press.set(dismisses);
        if dismisses {
            crate::shell::input_actions::dismiss_library_from_input(owner.id);
        }
    }
    if matches!(event, InputEvent::Press | InputEvent::NcPress)
        && surface != Some(SurfaceKind::GrabbingPopup)
        && owner.switcher_keys.replace(false)
    {
        crate::shell::input_actions::dismiss_tab_switcher_from_input(owner.id);
    }

    if matches!(
        event,
        InputEvent::Press | InputEvent::NcPress | InputEvent::Wheel
    ) && surface != Some(SurfaceKind::GrabbingPopup)
        && let Some(serial) = owner.folder_menu_serial()
        && owner.has_visible_grabbing_popup()
    {
        crate::shell::input_actions::dismiss_folder_menu_from_input(owner.id, serial);
    }

    match (event, surface) {
        (InputEvent::Press, Some(SurfaceKind::Chrome)) => {
            owner.note_interaction();
            owner.pointer_down.set(true);
            if owner
                .chrome_text_hwnd
                .get()
                .is_some_and(|hwnd| hwnd != message.hwnd)
            {
                if let Some(rename) = owner.inline_rename_id() {
                    crate::shell::input_actions::cancel_inline_rename_from_chrome(owner.id, rename);
                }
                crate::shell::input_actions::leave_fields_from_input(&owner);
            }
            owner.pending_popup_focus.set(None);
            // SAFETY: Read-only focus query on this UI thread (`shell_view.cpp:2676-2679`).
            let current = unsafe { GetFocus() };
            // A press inside the focused field's own child HWND stays with the
            // field. Otherwise the next key is retargeted to the page.
            if current != message.hwnd || owner.focus.borrow().owner() != FocusOwner::Text {
                owner.focus.borrow_mut().enter(FocusOwner::PointerChrome);
            }
            if let Some(host) = owner.host_focus(current) {
                owner.page_target.set(Some(host));
            } else if owner.page_target.get().is_none() {
                owner.page_target.set(Some(owner.frame));
            }
            owner.queue_hover_refresh();
            if let Some(menu_id) = owner.open_menu_id() {
                owner.queue_menu_dismiss(PendingMenuDismiss {
                    id: menu_id,
                    scroll: None,
                });
            }
        }
        (InputEvent::Press, None) => {
            owner.note_interaction();
            if owner.text_input_active.get() {
                crate::shell::input_actions::cancel_inline_rename_from_input(owner.id);
            }
            // Also while a popup of one has the keyboard: closing it must not
            // take the keyboard back from the page.
            crate::shell::input_actions::leave_fields_from_input(&owner);
            // Only chrome presses hold reveals and focus returns open
            // (`shell_view.cpp:2183`). A page press's release can land on a
            // window this hook never routes, such as a page's own popup, and
            // would leave the compact top strip stuck open.
            if let Some(menu_id) = owner.open_menu_id() {
                owner.queue_menu_dismiss(PendingMenuDismiss {
                    id: menu_id,
                    scroll: None,
                });
            }
            // Page press ends any chrome pointer loan synchronously before dispatch
            // (`shell_view.cpp:2680-2689`).
            if message.hwnd == owner.frame
                // SAFETY: Frame/target child query on this UI thread.
                || unsafe { IsChild(owner.frame, message.hwnd) }.as_bool()
            {
                // SAFETY: Read-only focus query on this UI thread.
                let current = unsafe { GetFocus() };
                owner.focus.borrow_mut().enter(FocusOwner::Page);
                owner.pending.set(None);
                if let Some(page) = owner.host_focus(current) {
                    owner.page_target.set(Some(page));
                } else if !owner
                    .page_target
                    .get()
                    .is_some_and(|saved| owner.valid_host_target(saved))
                {
                    let fallback = owner.host_focus(message.hwnd).unwrap_or(owner.frame);
                    owner.page_target.set(Some(fallback));
                }
                // SAFETY: Read-only capture query on this UI thread.
                let captured = unsafe { GetCapture() };
                if !current.is_invalid()
                    && route(current).is_some_and(|r| r.owner.id == owner.id && r.surface.is_some())
                    && captured.is_invalid()
                    && let Some(target) = owner
                        .page_target
                        .get()
                        .filter(|target| owner.valid_host_target(*target))
                {
                    owner.set_focus_returning(target);
                }
            } else {
                owner.reset_focus();
            }
            owner.queue_hover_refresh();
        }
        (InputEvent::Press, Some(SurfaceKind::GlancePrompt | SurfaceKind::Notice)) => {
            owner.note_interaction();
            owner.queue_hover_refresh();
        }
        (InputEvent::Press, Some(SurfaceKind::GrabbingPopup)) => {
            owner.note_interaction();
            owner.pointer_down.set(true);
            owner.queue_hover_refresh();
        }
        (InputEvent::Navigate, surface) => {
            owner.note_interaction();
            if surface == Some(SurfaceKind::Chrome) {
                owner.sync_focus_surfaces();
                if owner.focus.borrow().owner() != FocusOwner::Transient {
                    {
                        owner.pending_popup_focus.set(None);
                        owner.note_keyboard_in_chrome();
                    }
                    owner.page_target.set(None);
                    owner.focus.borrow_mut().enter(FocusOwner::KeyboardChrome);
                }
            }
        }
        (InputEvent::ImeStart, _) => {
            owner.note_interaction();
            owner.composing.set(true);
        }
        (InputEvent::ImeEnd, _) => {
            owner.composing.set(false);
            owner.queue_focus_return();
        }
        (InputEvent::Interaction, surface) => {
            owner.note_interaction();
            // Non-navigation keys over chrome must not strand page typing while a
            // pointer loan holds focus (`shell_view.cpp:1348-1367`).
            if is_key_down
                && surface == Some(SurfaceKind::Chrome)
                && !owner.composing.get()
                && owner.focus.borrow().owner() == FocusOwner::PointerChrome
                && owner.page_target.get().is_some()
                // SAFETY: Read-only focus query on this UI thread.
                && route(unsafe { GetFocus() }).is_some_and(|r| {
                    r.owner.id == owner.id && r.surface == Some(SurfaceKind::Chrome)
                })
            {
                owner.try_return_focus_keyboard();
                // SAFETY: Read-only focus query on this UI thread.
                let after = unsafe { GetFocus() };
                if let Some(host) = owner.host_focus(after) {
                    // Retarget the queued key so the page receives it directly with
                    // its original timestamp and modifiers (`native_input.cpp:392-396`).
                    message.hwnd = host;
                    owner.record_key_down(*message);
                } else {
                    owner.queue_focus_return();
                }
            }
        }
        (InputEvent::PointerMove, surface) => {
            owner.queue_focus_return();
            // Only the page's client area is left alone. A move over the chrome
            // or the frame may start or end something there.
            let page = surface.is_none() && message.message == WM_MOUSEMOVE;
            if !page {
                owner.pointer_rest.set(None);
            }
            if !owner
                .pointer_rest
                .get()
                .is_some_and(|rest| rest.covers(message.pt))
            {
                owner.queue_hover_refresh();
            }
        }
        (InputEvent::PointerRelease, _) => {
            owner.pointer_down.set(false);
            owner.queue_focus_return();
            owner.queue_hover_refresh();
        }
        (InputEvent::PointerLeave, _) => {
            owner.queue_hover_refresh();
        }
        (InputEvent::NcPress, _) => {
            owner.note_interaction();
            if surface != Some(SurfaceKind::GrabbingPopup)
                && let Some(menu_id) = owner.open_menu_id()
            {
                owner.queue_menu_dismiss(PendingMenuDismiss {
                    id: menu_id,
                    scroll: None,
                });
            }
        }
        (InputEvent::Wheel, _) => {
            let over_popup = point_over_grabbing_popup(message.pt);
            if !over_popup && owner.command_bar_open() {
                crate::shell::input_actions::dismiss_address_edit_menu_from_input(owner.id);
            }
            if let Some(menu_id) = owner.scroll_dismissible_menu_id()
                && !owner.composing.get()
                && !owner.pointer_down.get()
                && !owner.size_move.get()
                && !owner.menu_loop.get()
                && !over_popup
            {
                owner.queue_menu_dismiss(PendingMenuDismiss {
                    id: menu_id,
                    scroll: Some((
                        owner.interaction.get(),
                        owner.focus.borrow().generation(),
                        message.pt,
                    )),
                });
            }
        }
    }
}

pub(crate) fn point_over_grabbing_popup(screen: POINT) -> bool {
    // SAFETY: `screen` holds screen coordinates from a pointer/wheel message.
    let under = unsafe { WindowFromPoint(screen) };
    route(under).is_some_and(|r| r.surface == Some(SurfaceKind::GrabbingPopup))
}

pub(crate) fn try_handle_switcher_key(message: &MSG) -> bool {
    let key_down = matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN);
    let key_up = matches!(message.message, WM_KEYUP | WM_SYSKEYUP);
    if !key_down && !key_up {
        return false;
    }
    let Some(Route { owner, .. }) = route(message.hwnd) else {
        return false;
    };
    let snap_open = owner
        .snapshot
        .borrow()
        .as_ref()
        .is_some_and(|snap| snap.borrow().switcher_open);
    let switcher_open = owner.switcher_keys.get() || snap_open;
    let Ok(vk_code) = u16::try_from(message.wParam.0 & 0xFFFF) else {
        return false;
    };
    let vk = VIRTUAL_KEY(vk_code);
    // SAFETY: Read-only Win32 key-state and capture queries on the UI thread.
    let ctrl_down = unsafe { GetKeyState(i32::from(VK_CONTROL.0)) } < 0;
    // SAFETY: Read-only Win32 key-state query on the UI thread.
    let alt_down = unsafe { GetKeyState(i32::from(VK_MENU.0)) } < 0;
    // SAFETY: Read-only Win32 key-state query on the UI thread.
    let shift_down = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } < 0;
    // SAFETY: Read-only Win32 capture query on the UI thread.
    let captured = !unsafe { GetCapture() }.is_invalid();

    if key_down
        && vk == VK_TAB
        && ctrl_down
        && !alt_down
        && !owner.composing.get()
        && !captured
        && (switcher_open || owner.can_open_switcher())
    {
        let delta = if shift_down { -1 } else { 1 };
        owner.switcher_keys.set(true);
        let id = owner.id;
        drop(owner);
        crate::shell::input_actions::move_tab_switcher_from_input(id, delta);
        return true;
    }
    if !switcher_open {
        return false;
    }
    if (key_up && matches!(vk, VK_CONTROL | VK_LCONTROL | VK_RCONTROL) && !ctrl_down)
        || (key_down && vk == VK_RETURN)
    {
        owner.switcher_keys.set(false);
        owner.queue_focus_return();
        let id = owner.id;
        drop(owner);
        crate::shell::input_actions::accept_tab_switcher_from_input(id);
        return true;
    }
    if key_down && matches!(vk, VK_ESCAPE | VK_F6) {
        owner.switcher_keys.set(false);
        owner.queue_focus_return();
        let id = owner.id;
        drop(owner);
        crate::shell::input_actions::dismiss_tab_switcher_from_input(id);
        return true;
    }
    if key_down && matches!(vk, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) {
        let id = owner.id;
        drop(owner);
        let columns =
            i32::try_from(crate::shell::input_actions::switcher_columns_for_input(id).max(1))
                .unwrap_or(i32::MAX);
        let delta = match vk {
            VK_LEFT => -1,
            VK_RIGHT => 1,
            VK_UP => -columns,
            _ => columns,
        };
        crate::shell::input_actions::move_tab_switcher_from_input(id, delta);
        return true;
    }
    false
}

fn try_plugin_recovery(message: &MSG) -> bool {
    if !matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN)
        || message.wParam.0 != usize::from(VK_R.0)
    {
        return false;
    }
    // SAFETY: These are read-only modifier queries on the host input thread.
    let held = |key: VIRTUAL_KEY| unsafe { GetKeyState(i32::from(key.0)) } < 0;
    if !held(VK_CONTROL) || !held(VK_MENU) || !held(VK_SHIFT) || held(VK_LWIN) || held(VK_RWIN) {
        return false;
    }
    let Some(Route { owner, .. }) = route(message.hwnd) else {
        return false;
    };
    if message.lParam.0 & (1 << 30) == 0 {
        crate::shell::input_actions::recover_plugins_from_input(owner.id);
    }
    true
}

pub(crate) unsafe extern "system" fn removed_message(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code >= 0 && wparam.0 == PM_REMOVE.0 as usize && lparam.0 != 0 {
        // SAFETY: WH_GETMESSAGE passes a writable LPMSG for this nonnegative notification.
        let message = unsafe { &mut *(lparam.0 as *mut MSG) };
        if try_plugin_recovery(message)
            || try_handle_switcher_key(message)
            || glance_prompt::try_handle_key(message)
        {
            message.message = WM_NULL;
            // SAFETY: Forward the consumed native shortcut as WM_NULL.
            return unsafe { CallNextHookEx(None, code, wparam, lparam) };
        }
        if message.message == WM_KEYDOWN
            && message.wParam.0 == usize::from(VK_ESCAPE.0)
            && let Some(Route { owner, .. }) = route(message.hwnd)
            && owner.text_input_active.get()
            && !owner.composing.get()
            && !owner.has_grabbing_popup()
            && crate::shell::input_actions::try_cancel_inline_rename_key(owner.id)
        {
            message.message = WM_NULL;
            // SAFETY: Forward the consumed rename key as WM_NULL.
            return unsafe { CallNextHookEx(None, code, wparam, lparam) };
        }
        dispatch_removed(message);
        if matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN)
            && let Some(Route {
                owner,
                surface: Some(_),
            }) = route(message.hwnd)
            && !owner.composing.get()
            && !owner.menu_loop.get()
            && !owner.size_move.get()
            && let Some(hwnd) = NonZeroIsize::new(message.hwnd.0 as isize)
            && let Some(app) = crate::platform::runtime::attached_app()
            && app.try_update(|_| ()).is_some()
        {
            let msg = message.message;
            let wp = message.wParam.0;
            let lp = message.lParam.0;
            let shell_id = owner.id;
            drop(owner);
            if app.pre_translate_win32_message(hwnd, msg, wp, lp) {
                message.message = WM_NULL;
                crate::shell::flush_reentrant_tasks(shell_id);
            }
        }
    }
    // SAFETY: The notification is forwarded to the next hook.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

pub(crate) fn is_popup_focus_return(
    target: HWND,
    previous: HWND,
    from: Option<&Route>,
    to: Option<&Route>,
) -> bool {
    let (Some(from), Some(to)) = (from, to) else {
        return false;
    };
    if from.owner.id != to.owner.id || target.is_invalid() || previous.is_invalid() {
        return false;
    }
    // SAFETY: Ancestor and owner queries read Win32 root relationships on this thread.
    let previous_root = unsafe { GetAncestor(previous, GA_ROOT) };
    // SAFETY: As above.
    let target_root = unsafe { GetAncestor(target, GA_ROOT) };
    // SAFETY: Querying the top-level owner window of `previous_root`.
    let has_owner =
        unsafe { GetWindow(previous_root, GW_OWNER) }.is_ok_and(|owner| !owner.is_invalid());
    if !previous_root.is_invalid()
        && previous_root != target_root
        && has_owner
        && from.surface == Some(SurfaceKind::GrabbingPopup)
        && to.surface == Some(SurfaceKind::Chrome)
        && to.owner.space_creation_active()
    {
        return true;
    }
    // A hiding popup surface restoring focus to host or chrome keeps `interaction`
    // (`IsPopupFocusReturn`, `shell_view.cpp:1625-1627`).
    // SAFETY: Visibility query checks whether the closing popup is already hidden.
    let popup_hidden = !unsafe { IsWindowVisible(previous_root) }.as_bool();
    from.surface == Some(SurfaceKind::GrabbingPopup)
        && popup_hidden
        && matches!(to.surface, None | Some(SurfaceKind::Chrome))
}

pub(crate) unsafe extern "system" fn focus_changed(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Pass the original notification along and observe only a permitted change.
    let result = unsafe { CallNextHookEx(None, code, wparam, lparam) };
    if u32::try_from(code) == Ok(HCBT_SETFOCUS) && result.0 == 0 {
        let target = HWND(wparam.0 as *mut c_void);
        let previous = HWND(lparam.0 as *mut c_void);
        let from = route(previous);
        let to = route(target);
        let popup_return = is_popup_focus_return(target, previous, from.as_ref(), to.as_ref());
        if let Some(to) = &to {
            let own_focus_return = to.owner.returning_focus.get() && to.surface.is_none();
            if !own_focus_return && !popup_return {
                to.owner.note_interaction();
            }
        }
        if let Some(from) = &from {
            if to.as_ref().is_none_or(|to| to.owner.id != from.owner.id) {
                from.owner.note_interaction();
            }
            if from.surface.is_some()
                && to
                    .as_ref()
                    .is_none_or(|to| to.owner.id != from.owner.id || to.surface.is_none())
            {
                from.owner.note_keyboard_left_chrome();
            }
            match to {
                Some(to) if from.owner.id == to.owner.id => {
                    if from.surface.is_none()
                        && (to.surface == Some(SurfaceKind::GrabbingPopup)
                            || (to.surface == Some(SurfaceKind::Chrome)
                                && to.owner.focus.borrow().owner() == FocusOwner::PointerChrome))
                    {
                        to.owner.page_target.set(Some(previous));
                    } else if to.surface.is_none() {
                        from.owner.reset_focus();
                    }
                }
                Some(_) | None => from.owner.reset_focus(),
            }
        }
    }
    result
}

impl InputState {
    pub(crate) fn record_key_down(&self, message: MSG) {
        self.last_key.set(Some(message));
        self.key_forwarded.set(false);
    }

    /// Forwards an unhandled chrome keydown message to the browser at most once
    /// (`NativeInput::ForwardUnhandledKey`, `native_input.cpp:406-427`).
    pub(crate) fn forward_unhandled_key(
        &self,
        keystroke: &gpui::Keystroke,
        host: &BrowserCallbacks,
    ) -> bool {
        if !self.presented.get()
            || self.composing.get()
            || self.key_forwarded.get()
            || self.forwarding_key.get()
            || !host.can_unhandled_key()
        {
            return false;
        }
        let Some(msg) = self.last_key.get() else {
            return false;
        };
        if !route(msg.hwnd)
            .is_some_and(|route| route.owner.id == self.id && route.surface.is_some())
        {
            return false;
        }
        let Ok(vk_code) = u16::try_from(msg.wParam.0 & 0xFFFF) else {
            return false;
        };
        let vk = VIRTUAL_KEY(vk_code);
        if vk == VK_PROCESSKEY || vk == VK_PACKET {
            return false;
        }
        // SAFETY: Querying the last dispatched message timestamp has no preconditions.
        let message_time = u32::from_ne_bytes(unsafe { GetMessageTime() }.to_ne_bytes());
        if msg.time != message_time || !keystroke_matches_msg(keystroke, &msg) {
            return false;
        }
        self.key_forwarded.set(true);
        self.forwarding_key.set(true);
        let _reset = ResetBool(&self.forwarding_key);
        host.unhandled_key((&raw const msg).cast())
    }
}
