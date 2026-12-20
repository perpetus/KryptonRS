//! A single nonblocking read of a newly published clipboard link.

use std::{cell::Cell, slice};

use windows::{
    Foundation::Uri,
    Win32::{
        Foundation::HGLOBAL,
        System::{
            DataExchange::{
                CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
            },
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
            Ole::CF_UNICODETEXT,
        },
    },
    core::HSTRING,
};

const MAX_LINK_UNITS: usize = 2048;

thread_local! {
    static LAST_CLIPBOARD: Cell<u32> = const { Cell::new(0) };
}

struct OpenClipboardGuard;

impl Drop for OpenClipboardGuard {
    fn drop(&mut self) {
        // SAFETY: This guard is created only after this thread opens the clipboard.
        let _closed = unsafe { CloseClipboard() };
    }
}

struct LockedText(HGLOBAL);

impl Drop for LockedText {
    fn drop(&mut self) {
        // SAFETY: This guard owns one lock on the clipboard's memory handle.
        let _unlocked = unsafe { GlobalUnlock(self.0) };
    }
}

/// Returns the current HTTP(S) link at most once per clipboard publication.
#[must_use]
pub fn new_clipboard_link() -> Option<String> {
    // SAFETY: This query has no arguments and reads a scalar sequence number.
    let sequence = unsafe { GetClipboardSequenceNumber() };
    if sequence == 0 || LAST_CLIPBOARD.with(|last| last.replace(sequence) == sequence) {
        return None;
    }
    // SAFETY: A null owner is valid when opening the clipboard for reading.
    unsafe { OpenClipboard(None) }.ok()?;
    let _clipboard = OpenClipboardGuard;
    // SAFETY: Clipboard is open on this thread and the format owns a global UTF-16 block.
    let memory = HGLOBAL(
        unsafe { GetClipboardData(u32::from(CF_UNICODETEXT.0)) }
            .ok()?
            .0,
    );
    // SAFETY: The memory handle comes from GetClipboardData and the clipboard is still open.
    let units = unsafe { GlobalSize(memory) } / size_of::<u16>();
    let units = units.min(MAX_LINK_UNITS + 1);
    // SAFETY: The handle is live and locked until the guard goes out of scope.
    let ptr = unsafe { GlobalLock(memory) }.cast::<u16>();
    if ptr.is_null() {
        return None;
    }
    let _lock = LockedText(memory);
    // SAFETY: GlobalSize provides the allocation size and GlobalLock holds the allocation.
    let buffer = unsafe { slice::from_raw_parts(ptr, units) };
    let end = buffer.iter().position(|unit| *unit == 0)?;
    let text = String::from_utf16(buffer.get(..end)?).ok()?;
    let text = text.trim();
    if !kr_core::model::url_drop::is_dropped_web_url(text) {
        return None;
    }
    let uri = Uri::CreateUri(&HSTRING::from(text)).ok()?;
    if uri.Host().ok()?.is_empty() {
        return None;
    }
    Some(text.to_owned())
}
