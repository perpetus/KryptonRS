//! C ABI entry points and publication of the versioned shell table.

#![expect(
    unsafe_code,
    reason = "C ABI exports and sized input and output prefixes"
)]
#![allow(
    clippy::print_stderr,
    reason = "reports terminal errors to the host console"
)]

use crate::{
    abi_input::{Record, field},
    address_abi,
    browser_abi::BrowserCallbacks,
    browser_tools_abi,
    host_channel::ChannelRegistration,
    input::HostFocus,
    logging, menu_abi, navigation_abi, notification_abi,
    platform::{self, input, runtime},
    reentrancy,
    registry::ShellId,
    settings_abi,
    shell::{SHELLS, Shell, guard, shell_for, with_shell},
    tab_abi, url_drop_target, window_abi, workspace_abi,
};
use kr_abi_types::{
    KR_CREATE_HOSTED_SHELL, KR_UI_ABI_VERSION, KrCreateParams, KrResult,
    KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_ERR_PLATFORM, KrResult_KR_ERR_UNSUPPORTED,
    KrResult_KR_ERR_VERSION, KrResult_KR_OK, KrShellUI,
};
use kr_core::model::window::Theme;
use kr_shell::ShellSession;
use log::Level;
use std::{
    ffi::{c_char, c_void},
    mem::{offset_of, size_of},
    rc::Rc,
    time::Instant,
};

#[unsafe(no_mangle)]
extern "C" fn kr_ui_is_supported(abi_version: u32) -> bool {
    guard(false, || {
        let supported =
            platform::AVAILABLE && abi_version == KR_UI_ABI_VERSION && !runtime::is_terminated();
        if supported {
            runtime::warm_up_graphics();
        }
        supported
    })
}

#[unsafe(no_mangle)]
extern "C" fn kr_ui_platform_name() -> *const c_char {
    guard(platform::NAME.as_ptr(), || platform::NAME.as_ptr())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn kr_ui_create(params: *const KrCreateParams, out: *mut KrShellUI) -> KrResult {
    guard(KrResult_KR_ERR_PLATFORM, || {
        // SAFETY: The caller supplies call-scoped input and writable output prefixes.
        unsafe { create(params, out) }
    })
}

struct Reservation(ShellId);

impl Drop for Reservation {
    fn drop(&mut self) {
        SHELLS.with_borrow_mut(|shells| shells.cancel(self.0));
    }
}

unsafe fn create(params: *const KrCreateParams, out: *mut KrShellUI) -> KrResult {
    if !platform::AVAILABLE {
        return KrResult_KR_ERR_UNSUPPORTED;
    }
    let created_at = Instant::now();
    if out.is_null() {
        return KrResult_KR_ERR_INVALID_ARGUMENT;
    }
    // SAFETY: The caller supplies the size prefix for the input and the output.
    let Some(params) = (unsafe { Record::new(params) }) else {
        return KrResult_KR_ERR_INVALID_ARGUMENT;
    };
    // SAFETY: The caller initialized the size prefix of the writable output.
    let out_size = unsafe { out.cast::<usize>().read_unaligned() };
    let minimum = offset_of!(KrShellUI, set_ui_text);
    if out_size != 0 && out_size < minimum {
        return KrResult_KR_ERR_INVALID_ARGUMENT;
    }
    let (Some(version), Some(parent), Some(browser)) = (
        field!(params, KrCreateParams, abi_version),
        field!(params, KrCreateParams, parent_window),
        field!(params, KrCreateParams, browser),
    ) else {
        return KrResult_KR_ERR_INVALID_ARGUMENT;
    };
    // SAFETY: The browser table provided by the caller starts with its size.
    let Some(host) =
        (unsafe { Record::new(browser) }).and_then(|record| BrowserCallbacks::read(&record))
    else {
        return KrResult_KR_ERR_INVALID_ARGUMENT;
    };
    if version != KR_UI_ABI_VERSION {
        return KrResult_KR_ERR_VERSION;
    }
    if runtime::is_terminated() {
        return KrResult_KR_ERR_UNSUPPORTED;
    }
    #[cfg(not(target_os = "linux"))]
    let parent = match platform::parent_window(parent) {
        Ok(parent) => parent,
        Err(error) => return error,
    };
    let secondary =
        field!(params, KrCreateParams, flags).unwrap_or_default() & KR_CREATE_HOSTED_SHELL != 0;
    let theme = if let Some(initial) =
        field!(params, KrCreateParams, initial_theme).filter(|ptr| !ptr.is_null())
    {
        // SAFETY: The browser supplies its initial theme for the duration of create.
        let Some(initial) = (unsafe { window_abi::read_theme(initial) }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        initial
    } else {
        Theme::default()
    };
    let Some(id) = SHELLS.with_borrow_mut(|shells| shells.reserve()) else {
        return KrResult_KR_ERR_PLATFORM;
    };
    let _reservation = Reservation(id);
    #[cfg(target_os = "linux")]
    let parent = {
        use kr_abi_types::KR_CREATE_LINUX_WINDOW;

        if field!(params, KrCreateParams, flags).unwrap_or_default() & KR_CREATE_LINUX_WINDOW == 0
            || out_size
                < offset_of!(KrShellUI, linux_keyboard_taken)
                    + size_of::<Option<unsafe extern "C" fn(*mut c_void, u64)>>()
        {
            return KrResult_KR_ERR_UNSUPPORTED;
        }
        // SAFETY: Opt-in supplies the sized Linux parent descriptor for this call.
        let parent = match unsafe { platform::linux_abi::read(parent.cast()) } {
            Ok(parent) => parent,
            Err(error) => return error,
        };
        // SAFETY: Browser table and context belong to this shell.
        let Some(host) = (unsafe { platform::linux_abi::Host::read(browser) }) else {
            return KrResult_KR_ERR_UNSUPPORTED;
        };
        match runtime::make_frame(id, parent, host) {
            Ok(frame) => frame,
            Err(error) => {
                logging::write(
                    Level::Error,
                    &format!("embed: attaching the Wayland host failed: {error:#}"),
                );
                return KrResult_KR_ERR_PLATFORM;
            }
        }
    };
    logging::install();
    // SAFETY: A supplied browser table and its callback context follow the create contract.
    let channel = unsafe { ChannelRegistration::install(id, browser) };
    // SAFETY: The same browser table and context remain live for the shell lifetime.
    let host_focus = unsafe { HostFocus::from_browser(browser) };
    match Shell::new(
        id,
        parent,
        channel,
        host_focus,
        Rc::new(host),
        theme,
        created_at,
    ) {
        Ok(shell) => {
            let published = SHELLS.with_borrow_mut(|shells| shells.publish(id, Rc::new(shell)));
            if published.is_err() {
                return KrResult_KR_ERR_PLATFORM;
            }
            if !secondary {
                set_presented(id.as_opaque(), true);
                if shell_for(id.as_opaque()).is_none() {
                    return KrResult_KR_ERR_PLATFORM;
                }
            }
            // SAFETY: The ABI table contains integers, raw pointers and nullable extern
            // callbacks. The zero representation is valid for these fields.
            let mut table: KrShellUI = unsafe { std::mem::zeroed() };
            table.struct_size = if out_size == 0 {
                minimum
            } else {
                out_size.min(size_of::<KrShellUI>())
            };
            table.self_ = id.as_opaque();
            table.destroy = Some(destroy);
            table.set_presented = Some(set_presented);
            #[cfg(target_os = "linux")]
            {
                table.set_linux_window = Some(set_linux_window);
                table.linux_keyboard_taken = Some(linux_keyboard_taken);
            }
            tab_abi::install(&mut table);
            crate::folder_abi::install(&mut table);
            window_abi::install(&mut table);
            menu_abi::install(&mut table);
            navigation_abi::install(&mut table);
            workspace_abi::install(&mut table);
            crate::boost_abi::install(&mut table);
            settings_abi::install(&mut table);
            crate::look_abi::install(&mut table);
            crate::search_engines_abi::install(&mut table);
            crate::import_abi::install(&mut table);
            crate::containers_abi::install(&mut table);
            crate::sync_abi::install(&mut table);
            crate::agent_abi::install(&mut table);
            crate::agent_programs_abi::install(&mut table);
            crate::plugins_abi::install(&mut table);
            crate::chat_panel_abi::install(&mut table);
            address_abi::install(&mut table);
            browser_tools_abi::install(&mut table);
            crate::dialogs_abi::install(&mut table);
            crate::find_abi::install(&mut table);
            #[cfg(windows)]
            crate::glass_abi::install(&mut table);
            notification_abi::install(&mut table);
            url_drop_target::install(&mut table);
            crate::downloads_abi::install(&mut table);
            {
                crate::inbox_abi::install(&mut table);
                crate::library_abi::install(&mut table);
                crate::quick_window_abi::install(&mut table);
                crate::dictation_abi::install(&mut table);
                crate::onboarding_abi::install(&mut table);
            }
            crate::media_abi::install(&mut table);
            crate::privacy_abi::install(&mut table);
            crate::multi_page_abi::install(&mut table);
            // SAFETY: The supplied output extent covers exactly this prefix.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    (&raw const table).cast::<u8>(),
                    out.cast::<u8>(),
                    table.struct_size,
                );
            }
            crate::stats::log_shell_creation(created_at);
            KrResult_KR_OK
        }
        Err(error) => {
            logging::write(
                Level::Error,
                &format!("embed: creating the shell failed: {error:#}"),
            );
            #[cfg(target_os = "linux")]
            runtime::free_frame(id);
            KrResult_KR_ERR_PLATFORM
        }
    }
}

#[cfg(target_os = "linux")]
unsafe extern "C" fn set_linux_window(
    handle: *mut c_void,
    window: *const kr_abi_types::KrLinuxWindow,
) -> KrResult {
    if window.is_null() {
        return with_shell(handle, KrResult_KR_OK, |shell| {
            if runtime::detach(shell.id) {
                shell.finish_linux_detach();
            }
            KrResult_KR_OK
        });
    }
    with_shell(handle, KrResult_KR_ERR_INVALID_ARGUMENT, |shell| {
        if reentrancy::in_host_or_app_update() {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        }
        // SAFETY: A non-null argument is a borrowed, sized Linux window record.
        let parent = match unsafe { platform::linux_abi::read(window) } {
            Ok(parent) => parent,
            Err(error) => return error,
        };
        shell.drain_linux_detach();
        if runtime::bind(shell.id, parent).is_err() {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        }
        shell.finish_linux_bind();
        KrResult_KR_OK
    })
}

#[cfg(target_os = "linux")]
extern "C" fn linux_keyboard_taken(handle: *mut c_void, generation: u64) {
    with_shell(handle, (), |shell| {
        if runtime::keyboard_taken(shell.id, generation) {
            let input = shell.input.state();
            input.clear_text_input();
            input.reset_focus();
            input.note_keyboard_left_chrome();
            input.settle_resting_popups();
            input.queue_hover_refresh();
            address_abi::dismiss_address(handle);
        }
    });
}

extern "C" fn set_presented(handle: *mut c_void, presented: bool) {
    with_shell(handle, (), |shell| {
        let previous = shell
            .input
            .present(presented)
            .and_then(|id| SHELLS.with_borrow(|shells| shells.get(id)));
        let closed = previous.as_ref().and_then(|old| old.show(false));
        let own_closed = shell.show(presented && shell.input.state().is_presented());
        if let Some(id) = own_closed.filter(|_| shell.is_live()) {
            let shell_id = shell.id;
            reentrancy::defer_or_run(&shell.app, Some(shell_id), move |cx| {
                if let Some(live) = SHELLS.with_borrow(|shells| shells.get(shell_id)) {
                    live.host.menu_closed(cx, id);
                }
            });
        }
        if let Some((old, id)) = previous.zip(closed).filter(|(old, _)| old.is_live()) {
            let old_id = old.id;
            reentrancy::defer_or_run(&old.app, Some(old_id), move |cx| {
                if let Some(live) = SHELLS.with_borrow(|shells| shells.get(old_id)) {
                    live.host.menu_closed(cx, id);
                }
            });
        }
    });
}

pub(crate) extern "C" fn destroy(handle: *mut c_void) {
    guard((), || {
        if let Some(id) = ShellId::from_opaque(handle)
            && let Some(shell) = SHELLS.with_borrow_mut(|shells| shells.remove(id))
        {
            input::clear_drain_wake();
            // Invalidate identity before Win32 teardown, and close GPUI windows only outside App/host leases.
            {
                shell.alive.set(false);
                let cover = shell.snapshot.borrow().onboarding;
                if let Some(cover) = cover {
                    shell.host.onboarding_interrupted(cover.unreported);
                }
            }
            let closed = reentrancy::with_app_update(&shell.app, |cx| {
                {
                    // Tool windows go first: a closing Settings window must not
                    // hand activation back to a frame that is going away. The
                    // reports reach the browser before this update returns.
                    shell.embed_host.close(cx);
                    shell.session.update(cx, ShellSession::close_for_destroy);
                }
                shell.close_in_app(cx);
            });
            if closed.is_none() {
                {
                    let surfaces = Rc::clone(&shell.surfaces);
                    reentrancy::defer_or_run(&shell.app, None, move |cx| {
                        surfaces.close(cx);
                    });
                }
            }
            drop(shell);
        }
    });
}

#[unsafe(no_mangle)]
extern "C" fn kr_ui_shutdown() -> KrResult {
    guard(KrResult_KR_ERR_PLATFORM, shutdown)
}

fn shutdown() -> KrResult {
    if !SHELLS.with_borrow(|shells| shells.is_empty()) {
        return KrResult_KR_ERR_INVALID_ARGUMENT;
    }
    match runtime::shutdown() {
        Ok(()) => KrResult_KR_OK,
        Err(error) => {
            logging::write(
                Level::Error,
                &format!("embed: shutting down the runtime failed: {error}"),
            );
            KrResult_KR_ERR_INVALID_ARGUMENT
        }
    }
}
