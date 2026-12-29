//! The calling thread's stack as module offsets, which need no symbols to read.

#![expect(
    unsafe_code,
    reason = "walks the current stack and names the modules it passes through"
)]

use std::{
    ffi::{CStr, OsStr, c_char, c_int, c_void},
    os::unix::ffi::OsStrExt,
    path::Path,
    ptr::{null, null_mut},
};

const MAX_FRAMES: usize = 48;

/// `_URC_NO_REASON` and `_URC_NORMAL_STOP`.
const CONTINUE: c_int = 0;
const STOP: c_int = 4;

/// `Dl_info`.
#[repr(C)]
struct ModuleInfo {
    path: *const c_char,
    base: *mut c_void,
    symbol: *const c_char,
    symbol_address: *mut c_void,
}

type Visit = extern "C" fn(context: *mut c_void, state: *mut c_void) -> c_int;

// The standard library already links the unwinder and the C library.
unsafe extern "C" {
    fn _Unwind_Backtrace(visit: Visit, state: *mut c_void) -> c_int;
    fn _Unwind_GetIP(context: *mut c_void) -> usize;
    fn dladdr(address: *const c_void, info: *mut ModuleInfo) -> c_int;
}

struct Walk {
    skip: u32,
    frames: Vec<usize>,
}

extern "C" fn visit(context: *mut c_void, state: *mut c_void) -> c_int {
    // SAFETY: `call_stack` passes its own live `Walk`, used only by this call.
    let walk = unsafe { &mut *state.cast::<Walk>() };
    if walk.frames.len() == MAX_FRAMES {
        return STOP;
    }
    if walk.skip > 0 {
        walk.skip -= 1;
    } else {
        // SAFETY: The unwinder supplies a live context for the duration of the visit.
        walk.frames.push(unsafe { _Unwind_GetIP(context) });
    }
    CONTINUE
}

/// One `module+0xoffset` for each frame, innermost first, without the first `skip`.
pub(crate) fn call_stack(skip: u32) -> Vec<String> {
    let mut walk = Walk {
        skip,
        frames: Vec::with_capacity(MAX_FRAMES),
    };
    // SAFETY: The visitor gets this live state and doesn't keep it.
    unsafe { _Unwind_Backtrace(visit, (&raw mut walk).cast()) };
    walk.frames.into_iter().map(describe).collect()
}

fn describe(address: usize) -> String {
    let mut info = ModuleInfo {
        path: null(),
        base: null_mut(),
        symbol: null(),
        symbol_address: null_mut(),
    };
    // SAFETY: The loader takes any address as a value and fills in the record.
    let found = unsafe { dladdr(std::ptr::without_provenance(address), &raw mut info) };
    if found == 0 || info.path.is_null() {
        return "unknown".to_owned();
    }
    // SAFETY: The loader owns this terminated path while the module stays loaded, which a
    // frame on this stack guarantees.
    let path = unsafe { CStr::from_ptr(info.path) };
    let name = Path::new(OsStr::from_bytes(path.to_bytes()))
        .file_name()
        .map_or_else(|| "unknown".into(), |name| name.to_string_lossy());
    format!("{name}+{:#x}", address.saturating_sub(info.base.addr()))
}
