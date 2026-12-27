//! Windows messages and one-shot timer for deferred host and hover work.
#![expect(unsafe_code, reason = "Win32 input integration on the host UI thread")]

use super::{DRAIN_TIMER_FRAME, DRAIN_WAKE_PENDING, ROUTER};
use crate::registry::ShellId;
use std::{cell::Cell, ptr};

use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{KillTimer, PostMessageW, SetTimer},
};

pub(crate) const DRAIN_WAKE_TIMER_ID: usize = 0x4B52_0001;

pub(crate) const DRAIN_WAKE_TIMER_MS: u32 = 50;

pub(crate) fn clear_drain_timer(hwnd: HWND) {
    if DRAIN_TIMER_FRAME
        .try_with(|cell| cell.get() == Some(hwnd))
        .unwrap_or(false)
    {
        let _taken = DRAIN_TIMER_FRAME.try_with(Cell::take);
    }
    // SAFETY: `hwnd` is the UI-thread frame window that armed `DRAIN_WAKE_TIMER_ID`.
    let _killed = unsafe { KillTimer(Some(hwnd), DRAIN_WAKE_TIMER_ID) };
}

/// Clears any outstanding retry timer and pending wake flag once queued tasks
/// finish draining or during unpresent/destroy/shutdown teardown.
pub(crate) fn clear_drain_wake() {
    if let Ok(Some(hwnd)) = DRAIN_TIMER_FRAME.try_with(Cell::take) {
        // SAFETY: `hwnd` is the UI-thread frame window that armed `DRAIN_WAKE_TIMER_ID`.
        let _killed = unsafe { KillTimer(Some(hwnd), DRAIN_WAKE_TIMER_ID) };
    }
    let _cleared = DRAIN_WAKE_PENDING.try_with(|cell| cell.set(false));
}

/// Posts a wake onto a live frame's existing registered message (`return_message`
/// with `WPARAM(0)`) only when no wake or retry timer is already outstanding.
pub(crate) fn post_drain_wake(owner: Option<ShellId>) {
    if DRAIN_WAKE_PENDING.try_with(Cell::get).unwrap_or(true) {
        return;
    }
    let target = ROUTER
        .try_with(|cell| {
            let router = cell.try_borrow().ok()?;
            let message = router.hooks.as_ref()?.return_message;
            let preferred = owner.and_then(|id| {
                router.frames.iter().find_map(|(key, frame)| {
                    frame
                        .presented
                        .upgrade()
                        .filter(|state| state.id == id)
                        .map(|_| HWND(ptr::without_provenance_mut(key.0)))
                })
            });
            let frame = preferred.or_else(|| {
                router
                    .frames
                    .keys()
                    .next()
                    .map(|key| HWND(ptr::without_provenance_mut(key.0)))
            })?;
            Some((frame, message))
        })
        .ok()
        .flatten();
    if let Some((frame, message)) = target {
        let _marked = DRAIN_WAKE_PENDING.try_with(|cell| cell.set(true));
        // SAFETY: `frame` is subclassed on this UI thread in `ROUTER`, and
        // `WPARAM(0)` drains queued tasks without running focus return.
        if unsafe { PostMessageW(Some(frame), message, WPARAM(0), LPARAM(0)) }.is_err() {
            let _cleared = DRAIN_WAKE_PENDING.try_with(|cell| cell.set(false));
        }
    }
}

/// Arms a one-shot 50 ms `SetTimer` retry on `frame` when a wake dispatch finds
/// GPUI still holding the `App` lease during a nested loop.
///
/// The timer exists only while tasks are queued and the `App` is leased: it is
/// a bounded retry, not a state-watching timer.
pub(crate) fn arm_drain_timer(frame: HWND) {
    if let Ok(Some(prev)) = DRAIN_TIMER_FRAME.try_with(Cell::take) {
        // SAFETY: `prev` is a UI-thread frame window that previously armed this timer.
        let _killed = unsafe { KillTimer(Some(prev), DRAIN_WAKE_TIMER_ID) };
    }
    let registered = ROUTER
        .try_with(|cell| {
            cell.try_borrow()
                .is_ok_and(|router| router.frames.contains_key(&frame.into()))
        })
        .unwrap_or(false);
    if !registered {
        let _cleared = DRAIN_WAKE_PENDING.try_with(|cell| cell.set(false));
        return;
    }
    // SAFETY: `frame` is a live subclassed HWND on this UI thread.
    let armed = unsafe { SetTimer(Some(frame), DRAIN_WAKE_TIMER_ID, DRAIN_WAKE_TIMER_MS, None) };
    if armed != 0 {
        let _set = DRAIN_TIMER_FRAME.try_with(|cell| cell.set(Some(frame)));
        let _marked = DRAIN_WAKE_PENDING.try_with(|cell| cell.set(true));
    } else {
        let _cleared = DRAIN_WAKE_PENDING.try_with(|cell| cell.set(false));
    }
}
/// Resolved destination for an event posted to the frame's message queue.
pub(crate) struct FrameWake {
    frame: HWND,
    message: u32,
}

impl FrameWake {
    pub(crate) fn hover(frame: HWND) -> Option<Self> {
        let message =
            ROUTER.with_borrow(|router| router.hooks.as_ref().map(|hooks| hooks.hover_message))?;
        Some(Self { frame, message })
    }

    pub(crate) fn focus_return(frame: HWND) -> Option<Self> {
        let message =
            ROUTER.with_borrow(|router| router.hooks.as_ref().map(|hooks| hooks.return_message))?;
        Some(Self { frame, message })
    }

    pub(crate) fn post(self, id: ShellId) -> bool {
        // SAFETY: The frame is registered and the payload is an opaque shell ID.
        unsafe {
            PostMessageW(
                Some(self.frame),
                self.message,
                WPARAM(id.value()),
                LPARAM(0),
            )
        }
        .is_ok()
    }
}
