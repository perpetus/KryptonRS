//! Local calendar boundaries and translatable Library date headings.

use crate::model::{
    library_history::{LibraryTimeRange, LibraryWhen},
    ui_text::library::LibraryText,
};

/// Platform conversion between Unix seconds and the user's local civil calendar.
pub trait LibraryCalendar {
    /// Convert Unix seconds to the local Gregorian date.
    fn local_date(&self, unix_seconds: i64) -> Option<CivilDate>;

    /// Interpret local midnight using the platform's default DST resolution,
    /// equivalent to setting `tm_isdst = -1` before calling `mktime`.
    fn local_midnight(&self, date: CivilDate) -> Option<i64>;

    /// The date in the user's regional format, with a short month. `None`
    /// leaves the wording to the translated pattern.
    fn date_text(&self, _date: CivilDate) -> Option<String> {
        None
    }

    /// The local date and time in the user's regional format and clock.
    fn moment_text(&self, _unix_seconds: i64) -> Option<String> {
        None
    }

    /// Loads what the texts need, off the UI thread, before the first one is
    /// drawn.
    fn prepare(&self) {}
}

/// A validated proleptic-Gregorian civil date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CivilDate {
    year: i32,
    month: u8,
    day: u8,
}

impl CivilDate {
    /// Construct a valid date independent of time-zone transitions.
    #[must_use]
    pub const fn new(year: i32, month: u8, day: u8) -> Option<Self> {
        let limit = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
            2 => 28,
            _ => return None,
        };
        if day == 0 || day > limit {
            return None;
        }
        Some(Self { year, month, day })
    }

    #[must_use]
    pub const fn year(self) -> i32 {
        self.year
    }

    #[must_use]
    pub const fn month(self) -> u8 {
        self.month
    }

    #[must_use]
    pub const fn day(self) -> u8 {
        self.day
    }

    /// Localize the month before inserting it into the older-date pattern.
    #[must_use]
    #[expect(
        clippy::indexing_slicing,
        reason = "CivilDate validates its month and day before storing them"
    )]
    pub const fn month_text(self) -> LibraryText {
        const MONTHS: [LibraryText; 12] = {
            use LibraryText as Text;
            [
                Text::LibraryMonthJan,
                Text::LibraryMonthFeb,
                Text::LibraryMonthMar,
                Text::LibraryMonthApr,
                Text::LibraryMonthMay,
                Text::LibraryMonthJun,
                Text::LibraryMonthJul,
                Text::LibraryMonthAug,
                Text::LibraryMonthSep,
                Text::LibraryMonthOct,
                Text::LibraryMonthNov,
                Text::LibraryMonthDec,
            ]
        };
        MONTHS[(self.month - 1) as usize]
    }

    /// Pass the zero-padded day as a string to avoid locale number formatting.
    #[must_use]
    #[expect(
        clippy::indexing_slicing,
        reason = "CivilDate validates its month and day before storing them"
    )]
    pub const fn day_text(self) -> &'static str {
        const DAYS: [&str; 31] = [
            "01", "02", "03", "04", "05", "06", "07", "08", "09", "10", "11", "12", "13", "14",
            "15", "16", "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28",
            "29", "30", "31",
        ];
        DAYS[(self.day - 1) as usize]
    }

    /// Return the Gregorian day index relative to 1970-01-01, as `sys_days` does.
    #[must_use]
    pub fn days_since_epoch(self) -> i64 {
        // Start the arithmetic year in March so the leap day is at the end.
        let year = i64::from(self.year) - i64::from(self.month < 3);
        let era = year.div_euclid(400);
        let year_of_era = year.rem_euclid(400);
        let month = if self.month > 2 {
            self.month - 3
        } else {
            self.month + 9
        };
        let day_of_year = (153 * i64::from(month) + 2) / 5 + i64::from(self.day) - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        era * 146_097 + day_of_era - 719_468
    }

    /// Offset in civil days before converting either end of a range to local midnight.
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Civil date arithmetic bounds the resulting month and day to their calendar ranges"
    )]
    pub fn checked_add_days(self, days: i64) -> Option<Self> {
        let shifted = self
            .days_since_epoch()
            .checked_add(days)?
            .checked_add(719_468)?;
        let era = shifted.div_euclid(146_097);
        let day_of_era = shifted.rem_euclid(146_097);
        let year_of_era =
            (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let month_index = (5 * day_of_year + 2) / 153;
        let day = (day_of_year - (153 * month_index + 2) / 5 + 1) as u8;
        let month = (if month_index < 10 {
            month_index + 3
        } else {
            month_index - 9
        }) as u8;
        let year = i32::try_from(era * 400 + year_of_era + i64::from(month < 3)).ok()?;
        Self::new(year, month, day)
    }
}

/// Calculate the inclusive local start and exclusive next-midnight end.
#[must_use]
pub fn library_range(
    when: LibraryWhen,
    now_unix_seconds: i64,
    calendar: &dyn LibraryCalendar,
) -> LibraryTimeRange {
    let offset = match when {
        LibraryWhen::AnyTime => return LibraryTimeRange::default(),
        LibraryWhen::Today => 0,
        LibraryWhen::Last7Days => -6,
        LibraryWhen::Last30Days => -29,
    };
    let Some(today) = calendar.local_date(now_unix_seconds) else {
        return LibraryTimeRange::default();
    };
    let start = today
        .checked_add_days(offset)
        .and_then(|date| calendar.local_midnight(date));
    let end = today
        .checked_add_days(1)
        .and_then(|date| calendar.local_midnight(date));
    match (start, end) {
        (Some(start), Some(end)) if start >= 0 && end > start => {
            match (start.checked_mul(1000), end.checked_mul(1000)) {
                (Some(start), Some(end)) => LibraryTimeRange {
                    start: Some(start),
                    end: Some(end),
                },
                _ => LibraryTimeRange::default(),
            }
        }
        _ => LibraryTimeRange::default(),
    }
}

/// Relative captions carry their count. Older dates carry exact calendar data
/// so the view can supply the translated month and zero-padded day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryDayLabel {
    Relative(LibraryText),
    Date(CivilDate),
}

/// Choose the caption for a civil day in the recent-history grouping.
#[must_use]
pub const fn library_day_label(date: CivilDate, days_ago: i64) -> LibraryDayLabel {
    match days_ago {
        0 => LibraryDayLabel::Relative(LibraryText::LibraryToday),
        1 => LibraryDayLabel::Relative(LibraryText::LibraryYesterday),
        2..=6 => LibraryDayLabel::Relative(LibraryText::LibraryDaysAgo { count: days_ago }),
        _ => LibraryDayLabel::Date(date),
    }
}
