use std::time::Duration;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

pub(crate) fn rounded_secs(seconds: f64) -> u64 {
    let rounded = seconds.round();
    match Duration::try_from_secs_f64(rounded) {
        Ok(whole) => whole.as_secs(),
        Err(_) if rounded > 0.0 => u64::MAX,
        Err(_) => 0,
    }
}

pub(crate) fn whole_secs(span: Duration) -> i64 {
    i64::try_from(span.as_secs()).unwrap_or(i64::MAX)
}

pub(crate) fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, whole_secs)
}
