use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;

const GIGABYTE: u64 = 1_000_000_000;
const MEGABYTE: u64 = 1_000_000;
const KILOBYTE: u64 = 1_000;
const WHOLE_FROM: u64 = 10;
const SECONDS_PER_MINUTE: u64 = 60;
const MINUTES_PER_HOUR: u64 = 60;
const MINUTES_PER_DAY: u64 = 1440;
const SECONDS_PER_HOUR: i32 = 3600;
const SECONDS_PER_MINUTE_I32: i32 = 60;

#[must_use]
pub(crate) fn bytes(count: u64) -> String {
    let (name, unit) = if count >= GIGABYTE {
        ("GB", GIGABYTE)
    } else if count >= MEGABYTE {
        ("MB", MEGABYTE)
    } else {
        ("KB", KILOBYTE)
    };
    if unit == KILOBYTE {
        let whole = rounded_division(count, unit).max(1);
        return format!("{whole} {name}");
    }
    if count >= WHOLE_FROM * unit {
        return format!("{} {name}", rounded_division(count, unit));
    }
    let tenths = rounded_division(count, unit / 10);
    format!("{}.{} {name}", tenths / 10, tenths % 10)
}

fn rounded_division(count: u64, unit: u64) -> u64 {
    count.saturating_add(unit / 2) / unit
}

#[must_use]
pub(crate) fn offset_text(seconds: i32) -> String {
    if seconds == 0 {
        return "UTC".to_owned();
    }
    let sign = if seconds < 0 { '−' } else { '+' };
    let hours = seconds.abs() / SECONDS_PER_HOUR;
    let minutes = seconds.abs() % SECONDS_PER_HOUR / SECONDS_PER_MINUTE_I32;
    if minutes == 0 {
        format!("UTC{sign}{hours}")
    } else {
        format!("UTC{sign}{hours}:{minutes:02}")
    }
}

#[must_use]
pub(crate) fn duration(taken: Duration) -> String {
    let minutes = rounded_division(taken.as_secs(), SECONDS_PER_MINUTE);
    if minutes >= MINUTES_PER_DAY && minutes.is_multiple_of(MINUTES_PER_DAY) {
        let days = minutes / MINUTES_PER_DAY;
        return if days == 1 {
            "1 day".to_owned()
        } else {
            format!("{days} days")
        };
    }
    if minutes < MINUTES_PER_HOUR {
        return format!("{minutes} min");
    }
    let hours = minutes / MINUTES_PER_HOUR;
    let rest = minutes % MINUTES_PER_HOUR;
    if rest == 0 {
        format!("{hours} h")
    } else {
        format!("{hours} h {rest} min")
    }
}

#[must_use]
pub(crate) fn long_date_time(when: Timestamp, now: Timestamp, zone: &TimeZone) -> String {
    let when = when.to_zoned(zone.clone());
    let pattern = if when.year() == now.to_zoned(zone.clone()).year() {
        "%-d %B, %H:%M"
    } else {
        "%-d %B %Y, %H:%M"
    };
    when.strftime(pattern).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_read_like_the_graphical_installer() {
        assert_eq!(bytes(512_110_190_592), "512 GB");
        assert_eq!(bytes(2_147_483_648), "2.1 GB");
        assert_eq!(bytes(786_432_000), "786 MB");
        assert_eq!(bytes(16_777_216), "17 MB");
        assert_eq!(bytes(1_500_000), "1.5 MB");
        assert_eq!(bytes(12), "1 KB");
    }

    #[test]
    fn offsets_name_hours_and_minutes_beside_utc() {
        assert_eq!(offset_text(0), "UTC");
        assert_eq!(offset_text(3600), "UTC+1");
        assert_eq!(offset_text(-12_600), "UTC−3:30");
    }

    #[test]
    fn dates_leave_out_the_year_only_when_it_is_this_one() {
        let now: Timestamp = "2026-12-08T13:05:00Z".parse().unwrap();
        let this_year: Timestamp = "2026-03-04T09:30:00Z".parse().unwrap();
        let last_year: Timestamp = "2025-11-20T18:02:00Z".parse().unwrap();
        assert_eq!(
            long_date_time(this_year, now, &TimeZone::UTC),
            "4 March, 09:30"
        );
        assert_eq!(
            long_date_time(last_year, now, &TimeZone::UTC),
            "20 November 2025, 18:02"
        );
    }

    #[test]
    fn durations_round_to_minutes() {
        assert_eq!(duration(Duration::from_secs(400)), "7 min");
        assert_eq!(duration(Duration::from_mins(65)), "1 h 5 min");
    }
}
