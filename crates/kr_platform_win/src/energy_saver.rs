//! Whether Windows asks programs to save energy.

use windows::Win32::{
    Foundation::{HANDLE, HWND},
    System::{
        Power::{
            GetSystemPowerStatus, HPOWERNOTIFY, RegisterPowerSettingNotification,
            SYSTEM_POWER_STATUS, UnregisterPowerSettingNotification,
        },
        SystemServices::GUID_POWER_SAVING_STATUS,
    },
    UI::WindowsAndMessaging::DEVICE_NOTIFY_WINDOW_HANDLE,
};

/// Sends `WM_POWERBROADCAST` to a window whenever energy saver turns on or
/// off, until it is dropped.
pub(crate) struct EnergySaverWatch(HPOWERNOTIFY);

impl EnergySaverWatch {
    pub(crate) fn new(window: HWND) -> Option<Self> {
        let setting = GUID_POWER_SAVING_STATUS;
        // SAFETY: `window` is live, and its owner drops this watch first.
        unsafe {
            RegisterPowerSettingNotification(
                HANDLE(window.0),
                &raw const setting,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            )
        }
        .inspect_err(|error| log::warn!("platform_win: energy saver can't be followed: {error}"))
        .ok()
        .map(Self)
    }
}

impl Drop for EnergySaverWatch {
    fn drop(&mut self) {
        // SAFETY: The handle came from the registration above.
        drop(unsafe { UnregisterPowerSettingNotification(self.0) });
    }
}

pub(crate) fn is_on() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is writable for the whole call.
    let read = unsafe { GetSystemPowerStatus(&raw mut status) };
    read.is_ok() && status.SystemStatusFlag & 1 != 0
}
