//! Closes popup windows that stay hidden.
//!
//! A popup window is kept after it hides, so that it opens again at once. But
//! each one holds its own drawing buffers, letters and icons, and those come
//! out of ordinary memory on most laptops. After a while without use the
//! window closes, and the next opening creates a new one, as the first did.

use std::{collections::HashMap, time::Duration};

use gpui::{App, AsyncApp, Global, Pixels, Size, Task, Window, WindowId, popup::PopupOptions};

/// How long a hidden popup keeps its window.
const KEPT: Duration = Duration::from_secs(60);

/// One waiting task per hidden popup. Showing the popup again drops it.
#[derive(Default)]
struct HiddenPopups(HashMap<WindowId, Task<()>>);

impl Global for HiddenPopups {}

/// Hides a popup, whose owner opens a new window once this one has closed.
pub(crate) fn hide(window: &Window, cx: &mut App) {
    window.hide_anchored_popup();
    let handle = window.window_handle();
    let id = handle.window_id();
    let task = cx.spawn(async move |cx: &mut AsyncApp| {
        cx.background_executor().timer(KEPT).await;
        cx.update(|cx| {
            if let Some(task) = cx.default_global::<HiddenPopups>().0.remove(&id) {
                // This is that task, which ends here by itself.
                task.detach();
            }
            // It may have closed with its browser window meanwhile. A popup
            // that its owner moved directly may be back on screen.
            drop(handle.update(cx, |_, window, _| {
                if !window.is_visible() {
                    window.remove_window();
                }
            }));
        });
    });
    cx.default_global::<HiddenPopups>().0.insert(id, task);
}

/// Shows a popup that may have been hidden.
pub(crate) fn show(
    window: &mut Window,
    options: &PopupOptions,
    size: Size<Pixels>,
    focus: bool,
    cx: &mut App,
) {
    let id = window.window_handle().window_id();
    if cx.has_global::<HiddenPopups>() {
        drop(cx.global_mut::<HiddenPopups>().0.remove(&id));
    }
    window.show_anchored_popup(options, size, focus);
}
