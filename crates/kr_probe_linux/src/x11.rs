//! A host with a separate X11 connection and a page behind the hosted chrome.

#![expect(
    unsafe_code,
    reason = "the probe registers callbacks on its own GLib loop"
)]

use std::{cell::RefCell, ffi::c_void, io, num::NonZeroIsize, ptr, rc::Rc};

use gpui::{QuitMode, Result};
use gpui_platform::AttachedHost;
use x11rb::{
    COPY_DEPTH_FROM_PARENT, CURRENT_TIME,
    connection::Connection as _,
    protocol::xproto::{ConnectionExt as _, CreateWindowAux, EventMask, InputFocus, WindowClass},
};

use crate::{
    chrome::{self, INITIAL_HEIGHT, INITIAL_WIDTH},
    glib::*,
};

pub fn run() -> Result<()> {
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
            INITIAL_WIDTH as u16,
            INITIAL_HEIGHT as u16,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new()
                .background_pixel(0x286267)
                .event_mask(EventMask::KEY_PRESS),
        )?
        .check()?;
    connection.map_window(parent)?.check()?;
    connection
        .set_input_focus(InputFocus::PARENT, parent, CURRENT_TIME)?
        .check()?;

    let result = Rc::new(RefCell::new(None));
    let app = gpui_platform::application_attached(AttachedHost::X11)?
        .with_quit_mode(QuitMode::Explicit)
        .run_embedded({
            let result = result.clone();
            move |cx| {
                kr_ui::init(kr_ui::Appearance::Dark, cx);
                *result.borrow_mut() = Some(chrome::mount(
                    cx,
                    NonZeroIsize::new(parent as isize).expect("generated a nonzero XID"),
                    (INITIAL_WIDTH, INITIAL_HEIGHT),
                    None,
                ));
            }
        });
    let windows = result
        .borrow_mut()
        .take()
        .ok_or_else(|| io::Error::other("GPUI did not mount X11 windows"))??;
    let main_loop = unsafe { g_main_loop_new(ptr::null_mut(), 0) };
    let seconds = std::env::var("KR_PROBE_SECONDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(10);
    let timer = unsafe { g_timeout_add_seconds(seconds, quit, main_loop) };
    unsafe {
        g_main_loop_run(main_loop);
        g_source_remove(timer);
        g_main_loop_unref(main_loop);
    }
    let children = connection.query_tree(parent)?.reply()?.children;
    let focus = connection.get_input_focus()?.reply()?.focus;
    log::info!("X11 parent {parent:#x}, children {children:x?}, focus {focus:#x}");
    app.try_update(|cx| windows.close(cx))
        .ok_or_else(|| io::Error::other("GPUI app is borrowed during shutdown"))?;
    drop(app);
    connection.destroy_window(parent)?.check()?;
    Ok(())
}

unsafe extern "C" fn quit(main_loop: *mut c_void) -> i32 {
    unsafe { g_main_loop_quit(main_loop) };
    1
}
