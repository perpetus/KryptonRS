//! The module's log lines, sent to the debugger and the browser's log.

use std::{
    env,
    io::{self, Write as _},
    panic,
    sync::{
        Once,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use crate::{browser_abi::borrow_str, host_channel, platform, problems};
use log::{Level, LevelFilter, Log, Metadata, Record};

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

/// Names a panic in the debugger output, and reports it to the browser, before the
/// default hook runs. A panic that reaches a Windows or browser callback aborts the
/// process, and the minidump alone does not carry the message or the source location.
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
        platform::debug_output(&line);
        problems::panicked(message, info.location());
        previous(info);
    }));
}

/// Installs the logger and the panic hook, once for the process.
pub(super) fn install() {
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

pub(super) fn write(level: Level, message: &str) {
    let level = match level {
        Level::Trace | Level::Debug => 0,
        Level::Info => 1,
        Level::Warn => 2,
        Level::Error => 3,
    };
    let mut line = format!("[krypton-ui {level}] {message}\n").into_bytes();
    if !host_channel::has_log() {
        let _written = io::stderr().lock().write_all(&line);
    }
    line.push(0);
    platform::debug_output(&line);

    if level >= 2 {
        problems::remember_warning(message);
        host_channel::log(level, borrow_str(message));
    }
}
