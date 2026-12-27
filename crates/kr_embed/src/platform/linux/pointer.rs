//! Pointer queries for a client that only knows the pointer over its own
//! surfaces.

use std::{cell::Cell, num::NonZeroIsize};

use gpui::Modifiers;
use gpui_platform::WaylandPointer;
use kr_core::{core::geometry::Rect, model::window::WindowFlag};

use crate::input::InputState;

use super::{NativePoint, NativeWindow, input, runtime};

/// A pointer that left within this distance of the window's edge, in DIPs, went
/// out over that edge. Further in, something else took it.
const EDGE_REACH: f32 = 64.0;
/// Far enough from the window that nothing treats the pointer as near.
const FAR_OUTSIDE: f32 = 10_000.0;

thread_local! {
    /// The browser window that last had the pointer.
    static LAST: Cell<Option<NonZeroIsize>> = const { Cell::new(None) };
}

pub(super) fn observe(toplevel: NonZeroIsize) {
    LAST.set(Some(toplevel));
}

/// The pointer as a shell's browser window last saw it.
pub(super) fn over(frame: NativeWindow) -> Option<WaylandPointer> {
    let toplevel = runtime::roles(frame)?.key();
    runtime::native_host()?.pointer(toplevel).ok()
}

fn last() -> Option<WaylandPointer> {
    runtime::native_host()?.pointer(LAST.get()?).ok()
}

/// The window under the pointer.
pub(super) fn window_at_pointer() -> NativeWindow {
    let Some(pointer) = last().filter(|pointer| pointer.inside) else {
        return NativeWindow::None;
    };
    pointer.surface.map_or_else(
        || {
            LAST.get()
                .and_then(input::presented_in)
                .map_or(NativeWindow::None, |shell| shell.frame())
        },
        NativeWindow::Wayland,
    )
}

/// The pointer in pixels of the browser window that last had it. The desktop's
/// own coordinates don't exist for a client.
pub(crate) fn cursor_position() -> Option<NativePoint> {
    let shell = input::presented_in(LAST.get()?)?;
    position(&shell)
}

/// The pointer in pixels of `frame`. The point is only good for the window that
/// last had the pointer, so each window answers from what it saw itself.
pub(crate) fn screen_to_client(frame: NativeWindow, _point: NativePoint) -> Option<NativePoint> {
    let shell = input::presented_in(runtime::roles(frame)?.key())?;
    position(&shell)
}

fn position(shell: &InputState) -> Option<NativePoint> {
    let pointer = over(shell.frame())?;
    let (client, scale) = {
        let slot = shell.snapshot.try_borrow().ok()?;
        let window = &slot.as_ref()?.try_borrow().ok()?.window;
        (window.client, window.scale_factor)
    };
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let (x, y) = (f32::from(pointer.position.x), f32::from(pointer.position.y));
    let (x, y) = if pointer.inside {
        (x, y)
    } else {
        outside(client, x, y)
    };
    #[expect(
        clippy::cast_possible_truncation,
        reason = "window coordinates scaled for the output fit i32 pixels"
    )]
    let pixels = |value: f32| (value * scale).round() as i32;
    Some(NativePoint {
        x: pixels(x),
        y: pixels(y),
    })
}

/// Where a pointer went that was last seen at a point of the window.
fn outside(client: Rect, x: f32, y: f32) -> (f32, f32) {
    let edges = [
        (x - client.x, (client.x - 1.0, y)),
        (client.right() - x, (client.right() + 1.0, y)),
        (y - client.y, (x, client.y - 1.0)),
        (client.bottom() - y, (x, client.bottom() + 1.0)),
    ];
    edges
        .into_iter()
        .filter(|(distance, _)| *distance <= EDGE_REACH)
        .min_by(|(one, _), (other, _)| one.total_cmp(other))
        .map_or(
            (client.x - FAR_OUTSIDE, client.y - FAR_OUTSIDE),
            |(_, point)| point,
        )
}

/// The window under the pointer. Wayland can't answer for any other point.
pub(crate) fn window_at(_point: NativePoint) -> NativeWindow {
    window_at_pointer()
}

/// The browser window the browser calls active.
pub(crate) fn foreground_window() -> NativeWindow {
    input::active_shell().map_or(NativeWindow::None, |shell| shell.frame())
}

/// The window that gets the pointer until its buttons are up.
pub(crate) fn capture_window() -> NativeWindow {
    if last().is_some_and(|pointer| pointer.buttons > 0) {
        window_at_pointer()
    } else {
        NativeWindow::None
    }
}

pub(crate) fn primary_button_pressed() -> bool {
    last().is_some_and(|pointer| pointer.primary)
}

pub(crate) fn shift_pressed() -> bool {
    runtime::native_host().is_some_and(|host| {
        let Modifiers { shift, .. } = host.modifiers();
        shift
    })
}

pub(crate) fn window_zoomed(frame: NativeWindow) -> bool {
    runtime::roles(frame)
        .and_then(|roles| input::presented_in(roles.key()))
        .is_some_and(|shell| {
            shell.snapshot.try_borrow().is_ok_and(|slot| {
                slot.as_ref()
                    .and_then(|snapshot| snapshot.try_borrow().ok())
                    .is_some_and(|snapshot| snapshot.window.flags.has(WindowFlag::Maximized))
            })
        })
}
