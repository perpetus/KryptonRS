//! Krypton's browser UI behaviour: state, rules and ordering.
//!
//! Nothing here depends on a UI toolkit or a platform crate, so every view
//! layer shares it.

pub mod core;
pub mod layout;
pub mod metrics;
pub mod model;
pub mod presentation;
pub mod state;

pub use core::ids::TabId;
