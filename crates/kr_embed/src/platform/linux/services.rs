//! What the browser and the module do for each other once per process.
//!
//! A Wayland client should have one data device. A compositor may tell only one
//! about the clipboard and about drags, and the pages need the browser's. So the
//! module copies and pastes through the browser, and the browser follows a drag
//! over the module's surfaces.
#![expect(
    unsafe_code,
    reason = "C ABI export, borrowed callbacks and size-prefixed records"
)]

use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    future,
    mem::size_of,
    ptr::NonNull,
    rc::Rc,
    task::{Poll, Waker},
};

use gpui::App;
use kr_abi_types::{
    KrLinuxHost, KrLinuxModule, KrLinuxTextFn, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT,
    KrResult_KR_ERR_PLATFORM, KrResult_KR_OK, KrStr,
};
use kr_core::model::url_drop::is_dropped_web_url;
use kr_ui::clipboard::{ClipboardHost, ClipboardText};

use crate::{
    abi_input::{Record, field, text},
    reentrancy,
    shell::{guard, with_shell},
};

use super::{input, runtime};

/// The longest link that is offered, as on Windows.
const MAX_LINK_LENGTH: usize = 2048;

#[derive(Clone, Copy)]
struct Browser {
    context: *mut c_void,
    clipboard_revision: unsafe extern "C" fn(*mut c_void) -> u64,
    read_clipboard: unsafe extern "C" fn(*mut c_void, KrLinuxTextFn, *mut c_void),
    write_clipboard: unsafe extern "C" fn(*mut c_void, KrStr),
}

thread_local! {
    static BROWSER: Cell<Option<Browser>> = const { Cell::new(None) };
    static REDUCED_MOTION: Cell<bool> = const { Cell::new(false) };
    /// The clipboard that was last searched for a link.
    static SEARCHED: Cell<u64> = const { Cell::new(0) };
    /// The link that was last offered. The compositor hands the same clipboard
    /// over again whenever the window becomes active.
    static OFFERED: RefCell<String> = const { RefCell::new(String::new()) };
}

#[unsafe(no_mangle)]
unsafe extern "C" fn kr_ui_connect_linux(
    host: *const KrLinuxHost,
    module: *mut KrLinuxModule,
) -> KrResult {
    guard(KrResult_KR_ERR_PLATFORM, || {
        // SAFETY: The browser lends both records for the length of the call.
        if unsafe { connect(host, module) }.is_some() {
            KrResult_KR_OK
        } else {
            KrResult_KR_ERR_INVALID_ARGUMENT
        }
    })
}

unsafe fn connect(host: *const KrLinuxHost, module: *mut KrLinuxModule) -> Option<()> {
    // SAFETY: The caller supplies the size prefix and the bytes that it covers.
    let record = unsafe { Record::new(host) }?;
    let browser = Browser {
        context: field!(record, KrLinuxHost, self_)?,
        clipboard_revision: field!(record, KrLinuxHost, clipboard_revision)??,
        read_clipboard: field!(record, KrLinuxHost, read_clipboard_text)??,
        write_clipboard: field!(record, KrLinuxHost, write_clipboard_text)??,
    };
    if module.is_null() {
        return None;
    }
    // SAFETY: The caller initialized the size prefix of the writable record.
    let size = unsafe { module.cast::<usize>().read_unaligned() }.min(size_of::<KrLinuxModule>());
    if size < size_of::<usize>() {
        return None;
    }
    let table = KrLinuxModule {
        struct_size: size,
        window_key: Some(window_key),
        surface_origin: Some(surface_origin),
        set_reduced_motion: Some(set_reduced_motion),
    };
    // SAFETY: Both records are readable or writable for `size` bytes and separate.
    unsafe {
        std::ptr::copy_nonoverlapping(
            std::ptr::from_ref(&table).cast::<u8>(),
            module.cast::<u8>(),
            size,
        );
    }
    BROWSER.set(Some(browser));
    Some(())
}

extern "C" fn window_key(shell: *mut c_void, key: u32, flags: u32, pressed: bool) -> bool {
    with_shell(shell, false, |shell| {
        input::window_key(shell.input_state(), key, flags, pressed)
    })
}

unsafe extern "C" fn surface_origin(
    shell: *mut c_void,
    surface: *mut c_void,
    x: *mut f32,
    y: *mut f32,
) -> bool {
    let origin = with_shell(shell, None, |shell| {
        let toplevel = runtime::roles(shell.input_state().frame())?.key();
        let (owner, origin) = runtime::native_host()?.surface_origin(NonNull::new(surface)?)?;
        (owner == toplevel).then_some((f32::from(origin.x), f32::from(origin.y)))
    });
    let (Some((left, top)), Some(x), Some(y)) = (origin, NonNull::new(x), NonNull::new(y)) else {
        return false;
    };
    // SAFETY: The browser supplies two writable floats.
    unsafe { x.write(left) };
    // SAFETY: As above.
    unsafe { y.write(top) };
    true
}

extern "C" fn set_reduced_motion(reduced: bool) {
    guard((), || {
        if REDUCED_MOTION.replace(reduced) != reduced {
            runtime::later(move |cx| cx.set_reduce_motion(reduced));
        }
    });
}

/// Whether the browser does what a data device of the module's would.
pub(super) fn has_browser() -> bool {
    BROWSER.get().is_some()
}

/// Applies what the browser said before the application started.
pub(super) fn start(cx: &mut App) {
    cx.set_reduce_motion(REDUCED_MOTION.get());
    if has_browser() {
        kr_ui::clipboard::set_clipboard_host(Rc::new(BrowserClipboard), cx);
    }
}

struct BrowserClipboard;

impl ClipboardHost for BrowserClipboard {
    fn has_text(&self) -> bool {
        clipboard_revision() != 0
    }

    fn read_text(&self) -> ClipboardText {
        read_clipboard()
    }

    fn write_text(&self, text: &str, cx: &mut App) {
        let Some(browser) = BROWSER.get() else {
            return;
        };
        let text = KrStr {
            data: text.as_ptr().cast(),
            size: text.len(),
        };
        reentrancy::host_call(cx, || {
            // SAFETY: The browser copies the text, and its callbacks outlive the module's use.
            unsafe { (browser.write_clipboard)(browser.context, text) };
        });
    }
}

/// Changes with the clipboard. Zero while it has no text.
fn clipboard_revision() -> u64 {
    BROWSER.get().map_or(0, |browser| {
        reentrancy::host_call_without_app(|| {
            // SAFETY: The browser's callbacks outlive the module's use of them.
            unsafe { (browser.clipboard_revision)(browser.context) }
        })
    })
}

/// What the browser said about the clipboard's text.
#[derive(Default)]
enum Answer {
    #[default]
    Unasked,
    Pending(Waker),
    Given(Option<String>),
}

/// The clipboard's text. The browser answers during the call when the text is its
/// own, and otherwise once the program that has it did.
fn read_clipboard() -> ClipboardText {
    let answer = Rc::new(RefCell::new(Answer::default()));
    Box::pin(future::poll_fn(move |cx| {
        let waker = cx.waker().clone();
        if matches!(*answer.borrow(), Answer::Unasked) {
            let Some(browser) = BROWSER.get() else {
                return Poll::Ready(None);
            };
            answer.replace(Answer::Pending(waker));
            let context = Rc::into_raw(Rc::clone(&answer)).cast_mut().cast();
            reentrancy::host_call_without_app(|| {
                // SAFETY: `receive_text` takes the reference back, once.
                unsafe { (browser.read_clipboard)(browser.context, Some(receive_text), context) };
            });
        } else if let Answer::Pending(known) = &mut *answer.borrow_mut() {
            *known = waker;
        }
        match &mut *answer.borrow_mut() {
            Answer::Given(text) => Poll::Ready(text.take()),
            Answer::Unasked | Answer::Pending(_) => Poll::Pending,
        }
    }))
}

unsafe extern "C" fn receive_text(context: *mut c_void, value: KrStr) {
    guard((), || {
        // SAFETY: The browser passes on what `read_clipboard` gave it, once.
        let answer = unsafe { Rc::from_raw(context.cast::<RefCell<Answer>>()) };
        // SAFETY: The browser lends the text for the length of the call.
        let text = unsafe { text(value) }.filter(|text| !text.is_empty());
        let before = answer.replace(Answer::Given(text.map(str::to_owned)));
        if let Answer::Pending(waker) = before {
            waker.wake();
        }
    });
}

/// Looks for a web link in a clipboard that wasn't searched before.
pub(crate) fn find_clipboard_link() -> Option<ClipboardText> {
    let revision = clipboard_revision();
    if revision == 0 || SEARCHED.replace(revision) == revision {
        return None;
    }
    let text = read_clipboard();
    Some(Box::pin(async move {
        let text = text.await?;
        let link = text.trim();
        if link.len() > MAX_LINK_LENGTH || !is_dropped_web_url(link) || !names_host(link) {
            return None;
        }
        OFFERED
            .with_borrow_mut(|offered| {
                (offered != link).then(|| {
                    link.clone_into(offered);
                })
            })
            .map(|()| link.to_owned())
    }))
}

fn names_host(link: &str) -> bool {
    link.split_once("://")
        .is_some_and(|(_, rest)| !rest.is_empty() && !rest.starts_with(['/', '?', '#', ':']))
}
