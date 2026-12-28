//! GPUI app lifetime and native parent registrations on the host UI thread.
#![expect(unsafe_code, reason = "binds native objects leased by the browser")]

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::c_void,
    io,
    mem::ManuallyDrop,
    ptr::NonNull,
    rc::Rc,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, ThreadId},
    time::Duration,
};

use gpui::{App, ApplicationHandle, ForegroundExecutor, QuitMode};
use gpui_platform::{AttachedHost, WaylandHost, WaylandKeyboardOwner};
use kr_abi_types::{
    KrLinuxKeyboardFlags_KR_LINUX_KEYBOARD_CHROME as CHROME,
    KrLinuxKeyboardFlags_KR_LINUX_KEYBOARD_TEXT_INPUT as TEXT_INPUT,
};

use crate::registry::ShellId;

use super::{
    NativeWindow,
    abi::{Host, Parent, Roles},
};

static OWNER: OnceLock<ThreadId> = OnceLock::new();
static TERMINATED: AtomicBool = AtomicBool::new(false);

struct Session {
    app: Rc<ApplicationHandle>,
    executor: ForegroundExecutor,
    host: WaylandHost,
    display: NonNull<c_void>,
}

#[derive(Clone, Copy)]
struct Frame {
    browser: Host,
    parent: Parent,
    last_generation: u64,
    keyboard_flags: u32,
    /// The module's window that has the keyboard, or `None` while the page has it.
    /// A closed one stays here until the hand-back that follows it.
    keyboard_window: Option<NonNull<c_void>>,
    /// Counts the changes of the two above, so that an announcement still on its
    /// way knows whether it's still true.
    keyboard_changes: u32,
}

impl Frame {
    const fn set_keyboard(&mut self, flags: u32, window: Option<NonNull<c_void>>) {
        self.keyboard_flags = flags;
        self.keyboard_window = window;
        self.keyboard_changes = self.keyboard_changes.wrapping_add(1);
    }
}

thread_local! {
    // Native resources are released explicitly before the browser disconnects.
    static SESSION: RefCell<ManuallyDrop<Option<Session>>> = const { RefCell::new(ManuallyDrop::new(None)) };
    static STARTING: Cell<bool> = const { Cell::new(false) };
    static FRAMES: RefCell<HashMap<ShellId, Frame>> = RefCell::new(HashMap::new());
}

pub(crate) fn warm_up_graphics() {}

pub(crate) fn is_terminated() -> bool {
    TERMINATED.load(Ordering::Acquire)
}

pub(crate) fn attached_app() -> Option<Rc<ApplicationHandle>> {
    SESSION.with_borrow(|session| session.as_ref().map(|live| Rc::clone(&live.app)))
}

pub(super) fn native_host() -> Option<WaylandHost> {
    SESSION.with_borrow(|session| session.as_ref().map(|live| live.host.clone()))
}

pub(crate) fn make_frame(id: ShellId, parent: Parent, browser: Host) -> gpui::Result<NativeWindow> {
    let owning_thread = OWNER.get_or_init(|| thread::current().id());
    if thread::current().id() != *owning_thread || is_terminated() {
        return Err(io::Error::other("Wayland attachment is unavailable on this thread").into());
    }
    if SESSION.with_borrow(|session| {
        session
            .as_ref()
            .is_some_and(|s| s.display != parent.display)
    }) {
        return Err(io::Error::other("the module already uses another Wayland display").into());
    }
    if attached_app().is_none() {
        if STARTING.replace(true) {
            return Err(io::Error::other("Wayland attachment is starting").into());
        }
        // SAFETY: The host owns this system libwayland display through explicit shutdown.
        let host = unsafe { WaylandHost::new(parent.display) };
        if super::services::has_browser() {
            host.keep_data_devices();
        }
        let application = gpui_platform::application_attached(AttachedHost::Wayland(host.clone()));
        STARTING.set(false);
        let executor = Rc::new(RefCell::new(None));
        let ready = Rc::clone(&executor);
        let app = Rc::new(
            application?
                .with_assets(kr_ui::KrAssets)
                .with_quit_mode(QuitMode::Explicit)
                .run_embedded(move |cx| {
                    kr_ui::init(kr_ui::Appearance::Dark, cx);
                    super::services::start(cx);
                    cx.intercept_keystrokes(super::input::keystroke).detach();
                    // The surface goes in a task that is queued already.
                    cx.on_window_closed(|_, _| {
                        post(super::input::forget_closed_surfaces);
                    })
                    .detach();
                    *ready.borrow_mut() = Some(cx.foreground_executor().clone());
                }),
        );
        host.on_pointer_change(super::input::pointer_changed);
        let executor = executor
            .borrow_mut()
            .take()
            .ok_or_else(|| io::Error::other("Wayland application did not initialize"))?;
        SESSION.with_borrow_mut(|session| {
            **session = Some(Session {
                app,
                executor,
                host,
                display: parent.display,
            });
        });
    }
    FRAMES.with_borrow_mut(|frames| {
        frames.insert(
            id,
            Frame {
                browser,
                parent: Parent {
                    roles: None,
                    ..parent
                },
                last_generation: 0,
                keyboard_flags: 0,
                keyboard_window: None,
                keyboard_changes: 0,
            },
        );
    });
    if parent.roles.is_some()
        && let Err(error) = bind(id, parent)
    {
        free_frame(id);
        return Err(error);
    }
    Ok(NativeWindow::Frame(id))
}

pub(crate) fn attach(_frame: NativeWindow) -> gpui::Result<Rc<ApplicationHandle>> {
    attached_app().ok_or_else(|| io::Error::other("no attached Wayland application").into())
}

pub(super) fn roles(frame: NativeWindow) -> Option<Roles> {
    let NativeWindow::Frame(id) = frame else {
        return None;
    };
    FRAMES.with_borrow(|frames| frames.get(&id).and_then(|entry| entry.parent.roles))
}

pub(crate) fn bind(id: ShellId, mut parent: Parent) -> gpui::Result<()> {
    let Some(mut roles) = parent.roles else {
        return Err(io::Error::other("a live Wayland parent requires a nonzero generation").into());
    };
    let Some((entry, shared)) = FRAMES.with_borrow(|frames| {
        let entry = *frames.get(&id)?;
        let shared = frames.iter().find_map(|(owner, frame)| {
            (*owner != id)
                .then_some(frame.parent.roles)
                .flatten()
                .filter(|other| other.surface == roles.surface)
        });
        Some((entry, shared))
    }) else {
        return Err(io::Error::other("unknown Wayland shell").into());
    };
    let same_parent = |live: Roles| {
        live.generation == roles.generation
            && live.surface == roles.surface
            && live.xdg_surface == roles.xdg_surface
            && live.xdg_toplevel == roles.xdg_toplevel
            && live.marker == roles.marker
    };
    if parent.display != entry.parent.display
        || entry.parent.roles.is_some_and(|live| !same_parent(live))
        || shared.is_some_and(|live| !same_parent(live))
        || (entry.parent.roles.is_none() && roles.generation <= entry.last_generation)
    {
        return Err(io::Error::other("invalid Wayland parent lifetime transition").into());
    }
    let host = native_host().ok_or_else(|| io::Error::other("Wayland runtime is absent"))?;
    let key = if let Some(live) = entry.parent.roles.or(shared) {
        live.key()
    } else {
        let surface = roles.surface;
        let generation = roles.generation;
        // SAFETY: The ABI record lends these live objects through native detach.
        let key = unsafe {
            host.register_toplevel_generation(
                roles.surface,
                roles.xdg_surface,
                roles.xdg_toplevel,
                move || {
                    if let Some(browser) = browser_for(surface, generation) {
                        browser.commit(generation);
                    }
                },
            )?
        };
        // SAFETY: A supplied marker is a live child of this registered parent.
        if let Err(error) = unsafe { host.set_stacking_marker(key, roles.marker) } {
            host.retire_toplevel(key);
            return Err(error);
        }
        key
    };
    roles.binding = Some(key);
    parent.roles = Some(roles);
    host.set_toplevel_geometry(roles.key(), roles.geometry)?;
    host.set_toplevel_units(roles.key(), roles.units)?;
    FRAMES.with_borrow_mut(|frames| {
        if let Some(entry) = frames.get_mut(&id) {
            entry.parent = parent;
            entry.last_generation = roles.generation;
        }
    });
    Ok(())
}

fn browser_for(surface: NonNull<c_void>, generation: u64) -> Option<Host> {
    FRAMES.with_borrow(|frames| {
        frames.values().find_map(|frame| {
            frame
                .parent
                .roles
                .filter(|roles| roles.surface == surface && roles.generation == generation)
                .map(|_| frame.browser)
        })
    })
}

pub(crate) fn detach(id: ShellId) -> bool {
    let entry = FRAMES.with_borrow_mut(|frames| {
        let frame = frames.get_mut(&id)?;
        frame.set_keyboard(0, None);
        frame.parent.roles.take()
    });
    if let Some(roles) = entry {
        if let Some(host) = native_host() {
            host.retire_toplevel(roles.key());
        }
        true
    } else {
        false
    }
}

pub(crate) fn free_frame(id: ShellId) {
    let entry = FRAMES.with_borrow_mut(|frames| frames.remove(&id));
    if let Some(roles) = entry.and_then(|frame| frame.parent.roles)
        && browser_for(roles.surface, roles.generation).is_none()
        && let Some(host) = native_host()
    {
        host.retire_toplevel(roles.key());
    }
}

/// Handles a host-owned focus transfer for the current native generation.
pub(crate) fn keyboard_taken(id: ShellId, generation: u64) -> bool {
    let roles = FRAMES.with_borrow_mut(|frames| {
        let frame = frames.get_mut(&id)?;
        let roles = frame
            .parent
            .roles
            .filter(|roles| roles.generation == generation)?;
        frame.set_keyboard(0, None);
        Some(roles)
    });
    if let (Some(host), Some(roles)) = (native_host(), roles) {
        let _taken = host.take_keyboard(roles.key());
        true
    } else {
        false
    }
}

/// The module's window that has the keyboard, or `None` while the page has it.
pub(super) fn keyboard_window(frame: NativeWindow) -> Option<NativeWindow> {
    let NativeWindow::Frame(id) = frame else {
        return None;
    };
    FRAMES
        .with_borrow(|frames| frames.get(&id)?.keyboard_window)
        .map(NativeWindow::Wayland)
}

/// Gives the keyboard to one of the module's windows, or back to the page.
pub(super) fn keyboard(frame: NativeWindow, window: Option<NonNull<c_void>>, text: bool) {
    let NativeWindow::Frame(id) = frame else {
        return;
    };
    let Some(entry) = FRAMES.with_borrow(|frames| frames.get(&id).copied()) else {
        return;
    };
    let (Some(host), Some(roles)) = (native_host(), entry.parent.roles) else {
        return;
    };
    let (owner, flags) = if let Some(surface) = window {
        // A window that is closing can't take the keyboard. Its owner keeps it
        // until the hand-back that follows the close.
        let Some(window) = host.child_window(surface) else {
            return;
        };
        let flags = if text { CHROME | TEXT_INPUT } else { CHROME };
        (
            WaylandKeyboardOwner::Chrome {
                window,
                text_input: text,
            },
            flags.cast_unsigned(),
        )
    } else {
        // The browser windows of several Spaces share one top level. A shell
        // that doesn't have the keyboard must not take it from another.
        if entry.keyboard_window.is_none() && entry.keyboard_flags == 0 {
            return;
        }
        (WaylandKeyboardOwner::Page, 0)
    };
    let publish = flags != entry.keyboard_flags;
    FRAMES.with_borrow_mut(|frames| {
        if let Some(frame) = frames.get_mut(&id) {
            frame.set_keyboard(flags, window);
        }
    });
    if flags != 0 && publish {
        entry.browser.keyboard(roles.generation, flags);
    }
    let applied = host.set_keyboard_owner(roles.key(), owner);
    if flags == 0 && publish {
        if applied.is_ok() {
            announce_page_keyboard(&host, id, roles.generation);
        }
    } else if let Err(error) = applied {
        log::warn!("focus: the window can't take the keyboard: {error:#}");
    }
}

/// Tells the browser that the page has the keyboard again. The browser sees every
/// key of the window as well and leaves those to the module until then, so this
/// waits for it to have seen the key that closed an editor or a popup.
fn announce_page_keyboard(host: &WaylandHost, id: ShellId, generation: u64) {
    let current = move || FRAMES.with_borrow(|frames| frames.get(&id).copied());
    let Some(change) = current().map(|frame| frame.keyboard_changes) else {
        return;
    };
    let announce = move || {
        if let Some(frame) = current()
            && frame.keyboard_changes == change
        {
            frame.browser.keyboard(generation, 0);
        }
    };
    if host.after_sent_events(announce).is_err() {
        announce();
    }
}

/// Runs `action` once the current native callback has unwound. No application
/// update is active then.
pub(super) fn post(action: impl FnOnce() + 'static) -> bool {
    let Some(executor) = executor() else {
        return false;
    };
    executor.spawn(async move { action() }).detach();
    true
}

/// Runs `action` once, after `delay`.
pub(super) fn post_after(delay: Duration, action: impl FnOnce() + 'static) -> bool {
    let Some(executor) = executor() else {
        return false;
    };
    let timer = executor.background_executor().timer(delay);
    executor
        .spawn(async move {
            timer.await;
            action();
        })
        .detach();
    true
}

fn executor() -> Option<ForegroundExecutor> {
    SESSION.with_borrow(|session| session.as_ref().map(|live| live.executor.clone()))
}

/// Schedules an App update after the current native callback unwinds.
pub(crate) fn later(action: impl FnOnce(&mut App) + 'static) {
    post(move || {
        if let Some(app) = attached_app() {
            crate::reentrancy::defer_or_run(&app, None, action);
        }
    });
}

pub(crate) fn shutdown() -> io::Result<()> {
    if OWNER
        .get()
        .is_some_and(|owner| *owner != thread::current().id())
    {
        return Err(io::Error::other(
            "shutdown must run on the Wayland UI thread",
        ));
    }
    if FRAMES.with_borrow(|frames| !frames.is_empty()) {
        return Err(io::Error::other("Wayland shells are still attached"));
    }
    if let Some(app) = attached_app() {
        // GPUI drops its connection before the windows that are still open, such
        // as a popup kept for reuse, and closing one needs the connection.
        app.update(|cx| {
            for window in cx.windows() {
                drop(window.update(cx, |_, window, _| window.remove_window()));
            }
        });
    }
    if let Some(host) = native_host() {
        // Leave room within the ABI's two-second budget to return the result.
        host.stop_renderer_worker(Duration::from_millis(1990))
            .map_err(io::Error::other)?;
    }
    crate::reentrancy::clear_pending();
    // Dropping the app can reach back into this module.
    let session = SESSION.with_borrow_mut(|session| session.take());
    drop(session);
    TERMINATED.store(true, Ordering::Release);
    Ok(())
}
