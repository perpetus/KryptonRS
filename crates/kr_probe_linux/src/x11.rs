//! Checks that X11 attachment is rejected through the Linux ABI.

use std::{mem::size_of, ptr};

use kr_abi_types::{
    KrLinuxWindow, KrLinuxWindowKind_KR_LINUX_WINDOW_X11, KrRect, KrResult_KR_ERR_UNSUPPORTED,
};
use x11rb::{
    COPY_DEPTH_FROM_PARENT,
    connection::Connection as _,
    protocol::xproto::{ConnectionExt as _, CreateWindowAux, WindowClass},
};

use crate::abi_host::{AbiError, Module};

pub fn run() -> anyhow::Result<()> {
    let (connection, screen) = x11rb::connect(None)?;
    let screen = &connection.setup().roots[screen];
    let parent = connection.generate_id()?;
    connection
        .create_window(
            COPY_DEPTH_FROM_PARENT,
            parent,
            screen.root,
            40,
            40,
            832,
            560,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new().background_pixel(0x286267),
        )?
        .check()?;
    connection.map_window(parent)?.check()?;
    let result = Module::open(&KrLinuxWindow {
        struct_size: size_of::<KrLinuxWindow>(),
        kind: KrLinuxWindowKind_KR_LINUX_WINDOW_X11 as u32,
        flags: 0,
        generation: 1,
        x11_window: parent,
        wayland_display: ptr::null_mut(),
        wayland_surface: ptr::null_mut(),
        wayland_xdg_surface: ptr::null_mut(),
        wayland_xdg_toplevel: ptr::null_mut(),
        wayland_window_geometry: KrRect {
            x: 0.,
            y: 0.,
            width: 0.,
            height: 0.,
        },
        wayland_units_per_dip: 0.,
        wayland_topmost_sibling: ptr::null_mut(),
    });
    match result {
        Err(error)
            if error
                .downcast_ref::<AbiError>()
                .is_some_and(|error| error.0 == KrResult_KR_ERR_UNSUPPORTED) =>
        {
            log::info!("X11 parent {parent:#x} returned KR_ERR_UNSUPPORTED");
        }
        Err(error) => return Err(error),
        Ok(_) => anyhow::bail!("X11 unexpectedly created a shell"),
    }
    connection.destroy_window(parent)?.check()?;
    Ok(())
}
