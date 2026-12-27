//! Sized C tables and payloads shared with the browser's UI host.
//!
//! The generated layout serves 64-bit Windows, Linux, and macOS. The supported
//! Linux and macOS targets agree on all sizes, alignments and offsets. Their C
//! enum signedness varies, with identical 32-bit ABI representation for the
//! declared values.

#![cfg(all(
    any(windows, target_os = "linux", target_os = "macos"),
    target_pointer_width = "64"
))]

mod generated;

pub use generated::*;
