//! Shell identity, presentation and explicit lifetime on the host UI thread.

pub(crate) mod chrome;
mod exports;
pub(crate) mod input_actions;
pub(crate) mod session;

use crate::{
    browser_abi::BrowserCallbacks,
    host::EmbedHost,
    host_channel::ChannelRegistration,
    input::{HostFocus, InputState},
    platform::{
        NativeWindow,
        input::InputRegistration,
        native_titlebar::{CaptionFloorSource, NativeTitleBar},
        popup_backdrop, runtime,
    },
    problems, reentrancy,
    registry::{ShellId, ShellRegistry},
    reveal::RevealController,
    session_browser::EmbedBrowser,
    snapshot::{GeometryCache, ShellSnapshot},
    stats::ShellRenderStats,
    surfaces::{SteadySurfaces, SurfacePlacement},
    window_backdrop::WindowBackdropCache,
};
use gpui::{App, ApplicationHandle, Entity, Subscription};
use kr_abi_types::{KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_ERR_PLATFORM};
use kr_core::{model::window::Theme, state::store::Changes};
use kr_shell::{Browser, ShellHost, ShellSession, create_session_with_theme};
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    mem::ManuallyDrop,
    num::NonZeroU32,
    rc::Rc,
    time::Instant,
};

thread_local! {
    // Hosts may terminate without calling `kr_ui_shutdown`. Never let TLS
    // destructors drop live shells, GPUI entities, or windows under the loader lock.
    pub(super) static SHELLS: RefCell<ManuallyDrop<ShellRegistry<Shell>>> =
        RefCell::new(ManuallyDrop::new(ShellRegistry::new()));
}

pub(super) struct Shell {
    pub(super) host: Rc<BrowserCallbacks>,
    _browser: Rc<EmbedBrowser>,
    session: Entity<ShellSession>,
    snapshot: Rc<RefCell<ShellSnapshot>>,
    geometry: RefCell<GeometryCache>,
    backdrop: RefCell<WindowBackdropCache>,
    publishing_geometry: Cell<bool>,
    pending_publish: Cell<bool>,
    surfaces: Rc<SteadySurfaces>,
    titlebar: NativeTitleBar,
    reveals: RevealController,
    embed_host: Rc<EmbedHost>,
    observer: RefCell<Option<Subscription>>,
    popup_observers: RefCell<Option<[Subscription; 2]>>,
    alive: Rc<Cell<bool>>,
    stats: Rc<ShellRenderStats>,
    pub(super) id: ShellId,
    input: InputRegistration,
    pub(super) app: Rc<ApplicationHandle>,
    _channel: ChannelRegistration,
    #[cfg(target_os = "linux")]
    linux_detach_pending: Rc<Cell<bool>>,
}

impl Shell {
    pub(crate) fn new(
        id: ShellId,
        frame: NativeWindow,
        channel: ChannelRegistration,
        host_focus: Option<HostFocus>,
        host: Rc<BrowserCallbacks>,
        theme: Theme,
        created_at: Instant,
    ) -> gpui::Result<Self> {
        let app = runtime::attach(frame)?;
        let input = InputRegistration::new(id, frame, host_focus)?;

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
                    popup_backdrop::install(theme.dark, cx);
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
                    #[cfg(windows)]
                    crate::glass_abi::share_page(frame, &host, cx);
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
                #[cfg(target_os = "linux")]
                linux_detach_pending: Rc::new(Cell::new(false)),
                app,
                _channel: channel,
            })
        }
    }

    pub(super) fn is_live(&self) -> bool {
        SHELLS.with_borrow(|shells| shells.get(self.id).is_some())
    }

    pub(super) fn input_state(&self) -> &Rc<InputState> {
        self.input.state()
    }

    pub(super) const fn surfaces(&self) -> &Rc<SteadySurfaces> {
        &self.surfaces
    }

    pub(crate) fn show(&self, presented: bool) -> Option<NonZeroU32> {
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
                #[cfg(target_os = "linux")]
                if !presented {
                    shell.embed_host.close(cx);
                    shell.surfaces.close(cx);
                }
            });
            None
        }
    }

    pub(crate) fn close_in_app(&self, cx: &mut App) {
        let _prior = self.input.present(false);
        {
            self.alive.set(false);
            self.reveals.cancel_all();
            self.titlebar.reset();
            drop(self.popup_observers.borrow_mut().take());
            drop(self.observer.borrow_mut().take());
            self.embed_host.close(cx);
            self.surfaces.close(cx);
            #[cfg(windows)]
            crate::glass_abi::stop_sharing_page(self.frame(), cx);
        }
    }

    /// The browser window that this shell belongs to.
    #[cfg(windows)]
    pub(crate) fn frame(&self) -> NativeWindow {
        self.input.state().frame()
    }

    #[cfg(target_os = "linux")]
    fn finish_linux_detach(&self) {
        self.linux_detach_pending.set(true);
        let pending = Rc::clone(&self.linux_detach_pending);
        let surfaces = Rc::clone(&self.surfaces);
        let host = Rc::clone(&self.embed_host);
        runtime::later(move |cx| {
            if pending.replace(false) {
                host.close(cx);
                surfaces.detach_frame(cx);
            }
        });
    }

    #[cfg(target_os = "linux")]
    fn drain_linux_detach(&self) {
        if self.linux_detach_pending.get() {
            let _closed = reentrancy::with_app_update(&self.app, |cx| {
                self.linux_detach_pending.set(false);
                self.embed_host.close(cx);
                self.surfaces.detach_frame(cx);
            });
        }
    }

    #[cfg(target_os = "linux")]
    fn finish_linux_bind(&self) {
        self.surfaces.open_with_frame(&self.app);
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        let _prior = self.input.present(false);
        {
            self.alive.set(false);
            self.reveals.cancel_all();
            self.titlebar.reset();
            drop(self.popup_observers.borrow_mut().take());
            drop(self.observer.borrow_mut().take());
        }
        #[cfg(target_os = "linux")]
        runtime::free_frame(self.id);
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

pub(super) fn record_input_elapsed(id: ShellId, elapsed: std::time::Duration, hover: bool) {
    let _recorded = SHELLS.try_with(|shells| {
        if let Some(shell) = shells.try_borrow().ok().and_then(|shells| shells.get(id)) {
            shell.stats.input_elapsed(elapsed, hover);
        }
    });
}

pub(crate) fn shell_for(handle: *mut c_void) -> Option<Rc<Shell>> {
    let id = ShellId::from_opaque(handle)?;
    SHELLS.with_borrow(|shells| shells.get(id))
}

pub(super) fn with_live(id: ShellId, action: impl FnOnce(&Shell)) {
    if let Some(shell) = SHELLS.with_borrow(|shells| shells.get(id)) {
        action(&shell);
    }
}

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
    problems::contain(ShellId::from_opaque(handle), || {
        shell_for(handle).map_or(missing, |shell| action(&shell))
    })
    .unwrap_or_else(|| {
        // Invalidate the instance before releasing native resources. No
        // later host call should observe a partially updated shell.
        exports::destroy(handle);
        failed
    })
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
    problems::contain(None, action).unwrap_or(fallback)
}
