//! Dates and times in the user's regional format, from the C library's locale.
#![expect(unsafe_code, reason = "calls the C library's locale functions")]

use std::{
    cell::OnceCell,
    env,
    ffi::{CStr, c_char, c_int, c_void},
    ptr::{self, NonNull},
};

use super::library_calendar::Tm;

/// `LC_TIME_MASK`, `D_FMT` and `T_FMT` as glibc and musl define them.
const TIME_MASK: c_int = 1 << 2;
const DATE_FORMAT: c_int = 0x2_0029;
const TIME_FORMAT: c_int = 0x2_002a;

unsafe extern "C" {
    fn newlocale(mask: c_int, name: *const c_char, base: *mut c_void) -> *mut c_void;
    fn nl_langinfo_l(item: c_int, locale: *mut c_void) -> *const c_char;
    fn strftime_l(
        text: *mut c_char,
        size: usize,
        format: *const c_char,
        time: *const Tm,
        locale: *mut c_void,
    ) -> usize;
}

/// The user's regional patterns. The locale lives as long as the process.
struct Region {
    locale: NonNull<c_void>,
    date: &'static CStr,
    clock: &'static CStr,
}

thread_local! {
    /// Read on first use. A region changed in the desktop applies on restart.
    static REGION: OnceCell<Option<Region>> = const { OnceCell::new() };
}

impl Region {
    fn new() -> Option<Self> {
        let name = ["LC_ALL", "LC_TIME", "LANG"]
            .into_iter()
            .find_map(|key| env::var(key).ok().filter(|name| !name.is_empty()))?;
        let language = name.split(['_', '.', '@']).next()?;
        // No region: the interface's own language words the date.
        if matches!(language, "C" | "POSIX") {
            return None;
        }
        // SAFETY: The name is a literal, and a null base asks for a new locale.
        let locale = NonNull::new(unsafe { newlocale(TIME_MASK, c"".as_ptr(), ptr::null_mut()) })?;
        let date = date_pattern(language, info(DATE_FORMAT, locale)?);
        let clock = clock_pattern(language, info(TIME_FORMAT, locale)?);
        Some(Self {
            locale,
            date,
            clock,
        })
    }

    fn format(&self, pattern: &CStr, time: &Tm) -> Option<String> {
        let mut text = [0_u8; 96];
        // SAFETY: The buffer, pattern, record and locale are live, and the call
        // writes at most the buffer's length.
        let length = unsafe {
            strftime_l(
                text.as_mut_ptr().cast(),
                text.len(),
                pattern.as_ptr(),
                ptr::from_ref(time),
                self.locale.as_ptr(),
            )
        };
        let text = str::from_utf8(text.get(..length)?).ok()?.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }
}

/// One of the locale's own patterns.
fn info(item: c_int, locale: NonNull<c_void>) -> Option<&'static str> {
    // SAFETY: The locale is live and never freed, so its strings stay valid.
    let text = unsafe { nl_langinfo_l(item, locale.as_ptr()) };
    if text.is_null() {
        return None;
    }
    // SAFETY: The C library returns a terminated string.
    unsafe { CStr::from_ptr(text) }.to_str().ok()
}

/// The date with a short month, in the order of the region's numeric date.
fn date_pattern(language: &str, numeric: &str) -> &'static CStr {
    let place = |parts: &[&str]| parts.iter().filter_map(|part| numeric.find(part)).min();
    let day = place(&["%d", "%e", "%-d"]);
    let month = place(&["%m", "%b", "%-m", "%B"]);
    match language {
        "ja" | "zh" | "yue" => c"%Y\u{5e74}%-m\u{6708}%-d\u{65e5}",
        "ko" => c"%Y\u{b144} %-m\u{c6d4} %-d\u{c77c}",
        "sv" => c"%-d %b %Y",
        _ if numeric.starts_with("%Y") => c"%Y-%m-%d",
        // "%D" is the American numeric date.
        _ if numeric == "%D" || (month.is_some() && month < day) => c"%b %-d, %Y",
        "bs" | "cs" | "da" | "de" | "et" | "fi" | "hr" | "is" | "nb" | "nn" | "sk" | "sl" => {
            c"%-d. %b %Y"
        }
        _ => c"%-d %b %Y",
    }
}

/// Hours and minutes on the region's 12 or 24-hour clock.
fn clock_pattern(language: &str, time: &str) -> &'static CStr {
    let half_days = ["%r", "%p", "%P", "%I", "%l"]
        .iter()
        .any(|part| time.contains(part));
    match language {
        "ko" | "yue" | "zh" if half_days => c"%p%-I:%M",
        _ if half_days => c"%-I:%M %p",
        _ => c"%H:%M",
    }
}

fn with_region(format: impl FnOnce(&Region) -> Option<String>) -> Option<String> {
    REGION.with(|region| format(region.get_or_init(Region::new).as_ref()?))
}

/// A date with a short month, such as `28 Dec 2026`.
pub(super) fn date(time: &Tm) -> Option<String> {
    with_region(|region| region.format(region.date, time))
}

/// A date and time of day.
pub(super) fn moment(time: &Tm) -> Option<String> {
    with_region(|region| {
        let date = region.format(region.date, time)?;
        let clock = region.format(region.clock, time)?;
        Some(format!("{date} {clock}"))
    })
}
