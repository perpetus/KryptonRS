//! Windows frame registration and routing to the selected shell.
#![expect(unsafe_code, reason = "Win32 input integration on the host UI thread")]

use crate::registry::ShellId;
use crate::{
    input::{HostFocus, InputState, SurfaceKind, surfaces::SurfaceRegistry},
    platform::window_key,
};
pub(crate) use flyout_press::set_target as set_flyout_light_dismiss;
use frame::{FrameMetrics, frame_proc, refresh_frame_metrics};
pub(crate) use frame::{frame_inside_resize_border, set_frame_caption_buttons};
use hooks::{Hook, HookPair, ResetBool};
use kr_core::core::geometry::Rect;
use kr_core::model::focus_ownership::FocusOwner;
use std::cell::Cell;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::rc::Weak;
use std::time::{Duration, Instant};
use std::{io, mem::ManuallyDrop};

pub(crate) use surface::{SurfaceRegistration, trace_boost_popup};
pub(crate) use wake::{FrameWake, arm_drain_timer, clear_drain_wake, post_drain_wake};
use windows::Win32::{
    Foundation::{HWND, POINT},
    UI::{
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{
            GetCapture, GetFocus, GetKeyState, SetActiveWindow, SetFocus, VK_CONTROL, VK_ESCAPE,
            VK_F6, VK_LBUTTON, VK_MBUTTON, VK_MENU, VK_RBUTTON, VK_XBUTTON1, VK_XBUTTON2,
        },
        Shell::{RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GA_PARENT, GA_ROOT, GW_OWNER, GetAncestor, GetForegroundWindow, GetWindow,
            IsWindowVisible, MSG, USER_DEFAULT_SCREEN_DPI, UnhookWindowsHookEx, WM_KEYDOWN,
        },
    },
};

mod download_drag;
mod flyout_press;
mod focus;
mod frame;
mod glance_prompt;
mod hooks;
mod popup_follow;
mod surface;
mod surface_hook;
mod wake;

pub(crate) const FRAME_SUBCLASS: usize = 1;

thread_local! {
    // Native hook ownership is released when the last frame unregisters.
    static ROUTER: RefCell<ManuallyDrop<Router>> = RefCell::new(ManuallyDrop::new(Router::default()));
    static MOVED_OVER: RefCell<Option<MovedOver>> = const { RefCell::new(None) };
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
    surfaces: SurfaceRegistry,
    flyout_order: u64,
}

impl Drop for Hook {
    fn drop(&mut self) {
        // SAFETY: The hook was installed on this thread and is released once.
        let _unhooked = unsafe { UnhookWindowsHookEx(self.0) };
    }
}

#[derive(Default)]
struct Frame {
    registered: usize,
    presented: Weak<InputState>,
    identity: Rc<()>,
    metrics: FrameMetrics,
    caption_buttons: [Rect; 2],
    /// Where its client area was when its open popups were last placed.
    popups_from: Option<POINT>,
}

pub(crate) fn queue_hover_refresh_by_frame(frame: HWND, id: ShellId) {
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

pub(crate) fn set_sdk_move_size_by_frame(frame: HWND, id: ShellId, active: bool) {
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
        crate::shell::chrome::on_frame_loop_changed(id);
        owner.queue_hover_refresh();
        if !active {
            owner.queue_focus_return();
        }
    }
}

struct Route {
    pub(crate) owner: Rc<InputState>,
    pub(crate) surface: Option<SurfaceKind>,
}

pub(crate) struct InputRegistration {
    state: Rc<InputState>,
}

impl InputRegistration {
    pub(crate) fn new(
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
        refresh_frame_metrics(frame);
        Ok(Self {
            state: Rc::new(InputState::new(id, frame, frame_identity, host_focus)),
        })
    }

    pub(crate) fn state(&self) -> &Rc<InputState> {
        &self.state
    }

    /// Returns the previously selected profile when the caller presents another.
    pub(crate) fn present(&self, presented: bool) -> Option<ShellId> {
        let state = &self.state;
        if state.presented.get() == presented {
            return None;
        }
        state.reset_presentation(presented);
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
                    prior.reset_presentation(false);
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

pub(crate) fn remove_idle_hooks() {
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

impl Router {
    /// A registration can claim a hidden window without routing it to the
    /// currently presented shell. That claim must still stop the ancestry walk.
    fn registered_route(&self, hwnd: HWND) -> Option<(&Weak<InputState>, Option<SurfaceKind>)> {
        if let Some(surface) = self.surfaces.get(window_key(hwnd)) {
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

/// A window that got a move and is no registered one, such as a page.
struct MovedOver {
    hwnd: HWND,
    owner: Option<(Weak<InputState>, Option<SurfaceKind>)>,
    found: Instant,
}

/// The route of a pointer move. Moves come in bursts to one page, so the walk
/// up from it is made ten times a second at most. A press or a key always
/// walks, because a page can change its browser window.
fn route_move(hwnd: HWND) -> Option<Route> {
    const HOLDS_FOR: Duration = Duration::from_millis(100);
    if let RegisteredRoute::Claimed(route) = registered_route(hwnd) {
        return route;
    }
    let known = MOVED_OVER.with_borrow(|moved| {
        moved
            .as_ref()
            .filter(|moved| moved.hwnd == hwnd && moved.found.elapsed() < HOLDS_FOR)
            .map(|moved| {
                let (owner, surface) = moved.owner.as_ref()?;
                let owner = owner.upgrade().filter(|owner| owner.presented.get())?;
                Some(Route {
                    owner,
                    surface: *surface,
                })
            })
    });
    if let Some(route) = known {
        return route;
    }
    let route = route(hwnd);
    MOVED_OVER.replace(Some(MovedOver {
        hwnd,
        owner: route
            .as_ref()
            .map(|route| (Rc::downgrade(&route.owner), route.surface)),
        found: Instant::now(),
    }));
    route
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

impl Drop for ResetBool<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}
pub(crate) type NativeKeyEvent = MSG;
pub(crate) type NativePoint = POINT;

pub(crate) fn address_focus_allowed(owner: &InputState) -> bool {
    // SAFETY: These are read-only queries on the native UI thread.
    let foreground = unsafe { GetForegroundWindow() };
    // SAFETY: A null capture handle is valid and means capture is clear.
    let captured = unsafe { GetCapture() };
    if !owner.presented.get()
        || owner.composing.get()
        || owner.size_move.get()
        || owner.menu_loop.get()
        || owner.grabbing_popups.get() != 0
        || !captured.is_invalid()
        || !route(foreground).is_some_and(|route| route.owner.id == owner.id)
    {
        return false;
    }
    ![VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
        .into_iter()
        // SAFETY: Each key is a Win32 mouse-button virtual key.
        .any(|key| unsafe { GetKeyState(i32::from(key.0)) } < 0)
}

pub(crate) fn keyboard_in_chrome(id: ShellId) -> bool {
    // SAFETY: Read-only focus query on this UI thread.
    route(unsafe { GetFocus() })
        .is_some_and(|route| route.owner.id == id && route.surface == Some(SurfaceKind::Chrome))
}

/// Offers the native drag source for this registered shell.
#[expect(
    clippy::unnecessary_wraps,
    reason = "the other backends can lack a native drag source"
)]
pub(crate) fn download_file_drag(
    state: &Rc<InputState>,
    source: HWND,
) -> Option<gpui::ExternalFileDrag> {
    Some(state.download_file_drag(source))
}

pub(crate) fn current_focus() -> HWND {
    // SAFETY: Read-only focus query on the host UI thread.
    unsafe { GetFocus() }
}
