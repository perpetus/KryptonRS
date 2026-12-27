#[cfg(target_os = "linux")]
mod abi_host;
#[cfg(target_os = "linux")]
mod glib;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(target_os = "linux")]
mod x11;

#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    env_logger::init();
    if std::env::args().nth(1).as_deref() == Some("--x11") {
        x11::run()
    } else {
        wayland::run()
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {}
