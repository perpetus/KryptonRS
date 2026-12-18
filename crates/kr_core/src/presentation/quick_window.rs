//! Quick window context, after the shell layout selects the quick surface.

use crate::layout::shell_layout::ShellLayout;
use crate::model::{downloads::Download, window::QuickWindowInfo};
use crate::state::{library::LibraryState, window::WindowChromeState, workspaces::WorkspacesState};

/// Browser metadata and download rows available to the quick window.
#[derive(Debug)]
pub struct QuickWindow<'a> {
    pub info: &'a QuickWindowInfo,
    pub workspace_name: &'a str,
    pub downloads: &'a [Download],
}

/// The quick surface receives download notices once the browser supplies its context.
#[must_use]
pub fn present_quick_window<'a>(
    layout: &ShellLayout,
    chrome: &'a WindowChromeState,
    workspaces: &'a WorkspacesState,
    library: &'a LibraryState,
) -> Option<QuickWindow<'a>> {
    if !layout.quick {
        return None;
    }
    let info = chrome.quick_window()?;
    let workspace_name = info
        .space
        .and_then(|space| workspaces.find(space))
        .map_or("", |space| space.name.as_str());
    Some(QuickWindow {
        info,
        workspace_name,
        downloads: library.downloads(),
    })
}
