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

    /// Counts a popup that opens. One that `rests` counts from when it gets the
    /// keyboard, and only until it loses it.
    pub(crate) fn open_popup(&self, window: NativeWindow, rests: bool) {
        ROUTER.with_borrow_mut(|router| router.surfaces.set_rests(window, rests));
        if !rests {
            self.count_popup(window, true);
        }
    }

    pub(crate) fn set_popup_visible(&self, window: NativeWindow, visible: bool) {
        if !visible {
            ROUTER.with_borrow_mut(|router| router.surfaces.set_rests(window, false));
        }
        self.count_popup(window, visible);
    }

    /// Gives the keyboard to an open popup that rests beside the page.
    pub(crate) fn focus_resting_popup(&self, window: NativeWindow) {
        // The switcher's keys go through the page.
        if !self.has_keyboard(window) && !self.switcher_keys.get() {
            self.count_popup(window, true);
        }
    }

    pub(super) fn popup_rests(&self, window: NativeWindow) -> bool {
        ROUTER.with_borrow(|router| router.surfaces.rests(window))
    }

    pub(crate) fn has_resting_popup(&self) -> bool {
        ROUTER.with_borrow(|router| {
            router
                .surfaces
                .iter()
                .any(|(_, surface)| surface.rests && self.owns(surface))
        })
    }

    /// Stops counting the resting popups that lost the keyboard.
    pub(crate) fn settle_resting_popups(&self) {
        let holder = runtime::keyboard_window(self.frame);
        let left: Vec<_> = ROUTER.with_borrow(|router| {
            router
                .surfaces
                .iter()
                .filter(|(window, surface)| {
                    surface.rests
                        && surface.visible
                        && Some(**window) != holder
                        && self.owns(surface)
                })
                .map(|(window, _)| *window)
                .collect()
        });
        for window in left {
            self.count_popup(window, false);
        }
    }

    fn owns(&self, surface: &Surface) -> bool {
        surface
            .owner
            .upgrade()
            .is_some_and(|state| state.id == self.id)
    }

    fn count_popup(&self, window: NativeWindow, visible: bool) {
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
