//! Local dates for the Library's ranges and headings, from the C library's time
//! zone.
#![expect(unsafe_code, reason = "calls the C library's calendar functions")]

use std::{
    ffi::{c_char, c_int, c_long},
    ptr,
};

use kr_core::presentation::library::dates::{CivilDate, LibraryCalendar};

use super::date_text;

pub(super) struct LinuxLibraryCalendar;

/// `struct tm` as glibc and musl lay it out on 64-bit Linux.
#[repr(C)]
pub(super) struct Tm {
    sec: c_int,
    min: c_int,
    hour: c_int,
    mday: c_int,
    mon: c_int,
    year: c_int,
    wday: c_int,
    yday: c_int,
    isdst: c_int,
    gmtoff: c_long,
    zone: *const c_char,
}

impl Tm {
    const fn midnight(year: c_int, mon: c_int, mday: c_int) -> Self {
        Self {
            sec: 0,
            min: 0,
            hour: 0,
            mday,
            mon,
            year,
            wday: 0,
            yday: 0,
            // The C library works out whether summer time applies.
            isdst: -1,
            gmtoff: 0,
            zone: ptr::null(),
        }
    }

    fn day(date: CivilDate) -> Option<Self> {
        Some(Self::midnight(
            date.year().checked_sub(1900)?,
            c_int::from(date.month()) - 1,
            c_int::from(date.day()),
        ))
    }

    /// The local time of a moment.
    fn local(unix_seconds: i64) -> Option<Self> {
        let mut local = Self::midnight(0, 0, 1);
        // SAFETY: Both records are live, and the result is written in place.
        let written = unsafe { localtime_r(&raw const unix_seconds, &raw mut local) };
        (!written.is_null()).then_some(local)
    }
}

unsafe extern "C" {
    fn localtime_r(time: *const i64, local: *mut Tm) -> *mut Tm;
    fn mktime(local: *mut Tm) -> i64;
}

impl LibraryCalendar for LinuxLibraryCalendar {
    fn local_date(&self, unix_seconds: i64) -> Option<CivilDate> {
        let local = Tm::local(unix_seconds)?;
        CivilDate::new(
            local.year.checked_add(1900)?,
            u8::try_from(local.mon.checked_add(1)?).ok()?,
            u8::try_from(local.mday).ok()?,
        )
    }

    fn local_midnight(&self, date: CivilDate) -> Option<i64> {
        let mut local = Tm::day(date)?;
        // SAFETY: The record is live, initialized and writable.
        let seconds = unsafe { mktime(&raw mut local) };
        (seconds >= 0).then_some(seconds)
    }

    fn date_text(&self, date: CivilDate) -> Option<String> {
        date_text::date(&Tm::day(date)?)
    }

    fn moment_text(&self, unix_seconds: i64) -> Option<String> {
        date_text::moment(&Tm::local(unix_seconds)?)
    }
}
