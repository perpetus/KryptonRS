//! The clipboard that text fields use.
//!
//! On Wayland the browser owns the program's one clipboard connection. The
//! interface then reads and writes through it, and a read can take a moment,
//! because the program that has the text sends it when it wants to.

use std::{pin::Pin, rc::Rc};

use gpui::{App, ClipboardItem, Global};

/// Text that arrives now or later, or `None` when there is none.
pub type ClipboardText = Pin<Box<dyn Future<Output = Option<String>>>>;

/// A clipboard kept by the program that hosts the interface.
pub trait ClipboardHost {
    /// Whether there is text to paste.
    fn has_text(&self) -> bool;
    /// Asks for the text once the result is first polled.
    fn read_text(&self) -> ClipboardText;
    /// Replaces the clipboard. No entity is being updated during the call.
    fn write_text(&self, text: &str, cx: &mut App);
}

struct Host(Rc<dyn ClipboardHost>);

impl Global for Host {}

/// Uses the host's clipboard instead of GPUI's.
pub fn set_clipboard_host(host: Rc<dyn ClipboardHost>, cx: &mut App) {
    cx.set_global(Host(host));
}

pub(crate) fn host(cx: &App) -> Option<Rc<dyn ClipboardHost>> {
    cx.try_global::<Host>().map(|host| Rc::clone(&host.0))
}

pub(crate) fn has_text(cx: &App) -> bool {
    host(cx).map_or_else(
        || {
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .is_some_and(|text| !text.is_empty())
        },
        |host| host.has_text(),
    )
}

pub(crate) fn write_text(text: String, cx: &mut App) {
    if let Some(host) = host(cx) {
        cx.defer(move |cx| host.write_text(&text, cx));
    } else {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }
}
