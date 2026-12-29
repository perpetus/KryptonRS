//! Windows frame hit testing, activation, and subclass dispatch.
#![expect(unsafe_code, reason = "Win32 input integration on the host UI thread")]

use super::hooks::point_over_grabbing_popup;
use super::wake::{DRAIN_WAKE_TIMER_ID, clear_drain_timer, clear_drain_wake};
use super::{DRAIN_TIMER_FRAME, FRAME_SUBCLASS, ROUTER, remove_idle_hooks};
use crate::input::{InputState, SurfaceKind};
use crate::platform::native_titlebar::is_sdk_caption_window;
use kr_core::core::geometry::Point;
use kr_core::core::geometry::Rect;
use kr_core::layout::frame_hit_test::FrameGeometry;
use kr_core::layout::frame_hit_test::FrameHit;
use std::{ffi::c_void, ptr};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{
        Dwm::{DWMWA_VISIBLE_FRAME_BORDER_THICKNESS, DwmDefWindowProc, DwmGetWindowAttribute},
        Gdi::ClientToScreen,
    },
    UI::{
        Controls::WM_MOUSELEAVE,
        HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
        Input::KeyboardAndMouse::GetFocus,
        Shell::{DefSubclassProc, RemoveWindowSubclass},
        WindowsAndMessaging::{
            DefWindowProcW, GW_OWNER, GWL_STYLE, GetClientRect, GetWindow, GetWindowLongW,
            HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTCLOSE, HTHELP, HTLEFT,
            HTMAXBUTTON, HTMINBUTTON, HTRIGHT, HTSYSMENU, HTTOP, HTTOPLEFT, HTTOPRIGHT, IsZoomed,
            SM_CXPADDEDBORDER, SM_CXSIZEFRAME, SM_CYSIZEFRAME, SWP_SHOWWINDOW,
            USER_DEFAULT_SCREEN_DPI, WINDOW_STYLE, WINDOWPOS, WM_ACTIVATE, WM_ACTIVATEAPP,
            WM_CANCELMODE, WM_CAPTURECHANGED, WM_CREATE, WM_DPICHANGED, WM_ENTERMENULOOP,
            WM_ENTERSIZEMOVE, WM_EXITMENULOOP, WM_EXITSIZEMOVE, WM_NCDESTROY, WM_NCHITTEST,
            WM_NCLBUTTONDBLCLK, WM_NCMOUSELEAVE, WM_PARENTNOTIFY, WM_SETTINGCHANGE, WM_SHOWWINDOW,
            WM_STYLECHANGED, WM_THEMECHANGED, WM_TIMER, WM_WINDOWPOSCHANGED, WS_THICKFRAME,
        },
    },
};

/// Cached frame geometry for hit testing (`NativeFrame::RefreshMetrics`,
/// `native_frame.cpp:152-178`). Refreshed on attach and on frame changes,
/// never per hit test.
#[derive(Clone, Copy, Default)]
pub(crate) struct FrameMetrics {
    pub(crate) origin: POINT,
    pub(crate) scale: f32,
    pub(crate) geometry: FrameGeometry,
    /// The border the system draws around the window, in DIPs.
    pub(crate) border: f32,
}

impl FrameMetrics {
    fn read(frame: HWND) -> Self {
        // SAFETY: The frame is registered on this UI thread; a gone HWND yields 0.
        let dpi = unsafe { GetDpiForWindow(frame) };
        let scale = if dpi == 0 {
            1.0
        } else {
            dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32
        };
        let mut client = RECT::default();
        // SAFETY: The rect slot is writable; failure leaves an empty client.
        let _client = unsafe { GetClientRect(frame, &raw mut client) };
        let mut origin = POINT::default();
        // SAFETY: The point slot is writable; failure leaves the screen origin.
        let _origin = unsafe { ClientToScreen(frame, &raw mut origin) };
        // SAFETY: System metric queries have no preconditions.
        let padding = unsafe { GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) };
        // SAFETY: As above.
        let size_x = unsafe { GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) };
        // SAFETY: As above.
        let size_y = unsafe { GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) };
        // SAFETY: Reading the style of a live window has no preconditions.
        let style = unsafe { GetWindowLongW(frame, GWL_STYLE) };
        let style = WINDOW_STYLE(u32::from_ne_bytes(style.to_ne_bytes()));
        // SAFETY: As above.
        let zoomed = unsafe { IsZoomed(frame) }.as_bool();
        let mut border = 0u32;
        // SAFETY: The slot is a writable `u32`, as the attribute asks. Failure
        // leaves zero, which counts as one pixel.
        let _border = unsafe {
            DwmGetWindowAttribute(
                frame,
                DWMWA_VISIBLE_FRAME_BORDER_THICKNESS,
                (&raw mut border).cast(),
                4,
            )
        };
        Self {
            origin,
            scale,
            geometry: FrameGeometry {
                client: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: client.right as f32 / scale,
                    height: client.bottom as f32 / scale,
                },
                resize_x: (size_x + padding) as f32 / scale,
                resize_y: (size_y + padding) as f32 / scale,
                resizable: style.contains(WS_THICKFRAME) && !zoomed,
                fullscreen: false,
            },
            border: border.max(1) as f32 / scale,
        }
    }

    /// Converts a screen point from `WM_NCHITTEST` into client DIPs.
    fn client_point(&self, lparam: LPARAM) -> Point {
        let [x0, x1, y0, y1, ..] = lparam.0.to_le_bytes();
        let x = i32::from(i16::from_le_bytes([x0, x1]));
        let y = i32::from(i16::from_le_bytes([y0, y1]));
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        Point {
            x: (x - self.origin.x) as f32 / scale,
            y: (y - self.origin.y) as f32 / scale,
        }
    }
}

pub(crate) fn refresh_frame_metrics(frame: HWND) {
    let metrics = FrameMetrics::read(frame);
    ROUTER.with(|router| {
        if let Ok(mut router) = router.try_borrow_mut()
            && let Some(entry) = router.frames.get_mut(&frame.into())
        {
            entry.metrics = metrics;
        }
    });
}

/// Classifies a frame point for the presented shell, or `None` while its
/// state is busy or unpublished (`NativeFrame::HitTest`).
pub(crate) fn frame_hit(owner: &InputState, lparam: LPARAM) -> Option<FrameHit> {
    let snapshot = owner.snapshot.try_borrow().ok()?.clone()?;
    let metrics = ROUTER.with(|router| {
        router
            .try_borrow()
            .ok()?
            .frames
            .get(&owner.frame.into())
            .map(|frame| frame.metrics)
    })?;
    let snapshot = snapshot.try_borrow().ok()?;
    let point = metrics.client_point(lparam);
    Some(snapshot.hit_test_frame(point, &metrics.geometry, metrics.border))
}

/// Whether the point is in the Library's window but beside its panel.
pub(crate) fn beside_library(owner: &InputState, hwnd: HWND, lparam: LPARAM) -> bool {
    if crate::shell::input_actions::library_hwnd(owner.id) != Some(hwnd) {
        return false;
    }
    let point = ROUTER.with(|router| {
        let router = router.try_borrow().ok()?;
        let frame = router.frames.get(&owner.frame.into())?;
        Some(frame.metrics.client_point(lparam))
    });
    let snapshot = owner
        .snapshot
        .try_borrow()
        .ok()
        .and_then(|slot| slot.clone());
    let Some((point, snapshot)) = point.zip(snapshot) else {
        return false;
    };
    snapshot
        .try_borrow()
        .is_ok_and(|snapshot| snapshot.beside_library(point))
}

pub(crate) fn shell_fullscreen(owner: &InputState) -> bool {
    let Ok(slot) = owner.snapshot.try_borrow() else {
        return false;
    };
    slot.as_ref()
        .and_then(|snapshot| snapshot.try_borrow().ok())
        .is_some_and(|snapshot| snapshot.fullscreen())
}

pub(crate) fn native_hit(hit: FrameHit) -> LRESULT {
    let code = match hit {
        FrameHit::Client => HTCLIENT,
        FrameHit::Caption => HTCAPTION,
        FrameHit::Left => HTLEFT,
        FrameHit::Right => HTRIGHT,
        FrameHit::Top => HTTOP,
        FrameHit::Bottom => HTBOTTOM,
        FrameHit::TopLeft => HTTOPLEFT,
        FrameHit::TopRight => HTTOPRIGHT,
        FrameHit::BottomLeft => HTBOTTOMLEFT,
        FrameHit::BottomRight => HTBOTTOMRIGHT,
    };
    LRESULT(isize::try_from(code).unwrap_or_default())
}

pub(crate) fn frame_over_caption_buttons(frame: HWND, lparam: LPARAM) -> bool {
    ROUTER
        .try_with(|router| {
            let Ok(router) = router.try_borrow() else {
                return false;
            };
            let Some(entry) = router.frames.get(&frame.into()) else {
                return false;
            };
            let point = entry.metrics.client_point(lparam);
            entry.caption_buttons[0].contains(point) || entry.caption_buttons[1].contains(point)
        })
        .unwrap_or(false)
}

pub(crate) fn set_frame_caption_buttons(frame: HWND, bands: [Rect; 2]) {
    let _updated = ROUTER.try_with(|router| {
        if let Ok(mut router) = router.try_borrow_mut()
            && let Some(entry) = router.frames.get_mut(&frame.into())
        {
            entry.caption_buttons = bands;
        }
    });
}

/// `client` less the edges that resize the window. A `joined` toolbar keeps
/// only the border the system draws free at the top.
pub(crate) fn frame_inside_resize_border(frame: HWND, client: Rect, joined: bool) -> Rect {
    let FrameMetrics {
        geometry, border, ..
    } = ROUTER
        .try_with(|router| {
            router
                .try_borrow()
                .ok()
                .and_then(|r| r.frames.get(&frame.into()).map(|f| f.metrics))
        })
        .ok()
        .flatten()
        .unwrap_or_default();
    if geometry.resizable {
        let top = if joined {
            geometry.resize_y.min(border)
        } else {
            geometry.resize_y
        };
        client.inset_edges(geometry.resize_x, top, geometry.resize_x, geometry.resize_y)
    } else {
        client
    }
}

/// Keeps DWM's caption button targets, including `HTMAXBUTTON` for Snap
/// Layouts (`NativeFrame::CaptionButtonHit`, `native_frame.cpp:243-252`).
pub(crate) fn caption_button_hit(frame: HWND, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    let mut result = LRESULT(0);
    // SAFETY: The frame is a live DWM-composed window on this UI thread and
    // the result slot is writable.
    let handled =
        unsafe { DwmDefWindowProc(frame, WM_NCHITTEST, wparam, lparam, &raw mut result) }.as_bool();
    (handled
        && [HTMINBUTTON, HTMAXBUTTON, HTCLOSE, HTSYSMENU, HTHELP]
            .into_iter()
            .any(|code| isize::try_from(code) == Ok(result.0)))
    .then_some(result)
}

/// Whether a frame message is one of the presentation changes after which
/// KryptonUI restacks its chrome (`native_frame.cpp:360-366`).
pub(crate) fn frame_presentation_changed(message: u32, lparam: LPARAM) -> bool {
    match message {
        WM_STYLECHANGED => true,
        WM_WINDOWPOSCHANGED => {
            let pos = lparam.0 as *const WINDOWPOS;
            // SAFETY: `WM_WINDOWPOSCHANGED` carries a valid `WINDOWPOS` for this call.
            !pos.is_null() && unsafe { (*pos).flags }.contains(SWP_SHOWWINDOW)
        }
        _ => false,
    }
}

pub(crate) unsafe extern "system" fn frame_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    let (owner, return_message, hover_message) = ROUTER.with_borrow(|router| {
        (
            router
                .frames
                .get(&hwnd.into())
                .and_then(|frame| frame.presented.upgrade()),
            router.hooks.as_ref().map(|hooks| hooks.return_message),
            router.hooks.as_ref().map(|hooks| hooks.hover_message),
        )
    });
    let (menu_dismiss_message, popup_focus_message) = ROUTER.with_borrow(|router| {
        (
            router
                .hooks
                .as_ref()
                .map(|hooks| hooks.menu_dismiss_message),
            router.hooks.as_ref().map(|hooks| hooks.popup_focus_message),
        )
    });
    if return_message == Some(message) {
        if wparam.0 != 0
            && let Some(owner) = owner.filter(|owner| owner.id.value() == wparam.0)
        {
            owner.finish_focus_return();
            if let Some(app) = crate::platform::runtime::attached_app() {
                crate::reentrancy::flush_if_pending(&app);
            }
        } else if let Some(app) = crate::platform::runtime::attached_app() {
            crate::reentrancy::flush_from_wake(&app, hwnd);
        } else {
            clear_drain_wake();
        }
        return LRESULT(0);
    }
    if message == WM_TIMER && wparam.0 == DRAIN_WAKE_TIMER_ID {
        // Kill immediately so the timer stays strictly one-shot before
        // `flush_from_wake` runs queued tasks or re-arms another bounded retry.
        clear_drain_timer(hwnd);
        if let Some(app) = crate::platform::runtime::attached_app() {
            crate::reentrancy::flush_from_wake(&app, hwnd);
        } else {
            clear_drain_wake();
        }
        return LRESULT(0);
    }
    if hover_message == Some(message) {
        if let Some(owner) = owner.filter(|owner| owner.id.value() == wparam.0) {
            owner.hover_refresh_queued.set(false);
            crate::shell::chrome::open_surfaces_if_missed(owner.id);
            crate::shell::chrome::trigger_hover_refresh(owner.id);
        }
        return LRESULT(0);
    }
    if popup_focus_message == Some(message) {
        if let Some(owner) = owner.filter(|owner| owner.id.value() == wparam.0) {
            owner.popup_focus_queued.set(false);
            owner.finish_popup_text_focus();
        }
        return LRESULT(0);
    }
    if menu_dismiss_message == Some(message) {
        if let Some(owner) = owner.filter(|owner| owner.id.value() == wparam.0) {
            owner.menu_dismiss_queued.set(false);
            if let Some(pending) = owner.pending_menu_dismiss.take()
                && owner.presented.get()
                && owner.open_menu_id() == Some(pending.id)
            {
                let eligible = pending
                    .scroll
                    .is_none_or(|(interaction, focus_gen, screen)| {
                        interaction == owner.interaction.get()
                            && focus_gen == owner.focus.borrow().generation()
                            && owner.can_handle_deferred_menu_input()
                            && !point_over_grabbing_popup(screen)
                    });
                if eligible {
                    crate::shell::input_actions::dismiss_menu_from_input(owner.id, pending.id);
                }
            }
        }
        return LRESULT(0);
    }
    match message {
        // `native_frame.cpp:315-325`.
        WM_NCHITTEST => {
            if let Some(owner) = &owner {
                if !shell_fullscreen(owner) {
                    if let Some(hit) = caption_button_hit(hwnd, wparam, lparam) {
                        return hit;
                    }
                    if frame_over_caption_buttons(hwnd, lparam) {
                        // SAFETY: Native caption buttons belong to Windows / WinAppSDK non-client handling.
                        return unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
                    }
                }
                if let Some(hit) = frame_hit(owner, lparam)
                    && hit != FrameHit::Client
                {
                    return native_hit(hit);
                }
            }
        }
        // A blank title area keeps the native maximize/restore default
        // (`native_frame.cpp:326-332`).
        WM_NCLBUTTONDBLCLK => {
            if usize::try_from(HTCAPTION) == Ok(wparam.0)
                && let Some(owner) = &owner
                && !frame_over_caption_buttons(hwnd, lparam)
                && frame_hit(owner, lparam) == Some(FrameHit::Caption)
            {
                // SAFETY: Default handling of this frame's own message on its thread.
                return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
            }
        }
        // `native_frame.cpp:341-350`.
        WM_WINDOWPOSCHANGED | WM_DPICHANGED | WM_STYLECHANGED | WM_SETTINGCHANGE
        | WM_THEMECHANGED => {
            refresh_frame_metrics(hwnd);
            if let Some(owner) = &owner {
                owner.pointer_rest.set(None);
                crate::shell::chrome::refresh_titlebar_from_frame(owner.id);
                if message == WM_WINDOWPOSCHANGED {
                    super::popup_follow::frame_moved(owner);
                }
                if frame_presentation_changed(message, lparam) {
                    if message == WM_WINDOWPOSCHANGED {
                        crate::shell::chrome::open_surfaces_with_frame(owner.id);
                    } else {
                        // The visible bit can be set without any other message.
                        // The refresh opens what that left out, after this call.
                        owner.queue_hover_refresh();
                    }
                    crate::shell::chrome::restack_surfaces(owner.id, true);
                }
            }
        }
        // Showing the frame can bring new page or caption children above the
        // chrome (`native_frame.cpp:360-366`), and a new page child window
        // starts at the top of the sibling order.
        WM_SHOWWINDOW if wparam.0 != 0 => {
            if let Some(owner) = &owner {
                crate::shell::chrome::open_surfaces_with_frame(owner.id);
                crate::shell::chrome::restack_surfaces(owner.id, true);
            }
        }
        WM_PARENTNOTIFY if wparam.0 & 0xFFFF == WM_CREATE as usize => {
            if let Some(owner) = &owner {
                // `lparam` holds the handle of the window just created.
                let child = HWND(ptr::with_exposed_provenance_mut(lparam.0.cast_unsigned()));
                let caption = is_sdk_caption_window(child);
                crate::shell::chrome::restack_surfaces(owner.id, caption);
            }
        }
        _ => {}
    }
    if let Some(owner) = owner {
        owner.observe_window_activation(message, wparam, lparam);
        match message {
            WM_ACTIVATEAPP => {
                owner.note_interaction();
                let active = wparam.0 != 0;
                owner.active.set(active);
                owner.focus.borrow_mut().set_active(active);
                if active {
                    // Win32 may restore focus to a chrome surface after Alt+Tab
                    // (`shell_view.cpp:2130-2131`).
                    // SAFETY: Read-only focus query on this UI thread.
                    if !unsafe { GetFocus() }.is_invalid() {
                        owner.queue_focus_return();
                    }
                } else {
                    owner.pointer_down.set(false);
                    // A move loop that never reported its exit can't hold the
                    // reveals past deactivation (`shell_view.cpp:2137`).
                    owner.sdk_move_size.set(false);
                    owner.composing.set(false);
                    owner.last_key.set(None);
                    owner.key_forwarded.set(false);
                    owner.reset_focus();
                    if owner.switcher_keys.replace(false) {
                        crate::shell::input_actions::dismiss_tab_switcher_from_input(owner.id);
                    }
                    if let Some(menu_id) = owner.open_menu_id() {
                        crate::shell::input_actions::dismiss_menu_from_input(owner.id, menu_id);
                    }
                }
                owner.queue_hover_refresh();
            }
            WM_ENTERSIZEMOVE | WM_ENTERMENULOOP | WM_EXITSIZEMOVE | WM_EXITMENULOOP => {
                let was_in_loop = owner.size_move.get() || owner.menu_loop.get();
                match message {
                    WM_ENTERSIZEMOVE => owner.size_move.set(true),
                    WM_ENTERMENULOOP => owner.menu_loop.set(true),
                    WM_EXITSIZEMOVE => owner.size_move.set(false),
                    _ => owner.menu_loop.set(false),
                }
                // `NativeFrame::ObserveFrameLoop` (`native_frame.cpp:255-261`,
                // `shell_view.cpp:354-360`).
                if (owner.size_move.get() || owner.menu_loop.get()) != was_in_loop {
                    crate::shell::chrome::on_frame_loop_changed(owner.id);
                    owner.queue_hover_refresh();
                }
                if matches!(message, WM_EXITSIZEMOVE | WM_EXITMENULOOP) {
                    owner.queue_focus_return();
                    owner.queue_hover_refresh();
                }
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                owner.pointer_down.set(false);
                owner.queue_focus_return();
                owner.queue_hover_refresh();
            }
            WM_MOUSELEAVE | WM_NCMOUSELEAVE => owner.queue_hover_refresh(),
            _ => {}
        }
    }
    if message == WM_NCDESTROY {
        if DRAIN_TIMER_FRAME
            .try_with(|cell| cell.get() == Some(hwnd))
            .unwrap_or(false)
        {
            clear_drain_wake();
        }
        ROUTER.with_borrow_mut(|router| router.frames.remove(&hwnd.into()));
        // SAFETY: This callback is being removed from its own frame on the owning thread.
        let _removed = unsafe { RemoveWindowSubclass(hwnd, Some(frame_proc), FRAME_SUBCLASS) };
        remove_idle_hooks();
    }
    // SAFETY: Preserve default frame behavior and the native caption and resize handling.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

impl InputState {
    /// An HWND must belong to this shell all the way back to the browser frame.
    /// In particular, a popup owned by a separate tool window does not qualify.
    pub(crate) fn owns_activation_target(&self, mut hwnd: HWND) -> bool {
        while hwnd != self.frame {
            let registered = ROUTER.with_borrow(|router| {
                router
                    .surfaces
                    .get(crate::platform::window_key(hwnd))
                    .is_some_and(|surface| {
                        surface.kind == SurfaceKind::GrabbingPopup
                            && surface
                                .owner
                                .upgrade()
                                .is_some_and(|owner| owner.id == self.id)
                    })
            });
            if !registered {
                return false;
            }
            // SAFETY: Read the owner of a live registered HWND on the UI thread.
            let Ok(owner) = (unsafe { GetWindow(hwnd, GW_OWNER) }) else {
                return false;
            };
            hwnd = owner;
        }
        true
    }

    pub(crate) fn observe_window_activation(&self, message: u32, wparam: WPARAM, lparam: LPARAM) {
        let active = match message {
            WM_ACTIVATE => {
                let peer = HWND(lparam.0 as *mut c_void);
                wparam.0 & 0xffff != 0 || self.owns_activation_target(peer)
            }
            // Only WM_ACTIVATE identifies the window on app activation.
            WM_ACTIVATEAPP if wparam.0 == 0 => false,
            _ => return,
        };
        if self.window_activation.replace(Some(active)) != Some(active) {
            if let Some(serial) = self.boost_serial() {
                log::info!(target: "krypton_ui::popup_lifecycle",
                    "boost: serial {serial} effective activation={active}, msg={message:#x}, peer={:#x}",
                    lparam.0);
            }
            crate::shell::session::queue_window_activation(self.id);
        }
    }
}
