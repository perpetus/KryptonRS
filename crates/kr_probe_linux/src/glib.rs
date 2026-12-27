#![expect(
    unsafe_code,
    reason = "the probe owns and drives a native GLib main loop"
)]

use std::ffi::{c_int, c_uint, c_void};

pub type MainLoop = *mut c_void;
pub type SourceFn = unsafe extern "C" fn(c_int, c_uint, *mut c_void) -> c_int;

#[link(name = "glib-2.0")]
unsafe extern "C" {
    pub fn g_main_loop_new(context: *mut c_void, running: c_int) -> MainLoop;
    pub fn g_main_loop_run(main_loop: MainLoop);
    pub fn g_main_loop_quit(main_loop: MainLoop);
    pub fn g_main_loop_unref(main_loop: MainLoop);
    pub fn g_unix_fd_add(
        condition_fd: c_int,
        condition: c_uint,
        callback: SourceFn,
        data: *mut c_void,
    ) -> c_uint;
    pub fn g_source_remove(tag: c_uint) -> c_int;
    pub fn g_unix_signal_add(
        signal: c_int,
        callback: unsafe extern "C" fn(*mut c_void) -> c_int,
        data: *mut c_void,
    ) -> c_uint;
    pub fn g_timeout_add_seconds(
        interval: c_uint,
        callback: unsafe extern "C" fn(*mut c_void) -> c_int,
        data: *mut c_void,
    ) -> c_uint;
}
