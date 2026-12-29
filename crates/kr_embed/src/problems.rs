//! Contains panics at the module's edge and reports them to the browser.
//!
//! The report leaves from the panic hook, before anything unwinds, so that the crash dump
//! the browser takes still shows the cause.

mod text;
mod warnings;

use std::{
    cell::{Cell, RefCell},
    mem::{ManuallyDrop, size_of},
    panic::{AssertUnwindSafe, Location, catch_unwind},
};

use kr_abi_types::{
    KrProblemFlags_KR_PROBLEM_FATAL, KrProblemFlags_KR_PROBLEM_INTERFACE_CLOSED, KrProblemReport,
};

use crate::{browser_abi::borrow_str, host_channel, platform, registry::ShellId};

pub(super) use warnings::remember as remember_warning;

/// The hook and the standard library's own frames, which every stack starts with.
const HOOK_FRAMES: u32 = 6;

/// The standard library's messages when a panic can't unwind any further. The hook then
/// runs a second time, and the process ends when it returns.
const ABORTING: [&str; 2] = [
    "panic in a function that cannot unwind",
    "panic in a destructor during cleanup",
];

/// The innermost [`contain`] on the stack.
#[derive(Clone, Copy)]
struct Scope {
    /// The window whose interface closes after a panic.
    closes: Option<ShellId>,
}

struct Problem {
    summary: String,
    location: String,
    stack: String,
}

thread_local! {
    static SCOPE: Cell<Option<Scope>> = const { Cell::new(None) };
    /// The latest panic, which is the cause if the process then has to end.
    static LATEST: RefCell<Option<Problem>> = const { RefCell::new(None) };
}

/// Runs `action` and returns `None` if it panicked. The caller closes the interface of
/// `closes`, whose state may be half changed.
pub(super) fn contain<R>(closes: Option<ShellId>, action: impl FnOnce() -> R) -> Option<R> {
    let outer = SCOPE.replace(Some(Scope { closes }));
    let result = catch_unwind(AssertUnwindSafe(action));
    SCOPE.set(outer);
    match result {
        Ok(value) => Some(value),
        Err(payload) => {
            // A custom panic payload can itself panic when dropped.
            let _payload = ManuallyDrop::new(payload);
            let _reported = take_latest();
            None
        }
    }
}

/// Handles one run of the panic hook. It must not panic itself.
pub(super) fn panicked(message: &str, location: Option<&Location<'_>>) {
    if !host_channel::takes_problems() {
        return;
    }
    let scope = SCOPE.get();
    if ABORTING.contains(&message) {
        let cause = take_latest().unwrap_or_else(|| Problem::new(message, location));
        let closes = scope.and_then(|scope| scope.closes);
        cause.report(closes, KrProblemFlags_KR_PROBLEM_FATAL.cast_unsigned());
        return;
    }
    let problem = Problem::new(message, location);
    if let Some(Scope { closes }) = scope {
        let flags = if closes.is_some() {
            KrProblemFlags_KR_PROBLEM_INTERFACE_CLOSED.cast_unsigned()
        } else {
            0
        };
        problem.report(closes, flags);
    }
    let _stored = LATEST.try_with(|latest| {
        if let Ok(mut latest) = latest.try_borrow_mut() {
            *latest = Some(problem);
        }
    });
}

fn take_latest() -> Option<Problem> {
    LATEST
        .try_with(|latest| latest.try_borrow_mut().ok()?.take())
        .ok()
        .flatten()
}

impl Problem {
    fn new(message: &str, location: Option<&Location<'_>>) -> Self {
        Self {
            summary: text::public(message),
            location: location.map_or_else(
                || "unknown".to_owned(),
                |at| text::source_place(at.file(), at.line()),
            ),
            stack: platform::call_stack(HOOK_FRAMES).join("\n"),
        }
    }

    fn report(&self, shell: Option<ShellId>, flags: u32) {
        let warnings = warnings::recent();
        let report = KrProblemReport {
            struct_size: size_of::<KrProblemReport>(),
            flags,
            reserved: 0,
            summary: borrow_str(&self.summary),
            location: borrow_str(&self.location),
            stack: borrow_str(&self.stack),
            warnings: borrow_str(&warnings),
        };
        host_channel::report_problem(shell, &report);
    }
}
