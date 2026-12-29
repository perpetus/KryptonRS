//! Focus ownership across a native download file drag.

#![expect(
    unsafe_code,
    reason = "reads Win32 visibility, capture and focus on the source thread"
)]

use std::{cell::Cell, rc::Rc};

use gpui::{ExternalFileDrag, ExternalFileDragCancel};
use kr_core::model::focus_ownership::FocusSurface;
use windows::Win32::{
    Foundation::HWND,
    UI::{
        Input::KeyboardAndMouse::{GetCapture, GetFocus},
        WindowsAndMessaging::{GW_OWNER, GetForegroundWindow, GetWindow, IsChild, IsWindowVisible},
    },
};

use super::{InputState, SurfaceKind, route};

impl InputState {
    pub(crate) fn download_file_drag(self: &Rc<Self>, source: HWND) -> ExternalFileDrag {
        let interaction = self.interaction.get();
        let generation = self.focus.borrow().surface_generation();
        let cancel = ExternalFileDragCancel::default();
        let started = Rc::new(Cell::new(false));
        let begin_owner = Rc::downgrade(self);
        let end_owner = begin_owner.clone();
        let begin_started = started.clone();
        let begin_cancel = cancel.clone();
        ExternalFileDrag {
            cancel,
            picture: None,
            begin: Box::new(move || {
                let Some(owner) = begin_owner.upgrade() else {
                    return false;
                };
                if owner.interaction.get() != interaction
                    || owner.focus.borrow().surface_generation() != generation
                    || !owner.can_begin_download_drag(source)
                {
                    return false;
                }
                *owner.download_drag.borrow_mut() = Some(begin_cancel);
                owner
                    .focus
                    .borrow_mut()
                    .set_surface(FocusSurface::DownloadDrag, true);
                owner.queue_hover_refresh();
                begin_started.set(true);
                true
            }),
            end: Box::new(move |_| {
                if started.get()
                    && let Some(owner) = end_owner.upgrade()
                {
                    owner.finish_download_drag();
                }
            }),
        }
    }

    fn can_begin_download_drag(&self, source: HWND) -> bool {
        let Some(source_route) = route(source).filter(|routed| routed.owner.id == self.id) else {
            return false;
        };
        // The non-activating download shelf is an owned popup and does
        // not register as a grabbing input surface.
        if source_route.surface.is_none()
            // SAFETY: Source is a live GPUI HWND supplied by the shelf.
            && unsafe { GetWindow(source, GW_OWNER) }.is_err()
        {
            return false;
        }
        if !self.presented.get()
            || !self.active.get()
            || self.download_drag.borrow().is_some()
            || self.size_move.get()
            || self.menu_loop.get()
        {
            return false;
        }
        let source_grabs = usize::from(source_route.surface == Some(SurfaceKind::GrabbingPopup));
        if self.grabbing_popups.get() > source_grabs
            || self.snapshot.borrow().as_ref().is_some_and(|snapshot| {
                let snapshot = snapshot.borrow();
                snapshot.menu_id.is_some()
                    || snapshot.command_bar_open
                    || snapshot.modal_open
                    || snapshot.editor_open
                    || snapshot.switcher_open
            })
        {
            return false;
        }
        // SAFETY: Source belongs to the current thread's registered surfaces.
        if !unsafe { IsWindowVisible(source) }.as_bool() {
            return false;
        }
        // SAFETY: This only queries the foreground HWND before claiming the gesture.
        if !self.owns_window(unsafe { GetForegroundWindow() }) {
            return false;
        }
        // SAFETY: Read-only UI-thread capture query.
        let capture = unsafe { GetCapture() };
        // SAFETY: An unrelated or invalid HWND is rejected by IsChild.
        capture.is_invalid() || capture == source || unsafe { IsChild(source, capture) }.as_bool()
    }

    fn finish_download_drag(&self) {
        self.download_drag.borrow_mut().take();
        self.pointer_down.set(false);
        self.focus
            .borrow_mut()
            .set_surface(FocusSurface::DownloadDrag, false);
        self.queue_hover_refresh();
        // SAFETY: Read-only queries. They may return null when focus is elsewhere.
        let foreground = unsafe { GetForegroundWindow() };
        // SAFETY: Read-only focus query on the current UI thread.
        let focus = unsafe { GetFocus() };
        if self.presented.get() && self.owns_window(foreground) && !focus.is_invalid() {
            self.queue_focus_return();
        }
    }

    pub(crate) fn cancel_download_drag(&self) {
        if let Some(cancel) = self.download_drag.borrow().as_ref() {
            cancel.cancel();
        }
    }
}
