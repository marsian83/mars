use std::time::Duration;

use jiff::Zoned;
use jiff::tz::TimeZone;
use tokio::time::Instant;

const MIDNIGHT_UNKNOWN_RETRY: Duration = Duration::from_hours(1);

pub(super) fn milliseconds(moment: &Zoned) -> i64 {
    moment.timestamp().as_millisecond()
}

pub(super) fn local_now(here: &TimeZone) -> Zoned {
    jiff::Timestamp::now().to_zoned(here.clone())
}

pub(super) fn next_midnight(here: &TimeZone) -> Instant {
    let now = local_now(here);
    let midnight = now.date().tomorrow().ok().and_then(|day| {
        here.to_ambiguous_zoned(day.to_datetime(jiff::civil::Time::midnight()))
            .compatible()
            .ok()
    });
    let wait = midnight.map_or(MIDNIGHT_UNKNOWN_RETRY, |midnight| {
        let seconds = midnight.timestamp().as_second() - now.timestamp().as_second();
        Duration::from_secs(u64::try_from(seconds).unwrap_or(0).max(1))
    });
    Instant::now() + wait
}
