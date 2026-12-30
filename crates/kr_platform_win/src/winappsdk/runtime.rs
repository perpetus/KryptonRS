//! Windows App SDK 2.7.0 runtime bootstrap, UI-thread `Windows.System`
//! `DispatcherQueue` lifecycle, session Solid fallback, and explicit
//! `cx.on_app_quit` teardown.
//!
//! ## COM apartment & lifetime rules
//! - Microsoft's `MddBootstrapInitialize2` requires COM to be initialized on the
//!   calling thread and holds a Dynamic Dependency Lifetime Manager (DDLM) COM
//!   reference in the apartment.
//! - We run bootstrap on a dedicated short-lived `std::thread` (never GPUI's
//!   background pool): `CoInitializeEx(None, COINIT_MULTITHREADED)` →
//!   `CoIncrementMTAUsage()` → `MddBootstrapInitialize2` → `CoUninitialize()`.
//! - The `CoIncrementMTAUsage` cookie is intentionally never released (per
//!   Microsoft Learn `combaseapi.h`: keeps the process MTA alive after the
//!   short-lived thread exits, and `CoDecrementMTAUsage` must never be called
//!   during process shutdown or `DllMain`).
//! - Following `KryptonUI/modules/shell/src/windowsMain/cpp/winui_runtime.cpp:201-239`,
//!   `MddBootstrapShutdown` is deliberately not called and the bootstrap DLL is
//!   not unloaded before process exit.
//! - `Windows.System.DispatcherQueueController` is created on GPUI's UI thread
//!   (`DQTYPE_THREAD_CURRENT | DQTAT_COM_NONE`, matching Microsoft Learn for an
//!   already-`OleInitialize`d UI thread) and retained in this `Global` until
//!   after all backdrop surfaces and controllers close on `cx.on_app_quit`.
//! - No WinRT/COM objects live in `static` or `thread_local` storage.

use std::ffi::OsStr;
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt as _};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Instant;

use gpui::{App, Global};
use kr_ui::ActiveTheme as _;
use windows::System::{DispatcherQueue, DispatcherQueueController};
use windows::UI::Composition::Compositor;
use windows::Win32::Foundation::{HMODULE, MAX_PATH};
use windows::Win32::System::Com::{
    COINIT_MULTITHREADED, CoIncrementMTAUsage, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW, GetModuleHandleW, GetProcAddress,
    LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LoadLibraryExW,
};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
};
use windows::core::{HRESULT, PCWSTR, s, w};

use super::BackdropMaterial;
use super::backdrop::BackdropSurfaceInner;
use super::bindings::{
    DesktopAcrylicController, DesktopAcrylicKind, MicaController, SystemBackdropConfiguration,
};
use super::titlebar_bindings::{
    AppWindow, AppWindowTitleBar, DispatcherQueue as MuiDispatcherQueue,
    DispatcherQueueController as MuiDispatcherController, IAppWindowStatics,
    IAppWindowTitleBarStatics, IInputNonClientPointerSourceStatics, InputNonClientPointerSource,
};

/// Pinned Windows App Runtime 2.7 constants (matching `cmake/WindowsAppSDK.cmake:30-33`).
const WINAPPSDK_MAJOR_MINOR: u32 = 0x0002_0007;
const WINAPPSDK_MIN_VERSION: u64 = 0x0002_0007_0000_0000;
const BOOTSTRAP_DLL_NAME: &str = "Microsoft.WindowsAppRuntime.Bootstrap.dll";

/// Session-wide latch tripped on any fatal backdrop error so we log the exact
/// failing call and HRESULT once and fall back to Solid for the rest of the
/// session.
static BACKDROP_FALLBACK_TO_SOLID: AtomicBool = AtomicBool::new(false);

pub(crate) fn is_session_fallback_solid() -> bool {
    BACKDROP_FALLBACK_TO_SOLID.load(Ordering::Acquire)
}

pub(crate) fn trip_session_fallback_solid(detail: &str) {
    if !BACKDROP_FALLBACK_TO_SOLID.swap(true, Ordering::AcqRel) {
        log::error!("winappsdk: {detail}; falling back to Solid for the rest of the session");
    }
    crate::system_theme::notify_backdrop_state_changed();
}

type MddBootstrapInitialize2Fn = unsafe extern "system" fn(
    major_minor_version: u32,
    version_tag: PCWSTR,
    min_version: u64,
    options: u32,
) -> HRESULT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BootstrapProgress {
    NotStarted,
    InFlight,
    Ready,
    Unavailable,
}

struct BootstrapCoordinator {
    state: Mutex<BootstrapProgress>,
    cv: Condvar,
}

static BOOTSTRAP: OnceLock<BootstrapCoordinator> = OnceLock::new();
static BOOTSTRAP_WORKER: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

fn bootstrap_coordinator() -> &'static BootstrapCoordinator {
    BOOTSTRAP.get_or_init(BootstrapCoordinator::new)
}

pub(crate) fn start_bootstrap() -> bool {
    let Ok(mut worker) = BOOTSTRAP_WORKER.lock() else {
        return false;
    };
    let bootstrap = bootstrap_coordinator();
    if !bootstrap.try_begin() {
        return false;
    }
    match std::thread::Builder::new()
        .name("kr-winappsdk-bootstrap".to_owned())
        .spawn(move || {
            let _ready = run_bootstrap_on_mta_thread(bootstrap);
        }) {
        Ok(handle) => {
            *worker = Some(handle);
            true
        }
        Err(error) => {
            log::warn!("winappsdk: failed to spawn bootstrap thread ({error})");
            bootstrap.finish(false);
            false
        }
    }
}

pub(crate) fn join_bootstrap() {
    let worker = BOOTSTRAP_WORKER
        .lock()
        .ok()
        .and_then(|mut worker| worker.take());
    if let Some(worker) = worker
        && worker.join().is_err()
    {
        log::warn!("winappsdk: bootstrap worker ended unexpectedly");
    }
}

impl BootstrapCoordinator {
    fn new() -> Self {
        Self {
            state: Mutex::new(BootstrapProgress::NotStarted),
            cv: Condvar::new(),
        }
    }

    fn try_begin(&self) -> bool {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *guard != BootstrapProgress::NotStarted {
            return false;
        }
        *guard = BootstrapProgress::InFlight;
        true
    }

    fn is_in_flight(&self) -> bool {
        let guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard == BootstrapProgress::InFlight
    }

    fn finish(&self, ready: bool) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = if ready {
            BootstrapProgress::Ready
        } else {
            BootstrapProgress::Unavailable
        };
        self.cv.notify_all();
    }

    fn wait_until_settled(&self) -> BootstrapProgress {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while *guard == BootstrapProgress::InFlight {
            guard = self
                .cv
                .wait(guard)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        *guard
    }
}

pub(crate) struct WinAppSdkRuntime {
    dispatcher_queue_controller: Option<DispatcherQueueController>,
    mui_dispatcher_controller: Option<MuiDispatcherController>,
    dispatcher_ready: bool,
    mui_dispatcher_ready: bool,
    warmed_composition: bool,
    surfaces: Vec<Weak<std::cell::RefCell<BackdropSurfaceInner>>>,
    titlebar_cleanups: Vec<Box<dyn FnOnce()>>,
    shut_down: bool,
}

impl Global for WinAppSdkRuntime {}

impl Drop for WinAppSdkRuntime {
    fn drop(&mut self) {
        if !self.shut_down {
            self.shutdown_inner();
        }
    }
}

impl WinAppSdkRuntime {
    fn new() -> Self {
        Self {
            dispatcher_queue_controller: None,
            mui_dispatcher_controller: None,
            dispatcher_ready: false,
            mui_dispatcher_ready: false,
            warmed_composition: false,
            surfaces: Vec::new(),
            titlebar_cleanups: Vec::new(),
            shut_down: false,
        }
    }

    fn shutdown_inner(&mut self) {
        if self.shut_down {
            return;
        }
        self.shut_down = true;
        for weak in self.surfaces.drain(..) {
            if let Some(surface) = weak.upgrade() {
                surface.borrow_mut().close_inner();
            }
        }
        for cleanup in self.titlebar_cleanups.drain(..) {
            cleanup();
        }
        self.mui_dispatcher_ready = false;
        if let Some(controller) = self.mui_dispatcher_controller.take()
            && let Err(error) = controller.ShutdownQueue()
        {
            log::warn!(
                "winappsdk: Microsoft.UI.Dispatching.DispatcherQueueController::ShutdownQueue failed with HRESULT 0x{:08x} ({error})",
                error.code().0.cast_unsigned()
            );
        }
        self.dispatcher_ready = false;
        if let Some(controller) = self.dispatcher_queue_controller.take()
            && let Err(error) = controller.ShutdownQueueAsync()
        {
            log::warn!(
                "winappsdk: Windows.System.DispatcherQueueController::ShutdownQueueAsync failed with HRESULT 0x{:08x} ({error})",
                error.code().0.cast_unsigned()
            );
        }
    }

    fn ensure_ui_dispatcher(&mut self) -> bool {
        if self.shut_down || is_session_fallback_solid() {
            return false;
        }
        if self.dispatcher_ready {
            return true;
        }

        if let Err(error) = self.install_system_dispatcher() {
            trip_session_fallback_solid(&format!(
                "CreateDispatcherQueueController failed with HRESULT 0x{:08x} ({error})",
                error.code().0.cast_unsigned()
            ));
            return false;
        }
        self.dispatcher_ready = true;
        true
    }

    fn install_system_dispatcher(&mut self) -> windows::core::Result<()> {
        // Use the current STA and retain only a controller this runtime created.
        if DispatcherQueue::GetForCurrentThread().is_err()
            && self.dispatcher_queue_controller.is_none()
        {
            let options = DispatcherQueueOptions {
                dwSize: u32::try_from(size_of::<DispatcherQueueOptions>()).unwrap_or(0),
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            };
            // SAFETY: Runs on the UI thread with initialized STA and the exact native struct.
            self.dispatcher_queue_controller =
                Some(unsafe { CreateDispatcherQueueController(options) }?);
        }
        Ok(())
    }

    fn ensure_mui_dispatcher(&mut self) -> bool {
        if self.shut_down {
            return false;
        }
        if self.mui_dispatcher_ready {
            return true;
        }
        let has_queue = MuiDispatcherQueue::GetForCurrentThread().is_ok();
        if !has_queue && self.mui_dispatcher_controller.is_none() {
            match MuiDispatcherController::CreateOnCurrentThread() {
                Ok(controller) => {
                    self.mui_dispatcher_controller = Some(controller);
                }
                Err(error) => {
                    log::warn!(
                        "winappsdk: Microsoft.UI.Dispatching.DispatcherQueueController::CreateOnCurrentThread failed ({error})"
                    );
                    return false;
                }
            }
        }
        self.mui_dispatcher_ready = true;
        true
    }

    /// Pre-warms WinAppSDK backdrop and `Windows.UI.Composition` activation
    /// factories off the popup-open critical path (run once on UI idle right
    /// after bootstrap finishes).
    fn warm_up_composition(&mut self) {
        if self.warmed_composition
            || !self.dispatcher_ready
            || self.shut_down
            || is_session_fallback_solid()
        {
            return;
        }
        self.warmed_composition = true;
        drop(DesktopAcrylicController::IsSupported());
        drop(MicaController::IsSupported());
        if let Ok(cfg) = SystemBackdropConfiguration::new()
            && let Ok(controller) = DesktopAcrylicController::new()
        {
            drop(controller.SetKind(DesktopAcrylicKind::Base));
            drop(controller.SetSystemBackdropConfiguration(&cfg));
            drop(controller.Close());
        }
        if let Ok(compositor) = Compositor::new() {
            if let Ok(visual) = compositor.CreateSpriteVisual() {
                drop(visual.Close());
            }
            if let Ok(clip) = compositor.CreateRectangleClip() {
                drop(clip.Close());
            }
            drop(compositor.Close());
        }
    }
}

fn ensure_global(cx: &mut App) {
    if cx.has_global::<WinAppSdkRuntime>() {
        return;
    }
    cx.set_global(WinAppSdkRuntime::new());
    cx.on_app_quit(|cx| {
        if cx.has_global::<WinAppSdkRuntime>() {
            cx.global_mut::<WinAppSdkRuntime>().shutdown_inner();
        }
        std::future::ready(())
    })
    .detach();
}

/// Starts dedicated-thread COM-initialized `MddBootstrapInitialize2` + UI-thread
/// `Windows.System.DispatcherQueue` warm-up if `material` uses WinAppSDK and
/// High Contrast is off.
pub(crate) fn warm_up_if_needed(material: BackdropMaterial, cx: &mut App) {
    if !material.uses_winappsdk() || cx.theme().system.high_contrast || is_session_fallback_solid()
    {
        return;
    }
    ensure_global(cx);
    if !start_bootstrap() {
        return;
    }
    let wait = cx
        .background_executor()
        .spawn(async { bootstrap_coordinator().wait_until_settled() == BootstrapProgress::Ready });
    cx.spawn(async move |cx| {
        if wait.await {
            cx.update(|cx| {
                if cx.has_global::<WinAppSdkRuntime>() {
                    let runtime = cx.global_mut::<WinAppSdkRuntime>();
                    if runtime.ensure_ui_dispatcher() {
                        runtime.warm_up_composition();
                    }
                }
            });
        }
    })
    .detach();
}

fn ensure_bootstrapped(cx: &mut App) -> bool {
    ensure_global(cx);
    if cx.global::<WinAppSdkRuntime>().shut_down {
        return false;
    }
    let bootstrap = bootstrap_coordinator();
    let _started = start_bootstrap();

    if bootstrap.is_in_flight() {
        let wait_started = Instant::now();
        let state = bootstrap.wait_until_settled();
        log::info!(
            "winappsdk: waited {:.2} ms on UI thread for in-flight bootstrap (state={state:?})",
            wait_started.elapsed().as_secs_f64() * 1000.0
        );
        state == BootstrapProgress::Ready
    } else {
        bootstrap.wait_until_settled() == BootstrapProgress::Ready
    }
}

/// Ensures the WinAppSDK runtime and UI-thread `Windows.System.DispatcherQueue`
/// are ready now.
///
/// If the dedicated bootstrap thread is still in flight, performs a bounded wait
/// (logged explicitly) rather than double-initializing. Returns `false` when
/// shut down, when a prior backdrop error tripped the session Solid fallback,
/// or when `Microsoft.WindowsAppRuntime.Bootstrap.dll` is unavailable.
pub(crate) fn ensure_dispatcher_ready(cx: &mut App) -> bool {
    if is_session_fallback_solid() {
        return false;
    }
    ensure_global(cx);
    if cx.global::<WinAppSdkRuntime>().dispatcher_ready {
        return true;
    }
    if !ensure_bootstrapped(cx) {
        return false;
    }

    cx.global_mut::<WinAppSdkRuntime>().ensure_ui_dispatcher()
}

pub(crate) fn prepare_system_composition(cx: &mut App) {
    if !gpui::system_composition_enabled() {
        return;
    }

    ensure_global(cx);
    let runtime = cx.global_mut::<WinAppSdkRuntime>();
    if runtime.shut_down || runtime.dispatcher_ready {
        return;
    }

    // The embedder calls before opening its native caption or chrome. A host
    // that already owns a queue retains ownership. A Microsoft.UI dispatcher
    // without a system queue must provision that queue through its controller.
    if DispatcherQueue::GetForCurrentThread().is_err() && runtime.mui_dispatcher_ready {
        log::warn!("winappsdk: existing UI dispatcher has no system queue for compositor effects");
        return;
    }
    if let Err(error) = runtime.install_system_dispatcher() {
        log::warn!("winappsdk: compositor effects will use the legacy fallback: {error}");
    }
}

/// Ensures WinAppSDK bootstrap and the UI-thread `Microsoft.UI.Dispatching`
/// `DispatcherQueue` are ready for `AppWindow` / `InputNonClientPointerSource`,
/// independent of popup backdrop fallback state.
pub(crate) fn ensure_titlebar_runtime(cx: &mut App) -> bool {
    ensure_global(cx);
    if cx.global::<WinAppSdkRuntime>().shut_down {
        return false;
    }
    if cx.global::<WinAppSdkRuntime>().mui_dispatcher_ready {
        return true;
    }
    if !ensure_bootstrapped(cx) {
        return false;
    }
    cx.global_mut::<WinAppSdkRuntime>().ensure_mui_dispatcher()
}

pub(crate) fn register_titlebar_cleanup(cleanup: Box<dyn FnOnce()>, cx: &mut App) {
    ensure_global(cx);
    let runtime = cx.global_mut::<WinAppSdkRuntime>();
    if runtime.shut_down {
        cleanup();
    } else {
        runtime.titlebar_cleanups.push(cleanup);
    }
}

pub(crate) fn register_surface(
    surface: &Rc<std::cell::RefCell<BackdropSurfaceInner>>,
    cx: &mut App,
) {
    ensure_global(cx);
    let runtime = cx.global_mut::<WinAppSdkRuntime>();
    runtime.surfaces.retain(|w| w.strong_count() > 0);
    runtime.surfaces.push(Rc::downgrade(surface));
}

pub(crate) fn is_shut_down(cx: &App) -> bool {
    cx.try_global::<WinAppSdkRuntime>()
        .is_some_and(|runtime| runtime.shut_down)
}

pub(crate) fn sync_open_backdrops(owner: Option<gpui::EntityId>, cx: &mut App) {
    let surfaces = collect_live_surfaces(cx);
    for surface in surfaces {
        let needs_runtime = {
            let inner = surface.borrow();
            if owner.is_some() && inner.theme_owner != owner {
                continue;
            }
            inner.needs_runtime_for_current_theme(cx)
        };
        let ready = if needs_runtime {
            ensure_dispatcher_ready(cx)
        } else {
            false
        };
        let mut inner = surface.borrow_mut();
        inner.sync_theme(ready, cx);
        inner.sync_glass(cx);
    }
}

pub(crate) fn handle_backdrop_state_change(cx: &mut App) {
    let surfaces = collect_live_surfaces(cx);
    let session_failed = is_session_fallback_solid();
    let mut notify_callbacks = Vec::new();
    for surface in surfaces {
        let mut inner = surface.borrow_mut();
        if session_failed || inner.has_target_failed() {
            inner.release_after_failure();
        } else {
            inner.emit_pending_applied_diagnostics();
        }
        inner.sync_glass(cx);
        if let Some(callback) = inner.on_change_callback() {
            notify_callbacks.push(callback);
        }
    }
    for callback in notify_callbacks {
        callback.invoke(cx);
    }
    cx.refresh_windows();
}

fn collect_live_surfaces(cx: &mut App) -> Vec<Rc<std::cell::RefCell<BackdropSurfaceInner>>> {
    if !cx.has_global::<WinAppSdkRuntime>() {
        return Vec::new();
    }
    let runtime = cx.global_mut::<WinAppSdkRuntime>();
    if runtime.shut_down {
        return Vec::new();
    }
    runtime.surfaces.retain(|w| w.strong_count() > 0);
    runtime.surfaces.iter().filter_map(Weak::upgrade).collect()
}

pub(crate) fn is_xaml_dll_loaded() -> bool {
    // SAFETY: `GetModuleHandleW` only inspects already-loaded modules in this process.
    unsafe { GetModuleHandleW(w!("Microsoft.UI.Xaml.dll")).is_ok() }
}

/// Runs `MddBootstrapInitialize2` on a dedicated MTA thread while pinning the
/// process MTA alive with an unreleased `CoIncrementMTAUsage` cookie so the
/// Dynamic Dependency Lifetime Manager COM reference outlives this thread.
fn run_bootstrap_on_mta_thread(coordinator: &BootstrapCoordinator) -> bool {
    // SAFETY: Runs on a fresh dedicated `std::thread` with no prior COM init.
    let com_hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let should_uninit = com_hr.is_ok();
    if com_hr.is_err() {
        log::warn!(
            "winappsdk: CoInitializeEx(COINIT_MULTITHREADED) failed with HRESULT 0x{:08x}; falling back to Solid",
            com_hr.0.cast_unsigned()
        );
        coordinator.finish(false);
        return false;
    }

    // SAFETY: Keeps the process MTA active after this worker thread calls
    // `CoUninitialize` and exits. Cookie is intentionally never released
    // (per Microsoft Learn `CoIncrementMTAUsage`, `CoDecrementMTAUsage` must
    // not be called during process shutdown).
    match unsafe { CoIncrementMTAUsage() } {
        Ok(_leaked_process_lifetime_cookie) => {}
        Err(error) => {
            log::warn!("winappsdk: CoIncrementMTAUsage failed ({error}); falling back to Solid");
            // SAFETY: Paired with `CoInitializeEx` succeeded above on this thread.
            unsafe { CoUninitialize() };
            coordinator.finish(false);
            return false;
        }
    }

    let ok = initialize_bootstrap_once();
    coordinator.finish(ok);
    if ok {
        // These are activation factories only. The real window, caption,
        // input source and dispatcher still belong to the window's STA.
        drop(windows_core::factory::<AppWindow, IAppWindowStatics>());
        drop(windows_core::factory::<
            AppWindowTitleBar,
            IAppWindowTitleBarStatics,
        >());
        drop(windows_core::factory::<
            InputNonClientPointerSource,
            IInputNonClientPointerSourceStatics,
        >());
    }
    crate::system_theme::prime_system_data();
    crate::interface_fonts::prime_directwrite();

    if should_uninit {
        // SAFETY: Paired with `CoInitializeEx` on this same dedicated thread;
        // the leaked `CoIncrementMTAUsage` cookie keeps the process MTA alive.
        unsafe { CoUninitialize() };
    }

    ok
}

fn initialize_bootstrap_once() -> bool {
    let Some(dir) = runtime_directory() else {
        log::warn!(
            "winappsdk: failed to locate module directory; falling back to Solid popup surfaces"
        );
        return false;
    };
    let dll_path = dir.join(BOOTSTRAP_DLL_NAME);
    if !dll_path.is_file() {
        log::warn!(
            "winappsdk: missing {} next to executable; run `cargo xtask winappsdk stage` (or `--release`) to enable Acrylic/Mica backdrops — falling back to Solid",
            dll_path.display()
        );
        return false;
    }

    let wide = to_wide_null(dll_path.as_os_str());
    // SAFETY: `wide` is NUL-terminated UTF-16; DLL is intentionally kept loaded
    // for process lifetime matching KryptonUI's `winui_runtime.cpp:201-239`.
    let module = unsafe {
        LoadLibraryExW(
            PCWSTR(wide.as_ptr()),
            None,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        )
    };
    let module = match module {
        Ok(module) => module,
        Err(error) => {
            log::warn!(
                "winappsdk: LoadLibraryExW({}) failed ({error}); falling back to Solid",
                dll_path.display()
            );
            return false;
        }
    };

    // SAFETY: `module` is a live loaded module handle and `"MddBootstrapInitialize2"` is NUL-terminated.
    let proc = unsafe { GetProcAddress(module, s!("MddBootstrapInitialize2")) };
    let Some(proc) = proc else {
        log::warn!(
            "winappsdk: MddBootstrapInitialize2 export missing in {}; falling back to Solid",
            dll_path.display()
        );
        return false;
    };

    // SAFETY: `MddBootstrapInitialize2` uses the documented C ABI in Windows App Runtime 2.7.
    let initialize: MddBootstrapInitialize2Fn = unsafe { std::mem::transmute(proc) };
    // SAFETY: `initialize` is the verified `MddBootstrapInitialize2` entry point from
    // the loaded bootstrap DLL; arguments match the Windows App Runtime 2.7 signature.
    let hr = unsafe {
        initialize(
            WINAPPSDK_MAJOR_MINOR,
            PCWSTR::null(),
            WINAPPSDK_MIN_VERSION,
            0,
        )
    };
    if hr.is_err() {
        log::warn!(
            "winappsdk: MddBootstrapInitialize2(2.7.0) failed with HRESULT 0x{:08x}; ensure Windows App Runtime 2.7 is installed — falling back to Solid",
            hr.0.cast_unsigned()
        );
        return false;
    }

    log::info!(
        "winappsdk: bootstrapped Windows App Runtime 2.7 from {}",
        dll_path.display()
    );
    true
}

pub(super) fn runtime_directory() -> Option<PathBuf> {
    let mut module = HMODULE::default();
    // SAFETY: `GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | UNCHANGED_REFCOUNT`
    // accepts a code address inside this binary and does not alter refcounts.
    let ok = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR((runtime_directory as *const ()).cast::<u16>()),
            std::ptr::from_mut(&mut module),
        )
        .is_ok()
    };
    if !ok || module.is_invalid() {
        return None;
    }

    let mut buf = vec![0u16; MAX_PATH as usize];
    loop {
        // SAFETY: `buf` is writable for `buf.len()` UTF-16 code units.
        let len = unsafe { GetModuleFileNameW(Some(module), &mut buf) } as usize;
        if len == 0 {
            return None;
        }
        if len < buf.len() {
            buf.truncate(len);
            let path = PathBuf::from(std::ffi::OsString::from_wide(&buf));
            return path.parent().map(PathBuf::from);
        }
        if buf.len() >= 32_768 {
            return None;
        }
        buf.resize(buf.len() * 2, 0);
    }
}

fn to_wide_null(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}
