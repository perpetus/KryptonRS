//! Registered chrome and popup surfaces, and which popups are open.

use std::{io, rc::Rc};

use crate::{
    input::{InputState, SurfaceKind, surfaces::Surface},
    platform::backend::{NativeWindow, runtime},
};

use super::ROUTER;

pub(crate) struct SurfaceRegistration {
    window: NativeWindow,
    identity: Rc<()>,
}

impl SurfaceRegistration {
    pub(crate) fn new(
        window: NativeWindow,
        owner: &Rc<InputState>,
        kind: SurfaceKind,
    ) -> io::Result<Self> {
        // The compositor library can give a new surface the address of a closed
        // one whose removal is still queued.
        remove(window, None);
        let identity = Rc::new(());
        // A popup counts as open once its view says so.
        ROUTER.with_borrow_mut(|router| {
            router
                .surfaces
                .register(window, owner, kind, false, &identity);
        });
        Ok(Self { window, identity })
    }
}

impl Drop for SurfaceRegistration {
    fn drop(&mut self) {
        remove(self.window, Some(&self.identity));
    }
}

fn remove(window: NativeWindow, identity: Option<&Rc<()>>) {
    let surface = ROUTER.with_borrow_mut(|router| router.surfaces.remove(window, identity));
    let Some(Surface {
        owner,
        kind,
        visible,
        ..
    }) = surface
    else {
        return;
    };
    if kind == SurfaceKind::GrabbingPopup
        && visible
        && let Some(owner) = owner.upgrade()
    {
        owner.popup_closed(window);
    }
}

/// Drops the surfaces whose windows are gone, which GPUI reports without saying
/// which window it was.
pub(in super::super) fn forget_closed_surfaces() {
    let Some(host) = runtime::native_host() else {
        return;
    };
    let closed: Vec<_> = ROUTER.with_borrow(|router| {
        router
            .surfaces
            .iter()
            .filter_map(|(window, surface)| {
                let NativeWindow::Wayland(handle) = *window else {
                    return None;
                };
                host.child_window(handle).is_none().then(|| {
                    let popup = (surface.kind == SurfaceKind::GrabbingPopup)
                        .then(|| surface.owner.upgrade().map(|owner| owner.id))
                        .flatten();
                    (*window, popup)
                })
            })
            .collect()
    });
    for (window, popup) in closed {
        remove(window, None);
        if let Some(id) = popup {
            crate::shell::chrome::on_popup_destroyed(id, window);
        }
    }
}

pub(crate) fn trace_boost_popup(window: NativeWindow, serial: Option<u32>) {
    let tracked = ROUTER.with_borrow_mut(|router| {
        router
            .surfaces
            .get_mut(window)
            .map(|surface| surface.boost_serial = serial)
            .is_some()
    });
    if let Some(serial) = serial {
        log::info!(target: "krypton_ui::popup_lifecycle",
            "boost: serial {serial} native popup, tracked={tracked}");
    }
}

impl InputState {
    pub(crate) fn has_visible_grabbing_popup(&self) -> bool {
        self.has_grabbing_popup()
            && ROUTER.with_borrow(|router| {
                router
                    .frames
                    .get(&self.id)
                    .is_some_and(|frame| !frame.popups.is_empty())
            })
    }

    /// Claims input for a popup that opens. Only Windows tells a popup that
    /// rests on the page from one that takes it over.
    pub(crate) fn open_popup(&self, window: NativeWindow, _rests: bool) {
        self.set_popup_visible(window, true);
    }

    pub(crate) fn set_popup_visible(&self, window: NativeWindow, visible: bool) {
        let changed =
            ROUTER.with_borrow_mut(|router| router.surfaces.set_popup_visible(window, visible));
        if !changed {
            return;
        }
        if visible {
            self.popup_opened(window);
        } else {
            self.popup_closed(window);
        }
    }
}
