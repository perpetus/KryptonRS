//! Lifetime of the GPUI application attached to the browser's UI thread.

#![expect(unsafe_code, reason = "Win32 thread and window ownership queries")]

use std::{
    cell::RefCell,
    io,
    mem::ManuallyDrop,
    rc::Rc,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use gpui::ApplicationHandle;
use windows::Win32::{
    Foundation::HWND, System::Threading::GetCurrentThreadId,
    UI::WindowsAndMessaging::GetWindowThreadProcessId,
};

#[cfg(feature = "embed-shell")]
use windows::{
    Win32::{
        Foundation::HMODULE,
        System::LibraryLoader::{
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN,
            GetModuleHandleExW,
        },
    },
    core::PCWSTR,
};

use crate::reentrancy;

static OWNER_THREAD: OnceLock<u32> = OnceLock::new();
static TERMINATED: AtomicBool = AtomicBool::new(false);

enum Runtime {
    Idle,
    Starting,
    Attached(ManuallyDrop<Rc<ApplicationHandle>>),
}

thread_local! {
    // Release the application during explicit shutdown on the UI thread, while the host
    // can still dispatch native callbacks. TLS teardown must never drop its COM objects.
    static RUNTIME: RefCell<Runtime> = const { RefCell::new(Runtime::Idle) };
}

#[cfg(feature = "embed-shell")]
static WARMUP_STARTED: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "embed-shell")]
static WARMUP: std::sync::Mutex<Option<gpui_platform::AttachedGraphicsWarmup>> =
    std::sync::Mutex::new(None);

#[cfg(feature = "embed-shell")]
pub(super) fn warm_up_graphics() {
    if WARMUP_STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    if let Ok(mut pending) = WARMUP.lock()
        && !is_terminated()
    {
        let mut module = HMODULE::default();
        // SAFETY: FROM_ADDRESS interprets the pointer as a code address in this
        // module. The output slot is writable. PIN keeps this module loaded
        // for the lifetime the host contract already requires.
        let pin = unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
                PCWSTR((warm_up_graphics as *const ()).cast()),
                &raw mut module,
            )
        };
        if let Err(error) = pin {
            log::warn!("embed: graphics warm-up skipped: {error}");
            return;
        }
        kr_platform_win::winappsdk::prepare_launch();
        match gpui_platform::AttachedGraphicsWarmup::start() {
            Ok(worker) => *pending = Some(worker),
            Err(error) => log::warn!("embed: graphics warm-up did not start: {error}"),
        }
    }
}

#[cfg(feature = "embed-shell")]
fn take_warmup() -> Option<gpui_platform::AttachedGraphicsWarmup> {
    WARMUP.lock().ok()?.take()
}

pub(super) fn is_terminated() -> bool {
    TERMINATED.load(Ordering::Acquire)
}

pub(super) fn attached_app() -> Option<Rc<ApplicationHandle>> {
    RUNTIME.with_borrow(|runtime| match runtime {
        Runtime::Attached(app) => Some(Rc::clone(app)),
        Runtime::Idle | Runtime::Starting => None,
    })
}

pub(super) fn attach(frame: HWND) -> gpui::Result<Rc<ApplicationHandle>> {
    // SAFETY: This query takes an HWND value and returns zero for an invalid window.
    let window_thread = unsafe { GetWindowThreadProcessId(frame, None) };
    // SAFETY: This query has no preconditions.
    let current_thread = unsafe { GetCurrentThreadId() };
    if window_thread == 0 || window_thread != current_thread {
        return Err(io::Error::other("the host frame must belong to the calling UI thread").into());
    }
    claim_thread(current_thread)?;
    if is_terminated() {
        return Err(io::Error::other("the embed runtime has been shut down").into());
    }
    let existing = RUNTIME.with_borrow_mut(|runtime| match runtime {
        Runtime::Idle => {
            *runtime = Runtime::Starting;
            Ok(None)
        }
        Runtime::Starting => Err(io::Error::other("the embed runtime is starting")),
        Runtime::Attached(app) => Ok(Some(Rc::clone(app))),
    })?;
    if let Some(app) = existing {
        return Ok(app);
    }

    // Launch outside the TLS borrow so a synchronous native callback can observe Starting.
    #[cfg(feature = "embed-shell")]
    let application = {
        // Some test hosts call create directly instead of probing first.
        warm_up_graphics();
        gpui_platform::application_attached_lazy(take_warmup())
    };
    #[cfg(not(feature = "embed-shell"))]
    let application = gpui_platform::application_attached();
    match application {
        Ok(application) => {
            // Without the asset source GPUI's SVG renderer finds no icons,
            // sprites or textures, and draws nothing for them.
            #[cfg(feature = "embed-shell")]
            let application = application.with_assets(kr_ui::KrAssets);
            let app = Rc::new(application.run_embedded(|_| {}));
            RUNTIME.set(Runtime::Attached(ManuallyDrop::new(Rc::clone(&app))));
            Ok(app)
        }
        Err(error) => {
            RUNTIME.set(Runtime::Idle);
            Err(error)
        }
    }
}

pub(super) fn shutdown() -> io::Result<()> {
    if is_terminated() {
        return Ok(());
    }
    // SAFETY: This query has no preconditions.
    claim_thread(unsafe { GetCurrentThreadId() })?;
    let previous = RUNTIME.with_borrow_mut(|runtime| match runtime {
        Runtime::Starting => Err(io::Error::other("the embed runtime is starting")),
        Runtime::Attached(app) if Rc::strong_count(app) != 1 => Err(io::Error::other(
            "hosted shells still hold the embed runtime",
        )),
        Runtime::Idle | Runtime::Attached(_) => Ok(std::mem::replace(runtime, Runtime::Idle)),
    })?;
    TERMINATED.store(true, Ordering::Release);
    reentrancy::clear_pending();
    #[cfg(feature = "embed-shell")]
    {
        drop(take_warmup());
        kr_platform_win::winappsdk::join_launch();
    }
    if let Runtime::Attached(app) = previous {
        drop(ManuallyDrop::into_inner(app));
    }
    Ok(())
}

fn claim_thread(current: u32) -> io::Result<()> {
    if *OWNER_THREAD.get_or_init(|| current) != current {
        return Err(io::Error::other(
            "the embed runtime belongs to another UI thread",
        ));
    }
    Ok(())
}
