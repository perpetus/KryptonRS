//! Browser window geometry, layout, theme and image publications.

#![expect(
    unsafe_code,
    reason = "borrows size-checked C payloads until each callback returns"
)]

use std::ffi::c_void;

use kr_abi_types::{KrImage, KrLayoutPrefs, KrShellUI, KrTheme, KrWindowState};
#[cfg(feature = "embed-shell")]
use kr_abi_types::{KrResult, KrResult_KR_ERR_UNSUPPORTED, KrResult_KR_OK};
use kr_core::{
    core::{color::Color, flags::Flags, ids::ImageId},
    model::{
        layout::LayoutPrefs,
        window::{Theme, WindowState},
    },
};

#[cfg(feature = "embed-shell")]
use crate::spike::with_result;
use crate::{
    abi_input::{Record, bytes, field, rect},
    spike::with_shell,
};
#[cfg(not(feature = "embed-shell"))]
use crate::{reentrancy, spike::with_live};

pub(super) fn install(table: &mut KrShellUI) {
    table.set_window_state = Some(set_window);
    table.set_theme = Some(set_theme);
    table.set_layout_prefs = Some(set_layout);
    table.set_text_direction = Some(set_text_direction);
    table.put_image = Some(put_image);
    table.drop_image = Some(drop_image);
    #[cfg(feature = "embed-shell")]
    {
        table.toggle_sidebar = Some(toggle_sidebar);
    }
}

/// The browser's show/hide sidebar shortcut (`shell.cpp:877-900`).
#[cfg(feature = "embed-shell")]
extern "C" fn toggle_sidebar(handle: *mut c_void) -> KrResult {
    with_result(handle, |shell| {
        if !shell.snapshot().can_toggle_sidebar() {
            return KrResult_KR_ERR_UNSUPPORTED;
        }
        shell.mutate_session(
            |store, snapshot| (store.toggle_sidebar_visibility(&snapshot.layout), ()),
            |_, (), _| {},
        );
        KrResult_KR_OK
    })
}

unsafe extern "C" fn set_window(handle: *mut c_void, data: *const KrWindowState) {
    with_shell(handle, (), |shell| {
        // SAFETY: The caller supplies the readable size prefix for this payload.
        let Some(record) = (unsafe { Record::new(data) }) else {
            return;
        };
        let (Some(client), Some(flags), Some(scale)) = (
            field!(record, KrWindowState, client).and_then(rect),
            field!(record, KrWindowState, flags),
            field!(record, KrWindowState, scale_factor),
        ) else {
            return;
        };
        let state = WindowState {
            flags: Flags::from_bits(flags),
            scale_factor: if scale.is_finite() && scale > 0.0 {
                scale
            } else {
                1.0
            },
            client,
        };
        #[cfg(feature = "embed-shell")]
        shell.publish_window_state(state);
        #[cfg(not(feature = "embed-shell"))]
        {
            let (previous, update) = {
                let mut store = shell.store.borrow_mut();
                (store.window().window, store.set_window_state(state))
            };
            if previous.client != state.client
                || previous.scale_factor.to_bits() != state.scale_factor.to_bits()
            {
                shell.resize();
            }
            if update.refresh_downloads && shell.is_live() {
                let id = shell.id;
                reentrancy::defer_or_run(&shell.app, Some(id), move |cx| {
                    with_live(id, |live| live.host.refresh_downloads(cx));
                });
            }
        }
    });
}

/// The caller owns the theme prefix for this call.
pub(super) unsafe fn read_theme(data: *const KrTheme) -> Option<Theme> {
    // SAFETY: The caller supplies the readable size prefix for this payload.
    let record = unsafe { Record::new(data) }?;
    Some(Theme {
        accent: Color(field!(record, KrTheme, accent)?),
        dark: field!(record, KrTheme, dark)?,
        incognito: field!(record, KrTheme, incognito)?,
        high_contrast: field!(record, KrTheme, high_contrast)?,
    })
}

unsafe extern "C" fn set_theme(handle: *mut c_void, data: *const KrTheme) {
    with_shell(handle, (), |shell| {
        // SAFETY: The caller owns the theme prefix for this callback.
        if let Some(theme) = unsafe { read_theme(data) } {
            #[cfg(feature = "embed-shell")]
            shell.apply_host_theme(theme);
            #[cfg(not(feature = "embed-shell"))]
            {
                let _changes = shell.store.borrow_mut().set_theme(theme);
            }
        }
    });
}

unsafe extern "C" fn set_layout(handle: *mut c_void, data: *const KrLayoutPrefs) {
    with_shell(handle, (), |shell| {
        // SAFETY: The caller supplies the readable size prefix for this payload.
        let Some(record) = (unsafe { Record::new(data) }) else {
            return;
        };
        let (Some(width), Some(flags)) = (
            field!(record, KrLayoutPrefs, sidebar_width),
            field!(record, KrLayoutPrefs, flags),
        ) else {
            return;
        };
        let prefs = LayoutPrefs {
            flags: Flags::from_bits(flags),
            sidebar_width: (width.is_finite() && width > 0.0).then_some(width),
        };
        #[cfg(feature = "embed-shell")]
        {
            shell.snapshot_mut().record_layout_prefs(prefs);
            shell.mutate_session_changes(move |store| store.set_layout_prefs(prefs));
        }
        #[cfg(not(feature = "embed-shell"))]
        {
            let _changes = shell.store.borrow_mut().set_layout_prefs(prefs);
        }
    });
}

extern "C" fn set_text_direction(handle: *mut c_void, right_to_left: bool) {
    with_shell(handle, (), |shell| {
        #[cfg(feature = "embed-shell")]
        shell.mutate_session_changes(move |store| store.set_text_direction(right_to_left));
        #[cfg(not(feature = "embed-shell"))]
        {
            let _changes = shell.store.borrow_mut().set_text_direction(right_to_left);
        }
    });
}

unsafe extern "C" fn put_image(handle: *mut c_void, data: *const KrImage) {
    with_shell(handle, (), |shell| {
        // SAFETY: The caller supplies the readable size prefix for this payload.
        let Some(record) = (unsafe { Record::new(data) }) else {
            return;
        };
        let (Some(id), Some(width), Some(height), Some(stride), Some(data)) = (
            field!(record, KrImage, id).and_then(ImageId::from_raw),
            field!(record, KrImage, width).and_then(|value| usize::try_from(value).ok()),
            field!(record, KrImage, height).and_then(|value| usize::try_from(value).ok()),
            field!(record, KrImage, stride).and_then(|value| usize::try_from(value).ok()),
            field!(record, KrImage, pixels),
        ) else {
            return;
        };
        let Some(len) = kr_core::state::image_store::image_byte_len(width, height, stride) else {
            return;
        };
        // SAFETY: The host supplies its BGRA pixels for the validated row extent.
        if let Some(pixels) = unsafe { bytes(data, len) } {
            #[cfg(feature = "embed-shell")]
            {
                if shell
                    .try_mutate_session(|store, _| {
                        (store.put_image(id, width, height, stride, pixels), ())
                    })
                    .is_none()
                {
                    let owned_pixels = pixels.to_vec();
                    shell.mutate_session_changes(move |store| {
                        store.put_image(id, width, height, stride, &owned_pixels)
                    });
                }
            }
            #[cfg(not(feature = "embed-shell"))]
            {
                let _changes = shell
                    .store
                    .borrow_mut()
                    .put_image(id, width, height, stride, pixels);
            }
        }
    });
}

extern "C" fn drop_image(handle: *mut c_void, id: u64) {
    with_shell(handle, (), |shell| {
        if let Some(id) = ImageId::from_raw(id) {
            #[cfg(feature = "embed-shell")]
            shell.mutate_session_changes(move |store| store.drop_image(id));
            #[cfg(not(feature = "embed-shell"))]
            {
                let _changes = shell.store.borrow_mut().drop_image(id);
            }
        }
    });
}
