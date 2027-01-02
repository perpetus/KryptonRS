//! Host-side chrome mount contract shared between `kr_preview` and `kr_embed`.
//!
//! `kr_shell` views stay free of window creation and platform crates. Each host
//! mounts [`ChromeSurface`] roots inside its own window or composed child HWND
//! and handles top-level tool windows through [`ShellHost`].

use std::{num::NonZeroIsize, rc::Rc};

use gpui::{
    AnyWindowHandle, App, Bounds, ExternalFileDrag, ExternalFileDragCancel, KeyDownEvent, Pixels,
    Window,
};
use kr_core::{core::geometry::Rect, layout::window_buttons::WindowButtonTargets};

/// One chrome region that a host mounts against a shared [`crate::ShellSession`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChromeSurface {
    /// Steady docked vertical sidebar.
    Sidebar,
    /// Steady docked top toolbar and/or horizontal tab strip.
    Toolbar,
    /// Compact-mode floating sidebar overlay raised above the page.
    SidebarReveal,
    /// Compact-mode floating toolbar overlay raised above the page.
    ToolbarReveal,
    /// Library panel over the sidebar and page, created on first open.
    Library,
    /// Full-window onboarding surface.
    Onboarding,
    /// The new tab page in place of the browser's own.
    StartPage,
    /// A chat, whose answers the browser draws between its two parts.
    Chat(ChatPart),
}

/// The interface's part of a chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChatPart {
    /// Its title and buttons, and without answers what it offers.
    Top,
    /// The question, and what waits for the user.
    Bottom,
    /// The strip between the page and the chat, which changes its width.
    Edge,
}

/// Which UI surface currently owns chrome text-input focus
/// (`shell_view.cpp:1985-1991`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextInputSurface {
    /// Chrome surface hosting an inline editor (space creation, tab/folder rename).
    Chrome(ChromeSurface),
    /// Anchored or floating popup surface hosting an editor (command bar).
    Popup,
}

/// Top-level tool windows opened by the host on behalf of `kr_shell`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolWindowKind {
    Settings,
    TaskManager,
}

/// Host-pushed edge-hover trigger state for compact mode reveals.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EdgeHoverState {
    pub sidebar_edge: bool,
    pub toolbar_edge: bool,
}

/// Continuation invoked once the host has a popup anchor window handle.
pub type PopupAnchorCallback = Box<dyn FnOnce(AnyWindowHandle, &mut App)>;

/// An anchored editor's native light-dismiss target.
pub struct FlyoutLightDismiss {
    /// Card bounds in client DIPs, excluding the transparent shadow.
    pub card: Bounds<Pixels>,
    /// Generation-checked callback for this presentation.
    pub dismiss: Rc<dyn Fn(&mut App)>,
}

/// Host operations that `kr_shell` delegates to `kr_preview` or `kr_embed`.
pub trait ShellHost: 'static {
    /// Profile-owned plugin directory for a regular window. Private and guest hosts return None.
    fn plugin_directory(&self) -> Option<std::path::PathBuf> {
        None
    }

    /// Opens the directory the host supplied in the system file manager.
    fn open_plugin_folder(&self, _folder: &std::path::Path, _cx: &mut App) {}

    /// Current native input generation for deferred keyboard-focus claims.
    fn interaction_generation(&self) -> Option<u64> {
        None
    }

    /// Applies a new owner theme to native popup materials already on screen.
    fn sync_theme_backdrops(&self, _owner: gpui::EntityId, _cx: &mut App) {}

    /// Reads a newly copied web URL for an empty address field, when supported.
    fn new_clipboard_link(&self) -> Option<String> {
        None
    }

    /// Looks for a newly copied web URL where reading the clipboard can take a
    /// moment. `None` when there is nothing new to look at.
    fn find_clipboard_link(&self) -> Option<kr_ui::clipboard::ClipboardText> {
        None
    }

    /// Whether page links can be sent to the system Share surface.
    fn can_share_page(&self) -> bool {
        false
    }

    /// Opens Share on the main frame without changing chrome keyboard focus.
    fn share_page(&self, _url: &str, _title: &str) {}

    /// Configures a notification window that may have a pointer action.
    fn configure_notification_popup(&self, window: &Window, interactive: bool) {
        if !interactive {
            self.configure_passive_popup(window);
        }
    }

    /// Registers a visible, pointer-interactive Glance prompt for native key routing.
    fn glance_prompt_visibility_changed(&self, _window: &Window, _open: bool) {}

    /// Registers a visible notice card: it takes clicks but never focus. A
    /// hidden one lets go of the popup anchor and refreshes hover beneath it.
    fn notice_visibility_changed(&self, _window: &Window, _open: bool) {}

    /// Enters Glance prompt keyboard navigation explicitly.
    fn focus_glance_prompt(&self, window: &Window, _cx: &mut App) -> bool {
        window.activate_window();
        true
    }

    /// Whether the native frame owns compact reveal hit testing and timers.
    fn drives_compact_reveals(&self) -> bool {
        false
    }

    /// Returns the live popup parent's client origin in frame-client DIPs.
    fn popup_parent_origin(&self, _parent: AnyWindowHandle, _cx: &mut App) -> Option<(f32, f32)> {
        None
    }

    /// Opens or focuses a top-level tool window.
    fn open_tool_window(&self, kind: ToolWindowKind, cx: &mut App);

    /// Closes an open top-level tool window if present.
    fn close_tool_window(&self, kind: ToolWindowKind, cx: &mut App);

    /// Provides a popup anchor window handle when no steady [`ChromeSurface`]
    /// is visible (for host-triggered context menus, Ctrl+L command bar, and
    /// Ctrl+Tab switcher).
    ///
    /// The host may defer invoking `open` until its 1×1 anchor exists or drop
    /// it if the profile hides or tears down first. Callers must revalidate
    /// interaction generation and focus/presentation state before opening.
    fn with_popup_anchor(&self, open: PopupAnchorCallback, cx: &mut App);

    /// Publishes measured interactive chrome control rectangles in frame-client
    /// DIPs (`shell_view.cpp:4158-4225`). `None` means controls have not been
    /// measured yet (fail closed).
    fn set_caption_controls(&self, _controls: Option<&[Rect]>) {}

    /// Publishes where the system takes the pointer for the window buttons of
    /// a toolbar that joins the page, in frame-client DIPs. Sent just before
    /// the caption controls, which contain them.
    fn set_window_buttons(&self, _targets: WindowButtonTargets) {}

    /// Moves the browser window with the pointer, whose primary button is
    /// down. The system keeps the button's release.
    fn start_window_move(&self) {}

    /// Publishes which chrome surface currently holds keyboard text-input focus
    /// so the embed host can grant or release Win32 HWND focus.
    fn set_text_input(&self, _surface: Option<TextInputSurface>) {}

    /// Forwards an unhandled root keystroke to the host browser shortcut handler
    /// (`NativeInput::ForwardUnhandledKey`, `native_input.cpp:406-427`).
    ///
    /// Returns `true` when the host consumed the keystroke.
    fn forward_unhandled_key(&self, _keystroke: &gpui::Keystroke) -> bool {
        false
    }
    /// Notifies the host when a shell popup (`AnchoredPopup`) opens or finishes
    /// hiding so `kr_embed` can track active `GrabbingPopup` HWNDs across
    /// retained show/hide cycles.
    ///
    /// Called inside the popup's window closure/update: `open = true` right
    /// after opening or `show_anchored_popup()`, and `open = false`
    /// immediately *after* `hide_anchored_popup()` returns (never on release or
    /// destroy).
    fn popup_visibility_changed(&self, _window: &Window, _open: bool) {}

    /// Like opening through [`Self::popup_visibility_changed`], for a popup that
    /// stays open while the user works elsewhere. It holds back hover, previews
    /// and typing in the page only while it has the keyboard.
    ///
    /// `_focus` says whether it opened to take the keyboard.
    fn resting_popup_opened(&self, window: &Window, _focus: bool) {
        self.popup_visibility_changed(window, true);
    }

    /// Gives the keyboard to an open popup that stays open while the user works
    /// elsewhere.
    fn focus_resting_popup(&self, window: &Window) {
        window.activate_window();
    }

    /// Associates an embedded popup's native lifecycle events with its Boost draft.
    fn trace_boost_popup(&self, _window: &Window, _serial: Option<u32>) {}

    /// Publishes or clears the light-dismiss target of a registered flyout.
    fn set_flyout_light_dismiss(&self, _window: &Window, _target: Option<FlyoutLightDismiss>) {}

    /// Marks a passive, display-only popup (`tab_preview`, `notification`) as
    /// click-through and non-activating on platforms that support it.
    fn configure_passive_popup(&self, _window: &Window) {}

    /// The handle of the interface's own window that the browser can place
    /// one of its windows above, or none when it can't.
    fn browser_layer_owner(&self, _window: &Window) -> Option<usize> {
        None
    }

    /// Prepares a download file-drag lifecycle for a measured source window.
    /// Embedded hosts can reject a gesture superseded by a newer input owner.
    fn download_file_drag(&self, _window: &Window) -> Option<ExternalFileDrag> {
        Some(ExternalFileDrag {
            cancel: ExternalFileDragCancel::default(),
            picture: None,
            begin: Box::new(|| true),
            end: Box::new(|_| {}),
        })
    }

    /// Attaches native owned top-level window styles, owner, DWM titlebar
    /// theme, and min-size subclass for Settings, Task Manager, or Site
    /// Permissions.
    fn configure_tool_window(
        &self,
        _kind: ToolWindowKind,
        _window: &Window,
        _width_dip: f32,
        _height_dip: f32,
        _min_width_dip: f32,
        _min_height_dip: f32,
    ) {
    }

    /// Whether `window` lost activation to an actual pointer press outside it
    /// and the windows it owns (`SettingsWindow::OnPointerPress`). Opening and
    /// programmatic focus handoffs also deactivate a window; only an outside
    /// press may light-dismiss it.
    fn deactivated_by_outside_press(&self, _window: &Window) -> bool {
        false
    }

    /// Whether the host hides a tool window that is dismissed and shows it
    /// again later. Elsewhere it is closed and opened anew.
    fn hides_tool_windows(&self) -> bool {
        false
    }

    /// The native browser window that tool windows stay above, where the window
    /// system needs to be told when they open.
    fn tool_window_parent(&self) -> Option<NonZeroIsize> {
        None
    }

    /// Notifies the host when a top-level tool window becomes visible or hides
    /// so `kr_embed` can show/hide it and queue a hover refresh on hide.
    fn tool_window_visibility_changed(
        &self,
        _kind: ToolWindowKind,
        _window: &Window,
        _visible: bool,
    ) {
    }

    /// Notifies the host that a hidden tool window is about to close for good.
    /// Another one is configured when the tool opens again.
    fn tool_window_closing(&self, _kind: ToolWindowKind) {}
}

/// Default no-op host for standalone sessions or tests without secondary windows.
#[derive(Default)]
pub struct NoopShellHost;

impl ShellHost for NoopShellHost {
    fn open_tool_window(&self, _kind: ToolWindowKind, _cx: &mut App) {}

    fn close_tool_window(&self, _kind: ToolWindowKind, _cx: &mut App) {}

    fn with_popup_anchor(&self, _open: PopupAnchorCallback, _cx: &mut App) {}
}

/// Forwards an unhandled bubble-phase root `key_down` event to [`ShellHost`],
/// skipping IME composition and text-producing keystrokes while a text input is
/// focused so `WM_CHAR` typing never triggers browser shortcuts.
pub(crate) fn forward_unhandled_root_key<V>(
    host: &dyn ShellHost,
    event: &KeyDownEvent,
    text_input_focused: bool,
    ime_composing: bool,
    cx: &mut gpui::Context<V>,
) {
    if ime_composing {
        return;
    }
    let mods = event.keystroke.modifiers;
    let is_text_char = text_input_focused
        && event.keystroke.key_char.is_some()
        && !mods.control
        && !mods.alt
        && !mods.platform;
    if is_text_char {
        return;
    }
    if host.forward_unhandled_key(&event.keystroke) {
        cx.stop_propagation();
    }
}
