//! What the first shell sets up for the whole process. The compositor blurs no
//! popup, so there is no backdrop to prepare.
#![expect(unsafe_code, reason = "asks the loader where this module lies")]

use std::{
    ffi::{CStr, OsStr, c_char, c_int, c_void},
    os::unix::ffi::OsStrExt as _,
    path::{Path, PathBuf},
    ptr,
    sync::Arc,
};

use gpui::App;
use kr_core::model::appearance::MenuMaterialKind;

use super::library_calendar::LinuxLibraryCalendar;

/// Finds the bundled fonts beside this module, and the local calendar.
pub(crate) fn install(_dark: bool, cx: &mut App) {
    if cx.try_global::<kr_ui::BundledFontLoader>().is_some() {
        return;
    }
    kr_ui::BundledFontLoader::init(module_directory().into_iter().collect(), cx);
    kr_shell::init_library_calendar(Arc::new(LinuxLibraryCalendar), cx);
}

/// There is no backdrop renderer to warm up.
pub(crate) fn warm_up(_material: MenuMaterialKind, _cx: &mut App) {}

/// The C library's `Dl_info`.
#[repr(C)]
struct ModuleInfo {
    file_name: *const c_char,
    base: *mut c_void,
    symbol_name: *const c_char,
    symbol: *mut c_void,
}

unsafe extern "C" {
    fn dladdr(address: *const c_void, info: *mut ModuleInfo) -> c_int;
}

/// The folder of the shared library that holds this function.
fn module_directory() -> Option<PathBuf> {
    static ANCHOR: u8 = 0;
    let mut info = ModuleInfo {
        file_name: ptr::null(),
        base: ptr::null_mut(),
        symbol_name: ptr::null(),
        symbol: ptr::null_mut(),
    };
    // SAFETY: The address lies in this loaded module, and the record is writable.
    let found = unsafe { dladdr((&raw const ANCHOR).cast(), &raw mut info) };
    if found == 0 || info.file_name.is_null() {
        log::warn!("fonts: the loader doesn't know this module's file");
        return None;
    }
    // SAFETY: The loader owns this string for as long as the module is loaded.
    let name = unsafe { CStr::from_ptr(info.file_name) };
    let file = Path::new(OsStr::from_bytes(name.to_bytes()));
    // A relative name is one the browser loaded from its working directory.
    let file = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    file.parent().map(Path::to_path_buf)
}
