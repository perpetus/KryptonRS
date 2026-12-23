//! Minimal host-owned island and GPUI view for the embed experiment.

#![expect(unsafe_code, reason = "this module owns the Win32 and C ABI boundary")]
#![allow(
    clippy::print_stderr,
    reason = "the manually run spike reports launch and shutdown errors to the host console"
)]

#[cfg(not(feature = "embed-shell"))]
use std::num::NonZeroIsize;
#[cfg(feature = "embed-shell")]
use std::sync::atomic::{AtomicBool, Ordering};
use std::{
    cell::{Cell, RefCell},
    ffi::{c_char, c_void},
    mem::{ManuallyDrop, offset_of, size_of},
    num::NonZeroU32,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    time::Instant,
};

#[cfg(not(feature = "embed-shell"))]
use gpui::popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions};
#[cfg(not(feature = "embed-shell"))]
use gpui::prelude::*;
#[cfg(not(feature = "embed-shell"))]
use gpui::{
    AnyWindowHandle, AsyncApp, Bounds, Role, Task, WindowBounds, WindowHandle, WindowOptions, div,
    point, px, size,
};
use gpui::{App, ApplicationHandle};
#[cfg(feature = "embed-shell")]
use gpui::{AsyncApp, Entity, Subscription};
use kr_abi_types::{
    KR_CREATE_HOSTED_SHELL, KR_UI_ABI_VERSION, KrCreateParams, KrResult,
    KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_ERR_PLATFORM, KrResult_KR_ERR_UNSUPPORTED,
    KrResult_KR_ERR_VERSION, KrResult_KR_OK, KrShellUI,
};
#[cfg(feature = "embed-shell")]
use kr_core::model::window::{WindowFlag, WindowState};
#[cfg(feature = "embed-shell")]
use kr_core::state::store::Changes;
use kr_core::{
    model::window::Theme,
    state::store::{AutomaticAddressFocus, Store},
};
#[cfg(not(feature = "embed-shell"))]
use kr_i18n::t;
use log::Level;
#[cfg(not(feature = "embed-shell"))]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::HWND;
#[cfg(not(feature = "embed-shell"))]
use windows::Win32::{
    Foundation::RECT,
    UI::{
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{
            GW_CHILD, GetClientRect, GetWindow, HWND_TOP, SW_HIDE, SW_SHOWNA, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, ShowWindow,
            USER_DEFAULT_SCREEN_DPI,
        },
    },
};

#[cfg(feature = "embed-shell")]
use crate::native_titlebar::{CaptionFloorSource, NativeTitleBar};
use crate::{
    abi_input::{Record, field},
    address_abi,
    browser_abi::BrowserCallbacks,
    browser_tools_abi,
    logging::{self, LogRegistration},
    menu_abi,
    native_input::{HostFocus, InputRegistration},
    navigation_abi, notification_abi, reentrancy,
    registry::{ShellId, ShellRegistry},
    runtime, settings_abi, tab_abi, url_drop_target, window_abi, workspace_abi,
};
#[cfg(feature = "embed-shell")]
use crate::{
    host::EmbedHost,
    reveal::RevealController,
    session_browser::EmbedBrowser,
    snapshot::{ContentBoundsSnapshot, GeometryCache, ShellMetricsSnapshot, ShellSnapshot},
    stats::ShellRenderStats,
    surfaces::{SteadySurfaces, SurfacePlacement},
    window_backdrop::{self, WindowBackdropCache},
};
#[cfg(not(feature = "embed-shell"))]
use crate::{
    hosted_window::{Island, hosted_options},
    native_input::{InputState, SurfaceKind, SurfaceRegistration},
};
#[cfg(feature = "embed-shell")]
use kr_shell::{Browser, ShellHost, ShellSession, create_session_with_theme};

#[cfg(not(feature = "embed-shell"))]
const CHROME_WIDTH: i32 = 224;
#[cfg(not(feature = "embed-shell"))]
const REVEAL_TOP: i32 = 80;
#[cfg(not(feature = "embed-shell"))]
const REVEAL_WIDTH: i32 = 150;
#[cfg(not(feature = "embed-shell"))]
const REVEAL_HEIGHT: i32 = 32;
thread_local! {
    // Hosts may terminate without calling `kr_ui_shutdown`. Never let TLS
    // destructors drop live shells, GPUI entities, or windows under the loader lock.
    pub(super) static SHELLS: RefCell<ManuallyDrop<ShellRegistry<Shell>>> =
        RefCell::new(ManuallyDrop::new(ShellRegistry::new()));
}

#[cfg(not(feature = "embed-shell"))]
#[derive(Default)]
struct NativeMenu {
    task: RefCell<Option<Task<()>>>,
    window: Cell<Option<AnyWindowHandle>>,
    opening: Cell<bool>,
    generation: Cell<u64>,
}

#[cfg(not(feature = "embed-shell"))]
impl NativeMenu {
    fn close(&self, cx: &mut App) {
        self.generation.set(self.generation.get().wrapping_add(1));
        let task = self.task.take();
        drop(task);
        if let Some(window) = self.window.take() {
            let _closed = window.update(cx, |_, window, _| window.remove_window());
        }
        self.opening.set(false);
    }
}

pub(super) struct Shell {
    #[cfg(not(feature = "embed-shell"))]
    pub(super) store: RefCell<Store>,
    pub(super) host: Rc<BrowserCallbacks>,
    #[cfg(feature = "embed-shell")]
    _browser: Rc<EmbedBrowser>,
    #[cfg(feature = "embed-shell")]
    session: Entity<ShellSession>,
    #[cfg(feature = "embed-shell")]
    snapshot: Rc<RefCell<ShellSnapshot>>,
    #[cfg(feature = "embed-shell")]
    geometry: RefCell<GeometryCache>,
    #[cfg(feature = "embed-shell")]
    backdrop: RefCell<WindowBackdropCache>,
    #[cfg(feature = "embed-shell")]
    publishing_geometry: Cell<bool>,
    #[cfg(feature = "embed-shell")]
    pending_publish: Cell<bool>,
    #[cfg(feature = "embed-shell")]
    surfaces: Rc<SteadySurfaces>,
    #[cfg(feature = "embed-shell")]
    titlebar: NativeTitleBar,
    #[cfg(feature = "embed-shell")]
    reveals: RevealController,
    #[cfg(feature = "embed-shell")]
    embed_host: Rc<EmbedHost>,
    #[cfg(feature = "embed-shell")]
    observer: RefCell<Option<Subscription>>,
    #[cfg(feature = "embed-shell")]
    popup_observers: RefCell<Option<[Subscription; 2]>>,
    #[cfg(feature = "embed-shell")]
    alive: Rc<Cell<bool>>,
    #[cfg(feature = "embed-shell")]
    stats: Rc<ShellRenderStats>,
    pub(super) id: ShellId,
    #[cfg(not(feature = "embed-shell"))]
    frame: HWND,
    #[cfg(not(feature = "embed-shell"))]
    island: Island,
    #[cfg(not(feature = "embed-shell"))]
    chrome_hwnd: Rc<Cell<Option<HWND>>>,
    #[cfg(not(feature = "embed-shell"))]
    reveal_hwnd: Rc<Cell<Option<HWND>>>,
    #[cfg(not(feature = "embed-shell"))]
    menu: Rc<NativeMenu>,
    input: InputRegistration,
    #[cfg(not(feature = "embed-shell"))]
    chrome: Rc<Cell<Option<WindowHandle<Chrome>>>>,
    #[cfg(not(feature = "embed-shell"))]
    reveal: Rc<Cell<Option<WindowHandle<Reveal>>>>,
    #[cfg(not(feature = "embed-shell"))]
    opening: RefCell<Option<Task<()>>>,
    pub(super) app: Rc<ApplicationHandle>,
    _log: LogRegistration,
}

impl Shell {
    fn new(
        id: ShellId,
        frame: HWND,
        registration: LogRegistration,
        host_focus: Option<HostFocus>,
        host: Rc<BrowserCallbacks>,
        theme: Theme,
        created_at: Instant,
    ) -> gpui::Result<Self> {
        let app = runtime::attach(frame)?;
        let input = InputRegistration::new(id, frame, host_focus)?;

        #[cfg(feature = "embed-shell")]
        {
            let browser = Rc::new(EmbedBrowser::new(id, Rc::clone(&host)));
            let session_browser = Rc::clone(&browser) as Rc<dyn Browser>;
            let snapshot = Rc::new(RefCell::new(ShellSnapshot::default()));
            input.state().attach_snapshot(Rc::clone(&snapshot));
            let alive = Rc::new(Cell::new(true));
            let stats = Rc::new(ShellRenderStats::new(created_at));
            let embed_host = Rc::new(EmbedHost::new(
                id,
                frame,
                Rc::clone(&host),
                Rc::clone(input.state()),
                Rc::clone(&snapshot),
                Rc::clone(&alive),
            ));
            let (session, surfaces, titlebar, observer, popup_observers) =
                reentrancy::with_app_update(&app, |cx| -> std::io::Result<_> {
                    crate::popup_backdrop::install(theme.dark, cx);
                    let shell_host = Rc::clone(&embed_host) as Rc<dyn ShellHost>;
                    let session =
                        create_session_with_theme(session_browser, shell_host, Some(theme), cx);
                    embed_host.bind_theme_owner(session.entity_id());
                    let titlebar = NativeTitleBar::open(id, frame, cx);
                    let initial_titlebar = titlebar.metrics();
                    let init_snap = Rc::clone(&snapshot);
                    session.update(cx, |s, cx| {
                        s.update_store(cx, |store| {
                            let mut changes = Changes::EMPTY;
                            if initial_titlebar.enabled {
                                changes |= store.set_native_titlebar(initial_titlebar);
                            }
                            init_snap.borrow_mut().sync_from_store(store, changes);
                            (changes, ())
                        });
                    });
                    {
                        let guard = session.read(cx);
                        snapshot.borrow_mut().sync_session(guard);
                    }
                    {
                        let snap = snapshot.borrow();
                        let floor = CaptionFloorSource::read(session.read(cx), &snap, cx);
                        // No reveal has run yet: a revealed strip waits for its first slide.
                        let _ = titlebar.sync_from_shell(
                            &snap,
                            theme.dark,
                            theme.high_contrast,
                            floor,
                            false,
                        );
                    }
                    let surfaces = SteadySurfaces::mount(
                        frame,
                        id,
                        &session,
                        input.state(),
                        &snapshot,
                        &alive,
                        &stats,
                    )?;
                    embed_host.attach_surfaces(Rc::clone(&surfaces));
                    let obs_snap = Rc::clone(&snapshot);
                    let obs_surfaces = Rc::clone(&surfaces);
                    let library_shown = Cell::new(false);
                    let observer = cx.observe(&session, move |session, cx| {
                        let shows_library = {
                            let guard = session.read(cx);
                            let mut snap = obs_snap.borrow_mut();
                            snap.sync_session(guard);
                            snap.library_shown
                        };
                        with_live(id, |live| {
                            if library_shown.replace(shows_library) && !shows_library {
                                live.library_closed(cx);
                            }
                            live.sync_titlebar(cx);
                            let placement = SurfacePlacement::from_snapshot(&obs_snap.borrow());
                            obs_surfaces.place(placement, Some(cx));
                            live.publish_geometry(cx);
                            live.input.state().refresh_focus_surfaces_from_snapshot();
                        });
                    });
                    let menu_signal = session.read(cx).menu_signal();
                    let menu_snap = Rc::clone(&snapshot);
                    let menu_observer = cx.observe(&menu_signal, move |_, cx| {
                        with_live(id, |live| {
                            let prev_menu = menu_snap.borrow().menu_id;
                            {
                                let guard = live.session.read(cx);
                                menu_snap.borrow_mut().sync_session(guard);
                            }
                            let next_menu = menu_snap.borrow().menu_id;
                            if prev_menu != next_menu {
                                live.sync_titlebar(cx);
                                live.input.state().refresh_focus_surfaces_from_snapshot();
                                live.input.state().queue_hover_refresh();
                                if next_menu.is_none() {
                                    live.embed_host.release_popup_anchor_if_idle();
                                }
                            }
                        });
                    });
                    let inbox_signal = session.read(cx).inbox_signal();
                    let inbox_open = Cell::new(false);
                    let inbox_observer = cx.observe(&inbox_signal, move |_, cx| {
                        with_live(id, |live| {
                            let open = live.session.read(cx).store().inbox().open().is_some();
                            // An open panel holds a compact reveal, so check it again after.
                            if inbox_open.replace(open) != open {
                                live.input.state().queue_hover_refresh();
                            }
                        });
                    });
                    let popup_observers = [menu_observer, inbox_observer];
                    Ok((session, surfaces, titlebar, observer, popup_observers))
                })
                .ok_or_else(|| std::io::Error::other("re-entrant shell creation"))??;
            browser.attach_session(session.downgrade());
            Ok(Self {
                host,
                _browser: browser,
                session,
                snapshot,
                geometry: RefCell::new(GeometryCache::default()),
                backdrop: RefCell::new(WindowBackdropCache::default()),
                publishing_geometry: Cell::new(false),
                pending_publish: Cell::new(false),
                surfaces,
                titlebar,
                reveals: RevealController::default(),
                embed_host,
                observer: RefCell::new(Some(observer)),
                popup_observers: RefCell::new(Some(popup_observers)),
                alive,
                stats,
                id,
                input,
                app,
                _log: registration,
            })
        }

        #[cfg(not(feature = "embed-shell"))]
        {
            let _ = created_at;
            let island = Island::new(frame)?;
            show_child(island.hwnd(), false);
            let reveal_hwnd = Rc::new(Cell::new(None));
            let menu = Rc::new(NativeMenu::default());
            let chrome_hwnd = Rc::new(Cell::new(None));
            let chrome = Rc::new(Cell::new(None));
            let reveal = Rc::new(Cell::new(None));
            let mut client = RECT::default();
            // SAFETY: The host passed its live frame on the calling UI thread.
            unsafe { GetClientRect(frame, &raw mut client) }?;
            // SAFETY: The frame stays alive until the host destroys this instance.
            let dpi = unsafe { GetDpiForWindow(frame) };
            if dpi == 0 {
                return Err(std::io::Error::other("the host frame has no DPI").into());
            }
            let scale = dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32;
            let frame_parent = NonZeroIsize::new(frame.0 as isize)
                .ok_or_else(|| std::io::Error::other("invalid frame window"))?;
            let mut options = hosted_options(
                island.hwnd(),
                Bounds::new(
                    point(px(0.0), px(0.0)),
                    size(
                        px(CHROME_WIDTH as f32 / scale),
                        px(client.bottom.max(1) as f32 / scale),
                    ),
                ),
            )?;
            // The probe and page share a parent so sibling z-order applies to both.
            let mut reveal_options = hosted_options(
                frame,
                Bounds::new(
                    point(
                        px(CHROME_WIDTH as f32 / scale),
                        px(REVEAL_TOP as f32 / scale),
                    ),
                    size(
                        px(REVEAL_WIDTH as f32 / scale),
                        px(REVEAL_HEIGHT as f32 / scale),
                    ),
                ),
            )?;
            options.show = false;
            reveal_options.show = false;
            let native = Rc::clone(&chrome_hwnd);
            let reveal_native = Rc::clone(&reveal_hwnd);
            let chrome_visibility = Rc::clone(&chrome_hwnd);
            let reveal_visibility = Rc::clone(&reveal_hwnd);
            let handle = Rc::clone(&chrome);
            let reveal_handle = Rc::clone(&reveal);
            let chrome_input = Rc::clone(input.state());
            let reveal_input = Rc::clone(input.state());
            let open_state = Rc::clone(input.state());
            let chrome_menu = Rc::clone(&menu);
            let opening = reentrancy::with_app_update(&app, |cx| {
                let open = cx.open_window(options, move |window, cx| {
                    let surface = register_surface(window, &chrome_input, SurfaceKind::Chrome);
                    if surface.is_some() {
                        native.set(native_handle(window));
                    }
                    cx.new(|_| Chrome {
                        inverted: false,
                        menu: chrome_menu,
                        input: chrome_input,
                        _surface: surface,
                    })
                });
                let open_reveal = cx.open_window(reveal_options, move |window, cx| {
                    let surface = register_surface(window, &reveal_input, SurfaceKind::Chrome);
                    if surface.is_some() {
                        reveal_native.set(native_handle(window));
                    }
                    cx.new(|_| Reveal { _surface: surface })
                });
                cx.spawn(async move |cx: &mut AsyncApp| {
                    match open.await {
                        Ok(window) => {
                            handle.set(Some(window));
                            if let Some(hwnd) = chrome_visibility.get() {
                                show_child(hwnd, open_state.is_presented());
                            }
                        }
                        Err(error) => logging::write(
                            Level::Error,
                            &format!("embed: opening the chrome child failed: {error:#}"),
                        ),
                    }
                    match open_reveal.await {
                        Ok(window) => {
                            reveal_handle.set(Some(window));
                            if let Some(hwnd) = reveal_visibility.get() {
                                show_child(hwnd, open_state.is_presented());
                            }
                            if let Err(error) = window
                                .update(cx, |_, window, _| raise_reveal(window, frame_parent))
                                .and_then(|result| result)
                            {
                                eprintln!("embed: raising the reveal probe failed: {error:#}");
                            }
                        }
                        Err(error) => logging::write(
                            Level::Error,
                            &format!("embed: opening the reveal probe failed: {error:#}"),
                        ),
                    }
                })
            })
            .ok_or_else(|| std::io::Error::other("re-entrant shell creation"))?;
            let mut store = Store::default();
            let _initial_theme = store.set_theme(theme);
            let shell = Self {
                store: RefCell::new(store),
                host,
                id,
                frame,
                island,
                chrome_hwnd,
                reveal_hwnd,
                menu,
                input,
                chrome,
                reveal,
                opening: RefCell::new(Some(opening)),
                app,
                _log: registration,
            };
            shell.resize();
            Ok(shell)
        }
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn snapshot(&self) -> std::cell::Ref<'_, ShellSnapshot> {
        self.snapshot.borrow()
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn snapshot_mut(&self) -> std::cell::RefMut<'_, ShellSnapshot> {
        self.snapshot.borrow_mut()
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn publish_window_state(&self, state: WindowState) {
        let input = Rc::clone(self.input.state());
        self.snapshot_mut()
            .record_window_state(effective_window_state(state, input.window_activation()));
        self.mutate_session(
            move |store, _| {
                apply_window_state(
                    store,
                    effective_window_state(state, input.window_activation()),
                )
            },
            dispatch_window_activation,
        );
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn mutate_session<R: 'static>(
        &self,
        mutate: impl FnOnce(&mut Store, &mut ShellSnapshot) -> (Changes, R) + 'static,
        dispatch: impl FnOnce(&Shell, R, &mut App) + 'static,
    ) {
        let id = self.id;
        reentrancy::defer_or_run(&self.app, Some(id), move |cx| {
            let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
                return;
            };
            let result = shell.apply_in_app(cx, mutate);
            dispatch(&shell, result, cx);
        });
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn mutate_session_changes(
        &self,
        mutate: impl FnOnce(&mut Store) -> Changes + 'static,
    ) {
        self.mutate_session(move |store, _| (mutate(store), ()), |_, (), _| {});
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn defer_session(
        &self,
        action: impl FnOnce(&mut ShellSession, &mut gpui::Context<ShellSession>) + 'static,
    ) {
        let id = self.id;
        reentrancy::defer_or_run(&self.app, Some(id), move |cx| {
            with_live(id, |live| {
                live.update_session_direct(cx, |session, cx, _| action(session, cx));
            });
        });
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn update_url_drag(
        &self,
        point: kr_core::core::geometry::Point,
        active: bool,
    ) -> bool {
        let (accepted, was_active) = {
            let mut snap = self.snapshot.borrow_mut();
            let was = snap.url_drag_active;
            snap.url_drag_active = active;
            snap.url_drag_point = point;
            let layout = &snap.layout;
            let inside = active
                && ((layout.sidebar_visible && layout.sidebar.contains(point))
                    || (layout.toolbar_visible && layout.toolbar.contains(point))
                    || layout.sidebar_hover.contains(point)
                    || layout.toolbar_hover.contains(point));
            (inside, was)
        };
        if active && !was_active {
            self.defer_session(|session, cx| {
                session.dismiss_tab_preview(true, cx);
            });
        }
        self.input.state().queue_hover_refresh();
        if !active {
            self.input.state().queue_focus_return();
        }
        accepted
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn drop_url(&self, url: String) {
        self.defer_session(move |session, cx| {
            let _handled = session.handle_url_drop(url, cx);
        });
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn apply_host_theme(&self, theme: Theme) {
        self.mutate_session_changes(move |store| store.set_theme(theme));
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn try_mutate_session<R>(
        &self,
        mutate: impl FnOnce(&mut Store, &mut ShellSnapshot) -> (Changes, R),
    ) -> Option<R> {
        reentrancy::with_app_update(&self.app, |cx| self.apply_in_app(cx, mutate))
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn try_update_catalog<R>(
        &self,
        update: impl FnOnce(&mut ShellSession, &mut gpui::Context<ShellSession>) -> R,
    ) -> Option<R> {
        reentrancy::with_app_update(&self.app, |cx| self.session.update(cx, update))
    }

    /// Load samples and split membership change the chrome views. Neither
    /// publishes a new outer card or a new native frame layout.
    #[cfg(feature = "embed-shell")]
    pub(super) fn publish_chrome_data<R>(
        &self,
        mutation: impl FnOnce(&mut Store) -> (Changes, R) + 'static,
        on_deferred: impl FnOnce(R) + 'static,
    ) -> Option<R> {
        let mut pending = Some(mutation);
        let result = reentrancy::with_app_update(&self.app, |cx| {
            pending
                .take()
                .map(|mutation| self.apply_chrome_data(cx, mutation))
        })
        .flatten();
        if let Some(mutation) = pending {
            let id = self.id;
            reentrancy::defer_or_run(&self.app, Some(id), move |cx| {
                let shell = SHELLS.with_borrow(|shells| shells.get(id));
                if let Some(shell) = shell {
                    on_deferred(shell.apply_chrome_data(cx, mutation));
                }
            });
        }
        result
    }

    #[cfg(feature = "embed-shell")]
    fn apply_chrome_data<R>(
        &self,
        cx: &mut App,
        mutation: impl FnOnce(&mut Store) -> (Changes, R),
    ) -> R {
        let started = crate::stats::ui_stats_enabled().then(Instant::now);
        let result = self
            .session
            .update(cx, |session, cx| session.update_store(cx, mutation));
        if let Some(started) = started {
            self.stats.add_abi_elapsed(started.elapsed());
        }
        result
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn queue_catalog_update(
        &self,
        update: impl FnOnce(&mut ShellSession, &mut gpui::Context<ShellSession>) + 'static,
    ) {
        let id = self.id;
        reentrancy::defer_or_run(&self.app, Some(id), move |cx| {
            let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
                return;
            };
            shell.session.update(cx, update);
        });
    }

    #[cfg(feature = "embed-shell")]
    fn apply_in_app<R>(
        &self,
        cx: &mut App,
        mutate: impl FnOnce(&mut Store, &mut ShellSnapshot) -> (Changes, R),
    ) -> R {
        let started = crate::stats::ui_stats_enabled().then(Instant::now);
        let snapshot = Rc::clone(&self.snapshot);
        let prev_menu = self.snapshot.borrow().menu_id;
        let mut applied_changes = Changes::EMPTY;
        let result = self.session.update(cx, |s, cx| {
            s.update_store(cx, |store| {
                let mut snap = snapshot.borrow_mut();
                let (changes, result) = mutate(store, &mut snap);
                applied_changes = changes;
                snap.sync_from_store(store, changes);
                (changes, result)
            })
        });
        {
            let guard = self.session.read(cx);
            self.snapshot.borrow_mut().sync_session(guard);
        }
        self.sync_titlebar(cx);
        let placement = SurfacePlacement::from_snapshot(&self.snapshot.borrow());
        self.surfaces.place(placement, Some(cx));
        self.publish_geometry(cx);
        self.input.state().refresh_focus_surfaces_from_snapshot();
        let menu_changed = prev_menu != self.snapshot.borrow().menu_id;
        let layout_dirty = applied_changes.has(kr_core::state::store::Dirty::Layout);
        if layout_dirty {
            self.reveals.bump_sidebar_serial();
        }
        let affects_reveals = menu_changed
            || [
                kr_core::state::store::Dirty::Layout,
                kr_core::state::store::Dirty::Window,
                kr_core::state::store::Dirty::CommandBar,
                kr_core::state::store::Dirty::WorkspaceEditor,
                kr_core::state::store::Dirty::Theme,
                kr_core::state::store::Dirty::Settings,
            ]
            .into_iter()
            .any(|flag| applied_changes.has(flag));
        if affects_reveals {
            self.input.state().queue_hover_refresh();
        }
        if let Some(started) = started {
            self.stats.add_abi_elapsed(started.elapsed());
        }
        result
    }

    /// Brings the title bar up to date with controls the chrome has measured
    /// since, then shows which joined window button the pointer is on.
    #[cfg(feature = "embed-shell")]
    fn refresh_caption_input(&self, cx: &mut App) {
        if self.snapshot.borrow().caption_input_stale() {
            self.sync_titlebar(cx);
        }
        let pointer = crate::window_buttons::pointer(&self.snapshot.borrow(), self.input.state());
        if self.session.read(cx).window_button_pointer() != pointer {
            self.session.update(cx, |session, cx| {
                session.set_window_button_pointer(pointer, cx);
            });
        }
    }

    #[cfg(feature = "embed-shell")]
    fn sync_titlebar(&self, cx: &mut App) {
        self.snapshot.borrow_mut().caption_input_synced();
        if !self.titlebar.enabled() {
            return;
        }
        let reveal_settled = self.surfaces.toolbar_reveal_settled(cx);
        let changed = {
            let session = self.session.read(cx);
            let theme = session.resolved_theme(cx);
            let snap = self.snapshot.borrow();
            let floor = CaptionFloorSource::read(session, &snap, cx);
            self.titlebar.sync_from_shell(
                &snap,
                theme.appearance == kr_ui::Appearance::Dark,
                theme.system.high_contrast,
                floor,
                reveal_settled.unwrap_or(false),
            )
        };
        // The reveal root was mid-update. Read it again once that update ends,
        // or a settled strip would keep its buttons hidden.
        if reveal_settled.is_none() && self.titlebar.awaiting_reveal() {
            on_toolbar_reveal_settled(self.id);
        }
        if let Some(metrics) = changed {
            self.snapshot.borrow_mut().record_native_titlebar(metrics);
            let session = self.session.clone();
            cx.defer(move |cx| {
                session.update(cx, |s, cx| {
                    let _changes = s.set_native_titlebar(metrics, cx);
                });
            });
        }
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn refresh_reveals(
        &self,
        caption_delay_elapsed: bool,
        outside_deadline_elapsed: bool,
        horizontal_elapsed: kr_core::layout::reveal_hover::HorizontalLeave,
        cx: &mut App,
    ) {
        self.reveals.refresh(
            self.id,
            self.input.state().frame(),
            self.input.state(),
            &self.session,
            &self.snapshot,
            self.titlebar.caption_visible(),
            crate::reveal::Elapsed {
                caption: caption_delay_elapsed,
                outside: outside_deadline_elapsed,
                horizontal: horizontal_elapsed,
            },
            cx,
        );
    }

    /// Settles the compact reveals once the Library stops holding them.
    #[cfg(feature = "embed-shell")]
    fn library_closed(&self, cx: &mut App) {
        self.reveals.library_closed(
            self.input.state().frame(),
            self.input.state(),
            &self.session,
            &self.snapshot,
            self.titlebar.caption_visible(),
            cx,
        );
        self.input.state().queue_hover_refresh();
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn on_outside_reveal_timer(&self, serial: u64, cx: &mut App) {
        if self
            .reveals
            .finish_outside_timer(serial, self.input.state())
        {
            self.refresh_reveals(
                false,
                true,
                kr_core::layout::reveal_hover::HorizontalLeave::None,
                cx,
            );
        }
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn on_caption_reveal_timer(&self, serial: u64, cx: &mut App) {
        if self
            .reveals
            .finish_caption_timer(serial, self.input.state())
        {
            self.refresh_reveals(
                true,
                false,
                kr_core::layout::reveal_hover::HorizontalLeave::None,
                cx,
            );
        }
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn on_horizontal_reveal_timer(
        &self,
        serial: u64,
        saved_interaction: u64,
        leave: kr_core::layout::reveal_hover::HorizontalLeave,
        cx: &mut App,
    ) {
        if let Some(elapsed) = self.reveals.finish_horizontal_timer(
            serial,
            saved_interaction,
            leave,
            self.input.state(),
        ) {
            self.refresh_reveals(false, false, elapsed, cx);
        }
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn on_sidebar_retract_timer(&self, serial: u64, cx: &mut App) {
        self.reveals
            .complete_sidebar_retract(serial, &self.session, &self.snapshot, cx);
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn on_toolbar_retract_timer(&self, serial: u64, cx: &mut App) {
        self.reveals
            .complete_toolbar_retract(serial, &self.session, &self.snapshot, cx);
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn update_session_direct(
        &self,
        cx: &mut App,
        action: impl FnOnce(&mut ShellSession, &mut gpui::Context<ShellSession>, &mut ShellSnapshot),
    ) {
        let started = crate::stats::ui_stats_enabled().then(Instant::now);
        let prev_menu = self.snapshot.borrow().menu_id;
        let snapshot = Rc::clone(&self.snapshot);
        self.session.update(cx, |s, cx| {
            let mut snap = snapshot.borrow_mut();
            action(s, cx, &mut snap);
        });
        {
            let guard = self.session.read(cx);
            self.snapshot.borrow_mut().sync_session(guard);
        }
        self.sync_titlebar(cx);
        let placement = SurfacePlacement::from_snapshot(&self.snapshot.borrow());
        self.surfaces.place(placement, Some(cx));
        self.publish_geometry(cx);
        self.input.state().refresh_focus_surfaces_from_snapshot();
        let next_menu = self.snapshot.borrow().menu_id;
        if prev_menu != next_menu {
            self.input.state().queue_hover_refresh();
            if next_menu.is_none() {
                self.embed_host.release_popup_anchor_if_idle();
            }
        }
        if let Some(started) = started {
            self.stats.add_abi_elapsed(started.elapsed());
        }
    }

    /// Synchronously publishes changed shell metrics and card bounds to the
    /// host from `ShellSnapshot` outside any entity lease (`shell.cpp:1170-1242`).
    ///
    /// Drag regions stay internal to `hit_test_frame` because the embed owns
    /// the window frame (`!view_->OwnsWindowFrame()` is false at `shell.cpp:1237`,
    /// matching `shell_view.cpp:1219`).
    #[cfg(feature = "embed-shell")]
    pub(super) fn publish_geometry(&self, cx: &mut App) {
        static WARNED: AtomicBool = AtomicBool::new(false);
        struct ResetPublishing<'a>(&'a Cell<bool>);
        impl Drop for ResetPublishing<'_> {
            fn drop(&mut self) {
                self.0.set(false);
            }
        }
        if self.publishing_geometry.replace(true) {
            self.pending_publish.set(true);
            return;
        }
        let _reset = ResetPublishing(&self.publishing_geometry);
        let mut converged = false;
        for _ in 0..3 {
            let mut layout = self.snapshot.borrow().layout;
            let minimum = ShellMetricsSnapshot::from_layout(&layout);
            let metrics_changed = {
                let mut cache = self.geometry.borrow_mut();
                let changed = cache.last_metrics.is_none_or(|prev| !prev.matches(minimum));
                if changed {
                    cache.last_metrics = Some(minimum);
                }
                changed
            };
            if metrics_changed {
                self.host
                    .set_shell_metrics(cx, minimum.minimum_width, minimum.minimum_height);
                // Re-read the effective layout in case `set_shell_metrics` synchronously resized.
                layout = self.snapshot.borrow().layout;
            }

            let bounds = ContentBoundsSnapshot::from_layout(&layout);
            let bounds_changed = {
                let mut cache = self.geometry.borrow_mut();
                let changed = cache
                    .last_content_bounds
                    .is_none_or(|prev| !prev.matches(bounds));
                if changed {
                    cache.last_content_bounds = Some(bounds);
                }
                changed
            };
            if bounds_changed {
                self.host.set_content_bounds(
                    cx,
                    bounds.rect,
                    bounds.top_radius,
                    bounds.bottom_radius,
                );
                // Updating content bounds resizes the host's legacy input child
                // without `SWP_NOZORDER`, which raises it to `HWND_TOP`. Keep
                // the SDK caption windows and chrome surfaces above it.
                self.surfaces.restack();
                layout = self.snapshot.borrow().layout;
            }

            if !self.pending_publish.replace(false) && self.snapshot.borrow().layout == layout {
                converged = true;
                break;
            }
        }
        if !converged {
            self.pending_publish.set(true);
            if !WARNED.swap(true, Ordering::Relaxed) {
                log::warn!(
                    "embed: publish_geometry did not converge within 3 passes; deferring remaining publish"
                );
            }
        }
        // The window colours follow the geometry, as in `shell.cpp:1251-1298`.
        window_backdrop::publish(&self.host, &self.backdrop, &self.session, cx);
    }

    #[cfg(not(feature = "embed-shell"))]
    pub(super) fn resize(&self) {
        let mut client = RECT::default();
        // SAFETY: The host sends state while its frame and the island are alive.
        if let Err(error) = unsafe { GetClientRect(self.frame, &raw mut client) } {
            eprintln!("embed: reading the client bounds failed: {error}");
            return;
        }
        place(self.island.hwnd(), client.right, client.bottom);
        if let Some(hwnd) = self.chrome_hwnd.get() {
            place(hwnd, CHROME_WIDTH.min(client.right), client.bottom);
        }
    }

    pub(super) fn is_live(&self) -> bool {
        SHELLS.with_borrow(|shells| shells.get(self.id).is_some())
    }

    pub(super) fn address_focus_generation(&self, check_eligibility: bool) -> Option<u64> {
        self.input
            .state()
            .address_focus_generation(check_eligibility)
    }

    /// Whether the current press already closed the Library.
    #[cfg(feature = "embed-shell")]
    pub(super) fn take_library_press(&self) -> bool {
        self.input.state().take_library_press()
    }

    #[cfg(feature = "embed-shell")]
    pub(super) fn input_state(&self) -> &Rc<crate::native_input::InputState> {
        self.input.state()
    }

    #[cfg(feature = "embed-shell")]
    pub(super) const fn surfaces(&self) -> &Rc<SteadySurfaces> {
        &self.surfaces
    }

    pub(super) fn defer_address_focus(&self, pending: AutomaticAddressFocus) {
        let id = self.id;
        reentrancy::defer_or_run(&self.app, Some(id), move |cx| {
            cx.spawn(async move |_cx: &mut AsyncApp| {
                let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
                    return;
                };
                reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
                    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
                        return;
                    };
                    #[cfg(feature = "embed-shell")]
                    {
                        let (effects, state) = shell.apply_in_app(cx, |store, _| {
                            let eligible = shell.address_focus_generation(true);
                            let effects = store.finish_automatic_address_focus(pending, eligible);
                            let changes = effects.changes;
                            let state = address_abi::snapshot_address_state(store, &effects);
                            (changes, (effects, state))
                        });
                        address_abi::schedule_effects(&shell, effects, state, cx);
                    }
                    #[cfg(not(feature = "embed-shell"))]
                    {
                        let eligible = shell.address_focus_generation(true);
                        let mut store = shell.store.borrow_mut();
                        let effects = store.finish_automatic_address_focus(pending, eligible);
                        let state = address_abi::snapshot_address_state(&store, &effects);
                        drop(store);
                        address_abi::dispatch_effects(&shell, &effects, state.as_ref(), cx);
                    }
                });
            })
            .detach();
        });
    }

    fn show(&self, presented: bool) -> Option<NonZeroU32> {
        #[cfg(feature = "embed-shell")]
        {
            self.snapshot.borrow_mut().presented = presented;
            if presented {
                self.input.state().queue_hover_refresh();
            } else {
                self.reveals.cancel_all();
                self.embed_host.hide_popup_anchor();
            }
            let placement = SurfacePlacement::from_snapshot(&self.snapshot.borrow());
            self.surfaces.place(placement, None);
            let id = self.id;
            reentrancy::defer_or_run(&self.app, Some(id), move |cx| {
                let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
                    return;
                };
                shell.update_session_direct(cx, |s, cx, _snap| {
                    let _update = s.set_presented(presented, cx);
                });
            });
            None
        }

        #[cfg(not(feature = "embed-shell"))]
        {
            let update = self.store.borrow_mut().set_presented(presented);
            if !presented && self.menu.opening.get() {
                let _closed = reentrancy::with_app_update(&self.app, |cx| self.menu.close(cx));
            }
            show_child(self.island.hwnd(), presented);
            for hwnd in [self.chrome_hwnd.get(), self.reveal_hwnd.get()]
                .into_iter()
                .flatten()
            {
                show_child(hwnd, presented);
            }
            update.closed
        }
    }

    fn close_in_app(&self, cx: &mut App) {
        let _prior = self.input.present(false);
        #[cfg(feature = "embed-shell")]
        {
            self.alive.set(false);
            self.reveals.cancel_all();
            self.titlebar.reset();
            drop(self.popup_observers.borrow_mut().take());
            drop(self.observer.borrow_mut().take());
            self.embed_host.close(cx);
            self.surfaces.close(cx);
        }
        #[cfg(not(feature = "embed-shell"))]
        {
            drop(self.opening.borrow_mut().take());
            if let Some(reveal) = self.reveal.take()
                && let Err(error) = reveal.update(cx, |_, window, _| window.remove_window())
            {
                eprintln!("embed: closing the reveal probe failed: {error}");
            }
            if let Some(chrome) = self.chrome.take()
                && let Err(error) = chrome.update(cx, |_, window, _| window.remove_window())
            {
                eprintln!("embed: closing the chrome window failed: {error}");
            }
        }
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        let _prior = self.input.present(false);
        #[cfg(feature = "embed-shell")]
        {
            self.alive.set(false);
            self.reveals.cancel_all();
            self.titlebar.reset();
            drop(self.popup_observers.borrow_mut().take());
            drop(self.observer.borrow_mut().take());
        }
        #[cfg(not(feature = "embed-shell"))]
        {
            let _discarded = self.show(false);
            drop(self.opening.borrow_mut().take());
            if self.reveal.get().is_some() || self.chrome.get().is_some() {
                let reveal = self.reveal.take();
                let chrome = self.chrome.take();
                if reentrancy::with_app_update(&self.app, |cx| {
                    if let Some(reveal) = reveal {
                        let _closed = reveal.update(cx, |_, window, _| window.remove_window());
                    }
                    if let Some(chrome) = chrome {
                        let _closed = chrome.update(cx, |_, window, _| window.remove_window());
                    }
                })
                .is_none()
                {
                    reentrancy::defer_or_run(&self.app, None, move |cx| {
                        if let Some(reveal) = reveal {
                            let _closed = reveal.update(cx, |_, window, _| window.remove_window());
                        }
                        if let Some(chrome) = chrome {
                            let _closed = chrome.update(cx, |_, window, _| window.remove_window());
                        }
                    });
                }
            }
        }
    }
}

pub(super) fn invalidate_shell(id: ShellId, cx: &mut App) {
    if let Some(shell) = SHELLS.with_borrow_mut(|shells| shells.remove(id)) {
        shell.close_in_app(cx);
    }
}

pub(super) fn flush_reentrant_tasks(id: ShellId) {
    let Some(app) = SHELLS.with_borrow(|shells| shells.get(id).map(|shell| Rc::clone(&shell.app)))
    else {
        return;
    };
    reentrancy::flush_if_pending(&app);
}

#[cfg(feature = "embed-shell")]
pub(super) fn move_tab_switcher_from_input(id: ShellId, delta: i32) {
    let Some(app) = SHELLS.with_borrow(|shells| shells.get(id).map(|shell| Rc::clone(&shell.app)))
    else {
        return;
    };
    reentrancy::defer_or_run(&app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |session, cx, snap| {
                let _handled = session.move_tab_switcher(delta, cx);
                snap.switcher_open = session.store().tab_switcher().open;
            });
        });
    });
}

#[cfg(feature = "embed-shell")]
pub(super) fn accept_tab_switcher_from_input(id: ShellId) {
    let Some(app) = SHELLS.with_borrow(|shells| shells.get(id).map(|shell| Rc::clone(&shell.app)))
    else {
        return;
    };
    reentrancy::defer_or_run(&app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |session, cx, snap| {
                session.accept_tab_switcher(None, cx);
                snap.switcher_open = session.store().tab_switcher().open;
            });
        });
    });
}

#[cfg(feature = "embed-shell")]
pub(super) fn dismiss_tab_switcher_from_input(id: ShellId) {
    let Some(app) = SHELLS.with_borrow(|shells| shells.get(id).map(|shell| Rc::clone(&shell.app)))
    else {
        return;
    };
    reentrancy::defer_or_run(&app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |session, cx, snap| {
                session.dismiss_tab_switcher(cx);
                snap.switcher_open = session.store().tab_switcher().open;
            });
        });
    });
}

#[cfg(feature = "embed-shell")]
pub(super) fn switcher_columns_for_input(id: ShellId) -> usize {
    SHELLS
        .with_borrow(|shells| {
            shells.get(id).map(|shell| {
                let snap = shell.snapshot.borrow();
                let page = if snap.layout.card.is_empty() {
                    snap.window.client
                } else {
                    snap.layout.card
                };
                kr_core::presentation::tab_switcher::measure_tab_switcher(page, 5).columns
            })
        })
        .unwrap_or(5)
}

#[cfg(feature = "embed-shell")]
pub(super) fn dismiss_tool_window_from_host(id: ShellId, kind: kr_shell::ToolWindowKind) {
    let Some(app) = SHELLS.with_borrow(|shells| shells.get(id).map(|shell| Rc::clone(&shell.app)))
    else {
        return;
    };
    reentrancy::defer_or_run(&app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |session, cx, snap| {
                match kind {
                    kr_shell::ToolWindowKind::TaskManager => session.dismiss_task_manager(cx),
                    kr_shell::ToolWindowKind::SitePermissions => {
                        session.dismiss_site_permissions(cx);
                    }
                    kr_shell::ToolWindowKind::Settings => {
                        let _closed = session.update_store(cx, Store::close_settings);
                    }
                }
                snap.record_modal(session.store());
            });
        });
    });
}

#[cfg(feature = "embed-shell")]
pub(super) fn record_input_elapsed(id: ShellId, elapsed: std::time::Duration, hover: bool) {
    let _recorded = SHELLS.try_with(|shells| {
        if let Some(shell) = shells.try_borrow().ok().and_then(|shells| shells.get(id)) {
            shell.stats.input_elapsed(elapsed, hover);
        }
    });
}

#[cfg(feature = "embed-shell")]
pub(super) fn trigger_hover_refresh(id: ShellId) {
    let Some(app) = SHELLS.with_borrow(|shells| shells.get(id).map(|shell| Rc::clone(&shell.app)))
    else {
        return;
    };
    reentrancy::defer_or_run(&app, Some(id), move |cx| {
        let _timing = crate::stats::ui_stats_enabled().then(|| crate::stats::InputTiming {
            shell: id,
            started: Instant::now(),
            hover: true,
        });
        let closing_target = SHELLS.with_borrow(|shells| {
            shells.get(id).map(|live| {
                live.surfaces.restack_if_needed();
                if live.input.state().take_keyboard_left() {
                    live.surfaces.release_keyboard(cx);
                }
                live.refresh_reveals(
                    false,
                    false,
                    kr_core::layout::reveal_hover::HorizontalLeave::None,
                    cx,
                );
                live.refresh_caption_input(cx);
                (
                    live.session.clone(),
                    live.input.state().frame(),
                    live.snapshot.borrow().window.scale_factor,
                )
            })
        });
        if let Some((session, frame, raw_scale)) = closing_target
            && session.read(cx).is_horizontal_closing_active(cx)
        {
            let mut cursor = windows::Win32::Foundation::POINT::default();
            // SAFETY: Cursor position query on the UI thread with writable output slot.
            let got_cursor =
                unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&raw mut cursor) }
                    .is_ok();
            // SAFETY: `frame` is live on this UI thread while the shell is live.
            let to_client = got_cursor
                && unsafe { windows::Win32::Graphics::Gdi::ScreenToClient(frame, &raw mut cursor) }
                    .as_bool();
            if to_client {
                let scale = if raw_scale.is_finite() && raw_scale > 0.0 {
                    raw_scale
                } else {
                    1.0
                };
                ShellSession::on_closing_frame_pointer_move(
                    &session,
                    gpui::point(
                        gpui::px(cursor.x as f32 / scale),
                        gpui::px(cursor.y as f32 / scale),
                    ),
                    cx,
                );
            }
        }
    });
}

#[cfg(feature = "embed-shell")]
pub(super) fn on_titlebar_window_changed(
    id: ShellId,
    presenter: bool,
    size: bool,
    visibility: bool,
) {
    let Some((app, metrics)) = SHELLS.with_borrow(|shells| {
        shells.get(id).map(|shell| {
            let metrics = shell
                .titlebar
                .on_window_changed(presenter, size, visibility);
            (Rc::clone(&shell.app), metrics)
        })
    }) else {
        return;
    };
    if let Some(metrics) = metrics {
        reentrancy::defer_or_run(&app, Some(id), move |cx| {
            with_live(id, |live| {
                live.update_session_direct(cx, |s, cx, snap| {
                    let _changes = s.set_native_titlebar(metrics, cx);
                    snap.record_native_titlebar(metrics);
                });
            });
        });
    }
}

/// Restacks the steady chrome below the SDK caption windows after the frame
/// is presented (`shell_view.cpp:3634-3648`).
#[cfg(feature = "embed-shell")]
pub(super) fn restack_surfaces(id: ShellId) {
    let surfaces =
        SHELLS.with_borrow(|shells| shells.get(id).map(|shell| Rc::clone(&shell.surfaces)));
    if let Some(surfaces) = surfaces {
        surfaces.restack();
    }
}

/// Opens the chrome of a browser window that is about to appear.
#[cfg(feature = "embed-shell")]
pub(super) fn open_surfaces_with_frame(id: ShellId) {
    let shell = SHELLS.with_borrow(|shells| {
        shells
            .get(id)
            .map(|shell| (Rc::clone(&shell.surfaces), Rc::clone(&shell.app)))
    });
    if let Some((surfaces, app)) = shell {
        surfaces.open_with_frame(&app);
    }
}

#[cfg(feature = "embed-shell")]
pub(super) fn refresh_titlebar_from_frame(id: ShellId) {
    let Some((app, metrics)) = SHELLS.with_borrow(|shells| {
        shells.get(id).map(|shell| {
            let metrics = shell.titlebar.refresh_from_frame();
            (Rc::clone(&shell.app), metrics)
        })
    }) else {
        return;
    };
    if let Some(metrics) = metrics {
        reentrancy::defer_or_run(&app, Some(id), move |cx| {
            with_live(id, |live| {
                live.update_session_direct(cx, |s, cx, snap| {
                    let _changes = s.set_native_titlebar(metrics, cx);
                    snap.record_native_titlebar(metrics);
                });
            });
        });
    }
}

#[cfg(not(feature = "embed-shell"))]
fn raise_reveal(window: &gpui::Window, parent: NonZeroIsize) -> gpui::Result<()> {
    let raw = HasWindowHandle::window_handle(window)
        .ok()
        .map(|handle| handle.as_raw());
    let Some(RawWindowHandle::Win32(raw)) = raw else {
        return Err(std::io::Error::other("the reveal probe has no Win32 window").into());
    };
    let reveal = HWND(raw.hwnd.get() as *mut c_void);
    // SAFETY: The hosted child is live on this thread. Only its sibling order changes.
    unsafe {
        SetWindowPos(
            reveal,
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    }?;
    // SAFETY: The frame still owns the hosted child on this thread.
    let top = unsafe { GetWindow(HWND(parent.get() as *mut c_void), GW_CHILD) }?;
    eprintln!("embed: reveal probe on top after raise = {}", reveal == top);
    Ok(())
}

#[cfg(not(feature = "embed-shell"))]
struct Reveal {
    _surface: Option<SurfaceRegistration>,
}

#[cfg(not(feature = "embed-shell"))]
impl Render for Reveal {
    fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(gpui::white())
            .text_color(gpui::black())
            .child(t!("embed-spike-reveal-probe"))
    }
}

#[cfg(not(feature = "embed-shell"))]
fn place(hwnd: HWND, width: i32, height: i32) {
    // SAFETY: The instance owns the live child HWND and uses parent-client coordinates.
    if let Err(error) = unsafe {
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            width.max(1),
            height.max(1),
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
    } {
        eprintln!("embed: positioning the child failed: {error}");
    }
}

#[cfg(not(feature = "embed-shell"))]
fn native_handle(window: &gpui::Window) -> Option<HWND> {
    let raw = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(raw) = raw.as_raw() else {
        return None;
    };
    Some(HWND(raw.hwnd.get() as *mut c_void))
}

#[cfg(not(feature = "embed-shell"))]
fn register_surface(
    window: &gpui::Window,
    owner: &Rc<InputState>,
    kind: SurfaceKind,
) -> Option<SurfaceRegistration> {
    let hwnd = native_handle(window)?;
    match SurfaceRegistration::new(hwnd, owner, kind) {
        Ok(surface) => Some(surface),
        Err(error) => {
            logging::write(
                Level::Error,
                &format!("embed: native surface registration failed: {error}"),
            );
            None
        }
    }
}

#[cfg(not(feature = "embed-shell"))]
fn show_child(hwnd: HWND, visible: bool) {
    // SAFETY: A hosted child stays on the creating thread. This changes visibility without activation.
    let _was_visible = unsafe { ShowWindow(hwnd, if visible { SW_SHOWNA } else { SW_HIDE }) };
}

#[cfg(not(feature = "embed-shell"))]
struct Chrome {
    inverted: bool,
    menu: Rc<NativeMenu>,
    input: Rc<InputState>,
    _surface: Option<SurfaceRegistration>,
}

#[cfg(not(feature = "embed-shell"))]
impl Chrome {
    fn open_menu(
        &self,
        position: gpui::Point<gpui::Pixels>,
        window: &gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if !self.input.is_presented() || self.menu.opening.replace(true) {
            return;
        }
        let generation = self.menu.generation.get().wrapping_add(1);
        self.menu.generation.set(generation);
        let options = WindowOptions {
            kind: gpui::WindowKind::AnchoredPopup(PopupOptions {
                parent: window.window_handle(),
                anchor_rect: Bounds::new(position, size(px(0.0), px(0.0))),
                anchor: PopupAnchor::BottomLeft,
                gravity: PopupGravity::BottomRight,
                constraint_adjustment: PopupConstraintAdjustment::SLIDE_X
                    | PopupConstraintAdjustment::SLIDE_Y,
                offset: point(px(0.0), px(0.0)),
                grab: true,
            }),
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.0), px(0.0)),
                size(px(180.0), px(52.0)),
            ))),
            focus: true,
            ..WindowOptions::default()
        };
        let menu = Rc::clone(&self.menu);
        let owner = Rc::clone(&self.input);
        let reset = Rc::downgrade(&menu);
        let opening = cx.open_window(options, move |window, cx| {
            menu.window.set(Some(gpui::Window::window_handle(window)));
            let surface = register_surface(window, &owner, SurfaceKind::GrabbingPopup);
            cx.new(|cx| {
                let focus = cx.focus_handle();
                window.focus(&focus, cx);
                Menu {
                    focus,
                    menu: Rc::downgrade(&menu),
                    generation,
                    _surface: surface,
                }
            })
        });
        let task = cx.spawn(async move |_, _| {
            if let Err(error) = opening.await {
                if let Some(menu) = reset.upgrade()
                    && menu.generation.get() == generation
                {
                    menu.opening.set(false);
                }
                eprintln!("embed: opening the spike menu failed: {error}");
            }
        });
        self.menu.task.replace(Some(task));
    }
}

#[cfg(not(feature = "embed-shell"))]
impl Render for Chrome {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (background, foreground) = if self.inverted {
            (gpui::white(), gpui::black())
        } else {
            (gpui::black(), gpui::white())
        };
        let label = t!("embed-spike-chrome-click");
        let menu = t!("embed-spike-open-menu");
        div()
            .size_full()
            .bg(background)
            .text_color(foreground)
            .child(t!("embed-spike-chrome-title"))
            .child(
                div()
                    .id("embed-spike-color")
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .child(label)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.inverted = !view.inverted;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("embed-spike-menu")
                    .role(Role::Button)
                    .aria_label(menu.clone())
                    .child(menu)
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|view, event: &gpui::MouseDownEvent, window, cx| {
                            view.open_menu(event.position, window, cx);
                        }),
                    ),
            )
    }
}

#[cfg(not(feature = "embed-shell"))]
struct Menu {
    focus: gpui::FocusHandle,
    menu: std::rc::Weak<NativeMenu>,
    generation: u64,
    _surface: Option<SurfaceRegistration>,
}

#[cfg(not(feature = "embed-shell"))]
impl Drop for Menu {
    fn drop(&mut self) {
        if let Some(menu) = self.menu.upgrade()
            && menu.generation.get() == self.generation
        {
            menu.window.set(None);
            menu.opening.set(false);
        }
    }
}

#[cfg(not(feature = "embed-shell"))]
impl Render for Menu {
    fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
        let label = t!("embed-spike-close-menu");
        div()
            .size_full()
            .bg(gpui::white())
            .text_color(gpui::black())
            .id("embed-spike-menu-root")
            .role(Role::Menu)
            .track_focus(&self.focus)
            .on_key_down(|event: &gpui::KeyDownEvent, window, _| {
                if event.keystroke.key == "escape" {
                    window.remove_window();
                }
            })
            .child(
                div()
                    .id("embed-spike-menu-close")
                    .role(Role::MenuItem)
                    .aria_label(label.clone())
                    .child(label)
                    .on_click(|_, window, _| window.remove_window()),
            )
    }
}

#[unsafe(no_mangle)]
extern "C" fn kr_ui_is_supported(abi_version: u32) -> bool {
    guard(false, || {
        let supported = abi_version == KR_UI_ABI_VERSION && !runtime::is_terminated();
        #[cfg(feature = "embed-shell")]
        if supported {
            runtime::warm_up_graphics();
        }
        supported
    })
}

#[unsafe(no_mangle)]
extern "C" fn kr_ui_platform_name() -> *const c_char {
    guard(c"windows".as_ptr(), || c"windows".as_ptr())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn kr_ui_create(params: *const KrCreateParams, out: *mut KrShellUI) -> KrResult {
    guard(KrResult_KR_ERR_PLATFORM, || {
        // SAFETY: The caller supplies call-scoped input and writable output prefixes.
        unsafe { create(params, out) }
    })
}

struct Reservation(ShellId);

impl Drop for Reservation {
    fn drop(&mut self) {
        SHELLS.with_borrow_mut(|shells| shells.cancel(self.0));
    }
}

unsafe fn create(params: *const KrCreateParams, out: *mut KrShellUI) -> KrResult {
    let created_at = Instant::now();
    if out.is_null() {
        return KrResult_KR_ERR_INVALID_ARGUMENT;
    }
    // SAFETY: The caller supplies the size prefix for the input and the output.
    let Some(params) = (unsafe { Record::new(params) }) else {
        return KrResult_KR_ERR_INVALID_ARGUMENT;
    };
    // SAFETY: The caller initialized the size prefix of the writable output.
    let out_size = unsafe { out.cast::<usize>().read_unaligned() };
    let minimum = offset_of!(KrShellUI, set_ui_text);
    if out_size != 0 && out_size < minimum {
        return KrResult_KR_ERR_INVALID_ARGUMENT;
    }
    let (Some(version), Some(parent), Some(browser)) = (
        field!(params, KrCreateParams, abi_version),
        field!(params, KrCreateParams, parent_window),
        field!(params, KrCreateParams, browser),
    ) else {
        return KrResult_KR_ERR_INVALID_ARGUMENT;
    };
    // SAFETY: The browser table provided by the caller starts with its size.
    let Some(host) =
        (unsafe { Record::new(browser) }).and_then(|record| BrowserCallbacks::read(&record))
    else {
        return KrResult_KR_ERR_INVALID_ARGUMENT;
    };
    if version != KR_UI_ABI_VERSION {
        return KrResult_KR_ERR_VERSION;
    }
    if runtime::is_terminated() {
        return KrResult_KR_ERR_UNSUPPORTED;
    }
    if parent.is_null() {
        return KrResult_KR_ERR_INVALID_ARGUMENT;
    }
    let secondary =
        field!(params, KrCreateParams, flags).unwrap_or_default() & KR_CREATE_HOSTED_SHELL != 0;
    let theme = if let Some(initial) =
        field!(params, KrCreateParams, initial_theme).filter(|ptr| !ptr.is_null())
    {
        // SAFETY: The browser supplies its initial theme for the duration of create.
        let Some(initial) = (unsafe { window_abi::read_theme(initial) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        initial
    } else {
        Theme::default()
    };
    let Some(id) = SHELLS.with_borrow_mut(|shells| shells.reserve()) else {
        return KrResult_KR_ERR_PLATFORM;
    };
    let _reservation = Reservation(id);
    // SAFETY: A supplied browser table and its callback context follow the create contract.
    let registration = unsafe { LogRegistration::install(browser) };
    // SAFETY: The same browser table and context remain live for the shell lifetime.
    let host_focus = unsafe { HostFocus::from_browser(browser) };
    match Shell::new(
        id,
        HWND(parent),
        registration,
        host_focus,
        Rc::new(host),
        theme,
        created_at,
    ) {
        Ok(shell) => {
            let published = SHELLS.with_borrow_mut(|shells| shells.publish(id, Rc::new(shell)));
            if published.is_err() {
                return KrResult_KR_ERR_PLATFORM;
            }
            if !secondary {
                set_presented(id.as_opaque(), true);
                if shell_for(id.as_opaque()).is_none() {
                    return KrResult_KR_ERR_PLATFORM;
                }
            }
            // SAFETY: The ABI table contains integers, raw pointers and nullable extern
            // callbacks. The zero representation is valid for these fields.
            let mut table: KrShellUI = unsafe { std::mem::zeroed() };
            table.struct_size = if out_size == 0 {
                minimum
            } else {
                out_size.min(size_of::<KrShellUI>())
            };
            table.self_ = id.as_opaque();
            table.destroy = Some(destroy);
            table.set_presented = Some(set_presented);
            tab_abi::install(&mut table);
            crate::folder_abi::install(&mut table);
            window_abi::install(&mut table);
            menu_abi::install(&mut table);
            navigation_abi::install(&mut table);
            workspace_abi::install(&mut table);
            #[cfg(feature = "embed-shell")]
            crate::boost_abi::install(&mut table);
            settings_abi::install(&mut table);
            crate::search_engines_abi::install(&mut table);
            crate::import_abi::install(&mut table);
            crate::containers_abi::install(&mut table);
            address_abi::install(&mut table);
            browser_tools_abi::install(&mut table);
            notification_abi::install(&mut table);
            url_drop_target::install(&mut table);
            crate::downloads_abi::install(&mut table);
            #[cfg(feature = "embed-shell")]
            {
                crate::inbox_abi::install(&mut table);
                crate::library_abi::install(&mut table);
                crate::quick_window_abi::install(&mut table);
                crate::dictation_abi::install(&mut table);
                crate::onboarding_abi::install(&mut table);
            }
            crate::media_abi::install(&mut table);
            crate::privacy_abi::install(&mut table);
            #[cfg(feature = "embed-shell")]
            crate::multi_page_abi::install(&mut table);
            // SAFETY: The supplied output extent covers exactly this prefix.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    (&raw const table).cast::<u8>(),
                    out.cast::<u8>(),
                    table.struct_size,
                );
            }
            crate::stats::log_shell_creation(created_at);
            KrResult_KR_OK
        }
        Err(error) => {
            logging::write(
                Level::Error,
                &format!("embed: creating the shell failed: {error:#}"),
            );
            KrResult_KR_ERR_PLATFORM
        }
    }
}

fn shell_for(handle: *mut c_void) -> Option<Rc<Shell>> {
    let id = ShellId::from_opaque(handle)?;
    SHELLS.with_borrow(|shells| shells.get(id))
}

#[cfg(feature = "embed-shell")]
pub(super) fn dismiss_folder_menu_from_input(id: ShellId, serial: u32) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |session, cx, _| {
                session.dismiss_folder_menu_from_host(serial, cx);
            });
        });
    });
}

#[cfg(feature = "embed-shell")]
pub(super) fn dismiss_menu_from_input(id: ShellId, menu_id: NonZeroU32) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |s, cx, snap| {
                let _update = s.dismiss_menu(menu_id, cx);
                snap.menu_id = s.menu().map(|open| open.request.id);
                snap.menu_kind = s.menu().map(|open| open.request.kind);
            });
        });
    });
}

#[cfg(feature = "embed-shell")]
pub(super) fn try_glance_prompt_key(id: ShellId, dismiss: bool) -> bool {
    read_live(id, |shell| {
        reentrancy::with_app_update(&shell.app, |cx| {
            let prompt = shell.session.read(cx).glance_prompt();
            let Some(identity) =
                prompt.and_then(kr_core::model::multi_page::glance::GlanceState::identity)
            else {
                return false;
            };
            if dismiss {
                shell.session.update(cx, |session, cx| {
                    session.answer_glance_prompt(identity, true, cx);
                });
                true
            } else {
                ShellSession::focus_glance_prompt(&shell.session, cx)
            }
        })
        .unwrap_or(false)
    })
    .unwrap_or(false)
}

#[cfg(feature = "embed-shell")]
pub(super) fn try_cancel_inline_rename_key(id: ShellId) -> bool {
    read_live(id, |live| {
        live.app
            .try_update(|cx| live.session.read(cx).inline_rename_active())
            == Some(true)
    })
    .unwrap_or(false)
        && {
            cancel_inline_rename_from_input(id);
            true
        }
}

#[cfg(feature = "embed-shell")]
pub(super) fn cancel_inline_rename_from_input(id: ShellId) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            if live.session.read(cx).inline_rename_active() {
                live.update_session_direct(cx, |s, cx, _| {
                    s.cancel_inline_rename_from_host(cx);
                });
            }
        });
    });
}

/// A press outside the sidebar's Space form takes the keyboard from it. The
/// form stays open.
#[cfg(feature = "embed-shell")]
pub(super) fn leave_space_creation_from_input(id: ShellId) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |session, cx, _| {
                session.leave_space_creation_text(cx);
            });
        });
    });
}

#[cfg(feature = "embed-shell")]
pub(super) fn dismiss_address_edit_menu_from_input(id: ShellId) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |s, cx, _| s.dismiss_address_edit_menu(cx));
        });
    });
}

/// Dismisses the search bar for a press outside it, before the press is
/// dispatched (`shell_view.cpp:1327-1336, 2637-2644`).
#[cfg(feature = "embed-shell")]
pub(super) fn dismiss_command_bar_from_input(id: ShellId) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |s, cx, _| s.dismiss_address(cx));
        });
    });
}

/// The Library panel's hosted child window, once it has opened.
#[cfg(feature = "embed-shell")]
pub(super) fn library_hwnd(id: ShellId) -> Option<HWND> {
    // Hit tests ask for this too, and those can arrive at any time.
    SHELLS
        .with(|shells| shells.try_borrow().ok()?.get(id))
        .and_then(|shell| {
            shell
                .surfaces
                .surface_hwnd(kr_shell::ChromeSurface::Library)
        })
}

/// Closes the Library for a press outside it, before the press is dispatched.
#[cfg(feature = "embed-shell")]
pub(super) fn dismiss_library_from_input(id: ShellId) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |s, cx, _| s.dismiss_library(cx));
        });
    });
}

#[cfg(feature = "embed-shell")]
pub(super) fn cancel_inline_rename_from_chrome(id: ShellId, rename: gpui::EntityId) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| {
            live.update_session_direct(cx, |session, cx, _| {
                session.cancel_inline_rename_after_press(rename, cx);
            });
        });
    });
}

#[cfg(feature = "embed-shell")]
fn effective_window_state(mut state: WindowState, activation: Option<bool>) -> WindowState {
    if let Some(active) = activation {
        state.flags.set(WindowFlag::Active, active);
    }
    state
}

#[cfg(feature = "embed-shell")]
fn apply_window_state(store: &mut Store, state: WindowState) -> (Changes, bool) {
    let update = store.set_window_state(state);
    (update.changes, update.refresh_downloads)
}

#[cfg(feature = "embed-shell")]
fn dispatch_window_activation(shell: &Shell, refresh_downloads: bool, cx: &mut App) {
    if refresh_downloads {
        let id = shell.id;
        cx.defer(move |cx| with_live(id, |live| live.host.refresh_downloads(cx)));
    }
}

/// A popup can lose activation without the already inactive frame publishing another state.
#[cfg(feature = "embed-shell")]
pub(super) fn queue_window_activation(id: ShellId) {
    reentrancy::defer_native_activation(id, move |cx| {
        with_live(id, |shell| {
            let input = shell.input.state();
            if !input.is_presented() {
                return;
            }
            let previous = shell.session.read(cx).window_state();
            let updated = effective_window_state(previous, input.window_activation());
            if previous.flags != updated.flags {
                let refresh = shell.apply_in_app(cx, |store, _| apply_window_state(store, updated));
                dispatch_window_activation(shell, refresh, cx);
            }
        });
    });
}

/// A native move, size or system-menu loop started or ended: pending caption
/// and horizontal leave work no longer applies (`shell_view.cpp:354-381`).
#[cfg(feature = "embed-shell")]
pub(super) fn on_frame_loop_changed(id: ShellId) {
    // Runs from window procedures and SDK callbacks: never panic on a busy registry.
    let shell = SHELLS
        .try_with(|shells| shells.try_borrow().ok().and_then(|shells| shells.get(id)))
        .ok()
        .flatten();
    if let Some(shell) = shell {
        shell.reveals.cancel_for_frame_loop();
    }
}

/// The toolbar reveal finished sliding in. The native caption buttons appear
/// now, with the strip, not before it (`shell_view.cpp:4048-4061`).
#[cfg(feature = "embed-shell")]
pub(super) fn on_toolbar_reveal_settled(id: ShellId) {
    let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) else {
        return;
    };
    reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
        with_live(id, |live| live.sync_titlebar(cx));
    });
}

#[cfg(feature = "embed-shell")]
pub(super) fn on_popup_destroyed(id: ShellId, hwnd: HWND) {
    with_live(id, |live| {
        live.embed_host.on_popup_destroyed(hwnd);
    });
}

pub(super) fn with_live(id: ShellId, action: impl FnOnce(&Shell)) {
    if let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) {
        action(&shell);
    }
}

#[cfg(feature = "embed-shell")]
pub(super) fn read_live<R>(id: ShellId, action: impl FnOnce(&Shell) -> R) -> Option<R> {
    SHELLS
        .with_borrow(|shells| shells.get(id))
        .map(|shell| action(&shell))
}

pub(super) fn with_shell<T: Copy>(
    handle: *mut c_void,
    fallback: T,
    action: impl FnOnce(&Shell) -> T,
) -> T {
    with_live_shell(handle, fallback, fallback, action)
}

fn with_live_shell<T: Copy>(
    handle: *mut c_void,
    missing: T,
    failed: T,
    action: impl FnOnce(&Shell) -> T,
) -> T {
    match catch_unwind(AssertUnwindSafe(|| {
        shell_for(handle).map_or(missing, |shell| action(&shell))
    })) {
        Ok(result) => result,
        Err(payload) => {
            // Invalidate the instance before releasing native resources. No
            // later host call should observe a partially updated shell.
            let _payload = ManuallyDrop::new(payload);
            destroy(handle);
            failed
        }
    }
}

pub(super) fn with_result(
    handle: *mut c_void,
    action: impl FnOnce(&Shell) -> KrResult,
) -> KrResult {
    with_live_shell(
        handle,
        KrResult_KR_ERR_INVALID_ARGUMENT,
        KrResult_KR_ERR_PLATFORM,
        action,
    )
}

pub(super) fn guard<T>(fallback: T, action: impl FnOnce() -> T) -> T {
    match catch_unwind(AssertUnwindSafe(action)) {
        Ok(result) => result,
        Err(payload) => {
            // A custom panic payload can itself panic when dropped.
            let _payload = ManuallyDrop::new(payload);
            fallback
        }
    }
}

extern "C" fn set_presented(handle: *mut c_void, presented: bool) {
    with_shell(handle, (), |shell| {
        let previous = shell
            .input
            .present(presented)
            .and_then(|id| SHELLS.with_borrow(|shells| shells.get(id)));
        let closed = previous.as_ref().and_then(|old| old.show(false));
        let own_closed = shell.show(presented && shell.input.state().is_presented());
        if let Some(id) = own_closed.filter(|_| shell.is_live()) {
            let shell_id = shell.id;
            reentrancy::defer_or_run(&shell.app, Some(shell_id), move |cx| {
                if let Some(live) = SHELLS.with_borrow(|shells| shells.get(shell_id)) {
                    live.host.menu_closed(cx, id);
                }
            });
        }
        if let Some((old, id)) = previous.zip(closed).filter(|(old, _)| old.is_live()) {
            let old_id = old.id;
            reentrancy::defer_or_run(&old.app, Some(old_id), move |cx| {
                if let Some(live) = SHELLS.with_borrow(|shells| shells.get(old_id)) {
                    live.host.menu_closed(cx, id);
                }
            });
        }
    });
}

extern "C" fn destroy(handle: *mut c_void) {
    guard((), || {
        if let Some(id) = ShellId::from_opaque(handle)
            && let Some(shell) = SHELLS.with_borrow_mut(|shells| shells.remove(id))
        {
            crate::native_input::clear_drain_wake();
            // Invalidate identity before Win32 teardown, and close GPUI windows only outside App/host leases.
            #[cfg(feature = "embed-shell")]
            {
                shell.alive.set(false);
                let cover = shell.snapshot.borrow().onboarding;
                if let Some(cover) = cover {
                    shell.host.onboarding_interrupted(cover.unreported);
                }
            }
            let closed = reentrancy::with_app_update(&shell.app, |cx| {
                #[cfg(feature = "embed-shell")]
                {
                    // Tool windows go first: a closing Settings window must not
                    // hand activation back to a frame that is going away. The
                    // reports reach the browser before this update returns.
                    shell.embed_host.close(cx);
                    shell.session.update(cx, ShellSession::close_for_destroy);
                }
                shell.close_in_app(cx);
            });
            if closed.is_none() {
                #[cfg(feature = "embed-shell")]
                {
                    let surfaces = Rc::clone(&shell.surfaces);
                    reentrancy::defer_or_run(&shell.app, None, move |cx| {
                        surfaces.close(cx);
                    });
                }
                #[cfg(not(feature = "embed-shell"))]
                {
                    let reveal = shell.reveal.take();
                    let chrome = shell.chrome.take();
                    reentrancy::defer_or_run(&shell.app, None, move |cx| {
                        if let Some(reveal) = reveal {
                            let _closed = reveal.update(cx, |_, window, _| window.remove_window());
                        }
                        if let Some(chrome) = chrome {
                            let _closed = chrome.update(cx, |_, window, _| window.remove_window());
                        }
                    });
                }
            }
            drop(shell);
        }
    });
}

#[unsafe(no_mangle)]
extern "C" fn kr_ui_shutdown() -> KrResult {
    guard(KrResult_KR_ERR_PLATFORM, shutdown)
}

fn shutdown() -> KrResult {
    if !SHELLS.with_borrow(|shells| shells.is_empty()) {
        return KrResult_KR_ERR_INVALID_ARGUMENT;
    }
    match runtime::shutdown() {
        Ok(()) => KrResult_KR_OK,
        Err(error) => {
            logging::write(
                Level::Error,
                &format!("embed: shutting down the runtime failed: {error}"),
            );
            KrResult_KR_ERR_INVALID_ARGUMENT
        }
    }
}
