//! Moving the browser window by the empty parts of its bars.
//!
//! The bars are surfaces of this module, so the browser never sees a press on
//! them. It handles the parts that lie on its own surface.

use std::{
    cell::Cell,
    num::NonZeroIsize,
    time::{Duration, Instant},
};

use gpui::{MouseButton, Pixels, Point};
use gpui_platform::WaylandPointer;

use crate::input::InputState;

use super::{NativeWindow, input::Press, runtime};

/// How far the pointer moves, in DIPs, before a press becomes a drag. A second
/// press further away than this starts anew.
const DRAG_DISTANCE: f32 = 4.0;
/// How long the second press of a double-click may take.
const DOUBLE_PRESS: Duration = Duration::from_millis(400);

#[derive(Clone, Copy)]
struct Held {
    toplevel: NonZeroIsize,
    origin: Point<Pixels>,
}

#[derive(Clone, Copy)]
struct Earlier {
    toplevel: NonZeroIsize,
    at: Point<Pixels>,
    time: Instant,
}

thread_local! {
    /// The left button is down on an empty part and hasn't moved far.
    static HELD: Cell<Option<Held>> = const { Cell::new(None) };
    /// The last such press, for a double-click.
    static EARLIER: Cell<Option<Earlier>> = const { Cell::new(None) };
}

/// Whether a press on a bar lands on a part that moves the window.
pub(super) fn moves_window(owner: &InputState, press: &Press) -> bool {
    owner.snapshot.try_borrow().is_ok_and(|slot| {
        slot.as_ref()
            .and_then(|snapshot| snapshot.try_borrow().ok())
            .is_some_and(|snapshot| {
                snapshot.moves_window(kr_core::core::geometry::Point {
                    x: press.pointer.position.x.into(),
                    y: press.pointer.position.y.into(),
                })
            })
    })
}

/// Acts on a press on such a part, which none of the module's windows gets.
pub(super) fn press(
    owner: &InputState,
    toplevel: NonZeroIsize,
    button: MouseButton,
    pointer: &WaylandPointer,
) {
    let at = pointer.position;
    if button != MouseButton::Left {
        HELD.set(None);
        EARLIER.set(None);
        if button == MouseButton::Right {
            // The compositor wants this press's serial, which GPUI records once
            // this returns.
            runtime::post(move || {
                if let Some(host) = runtime::native_host()
                    && let Err(error) = host.show_toplevel_menu(toplevel, at)
                {
                    log::warn!("frame: the window menu didn't open: {error:#}");
                }
            });
        }
        return;
    }
    let now = Instant::now();
    let second = EARLIER.take().is_some_and(|earlier| {
        earlier.toplevel == toplevel
            && now.duration_since(earlier.time) <= DOUBLE_PRESS
            && !moved_away(earlier.at, at)
    });
    if second {
        HELD.set(None);
        crate::shell::input_actions::toggle_maximize_from_input(owner.id);
        return;
    }
    HELD.set(Some(Held {
        toplevel,
        origin: at,
    }));
    EARLIER.set(Some(Earlier {
        toplevel,
        at,
        time: now,
    }));
}

/// Hands the window to the compositor once a held press has moved far enough.
pub(super) fn pointer_moved(toplevel: NonZeroIsize, pointer: &WaylandPointer) {
    let Some(held) = HELD.get() else {
        return;
    };
    if held.toplevel != toplevel || !pointer.primary {
        HELD.set(None);
        return;
    }
    if moved_away(held.origin, pointer.position) {
        HELD.set(None);
        EARLIER.set(None);
        start(toplevel);
    }
}

/// The button came up, or the pointer left.
pub(super) fn release(toplevel: NonZeroIsize) {
    if HELD.get().is_some_and(|held| held.toplevel == toplevel) {
        HELD.set(None);
    }
}

fn moved_away(from: Point<Pixels>, to: Point<Pixels>) -> bool {
    f32::from(to.x - from.x).hypot((to.y - from.y).into()) > DRAG_DISTANCE
}

fn start(toplevel: NonZeroIsize) {
    if let Some(host) = runtime::native_host()
        && let Err(error) = host.start_toplevel_move(toplevel)
    {
        log::warn!("frame: the window can't be moved: {error:#}");
    }
}

/// Moves a browser window with the pointer, whose button is down on a control
/// that isn't a move area itself.
pub(crate) mod window_move {
    use super::{NativeWindow, runtime, start as move_toplevel};

    pub(crate) fn start(frame: NativeWindow) {
        if let Some(roles) = runtime::roles(frame) {
            move_toplevel(roles.key());
        }
    }
}
