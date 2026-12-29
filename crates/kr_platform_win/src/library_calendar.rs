//! Windows local calendar for Library date range and heading calculations.
//!
//! Matches KryptonUI's `windowsMain/cpp/library_calendar.cpp` and
//! `commonMain/cpp/presentation/library_dates.cpp` directly via UCRT
//! `_localtime64_s` and `_mktime64` (`tm_isdst = -1`), preserving exact
//! Windows time-zone and DST transition behaviour with no extra crate.

use kr_core::presentation::library::dates::{CivilDate, LibraryCalendar};

/// Windows [`LibraryCalendar`] backed by UCRT `_localtime64_s` and `_mktime64`.
#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsLibraryCalendar;

#[cfg(windows)]
mod ucrt {
    use std::ffi::c_int;

    /// Exact MSVC UCRT `struct tm` layout (`<corecrt_wtime.h>`).
    #[repr(C)]
    #[derive(Default)]
    pub(super) struct Tm {
        pub(super) tm_sec: c_int,
        pub(super) tm_min: c_int,
        pub(super) tm_hour: c_int,
        pub(super) tm_mday: c_int,
        pub(super) tm_mon: c_int,
        pub(super) tm_year: c_int,
        pub(super) tm_wday: c_int,
        pub(super) tm_yday: c_int,
        pub(super) tm_isdst: c_int,
    }

    // With the static C runtime, its own library already has these.
    #[cfg_attr(not(target_feature = "crt-static"), link(name = "ucrt"))]
    unsafe extern "C" {
        pub(super) fn _localtime64_s(tm: *mut Tm, time: *const i64) -> c_int;
        pub(super) fn _mktime64(tm: *mut Tm) -> i64;
    }
}

impl LibraryCalendar for WindowsLibraryCalendar {
    fn local_date(&self, unix_seconds: i64) -> Option<CivilDate> {
        #[cfg(windows)]
        {
            let mut local = ucrt::Tm::default();
            // SAFETY: Both pointers are valid, properly aligned, and non-null.
            let status = unsafe {
                ucrt::_localtime64_s(
                    std::ptr::from_mut(&mut local),
                    std::ptr::from_ref(&unix_seconds),
                )
            };
            if status != 0 {
                return None;
            }
            let year = local.tm_year.checked_add(1900)?;
            let month = u8::try_from(local.tm_mon.checked_add(1)?).ok()?;
            let day = u8::try_from(local.tm_mday).ok()?;
            CivilDate::new(year, month, day)
        }
        #[cfg(not(windows))]
        {
            let _ = unix_seconds;
            None
        }
    }

    fn local_midnight(&self, date: CivilDate) -> Option<i64> {
        #[cfg(windows)]
        {
            let mut local = ucrt::Tm {
                tm_year: date.year().checked_sub(1900)?,
                tm_mon: i32::from(date.month()) - 1,
                tm_mday: i32::from(date.day()),
                tm_hour: 0,
                tm_min: 0,
                tm_sec: 0,
                tm_wday: 0,
                tm_yday: 0,
                tm_isdst: -1,
            };
            // SAFETY: `local` is a valid, initialized UCRT `struct tm`.
            let seconds = unsafe { ucrt::_mktime64(std::ptr::from_mut(&mut local)) };
            (seconds >= 0).then_some(seconds)
        }
        #[cfg(not(windows))]
        {
            let _ = date;
            None
        }
    }

    #[cfg(windows)]
    fn date_text(&self, date: CivilDate) -> Option<String> {
        crate::date_text::date(self.local_midnight(date)?)
    }

    #[cfg(windows)]
    fn moment_text(&self, unix_seconds: i64) -> Option<String> {
        crate::date_text::moment(unix_seconds)
    }

    #[cfg(windows)]
    fn prepare(&self) {
        crate::date_text::prepare();
    }
}
