//! Native input ownership on the browser's UI thread.

#![expect(unsafe_code, reason = "Win32 hook, subclass and input state APIs")]

#[cfg(feature = "embed-shell")]
mod download_drag;
#[cfg(feature = "embed-shell")]
mod flyout_press;
#[cfg(feature = "embed-shell")]
mod glance_prompt;
#[cfg(feature = "embed-shell")]
mod keyboard_focus;
#[cfg(feature = "embed-shell")]
pub(super) use flyout_press::set_target as set_flyout_light_dismiss;

#[cfg(feature = "embed-shell")]
use std::num::NonZeroU32;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::c_void,
    io,
    mem::{offset_of, size_of},
    num::NonZeroIsize,
    ptr,
    rc::{Rc, Weak},
};

use kr_abi_types::KrBrowser;
use kr_core::model::focus_ownership::{FocusOwner, FocusOwnership, FocusSurface};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{
        Controls::WM_MOUSELEAVE,
        Input::KeyboardAndMouse::{
            GetCapture, GetFocus, GetKeyState, IsWindowEnabled, SetFocus, VK_F6, VK_LBUTTON,
            VK_MBUTTON, VK_RBUTTON, VK_TAB, VK_XBUTTON1, VK_XBUTTON2,
        },
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            CallNextHookEx, GA_PARENT, GA_ROOT, GW_OWNER, GetAncestor, GetCursorPos,
            GetForegroundWindow, GetWindow, HCBT_SETFOCUS, HHOOK, IsChild, IsWindowVisible,
            KillTimer, MSG, PM_REMOVE, PostMessageW, RegisterWindowMessageW, SetTimer,
            SetWindowsHookExW, UnhookWindowsHookEx, WH_CBT, WH_GETMESSAGE, WM_ACTIVATEAPP,
            WM_CANCELMODE, WM_CAPTURECHANGED, WM_ENTERMENULOOP, WM_ENTERSIZEMOVE, WM_EXITMENULOOP,
            WM_EXITSIZEMOVE, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
            WM_MBUTTONDBLCLK, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY,
            WM_NCLBUTTONDOWN, WM_NCMBUTTONDOWN, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_NCPOINTERDOWN,
            WM_NCRBUTTONDOWN, WM_NCXBUTTONDOWN, WM_NULL, WM_POINTERCAPTURECHANGED, WM_POINTERDOWN,
            WM_POINTERUP, WM_RBUTTONDBLCLK, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_TIMER,
            WM_XBUTTONDBLCLK, WM_XBUTTONDOWN, WM_XBUTTONUP, WindowFromPoint,
        },
    },
};
use windows::core::w;
#[cfg(feature = "embed-shell")]
use {
    crate::{browser_abi::BrowserCallbacks, snapshot::ShellSnapshot},
    kr_core::{
        core::geometry::{Point, Rect},
        layout::frame_hit_test::{FrameGeometry, FrameHit},
    },
    windows::Win32::{
        Foundation::RECT,
        Graphics::{
            Dwm::{DWMWA_VISIBLE_FRAME_BORDER_THICKNESS, DwmDefWindowProc, DwmGetWindowAttribute},
            Gdi::ClientToScreen,
        },
        UI::{
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            Input::KeyboardAndMouse::{
                GetActiveWindow, GetKeyboardState, MAPVK_VK_TO_CHAR, MapVirtualKeyW,
                SetActiveWindow, ToUnicode, VIRTUAL_KEY, VK_APPS, VK_BACK, VK_BROWSER_BACK,
                VK_BROWSER_FORWARD, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1,
                VK_F24, VK_HOME, VK_INSERT, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LWIN, VK_MENU,
                VK_NEXT, VK_PACKET, VK_PRIOR, VK_PROCESSKEY, VK_RCONTROL, VK_RETURN, VK_RIGHT,
                VK_RMENU, VK_RWIN, VK_SHIFT, VK_SPACE, VK_UP,
            },
            WindowsAndMessaging::{
                DefWindowProcW, GWL_STYLE, GetClientRect, GetMessageTime, GetWindowLongW, HTBOTTOM,
                HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTCLOSE, HTHELP, HTLEFT,
                HTMAXBUTTON, HTMINBUTTON, HTRIGHT, HTSYSMENU, HTTOP, HTTOPLEFT, HTTOPRIGHT,
                HTTRANSPARENT, IsZoomed, SM_CXPADDEDBORDER, SM_CXSIZEFRAME, SM_CYSIZEFRAME,
                SWP_SHOWWINDOW, USER_DEFAULT_SCREEN_DPI, WINDOW_STYLE, WINDOWPOS, WM_ACTIVATE,
                WM_CLOSE, WM_CREATE, WM_DPICHANGED, WM_KEYUP, WM_MOUSEHWHEEL, WM_MOUSEWHEEL,
                WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_PARENTNOTIFY, WM_POINTERHWHEEL,
                WM_POINTERWHEEL, WM_SETTINGCHANGE, WM_SHOWWINDOW, WM_STYLECHANGED, WM_SYSKEYUP,
                WM_THEMECHANGED, WM_WINDOWPOSCHANGED, WS_THICKFRAME,
            },
        },
    },
};

use crate::registry::ShellId;

const FRAME_SUBCLASS: usize = 1;
const SURFACE_SUBCLASS: usize = 2;
const DRAIN_WAKE_TIMER_ID: usize = 0x4B52_0001;
const DRAIN_WAKE_TIMER_MS: u32 = 50;
/// `WM_IME_STARTCOMPOSITION` from `WinUser.h` (`shell_view.cpp:1230`).
const WM_IME_STARTCOMPOSITION: u32 = 0x010D;
/// `WM_IME_ENDCOMPOSITION` from `WinUser.h` (`shell_view.cpp:1320`).
const WM_IME_ENDCOMPOSITION: u32 = 0x010E;

thread_local! {
    static ROUTER: RefCell<Router> = RefCell::new(Router::default());
    static DRAIN_WAKE_PENDING: Cell<bool> = const { Cell::new(false) };
    static DRAIN_TIMER_FRAME: Cell<Option<HWND>> = const { Cell::new(None) };
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct HwndKey(usize);

impl From<HWND> for HwndKey {
    fn from(hwnd: HWND) -> Self {
        Self(hwnd.0.addr())
    }
}

#[derive(Default)]
struct Router {
    hooks: Option<HookPair>,
    frames: HashMap<HwndKey, Frame>,
    surfaces: HashMap<HwndKey, Surface>,
    #[cfg(feature = "embed-shell")]
    flyout_order: u64,
}

struct HookPair {
    removed: Hook,
    focus: Hook,
    return_message: u32,
    hover_message: u32,
    #[cfg(feature = "embed-shell")]
    menu_dismiss_message: u32,
    #[cfg(feature = "embed-shell")]
    popup_focus_message: u32,
}

struct Hook(HHOOK);

impl Drop for Hook {
    fn drop(&mut self) {
        // SAFETY: The hook was installed on this thread and is released once.
        let _unhooked = unsafe { UnhookWindowsHookEx(self.0) };
    }
}

impl HookPair {
    fn install() -> gpui::Result<Self> {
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
        #[cfg(feature = "embed-shell")]
        let menu_dismiss_message = {
            // SAFETY: The message name is a static, terminated UTF-16 string.
            let msg = unsafe { RegisterWindowMessageW(w!("Krypton.Embed.DismissMenu")) };
            if msg == 0 {
                return Err(io::Error::last_os_error().into());
            }
            msg
        };
        #[cfg(feature = "embed-shell")]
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
            #[cfg(feature = "embed-shell")]
            menu_dismiss_message,
            #[cfg(feature = "embed-shell")]
            popup_focus_message,
        })
    }
}

#[derive(Default)]
struct Frame {
    registered: usize,
    presented: Weak<InputState>,
    identity: Rc<()>,
    #[cfg(feature = "embed-shell")]
    metrics: FrameMetrics,
    #[cfg(feature = "embed-shell")]
    caption_buttons: [Rect; 2],
}

/// Cached frame geometry for hit testing (`NativeFrame::RefreshMetrics`,
/// `native_frame.cpp:152-178`). Refreshed on attach and on frame changes,
/// never per hit test.
#[cfg(feature = "embed-shell")]
#[derive(Clone, Copy, Default)]
struct FrameMetrics {
    origin: POINT,
    scale: f32,
    geometry: FrameGeometry,
    /// The border the system draws around the window, in DIPs.
    border: f32,
}

#[cfg(feature = "embed-shell")]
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

#[cfg(feature = "embed-shell")]
fn refresh_frame_metrics(frame: HWND) {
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
#[cfg(feature = "embed-shell")]
fn frame_hit(owner: &InputState, lparam: LPARAM) -> Option<FrameHit> {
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
#[cfg(feature = "embed-shell")]
fn beside_library(owner: &InputState, hwnd: HWND, lparam: LPARAM) -> bool {
    if crate::spike::library_hwnd(owner.id) != Some(hwnd) {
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

#[cfg(feature = "embed-shell")]
fn shell_fullscreen(owner: &InputState) -> bool {
    let Ok(slot) = owner.snapshot.try_borrow() else {
        return false;
    };
    slot.as_ref()
        .and_then(|snapshot| snapshot.try_borrow().ok())
        .is_some_and(|snapshot| snapshot.fullscreen())
}

#[cfg(feature = "embed-shell")]
fn native_hit(hit: FrameHit) -> LRESULT {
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

#[cfg(feature = "embed-shell")]
fn frame_over_caption_buttons(frame: HWND, lparam: LPARAM) -> bool {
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

#[cfg(feature = "embed-shell")]
pub(super) fn set_frame_caption_buttons(frame: HWND, bands: [Rect; 2]) {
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
#[cfg(feature = "embed-shell")]
pub(super) fn frame_inside_resize_border(frame: HWND, client: Rect, joined: bool) -> Rect {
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

#[cfg(feature = "embed-shell")]
pub(super) fn queue_hover_refresh_by_frame(frame: HWND, id: ShellId) {
    let owner = ROUTER
        .try_with(|router| {
            router.try_borrow().ok().and_then(|r| {
                r.frames
                    .get(&frame.into())
                    .and_then(|entry| entry.presented.upgrade())
                    .filter(|owner| owner.id == id)
            })
        })
        .ok()
        .flatten();
    if let Some(owner) = owner {
        owner.queue_hover_refresh();
    }
}

#[cfg(feature = "embed-shell")]
pub(super) fn set_sdk_move_size_by_frame(frame: HWND, id: ShellId, active: bool) {
    let owner = ROUTER
        .try_with(|router| {
            router.try_borrow().ok().and_then(|r| {
                r.frames
                    .get(&frame.into())
                    .and_then(|entry| entry.presented.upgrade())
                    .filter(|owner| owner.id == id)
            })
        })
        .ok()
        .flatten();
    if let Some(owner) = owner {
        owner.sdk_move_size.set(active);
        owner.note_interaction();
        crate::spike::on_frame_loop_changed(id);
        owner.queue_hover_refresh();
        if !active {
            owner.queue_focus_return();
        }
    }
}

/// Keeps DWM's caption button targets, including `HTMAXBUTTON` for Snap
/// Layouts (`NativeFrame::CaptionButtonHit`, `native_frame.cpp:243-252`).
#[cfg(feature = "embed-shell")]
fn caption_button_hit(frame: HWND, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SurfaceKind {
    Chrome,
    GrabbingPopup,
    #[cfg(feature = "embed-shell")]
    GlancePrompt,
    /// A card that takes clicks but never focus or keys.
    #[cfg(feature = "embed-shell")]
    Notice,
}

struct Surface {
    owner: Weak<InputState>,
    kind: SurfaceKind,
    visible: bool,
    #[cfg(feature = "embed-shell")]
    boost_serial: Option<u32>,
    #[cfg(feature = "embed-shell")]
    flyout: Option<flyout_press::Target>,
    identity: Rc<()>,
}

struct Route {
    owner: Rc<InputState>,
    surface: Option<SurfaceKind>,
}

pub(super) struct InputRegistration {
    state: Rc<InputState>,
}

pub(super) struct InputState {
    id: ShellId,
    frame: HWND,
    frame_identity: Rc<()>,
    presented: Cell<bool>,
    focus: RefCell<FocusOwnership>,
    #[cfg(feature = "embed-shell")]
    download_drag: RefCell<Option<gpui::ExternalFileDragCancel>>,
    page_target: Cell<Option<HWND>>,
    pending: Cell<Option<FocusReturn>>,
    grabbing_popups: Cell<usize>,
    active: Cell<bool>,
    #[cfg(feature = "embed-shell")]
    window_activation: Cell<Option<bool>>,
    size_move: Cell<bool>,
    #[cfg(feature = "embed-shell")]
    sdk_move_size: Cell<bool>,
    menu_loop: Cell<bool>,
    pointer_down: Cell<bool>,
    composing: Cell<bool>,
    text_input_active: Cell<bool>,
    #[cfg(feature = "embed-shell")]
    chrome_text_hwnd: Cell<Option<HWND>>,
    hover_refresh_queued: Cell<bool>,
    #[cfg(feature = "embed-shell")]
    menu_dismiss_queued: Cell<bool>,
    #[cfg(feature = "embed-shell")]
    pending_menu_dismiss: Cell<Option<PendingMenuDismiss>>,
    #[cfg(feature = "embed-shell")]
    pending_popup_focus: Cell<Option<PendingPopupFocus>>,
    #[cfg(feature = "embed-shell")]
    popup_focus_queued: Cell<bool>,
    returning_focus: Cell<bool>,
    last_key: Cell<Option<MSG>>,
    key_forwarded: Cell<bool>,
    #[cfg(feature = "embed-shell")]
    forwarding_key: Cell<bool>,
    #[cfg(feature = "embed-shell")]
    switcher_keys: Cell<bool>,
    retracting_sidebar: Cell<bool>,
    retracting_toolbar: Cell<bool>,
    retracting_library: Cell<bool>,
    #[cfg(feature = "embed-shell")]
    library_press: Cell<bool>,
    #[cfg(feature = "embed-shell")]
    keyboard: keyboard_focus::KeyboardFocus,
    interaction: Cell<u64>,
    host_focus: Option<HostFocus>,
    /// The shell's host-readable state, for frame hit testing.
    #[cfg(feature = "embed-shell")]
    snapshot: RefCell<Option<Rc<RefCell<ShellSnapshot>>>>,
}

#[derive(Clone, Copy)]
struct FocusReturn {
    generation: u64,
    surface_generation: u64,
}

#[cfg(feature = "embed-shell")]
#[derive(Clone, Copy)]
struct PendingMenuDismiss {
    id: NonZeroU32,
    scroll: Option<(u64, u64, POINT)>,
}

#[cfg(feature = "embed-shell")]
#[derive(Clone, Copy)]
struct PendingPopupFocus {
    hwnd: HWND,
    surface_generation: u64,
}

type FocusCallback = unsafe extern "C" fn(*mut c_void);

#[derive(Clone, Copy)]
pub(super) struct HostFocus {
    context: *mut c_void,
    callback: FocusCallback,
}

impl HostFocus {
    /// The browser table and context must follow the ABI's lifetime contract.
    pub(super) unsafe fn from_browser(browser: *const KrBrowser) -> Option<Self> {
        if browser.is_null() {
            return None;
        }
        // SAFETY: The caller supplies an aligned table with at least a readable size prefix.
        let len = unsafe { browser.cast::<usize>().read() };
        if len < offset_of!(KrBrowser, focus_page) + size_of::<Option<FocusCallback>>() {
            return None;
        }
        // SAFETY: The checked prefix contains the callback slot at its C layout offset.
        let callback = unsafe { &raw const (*browser).focus_page };
        // SAFETY: The callback slot is aligned and initialized by the caller.
        let callback = unsafe { callback.read() }?;
        // SAFETY: The context slot is in the same checked prefix.
        let context = unsafe { &raw const (*browser).self_ };
        // SAFETY: The caller initialized the context slot.
        let context = unsafe { context.read() };
        Some(Self { context, callback })
    }
}

impl InputRegistration {
    pub(super) fn new(
        id: ShellId,
        frame: HWND,
        host_focus: Option<HostFocus>,
    ) -> gpui::Result<Self> {
        let (install_hooks, install_frame) = ROUTER.with_borrow(|router| {
            (
                router.hooks.is_none(),
                !router.frames.contains_key(&frame.into()),
            )
        });
        let hooks = install_hooks.then(HookPair::install).transpose()?;
        if install_frame {
            // SAFETY: Runtime attachment checked frame ownership on this UI thread.
            if !unsafe { SetWindowSubclass(frame, Some(frame_proc), FRAME_SUBCLASS, 0) }.as_bool() {
                return Err(io::Error::other("could not subclass the embed frame").into());
            }
        }
        let frame_identity = ROUTER.with_borrow_mut(|router| {
            if let Some(hooks) = hooks {
                router.hooks = Some(hooks);
            }
            let entry = router.frames.entry(frame.into()).or_default();
            entry.registered += 1;
            Rc::clone(&entry.identity)
        });
        #[cfg(feature = "embed-shell")]
        refresh_frame_metrics(frame);
        Ok(Self {
            state: Rc::new(InputState {
                id,
                frame,
                frame_identity,
                presented: Cell::new(false),
                focus: RefCell::new(FocusOwnership::default()),
                #[cfg(feature = "embed-shell")]
                download_drag: RefCell::new(None),
                page_target: Cell::new(None),
                pending: Cell::new(None),
                grabbing_popups: Cell::new(0),
                active: Cell::new(true),
                #[cfg(feature = "embed-shell")]
                window_activation: Cell::new(None),
                size_move: Cell::new(false),
                #[cfg(feature = "embed-shell")]
                sdk_move_size: Cell::new(false),
                menu_loop: Cell::new(false),
                pointer_down: Cell::new(false),
                composing: Cell::new(false),
                text_input_active: Cell::new(false),
                #[cfg(feature = "embed-shell")]
                chrome_text_hwnd: Cell::new(None),
                hover_refresh_queued: Cell::new(false),
                #[cfg(feature = "embed-shell")]
                menu_dismiss_queued: Cell::new(false),
                #[cfg(feature = "embed-shell")]
                pending_menu_dismiss: Cell::new(None),
                #[cfg(feature = "embed-shell")]
                pending_popup_focus: Cell::new(None),
                #[cfg(feature = "embed-shell")]
                popup_focus_queued: Cell::new(false),
                returning_focus: Cell::new(false),
                last_key: Cell::new(None),
                key_forwarded: Cell::new(false),
                #[cfg(feature = "embed-shell")]
                forwarding_key: Cell::new(false),
                #[cfg(feature = "embed-shell")]
                switcher_keys: Cell::new(false),
                retracting_sidebar: Cell::new(false),
                retracting_toolbar: Cell::new(false),
                retracting_library: Cell::new(false),
                #[cfg(feature = "embed-shell")]
                library_press: Cell::new(false),
                #[cfg(feature = "embed-shell")]
                keyboard: keyboard_focus::KeyboardFocus::default(),
                interaction: Cell::new(0),
                host_focus,
                #[cfg(feature = "embed-shell")]
                snapshot: RefCell::new(None),
            }),
        })
    }

    pub(super) fn state(&self) -> &Rc<InputState> {
        &self.state
    }

    /// Returns the previously selected profile when the caller presents another.
    pub(super) fn present(&self, presented: bool) -> Option<ShellId> {
        let state = &self.state;
        if state.presented.get() == presented {
            return None;
        }
        state.presented.set(presented);
        #[cfg(feature = "embed-shell")]
        state.window_activation.set(None);
        #[cfg(feature = "embed-shell")]
        if !presented {
            state.cancel_download_drag();
        }
        state.note_interaction();
        state.hover_refresh_queued.set(false);
        #[cfg(feature = "embed-shell")]
        {
            state.menu_dismiss_queued.set(false);
            state.pending_menu_dismiss.set(None);
            state.pending_popup_focus.set(None);
            state.popup_focus_queued.set(false);
            state.switcher_keys.set(false);
            state.chrome_text_hwnd.set(None);
        }
        state.pointer_down.set(false);
        #[cfg(feature = "embed-shell")]
        state.sdk_move_size.set(false);
        state.composing.set(false);
        state.text_input_active.set(false);
        state.returning_focus.set(false);
        state.last_key.set(None);
        state.key_forwarded.set(false);
        state.retracting_sidebar.set(false);
        state.retracting_toolbar.set(false);
        state.retracting_library.set(false);
        state.reset_focus();
        let prior_id = ROUTER.with_borrow_mut(|router| {
            let frame = router.frames.get_mut(&state.frame.into())?;
            if !Rc::ptr_eq(&frame.identity, &state.frame_identity) {
                state.presented.set(false);
                return None;
            }
            let prior = frame.presented.upgrade();
            if presented {
                frame.presented = Rc::downgrade(state);
                if let Some(prior) = prior.filter(|other| !Rc::ptr_eq(state, other)) {
                    prior.presented.set(false);
                    #[cfg(feature = "embed-shell")]
                    prior.window_activation.set(None);
                    #[cfg(feature = "embed-shell")]
                    prior.cancel_download_drag();
                    prior.note_interaction();
                    prior.hover_refresh_queued.set(false);
                    #[cfg(feature = "embed-shell")]
                    {
                        prior.menu_dismiss_queued.set(false);
                        prior.pending_menu_dismiss.set(None);
                        prior.pending_popup_focus.set(None);
                        prior.popup_focus_queued.set(false);
                        prior.chrome_text_hwnd.set(None);
                    }
                    prior.pointer_down.set(false);
                    #[cfg(feature = "embed-shell")]
                    prior.sdk_move_size.set(false);
                    prior.composing.set(false);
                    prior.text_input_active.set(false);
                    prior.returning_focus.set(false);
                    prior.last_key.set(None);
                    prior.key_forwarded.set(false);
                    prior.retracting_sidebar.set(false);
                    prior.retracting_toolbar.set(false);
                    prior.retracting_library.set(false);
                    prior.reset_focus();
                    return Some(prior.id);
                }
            } else if prior.is_some_and(|other| Rc::ptr_eq(state, &other)) {
                frame.presented = Weak::new();
            }
            None
        });
        if !presented {
            clear_drain_wake();
        }
        prior_id
    }
}

impl Drop for InputRegistration {
    fn drop(&mut self) {
        let _prior = self.present(false);
        let frame = self.state.frame;
        let remove_frame = ROUTER.with_borrow_mut(|router| {
            let Some(entry) = router.frames.get_mut(&frame.into()) else {
                return false;
            };
            if !Rc::ptr_eq(&entry.identity, &self.state.frame_identity) {
                return false;
            }
            entry.registered -= 1;
            if entry.registered == 0 {
                router.frames.remove(&frame.into());
                true
            } else {
                false
            }
        });
        if remove_frame {
            if DRAIN_TIMER_FRAME
                .try_with(|cell| cell.get() == Some(frame))
                .unwrap_or(false)
            {
                clear_drain_wake();
            }
            // SAFETY: This removes the callback installed by this router on the UI thread.
            let _removed = unsafe { RemoveWindowSubclass(frame, Some(frame_proc), FRAME_SUBCLASS) };
        }
        remove_idle_hooks();
    }
}

pub(super) struct SurfaceRegistration {
    hwnd: HWND,
    identity: Rc<()>,
}

impl SurfaceRegistration {
    pub(super) fn new(hwnd: HWND, owner: &Rc<InputState>, kind: SurfaceKind) -> io::Result<Self> {
        if ROUTER.with_borrow(|router| router.surfaces.contains_key(&hwnd.into())) {
            return Err(io::Error::other("the chrome surface is already registered"));
        }
        // SAFETY: GPUI just created this surface on the calling UI thread.
        if !unsafe { SetWindowSubclass(hwnd, Some(surface_proc), SURFACE_SUBCLASS, 0) }.as_bool() {
            return Err(io::Error::other("could not subclass the chrome surface"));
        }
        // Retained `AnchoredPopup` windows (`patch 0010`) keep their registration
        // across hides; `visible` counts only open/shown grabbing popups.
        let initially_visible = kind == SurfaceKind::GrabbingPopup
            // SAFETY: Visibility query reads an owned UI-thread HWND directly.
            && unsafe { IsWindowVisible(hwnd) }.as_bool();
        let identity = Rc::new(());
        ROUTER.with_borrow_mut(|router| {
            router.surfaces.insert(
                hwnd.into(),
                Surface {
                    owner: Rc::downgrade(owner),
                    kind,
                    visible: initially_visible,
                    #[cfg(feature = "embed-shell")]
                    boost_serial: None,
                    #[cfg(feature = "embed-shell")]
                    flyout: None,
                    identity: Rc::clone(&identity),
                },
            );
        });
        if initially_visible {
            owner.grabbing_popups.set(owner.grabbing_popups.get() + 1);
            owner.sync_focus_surfaces();
        }
        Ok(Self { hwnd, identity })
    }
}

impl Drop for SurfaceRegistration {
    fn drop(&mut self) {
        remove_surface(self.hwnd, Some(&self.identity));
    }
}

fn remove_surface(hwnd: HWND, identity: Option<&Rc<()>>) {
    let surface = ROUTER.with_borrow_mut(|router| {
        let key = hwnd.into();
        if let Some(identity) = identity
            && !router
                .surfaces
                .get(&key)
                .is_some_and(|surface| Rc::ptr_eq(identity, &surface.identity))
        {
            return None;
        }
        router.surfaces.remove(&key)
    });
    let Some(surface) = surface else { return };
    // SAFETY: Only registered HWNDs have this subclass, all on the current thread.
    let _removed = unsafe { RemoveWindowSubclass(hwnd, Some(surface_proc), SURFACE_SUBCLASS) };
    if surface.kind == SurfaceKind::GrabbingPopup
        && surface.visible
        && let Some(owner) = surface.owner.upgrade()
    {
        let remaining = owner.grabbing_popups.get().saturating_sub(1);
        owner.grabbing_popups.set(remaining);
        owner.sync_focus_surfaces();
        if remaining == 0 {
            owner.queue_focus_return();
            owner.queue_hover_refresh();
        }
    }
}

fn remove_idle_hooks() {
    let hooks = ROUTER.with_borrow_mut(|router| {
        if router.frames.is_empty() {
            router.hooks.take()
        } else {
            None
        }
    });
    if let Some(HookPair { removed, focus, .. }) = hooks {
        drop(removed);
        drop(focus);
    }
}

fn clear_drain_timer(hwnd: HWND) {
    if DRAIN_TIMER_FRAME
        .try_with(|cell| cell.get() == Some(hwnd))
        .unwrap_or(false)
    {
        let _taken = DRAIN_TIMER_FRAME.try_with(Cell::take);
    }
    // SAFETY: `hwnd` is the UI-thread frame window that armed `DRAIN_WAKE_TIMER_ID`.
    let _killed = unsafe { KillTimer(Some(hwnd), DRAIN_WAKE_TIMER_ID) };
}

/// Clears any outstanding retry timer and pending wake flag once queued tasks
/// finish draining or during unpresent/destroy/shutdown teardown.
pub(super) fn clear_drain_wake() {
    if let Ok(Some(hwnd)) = DRAIN_TIMER_FRAME.try_with(Cell::take) {
        // SAFETY: `hwnd` is the UI-thread frame window that armed `DRAIN_WAKE_TIMER_ID`.
        let _killed = unsafe { KillTimer(Some(hwnd), DRAIN_WAKE_TIMER_ID) };
    }
    let _cleared = DRAIN_WAKE_PENDING.try_with(|cell| cell.set(false));
}

/// Posts a wake onto a live frame's existing registered message (`return_message`
/// with `WPARAM(0)`) only when no wake or retry timer is already outstanding.
pub(super) fn post_drain_wake(owner: Option<ShellId>) {
    if DRAIN_WAKE_PENDING.try_with(Cell::get).unwrap_or(true) {
        return;
    }
    let target = ROUTER
        .try_with(|cell| {
            let router = cell.try_borrow().ok()?;
            let message = router.hooks.as_ref()?.return_message;
            let preferred = owner.and_then(|id| {
                router.frames.iter().find_map(|(key, frame)| {
                    frame
                        .presented
                        .upgrade()
                        .filter(|state| state.id == id)
                        .map(|_| HWND(ptr::without_provenance_mut(key.0)))
                })
            });
            let frame = preferred.or_else(|| {
                router
                    .frames
                    .keys()
                    .next()
                    .map(|key| HWND(ptr::without_provenance_mut(key.0)))
            })?;
            Some((frame, message))
        })
        .ok()
        .flatten();
    if let Some((frame, message)) = target {
        let _marked = DRAIN_WAKE_PENDING.try_with(|cell| cell.set(true));
        // SAFETY: `frame` is subclassed on this UI thread in `ROUTER`, and
        // `WPARAM(0)` drains queued tasks without running focus return.
        if unsafe { PostMessageW(Some(frame), message, WPARAM(0), LPARAM(0)) }.is_err() {
            let _cleared = DRAIN_WAKE_PENDING.try_with(|cell| cell.set(false));
        }
    }
}

/// Arms a one-shot 50 ms `SetTimer` retry on `frame` when a wake dispatch finds
/// GPUI still holding the `App` lease during a nested loop.
///
/// The timer exists only while tasks are queued and the `App` is leased: it is
/// a bounded retry, not a state-watching timer.
pub(super) fn arm_drain_timer(frame: HWND) {
    if let Ok(Some(prev)) = DRAIN_TIMER_FRAME.try_with(Cell::take) {
        // SAFETY: `prev` is a UI-thread frame window that previously armed this timer.
        let _killed = unsafe { KillTimer(Some(prev), DRAIN_WAKE_TIMER_ID) };
    }
    let registered = ROUTER
        .try_with(|cell| {
            cell.try_borrow()
                .is_ok_and(|router| router.frames.contains_key(&frame.into()))
        })
        .unwrap_or(false);
    if !registered {
        let _cleared = DRAIN_WAKE_PENDING.try_with(|cell| cell.set(false));
        return;
    }
    // SAFETY: `frame` is a live subclassed HWND on this UI thread.
    let armed = unsafe { SetTimer(Some(frame), DRAIN_WAKE_TIMER_ID, DRAIN_WAKE_TIMER_MS, None) };
    if armed != 0 {
        let _set = DRAIN_TIMER_FRAME.try_with(|cell| cell.set(Some(frame)));
        let _marked = DRAIN_WAKE_PENDING.try_with(|cell| cell.set(true));
    } else {
        let _cleared = DRAIN_WAKE_PENDING.try_with(|cell| cell.set(false));
    }
}

impl Router {
    /// A registration can claim a hidden window without routing it to the
    /// currently presented shell. That claim must still stop the ancestry walk.
    fn registered_route(&self, hwnd: HWND) -> Option<(&Weak<InputState>, Option<SurfaceKind>)> {
        if let Some(surface) = self.surfaces.get(&hwnd.into()) {
            return Some((&surface.owner, Some(surface.kind)));
        }
        let frame = self.frames.get(&hwnd.into())?;
        Some((&frame.presented, None))
    }
}

enum RegisteredRoute {
    Unregistered,
    Claimed(Option<Route>),
}

fn registered_route(hwnd: HWND) -> RegisteredRoute {
    ROUTER.with_borrow(|router| match router.registered_route(hwnd) {
        None => RegisteredRoute::Unregistered,
        Some((owner, surface)) => RegisteredRoute::Claimed(
            owner
                .upgrade()
                .filter(|owner| owner.presented.get())
                .map(|owner| Route { owner, surface }),
        ),
    })
}

fn route(mut hwnd: HWND) -> Option<Route> {
    while !hwnd.is_invalid() {
        if let RegisteredRoute::Claimed(route) = registered_route(hwnd) {
            return route;
        }
        // SAFETY: Ancestor lookup accepts an HWND value and returns null if it is gone.
        let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
        if root.is_invalid() {
            return None;
        }
        while hwnd != root {
            // SAFETY: GA_PARENT walks child ancestry without substituting the top-level owner.
            hwnd = unsafe { GetAncestor(hwnd, GA_PARENT) };
            if hwnd.is_invalid() {
                return None;
            }
            if let RegisteredRoute::Claimed(route) = registered_route(hwnd) {
                return route;
            }
        }
        // SAFETY: The top-level owner continues the search for the nearest browser frame.
        hwnd = unsafe { GetWindow(root, GW_OWNER) }.unwrap_or_default();
    }
    None
}

impl InputState {
    pub(super) fn is_presented(&self) -> bool {
        self.presented.get()
    }

    /// Gives frame hit testing the shell's host-readable state.
    #[cfg(feature = "embed-shell")]
    pub(super) fn attach_snapshot(&self, snapshot: Rc<RefCell<ShellSnapshot>>) {
        *self.snapshot.borrow_mut() = Some(snapshot);
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn frame(&self) -> HWND {
        self.frame
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn owns_window(&self, hwnd: HWND) -> bool {
        route(hwnd).is_some_and(|route| route.owner.id == self.id)
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn in_size_move(&self) -> bool {
        self.size_move.get()
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn in_sdk_move_size(&self) -> bool {
        self.sdk_move_size.get()
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn in_menu_loop(&self) -> bool {
        self.menu_loop.get()
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn has_grabbing_popup(&self) -> bool {
        self.grabbing_popups.get() != 0
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn has_visible_grabbing_popup(&self) -> bool {
        self.has_grabbing_popup()
            && ROUTER.with_borrow(|router| {
                router.surfaces.iter().any(|(hwnd, surface)| {
                    surface.kind == SurfaceKind::GrabbingPopup
                        && surface.visible
                        && surface.owner.upgrade().is_some_and(|owner| owner.id == self.id)
                        // SAFETY: Registered HWNDs remain on the current UI thread.
                        && unsafe { IsWindowVisible(HWND(ptr::without_provenance_mut(hwnd.0))) }
                            .as_bool()
                })
            })
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn download_drag_active(&self) -> bool {
        self.download_drag.borrow().is_some()
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn pointer_down(&self) -> bool {
        self.pointer_down.get()
            && [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
                .into_iter()
                // SAFETY: Read-only query of mouse button state on this thread.
                .any(|key| unsafe { GetKeyState(i32::from(key.0)) } < 0)
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn composing(&self) -> bool {
        self.composing.get()
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn interaction(&self) -> u64 {
        self.interaction.get()
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn set_reveal_retracting(&self, surface: kr_shell::ChromeSurface, retracting: bool) {
        let changed = match surface {
            kr_shell::ChromeSurface::SidebarReveal => {
                self.retracting_sidebar.replace(retracting) != retracting
            }
            kr_shell::ChromeSurface::ToolbarReveal => {
                self.retracting_toolbar.replace(retracting) != retracting
            }
            kr_shell::ChromeSurface::Library => {
                self.retracting_library.replace(retracting) != retracting
            }
            kr_shell::ChromeSurface::Sidebar
            | kr_shell::ChromeSurface::Toolbar
            | kr_shell::ChromeSurface::Onboarding => false,
        };
        if changed {
            self.sync_focus_surfaces();
        }
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn reveal_retracting(&self, surface: kr_shell::ChromeSurface) -> bool {
        match surface {
            kr_shell::ChromeSurface::SidebarReveal => self.retracting_sidebar.get(),
            kr_shell::ChromeSurface::ToolbarReveal => self.retracting_toolbar.get(),
            kr_shell::ChromeSurface::Library => self.retracting_library.get(),
            kr_shell::ChromeSurface::Sidebar
            | kr_shell::ChromeSurface::Toolbar
            | kr_shell::ChromeSurface::Onboarding => false,
        }
    }

    /// Transitions a retained `GrabbingPopup` HWND between open and hidden state
    /// idempotently, releasing `FocusSurface::Menu`, queuing focus return and
    /// hover refresh once when the last grabbing popup finishes hiding.
    #[cfg(feature = "embed-shell")]
    fn can_open_switcher(&self) -> bool {
        if !self.presented.get() || self.grabbing_popups.get() > 0 {
            return false;
        }
        self.snapshot.borrow().as_ref().is_some_and(|snap| {
            let s = snap.borrow();
            s.presented
                && s.menu_id.is_none()
                && !s.command_bar_open
                && !s.library_open
                && !s.editor_open
                && !s.modal_open
        })
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn set_popup_visible(&self, hwnd: HWND, visible: bool) {
        let transitioned = ROUTER.with_borrow_mut(|router| {
            let Some(surface) = router.surfaces.get_mut(&hwnd.into()) else {
                return false;
            };
            if surface.kind != SurfaceKind::GrabbingPopup || surface.visible == visible {
                return false;
            }
            surface.visible = visible;
            true
        });
        if !transitioned {
            return;
        }
        if visible {
            self.grabbing_popups.set(self.grabbing_popups.get() + 1);
            self.sync_focus_surfaces();
        } else {
            if self
                .pending_popup_focus
                .get()
                .is_some_and(|pending| pending.hwnd == hwnd)
            {
                self.pending_popup_focus.set(None);
            }
            let remaining = self.grabbing_popups.get().saturating_sub(1);
            self.grabbing_popups.set(remaining);
            self.sync_focus_surfaces();
            if remaining == 0 {
                self.queue_focus_return();
                self.queue_hover_refresh();
            }
        }
    }

    #[cfg(feature = "embed-shell")]
    fn folder_menu_serial(&self) -> Option<u32> {
        let slot = self.snapshot.try_borrow().ok()?;
        slot.as_ref()?.try_borrow().ok()?.folder_menu_serial
    }

    #[cfg(feature = "embed-shell")]
    fn open_menu_id(&self) -> Option<NonZeroU32> {
        let slot = self.snapshot.try_borrow().ok()?;
        slot.as_ref()?.try_borrow().ok()?.menu_id
    }

    #[cfg(feature = "embed-shell")]
    fn command_bar_open(&self) -> bool {
        self.snapshot
            .try_borrow()
            .ok()
            .and_then(|slot| {
                slot.as_ref()
                    .and_then(|snapshot| snapshot.try_borrow().ok().map(|s| s.command_bar_open))
            })
            .unwrap_or(false)
    }

    #[cfg(feature = "embed-shell")]
    fn library_shown(&self) -> bool {
        self.snapshot
            .try_borrow()
            .ok()
            .and_then(|slot| {
                slot.as_ref()
                    .and_then(|snapshot| snapshot.try_borrow().ok().map(|s| s.library_shown))
            })
            .unwrap_or(false)
    }

    /// Whether the press behind the current click already closed the Library.
    /// Its button must not open it again.
    #[cfg(feature = "embed-shell")]
    pub(super) fn take_library_press(&self) -> bool {
        self.library_press.replace(false)
    }

    #[cfg(feature = "embed-shell")]
    fn boost_serial(&self) -> Option<u32> {
        let slot = self.snapshot.try_borrow().ok()?;
        slot.as_ref()?.try_borrow().ok()?.boost_serial
    }

    #[cfg(feature = "embed-shell")]
    fn inline_rename_id(&self) -> Option<gpui::EntityId> {
        let slot = self.snapshot.try_borrow().ok()?;
        slot.as_ref()?.try_borrow().ok()?.inline_rename
    }

    #[cfg(feature = "embed-shell")]
    fn scroll_dismissible_menu_id(&self) -> Option<NonZeroU32> {
        let slot = self.snapshot.try_borrow().ok()?;
        slot.as_ref()?.try_borrow().ok()?.menu_scroll_dismissible()
    }

    #[cfg(feature = "embed-shell")]
    fn can_handle_deferred_menu_input(&self) -> bool {
        // SAFETY: Read-only foreground query on this UI thread.
        let foreground = unsafe { GetForegroundWindow() };
        // SAFETY: Read-only capture query on this UI thread.
        let captured = unsafe { GetCapture() };
        self.presented.get()
            && route(foreground).is_some_and(|route| route.owner.id == self.id)
            && !self.composing.get()
            && !self.size_move.get()
            && !self.menu_loop.get()
            && !self.pointer_down.get()
            && captured.is_invalid()
            && ![VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
                .into_iter()
                .any(|key| {
                    // SAFETY: Each key is a Win32 mouse-button virtual key.
                    (unsafe { GetKeyState(i32::from(key.0)) }) < 0
                })
    }

    #[cfg(feature = "embed-shell")]
    fn queue_menu_dismiss(&self, pending: PendingMenuDismiss) {
        if !self.presented.get() {
            return;
        }
        // Outside press takes precedence over scroll dismissal for the same tick.
        let existing = self.pending_menu_dismiss.get();
        if existing.is_some_and(|prev| prev.scroll.is_none() && pending.scroll.is_some()) {
            return;
        }
        self.pending_menu_dismiss.set(Some(pending));
        if self.menu_dismiss_queued.get() {
            return;
        }
        let Some(message) = ROUTER.with_borrow(|router| {
            router
                .hooks
                .as_ref()
                .map(|hooks| hooks.menu_dismiss_message)
        }) else {
            return;
        };
        self.menu_dismiss_queued.set(true);
        // SAFETY: The frame is registered and the queued payload carries an opaque shell ID.
        if unsafe {
            PostMessageW(
                Some(self.frame),
                message,
                WPARAM(self.id.value()),
                LPARAM(0),
            )
        }
        .is_err()
        {
            self.menu_dismiss_queued.set(false);
        }
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn refresh_focus_surfaces_from_snapshot(&self) {
        let was_transient = self.focus.borrow().owner() == FocusOwner::Transient;
        self.sync_focus_surfaces();
        if was_transient && self.focus.borrow().owner() != FocusOwner::Transient {
            self.queue_focus_return();
        }
    }

    /// Coalesces one hover refresh onto the frame message queue without
    /// entering GPUI or `App` directly from hooks or sent messages.
    pub(super) fn queue_hover_refresh(&self) {
        if !self.presented.get() || self.hover_refresh_queued.get() {
            return;
        }
        let Some(message) =
            ROUTER.with_borrow(|router| router.hooks.as_ref().map(|hooks| hooks.hover_message))
        else {
            return;
        };
        self.hover_refresh_queued.set(true);
        // SAFETY: The frame is registered and the queued payload consists of an opaque shell ID.
        if unsafe {
            PostMessageW(
                Some(self.frame),
                message,
                WPARAM(self.id.value()),
                LPARAM(0),
            )
        }
        .is_err()
        {
            self.hover_refresh_queued.set(false);
        }
    }

    fn note_interaction(&self) {
        self.interaction.set(self.interaction.get().wrapping_add(1));
    }

    fn record_key_down(&self, message: MSG) {
        self.last_key.set(Some(message));
        self.key_forwarded.set(false);
    }

    fn set_focus_returning(&self, target: HWND) {
        #[cfg(feature = "embed-shell")]
        if self.download_drag.borrow().is_some() {
            return;
        }
        self.returning_focus.set(true);
        let _reset = ResetBool(&self.returning_focus);
        // SAFETY: The target HWND is visible, enabled, and owned on this UI thread.
        let _previous = unsafe { SetFocus(Some(target)) };
    }

    /// Enters text-editor ownership, saving any active host target first and
    /// programmatically focusing `target_hwnd` for chrome editors.
    #[cfg(feature = "embed-shell")]
    fn begin_text_focus(&self) -> bool {
        if !self.presented.get() {
            return false;
        }
        // SAFETY: Read-only focus query on this UI thread.
        let current = unsafe { GetFocus() };
        if let Some(host) = self.host_focus(current) {
            self.page_target.set(Some(host));
        } else if self.page_target.get().is_none() {
            self.page_target.set(Some(self.frame));
        }
        self.pending.set(None);
        self.pending_popup_focus.set(None);
        self.text_input_active.set(true);
        self.focus.borrow_mut().enter(FocusOwner::Text);
        true
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn enter_text_focus(&self, target_hwnd: Option<HWND>) {
        self.chrome_text_hwnd.set(target_hwnd);
        if !self.begin_text_focus() {
            return;
        }
        if let Some(hwnd) = target_hwnd
            && !hwnd.is_invalid()
        {
            // SAFETY: Programmatic editor focus targets an owned child surface on this UI thread.
            let _previous = unsafe { SetFocus(Some(hwnd)) };
        }
    }

    /// Claims text focus for a popup editor whose `ShowWindow(SW_SHOW)` may
    /// still be queued asynchronously, and completes Win32 focus once shown.
    #[cfg(feature = "embed-shell")]
    pub(super) fn enter_popup_text_focus(&self, popup_hwnd: Option<HWND>) {
        self.chrome_text_hwnd.set(None);
        if !self.begin_text_focus() {
            return;
        }
        let Some(hwnd) = popup_hwnd.filter(|hwnd| {
            !hwnd.is_invalid()
                && route(*hwnd).is_some_and(|route| {
                    route.owner.id == self.id && route.surface == Some(SurfaceKind::GrabbingPopup)
                })
        }) else {
            return;
        };
        // SAFETY: Visibility and enabled checks accept a live UI-thread HWND.
        if unsafe { IsWindowVisible(hwnd) }.as_bool()
            // SAFETY: As above.
            && unsafe { IsWindowEnabled(hwnd) }.as_bool()
        {
            self.ensure_popup_win32_focus(hwnd);
        } else {
            let surface_generation = self.focus.borrow().surface_generation();
            self.pending_popup_focus.set(Some(PendingPopupFocus {
                hwnd,
                surface_generation,
            }));
        }
    }

    #[cfg(feature = "embed-shell")]
    fn queue_popup_focus(&self, hwnd: HWND) {
        if !self.presented.get()
            || !self
                .pending_popup_focus
                .get()
                .is_some_and(|pending| pending.hwnd == hwnd)
            || self.popup_focus_queued.get()
        {
            return;
        }
        let Some(message) = ROUTER
            .with_borrow(|router| router.hooks.as_ref().map(|hooks| hooks.popup_focus_message))
        else {
            return;
        };
        self.popup_focus_queued.set(true);
        // SAFETY: The frame is registered and `WPARAM` carries an opaque shell ID.
        if unsafe {
            PostMessageW(
                Some(self.frame),
                message,
                WPARAM(self.id.value()),
                LPARAM(0),
            )
        }
        .is_err()
        {
            self.popup_focus_queued.set(false);
        }
    }

    #[cfg(feature = "embed-shell")]
    fn finish_popup_text_focus(&self) {
        let Some(pending) = self.pending_popup_focus.take() else {
            return;
        };
        let still_valid = {
            let focus = self.focus.borrow();
            pending.surface_generation == focus.surface_generation()
                && self.text_input_active.get()
                && self.has_grabbing_popup()
                && matches!(focus.owner(), FocusOwner::Text | FocusOwner::Transient)
        };
        if !still_valid {
            return;
        }
        if !route(pending.hwnd).is_some_and(|route| {
            route.owner.id == self.id && route.surface == Some(SurfaceKind::GrabbingPopup)
        }) {
            return;
        }
        self.ensure_popup_win32_focus(pending.hwnd);
    }

    #[cfg(feature = "embed-shell")]
    fn ensure_popup_win32_focus(&self, hwnd: HWND) {
        if !self.presented.get()
            || !self.active.get()
            || !self.text_input_active.get()
            || self.composing.get()
            || self.size_move.get()
            || self.menu_loop.get()
        {
            return;
        }
        // SAFETY: Read-only Win32 window state queries on this UI thread.
        let visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
        // SAFETY: As above.
        let enabled = unsafe { IsWindowEnabled(hwnd) }.as_bool();
        if !visible || !enabled {
            return;
        }
        // SAFETY: Read-only foreground query on this UI thread.
        let foreground = unsafe { GetForegroundWindow() };
        if !route(foreground).is_some_and(|route| route.owner.id == self.id) {
            return;
        }
        // SAFETY: Read-only focus and active-window queries on this UI thread.
        let current_focus = unsafe { GetFocus() };
        // SAFETY: As above.
        let current_active = unsafe { GetActiveWindow() };
        if current_focus == hwnd && current_active == hwnd {
            return;
        }
        if current_active != hwnd {
            // SAFETY: `hwnd` is a visible, enabled grabbing popup belonging to this foreground frame.
            let _prev_active = unsafe { SetActiveWindow(hwnd) };
        }
        // SAFETY: Verify Win32 focus after activation before focusing the popup.
        if unsafe { GetFocus() } != hwnd {
            // SAFETY: `hwnd` is a visible, enabled grabbing popup on this UI thread.
            let _prev_focus = unsafe { SetFocus(Some(hwnd)) };
        }
    }

    /// Records that no chrome editor currently holds text input without turning
    /// the preceding text session into a pointer loan, then queues focus return.
    #[cfg(feature = "embed-shell")]
    pub(super) fn clear_text_input(&self) {
        self.chrome_text_hwnd.set(None);
        self.pending_popup_focus.set(None);
        self.text_input_active.set(false);
        self.queue_focus_return();
    }

    /// Moves keyboard focus into chrome on purpose for host-driven navigation
    /// (`ShellView::FocusNative`, `shell_view.cpp:1663-1690`).
    #[cfg(feature = "embed-shell")]
    pub(super) fn enter_keyboard_chrome(&self, target_hwnd: Option<HWND>) {
        self.sync_focus_surfaces();
        self.page_target.set(None);
        self.pending.set(None);
        self.pending_popup_focus.set(None);
        self.text_input_active.set(false);
        self.focus.borrow_mut().enter(FocusOwner::KeyboardChrome);
        self.note_keyboard_in_chrome();
        if let Some(hwnd) = target_hwnd
            && !hwnd.is_invalid()
            // SAFETY: Visibility and enabled state are read-only checks on this UI thread.
            && unsafe { IsWindowVisible(hwnd) }.as_bool()
            // SAFETY: As above.
            && unsafe { IsWindowEnabled(hwnd) }.as_bool()
        {
            // SAFETY: Host-requested native focus targets a visible, enabled chrome surface.
            let _previous = unsafe { SetFocus(Some(hwnd)) };
        }
    }

    /// Forwards an unhandled chrome keydown message to Chromium at most once
    /// (`NativeInput::ForwardUnhandledKey`, `native_input.cpp:406-427`).
    #[cfg(feature = "embed-shell")]
    pub(super) fn forward_unhandled_key(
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

    pub(super) fn address_focus_generation(&self, check_eligibility: bool) -> Option<u64> {
        if check_eligibility {
            // SAFETY: These are read-only queries on the native UI thread.
            let foreground = unsafe { GetForegroundWindow() };
            // SAFETY: A null capture handle is valid and means capture is clear.
            let captured = unsafe { GetCapture() };
            if !self.presented.get()
                || self.composing.get()
                || self.size_move.get()
                || self.menu_loop.get()
                || self.grabbing_popups.get() != 0
                || !captured.is_invalid()
                || !route(foreground).is_some_and(|route| route.owner.id == self.id)
            {
                return None;
            }
            if [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
                .into_iter()
                .any(|key| {
                    // SAFETY: Each key is a Win32 mouse-button virtual key.
                    (unsafe { GetKeyState(i32::from(key.0)) }) < 0
                })
            {
                return None;
            }
        }
        Some(self.interaction.get())
    }

    fn sync_focus_surfaces(&self) {
        let mut focus = self.focus.borrow_mut();
        focus.set_surface(FocusSurface::SidebarReveal, self.retracting_sidebar.get());
        focus.set_surface(FocusSurface::ToolbarReveal, self.retracting_toolbar.get());
        #[cfg(feature = "embed-shell")]
        if let Ok(slot) = self.snapshot.try_borrow()
            && let Some(snap) = slot.as_ref().and_then(|snap| snap.try_borrow().ok())
        {
            focus.set_surface(
                FocusSurface::Menu,
                self.grabbing_popups.get() != 0 || snap.menu_id.is_some(),
            );
            focus.set_surface(FocusSurface::Search, snap.command_bar_open);
            focus.set_surface(
                FocusSurface::Library,
                snap.library_open || self.retracting_library.get(),
            );
            focus.set_surface(FocusSurface::Editor, snap.editor_open);
            focus.set_surface(FocusSurface::Modal, snap.modal_open);
        } else {
            focus.set_surface(FocusSurface::Menu, self.grabbing_popups.get() != 0);
        }
        #[cfg(not(feature = "embed-shell"))]
        focus.set_surface(FocusSurface::Menu, self.grabbing_popups.get() != 0);
    }

    fn space_creation_active(&self) -> bool {
        #[cfg(feature = "embed-shell")]
        if let Ok(slot) = self.snapshot.try_borrow()
            && let Some(snap) = slot.as_ref().and_then(|snap| snap.try_borrow().ok())
        {
            return snap.layout.sidebar_creating_space;
        }
        #[cfg(not(feature = "embed-shell"))]
        let _ = self;
        false
    }

    fn host_focus(&self, target: HWND) -> Option<HWND> {
        if target.is_invalid() {
            return None;
        }
        let in_frame = target == self.frame
            // SAFETY: `frame` and `target` are HWND values checked on this UI thread.
            || unsafe { IsChild(self.frame, target) }.as_bool();
        if !in_frame {
            return None;
        }
        route(target)
            .is_some_and(|route| route.owner.id == self.id && route.surface.is_none())
            .then_some(target)
    }

    fn valid_host_target(&self, target: HWND) -> bool {
        if self.host_focus(target).is_none() {
            return false;
        }
        // SAFETY: Visibility query accepts an owned HWND value directly.
        let visible = unsafe { IsWindowVisible(target) }.as_bool();
        // SAFETY: Enabled query accepts an owned HWND value directly.
        visible && unsafe { IsWindowEnabled(target) }.as_bool()
    }

    fn resolve_restore_target(&self) -> Option<HWND> {
        let saved = self.page_target.get()?;
        if self.valid_host_target(saved) {
            return Some(saved);
        }
        if self.valid_host_target(self.frame) {
            self.page_target.set(Some(self.frame));
            return Some(self.frame);
        }
        None
    }

    fn reset_focus(&self) {
        self.page_target.set(None);
        self.pending.set(None);
        #[cfg(feature = "embed-shell")]
        self.pending_popup_focus.set(None);
        self.text_input_active.set(false);
        self.focus.borrow_mut().enter(FocusOwner::Page);
    }

    fn ownership_allows_return(&self, focus: &FocusOwnership, expected_gen: u64) -> bool {
        if focus.can_return(expected_gen) {
            return true;
        }
        // `FocusOwner::Text` stays until return checks whether an editor still holds text
        // (`shell_view.cpp:2836-2858`), instead of reclassifying as `PointerChrome`.
        self.active.get()
            && !self.text_input_active.get()
            && expected_gen == focus.generation()
            && focus.owner() == FocusOwner::Text
    }

    pub(super) fn queue_focus_return(&self) {
        self.sync_focus_surfaces();
        if self.pending.get().is_some() {
            return;
        }
        let focus = self.focus.borrow();
        if !self.ownership_allows_return(&focus, focus.generation()) {
            return;
        }
        drop(focus);
        let Some(target) = self.resolve_restore_target() else {
            return;
        };
        if !self.can_restore(target) {
            return;
        }
        let Some(message) =
            ROUTER.with_borrow(|router| router.hooks.as_ref().map(|hooks| hooks.return_message))
        else {
            return;
        };
        let focus = self.focus.borrow();
        self.pending.set(Some(FocusReturn {
            generation: focus.generation(),
            surface_generation: focus.surface_generation(),
        }));
        // SAFETY: The frame is registered and the queue payload consists of an opaque shell ID.
        if unsafe {
            PostMessageW(
                Some(self.frame),
                message,
                WPARAM(self.id.value()),
                LPARAM(0),
            )
        }
        .is_err()
        {
            self.pending.set(None);
        }
    }

    fn finish_focus_return(&self) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        self.sync_focus_surfaces();
        let focus = self.focus.borrow();
        if pending.generation != focus.generation() {
            drop(focus);
            self.queue_focus_return();
            return;
        }
        if !self.ownership_allows_return(&focus, pending.generation)
            || focus.surface_generation() != pending.surface_generation
        {
            return;
        }
        drop(focus);
        let Some(target) = self.resolve_restore_target() else {
            return;
        };
        if !self.can_restore(target) {
            return;
        }
        self.returning_focus.set(true);
        let _reset = ResetBool(&self.returning_focus);
        if let Some(HostFocus { context, callback }) = self.host_focus {
            crate::reentrancy::host_call_without_app(|| {
                // SAFETY: This posted frame message is scoped to the live, presented instance.
                // No registry or GPUI state is borrowed while the browser restores page focus.
                unsafe { callback(context) };
            });
        } else {
            // SAFETY: The spike target is a visible, enabled page descendant on the UI thread.
            let _previous = unsafe { SetFocus(Some(target)) };
        }
    }

    fn try_return_focus_keyboard(&self) {
        self.sync_focus_surfaces();
        let Some(target) = self.resolve_restore_target() else {
            return;
        };
        if !self.can_restore_with_mode(target, true) {
            return;
        }
        self.set_focus_returning(target);
    }

    fn can_restore(&self, target: HWND) -> bool {
        self.can_restore_with_mode(target, false)
    }

    fn can_restore_with_mode(&self, target: HWND, keyboard: bool) -> bool {
        if !self.presented.get()
            || self.size_move.get()
            || self.menu_loop.get()
            || self.composing.get()
            || self.pointer_down.get()
        {
            return false;
        }
        let focus = self.focus.borrow();
        if !self.ownership_allows_return(&focus, focus.generation()) {
            return false;
        }
        let owner = focus.owner();
        drop(focus);
        // SAFETY: These queries read the current foreground and UI-thread focus.
        let foreground = unsafe { GetForegroundWindow() };
        // SAFETY: The focus can be null and route() handles it.
        let current = unsafe { GetFocus() };
        if current == target
            || !route(foreground).is_some_and(|route| route.owner.id == self.id)
            || !route(current)
                .is_some_and(|route| route.owner.id == self.id && route.surface.is_some())
        {
            return false;
        }
        if !self.valid_host_target(target) {
            return false;
        }
        // SAFETY: The no-capture and physical button checks read this UI thread's input state.
        let captured = unsafe { GetCapture() };
        if !captured.is_invalid()
            || [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
                .iter()
                .any(|key| {
                    // SAFETY: Each virtual key is a fixed Win32 mouse-button code.
                    let state = unsafe { GetKeyState(i32::from(key.0)) };
                    state < 0
                })
        {
            return false;
        }
        // Only an active `PointerChrome` loan defers focus return while the cursor stays
        // over chrome (`shell_view.cpp:2826`). Leaving text or keyboard returns proceed at once.
        if keyboard || owner != FocusOwner::PointerChrome {
            return true;
        }
        let mut cursor = POINT::default();
        // SAFETY: The cursor position slot is writable.
        if unsafe { GetCursorPos(&raw mut cursor) }.is_err() {
            return false;
        }
        // SAFETY: GetCursorPos produced a screen-space point.
        let hover = unsafe { WindowFromPoint(cursor) };
        // Hidden-surface escape (`shell_view.cpp:2826-2833`): if `current` is an
        // already-hidden chrome child, return focus even when the cursor sits on chrome.
        // SAFETY: Visibility check accepts an owned HWND value directly.
        let current_visible = unsafe { IsWindowVisible(current) }.as_bool();
        !(current_visible
            && route(hover)
                .is_some_and(|route| route.owner.id == self.id && route.surface.is_some()))
    }
}

struct ResetBool<'a>(&'a Cell<bool>);

impl Drop for ResetBool<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

enum InputEvent {
    Press,
    #[cfg(feature = "embed-shell")]
    NcPress,
    Navigate,
    ImeStart,
    ImeEnd,
    Interaction,
    PointerMove,
    PointerRelease,
    PointerLeave,
    #[cfg(feature = "embed-shell")]
    Wheel,
}

#[cfg(feature = "embed-shell")]
fn keystroke_matches_msg(keystroke: &gpui::Keystroke, msg: &MSG) -> bool {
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

fn dispatch_removed(message: &mut MSG) {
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
        #[cfg(feature = "embed-shell")]
        WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN | WM_NCMBUTTONDOWN | WM_NCXBUTTONDOWN
        | WM_NCPOINTERDOWN => InputEvent::NcPress,
        #[cfg(not(feature = "embed-shell"))]
        WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN | WM_NCMBUTTONDOWN | WM_NCXBUTTONDOWN
        | WM_NCPOINTERDOWN => InputEvent::Interaction,
        WM_KEYDOWN | WM_SYSKEYDOWN => InputEvent::Interaction,
        WM_LBUTTONUP
        | WM_RBUTTONUP
        | WM_MBUTTONUP
        | WM_XBUTTONUP
        | WM_POINTERUP
        | WM_POINTERCAPTURECHANGED => InputEvent::PointerRelease,
        WM_MOUSEMOVE | WM_NCMOUSEMOVE => InputEvent::PointerMove,
        WM_MOUSELEAVE | WM_NCMOUSELEAVE => InputEvent::PointerLeave,
        #[cfg(feature = "embed-shell")]
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL | WM_POINTERWHEEL | WM_POINTERHWHEEL => InputEvent::Wheel,
        _ => return,
    };
    #[cfg(feature = "embed-shell")]
    let started = crate::stats::ui_stats_enabled().then(std::time::Instant::now);
    let Some(Route { owner, surface }) = route(message.hwnd) else {
        return;
    };
    #[cfg(feature = "embed-shell")]
    let _timing = started.map(|started| crate::stats::InputTiming {
        shell: owner.id,
        started,
        hover: false,
    });
    let is_key_down = matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN);
    if is_key_down {
        owner.record_key_down(*message);
        #[cfg(feature = "embed-shell")]
        owner.library_press.set(false);
    }
    #[cfg(feature = "embed-shell")]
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
    #[cfg(feature = "embed-shell")]
    if matches!(event, InputEvent::Press | InputEvent::NcPress)
        && surface != Some(SurfaceKind::GrabbingPopup)
        && owner.command_bar_open()
    {
        crate::spike::dismiss_command_bar_from_input(owner.id);
    }
    // The Library closes the same way. Its own window routes as a chrome
    // surface, so the press is told apart by HWND (`shell_view.cpp:1400`).
    #[cfg(feature = "embed-shell")]
    if matches!(event, InputEvent::Press | InputEvent::NcPress)
        && surface != Some(SurfaceKind::GrabbingPopup)
    {
        let dismisses =
            owner.library_shown() && crate::spike::library_hwnd(owner.id) != Some(message.hwnd);
        owner.library_press.set(dismisses);
        if dismisses {
            crate::spike::dismiss_library_from_input(owner.id);
        }
    }
    #[cfg(feature = "embed-shell")]
    if matches!(event, InputEvent::Press | InputEvent::NcPress)
        && surface != Some(SurfaceKind::GrabbingPopup)
        && owner.switcher_keys.replace(false)
    {
        crate::spike::dismiss_tab_switcher_from_input(owner.id);
    }

    #[cfg(feature = "embed-shell")]
    if matches!(
        event,
        InputEvent::Press | InputEvent::NcPress | InputEvent::Wheel
    ) && surface != Some(SurfaceKind::GrabbingPopup)
        && let Some(serial) = owner.folder_menu_serial()
        && owner.has_visible_grabbing_popup()
    {
        crate::spike::dismiss_folder_menu_from_input(owner.id, serial);
    }

    match (event, surface) {
        (InputEvent::Press, Some(SurfaceKind::Chrome)) => {
            owner.note_interaction();
            owner.pointer_down.set(true);
            #[cfg(feature = "embed-shell")]
            if owner
                .chrome_text_hwnd
                .get()
                .is_some_and(|hwnd| hwnd != message.hwnd)
                && let Some(rename) = owner.inline_rename_id()
            {
                crate::spike::cancel_inline_rename_from_chrome(owner.id, rename);
            }
            #[cfg(feature = "embed-shell")]
            if owner.space_creation_active()
                && owner
                    .chrome_text_hwnd
                    .get()
                    .is_some_and(|hwnd| hwnd != message.hwnd)
            {
                crate::spike::leave_space_creation_from_input(owner.id);
            }
            #[cfg(feature = "embed-shell")]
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
            #[cfg(feature = "embed-shell")]
            if let Some(menu_id) = owner.open_menu_id() {
                owner.queue_menu_dismiss(PendingMenuDismiss {
                    id: menu_id,
                    scroll: None,
                });
            }
        }
        (InputEvent::Press, None) => {
            owner.note_interaction();
            #[cfg(feature = "embed-shell")]
            if owner.text_input_active.get() {
                crate::spike::cancel_inline_rename_from_input(owner.id);
            }
            // Also while one of the form's popups has the keyboard: closing it
            // must not take the keyboard back from the page.
            #[cfg(feature = "embed-shell")]
            if owner.space_creation_active() {
                crate::spike::leave_space_creation_from_input(owner.id);
            }
            // Only chrome presses hold reveals and focus returns open
            // (`shell_view.cpp:2183`). A page press's release can land on a
            // window this hook never routes, such as a page's own popup, and
            // would leave the compact top strip stuck open.
            #[cfg(feature = "embed-shell")]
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
        #[cfg(feature = "embed-shell")]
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
                    #[cfg(feature = "embed-shell")]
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
        (InputEvent::PointerMove, _) => {
            owner.queue_focus_return();
            owner.queue_hover_refresh();
        }
        (InputEvent::PointerRelease, _) => {
            owner.pointer_down.set(false);
            owner.queue_focus_return();
            owner.queue_hover_refresh();
        }
        (InputEvent::PointerLeave, _) => {
            owner.queue_hover_refresh();
        }
        #[cfg(feature = "embed-shell")]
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
        #[cfg(feature = "embed-shell")]
        (InputEvent::Wheel, _) => {
            let over_popup = point_over_grabbing_popup(message.pt);
            if !over_popup && owner.command_bar_open() {
                crate::spike::dismiss_address_edit_menu_from_input(owner.id);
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

#[cfg(feature = "embed-shell")]
fn point_over_grabbing_popup(screen: POINT) -> bool {
    // SAFETY: `screen` holds screen coordinates from a pointer/wheel message.
    let under = unsafe { WindowFromPoint(screen) };
    route(under).is_some_and(|r| r.surface == Some(SurfaceKind::GrabbingPopup))
}

#[cfg(feature = "embed-shell")]
fn try_handle_switcher_key(message: &MSG) -> bool {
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
        crate::spike::move_tab_switcher_from_input(id, delta);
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
        crate::spike::accept_tab_switcher_from_input(id);
        return true;
    }
    if key_down && matches!(vk, VK_ESCAPE | VK_F6) {
        owner.switcher_keys.set(false);
        owner.queue_focus_return();
        let id = owner.id;
        drop(owner);
        crate::spike::dismiss_tab_switcher_from_input(id);
        return true;
    }
    if key_down && matches!(vk, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) {
        let id = owner.id;
        drop(owner);
        let columns =
            i32::try_from(crate::spike::switcher_columns_for_input(id).max(1)).unwrap_or(i32::MAX);
        let delta = match vk {
            VK_LEFT => -1,
            VK_RIGHT => 1,
            VK_UP => -columns,
            _ => columns,
        };
        crate::spike::move_tab_switcher_from_input(id, delta);
        return true;
    }
    false
}

unsafe extern "system" fn removed_message(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && wparam.0 == PM_REMOVE.0 as usize && lparam.0 != 0 {
        // SAFETY: WH_GETMESSAGE passes a writable LPMSG for this nonnegative notification.
        let message = unsafe { &mut *(lparam.0 as *mut MSG) };
        #[cfg(feature = "embed-shell")]
        if try_handle_switcher_key(message) || glance_prompt::try_handle_key(message) {
            message.message = WM_NULL;
            // SAFETY: Forward the consumed native shortcut as WM_NULL.
            return unsafe { CallNextHookEx(None, code, wparam, lparam) };
        }
        #[cfg(feature = "embed-shell")]
        if message.message == WM_KEYDOWN
            && message.wParam.0 == usize::from(VK_ESCAPE.0)
            && let Some(Route { owner, .. }) = route(message.hwnd)
            && owner.text_input_active.get()
            && !owner.composing.get()
            && !owner.has_grabbing_popup()
            && crate::spike::try_cancel_inline_rename_key(owner.id)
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
            && let Some(app) = crate::runtime::attached_app()
            && app.try_update(|_| ()).is_some()
        {
            let msg = message.message;
            let wp = message.wParam.0;
            let lp = message.lParam.0;
            let shell_id = owner.id;
            drop(owner);
            if app.pre_translate_win32_message(hwnd, msg, wp, lp) {
                message.message = WM_NULL;
                crate::spike::flush_reentrant_tasks(shell_id);
            }
        }
    }
    // SAFETY: The notification is forwarded to the next hook.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn is_popup_focus_return(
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

unsafe extern "system" fn focus_changed(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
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
            #[cfg(feature = "embed-shell")]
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

/// Whether a frame message is one of the presentation changes after which
/// KryptonUI restacks its chrome (`native_frame.cpp:360-366`).
#[cfg(feature = "embed-shell")]
fn frame_presentation_changed(message: u32, lparam: LPARAM) -> bool {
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

unsafe extern "system" fn frame_proc(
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
    #[cfg(feature = "embed-shell")]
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
            if let Some(app) = crate::runtime::attached_app() {
                crate::reentrancy::flush_if_pending(&app);
            }
        } else if let Some(app) = crate::runtime::attached_app() {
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
        if let Some(app) = crate::runtime::attached_app() {
            crate::reentrancy::flush_from_wake(&app, hwnd);
        } else {
            clear_drain_wake();
        }
        return LRESULT(0);
    }
    if hover_message == Some(message) {
        if let Some(owner) = owner.filter(|owner| owner.id.value() == wparam.0) {
            owner.hover_refresh_queued.set(false);
            #[cfg(feature = "embed-shell")]
            crate::spike::trigger_hover_refresh(owner.id);
        }
        return LRESULT(0);
    }
    #[cfg(feature = "embed-shell")]
    if popup_focus_message == Some(message) {
        if let Some(owner) = owner.filter(|owner| owner.id.value() == wparam.0) {
            owner.popup_focus_queued.set(false);
            owner.finish_popup_text_focus();
        }
        return LRESULT(0);
    }
    #[cfg(feature = "embed-shell")]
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
                    crate::spike::dismiss_menu_from_input(owner.id, pending.id);
                }
            }
        }
        return LRESULT(0);
    }
    #[cfg(feature = "embed-shell")]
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
                crate::spike::refresh_titlebar_from_frame(owner.id);
                if frame_presentation_changed(message, lparam) {
                    if message == WM_WINDOWPOSCHANGED {
                        crate::spike::open_surfaces_with_frame(owner.id);
                    }
                    crate::spike::restack_surfaces(owner.id);
                }
            }
        }
        // Showing the frame can bring new page or caption children above the
        // chrome (`native_frame.cpp:360-366`), and a new page child window
        // starts at the top of the sibling order.
        WM_SHOWWINDOW if wparam.0 != 0 => {
            if let Some(owner) = &owner {
                crate::spike::open_surfaces_with_frame(owner.id);
                crate::spike::restack_surfaces(owner.id);
            }
        }
        WM_PARENTNOTIFY if wparam.0 & 0xFFFF == WM_CREATE as usize => {
            if let Some(owner) = &owner {
                crate::spike::restack_surfaces(owner.id);
            }
        }
        _ => {}
    }
    if let Some(owner) = owner {
        #[cfg(feature = "embed-shell")]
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
                    #[cfg(feature = "embed-shell")]
                    owner.sdk_move_size.set(false);
                    owner.composing.set(false);
                    owner.last_key.set(None);
                    owner.key_forwarded.set(false);
                    owner.reset_focus();
                    #[cfg(feature = "embed-shell")]
                    if owner.switcher_keys.replace(false) {
                        crate::spike::dismiss_tab_switcher_from_input(owner.id);
                    }
                    #[cfg(feature = "embed-shell")]
                    if let Some(menu_id) = owner.open_menu_id() {
                        crate::spike::dismiss_menu_from_input(owner.id, menu_id);
                    }
                }
                owner.queue_hover_refresh();
            }
            WM_ENTERSIZEMOVE | WM_ENTERMENULOOP | WM_EXITSIZEMOVE | WM_EXITMENULOOP => {
                #[cfg(feature = "embed-shell")]
                let was_in_loop = owner.size_move.get() || owner.menu_loop.get();
                match message {
                    WM_ENTERSIZEMOVE => owner.size_move.set(true),
                    WM_ENTERMENULOOP => owner.menu_loop.set(true),
                    WM_EXITSIZEMOVE => owner.size_move.set(false),
                    _ => owner.menu_loop.set(false),
                }
                // `NativeFrame::ObserveFrameLoop` (`native_frame.cpp:255-261`,
                // `shell_view.cpp:354-360`).
                #[cfg(feature = "embed-shell")]
                if (owner.size_move.get() || owner.menu_loop.get()) != was_in_loop {
                    crate::spike::on_frame_loop_changed(owner.id);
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

#[cfg(feature = "embed-shell")]
impl InputState {
    pub(super) fn window_activation(&self) -> Option<bool> {
        self.window_activation.get()
    }

    /// An HWND must belong to this shell all the way back to the browser frame.
    /// In particular, a popup owned by a separate tool window does not qualify.
    fn owns_activation_target(&self, mut hwnd: HWND) -> bool {
        while hwnd != self.frame {
            let registered = ROUTER.with_borrow(|router| {
                router.surfaces.get(&hwnd.into()).is_some_and(|surface| {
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

    fn observe_window_activation(&self, message: u32, wparam: WPARAM, lparam: LPARAM) {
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
            crate::spike::queue_window_activation(self.id);
        }
    }
}

#[cfg(feature = "embed-shell")]
pub(super) fn trace_boost_popup(hwnd: HWND, serial: Option<u32>) {
    let tracked = ROUTER.with_borrow_mut(|router| {
        let Some(surface) = router.surfaces.get_mut(&hwnd.into()) else {
            return false;
        };
        surface.boost_serial = serial;
        true
    });
    if let Some(serial) = serial {
        log::info!(target: "krypton_ui::popup_lifecycle",
            "boost: serial {serial} native popup hwnd={:#x}, tracked={tracked}", hwnd.0.addr());
    }
}

#[cfg(feature = "embed-shell")]
fn trace_boost_surface_message(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) {
    if !matches!(
        message,
        WM_SHOWWINDOW | WM_ACTIVATE | WM_CLOSE | WM_NCDESTROY
    ) {
        return;
    }
    let serial = ROUTER.with_borrow(|router| router.surfaces.get(&hwnd.into())?.boost_serial);
    let Some(serial) = serial else { return };
    let hwnd = hwnd.0.addr();
    match message {
        WM_SHOWWINDOW => {
            log::info!(target: "krypton_ui::popup_lifecycle",
                "boost: serial {serial} hwnd={hwnd:#x} native shown={}, reason={}", wparam.0 != 0, lparam.0);
        }
        WM_ACTIVATE => {
            log::info!(target: "krypton_ui::popup_lifecycle",
                "boost: serial {serial} hwnd={hwnd:#x} native active={}, peer={:#x}",
                wparam.0 & 0xffff != 0, lparam.0);
        }
        WM_CLOSE => {
            log::info!(target: "krypton_ui::popup_lifecycle", "boost: serial {serial} hwnd={hwnd:#x} native close");
        }
        WM_NCDESTROY => {
            log::info!(target: "krypton_ui::popup_lifecycle", "boost: serial {serial} hwnd={hwnd:#x} native destroy");
        }
        _ => {}
    }
}

unsafe extern "system" fn surface_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    #[cfg(feature = "embed-shell")]
    {
        trace_boost_surface_message(hwnd, message, wparam, lparam);
        if matches!(message, WM_ACTIVATE | WM_ACTIVATEAPP)
            && let Some(Route {
                owner,
                surface: Some(SurfaceKind::GrabbingPopup),
            }) = route(hwnd)
            && owner.owns_activation_target(hwnd)
        {
            owner.observe_window_activation(message, wparam, lparam);
        }
    }
    match message {
        // Move and resize areas under a chrome surface belong to the frame
        // (`NativeFrame::IslandProcedure`, `native_frame.cpp:381-387`). A child
        // must never answer HTCAPTION itself, or Windows moves the child.
        #[cfg(feature = "embed-shell")]
        WM_NCHITTEST => {
            if let Some(Route {
                owner,
                surface: Some(SurfaceKind::Chrome),
            }) = route(hwnd)
                && (frame_hit(&owner, lparam).is_some_and(|hit| hit != FrameHit::Client)
                    || beside_library(&owner, hwnd, lparam))
            {
                return LRESULT(isize::try_from(HTTRANSPARENT).unwrap_or(-1));
            }
        }
        #[cfg(feature = "embed-shell")]
        WM_SHOWWINDOW if lparam.0 == 0 => {
            if let Some(Route {
                owner,
                surface: Some(SurfaceKind::GrabbingPopup),
            }) = route(hwnd)
            {
                let shown = wparam.0 != 0;
                owner.set_popup_visible(hwnd, shown);
                if shown {
                    owner.queue_popup_focus(hwnd);
                }
            }
        }
        WM_NCDESTROY => {
            #[cfg(feature = "embed-shell")]
            let owner_id = route(hwnd).and_then(|route| {
                (route.surface == Some(SurfaceKind::GrabbingPopup)).then_some(route.owner.id)
            });
            remove_surface(hwnd, None);
            #[cfg(feature = "embed-shell")]
            if let Some(id) = owner_id {
                crate::spike::on_popup_destroyed(id, hwnd);
            }
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            if let Some(Route { owner, .. }) = route(hwnd) {
                owner.pointer_down.set(false);
                owner.queue_focus_return();
                owner.queue_hover_refresh();
            }
        }
        WM_MOUSELEAVE | WM_NCMOUSELEAVE => {
            if let Some(Route { owner, .. }) = route(hwnd) {
                owner.queue_hover_refresh();
            }
        }
        _ => {}
    }
    // SAFETY: All other behavior belongs to GPUI's window procedure.
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN)
        && let Some(Route { owner, .. }) = route(hwnd)
    {
        crate::spike::flush_reentrant_tasks(owner.id);
    }
    result
}
