//! How [`surface_proc`] gets in front of a chrome window's own procedure.
//!
//! The common controls' subclassing finds its chain through a window property,
//! a system call or more for every message. Chrome windows get hundreds of
//! messages a second, and all of them share the toolkit's window class, so for
//! those the procedure is simply replaced. A window something else has already
//! subclassed, such as a tool window, joins that chain instead.
#![expect(unsafe_code, reason = "Win32 input integration on the host UI thread")]

use std::{cell::Cell, io, mem, ptr};

use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            CallWindowProcW, GCLP_WNDPROC, GWLP_WNDPROC, GetClassLongPtrW, GetWindowLongPtrW,
            SetWindowLongPtrW, WNDPROC,
        },
    },
};

use super::surface::surface_proc;

const SURFACE_SUBCLASS: usize = 2;

thread_local! {
    /// The procedure of the toolkit's window class, once a window used it.
    static TOOLKIT_PROC: Cell<WNDPROC> = const { Cell::new(None) };
}

pub(super) fn install(hwnd: HWND) -> io::Result<()> {
    if replace(hwnd) {
        return Ok(());
    }
    // SAFETY: GPUI just created this surface on the calling UI thread.
    if unsafe { SetWindowSubclass(hwnd, Some(subclass_proc), SURFACE_SUBCLASS, 0) }.as_bool() {
        Ok(())
    } else {
        Err(io::Error::other("could not subclass the chrome surface"))
    }
}

/// Takes [`surface_proc`] out again. If something else replaced the procedure
/// since, ours stays beneath it and passes on every message.
pub(super) fn remove(hwnd: HWND) {
    if current(hwnd) == address(Some(replaced_proc)) {
        let toolkit = address(TOOLKIT_PROC.get());
        // SAFETY: Puts the window's own procedure back, on its thread.
        let _ours = unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, toolkit) };
        return;
    }
    // SAFETY: Does nothing for a window outside that chain.
    let _removed = unsafe { RemoveWindowSubclass(hwnd, Some(subclass_proc), SURFACE_SUBCLASS) };
}

/// Whether the window still had the toolkit's procedure, which now follows ours.
fn replace(hwnd: HWND) -> bool {
    // SAFETY: Reads the class of a live window of this thread.
    let class = unsafe { GetClassLongPtrW(hwnd, GCLP_WNDPROC) }.cast_signed();
    if class == 0 || current(hwnd) != class {
        return false;
    }
    match address(TOOLKIT_PROC.get()) {
        0 => {
            let pointer = ptr::with_exposed_provenance::<()>(class.cast_unsigned());
            // SAFETY: The class holds the address of its window procedure.
            let proc = unsafe { mem::transmute::<*const (), WNDPROC>(pointer) };
            TOOLKIT_PROC.set(proc);
        }
        known if known != class => return false,
        _ => {}
    }
    let ours = address(Some(replaced_proc));
    // SAFETY: Ours calls the class procedure for every message it doesn't answer.
    (unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, ours) }) == class
}

fn current(hwnd: HWND) -> isize {
    // SAFETY: Reads the procedure of a window of this thread.
    unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) }
}

fn address(proc: WNDPROC) -> isize {
    proc.map_or(0, |proc| {
        (proc as *const ()).expose_provenance().cast_signed()
    })
}

unsafe extern "system" fn replaced_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    surface_proc(hwnd, message, wparam, lparam, || {
        // SAFETY: Hands the message to the procedure ours stands in front of.
        unsafe { CallWindowProcW(TOOLKIT_PROC.get(), hwnd, message, wparam, lparam) }
    })
}

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    surface_proc(hwnd, message, wparam, lparam, || {
        // SAFETY: Hands the message to the next procedure in the chain.
        unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
    })
}
