//! The memory allocator of this library.
//!
//! Drawing makes and drops many small lists on every frame, which the system's
//! shared heap is slow at. This one serves only this library's own code: the
//! browser keeps its allocator, and memory never crosses between the two.

use mimalloc::MiMalloc;

#[global_allocator]
static ALLOCATOR: MiMalloc = MiMalloc;
