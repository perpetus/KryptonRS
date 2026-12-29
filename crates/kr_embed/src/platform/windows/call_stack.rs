//! The calling thread's stack as module offsets, which need no symbols to read.

#![expect(
    unsafe_code,
    reason = "walks the current stack and names the modules it passes through"
)]

use std::{ffi::c_void, path::Path, ptr::null_mut};

use windows::{
    Win32::{
        Foundation::HMODULE,
        System::{
            Diagnostics::Debug::RtlCaptureStackBackTrace,
            LibraryLoader::{
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
                GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW,
                GetModuleHandleExW,
            },
        },
    },
    core::PCWSTR,
};

const MAX_FRAMES: usize = 48;
const MAX_MODULE_PATH: usize = 1024;

/// One `module+0xoffset` for each frame, innermost first, without the first `skip`.
pub(crate) fn call_stack(skip: u32) -> Vec<String> {
    let mut frames = [null_mut::<c_void>(); MAX_FRAMES];
    // SAFETY: The system writes at most one address into each element.
    let count = unsafe { RtlCaptureStackBackTrace(skip, &mut frames, None) };
    frames
        .iter()
        .take(usize::from(count))
        .map(|frame| describe(frame.addr()))
        .collect()
}

fn describe(address: usize) -> String {
    let mut module = HMODULE::default();
    let flags =
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    let inside = PCWSTR(std::ptr::without_provenance(address));
    // SAFETY: These flags take any address as a value and don't read through it.
    let found = unsafe { GetModuleHandleExW(flags, inside, &raw mut module) };
    if found.is_err() {
        return "unknown".to_owned();
    }
    let mut path = [0; MAX_MODULE_PATH];
    // SAFETY: The module belongs to a frame that is still on this stack.
    let length = unsafe { GetModuleFileNameW(Some(module), &mut path) };
    let length = usize::try_from(length).unwrap_or(0);
    let path = String::from_utf16_lossy(path.get(..length).unwrap_or(&[]));
    let name = Path::new(&path)
        .file_name()
        .map_or_else(|| "unknown".into(), |name| name.to_string_lossy());
    format!("{name}+{:#x}", address.saturating_sub(module.0.addr()))
}
