use jiff::Zoned;

const JUST_NOW: &str = "just now";
const JUST_NOW_BELOW_SECONDS: f64 = 60.0;
const MINUTES_PER_HOUR: i64 = 60;
const MINUTES_PER_DAY: i64 = 1440;
const SECONDS_PER_DAY: f64 = 86400.0;
const DATE_FROM_DAYS: f64 = 7.0;
const THIS_YEAR_DATE: &str = "%-d %b";
const OLDER_YEAR_DATE: &str = "%b %Y";

#[expect(
    clippy::cast_possible_truncation,
    reason = "minutes or days since a past moment fit an i64"
)]
fn whole(count: f64) -> i64 {
    count as i64
}

const SECONDS_PER_HOUR: i64 = 3600;
const SECONDS_PER_MINUTE: i64 = 60;

#[must_use]
pub fn clock(seconds: i64) -> String {
    let seconds = seconds.max(0);
    let minutes = seconds % SECONDS_PER_HOUR / SECONDS_PER_MINUTE;
    let rest = seconds % SECONDS_PER_MINUTE;
    if seconds >= SECONDS_PER_HOUR {
        format!("{}:{minutes:02}:{rest:02}", seconds / SECONDS_PER_HOUR)
    } else {
        format!("{minutes}:{rest:02}")
    }
}

fn plural_days(days: i64) -> String {
    if days == 1 {
        "1 day".into()
    } else {
        format!("{days} days")
    }
}

#[must_use]
pub fn duration(seconds: f64) -> String {
    let minutes = whole((seconds / 60.0).round());
    if minutes >= MINUTES_PER_DAY && minutes % MINUTES_PER_DAY == 0 {
        return plural_days(minutes / MINUTES_PER_DAY);
    }
    if minutes < MINUTES_PER_HOUR {
        return format!("{minutes} min");
    }
    match minutes % MINUTES_PER_HOUR {
        0 => format!("{} h", minutes / MINUTES_PER_HOUR),
        rest => format!("{} h {rest} min", minutes / MINUTES_PER_HOUR),
    }
}

#[must_use]
pub fn is_just_now(seconds: f64) -> bool {
    seconds < JUST_NOW_BELOW_SECONDS
}

#[must_use]
pub fn elapsed(seconds: f64) -> String {
    let seconds = seconds.max(0.0);
    if is_just_now(seconds) {
        JUST_NOW.into()
    } else if seconds >= SECONDS_PER_DAY {
        plural_days(whole((seconds / SECONDS_PER_DAY).floor()))
    } else {
        duration(seconds)
    }
}

fn date_text(then: &Zoned, now: &Zoned) -> String {
    let pattern = if then.year() == now.year() {
        THIS_YEAR_DATE
    } else {
        OLDER_YEAR_DATE
    };
    then.strftime(pattern).to_string()
}

#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "a span of seconds in milliseconds fits an i64"
)]
pub fn ago_at(seconds: f64, now: &Zoned) -> String {
    if is_just_now(seconds) {
        return JUST_NOW.into();
    }
    if seconds < DATE_FROM_DAYS * SECONDS_PER_DAY {
        return format!("{} ago", elapsed(seconds));
    }
    let then = now.timestamp() - jiff::SignedDuration::from_millis((seconds * 1000.0) as i64);
    date_text(&then.to_zoned(now.time_zone().clone()), now)
}

#[must_use]
pub fn ago(seconds: f64) -> String {
    ago_at(seconds, &Zoned::now())
}

#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "a span of seconds between two epoch times is far inside f64's exact integers"
)]
pub fn ago_since(then_epoch_s: i64, now_epoch_s: i64) -> String {
    ago((now_epoch_s - then_epoch_s) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wording_matches_format_ago_in_the_ui() {
        let cases = [
            (0.0, "just now"),
            (59.0, "just now"),
            (60.0, "1 min ago"),
            (125.0, "2 min ago"),
            (3600.0, "1 h ago"),
            (3900.0, "1 h 5 min ago"),
            (7200.0, "2 h ago"),
            (86399.0, "1 day ago"),
            (86400.0, "1 day ago"),
            (90000.0, "1 day ago"),
            (3.0 * 86400.0 + 5000.0, "3 days ago"),
            (6.0 * 86400.0 + 80000.0, "6 days ago"),
            (7.0 * 86400.0, "15 Nov"),
            (20.0 * 86400.0, "2 Nov"),
            (200.0 * 86400.0, "6 May"),
            (400.0 * 86400.0, "Oct 2025"),
        ];
        let now: Zoned = "2026-11-22T12:00:00[UTC]".parse().unwrap();
        for (seconds, want) in cases {
            assert_eq!(ago_at(seconds, &now), want, "{seconds} s");
        }
    }

    #[test]
    fn clock_matches_format_clock_in_the_ui() {
        let cases = [
            (-4, "0:00"),
            (0, "0:00"),
            (5, "0:05"),
            (61, "1:01"),
            (3599, "59:59"),
            (3600, "1:00:00"),
            (3725, "1:02:05"),
        ];
        for (seconds, want) in cases {
            assert_eq!(clock(seconds), want, "{seconds} s");
        }
    }

    #[test]
    fn elapsed_has_no_ago() {
        assert_eq!(elapsed(300.0), "5 min");
        assert_eq!(elapsed(10.0), "just now");
        assert_eq!(elapsed(2.0 * 86400.0), "2 days");
    }
}
