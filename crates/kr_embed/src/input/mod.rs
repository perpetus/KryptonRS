//! Shell input state, focus ownership, interaction generations and coalescing.
#![expect(
    unsafe_code,
    reason = "reads the browser focus callback from a sized C ABI table"
)]

mod keyboard_focus;
#[cfg(windows)]
pub(crate) mod pointer_rest;
pub(crate) mod surfaces;

use crate::{
    platform::{NativeWindow, input},
    registry::ShellId,
    snapshot::ShellSnapshot,
};
use kr_abi_types::KrBrowser;
use kr_core::{
    core::ids::ActionId,
    model::focus_ownership::{FocusOwner, FocusOwnership, FocusSurface},
};
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    mem::{offset_of, size_of},
    num::NonZeroU32,
    rc::Rc,
};

pub(crate) struct InputState {
    pub(crate) id: ShellId,
    pub(crate) frame: NativeWindow,
    pub(crate) frame_identity: Rc<()>,
    pub(crate) presented: Cell<bool>,
    pub(crate) focus: RefCell<FocusOwnership>,
    pub(crate) download_drag: RefCell<Option<gpui::ExternalFileDragCancel>>,
    pub(crate) page_target: Cell<Option<NativeWindow>>,
    pub(crate) pending: Cell<Option<FocusReturn>>,
    pub(crate) grabbing_popups: Cell<usize>,
    pub(crate) active: Cell<bool>,
    pub(crate) window_activation: Cell<Option<bool>>,
    pub(crate) size_move: Cell<bool>,
    pub(crate) sdk_move_size: Cell<bool>,
    pub(crate) menu_loop: Cell<bool>,
    pub(crate) pointer_down: Cell<bool>,
    pub(crate) composing: Cell<bool>,
    pub(crate) text_input_active: Cell<bool>,
    pub(crate) chrome_text_hwnd: Cell<Option<NativeWindow>>,
    pub(crate) hover_refresh_queued: Cell<bool>,
    /// Set while the pointer is on the page and no reveal follows it.
    #[cfg(windows)]
    pub(crate) pointer_rest: Cell<Option<pointer_rest::PointerRest>>,
    pub(crate) menu_dismiss_queued: Cell<bool>,
    pub(crate) pending_menu_dismiss: Cell<Option<PendingMenuDismiss>>,
    pub(crate) pending_popup_focus: Cell<Option<PendingPopupFocus>>,
    pub(crate) popup_focus_queued: Cell<bool>,
    pub(crate) returning_focus: Cell<bool>,
    pub(crate) last_key: Cell<Option<input::NativeKeyEvent>>,
    pub(crate) key_forwarded: Cell<bool>,
    pub(crate) forwarding_key: Cell<bool>,
    pub(crate) switcher_keys: Cell<bool>,
    pub(crate) retracting_sidebar: Cell<bool>,
    /// The docked sidebar is sliding out.
    pub(crate) undocking_sidebar: Cell<bool>,
    pub(crate) retracting_toolbar: Cell<bool>,
    pub(crate) retracting_library: Cell<bool>,
    pub(crate) library_press: Cell<bool>,
    /// The extension whose popup the current press on the chrome closes.
    pub(crate) extension_popup_press: Cell<Option<ActionId>>,
    keyboard: keyboard_focus::KeyboardFocus,
    pub(crate) interaction: Cell<u64>,
    pub(crate) host_focus: Option<HostFocus>,
    /// The shell's host-readable state, for frame hit testing.
    pub(crate) snapshot: RefCell<Option<Rc<RefCell<ShellSnapshot>>>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SurfaceKind {
    Chrome,
    GrabbingPopup,
    GlancePrompt,
    /// A card that takes clicks but never focus or keys.
    Notice,
}

#[derive(Clone, Copy)]
pub(crate) struct FocusReturn {
    pub(crate) generation: u64,
    pub(crate) surface_generation: u64,
}

#[derive(Clone, Copy)]
pub(crate) struct PendingMenuDismiss {
    pub(crate) id: NonZeroU32,
    pub(crate) scroll: Option<(u64, u64, input::NativePoint)>,
}

#[derive(Clone, Copy)]
pub(crate) struct PendingPopupFocus {
    pub(crate) hwnd: NativeWindow,
    pub(crate) surface_generation: u64,
}

type FocusCallback = unsafe extern "C" fn(*mut c_void);

#[derive(Clone, Copy)]
pub(crate) struct HostFocus {
    pub(crate) context: *mut c_void,
    pub(crate) callback: FocusCallback,
}

impl HostFocus {
    /// The browser table and context must follow the ABI's lifetime contract.
    pub(crate) unsafe fn from_browser(browser: *const KrBrowser) -> Option<Self> {
        if browser.is_null() {
            return None;
        }
        // SAFETY: The caller supplies an aligned table with at least a readable size prefix.
        let len = unsafe { browser.cast::<usize>().read() };
        if len < offset_of!(KrBrowser, focus_page) + size_of::<Option<FocusCallback>>() {
            return None;
        }
        // SAFETY: The checked prefix contains the callback slot at its C layout offset.
        let callback = unsafe { &raw const (*browser).focus_page };
        // SAFETY: The callback slot is aligned and initialized by the caller.
        let callback = unsafe { callback.read() }?;
        // SAFETY: The context slot is in the same checked prefix.
        let context = unsafe { &raw const (*browser).self_ };
        // SAFETY: The caller initialized the context slot.
        let context = unsafe { context.read() };
        Some(Self { context, callback })
    }
}

impl InputState {
    /// Initializes the shared state for a registered native frame.
    pub(crate) fn new(
        id: ShellId,
        frame: NativeWindow,
        frame_identity: Rc<()>,
        host_focus: Option<HostFocus>,
    ) -> Self {
        Self {
            id,
            frame,
            frame_identity,
            presented: Cell::new(false),
            focus: RefCell::new(FocusOwnership::default()),
            download_drag: RefCell::new(None),
            page_target: Cell::new(None),
            pending: Cell::new(None),
            grabbing_popups: Cell::new(0),
            active: Cell::new(true),
            window_activation: Cell::new(None),
            size_move: Cell::new(false),
            sdk_move_size: Cell::new(false),
            menu_loop: Cell::new(false),
            pointer_down: Cell::new(false),
            composing: Cell::new(false),
            text_input_active: Cell::new(false),
            chrome_text_hwnd: Cell::new(None),
            hover_refresh_queued: Cell::new(false),
            #[cfg(windows)]
            pointer_rest: Cell::new(None),
            menu_dismiss_queued: Cell::new(false),
            pending_menu_dismiss: Cell::new(None),
            pending_popup_focus: Cell::new(None),
            popup_focus_queued: Cell::new(false),
            returning_focus: Cell::new(false),
            last_key: Cell::new(None),
            key_forwarded: Cell::new(false),
            forwarding_key: Cell::new(false),
            switcher_keys: Cell::new(false),
            retracting_sidebar: Cell::new(false),
            undocking_sidebar: Cell::new(false),
            retracting_toolbar: Cell::new(false),
            retracting_library: Cell::new(false),
            library_press: Cell::new(false),
            extension_popup_press: Cell::new(None),
            keyboard: keyboard_focus::KeyboardFocus::default(),
            interaction: Cell::new(0),
            host_focus,
            snapshot: RefCell::new(None),
        }
    }

    /// Clears the previous presentation's input state before frame routing changes.
    pub(crate) fn reset_presentation(&self, presented: bool) {
        self.presented.set(presented);
        self.window_activation.set(None);
        if !presented {
            self.cancel_download_drag();
        }
        self.note_interaction();
        self.hover_refresh_queued.set(false);
        #[cfg(windows)]
        self.pointer_rest.set(None);
        {
            self.menu_dismiss_queued.set(false);
            self.pending_menu_dismiss.set(None);
            self.pending_popup_focus.set(None);
            self.popup_focus_queued.set(false);
            self.switcher_keys.set(false);
            self.chrome_text_hwnd.set(None);
        }
        self.pointer_down.set(false);
        self.sdk_move_size.set(false);
        self.composing.set(false);
        self.text_input_active.set(false);
        self.returning_focus.set(false);
        self.last_key.set(None);
        self.key_forwarded.set(false);
        self.retracting_sidebar.set(false);
        self.undocking_sidebar.set(false);
        self.retracting_toolbar.set(false);
        self.retracting_library.set(false);
        self.reset_focus();
    }

    pub(crate) fn is_presented(&self) -> bool {
        self.presented.get()
    }

    /// Gives frame hit testing the shell's host-readable state.
    pub(crate) fn attach_snapshot(&self, snapshot: Rc<RefCell<ShellSnapshot>>) {
        *self.snapshot.borrow_mut() = Some(snapshot);
    }

    pub(crate) fn frame(&self) -> NativeWindow {
        self.frame
    }

    pub(crate) fn in_size_move(&self) -> bool {
        self.size_move.get()
    }

    pub(crate) fn in_sdk_move_size(&self) -> bool {
        self.sdk_move_size.get()
    }

    /// Whether a drag is moving or resizing the browser window.
    pub(crate) fn in_frame_drag(&self) -> bool {
        self.in_size_move() || self.in_sdk_move_size()
    }

    pub(crate) fn in_menu_loop(&self) -> bool {
        self.menu_loop.get()
    }

    pub(crate) fn has_grabbing_popup(&self) -> bool {
        self.grabbing_popups.get() != 0
    }

    /// Whether an open popup may hang from the popup anchor window. On Wayland a
    /// popup closes with the window that it hangs from.
    pub(crate) fn needs_popup_anchor(&self) -> bool {
        #[cfg(target_os = "linux")]
        if self.has_resting_popup() {
            return true;
        }
        self.has_grabbing_popup()
    }

    pub(crate) fn download_drag_active(&self) -> bool {
        self.download_drag.borrow().is_some()
    }

    pub(crate) fn composing(&self) -> bool {
        self.composing.get()
    }

    pub(crate) fn interaction(&self) -> u64 {
        self.interaction.get()
    }

    pub(crate) fn set_reveal_retracting(&self, surface: kr_shell::ChromeSurface, retracting: bool) {
        let changed = match surface {
            kr_shell::ChromeSurface::SidebarReveal => {
                self.retracting_sidebar.replace(retracting) != retracting
            }
            kr_shell::ChromeSurface::ToolbarReveal => {
                self.retracting_toolbar.replace(retracting) != retracting
            }
            kr_shell::ChromeSurface::Library => {
                self.retracting_library.replace(retracting) != retracting
            }
            kr_shell::ChromeSurface::Sidebar => {
                self.undocking_sidebar.replace(retracting) != retracting
            }
            kr_shell::ChromeSurface::Toolbar
            | kr_shell::ChromeSurface::Onboarding
            | kr_shell::ChromeSurface::StartPage
            | kr_shell::ChromeSurface::Chat(_) => false,
        };
        if changed {
            self.sync_focus_surfaces();
        }
    }

    pub(crate) fn reveal_retracting(&self, surface: kr_shell::ChromeSurface) -> bool {
        match surface {
            kr_shell::ChromeSurface::SidebarReveal => self.retracting_sidebar.get(),
            kr_shell::ChromeSurface::ToolbarReveal => self.retracting_toolbar.get(),
            kr_shell::ChromeSurface::Library => self.retracting_library.get(),
            kr_shell::ChromeSurface::Sidebar => self.undocking_sidebar.get(),
            kr_shell::ChromeSurface::Toolbar
            | kr_shell::ChromeSurface::Onboarding
            | kr_shell::ChromeSurface::StartPage
            | kr_shell::ChromeSurface::Chat(_) => false,
        }
    }

    /// Transitions a retained `GrabbingPopup` NativeWindow between open and hidden state
    /// idempotently, releasing `FocusSurface::Menu`, queuing focus return and
    /// hover refresh once when the last grabbing popup finishes hiding.
    pub(crate) fn can_open_switcher(&self) -> bool {
        if !self.presented.get() || self.grabbing_popups.get() > 0 {
            return false;
        }
        self.snapshot.borrow().as_ref().is_some_and(|snap| {
            let s = snap.borrow();
            s.presented
                && s.menu_id.is_none()
                && !s.command_bar_open
                && !s.library_open
                && !s.editor_open
                && !s.modal_open
        })
    }

    pub(crate) fn folder_menu_serial(&self) -> Option<u32> {
        let slot = self.snapshot.try_borrow().ok()?;
        slot.as_ref()?.try_borrow().ok()?.folder_menu_serial
    }

    /// The extension whose popup is open.
    pub(crate) fn extension_popup(&self) -> Option<ActionId> {
        let slot = self.snapshot.try_borrow().ok()?;
        slot.as_ref()?.try_borrow().ok()?.extension_popup
    }

    pub(crate) fn open_menu_id(&self) -> Option<NonZeroU32> {
        let slot = self.snapshot.try_borrow().ok()?;
        slot.as_ref()?.try_borrow().ok()?.menu_id
    }

    pub(crate) fn command_bar_open(&self) -> bool {
        self.snapshot
            .try_borrow()
            .ok()
            .and_then(|slot| {
                slot.as_ref()
                    .and_then(|snapshot| snapshot.try_borrow().ok().map(|s| s.command_bar_open))
            })
            .unwrap_or(false)
    }

    pub(crate) fn library_shown(&self) -> bool {
        self.snapshot
            .try_borrow()
            .ok()
            .and_then(|slot| {
                slot.as_ref()
                    .and_then(|snapshot| snapshot.try_borrow().ok().map(|s| s.library_shown))
            })
            .unwrap_or(false)
    }

    /// Whether the press behind the current click already closed the Library.
    /// Its button must not open it again.
    pub(crate) fn take_library_press(&self) -> bool {
        self.library_press.replace(false)
    }

    pub(crate) fn boost_serial(&self) -> Option<u32> {
        let slot = self.snapshot.try_borrow().ok()?;
        slot.as_ref()?.try_borrow().ok()?.boost_serial
    }

    pub(crate) fn inline_rename_id(&self) -> Option<gpui::EntityId> {
        let slot = self.snapshot.try_borrow().ok()?;
        slot.as_ref()?.try_borrow().ok()?.inline_rename
    }

    pub(crate) fn scroll_dismissible_menu_id(&self) -> Option<NonZeroU32> {
        let slot = self.snapshot.try_borrow().ok()?;
        slot.as_ref()?.try_borrow().ok()?.menu_scroll_dismissible()
    }

    pub(crate) fn popup_visibility_changed(&self, hwnd: NativeWindow, visible: bool) {
        if visible {
            self.grabbing_popups.set(self.grabbing_popups.get() + 1);
            self.sync_focus_surfaces();
        } else {
            if self
                .pending_popup_focus
                .get()
                .is_some_and(|pending| pending.hwnd == hwnd)
            {
                self.pending_popup_focus.set(None);
            }
            let remaining = self.grabbing_popups.get().saturating_sub(1);
            self.grabbing_popups.set(remaining);
            self.sync_focus_surfaces();
            if remaining == 0 {
                self.queue_focus_return();
                self.queue_hover_refresh();
            }
        }
    }

    pub(crate) fn refresh_focus_surfaces_from_snapshot(&self) {
        let was_transient = self.focus.borrow().owner() == FocusOwner::Transient;
        self.sync_focus_surfaces();
        if was_transient && self.focus.borrow().owner() != FocusOwner::Transient {
            self.queue_focus_return();
        }
    }

    /// Coalesces one hover refresh onto the frame message queue without
    /// entering GPUI or `App` directly from hooks or sent messages.
    pub(crate) fn queue_hover_refresh(&self) {
        if !self.presented.get() || self.hover_refresh_queued.get() {
            return;
        }
        let Some(wake) = input::FrameWake::hover(self.frame) else {
            return;
        };
        self.hover_refresh_queued.set(true);
        if !wake.post(self.id) {
            self.hover_refresh_queued.set(false);
        }
    }

    pub(crate) fn note_interaction(&self) {
        self.interaction.set(self.interaction.get().wrapping_add(1));
    }

    /// Records that no chrome editor currently holds text input without turning
    /// the preceding text session into a pointer loan, then queues focus return.
    pub(crate) fn clear_text_input(&self) {
        self.chrome_text_hwnd.set(None);
        self.pending_popup_focus.set(None);
        self.text_input_active.set(false);
        self.queue_focus_return();
    }

    pub(crate) fn address_focus_generation(&self, check_eligibility: bool) -> Option<u64> {
        if check_eligibility && !input::address_focus_allowed(self) {
            return None;
        }
        Some(self.interaction.get())
    }

    pub(crate) fn sync_focus_surfaces(&self) {
        let mut focus = self.focus.borrow_mut();
        focus.set_surface(
            FocusSurface::SidebarReveal,
            self.retracting_sidebar.get() || self.undocking_sidebar.get(),
        );
        focus.set_surface(FocusSurface::ToolbarReveal, self.retracting_toolbar.get());
        if let Ok(slot) = self.snapshot.try_borrow()
            && let Some(snap) = slot.as_ref().and_then(|snap| snap.try_borrow().ok())
        {
            focus.set_surface(
                FocusSurface::Menu,
                self.grabbing_popups.get() != 0 || snap.menu_id.is_some(),
            );
            focus.set_surface(FocusSurface::Search, snap.command_bar_open);
            focus.set_surface(
                FocusSurface::Library,
                snap.library_open || self.retracting_library.get(),
            );
            focus.set_surface(FocusSurface::Editor, snap.editor_open);
            focus.set_surface(FocusSurface::Modal, snap.modal_open);
        } else {
            focus.set_surface(FocusSurface::Menu, self.grabbing_popups.get() != 0);
        }
    }

    pub(crate) fn space_creation_active(&self) -> bool {
        if let Ok(slot) = self.snapshot.try_borrow()
            && let Some(snap) = slot.as_ref().and_then(|snap| snap.try_borrow().ok())
        {
            return snap.layout.sidebar_creating_space;
        }
        false
    }

    pub(crate) fn reset_focus(&self) {
        self.page_target.set(None);
        self.pending.set(None);
        self.pending_popup_focus.set(None);
        self.text_input_active.set(false);
        self.focus.borrow_mut().enter(FocusOwner::Page);
    }

    pub(crate) fn ownership_allows_return(
        &self,
        focus: &FocusOwnership,
        expected_gen: u64,
    ) -> bool {
        if focus.can_return(expected_gen) {
            return true;
        }
        // `FocusOwner::Text` stays until return checks whether an editor still holds text
        // (`shell_view.cpp:2836-2858`), instead of reclassifying as `PointerChrome`.
        self.active.get()
            && !self.text_input_active.get()
            && expected_gen == focus.generation()
            && focus.owner() == FocusOwner::Text
    }

    pub(crate) fn window_activation(&self) -> Option<bool> {
        self.window_activation.get()
    }

    pub(crate) fn queue_focus_return(&self) {
        self.sync_focus_surfaces();
        if self.pending.get().is_some() {
            return;
        }
        let focus = self.focus.borrow();
        if !self.ownership_allows_return(&focus, focus.generation()) {
            return;
        }
        drop(focus);
        let Some(target) = self.resolve_restore_target() else {
            return;
        };
        if !self.can_restore(target) {
            return;
        }
        let Some(wake) = input::FrameWake::focus_return(self.frame) else {
            return;
        };
        let focus = self.focus.borrow();
        self.pending.set(Some(FocusReturn {
            generation: focus.generation(),
            surface_generation: focus.surface_generation(),
        }));
        if !wake.post(self.id) {
            self.pending.set(None);
        }
    }

    pub(crate) fn finish_focus_return(&self) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        self.sync_focus_surfaces();
        let focus = self.focus.borrow();
        if pending.generation != focus.generation() {
            drop(focus);
            self.queue_focus_return();
            return;
        }
        if !self.ownership_allows_return(&focus, pending.generation)
            || focus.surface_generation() != pending.surface_generation
        {
            return;
        }
        drop(focus);
        let Some(target) = self.resolve_restore_target() else {
            return;
        };
        if !self.can_restore(target) {
            return;
        }
        self.restore_focus(target);
    }

    pub(crate) fn begin_text_focus(&self) -> bool {
        if !self.presented.get() {
            return false;
        }
        let current = input::current_focus();
        if let Some(host) = self.host_focus(current) {
            self.page_target.set(Some(host));
        } else if self.page_target.get().is_none() {
            self.page_target.set(Some(self.frame));
        }
        self.pending.set(None);
        self.pending_popup_focus.set(None);
        self.text_input_active.set(true);
        self.focus.borrow_mut().enter(FocusOwner::Text);
        true
    }
}
