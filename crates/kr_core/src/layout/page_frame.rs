//! How the page card meets the chrome around it.

use crate::{
    core::flags::Flags,
    layout::shell_layout::{ShellLayout, join_toolbar_to_page, page_frame_margin},
    model::{
        appearance_controls::CornerStyle,
        layout::{LayoutFlag, LayoutPrefs},
        window::{WindowFlag, WindowState},
    },
    presentation::{
        appearance_controls::resolve_radius,
        settings::layout::{LayoutOption, layout_option_available},
    },
};

/// What the page card's look depends on besides the window and its layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageFrame {
    pub corners: CornerStyle,
    /// Nothing about the page or the theme keeps the toolbar apart from it.
    pub joinable: bool,
}

/// Rounds the page card as Appearance asks, and joins the toolbar to it where
/// the layout wants a page-coloured one.
pub fn frame_page(
    layout: &mut ShellLayout,
    window: &WindowState,
    prefs: &LayoutPrefs,
    frame: PageFrame,
) {
    layout.card_radius = resolve_radius(layout.card_radius, frame.corners);
    let blocked = Flags::from(WindowFlag::Fullscreen)
        | WindowFlag::TabFullscreen.into()
        | WindowFlag::ContentRows.into();
    if frame.joinable
        && prefs.flags.has(LayoutFlag::SeamlessToolbar)
        && layout_option_available(prefs, LayoutOption::SeamlessToolbar)
        && !layout.quick
        && !window.flags.has_any(blocked)
    {
        let margin = page_frame_margin(window.client, prefs.flags);
        join_toolbar_to_page(layout, window.client, margin);
    }
}
