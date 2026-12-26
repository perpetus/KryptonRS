//! Manually run the embed DLL against a native Windows message pump.

#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "the manual spike reports its observations in the console"
)]

#[cfg(not(all(windows, target_pointer_width = "64")))]
fn main() {}

#[cfg(all(windows, target_pointer_width = "64"))]
#[path = "host/page.rs"]
mod page;

#[cfg(all(windows, target_pointer_width = "64"))]
#[path = "host/win.rs"]
mod win;

#[cfg(all(windows, target_pointer_width = "64"))]
fn main() -> std::process::ExitCode {
    match win::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("embed host: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
