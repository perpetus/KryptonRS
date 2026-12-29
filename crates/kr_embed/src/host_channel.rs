//! The browser's log and problem calls, reachable without a live shell.
//!
//! A panic can strike while a shell is half built or half gone, so these calls stay
//! apart from the callbacks a shell owns.

#![expect(
    unsafe_code,
    reason = "copies two calls from the sized browser table and invokes them"
)]

use std::{cell::RefCell, ffi::c_void};

use kr_abi_types::{KrBrowser, KrProblemReport, KrStr};

use crate::{
    abi_input::{Record, field},
    reentrancy::host_call_without_app,
    registry::ShellId,
};

type LogCallback = unsafe extern "C" fn(*mut c_void, u32, KrStr);
type ReportProblem = unsafe extern "C" fn(*mut c_void, *const KrProblemReport);

#[derive(Clone, Copy)]
struct Channel {
    shell: ShellId,
    context: *mut c_void,
    log: Option<LogCallback>,
    report_problem: Option<ReportProblem>,
}

thread_local! {
    /// One per window, oldest first. Only the UI thread has any.
    static CHANNELS: RefCell<Vec<Channel>> = const { RefCell::new(Vec::new()) };
}

/// Keeps a window's calls available until it drops.
pub(super) struct ChannelRegistration(ShellId);

impl ChannelRegistration {
    /// The browser table is readable, and its context stays live until this drops.
    pub(super) unsafe fn install(shell: ShellId, browser: *const KrBrowser) -> Self {
        // SAFETY: The caller supplies a table that starts with its size.
        if let Some(record) = unsafe { Record::new(browser) }
            && let Some(context) = field!(record, KrBrowser, self_)
        {
            let channel = Channel {
                shell,
                context,
                log: field!(record, KrBrowser, log).flatten(),
                report_problem: field!(record, KrBrowser, report_problem).flatten(),
            };
            CHANNELS.with_borrow_mut(|channels| channels.push(channel));
        }
        Self(shell)
    }
}

impl Drop for ChannelRegistration {
    fn drop(&mut self) {
        CHANNELS.with_borrow_mut(|channels| channels.retain(|channel| channel.shell != self.0));
    }
}

/// Finds a channel without panicking, since the panic hook asks too.
fn find(matches: impl Fn(&Channel) -> bool) -> Option<Channel> {
    CHANNELS
        .try_with(|channels| {
            let channels = channels.try_borrow().ok()?;
            channels.iter().find(|channel| matches(channel)).copied()
        })
        .ok()
        .flatten()
}

/// Whether this thread has a browser that takes log lines.
pub(super) fn has_log() -> bool {
    find(|channel| channel.log.is_some()).is_some()
}

/// Passes a line to the browser's log through the oldest window.
pub(super) fn log(level: u32, message: KrStr) {
    if let Some(Channel {
        context,
        log: Some(callback),
        ..
    }) = find(|channel| channel.log.is_some())
    {
        // SAFETY: The registration keeps the context live on this UI thread. The text is
        // borrowed for the duration of the call.
        unsafe { callback(context, level, message) };
    }
}

/// Whether this thread has a browser that takes problem reports.
pub(super) fn takes_problems() -> bool {
    find(|channel| channel.report_problem.is_some()).is_some()
}

/// Reports a problem through its own window, or any other when that one can't.
pub(super) fn report_problem(shell: Option<ShellId>, report: &KrProblemReport) {
    let own = shell.and_then(|shell| {
        find(|channel| channel.shell == shell && channel.report_problem.is_some())
    });
    if let Some(Channel {
        context,
        report_problem: Some(callback),
        ..
    }) = own.or_else(|| find(|channel| channel.report_problem.is_some()))
    {
        host_call_without_app(|| {
            // SAFETY: The registration keeps the context live on this UI thread. The
            // browser copies the borrowed report during the call.
            unsafe { callback(context, report) };
        });
    }
}
