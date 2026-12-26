//! The byte-sized tables and payloads shared with the browser's Windows UI host.
//!
//! Windows lays these C types out alike on x64 and ARM64, so one set serves both.

#![cfg(all(windows, target_pointer_width = "64"))]

mod generated;

pub use generated::*;
