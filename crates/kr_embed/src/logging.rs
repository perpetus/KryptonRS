//! UI-sequence routing to the first browser shell with a logging callback.

#![expect(
    unsafe_code,
    reason = "reads the sized browser ABI prefix and invokes its log callback"
)]

use std::{
    cell::Cell,
    env,
    ffi::c_void,
    io::{self, Write as _},
    mem::{offset_of, size_of},
    panic,
    sync::{
        Once,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use kr_abi_types::{KrBrowser, KrStr};
use log::{Level, LevelFilter, Log, Metadata, Record};
use windows::{Win32::System::Diagnostics::Debug::OutputDebugStringA, core::PCSTR};

const INFO_SUBSYSTEMS: &[&str] = &[
    "kr_platform_win::winappsdk",
    "gpui_renderer_d3d11::fast::blur",
    "gpui::fast::rounded_clip",
    "krypton_ui::popup_lifecycle",
];

struct EmbedLogger;

static LOGGER: EmbedLogger = EmbedLogger;
static LOGGER_INIT: Once = Once::new();
static DEBUG_ENABLED: AtomicBool = AtomicBool::new(false);

impl Log for EmbedLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        let level = metadata.level();
        if level <= Level::Warn {
            return true;
        }
        if level == Level::Info {
            return INFO_SUBSYSTEMS
                .iter()
                .any(|prefix| metadata.target().starts_with(prefix));
        }
        level == Level::Debug && DEBUG_ENABLED.load(Ordering::Relaxed)
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        write(
            record.level(),
            &format!("{}: {}", record.target(), record.args()),
        );
    }

    fn flush(&self) {}
}

/// Names a panic in the debugger output before the default hook runs. A panic
/// that reaches a Windows or browser callback aborts the process, and the
/// minidump alone does not carry the message or the source location.
fn install_panic_hook() {
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let message = info.payload_as_str().unwrap_or("non-string payload");
        let thread = thread::current();
        let name = thread.name().unwrap_or("unnamed");
        let mut line = match info.location() {
            Some(at) => format!(
                "[krypton-ui panic] thread '{name}' at {}:{}:{}: {message}\n",
                at.file(),
                at.line(),
                at.column()
            ),
            None => format!("[krypton-ui panic] thread '{name}': {message}\n"),
        }
        .into_bytes();
        line.push(0);
        // SAFETY: The buffer is terminated and remains live until the debugger call returns.
        unsafe { OutputDebugStringA(PCSTR(line.as_ptr())) };
        previous(info);
    }));
}

fn install_logger() {
    LOGGER_INIT.call_once(|| {
        install_panic_hook();
        let debug = env::var_os("KR_UI_LOG")
            .and_then(|value| value.into_string().ok())
            .is_some_and(|value| value.eq_ignore_ascii_case("debug"));
        DEBUG_ENABLED.store(debug, Ordering::Relaxed);
        if log::set_logger(&LOGGER).is_ok() {
            let max_level = if debug {
                LevelFilter::Debug
            } else {
                LevelFilter::Info
            };
            log::set_max_level(max_level);
        }
    });
}

type LogCallback = unsafe extern "C" fn(*mut c_void, u32, KrStr);

#[derive(Clone, Copy)]
struct Sink {
    context: *mut c_void,
    callback: LogCallback,
}

thread_local! {
    static SINK: Cell<Option<Sink>> = const { Cell::new(None) };
}

pub(super) struct LogRegistration(bool);

impl LogRegistration {
    /// The browser table has a readable size prefix and the callback context must stay
    /// live until this registration drops. A null table has no callback.
    pub(super) unsafe fn install(browser: *const KrBrowser) -> Self {
        install_logger();
        if browser.is_null() || SINK.with(|slot| slot.get().is_some()) {
            return Self(false);
        }
        // SAFETY: The caller guarantees a readable size prefix.
        let len = unsafe { browser.cast::<usize>().read() };
        if len < offset_of!(KrBrowser, log) + size_of::<Option<LogCallback>>() {
            return Self(false);
        }
        // SAFETY: The checked prefix contains the log field. This forms a raw field address.
        let callback = unsafe { &raw const (*browser).log };
        // SAFETY: The C ABI guarantees the field is aligned and initialized.
        let callback = unsafe { callback.read() };
        let Some(callback) = callback else {
            return Self(false);
        };
        // SAFETY: The checked prefix also contains the earlier context field.
        let context = unsafe { &raw const (*browser).self_ };
        // SAFETY: The C ABI guarantees the field is aligned and initialized.
        let context = unsafe { context.read() };
        SINK.set(Some(Sink { context, callback }));
        Self(true)
    }
}

impl Drop for LogRegistration {
    fn drop(&mut self) {
        if self.0 {
            SINK.set(None);
        }
    }
}

pub(super) fn write(level: Level, message: &str) {
    let level = match level {
        Level::Trace | Level::Debug => 0,
        Level::Info => 1,
        Level::Warn => 2,
        Level::Error => 3,
    };
    let sink = SINK.with(Cell::get);
    let mut line = format!("[krypton-ui {level}] {message}\n").into_bytes();
    if sink.is_none() {
        let _written = io::stderr().lock().write_all(&line);
    }
    line.push(0);
    // SAFETY: The buffer is terminated and remains live until the debugger call returns.
    unsafe { OutputDebugStringA(PCSTR(line.as_ptr())) };

    if level >= 2
        && let Some(Sink { context, callback }) = sink
    {
        let text = KrStr {
            data: message.as_ptr().cast(),
            size: message.len(),
        };
        // SAFETY: The installed callback and its context are live on this UI thread.
        // The text is borrowed for the duration of the call.
        unsafe { callback(context, level, text) };
    }
}
