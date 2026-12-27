//! Native light dismissal for flyouts across hosted chrome HWNDs.

use std::rc::Rc;

use crate::{input::surfaces::FlyoutTarget, platform::window_key};
use kr_shell::FlyoutLightDismiss;
use windows::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::ScreenToClient,
    UI::WindowsAndMessaging::WindowFromPoint,
};

use super::{
    GA_ROOT, GW_OWNER, GetAncestor, GetDpiForWindow, GetWindow, InputState, IsWindowVisible, MSG,
    ROUTER, USER_DEFAULT_SCREEN_DPI,
};

pub(crate) fn set_target(hwnd: HWND, target: Option<FlyoutLightDismiss>) {
    ROUTER.with_borrow_mut(|router| {
        let order = router.flyout_order.wrapping_add(1);
        router.flyout_order = order;
        if let Some(surface) = router.surfaces.get_mut(window_key(hwnd)) {
            // A resize updates the hit bounds without bringing the flyout forward.
            let order = surface.flyout.as_ref().map_or(order, |old| old.order);
            surface.flyout = target.map(|target| FlyoutTarget { order, target });
        }
    });
}

fn visible(hwnd: HWND) -> bool {
    // SAFETY: Visibility is a read-only query; no reference is taken to the HWND.
    unsafe { IsWindowVisible(hwnd) }.as_bool()
}

fn native_owner(hwnd: HWND) -> HWND {
    // SAFETY: This reads only the top-level owner relation.
    unsafe { GetWindow(hwnd, GW_OWNER) }.unwrap_or_default()
}

fn owned_by(mut hwnd: HWND, ancestor: HWND) -> bool {
    while !hwnd.is_invalid() {
        hwnd = native_owner(hwnd);
        if hwnd == ancestor {
            return true;
        }
    }
    false
}

fn inside_card(target: &FlyoutTarget, hwnd: HWND, mut point: POINT) -> bool {
    // SAFETY: The coordinates are initialized and the HWND is a visible flyout.
    if !unsafe { ScreenToClient(hwnd, &raw mut point) }.as_bool() {
        return false;
    }
    // SAFETY: This reads the popup's own DPI, independent of the browser frame.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        return false;
    }
    let scale = f64::from(dpi) / f64::from(USER_DEFAULT_SCREEN_DPI);
    let (x, y) = (f64::from(point.x) / scale, f64::from(point.y) / scale);
    let card = target.target.card;
    let (left, top) = (
        f64::from(f32::from(card.origin.x)),
        f64::from(f32::from(card.origin.y)),
    );
    let (width, height) = (
        f64::from(f32::from(card.size.width)),
        f64::from(f32::from(card.size.height)),
    );
    x >= left && x < left + width && y >= top && y < top + height
}

pub(super) fn dismiss(owner: &Rc<InputState>, message: &MSG, chrome_press: bool) -> bool {
    let latest = ROUTER.with_borrow(|router| {
        router
            .surfaces
            .iter()
            .filter_map(|(key, surface)| {
                let target = surface.flyout.as_ref()?;
                if !surface.visible
                    || !surface
                        .owner
                        .upgrade()
                        .is_some_and(|state| state.id == owner.id)
                {
                    return None;
                }
                let hwnd = HWND(std::ptr::without_provenance_mut(*key));
                visible(hwnd).then_some((target.order, hwnd))
            })
            .max_by_key(|(order, _)| *order)
            .map(|(_, hwnd)| hwnd)
    });
    let Some(mut hwnd) = latest else { return false };
    // SAFETY: These queries read the hit HWND and its root at the press location.
    // Using the point rather than the captured HWND also handles retained capture.
    let hit = unsafe { WindowFromPoint(message.pt) };
    // SAFETY: The hit HWND or, if absent, the original input target is a native handle.
    let root = unsafe { GetAncestor(if hit.is_invalid() { message.hwnd } else { hit }, GA_ROOT) };
    if owned_by(root, hwnd)
        || (root == hwnd
            && ROUTER.with_borrow(|router| {
                router
                    .surfaces
                    .get(window_key(hwnd))
                    .and_then(|surface| surface.flyout.as_ref())
                    .is_some_and(|target| inside_card(target, hwnd, message.pt))
            }))
    {
        return false;
    }

    let consume =
        chrome_press || (!root.is_invalid() && owned_by(hwnd, root) && root != owner.frame);
    // A press outside the whole chain closes its parent. A press in the
    // parent closes just the child and leaves its parent open.
    loop {
        let parent = native_owner(hwnd);
        if parent == root
            || parent.is_invalid()
            || owned_by(root, parent)
            || !ROUTER.with_borrow(|router| {
                router
                    .surfaces
                    .get(window_key(parent))
                    .is_some_and(|surface| {
                        surface.visible
                            && surface.flyout.is_some()
                            && surface
                                .owner
                                .upgrade()
                                .is_some_and(|state| state.id == owner.id)
                    })
            })
        {
            break;
        }
        hwnd = parent;
    }
    let Some((order, serial, callback)) = ROUTER.with_borrow(|router| {
        let surface = router.surfaces.get(window_key(hwnd))?;
        let flyout = surface.flyout.as_ref()?;
        Some((
            flyout.order,
            surface.boost_serial,
            Rc::clone(&flyout.target.dismiss),
        ))
    }) else {
        return false;
    };
    let Some(app) = crate::platform::runtime::attached_app() else {
        return false;
    };
    if consume {
        // Idle input bookkeeping still records a real press. No capture was
        // taken, because the dismissal press never reaches the control.
        owner.note_interaction();
        owner.queue_hover_refresh();
    }
    if let Some(serial) = serial {
        log::info!(target: "krypton_ui::popup_lifecycle",
            "boost: serial {serial} outside press hwnd={:#x}, screen=({}, {}), consume={consume}",
            message.hwnd.0.addr(), message.pt.x, message.pt.y);
    }
    let weak = Rc::downgrade(owner);
    crate::reentrancy::defer_or_run(&app, Some(owner.id), move |cx| {
        if weak.upgrade().is_some_and(|owner| owner.presented.get())
            && visible(hwnd)
            && ROUTER.with_borrow(|router| {
                router
                    .surfaces
                    .get(window_key(hwnd))
                    .is_some_and(|surface| {
                        surface.visible
                            && surface
                                .flyout
                                .as_ref()
                                .is_some_and(|target| target.order == order)
                    })
            })
        {
            callback(cx);
        }
    });
    consume
}
