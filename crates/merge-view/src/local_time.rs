//! Times as the windows show them: as `jj log` does (spec §6.5).

use jiff::tz::{Offset, TimeZone};
use vcs::Timestamp;

/// jj's `format_timestamp`.
const FORMAT: &str = "%Y-%m-%d %H:%M:%S";

/// The offset from UTC the windows show times in, whatever offset a time was recorded at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalOffset(pub(crate) Offset);

impl LocalOffset {
    pub const UTC: Self = Self(Offset::UTC);

    /// The system's offset now. jj's `local()` gives every time this one offset, so a time
    /// from the other side of a daylight saving change shows as `jj log` shows it.
    #[must_use]
    pub fn system() -> Self {
        Self::of(&TimeZone::system(), jiff::Timestamp::now())
    }

    fn of(zone: &TimeZone, now: jiff::Timestamp) -> Self {
        Self(zone.to_offset(now))
    }

    /// `time` at this offset, `2001-02-03 05:05:06`; seconds since the epoch, `N s`, for a
    /// time outside jiff's range.
    #[must_use]
    pub fn show(self, time: Timestamp) -> String {
        jiff::Timestamp::from_second(time.seconds).map_or_else(
            |_| format!("{} s", time.seconds),
            |instant| instant.to_zoned_datetime(self.0.to_time_zone()).strftime(FORMAT).to_string(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2001-02-03T04:05:06Z, recorded at UTC+01:00.
    const RECORDED: Timestamp = Timestamp { seconds: 981_173_106, offset_seconds: 3600 };

    #[test]
    fn a_time_shows_at_the_local_offset_not_the_one_it_was_recorded_at() {
        assert_eq!(LocalOffset::UTC.show(RECORDED), "2001-02-03 04:05:06");
        assert_eq!(LocalOffset(jiff::tz::offset(-5)).show(RECORDED), "2001-02-02 23:05:06");
    }

    #[test]
    fn a_winter_time_shown_in_summer_takes_summer_s_offset_as_jj_log_gives_it() {
        let london = TimeZone::get("Europe/London").expect("a zone in the database");
        let at = |now: &str| LocalOffset::of(&london, now.parse().expect("an instant"));
        assert_eq!(at("2026-07-01T12:00:00Z").show(RECORDED), "2001-02-03 05:05:06");
        assert_eq!(at("2026-12-01T12:00:00Z").show(RECORDED), "2001-02-03 04:05:06");
    }

    #[test]
    fn a_time_out_of_range_shows_its_raw_seconds() {
        let time = Timestamp { seconds: i64::MAX, offset_seconds: 0 };
        assert_eq!(LocalOffset::UTC.show(time), format!("{} s", i64::MAX));
    }
}
