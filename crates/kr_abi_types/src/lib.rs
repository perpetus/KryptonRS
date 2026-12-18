//! The byte-sized tables and payloads shared with the browser's Windows UI host.

#![cfg(all(windows, target_arch = "x86_64"))]

mod generated;

pub use generated::*;
