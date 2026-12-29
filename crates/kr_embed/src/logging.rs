//! The module's log lines, sent to the debugger and the browser's log.

use std::{
    env,
    io::{self, Write as _},
    panic,
    sync::{
        Once, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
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

/// How many lines may wait for the writer before new ones are left out.
const WAITING_LINES: usize = 1024;

/// A finished line for the debugger, ending in a newline and a zero.
struct Line {
    text: Vec<u8>,
    /// Whether it also goes to the console, which has no browser log then.
    console: bool,
}

impl Line {
    fn put(&self) {
        if self.console {
            let text = self.text.strip_suffix(&[0]).unwrap_or(&self.text);
            let _written = io::stderr().lock().write_all(text);
        }
        platform::debug_output(&self.text);
    }
}

/// Hands lines to a thread of their own. Windows holds the caller until a
/// debugger or a log viewer has read a line, and a frame can't wait for that.
/// `None` once the thread could not start.
static WRITER: OnceLock<Option<SyncSender<Line>>> = OnceLock::new();
static LEFT_OUT: AtomicUsize = AtomicUsize::new(0);

fn start_writer() -> Option<SyncSender<Line>> {
    let (lines, waiting) = mpsc::sync_channel(WAITING_LINES);
    thread::Builder::new()
        .name("ui-log".to_owned())
        .spawn(move || put_lines(&waiting))
        .ok()
        .map(|_| lines)
}

fn put_lines(waiting: &Receiver<Line>) {
    for line in waiting {
        line.put();
        let left_out = LEFT_OUT.swap(0, Ordering::Relaxed);
        if left_out > 0 {
            platform::debug_output(
                format!("[krypton-ui 2] {left_out} lines left out\n\0").as_bytes(),
            );
        }
    }
}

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
    let line = Line {
        text: format!("[krypton-ui {level}] {message}\n\0").into_bytes(),
        console: !host_channel::has_log(),
    };
    match WRITER.get_or_init(start_writer) {
        Some(writer) => {
            if let Err(TrySendError::Full(_)) = writer.try_send(line) {
                LEFT_OUT.fetch_add(1, Ordering::Relaxed);
            }
        }
        None => line.put(),
    }

    if level >= 2 {
        problems::remember_warning(message);
        host_channel::log(level, borrow_str(message));
    }
}
