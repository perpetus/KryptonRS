//! Light dismissal for flyouts across the chrome's surfaces.

use std::rc::Rc;

use gpui_platform::WaylandHost;
use kr_shell::FlyoutLightDismiss;

use crate::{
    input::{InputState, SurfaceKind, surfaces::FlyoutTarget},
    platform::backend::{NativeWindow, runtime},
};

use super::{ROUTER, Router, press::Press};

pub(crate) fn set_target(window: NativeWindow, target: Option<FlyoutLightDismiss>) {
    let replaced = ROUTER.with_borrow_mut(|router| {
        let order = router.flyout_order.wrapping_add(1);
        router.flyout_order = order;
        let surface = router.surfaces.get_mut(window)?;
        // A resize updates the hit bounds without bringing the flyout forward.
        let order = surface.flyout.as_ref().map_or(order, |old| old.order);
        std::mem::replace(
            &mut surface.flyout,
            target.map(|target| FlyoutTarget { order, target }),
        )
    });
    // Its callback can hold objects whose release comes back here.
    drop(replaced);
}

/// The window that a popup was opened from.
fn parent(host: &WaylandHost, window: NativeWindow) -> Option<NativeWindow> {
    let NativeWindow::Wayland(surface) = window else {
        return None;
    };
    host.popup_parent(surface).map(NativeWindow::Wayland)
}

fn owned_by(host: &WaylandHost, mut window: NativeWindow, ancestor: NativeWindow) -> bool {
    while let Some(parent) = parent(host, window) {
        if parent == ancestor {
            return true;
        }
        window = parent;
    }
    false
}

/// A flyout of `owner` that is on screen.
fn flyout<'a>(
    router: &'a Router,
    owner: &InputState,
    window: NativeWindow,
) -> Option<&'a FlyoutTarget> {
    let surface = router.surfaces.get(window)?;
    let owned = surface
        .owner
        .upgrade()
        .is_some_and(|state| state.id == owner.id);
    if owned && surface.visible {
        surface.flyout.as_ref()
    } else {
        None
    }
}

/// Closes the flyout that a press lands outside of. Returns whether the press is
/// used up by that.
pub(super) fn dismiss(owner: &Rc<InputState>, press: &Press) -> bool {
    let Some(host) = runtime::native_host() else {
        return false;
    };
    let latest = ROUTER.with_borrow(|router| {
        router
            .surfaces
            .iter()
            .filter_map(|(window, _)| Some((flyout(router, owner, *window)?.order, *window)))
            .max_by_key(|(order, _)| *order)
            .map(|(_, window)| window)
    });
    let Some(mut window) = latest else {
        return false;
    };
    let hit = press.window;
    let inside = hit == window
        && ROUTER.with_borrow(|router| {
            flyout(router, owner, window)
                .is_some_and(|flyout| flyout.target.card.contains(&press.pointer.local))
        });
    if inside || owned_by(&host, hit, window) {
        return false;
    }
    let consume = press.surface == Some(SurfaceKind::Chrome)
        || (hit != owner.frame && owned_by(&host, window, hit));
    // A press outside the whole chain closes its parent. A press in the parent
    // closes just the child and leaves its parent open.
    while let Some(parent) = parent(&host, window) {
        if parent == hit
            || owned_by(&host, hit, parent)
            || ROUTER.with_borrow(|router| flyout(router, owner, parent).is_none())
        {
            break;
        }
        window = parent;
    }
    let target = ROUTER.with_borrow(|router| {
        let serial = router.surfaces.get(window)?.boost_serial;
        let flyout = flyout(router, owner, window)?;
        Some((flyout.order, serial, Rc::clone(&flyout.target.dismiss)))
    });
    let Some((order, serial, callback)) = target else {
        return false;
    };
    let Some(app) = runtime::attached_app() else {
        return false;
    };
    if consume {
        // The press never reaches the control, but it still is a real one.
        owner.note_interaction();
        owner.queue_hover_refresh();
    }
    if let Some(serial) = serial {
        log::info!(target: "krypton_ui::popup_lifecycle",
            "boost: serial {serial} outside press at {:?}, consume={consume}",
            press.pointer.position);
    }
    let weak = Rc::downgrade(owner);
    crate::reentrancy::defer_or_run(&app, Some(owner.id), move |cx| {
        let current = weak
            .upgrade()
            .filter(|owner| owner.is_presented())
            .is_some_and(|owner| {
                ROUTER.with_borrow(|router| {
                    flyout(router, &owner, window).is_some_and(|flyout| flyout.order == order)
                })
            });
        if current {
            callback(cx);
        }
    });
    consume
}
