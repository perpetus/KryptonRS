//! Dates and times in the user's regional format, from the Windows formatter.

use std::sync::OnceLock;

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

/// Created once, from any thread. A format changed in Settings applies on
/// restart. Never released: a static of ours has no destructor to run while
/// the process ends.
static FORMATTERS: OnceLock<Option<Formatters>> = OnceLock::new();

fn formatters() -> Option<&'static Formatters> {
    FORMATTERS
        .get_or_init(|| {
            Formatters::new()
                .inspect_err(|error| {
                    log::warn!("calendar: Windows has no date formatter: {error}");
                })
                .ok()
        })
        .as_ref()
}

/// Loads the formatters, which takes Windows some milliseconds.
pub(crate) fn prepare() {
    let _loaded = formatters();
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
    let text = pick(formatters()?).Format(time).ok()?.to_string_lossy();
    // Windows puts direction marks between the parts. The view isolates
    // text itself.
    let text = text.replace(['\u{200e}', '\u{200f}'], "");
    (!text.is_empty()).then_some(text)
}

/// A local date with a short month, such as `Dec 22, 2026`.
pub(crate) fn date(unix_seconds: i64) -> Option<String> {
    format(unix_seconds, |formatters| &formatters.date)
}

/// A local date and time of day.
pub(crate) fn moment(unix_seconds: i64) -> Option<String> {
    format(unix_seconds, |formatters| &formatters.moment)
}
