//! Address field effects, command-bar state dispatch, and loading progress
//! presentation (`chrome_header.cpp`, `address_progress.cpp`, `shell.cpp:282-394`).

pub(crate) mod effects;
pub(crate) mod progress;
mod progress_glow;
pub(crate) mod progress_native;
pub(crate) mod text_shine;
mod text_shine_raster;
