//! Re-entrancy guard and FIFO deferred session queue for ABI/GPUI boundaries.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    mem::ManuallyDrop,
    panic::{AssertUnwindSafe, catch_unwind},
};

use gpui::{App, ApplicationHandle};
use log::Level;
use windows::Win32::Foundation::HWND;

use crate::{logging, registry::ShellId};

type DeferredAppTask = (Option<ShellId>, Box<dyn FnOnce(&mut App)>);

thread_local! {
    static HOST_CALL_DEPTH: Cell<u32> = const { Cell::new(0) };
    static APP_UPDATE_DEPTH: Cell<u32> = const { Cell::new(0) };
    // Explicitly cleared during `runtime::shutdown`. TLS destructors must never
    // drop closures holding GPUI entities or windows under the Windows loader lock.
    static PENDING_TASKS: RefCell<ManuallyDrop<VecDeque<DeferredAppTask>>> =
        const { RefCell::new(ManuallyDrop::new(VecDeque::new())) };
}

struct HostCallGuard;

impl Drop for HostCallGuard {
    fn drop(&mut self) {
        HOST_CALL_DEPTH.set(HOST_CALL_DEPTH.get().saturating_sub(1));
    }
}

struct AppUpdateGuard;

impl Drop for AppUpdateGuard {
    fn drop(&mut self) {
        APP_UPDATE_DEPTH.set(APP_UPDATE_DEPTH.get().saturating_sub(1));
    }
}

fn enter_host_call() -> HostCallGuard {
    HOST_CALL_DEPTH.set(HOST_CALL_DEPTH.get().saturating_add(1));
    HostCallGuard
}

fn enter_app_update() -> AppUpdateGuard {
    APP_UPDATE_DEPTH.set(APP_UPDATE_DEPTH.get().saturating_add(1));
    AppUpdateGuard
}

/// Returns `true` when an active host callback or `ApplicationHandle::update`
/// is already on the current UI thread stack.
#[must_use]
pub(super) fn in_host_or_app_update() -> bool {
    HOST_CALL_DEPTH.get() > 0 || APP_UPDATE_DEPTH.get() > 0
}

/// Wraps an outbound host callback that runs inside `App` outside any entity
/// lease, queuing synchronous Chromium ABI re-entry and draining it in FIFO
/// order before returning.
///
/// **Invariant:** callers must never invoke `host_call` while any GPUI entity
/// (such as `ShellSession`) is leased, because draining queued tasks calls
/// `session.update(cx, ...)`. All `Browser` calls reach here via `cx.defer` or
/// after `update_store` releases its entity borrow.
pub(super) fn host_call<R>(cx: &mut App, action: impl FnOnce() -> R) -> R {
    let result = {
        let _guard = enter_host_call();
        action()
    };
    if HOST_CALL_DEPTH.get() == 0 {
        let _app_guard = enter_app_update();
        drain_pending_in_lease(cx);
    }
    result
}

/// Wraps a host callback before an ABI shell handle exists (e.g. querying
/// capabilities during `kr_ui_create`) or on legacy non-`embed-shell` spike paths.
pub(super) fn host_call_without_app<R>(action: impl FnOnce() -> R) -> R {
    let _guard = enter_host_call();
    action()
}

/// Runs `action` inside `ApplicationHandle::try_update` only when no host
/// callout or `app` update borrow is active, draining earlier queued tasks in
/// FIFO order before `action` so non-re-entrant calls never overtake earlier
/// queued ones. Returns `None` without panicking when GPUI already holds `App`.
pub(super) fn with_app_update<R>(
    app: &ApplicationHandle,
    action: impl FnOnce(&mut App) -> R,
) -> Option<R> {
    if in_host_or_app_update() {
        return None;
    }
    let _guard = enter_app_update();
    app.try_update(|cx| {
        drain_pending_in_lease(cx);
        let result = action(cx);
        drain_pending_in_lease(cx);
        if PENDING_TASKS.with_borrow(|queue| queue.is_empty()) {
            crate::native_input::clear_drain_wake();
        }
        result
    })
}

/// Queues a session update if `App` or a host callout is currently on the stack
/// (or leased by GPUI); otherwise drains earlier queued tasks first and
/// executes immediately in FIFO order.
///
/// When `App` is already leased by GPUI outside our guards, posts the frame's
/// wake message so the task is never dropped and drains on the next top-level
/// dispatch.
pub(super) fn defer_or_run(
    app: &ApplicationHandle,
    owner: Option<ShellId>,
    action: impl FnOnce(&mut App) + 'static,
) {
    let mut slot = Some(action);
    if !in_host_or_app_update() {
        let _ran = with_app_update(app, |cx| {
            if let Some(task) = slot.take() {
                run_guarded(owner, cx, task);
            }
        });
    }
    if let Some(task) = slot.take() {
        PENDING_TASKS.with_borrow_mut(|queue| queue.push_back((owner, Box::new(task))));
        if !in_host_or_app_update() {
            crate::native_input::post_drain_wake(owner);
        }
    }
}

/// Queues an activation update without entering GPUI from a window message.
#[cfg(feature = "embed-shell")]
pub(super) fn defer_native_activation(owner: ShellId, action: impl FnOnce(&mut App) + 'static) {
    PENDING_TASKS.with_borrow_mut(|queue| queue.push_back((Some(owner), Box::new(action))));
    crate::native_input::post_drain_wake(Some(owner));
}

/// Drains any queued tasks inside an active top-level `App` borrow (e.g. from
/// `cx.defer` after a synchronous entity-scoped host callback).
#[cfg_attr(
    not(feature = "embed-shell"),
    expect(
        dead_code,
        reason = "deferred post-key-dispatch flush is wired under embed-shell"
    )
)]
pub(super) fn flush_in_app(cx: &mut App) {
    let _app_guard = enter_app_update();
    drain_pending_in_lease(cx);
    if PENDING_TASKS.with_borrow(|queue| queue.is_empty()) {
        crate::native_input::clear_drain_wake();
    }
}

/// Drains any queued tasks inside `App` when no host callout or `app.update` is
/// active, e.g. after a posted native focus-return callback or key dispatch ran
/// outside our `App` update guard. If GPUI currently holds `App`, posts a wake
/// message so queued tasks drain on the next top-level dispatch.
pub(super) fn flush_if_pending(app: &ApplicationHandle) {
    if in_host_or_app_update() || PENDING_TASKS.with_borrow(|queue| queue.is_empty()) {
        return;
    }
    if with_app_update(app, |_| {}).is_none() {
        crate::native_input::post_drain_wake(None);
    }
}

/// Retries draining queued tasks from a posted wake or one-shot timer on `frame`.
/// If GPUI still holds `App` (e.g. a nested modal/drag loop), arms the one-shot
/// retry timer instead of re-posting a wake message in a tight loop.
pub(super) fn flush_from_wake(app: &ApplicationHandle, frame: HWND) {
    if PENDING_TASKS.with_borrow(|queue| queue.is_empty()) {
        crate::native_input::clear_drain_wake();
        return;
    }
    if in_host_or_app_update() || with_app_update(app, |_| {}).is_none() {
        crate::native_input::arm_drain_timer(frame);
    }
}

/// Discards queued deferred tasks without running them during terminal shutdown
/// so any captured GPUI entity handles drop before `ApplicationHandle` does.
pub(super) fn clear_pending() {
    crate::native_input::clear_drain_wake();
    let dropped = PENDING_TASKS.with_borrow_mut(|queue| {
        let count = queue.len();
        queue.clear();
        count
    });
    if dropped > 0 {
        logging::write(
            Level::Warn,
            &format!("embed: discarded {dropped} queued task(s) on shutdown"),
        );
    }
}

fn drain_pending_in_lease(cx: &mut App) {
    while HOST_CALL_DEPTH.get() == 0 {
        let Some((owner, task)) = PENDING_TASKS.with_borrow_mut(|queue| queue.pop_front()) else {
            break;
        };
        run_guarded(owner, cx, task);
    }
}

fn run_guarded(owner: Option<ShellId>, cx: &mut App, task: impl FnOnce(&mut App)) {
    if let Err(payload) = catch_unwind(AssertUnwindSafe(|| task(cx))) {
        // A custom panic payload can itself panic when dropped.
        let _payload = ManuallyDrop::new(payload);
        logging::write(
            Level::Error,
            "embed: panic caught inside deferred shell task",
        );
        if let Some(id) = owner {
            crate::spike::invalidate_shell(id, cx);
        }
    }
}
