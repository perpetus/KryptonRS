//! Dates and times in the user's regional format, from the Windows formatter.

use std::cell::OnceCell;

use windows::{
    Foundation::DateTime,
    Globalization::DateTimeFormatting::DateTimeFormatter,
    core::{Result, h},
};

/// Seconds between the Windows epoch (1601) and the Unix epoch.
const EPOCH_GAP_SECONDS: i64 = 11_644_473_600;
const TICKS_PER_SECOND: i64 = 10_000_000;

struct Formatters {
    date: DateTimeFormatter,
    moment: DateTimeFormatter,
}

impl Formatters {
    fn new() -> Result<Self> {
        let create = DateTimeFormatter::CreateDateTimeFormatter;
        Ok(Self {
            date: create(h!("month.abbreviated day year"))?,
            moment: create(h!("month.abbreviated day year hour minute"))?,
        })
    }
}

thread_local! {
    /// Created on first use. A format changed in Settings applies on restart.
    static FORMATTERS: OnceCell<Option<Formatters>> = const { OnceCell::new() };
}

fn format(
    unix_seconds: i64,
    pick: impl FnOnce(&Formatters) -> &DateTimeFormatter,
) -> Option<String> {
    let time = DateTime {
        universal_time: unix_seconds
            .checked_add(EPOCH_GAP_SECONDS)?
            .checked_mul(TICKS_PER_SECOND)?,
    };
    FORMATTERS.with(|cell| {
        let formatters = cell
            .get_or_init(|| {
                Formatters::new()
                    .inspect_err(|error| {
                        log::warn!("calendar: Windows has no date formatter: {error}");
                    })
                    .ok()
            })
            .as_ref()?;
        let text = pick(formatters).Format(time).ok()?.to_string_lossy();
        // Windows puts direction marks between the parts. The view isolates
        // text itself.
        let text = text.replace(['\u{200e}', '\u{200f}'], "");
        (!text.is_empty()).then_some(text)
    })
}

/// A local date with a short month, such as `Dec 22, 2026`.
pub(crate) fn date(unix_seconds: i64) -> Option<String> {
    format(unix_seconds, |formatters| &formatters.date)
}

/// A local date and time of day.
pub(crate) fn moment(unix_seconds: i64) -> Option<String> {
    format(unix_seconds, |formatters| &formatters.moment)
}
