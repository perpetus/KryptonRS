//! Size-checked native parent and callback records.
#![expect(unsafe_code, reason = "reads borrowed, size-prefixed C ABI records")]

use std::{ffi::c_void, num::NonZeroIsize, ptr::NonNull};

use gpui::{Bounds, Pixels, point, px, size};
use kr_abi_types::{
    KrBrowser, KrLinuxWindow, KrLinuxWindowKind_KR_LINUX_WINDOW_WAYLAND, KrResult,
    KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_ERR_UNSUPPORTED,
};

use crate::{
    abi_input::{Record, field},
    reentrancy,
};

#[derive(Clone, Copy)]
pub(crate) struct Parent {
    pub display: NonNull<c_void>,
    pub roles: Option<Roles>,
}

#[derive(Clone, Copy)]
pub(crate) struct Roles {
    pub binding: Option<NonZeroIsize>,
    pub generation: u64,
    pub surface: NonNull<c_void>,
    pub xdg_surface: NonNull<c_void>,
    pub xdg_toplevel: NonNull<c_void>,
    pub geometry: Bounds<Pixels>,
    pub units: f32,
    pub marker: Option<NonNull<c_void>>,
}

impl Roles {
    /// The registered top level. A parent that isn't bound yet names none, so
    /// every call with it fails.
    pub fn key(self) -> NonZeroIsize {
        self.binding.unwrap_or(NonZeroIsize::MIN)
    }
}

/// Copies a borrowed parent record for creation or a parent update.
///
/// # Safety
///
/// The input is a readable size-prefixed record with live native handles.
pub(crate) unsafe fn read(value: *const KrLinuxWindow) -> Result<Parent, KrResult> {
    let invalid = KrResult_KR_ERR_INVALID_ARGUMENT;
    // SAFETY: The ABI caller supplies the readable size-prefixed record.
    let record = unsafe { Record::new(value) }.ok_or(invalid)?;
    if field!(record, KrLinuxWindow, kind).ok_or(invalid)?
        != KrLinuxWindowKind_KR_LINUX_WINDOW_WAYLAND as u32
    {
        return Err(KrResult_KR_ERR_UNSUPPORTED);
    }
    let display = field!(record, KrLinuxWindow, wayland_display)
        .and_then(NonNull::new)
        .ok_or(invalid)?;
    let generation = field!(record, KrLinuxWindow, generation).ok_or(invalid)?;
    let units = field!(record, KrLinuxWindow, wayland_units_per_dip).ok_or(invalid)?;
    let roles = if generation == 0 {
        // Before its first configure the parent has a display and nothing else.
        None
    } else {
        if !units.is_finite() || units <= 0.0 {
            return Err(invalid);
        }
        let geometry = field!(record, KrLinuxWindow, wayland_window_geometry).ok_or(invalid)?;
        if ![geometry.x, geometry.y, geometry.width, geometry.height]
            .into_iter()
            .all(f32::is_finite)
            || geometry.width <= 0.0
            || geometry.height <= 0.0
        {
            return Err(invalid);
        }
        let surface = field!(record, KrLinuxWindow, wayland_surface)
            .and_then(NonNull::new)
            .ok_or(invalid)?;
        let xdg_surface = field!(record, KrLinuxWindow, wayland_xdg_surface)
            .and_then(NonNull::new)
            .ok_or(invalid)?;
        let xdg_toplevel = field!(record, KrLinuxWindow, wayland_xdg_toplevel)
            .and_then(NonNull::new)
            .ok_or(invalid)?;
        Some(Roles {
            binding: None,
            generation,
            surface,
            xdg_surface,
            xdg_toplevel,
            geometry: Bounds::new(
                point(px(geometry.x), px(geometry.y)),
                size(px(geometry.width), px(geometry.height)),
            ),
            units,
            marker: field!(record, KrLinuxWindow, wayland_topmost_sibling).and_then(NonNull::new),
        })
    };
    Ok(Parent { display, roles })
}

#[derive(Clone, Copy)]
pub(crate) struct Host {
    context: *mut c_void,
    commit: unsafe extern "C" fn(*mut c_void, u64),
    keyboard: unsafe extern "C" fn(*mut c_void, u64, u32),
}

impl Host {
    /// Copies the Wayland callbacks from the supported part of the host table.
    ///
    /// # Safety
    ///
    /// The caller supplies a valid browser table and shell context.
    pub(crate) unsafe fn read(browser: *const KrBrowser) -> Option<Self> {
        // SAFETY: The supplied table starts with its size.
        let record = unsafe { Record::new(browser) }?;
        Some(Self {
            context: field!(record, KrBrowser, self_)?,
            commit: field!(record, KrBrowser, request_linux_parent_commit)??,
            keyboard: field!(record, KrBrowser, linux_keyboard_changed)??,
        })
    }

    pub(crate) fn commit(self, generation: u64) {
        reentrancy::host_call_without_app(|| {
            // SAFETY: The registration belongs to a live shell on the host UI thread.
            unsafe { (self.commit)(self.context, generation) };
        });
    }

    pub(crate) fn keyboard(self, generation: u64, flags: u32) {
        reentrancy::host_call_without_app(|| {
            // SAFETY: The registration belongs to a live shell on the host UI thread.
            unsafe { (self.keyboard)(self.context, generation, flags) };
        });
    }
}
