//! Input for the chrome on a browser window's Wayland surface.
//!
//! The compositor reports the pointer over all of a browser window's surfaces,
//! and the keyboard belongs to the window as a whole. This module decides which
//! shell and surface an event is for, and whether the page or the chrome gets
//! the keys.

use std::{
    cell::RefCell,
    collections::HashMap,
    mem::ManuallyDrop,
    num::NonZeroIsize,
    rc::{Rc, Weak},
};

use crate::{
    input::{HostFocus, InputState, SurfaceKind, surfaces::SurfaceRegistry},
    registry::ShellId,
};

use super::{NativeWindow, pointer, runtime};

mod activation;
mod flyout_press;
mod keyboard;
mod keys;
mod menu_dismiss;
mod press;
mod surface;
mod wake;
mod window_keys;

pub(crate) use flyout_press::set_target as set_flyout_light_dismiss;
pub(super) use keys::keystroke;
pub(super) use press::{Press, pointer_changed};
pub(super) use surface::forget_closed_surfaces;
pub(crate) use surface::{SurfaceRegistration, trace_boost_popup};
pub(crate) use wake::{FrameWake, arm_drain_timer, clear_drain_wake, post_drain_wake};
pub(super) use window_keys::window_key;

pub(crate) type NativePoint = super::NativePoint;
pub(crate) type NativeKeyEvent = ();

thread_local! {
    // Flyout targets can hold GPUI objects. Every surface unregisters before the
    // application stops, and none may be released after it.
    static ROUTER: RefCell<ManuallyDrop<Router>> = RefCell::new(ManuallyDrop::new(Router::default()));
}

#[derive(Default)]
struct Router {
    frames: HashMap<ShellId, Frame>,
    surfaces: SurfaceRegistry,
    flyout_order: u64,
}

/// What one shell adds to its shared input state.
struct Frame {
    state: Weak<InputState>,
    /// Open popups that take the keyboard, the latest last.
    popups: Vec<NativeWindow>,
    /// The popup that holds the active text editor.
    text_popup: Option<NativeWindow>,
    /// The chrome surface that had the keyboard before the first popup opened.
    before_popups: Option<NativeWindow>,
}

/// The shell and surface behind one of the module's windows.
struct Route {
    owner: Rc<InputState>,
    surface: SurfaceKind,
}

fn route(window: NativeWindow) -> Option<Route> {
    ROUTER.with_borrow(|router| {
        let surface = router.surfaces.get(window)?;
        Some(Route {
            owner: surface.owner.upgrade()?,
            surface: surface.kind,
        })
    })
}

/// The live input state of a shell that is on screen.
fn presented(id: ShellId) -> Option<Rc<InputState>> {
    ROUTER
        .with_borrow(|router| router.frames.get(&id)?.state.upgrade())
        .filter(|state| state.is_presented())
}

/// The shell on screen in a browser window. Several Spaces can share one.
pub(super) fn presented_in(toplevel: NonZeroIsize) -> Option<Rc<InputState>> {
    ROUTER.with_borrow(|router| find_presented(router, toplevel, None))
}

fn find_presented(
    router: &Router,
    toplevel: NonZeroIsize,
    except: Option<ShellId>,
) -> Option<Rc<InputState>> {
    router
        .frames
        .iter()
        .filter(|(id, _)| Some(**id) != except)
        .filter_map(|(_, frame)| frame.state.upgrade())
        .find(|state| {
            state.is_presented()
                && runtime::roles(state.frame).is_some_and(|roles| roles.key() == toplevel)
        })
}

/// The shell on screen in the active browser window.
pub(super) fn active_shell() -> Option<Rc<InputState>> {
    ROUTER.with_borrow(|router| {
        router
            .frames
            .values()
            .filter_map(|frame| frame.state.upgrade())
            .find(|state| state.is_presented() && state.window_active())
    })
}

/// Reads or changes what this module keeps for a shell.
fn with_frame<R>(id: ShellId, action: impl FnOnce(&mut Frame) -> R) -> Option<R> {
    ROUTER.with_borrow_mut(|router| router.frames.get_mut(&id).map(action))
}

pub(crate) struct InputRegistration(Rc<InputState>);

impl InputRegistration {
    pub(crate) fn new(
        id: ShellId,
        frame: NativeWindow,
        host: Option<HostFocus>,
    ) -> gpui::Result<Self> {
        let state = Rc::new(InputState::new(id, frame, Rc::new(()), host));
        let entry = Frame {
            state: Rc::downgrade(&state),
            popups: Vec::new(),
            text_popup: None,
            before_popups: None,
        };
        ROUTER.with_borrow_mut(|router| router.frames.insert(id, entry));
        Ok(Self(state))
    }

    pub(crate) fn state(&self) -> &Rc<InputState> {
        &self.0
    }

    /// Shows or hides this shell and returns the one it replaces, if any.
    pub(crate) fn present(&self, presented: bool) -> Option<ShellId> {
        let state = &self.0;
        if state.is_presented() != presented {
            state.reset_presentation(presented);
        }
        if !presented {
            state.release_presentation();
            return None;
        }
        let toplevel = runtime::roles(state.frame)?.key();
        let replaced =
            ROUTER.with_borrow(|router| find_presented(router, toplevel, Some(state.id)))?;
        replaced.reset_presentation(false);
        replaced.release_presentation();
        Some(replaced.id)
    }
}

impl Drop for InputRegistration {
    fn drop(&mut self) {
        let _replaced = self.present(false);
        let removed = ROUTER.with_borrow_mut(|router| router.frames.remove(&self.0.id));
        drop(removed);
    }
}

impl InputState {
    /// Lets go of the keyboard for a shell that leaves the screen.
    fn release_presentation(&self) {
        with_frame(self.id, |frame| {
            frame.text_popup = None;
            frame.before_popups = None;
        });
        runtime::keyboard(self.frame, None, false);
    }

    pub(crate) fn cancel_download_drag(&self) {}

    pub(crate) fn owns_window(&self, window: NativeWindow) -> bool {
        match window {
            NativeWindow::Frame(id) => id == self.id,
            NativeWindow::None => false,
            NativeWindow::Wayland(_) | NativeWindow::Xlib(_) | NativeWindow::Xcb(_) => {
                route(window).is_some_and(|route| route.owner.id == self.id)
            }
        }
    }

    /// A button that went down in the chrome and hasn't come up. The live count
    /// clears a release that never arrived.
    pub(crate) fn pointer_down(&self) -> bool {
        self.pointer_down.get() && self.buttons_down()
    }

    fn buttons_down(&self) -> bool {
        pointer::over(self.frame).is_some_and(|pointer| pointer.buttons > 0)
    }

    /// Whether the browser says that this shell's window is active.
    fn window_active(&self) -> bool {
        self.active.get()
            && self.snapshot.try_borrow().is_ok_and(|slot| {
                slot.as_ref()
                    .and_then(|snapshot| snapshot.try_borrow().ok())
                    .is_some_and(|snapshot| snapshot.window_active())
            })
    }

    /// Follows an input method, which reports no start or end of its own.
    fn refresh_composing(&self) {
        let composing = runtime::native_host().is_some_and(|host| host.composing());
        self.composing.set(composing);
    }

    fn can_handle_deferred_menu_input(&self) -> bool {
        self.is_presented()
            && self.window_active()
            && !self.composing.get()
            && !self.size_move.get()
            && !self.menu_loop.get()
            && !self.buttons_down()
    }
}

pub(crate) fn download_file_drag(
    _state: &Rc<InputState>,
    _source: NativeWindow,
) -> Option<gpui::ExternalFileDrag> {
    None
}

pub(crate) fn address_focus_allowed(state: &InputState) -> bool {
    state.refresh_composing();
    state.is_presented()
        && state.window_active()
        && !state.composing.get()
        && !state.size_move.get()
        && !state.menu_loop.get()
        && !state.has_grabbing_popup()
        && !state.buttons_down()
}

/// Whether a control in this shell's bars has the keyboard.
pub(crate) fn keyboard_in_chrome(id: ShellId) -> bool {
    runtime::keyboard_window(NativeWindow::Frame(id))
        .and_then(route)
        .is_some_and(|route| route.owner.id == id && route.surface == SurfaceKind::Chrome)
}

/// The page is no window of the module's, so nothing stands for it here.
pub(crate) fn current_focus() -> NativeWindow {
    NativeWindow::default()
}
