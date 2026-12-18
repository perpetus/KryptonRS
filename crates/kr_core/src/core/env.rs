use std::env;
use std::ffi::OsStr;

/// Reads a developer switch at the app edge. Shared behavior never depends on the environment.
#[must_use]
pub fn env_flag(name: &str) -> bool {
    env::var_os(name).is_some_and(|value| !value.is_empty() && value != OsStr::new("0"))
}
