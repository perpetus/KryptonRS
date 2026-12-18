//! Persistent navigation controls and the toolbar's connection to the page.

use crate::core::{color::Color, flags::Flags};
use crate::layout::shell_layout::ShellLayout;
use crate::metrics::{sidebar, toolbar, window};
use crate::model::{
    layout::{LayoutFlag, ToolbarLayout},
    navigation::NavState,
    ui_text::{navigation::NavigationText, window::WindowText},
    window::WindowFlag,
};
use crate::state::tabs::TabsState;

/// State of the window and browser controls shown with the address field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolbarControls {
    pub show_window_controls: bool,
    pub show_compact_toggle: bool,
    pub compact: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub is_loading: bool,
    pub maximized: bool,
    pub fullscreen: bool,
    pub window_active: bool,
}

impl ToolbarControls {
    /// The loading tab uses the same button for Stop.
    #[must_use]
    pub const fn reload_label(self) -> NavigationText {
        if self.is_loading {
            NavigationText::Stop
        } else {
            NavigationText::Reload
        }
    }

    /// The maximized window uses the same control for Restore.
    #[must_use]
    pub const fn maximize_label(self) -> WindowText {
        if self.maximized {
            WindowText::Restore
        } else {
            WindowText::Maximize
        }
    }
}

/// In single-toolbar mode the compact toggle needs room beside the other
/// header buttons, including custom captions when the window draws them.
#[must_use]
pub fn present_toolbar_controls(
    nav: &NavState,
    window: Flags<WindowFlag>,
    layout: &ShellLayout,
    prefs: Flags<LayoutFlag>,
) -> ToolbarControls {
    let show_window_controls = !layout.native_titlebar.enabled;
    let min_toggle_width = 2.0 * sidebar::PADDING
        + 5.0 * (toolbar::BUTTON_SIZE + 2.0 * toolbar::BUTTON_MARGIN)
        + if show_window_controls {
            3.0 * window::CAPTION_BUTTON_WIDTH
        } else {
            0.0
        };
    ToolbarControls {
        show_window_controls,
        show_compact_toggle: layout.toolbar_layout != ToolbarLayout::Single
            || layout.sidebar.width >= min_toggle_width,
        compact: prefs.has(LayoutFlag::CompactMode),
        can_go_back: nav.can_go_back,
        can_go_forward: nav.can_go_forward,
        is_loading: nav.is_loading,
        maximized: window.has(WindowFlag::Maximized),
        fullscreen: window.has(WindowFlag::Fullscreen) || window.has(WindowFlag::TabFullscreen),
        window_active: window.has(WindowFlag::Active),
    }
}

/// Seamless chrome follows the browser's active page, including a transient page.
#[must_use]
pub fn toolbar_page_color(layout: &ShellLayout, tabs: &TabsState) -> Color {
    if layout.seamless_toolbar {
        tabs.active()
            .and_then(|id| tabs.find(id))
            .map_or_else(Color::default, |tab| tab.page_color)
    } else {
        Color::default()
    }
}
